//! What each property row shows (PROP-01, PROP-02, PROP-05): pure logic, no
//! GTK, so every rule is unit-tested without a display or a locale.

use burrow_core::frontmatter::{Block, Prop, PropType, Value, fits, infer};
use burrow_core::links::scan::{SpanKind, scan};
use std::ops::Range;

/// One row of the properties block.
#[derive(Clone, Debug, PartialEq)]
pub struct RowModel {
    /// Into `Block::props`.
    pub index: usize,
    pub key: String,
    /// The key with only its first character uppercased (PROP-01).
    pub label: String,
    /// Special (`tags` and `aliases` are always lists), else stored, else
    /// inferred.
    pub ty: PropType,
    pub state: RowState,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowState {
    Value(Shown),
    /// PROP-02: raw text, warning icon, tooltip "Doesn't match the type {type}".
    Mismatch {
        raw: String,
        expected: PropType,
        /// A scalar can be edited as raw text. A list can't: what is typed
        /// would replace the list with one string.
        editable: bool,
    },
    /// PROP-05: raw text, tooltip pointing to Show Markdown Syntax.
    ReadOnly {
        raw: String,
    },
}

/// A value that fits its type. Dates hold the text as written: the row
/// formats them for the locale (`date_text`, `date_time_text`).
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Empty,
    Text(String),
    Number(String),
    Check(bool),
    Date(String),
    DateTime(String),
    Chips(Vec<String>),
}

/// PROP-01: only the first character is uppercased; the rest stay as stored.
pub fn label(key: &str) -> String {
    let key = shown_key(key);
    let mut chars = key.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A key as a widget can hold it: an escaped NUL would end the string in GTK.
pub fn shown_key(key: &str) -> String {
    key.replace('\0', "\u{fffd}")
}

/// The block's rows, in file order. `types` answers with a key's stored type
/// (PROP-03).
pub fn rows(block: &Block, types: &dyn Fn(&str) -> Option<PropType>) -> Vec<RowModel> {
    block
        .props
        .iter()
        .enumerate()
        .map(|(index, prop)| {
            let ty = PropType::special(&prop.key)
                .or_else(|| types(&prop.key))
                .unwrap_or_else(|| infer(&prop.value));
            RowModel {
                index,
                key: prop.key.clone(),
                label: label(&prop.key),
                ty,
                state: state(prop, ty),
            }
        })
        .collect()
}

fn state(prop: &Prop, ty: PropType) -> RowState {
    if prop.read_only.is_some() {
        return RowState::ReadOnly {
            raw: prop.raw.clone(),
        };
    }
    if !fits(&prop.value, ty) {
        return RowState::Mismatch {
            raw: prop.raw.clone(),
            expected: ty,
            editable: !matches!(prop.value, Value::List { .. }),
        };
    }
    RowState::Value(shown(prop, ty))
}

/// A value that fits `ty`, as PROP-02 displays it.
fn shown(prop: &Prop, ty: PropType) -> Shown {
    match (&prop.value, ty) {
        (Value::Empty, _) => Shown::Empty,
        (Value::Bool(b), PropType::Checkbox) => Shown::Check(*b),
        (Value::Number(n), PropType::Number) => Shown::Number(n.clone()),
        (Value::Text(s), PropType::Date) => Shown::Date(s.clone()),
        (Value::Text(s), PropType::DateTime) => Shown::DateTime(s.clone()),
        (Value::List { .. }, _)
        | (Value::Text(_), PropType::Tags)
        | (Value::Text(_), PropType::Aliases) => {
            Shown::Chips(list_items(&prop.value, ty).unwrap_or_default())
        }
        (Value::Text(s), _) => Shown::Text(s.clone()),
        // A number or a boolean under the Text type: as written.
        (Value::Number(_) | Value::Bool(_), _) => Shown::Text(prop.raw.clone()),
    }
}

/// One value of the narrow summary row (PROP-01, board G1). The row says
/// it in the locale (`properties::summary_text`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Text, a number, or a value that doesn't fit its type: as written,
    /// on one line (a block scalar's lines and runs of spaces fold).
    Text(String),
    /// A list: "N tags" for `tags`, "N items" for any other.
    Count { tags: bool, n: usize },
    /// `YYYY-MM-DD`: its key, as the row shows it, then the short date
    /// ("Due 14 Nov", G1).
    Date { key: String, iso: String },
    /// `YYYY-MM-DDTHH:MM`: its key, then the short date and time.
    DateTime { key: String, iso: String },
    /// A checkbox that is checked: its key, as the row shows it.
    Key(String),
}

/// How many values the summary row shows.
pub const SUMMARY_PARTS: usize = 3;

/// PROP-01's summary row: the first three non-empty values, in order. An
/// unchecked checkbox and an empty list are empty.
pub fn summary(rows: &[RowModel]) -> Vec<Part> {
    rows.iter()
        .filter_map(|row| {
            let raw = |s: &str| {
                let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
                (!line.is_empty()).then_some(Part::Text(line))
            };
            match &row.state {
                RowState::Mismatch { raw: r, .. } | RowState::ReadOnly { raw: r } => raw(r),
                RowState::Value(shown) => match shown {
                    Shown::Empty | Shown::Check(false) => None,
                    Shown::Text(s) | Shown::Number(s) => raw(s),
                    Shown::Check(true) => Some(Part::Key(row.label.clone())),
                    Shown::Date(s) => Some(Part::Date {
                        key: row.label.clone(),
                        iso: s.clone(),
                    }),
                    Shown::DateTime(s) => Some(Part::DateTime {
                        key: row.label.clone(),
                        iso: s.clone(),
                    }),
                    Shown::Chips(items) if items.is_empty() => None,
                    Shown::Chips(items) => Some(Part::Count {
                        tags: row.ty == PropType::Tags,
                        n: items.len(),
                    }),
                },
            }
        })
        .take(SUMMARY_PARTS)
        .collect()
}

/// Whether the summary's short date for `iso` names its year: only when it
/// isn't `this_year`, so "14 Nov" is always this year's (§20).
pub fn short_date_has_year(iso: &str, this_year: i32) -> bool {
    date_parts(iso.split('T').next().unwrap_or(iso)).is_some_and(|(y, _, _)| y != this_year)
}

/// A wikilink in a value (§20): where it shows, and where it points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueLink {
    /// The link's bytes in [`Linked::text`].
    pub shown: Range<usize>,
    pub target: String,
    /// After `#`: a heading, or a block reference starting `^`.
    pub heading: Option<String>,
    pub alias: Option<String>,
}

/// A value as it shows with its wikilinks as links: each `[[target]]` shows
/// its inner text and each `[[target|alias]]` its alias. Embeds stay text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Linked {
    pub text: String,
    pub links: Vec<ValueLink>,
}

/// `value` with its wikilinks found by the vault's own scanner (§8).
pub fn linked(value: &str) -> Linked {
    let mut out = Linked::default();
    let mut at = 0;
    for span in scan(value, &[]) {
        if span.kind != (SpanKind::Wiki { embed: false }) || span.range.start < at {
            continue;
        }
        let part = |r: &Range<usize>| value[r.clone()].trim().to_string();
        let alias = span.alias.as_ref().map(part).filter(|a| !a.is_empty());
        let inner_end = span
            .alias
            .as_ref()
            .map_or(span.range.end - 2, |a| a.start - 1);
        let inner = value[span.range.start + 2..inner_end].trim();
        let label = alias.clone().unwrap_or_else(|| inner.to_string());
        if label.is_empty() {
            continue;
        }
        out.text.push_str(&value[at..span.range.start]);
        let start = out.text.len();
        out.text.push_str(&label);
        out.links.push(ValueLink {
            shown: start..out.text.len(),
            target: part(&span.target),
            heading: span.suffix.as_ref().map(part),
            alias,
        });
        at = span.range.end;
    }
    out.text.push_str(&value[at..]);
    out
}

/// The items a list row shows as chips for `value` under `ty`, or `None`
/// if it isn't shown as a list. An empty value is an empty list.
pub fn list_items(value: &Value, ty: PropType) -> Option<Vec<String>> {
    match (value, ty) {
        (Value::Empty, _) => Some(Vec::new()),
        (Value::List { items, .. }, _) => Some(items.clone()),
        // `tags: a, b` reads as two tags, as the index reads it.
        (Value::Text(s), PropType::Tags) => Some(
            s.split(|c: char| c == ',' || c.is_whitespace())
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .collect(),
        ),
        // An alias may hold spaces: a single string is one alias.
        (Value::Text(s), PropType::Aliases) => Some(vec![s.clone()]),
        _ => None,
    }
}

/// Whether the locale's clock is 12-hour, from how it writes 13:00 in its
/// preferred time format. `%p` can't tell: en_GB has am and pm strings and a
/// 24-hour clock.
pub fn twelve_hour_clock(thirteen_hundred: &str) -> bool {
    !thirteen_hundred.contains("13")
}

/// Whether times show on a 12-hour clock (PROP-02, Ben's ruling
/// 2026-11-23): GNOME's Time Format setting (`clock-format`, `12h` or
/// `24h`) when there is one, else the locale's clock.
pub fn clock_is_twelve_hour(setting: Option<&str>, locale_twelve: bool) -> bool {
    match setting {
        Some("12h") => true,
        Some("24h") => false,
        _ => locale_twelve,
    }
}

/// PROP-02's short time, as a `g_date_time_format` format.
pub fn short_time_format(twelve_hour: bool) -> &'static str {
    if twelve_hour { "%-l:%M %p" } else { "%H:%M" }
}

/// `YYYY-MM-DD` through `format` (year, month, day). Text that isn't a date,
/// or that `format` refuses, shows as written.
pub fn date_text(iso: &str, format: &dyn Fn(i32, u32, u32) -> Option<String>) -> String {
    date_parts(iso)
        .and_then(|(y, m, d)| format(y, m, d))
        .unwrap_or_else(|| iso.to_string())
}

/// `YYYY-MM-DDTHH:MM[:SS]` through `format` (year, month, day, hour, minute).
/// Text that isn't a date-time, or that `format` refuses, shows as written.
pub fn date_time_text(
    iso: &str,
    format: &dyn Fn(i32, u32, u32, u32, u32) -> Option<String>,
) -> String {
    let parts = iso.split_once('T').and_then(|(date, time)| {
        let (y, m, d) = date_parts(date)?;
        let mut t = time.split(':');
        let hour = number(t.next()?, 2)?;
        let minute = number(t.next()?, 2)?;
        Some((y, m, d, hour, minute))
    });
    parts
        .and_then(|(y, m, d, h, min)| format(y, m, d, h, min))
        .unwrap_or_else(|| iso.to_string())
}

fn date_parts(iso: &str) -> Option<(i32, u32, u32)> {
    let mut p = iso.split('-');
    let year = number(p.next()?, 4)?;
    let month = number(p.next()?, 2)?;
    let day = number(p.next()?, 2)?;
    p.next().is_none().then_some((year as i32, month, day))
}

/// Exactly `digits` ASCII digits.
fn number(s: &str, digits: usize) -> Option<u32> {
    (s.len() == digits && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use burrow_core::frontmatter::{Parsed, parse};

    fn block(yaml: &str) -> Block {
        match parse(&format!("---\n{yaml}---\nBody\n")) {
            Parsed::Block(b) => b,
            other => panic!("not a block: {other:?}"),
        }
    }

    fn none(_: &str) -> Option<PropType> {
        None
    }

    fn one(yaml: &str, types: &dyn Fn(&str) -> Option<PropType>) -> RowModel {
        rows(&block(yaml), types).remove(0)
    }

    fn value(yaml: &str) -> Shown {
        match one(yaml, &none).state {
            RowState::Value(s) => s,
            other => panic!("not a value: {other:?}"),
        }
    }

    #[test]
    fn labels_uppercase_only_the_first_character() {
        assert_eq!(label("ordered parts"), "Ordered parts");
        assert_eq!(label("dueDate"), "DueDate");
        assert_eq!(label("URL"), "URL");
        assert_eq!(label("été"), "Été");
        assert_eq!(label("ßeta"), "SSeta");
        assert_eq!(label(""), "");
    }

    #[test]
    fn a_key_holding_nul_can_be_shown() {
        assert_eq!(shown_key("a\0b"), "a\u{fffd}b");
        assert_eq!(label("a\0b"), "A\u{fffd}b");
    }

    #[test]
    fn the_stored_key_is_unchanged() {
        let row = one("ordered parts: true\n", &none);
        assert_eq!(row.key, "ordered parts");
        assert_eq!(row.label, "Ordered parts");
    }

    #[test]
    fn rows_keep_file_order_and_their_index() {
        let rows = rows(&block("b: 1\na: 2\n"), &none);
        assert_eq!(rows[0].key, "b");
        assert_eq!(rows[0].index, 0);
        assert_eq!(rows[1].key, "a");
        assert_eq!(rows[1].index, 1);
    }

    #[test]
    fn every_type_is_inferred_and_displayed() {
        assert_eq!(value("a: plain words\n"), Shown::Text("plain words".into()));
        assert_eq!(value("a: 12.5\n"), Shown::Number("12.5".into()));
        assert_eq!(value("a: true\n"), Shown::Check(true));
        assert_eq!(value("a: false\n"), Shown::Check(false));
        assert_eq!(value("a: 2026-11-14\n"), Shown::Date("2026-11-14".into()));
        assert_eq!(
            value("a: 2026-11-14T09:30\n"),
            Shown::DateTime("2026-11-14T09:30".into())
        );
        assert_eq!(
            value("a: [x, y]\n"),
            Shown::Chips(vec!["x".into(), "y".into()])
        );
        assert_eq!(
            value("a:\n  - x\n  - y\n"),
            Shown::Chips(vec!["x".into(), "y".into()])
        );
    }

    #[test]
    fn inferred_types_are_reported() {
        let ty = |yaml| one(yaml, &none).ty;
        assert_eq!(ty("a: words\n"), PropType::Text);
        assert_eq!(ty("a: 3\n"), PropType::Number);
        assert_eq!(ty("a: true\n"), PropType::Checkbox);
        assert_eq!(ty("a: 2026-11-14\n"), PropType::Date);
        assert_eq!(ty("a: 2026-11-14T09:30:15\n"), PropType::DateTime);
        assert_eq!(ty("a: [x]\n"), PropType::List);
        assert_eq!(ty("a:\n"), PropType::Text);
    }

    #[test]
    fn an_empty_value_shows_empty_for_every_type() {
        assert_eq!(value("a:\n"), Shown::Empty);
        assert_eq!(value("tags:\n"), Shown::Empty);
        let row = one("a:\n", &|_| Some(PropType::Date));
        assert_eq!(row.ty, PropType::Date);
        assert_eq!(row.state, RowState::Value(Shown::Empty));
    }

    #[test]
    fn a_stored_type_beats_the_inferred_one() {
        let row = one("a: 12\n", &|_| Some(PropType::Text));
        assert_eq!(row.ty, PropType::Text);
        assert_eq!(row.state, RowState::Value(Shown::Text("12".into())));
        let row = one("a: true\n", &|_| Some(PropType::Text));
        assert_eq!(row.state, RowState::Value(Shown::Text("true".into())));
    }

    #[test]
    fn a_special_key_beats_a_stored_type() {
        let row = one("tags: [a, b]\n", &|_| Some(PropType::Text));
        assert_eq!(row.ty, PropType::Tags);
        assert_eq!(
            row.state,
            RowState::Value(Shown::Chips(vec!["a".into(), "b".into()]))
        );
        let row = one("aliases: [a]\n", &|_| Some(PropType::Date));
        assert_eq!(row.ty, PropType::Aliases);
        assert_eq!(row.state, RowState::Value(Shown::Chips(vec!["a".into()])));
    }

    #[test]
    fn the_clock_follows_how_the_locale_writes_13_00() {
        assert!(!twelve_hour_clock("13:00:00"));
        assert!(twelve_hour_clock("01:00:00 PM"));
        assert_eq!(short_time_format(false), "%H:%M");
        assert_eq!(short_time_format(true), "%-l:%M %p");
    }

    #[test]
    fn gnomes_time_format_wins_over_the_locale() {
        assert!(clock_is_twelve_hour(Some("12h"), false));
        assert!(!clock_is_twelve_hour(Some("24h"), true));
        // No setting (no GNOME schema), or one Burrow doesn't know: the
        // locale's clock.
        assert!(clock_is_twelve_hour(None, true));
        assert!(!clock_is_twelve_hour(None, false));
        assert!(clock_is_twelve_hour(Some("odd"), true));
    }

    #[test]
    fn special_keys_are_lists_without_a_stored_type() {
        assert_eq!(one("tags: [a]\n", &none).ty, PropType::Tags);
        assert_eq!(one("aliases: [a]\n", &none).ty, PropType::Aliases);
        assert_eq!(
            value("tags: a, b c\n"),
            Shown::Chips(vec!["a".into(), "b".into(), "c".into()])
        );
        assert_eq!(
            value("aliases: Veg patch\n"),
            Shown::Chips(vec!["Veg patch".into()])
        );
    }

    #[test]
    fn a_value_that_does_not_fit_is_a_mismatch_with_its_raw_text() {
        let row = one("due: \"soon\"\n", &|_| Some(PropType::Date));
        assert_eq!(row.ty, PropType::Date);
        assert_eq!(
            row.state,
            RowState::Mismatch {
                raw: "\"soon\"".into(),
                expected: PropType::Date,
                editable: true,
            }
        );
        let row = one("n: [1, 2]\n", &|_| Some(PropType::Number));
        assert_eq!(
            row.state,
            RowState::Mismatch {
                raw: "[1, 2]".into(),
                expected: PropType::Number,
                editable: false,
            }
        );
        // A special key has a type too.
        let row = one("tags: 5\n", &none);
        assert_eq!(
            row.state,
            RowState::Mismatch {
                raw: "5".into(),
                expected: PropType::Tags,
                editable: true,
            }
        );
    }

    #[test]
    fn a_value_burrow_cannot_edit_is_read_only_with_its_raw_text() {
        let row = one("a:\n  nested: 1\n", &none);
        assert!(
            matches!(&row.state, RowState::ReadOnly { raw } if raw.contains("nested: 1")),
            "{row:?}"
        );
        // Read-only comes first: a stored type can't call it a mismatch.
        let row = one("a:\n  nested: 1\n", &|_| Some(PropType::Date));
        assert_eq!(row.ty, PropType::Date);
        assert!(matches!(row.state, RowState::ReadOnly { .. }), "{row:?}");
        // A key given twice: every occurrence.
        let rows = rows(&block("a: 1\na: 2\n"), &none);
        assert!(
            rows.iter()
                .all(|r| matches!(r.state, RowState::ReadOnly { .. }))
        );
    }

    #[test]
    fn dates_go_through_the_formatter() {
        let f = |y, m, d| Some(format!("{d}/{m}/{y}"));
        assert_eq!(date_text("2026-11-04", &f), "4/11/2026");
        let t = |y, m, d, h, min| Some(format!("{d}/{m}/{y} {h}h{min}"));
        assert_eq!(date_time_text("2026-11-04T09:05", &t), "4/11/2026 9h5");
        assert_eq!(date_time_text("2026-11-04T09:05:30", &t), "4/11/2026 9h5");
    }

    #[test]
    fn dates_show_as_written_when_they_cannot_be_formatted() {
        let f = |_, _, _| None;
        assert_eq!(date_text("2026-11-04", &f), "2026-11-04");
        let g = |y, _, _| Some(format!("{y}"));
        assert_eq!(date_text("soon", &g), "soon");
        assert_eq!(date_text("2026-11", &g), "2026-11");
        let t = |_, _, _, _, _| None;
        assert_eq!(date_time_text("2026-11-04T09:05", &t), "2026-11-04T09:05");
        let u = |y, _, _, _, _| Some(format!("{y}"));
        assert_eq!(date_time_text("2026-11-04", &u), "2026-11-04");
    }

    fn link(
        shown: Range<usize>,
        target: &str,
        heading: Option<&str>,
        alias: Option<&str>,
    ) -> ValueLink {
        ValueLink {
            shown,
            target: target.into(),
            heading: heading.map(Into::into),
            alias: alias.map(Into::into),
        }
    }

    #[test]
    fn a_value_without_links_shows_as_written() {
        assert_eq!(
            linked("plain [text] here"),
            Linked {
                text: "plain [text] here".into(),
                links: vec![]
            }
        );
    }

    #[test]
    fn a_wikilink_shows_its_inner_text_or_its_alias() {
        let l = linked("[[Weekly review]]");
        assert_eq!(l.text, "Weekly review");
        assert_eq!(l.links, vec![link(0..13, "Weekly review", None, None)]);
        let l = linked("See [[Garden plan|the patch]] and [[Home#Backups]].");
        assert_eq!(l.text, "See the patch and Home#Backups.");
        assert_eq!(
            l.links,
            vec![
                link(4..13, "Garden plan", None, Some("the patch")),
                link(18..30, "Home", Some("Backups"), None),
            ]
        );
    }

    #[test]
    fn embeds_and_empty_links_stay_text() {
        assert_eq!(linked("![[image.png]]").links, vec![]);
        assert_eq!(linked("![[image.png]]").text, "![[image.png]]");
        assert_eq!(linked("[[]]").text, "[[]]");
        assert_eq!(linked("[[a|]]").text, "a");
        assert_eq!(linked("[[unclosed").links, vec![]);
    }

    #[test]
    fn a_heading_only_link_points_into_the_note() {
        let l = linked("[[#Top]]");
        assert_eq!(l.text, "#Top");
        assert_eq!(l.links, vec![link(0..4, "", Some("Top"), None)]);
    }

    fn parts(yaml: &str) -> Vec<Part> {
        summary(&rows(&block(yaml), &none))
    }

    #[test]
    fn the_summary_is_the_first_three_non_empty_values_in_order() {
        let p = parts(
            "status: In progress\ntags: [homelab, server]\nnotes:\ndue: 2026-11-14\nowner: Ben\n",
        );
        assert_eq!(
            p,
            [
                Part::Text("In progress".into()),
                Part::Count { tags: true, n: 2 },
                Part::Date {
                    key: "Due".into(),
                    iso: "2026-11-14".into()
                },
            ]
        );
    }

    #[test]
    fn the_summary_says_lists_as_counts_and_checkboxes_by_their_key() {
        assert_eq!(
            parts("parts: [a, b, c]\naliases: [Home]\n"),
            [
                Part::Count { tags: false, n: 3 },
                Part::Count { tags: false, n: 1 }
            ]
        );
        // A checkbox counts only when it is true, as its key (PROP-01's key
        // display), and an empty list doesn't count.
        assert_eq!(
            parts("done: false\nordered parts: true\ntags: []\n"),
            [Part::Key("Ordered parts".into())]
        );
    }

    #[test]
    fn the_summary_keeps_numbers_times_and_odd_values_as_written() {
        assert_eq!(
            parts("size: 12\nat: 2026-11-14T09:30\n"),
            [
                Part::Text("12".into()),
                Part::DateTime {
                    key: "At".into(),
                    iso: "2026-11-14T09:30".into()
                }
            ]
        );
        // A value that doesn't fit its type, and one Burrow can't edit,
        // show their text as written.
        let types = |k: &str| (k == "due").then_some(PropType::Date);
        assert_eq!(
            summary(&rows(&block("due: soon\n"), &types)),
            [Part::Text("soon".into())]
        );
        assert_eq!(parts("deep: {a: 1}\n"), [Part::Text("{a: 1}".into())]);
    }

    #[test]
    fn a_multi_line_value_is_one_line_in_the_summary() {
        assert_eq!(
            // A block scalar is read-only: its raw text, as its row shows it.
            parts("notes: |\n  First line\n  second  line\n"),
            [Part::Text("| First line second line".into())]
        );
    }

    #[test]
    fn a_summary_date_says_its_key_as_the_row_does() {
        assert_eq!(
            parts("due date: 2026-11-14\n"),
            [Part::Date {
                key: "Due date".into(),
                iso: "2026-11-14".into()
            }]
        );
    }

    #[test]
    fn a_short_date_names_the_year_only_when_it_isnt_this_one() {
        assert!(!short_date_has_year("2026-11-14", 2026));
        assert!(short_date_has_year("2024-11-14", 2026));
        // Not a date: shown as written, no year to add.
        assert!(!short_date_has_year("soon", 2026));
    }

    #[test]
    fn an_empty_or_unchecked_block_has_no_summary() {
        assert_eq!(parts("a:\nb: false\nc: \"\"\n"), []);
    }
}
