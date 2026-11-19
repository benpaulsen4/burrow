//! What each property row shows (PROP-01, PROP-02, PROP-05): pure logic, no
//! GTK, so every rule is unit-tested without a display or a locale.

use burrow_core::frontmatter::{Block, Prop, PropType, Value, fits, infer};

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
        (Value::List { items, .. }, _) => Shown::Chips(items.clone()),
        // `tags: a, b` reads as two tags, as the index reads it.
        (Value::Text(s), PropType::Tags) => Shown::Chips(
            s.split(|c: char| c == ',' || c.is_whitespace())
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .collect(),
        ),
        // An alias may hold spaces: a single string is one alias.
        (Value::Text(s), PropType::Aliases) => Shown::Chips(vec![s.clone()]),
        (Value::Text(s), _) => Shown::Text(s.clone()),
        // A number or a boolean under the Text type: as written.
        (Value::Number(_) | Value::Bool(_), _) => Shown::Text(prop.raw.clone()),
    }
}

/// Whether the locale's clock is 12-hour, from how it writes 13:00 in its
/// preferred time format. `%p` can't tell: en_GB has am and pm strings and a
/// 24-hour clock.
pub fn twelve_hour_clock(thirteen_hundred: &str) -> bool {
    !thirteen_hundred.contains("13")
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
}
