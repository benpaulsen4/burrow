//! Surgical edits of a note's front matter (PROP-05): each function returns
//! one [`Splice`] that changes only the bytes it must.
//!
//! Every edit is applied to a copy, parsed again and compared with what was
//! asked for before it's returned ([`verify`]). An edit that fails is refused
//! with [`EditError::Unsafe`], so nothing reaches the note.

use super::parse::Meanings;
use super::{
    BOM, Block, ListStyle, NUMBER_RE, Parsed, Prop, ReadOnly, Value, newline, parse, plain_scalar,
};
use std::ops::Range;

/// YAML's limit on the length of an implicit key, in characters.
const MAX_KEY_CHARS: usize = 1024;

/// Replace `range` of the note's text with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub range: Range<usize>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NewValue {
    Empty,
    Bool(bool),
    /// Must be a valid YAML number; written as given.
    Number(String),
    /// Any single-line text. Dates and date-times are passed as text.
    Text(String),
    List(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// The block is invalid (PROP-06) or the value is read-only (PROP-05).
    NotEditable,
    /// Another property in this note already has that key (exact match).
    KeyTaken,
    /// Empty, multi-line, or otherwise unusable as a key or value.
    BadInput,
    /// The result failed the check below; nothing should be written.
    Unsafe,
}

/// Sets property `index` to `value`. `Ok(None)` when the note already says
/// this (FILE-03: no edit, no undo step).
pub fn set_value(
    text: &str,
    block: &Block,
    index: usize,
    value: &NewValue,
) -> Result<Option<Splice>, EditError> {
    let prop = editable(text, block, index)?;
    if already_says(&prop.value, value) {
        return Ok(None);
    }
    check_value(value)?;
    let splice = value_splice(text, block.newline, prop, value);
    verify(text, Some(block), &splice, Expect::Value { index, value })?;
    Ok(Some(splice))
}

/// Renames property `index`, changing only its key's bytes. `Ok(None)` when
/// it already has that key. A read-only value keeps its bytes, so it can be
/// renamed too (PROP-01's row menu), but a key given twice or a complex key
/// can't: which entry a name means isn't clear.
pub fn rename_key(
    text: &str,
    block: &Block,
    index: usize,
    new_key: &str,
) -> Result<Option<Splice>, EditError> {
    current(text, block)?;
    let prop = block
        .props
        .get(index)
        .filter(|p| {
            !matches!(
                p.read_only,
                Some(ReadOnly::DuplicateKey | ReadOnly::ComplexKey)
            )
        })
        .ok_or(EditError::NotEditable)?;
    if prop.key == new_key {
        return Ok(None);
    }
    let written = written_key(new_key)?;
    if block.props.iter().any(|p| p.key == new_key) {
        return Err(EditError::KeyTaken);
    }
    let splice = Splice {
        range: prop.key_span.clone(),
        text: written,
    };
    let expect = Expect::Key {
        index,
        key: new_key,
    };
    verify(text, Some(block), &splice, expect)?;
    Ok(Some(splice))
}

/// Removes property `index`'s whole entry. Read-only rows can be removed too
/// (PROP-01's row menu). Removing the last property removes the block, unless
/// comments remain in it (§20).
pub fn remove(text: &str, block: &Block, index: usize) -> Result<Splice, EditError> {
    current(text, block)?;
    let prop = block.props.get(index).ok_or(EditError::NotEditable)?;
    let entry = prop.entry_span.clone();
    let others_remain = block.props.len() > 1
        || !text[block.body.start..entry.start].trim().is_empty()
        || !text[entry.end..block.body.end].trim().is_empty();
    let (splice, expect) = if others_remain {
        let splice = Splice {
            range: entry,
            text: String::new(),
        };
        (splice, Expect::Removed { index })
    } else {
        let splice = Splice {
            range: block.span.clone(),
            text: String::new(),
        };
        (splice, Expect::BlockRemoved)
    };
    verify(text, Some(block), &splice, expect)?;
    Ok(splice)
}

/// Adds a property as the last key in the block. With `Parsed::None`, this is
/// PROP-05's first property.
pub fn add(text: &str, parsed: &Parsed, key: &str, value: &NewValue) -> Result<Splice, EditError> {
    let block = match parsed {
        Parsed::Invalid { .. } => return Err(EditError::NotEditable),
        Parsed::Block(block) => {
            current(text, block)?;
            Some(block)
        }
        Parsed::None if parse(text) != Parsed::None => return Err(EditError::NotEditable),
        Parsed::None => None,
    };
    let written = written_key(key)?;
    check_value(value)?;
    if block.is_some_and(|b| b.props.iter().any(|p| p.key == key)) {
        return Err(EditError::KeyTaken);
    }
    let splice = match block {
        Some(block) => {
            let indent = block.props.last().map_or("", |p| key_indent(text, p));
            Splice {
                range: block.body.end..block.body.end,
                text: entry_lines(&written, value, indent, block.newline),
            }
        }
        None => {
            let at = if text.starts_with(BOM) { BOM.len() } else { 0 };
            let nl = first_line_ending(text);
            Splice {
                range: at..at,
                text: format!("---{nl}{}---{nl}", entry_lines(&written, value, "", nl)),
            }
        }
    };
    verify(text, block, &splice, Expect::Added { key, value })?;
    Ok(splice)
}

pub fn apply(text: &str, splice: &Splice) -> String {
    let mut out = String::with_capacity(text.len() + splice.text.len());
    out.push_str(&text[..splice.range.start]);
    out.push_str(&splice.text);
    out.push_str(&text[splice.range.end..]);
    out
}

/// Refuses a `block` that isn't what `text` holds now, so its spans can be
/// trusted.
fn current(text: &str, block: &Block) -> Result<(), EditError> {
    match parse(text) {
        Parsed::Block(now) if now == *block => Ok(()),
        _ => Err(EditError::NotEditable),
    }
}

/// Property `index`, if its key and value can be changed.
fn editable<'a>(text: &str, block: &'a Block, index: usize) -> Result<&'a Prop, EditError> {
    current(text, block)?;
    block
        .props
        .get(index)
        .filter(|p| p.read_only.is_none())
        .ok_or(EditError::NotEditable)
}

/// A line break of any kind: GTK breaks lines at U+2029, and YAML 1.1 readers
/// at U+0085 and U+2028.
pub fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// `s` has no line break of any kind ([`is_line_break`]): the rule for what a
/// property's key or value may hold.
pub fn is_single_line(s: &str) -> bool {
    !s.contains(is_line_break)
}

/// Whether `value` can be written.
fn check_value(value: &NewValue) -> Result<(), EditError> {
    let usable = match value {
        NewValue::Empty | NewValue::Bool(_) => true,
        NewValue::Number(n) => NUMBER_RE.is_match(n),
        NewValue::Text(s) => is_single_line(s),
        NewValue::List(items) => items.iter().all(|s| is_single_line(s)),
    };
    usable.then_some(()).ok_or(EditError::BadInput)
}

/// Whether the note's `old` value is already `new`.
fn already_says(old: &Value, new: &NewValue) -> bool {
    match (old, new) {
        (Value::Empty, NewValue::Empty) => true,
        (Value::Empty, NewValue::List(items)) => items.is_empty(),
        (Value::Bool(a), NewValue::Bool(b)) => a == b,
        (Value::Number(a), NewValue::Number(b)) | (Value::Text(a), NewValue::Text(b)) => a == b,
        (Value::List { items: a, .. }, NewValue::List(b)) => a == b,
        _ => false,
    }
}

/// Whether a value read from the note is the `want` that was written.
fn reads_back(got: &Value, want: &NewValue) -> bool {
    match want {
        NewValue::List(items) if items.is_empty() => *got == Value::Empty,
        NewValue::Empty => *got == Value::Empty,
        _ => already_says(got, want),
    }
}

/// Where a scalar is being written, which decides what can stay plain.
#[derive(Clone, Copy)]
enum Context {
    Value,
    BlockItem,
    FlowItem,
    Key,
}

/// `s` as YAML: plain when that's safe, otherwise double-quoted.
fn scalar(s: &str, context: Context) -> String {
    if plain_is_safe(s, context) {
        s.to_string()
    } else {
        quoted(s)
    }
}

/// Whether `s`, written plain, is a string that reads back as itself.
fn plain_is_safe(s: &str, context: Context) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let second = chars.next();
    let indicator = match first {
        ',' | '[' | ']' | '{' | '}' | '#' | '&' | '*' | '!' | '|' | '>' | '\'' | '"' | '%'
        | '@' | '`' => true,
        '-' | '?' | ':' => matches!(second, None | Some(' ')),
        _ => false,
    };
    // libyaml reads `?x` in a flow list as a map and refuses `:x`.
    let flow_clash = matches!(context, Context::FlowItem)
        && (s.contains([',', '[', ']', '{', '}']) || matches!(first, '?' | ':'));
    !indicator
        && !flow_clash
        && !s.starts_with("---")
        && !s.starts_with("...")
        && s.trim_matches(' ') == s
        && s.chars().all(|c| printable(c) && c != '\t')
        && matches!(plain_scalar(s), Value::Text(_))
        && plain_reads_back(s, context)
}

/// Asks the parser itself: `: `, ` #` and a trailing `:` all fail here.
fn plain_reads_back(s: &str, context: Context) -> bool {
    let doc = match context {
        Context::Value => format!("---\nk: {s}\n---\n"),
        Context::BlockItem => format!("---\nk:\n  - {s}\n---\n"),
        Context::FlowItem => format!("---\nk: [{s}, z]\n---\n"),
        Context::Key => format!("---\n{s}: 1\n---\n"),
    };
    let Parsed::Block(block) = parse(&doc) else {
        return false;
    };
    let [prop] = block.props.as_slice() else {
        return false;
    };
    match (context, &prop.value) {
        (Context::Value, Value::Text(got)) => got == s,
        (Context::BlockItem, Value::List { items, .. }) => items == &[s],
        (Context::FlowItem, Value::List { items, .. }) => items == &[s, "z"],
        (Context::Key, Value::Number(_)) => prop.key == s && prop.read_only.is_none(),
        _ => false,
    }
}

/// YAML's printable characters, without the byte order mark.
fn printable(c: char) -> bool {
    matches!(c, '\t' | ' '..='~' | '\u{a0}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
        && c != '\u{feff}'
}

/// `s` double-quoted, with YAML escapes.
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            c if printable(c) => out.push(c),
            c if u32::from(c) <= 0xff => out.push_str(&format!("\\x{:02X}", u32::from(c))),
            c => out.push_str(&format!("\\u{:04X}", u32::from(c))),
        }
    }
    out.push('"');
    out
}

/// Why a property's name can't be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyProblem {
    /// Nothing, or only blanks.
    Empty,
    /// Holds a line break ([`is_line_break`]).
    LineBreak,
    /// `<<` is a merge for YAML 1.1 readers, not a name.
    Reserved,
    /// Over [`MAX_KEY_CHARS`] characters.
    TooLong,
}

/// What stops `key` from being a property's name, if anything. The rule for
/// `add_property` and `rename_key`, and for the rename popover to explain.
pub fn key_problem(key: &str) -> Option<KeyProblem> {
    if key.trim().is_empty() {
        Some(KeyProblem::Empty)
    } else if !is_single_line(key) {
        Some(KeyProblem::LineBreak)
    } else if key == "<<" {
        Some(KeyProblem::Reserved)
    } else if key.chars().count() > MAX_KEY_CHARS {
        Some(KeyProblem::TooLong)
    } else {
        None
    }
}

/// `key` as it will be written, or why it can't be one.
fn written_key(key: &str) -> Result<String, EditError> {
    if key_problem(key).is_some() {
        return Err(EditError::BadInput);
    }
    let written = scalar(key, Context::Key);
    // Quoting can make a key longer than it was typed.
    if written.chars().count() > MAX_KEY_CHARS {
        return Err(EditError::BadInput);
    }
    Ok(written)
}

/// The scalar text of a value that isn't a list. `None` writes nothing.
fn written_scalar(value: &NewValue) -> Option<String> {
    match value {
        NewValue::Empty | NewValue::List(_) => None,
        NewValue::Bool(b) => Some(b.to_string()),
        NewValue::Number(n) => Some(n.clone()),
        NewValue::Text(s) => Some(scalar(s, Context::Value)),
    }
}

/// The spaces at the start of a property's line. An explicit key's `? ` isn't
/// part of them.
fn key_indent<'a>(text: &'a str, prop: &Prop) -> &'a str {
    let before_key = &text[prop.entry_span.start..prop.key_span.start];
    &before_key[..before_key.len() - before_key.trim_start_matches(' ').len()]
}

/// `items` as new block-style lines, joined by `nl` with no final line ending.
fn item_lines(items: &[String], indent: &str, nl: &str) -> String {
    items
        .iter()
        .map(|item| format!("{indent}  - {}", scalar(item, Context::BlockItem)))
        .collect::<Vec<_>>()
        .join(nl)
}

/// A whole new entry, ending with a line ending.
fn entry_lines(key: &str, value: &NewValue, indent: &str, nl: &str) -> String {
    match value {
        NewValue::List(items) if !items.is_empty() => {
            let lines = item_lines(items, indent, nl);
            format!("{indent}{key}:{nl}{lines}{nl}")
        }
        _ => match written_scalar(value) {
            Some(v) => format!("{indent}{key}: {v}{nl}"),
            None => format!("{indent}{key}:{nl}"),
        },
    }
}

/// The note's first line ending, or `\n` if it has none.
fn first_line_ending(text: &str) -> &'static str {
    text.find(['\n', '\r'])
        .map_or("\n", |i| newline(&text[i..]))
}

/// The first byte at or after `i` that ends its line.
fn line_end(text: &str, i: usize) -> usize {
    text[i..].find(['\n', '\r']).map_or(text.len(), |n| i + n)
}

/// The start of the line holding `i`.
fn line_start(text: &str, i: usize) -> usize {
    text[..i].rfind(['\n', '\r']).map_or(0, |n| n + 1)
}

/// `s` without the line ending at its end.
fn without_last_break(s: &str) -> &str {
    s.strip_suffix("\r\n")
        .or_else(|| s.strip_suffix(['\n', '\r']))
        .unwrap_or(s)
}

/// Where a property's value sits around its key's line.
struct Layout<'a> {
    /// Just after the key's `:`.
    colon_end: usize,
    /// The value starts on a later line than its key.
    later_line: bool,
    /// The end of the value's last line, before its line ending.
    end: usize,
    /// What follows the value on its last line: spaces and a comment.
    rest: &'a str,
}

impl<'a> Layout<'a> {
    fn of(text: &'a str, prop: &Prop) -> Layout<'a> {
        // Editable properties have the `:` on the key's line, after spaces.
        let colon = text[prop.key_span.end..].find(':').unwrap_or(0);
        let colon_end = prop.key_span.end + colon + 1;
        let span = &prop.value_span;
        let end = line_end(text, span.end);
        Layout {
            colon_end,
            later_line: text[colon_end..span.start].contains(['\n', '\r']),
            end,
            rest: &text[span.end..end],
        }
    }

    /// For a value on a later line: what's kept from the `:` up to the
    /// value's line, which is the rest of the key's line and any comment
    /// lines, without a final line ending.
    fn kept_above(&self, text: &'a str, prop: &Prop) -> &'a str {
        let start = line_start(text, prop.value_span.start);
        without_last_break(&text[self.colon_end..start])
    }
}

/// The splice that gives `prop` the value `value`.
fn value_splice(text: &str, nl: &str, prop: &Prop, value: &NewValue) -> Splice {
    match (value, &prop.value) {
        (NewValue::List(new), Value::List { items, style }) if !new.is_empty() => {
            rewrite_items(text, nl, prop, items, new, *style)
        }
        (NewValue::List(new), _) if !new.is_empty() => new_block_list(text, nl, prop, new),
        _ => scalar_splice(text, nl, prop, written_scalar(value)),
    }
}

/// Writes a scalar, or nothing when `written` is `None`.
fn scalar_splice(text: &str, nl: &str, prop: &Prop, written: Option<String>) -> Splice {
    let layout = Layout::of(text, prop);
    let span = prop.value_span.clone();
    let was_list = matches!(prop.value, Value::List { .. });
    match written {
        Some(v) if !layout.later_line && span.is_empty() => Splice {
            range: span,
            text: format!(" {v}"),
        },
        Some(v) if !layout.later_line || !was_list => Splice {
            range: span,
            text: v,
        },
        None if !layout.later_line => Splice {
            range: layout.colon_end..span.end,
            text: String::new(),
        },
        written => {
            // The value's lines go. The scalar joins the key's line, and
            // every comment stays on a line of its own.
            let mut out = written.map_or(String::new(), |v| format!(" {v}"));
            out.push_str(layout.kept_above(text, prop));
            if !layout.rest.trim().is_empty() {
                out.push_str(nl);
                out.push_str(&text[line_start(text, span.start)..span.start]);
                out.push_str(layout.rest.trim_start());
            }
            Splice {
                range: layout.colon_end..layout.end,
                text: out,
            }
        }
    }
}

/// Writes a new block-style list over a scalar or an empty value.
fn new_block_list(text: &str, nl: &str, prop: &Prop, items: &[String]) -> Splice {
    let layout = Layout::of(text, prop);
    let lines = item_lines(items, key_indent(text, prop), nl);
    let out = if layout.later_line {
        // The value's comment keeps a line of its own, above the items: on
        // an item's line it would make the new list read-only.
        let above = layout.kept_above(text, prop);
        let comment = layout.rest.trim_start();
        if comment.is_empty() {
            format!("{above}{nl}{lines}")
        } else {
            let start = prop.value_span.start;
            let indent = &text[line_start(text, start)..start];
            format!("{above}{nl}{indent}{comment}{nl}{lines}")
        }
    } else {
        // A tab after the `:` would make the block invalid (see `parse`).
        let gap = layout.rest.len() - layout.rest.trim_start().len();
        let rest = if layout.rest[..gap].contains('\t') {
            let comment = layout.rest.trim_start();
            if comment.is_empty() {
                String::new()
            } else {
                format!(" {comment}")
            }
        } else {
            layout.rest.to_string()
        };
        format!("{rest}{nl}{lines}")
    };
    Splice {
        range: layout.colon_end..layout.end,
        text: out,
    }
}

/// Rewrites an existing list in its own style. Items that stay keep their
/// bytes, and so do the separators between items that stay neighbours.
fn rewrite_items(
    text: &str,
    nl: &str,
    prop: &Prop,
    old: &[String],
    new: &[String],
    style: ListStyle,
) -> Splice {
    let spans = &prop.item_spans;
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else {
        // Only an empty flow list has no items.
        let items: Vec<String> = new.iter().map(|s| scalar(s, Context::FlowItem)).collect();
        return Splice {
            range: prop.value_span.clone(),
            text: format!("[{}]", items.join(", ")),
        };
    };
    let block = style == ListStyle::Block;
    let context = if block {
        Context::BlockItem
    } else {
        Context::FlowItem
    };
    let (range_end, rest) = if block {
        let layout = Layout::of(text, prop);
        (layout.end, layout.rest)
    } else {
        (last.end, "")
    };
    let separator = if block {
        block_separator(text, nl, prop)
    } else {
        flow_separator(text, spans)
    };

    let slot = item_slots(old, new);
    let mut out = String::new();
    for (j, item) in new.iter().enumerate() {
        if j > 0 {
            match (slot[j - 1], slot[j]) {
                (Some(a), Some(b)) if b == a + 1 => {
                    out.push_str(&text[spans[a].end..spans[b].start]);
                }
                _ => out.push_str(&separator),
            }
        }
        // An item the list already holds keeps its quoting, even if it moved.
        let same = slot[j].filter(|&a| old[a] == *item);
        let written = match same.or_else(|| old.iter().position(|o| o == item)) {
            Some(a) => text[spans[a].clone()].to_string(),
            None => scalar(item, context),
        };
        // An empty item's span sits right after its dash.
        let before = if j == 0 { &text[..first.start] } else { &out };
        if block && before.ends_with('-') && !written.is_empty() {
            out.push(' ');
        }
        out.push_str(&written);
        // Spaces after the last item stay with it, and go if it goes.
        if slot[j] == Some(old.len() - 1) {
            out.push_str(rest);
        }
    }
    narrowed(text, first.start..range_end, out)
}

/// For each new item, the old item whose place it takes: the common start and
/// end of the two lists, then the items in between, in order.
fn item_slots(old: &[String], new: &[String]) -> Vec<Option<usize>> {
    let (n, m) = (old.len(), new.len());
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let paired = start + (n - start - end).min(m - start - end);
    (0..m)
        .map(|j| {
            if j >= m - end {
                Some(j + n - m)
            } else {
                (j < paired).then_some(j)
            }
        })
        .collect()
}

/// What goes between two block items: a new line with the list's own
/// indentation and spacing after the dash.
fn block_separator(text: &str, nl: &str, prop: &Prop) -> String {
    let dash = prop.value_span.start;
    let indent = &text[line_start(text, dash)..dash];
    let gap = prop
        .item_spans
        .first()
        .map_or("", |first| text.get(dash + 1..first.start).unwrap_or(""));
    let spacing = if !gap.is_empty() && gap.trim_matches(' ').is_empty() {
        gap
    } else {
        " "
    };
    format!("{nl}{indent}-{spacing}")
}

/// What goes between two flow items: the list's first separator, when it's on
/// one line.
fn flow_separator(text: &str, spans: &[Range<usize>]) -> String {
    match spans {
        [a, b, ..] if !text[a.end..b.start].contains(['\n', '\r']) => {
            text[a.end..b.start].to_string()
        }
        _ => ", ".to_string(),
    }
}

/// The splice of `range` to `new`, without the bytes they share at each end.
fn narrowed(text: &str, range: Range<usize>, new: String) -> Splice {
    let old = &text[range.clone()];
    let start: usize = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    let room = old.len().min(new.len()) - start;
    let mut end = 0;
    for (a, b) in old.chars().rev().zip(new.chars().rev()) {
        if a != b || end + a.len_utf8() > room {
            break;
        }
        end += a.len_utf8();
    }
    Splice {
        range: range.start + start..range.end - end,
        text: new[start..new.len() - end].to_string(),
    }
}

/// What an edit promised to do.
#[derive(Clone, Copy, Debug)]
enum Expect<'a> {
    Value { index: usize, value: &'a NewValue },
    Key { index: usize, key: &'a str },
    Removed { index: usize },
    BlockRemoved,
    Added { key: &'a str, value: &'a NewValue },
}

/// The safety check of PROP-05: applies `splice` to a copy and confirms that
/// it touched only what `expect` promised, the note still parses, nothing
/// outside the block changed, every other property is the same to the byte
/// and means the same, and the edited one reads back as requested. `before` is
/// `None` when the note has no block yet.
fn verify(
    text: &str,
    before: Option<&Block>,
    splice: &Splice,
    expect: Expect,
) -> Result<(), EditError> {
    let new = apply(text, splice);
    let (head, tail) = before.map_or((splice.range.start, splice.range.start), |b| {
        (b.span.start, b.span.end)
    });
    let safe = if matches!(expect, Expect::BlockRemoved) {
        before.is_some_and(|b| removes_whole_block(text, b, &splice.range))
            && parse(&new) == Parsed::None
            && new == format!("{}{}", &text[..head], &text[tail..])
    } else if let Parsed::Block(after) = parse(&new) {
        new[..after.span.start] == text[..head]
            && new[after.span.end..] == text[tail..]
            && Comparison::new(text, before, &new, &after).is_some_and(|c| c.keeps(splice, expect))
    } else {
        false
    };
    safe.then_some(()).ok_or(EditError::Unsafe)
}

/// §20: the whole block goes only with its last property, and only when no
/// comment remains in it.
fn removes_whole_block(text: &str, block: &Block, range: &Range<usize>) -> bool {
    let [prop] = block.props.as_slice() else {
        return false;
    };
    *range == block.span
        && text[block.body.start..prop.entry_span.start]
            .trim()
            .is_empty()
        && text[prop.entry_span.end..block.body.end].trim().is_empty()
}

/// The comments in `region` of `text`, which holds `prop`. Outside its key
/// and value an entry holds only separators, spaces and comments.
fn comments<'a>(text: &'a str, prop: &Prop, region: Range<usize>) -> Option<Vec<&'a str>> {
    let before = text.get(prop.key_span.end..prop.value_span.start)?;
    let after = text.get(prop.value_span.end..region.end)?;
    let lines = before.split(['\n', '\r']).chain(after.split(['\n', '\r']));
    Some(lines.filter_map(|l| l.find('#').map(|i| &l[i..])).collect())
}

/// A note before and after an edit.
struct Comparison<'a> {
    text: &'a str,
    new_text: &'a str,
    /// The block's body before the edit, if it had a block.
    body: Option<Range<usize>>,
    old: &'a [Prop],
    new: &'a [Prop],
    /// What each property's key and value mean, before and after.
    old_meanings: Vec<(usize, usize)>,
    new_meanings: Vec<(usize, usize)>,
}

impl<'a> Comparison<'a> {
    fn new(
        text: &'a str,
        before: Option<&'a Block>,
        new_text: &'a str,
        after: &'a Block,
    ) -> Option<Comparison<'a>> {
        let old = before.map_or(&[][..], |b| b.props.as_slice());
        let mut meanings = Meanings::default();
        let old_body = before.map_or("", |b| &text[b.body.clone()]);
        let old_meanings = meanings.entries(old_body)?;
        let new_meanings = meanings.entries(&new_text[after.body.clone()])?;
        if old_meanings.len() != old.len() || new_meanings.len() != after.props.len() {
            return None;
        }
        Some(Comparison {
            text,
            new_text,
            body: before.map(|b| b.body.clone()),
            old,
            new: &after.props,
            old_meanings,
            new_meanings,
        })
    }

    /// Whether old property `i` is new property `j`, unchanged. `removed` is
    /// the key of a removed property: another occurrence of it stops being a
    /// duplicate, so its value and read-only state are allowed to appear.
    fn unchanged(&self, i: usize, j: usize, removed: Option<&str>) -> bool {
        let (a, b) = (&self.old[i], &self.new[j]);
        let survivor = removed == Some(a.key.as_str());
        let same_fields = a.value == b.value && a.read_only == b.read_only;
        let same_meaning = self.old_meanings[i] == self.new_meanings[j];
        a.key == b.key
            && (survivor || (same_fields && same_meaning))
            && self.text[a.entry_span.clone()] == self.new_text[b.entry_span.clone()]
    }

    /// Whether every property but `edited` is unchanged, in the same place.
    fn others_unchanged(&self, edited: usize) -> bool {
        self.old.len() == self.new.len()
            && (0..self.old.len()).all(|i| i == edited || self.unchanged(i, i, None))
    }

    /// Whether the edit stayed inside old property `a`'s entry, which is new
    /// property `b` now, and kept the entry's comments.
    fn inside_entry(&self, a: &Prop, b: &Prop, range: &Range<usize>) -> bool {
        let entry = &a.entry_span;
        if range.start < entry.start || entry.end < range.end {
            return false;
        }
        // The splice is inside the entry, so the entry took all of the change.
        let new_end = entry.end + self.new_text.len() - self.text.len();
        let old = comments(self.text, a, entry.clone());
        old.is_some() && old == comments(self.new_text, b, b.entry_span.start..new_end)
    }

    /// Whether the note changed in exactly the promised way.
    fn keeps(&self, splice: &Splice, expect: Expect) -> bool {
        let range = &splice.range;
        match expect {
            Expect::Value { index, value } => {
                let (Some(a), Some(b)) = (self.old.get(index), self.new.get(index)) else {
                    return false;
                };
                let style_kept = match (&a.value, &b.value) {
                    (Value::List { style: x, .. }, Value::List { style: y, .. }) => x == y,
                    _ => true,
                };
                self.others_unchanged(index)
                    && a.key == b.key
                    && self.text[a.key_span.clone()] == self.new_text[b.key_span.clone()]
                    && b.read_only.is_none()
                    && style_kept
                    && reads_back(&b.value, value)
                    && self.inside_entry(a, b, range)
            }
            Expect::Key { index, key } => {
                let (Some(a), Some(b)) = (self.old.get(index), self.new.get(index)) else {
                    return false;
                };
                self.others_unchanged(index)
                    && b.key == key
                    && a.value == b.value
                    && a.raw == b.raw
                    && a.read_only == b.read_only
                    && self.inside_entry(a, b, range)
            }
            Expect::Removed { index } => {
                let Some(gone) = self.old.get(index) else {
                    return false;
                };
                let kept = (0..self.old.len()).filter(|&i| i != index);
                *range == gone.entry_span
                    && self.old.len() == self.new.len() + 1
                    && kept
                        .enumerate()
                        .all(|(j, i)| self.unchanged(i, j, Some(gone.key.as_str())))
            }
            Expect::Added { key, value } => {
                let Some(last) = self.new.last() else {
                    return false;
                };
                let at = match &self.body {
                    Some(body) => body.end,
                    None if self.text.starts_with(BOM) => BOM.len(),
                    None => 0,
                };
                *range == (at..at)
                    && self.new.len() == self.old.len() + 1
                    && (0..self.old.len()).all(|i| self.unchanged(i, i, None))
                    && last.key == key
                    && last.read_only.is_none()
                    && reads_back(&last.value, value)
            }
            Expect::BlockRemoved => false,
        }
    }
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
