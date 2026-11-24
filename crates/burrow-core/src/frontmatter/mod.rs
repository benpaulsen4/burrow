//! A note's front matter as Burrow's properties see it (spec §7): where the
//! block is, each property's exact bytes, and what type its value has.
//!
//! This is read-only. Every span is a byte range in the note's text, so an
//! edit can replace just those bytes (PROP-05). `index::front` stays the
//! index's own, simpler reader of `tags` and `aliases`.

pub mod edit;
mod parse;
pub mod types;

use crate::markdown::{BOM, Pos, Src, front_matter_close};
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

/// YAML 1.2's core schema numbers: integers, octal, hex, floats, infinities
/// and not-a-number.
static NUMBER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:[-+]?[0-9]+|0o[0-7]+|0x[0-9a-fA-F]+|[-+]?(?:\.[0-9]+|[0-9]+(?:\.[0-9]*)?)(?:[eE][-+]?[0-9]+)?|[-+]?\.(?:inf|Inf|INF)|\.(?:nan|NaN|NAN))$",
    )
    .unwrap()
});

/// Whether `text` is a YAML number, as PROP-02's Number type accepts it.
pub fn is_number(text: &str) -> bool {
    NUMBER_RE.is_match(text)
}

/// PROP-02's types, plus the two special stored kinds of PROP-03.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropType {
    Text,
    List,
    Number,
    Checkbox,
    Date,
    DateTime,
    Tags,
    Aliases,
}

impl PropType {
    /// The `types.json` name: text, multitext, number, checkbox, date,
    /// datetime, tags, aliases.
    pub fn as_str(self) -> &'static str {
        match self {
            PropType::Text => "text",
            PropType::List => "multitext",
            PropType::Number => "number",
            PropType::Checkbox => "checkbox",
            PropType::Date => "date",
            PropType::DateTime => "datetime",
            PropType::Tags => "tags",
            PropType::Aliases => "aliases",
        }
    }

    pub fn from_name(name: &str) -> Option<PropType> {
        Some(match name {
            "text" => PropType::Text,
            "multitext" => PropType::List,
            "number" => PropType::Number,
            "checkbox" => PropType::Checkbox,
            "date" => PropType::Date,
            "datetime" => PropType::DateTime,
            "tags" => PropType::Tags,
            "aliases" => PropType::Aliases,
            _ => return None,
        })
    }

    /// The type a key always has: `tags` → Tags, `aliases` → Aliases (exact,
    /// lower-case keys).
    pub fn special(key: &str) -> Option<PropType> {
        match key {
            "tags" => Some(PropType::Tags),
            "aliases" => Some(PropType::Aliases),
            _ => None,
        }
    }
}

/// How a list is written in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListStyle {
    Flow,
    Block,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `key:` with nothing after it, or `null`/`~`.
    Empty,
    Bool(bool),
    /// A YAML number, as written.
    Number(String),
    /// A plain or quoted single-line string, decoded. Dates are strings here.
    Text(String),
    /// A sequence of scalars, each decoded to its text.
    List {
        items: Vec<String>,
        style: ListStyle,
    },
}

/// Why Burrow won't edit a value (PROP-05, §20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnly {
    Nested,
    MultiLine,
    AnchorOrAlias,
    DuplicateKey,
    ComplexKey,
    /// A comment inside the list's own span, which rewriting the list would
    /// lose, or on a block list's last item's line, where it would end up
    /// beside a different item.
    CommentInList,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    /// The key, decoded.
    pub key: String,
    /// Bytes of the key as written (with its quotes) in the note's text.
    pub key_span: Range<usize>,
    /// Bytes of the value as written: empty, at the end of `key:`, for an
    /// empty value. For a block list, from the first `-` to the end of the
    /// last item.
    pub value_span: Range<usize>,
    /// Whole lines of the entry: from the start of the key's line to the
    /// start of the line after its last line (comments on later lines aren't
    /// included).
    pub entry_span: Range<usize>,
    pub value: Value,
    /// For an editable `Value::List`, the bytes of each item's scalar (with
    /// its quotes), in order. Empty otherwise.
    pub item_spans: Vec<Range<usize>>,
    /// The bytes of every scalar in the value, as written (with quotes),
    /// whether or not it can be edited: the value itself, a list's items, a
    /// nested map's values but not its keys, recursively. Comments, anchors,
    /// tags and a block scalar's header line are left out. What search
    /// looks in (NAV-05).
    pub scalar_spans: Vec<Range<usize>>,
    /// `Some` when the value can't be edited; `value` is then `Value::Empty`
    /// and `raw` still shows it.
    pub read_only: Option<ReadOnly>,
    /// The value's source text, for read-only display.
    pub raw: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// The whole block: from the opening `---` (after a BOM) to the start of
    /// the line after the closing `---`, or the end of the text.
    pub span: Range<usize>,
    /// Between the fences: the start of the line after `---`, to the start
    /// of the closing `---` line.
    pub body: Range<usize>,
    /// The line ending the block uses: "\n", "\r\n" or "\r" (the first
    /// line's).
    pub newline: &'static str,
    /// In file order.
    pub props: Vec<Prop>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Parsed {
    /// No front matter.
    None,
    /// PROP-06: there is a block, but it isn't valid YAML, isn't a map (an
    /// empty block IS a valid empty map), breaks the size or depth guard, or
    /// can't be edited surgically. Never edit it.
    Invalid {
        span: Range<usize>,
    },
    Block(Block),
}

/// Finds and reads a note's front matter. Never panics, whatever the text.
pub fn parse(text: &str) -> Parsed {
    let src = Src::new(text);
    let Some(close) = front_matter_close(&src) else {
        return Parsed::None;
    };
    let open = if text.starts_with(BOM) { BOM.len() } else { 0 };
    let end = if close + 1 < src.line_count() {
        src.offset(Pos::new(close + 1, 0))
    } else {
        text.len()
    };
    let span = open..end;
    // GTK and `Src` break lines at U+2029 and YAML doesn't, so it can sit
    // inside a value as the only line break before the closing fence. An edit
    // there would destroy the block.
    if text[span.clone()].contains('\u{2029}') {
        return Parsed::Invalid { span };
    }
    let body = src.offset(Pos::new(1, 0))..src.offset(Pos::new(close, 0));
    match parse::props(text, body.clone()) {
        Some(props) => Parsed::Block(Block {
            span,
            body,
            newline: newline(&text[open + "---".len()..]),
            props,
        }),
        None => Parsed::Invalid { span },
    }
}

/// The line ending at the start of `after_fence`.
fn newline(after_fence: &str) -> &'static str {
    if after_fence.starts_with("\r\n") {
        "\r\n"
    } else if after_fence.starts_with('\r') {
        "\r"
    } else {
        "\n"
    }
}

/// PROP-02's inference for a value with no stored type. `Empty` → Text. A
/// read-only value → Text.
pub fn infer(value: &Value) -> PropType {
    match value {
        Value::Empty => PropType::Text,
        Value::Bool(_) => PropType::Checkbox,
        Value::Number(_) => PropType::Number,
        Value::List { .. } => PropType::List,
        Value::Text(s) if is_date(s) => PropType::Date,
        Value::Text(s) if is_date_time(s) => PropType::DateTime,
        Value::Text(_) => PropType::Text,
    }
}

/// Does `value` fit `ty`? `Empty` fits every type. Any scalar fits Text.
/// List: a `List`. Tags and Aliases: a `List`, or a single `Text` too
/// (Obsidian's `tags: a, b`). Number: `Number`. Checkbox: `Bool`. Date: a
/// real calendar date `YYYY-MM-DD`. DateTime: a real
/// `YYYY-MM-DDTHH:MM[:SS]`.
pub fn fits(value: &Value, ty: PropType) -> bool {
    match (value, ty) {
        (Value::Empty, _) => true,
        (Value::List { .. }, t) => {
            matches!(t, PropType::List | PropType::Tags | PropType::Aliases)
        }
        (_, PropType::Text) => true,
        (Value::Text(_), PropType::Tags | PropType::Aliases) => true,
        (Value::Number(_), PropType::Number) => true,
        (Value::Bool(_), PropType::Checkbox) => true,
        (Value::Text(s), PropType::Date) => is_date(s),
        (Value::Text(s), PropType::DateTime) => is_date_time(s),
        _ => false,
    }
}

/// The value of a plain (unquoted) scalar under YAML 1.2's core schema.
fn plain_scalar(s: &str) -> Value {
    match s {
        "" | "~" | "null" | "Null" | "NULL" => Value::Empty,
        "true" | "True" | "TRUE" => Value::Bool(true),
        "false" | "False" | "FALSE" => Value::Bool(false),
        _ if NUMBER_RE.is_match(s) => Value::Number(s.to_string()),
        _ => Value::Text(s.to_string()),
    }
}

/// The number written in exactly `digits.len()` ASCII digits.
fn digits(written: &[u8]) -> Option<u32> {
    written.iter().try_fold(0, |n, d| {
        d.is_ascii_digit().then(|| n * 10 + u32::from(d - b'0'))
    })
}

/// A real calendar date, `YYYY-MM-DD`.
fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let (Some(year), Some(month), Some(day)) =
        (digits(&b[..4]), digits(&b[5..7]), digits(&b[8..10]))
    else {
        return false;
    };
    // Year 0000 isn't a date the picker can show (it starts at 0001).
    if year == 0 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=last).contains(&day)
}

/// A real date and time, `YYYY-MM-DDTHH:MM[:SS]`.
fn is_date_time(s: &str) -> bool {
    let b = s.as_bytes();
    if !matches!(b.len(), 16 | 19) || b[10] != b'T' || b[13] != b':' {
        return false;
    }
    // Byte 10 is the ASCII `T`, so slicing the date there is safe.
    let in_range = |d: &[u8], max| digits(d).is_some_and(|n| n <= max);
    let seconds = b.len() == 16 || (b[16] == b':' && in_range(&b[17..19], 59));
    is_date(&s[..10]) && in_range(&b[11..13], 23) && in_range(&b[14..16], 59) && seconds
}

#[cfg(test)]
mod tests;
