//! The YAML walk behind [`super::parse`]: `saphyr_parser`'s events and source
//! markers, turned into properties with exact byte spans.
//!
//! The markers need correcting in a few places, all pinned by the tests:
//! - they count characters, not bytes
//! - a quoted scalar's or flow collection's end runs on over trailing spaces
//!   and a comment
//! - an empty mapping value sits at the end of its key, before the `:`
//! - an un-indented block sequence starts at its first item, after the `-`
//! - a block scalar's end runs on over trailing blank lines

use super::{ListStyle, Prop, ReadOnly, Value, plain_scalar};
use saphyr_parser::{Event, Parser, ScalarStyle, Span};
use std::borrow::Cow;
use std::collections::HashMap;
use std::iter::Peekable;
use std::ops::Range;
use std::vec::IntoIter;

/// Front matter bigger than this is refused.
const MAX_BYTES: usize = 64 * 1024;
/// Deeper nesting than this is refused. It also bounds the recursion in
/// [`Walk::node`].
const MAX_DEPTH: usize = 64;

/// The properties of the YAML in `body`, or `None` when PROP-06 applies.
pub(super) fn props(text: &str, body: Range<usize>) -> Option<Vec<Prop>> {
    let yaml = &text[body.clone()];
    if yaml.len() > MAX_BYTES {
        return None;
    }
    let events = events(yaml)?;
    let chars = yaml
        .char_indices()
        .map(|(i, _)| body.start + i)
        .chain([body.end])
        .collect();
    Walk {
        text,
        body,
        chars,
        events: events.into_iter().peekable(),
        anchors: HashMap::new(),
    }
    .document()
}

/// All of the YAML's events, or `None` if it's invalid or nests too deep.
/// The parser doesn't recurse, and this stops at the first level too deep.
fn events(yaml: &str) -> Option<Vec<(Event<'_>, Span)>> {
    let mut depth = 0usize;
    let mut out = Vec::new();
    for event in Parser::new_from_str(yaml) {
        let event = event.ok()?;
        match event.0 {
            Event::SequenceStart(..) | Event::MappingStart(..) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return None;
                }
            }
            Event::SequenceEnd | Event::MappingEnd => depth = depth.saturating_sub(1),
            _ => {}
        }
        out.push(event);
    }
    Some(out)
}

/// What YAML nodes mean, with aliases resolved. Nodes that mean the same get
/// the same id, across every document read by one `Meanings`, so an alias is
/// no bigger than its id however often it's repeated.
#[derive(Default)]
pub(super) struct Meanings {
    ids: HashMap<Meaning, usize>,
}

#[derive(PartialEq, Eq, Hash)]
enum Meaning {
    Scalar {
        text: String,
        plain: bool,
        tag: Option<String>,
    },
    Seq {
        items: Vec<usize>,
        tag: Option<String>,
    },
    Map {
        items: Vec<usize>,
        tag: Option<String>,
    },
    /// An alias inside the node it refers to.
    Cycle,
}

impl Meanings {
    /// The meaning of each top-level entry's key and value, in file order and
    /// with a key given twice listed twice. `None` unless `yaml` is a block
    /// [`Walk::document`] accepts.
    pub(super) fn entries(&mut self, yaml: &str) -> Option<Vec<(usize, usize)>> {
        let mut events = events(yaml)?.into_iter().map(|(event, _)| event);
        let mut anchors = HashMap::new();
        matches!(events.next()?, Event::StreamStart).then_some(())?;
        match events.next()? {
            Event::StreamEnd => return Some(Vec::new()),
            Event::DocumentStart(_) => {}
            _ => return None,
        }
        matches!(events.next()?, Event::MappingStart(..)).then_some(())?;
        let mut entries = Vec::new();
        loop {
            let event = events.next()?;
            if matches!(event, Event::MappingEnd) {
                return Some(entries);
            }
            let key = self.node(event, &mut events, &mut anchors)?;
            let event = events.next()?;
            let value = self.node(event, &mut events, &mut anchors)?;
            entries.push((key, value));
        }
    }

    /// The meaning of the node opening with `event`. [`events`] has already
    /// bounded the depth of this recursion.
    fn node<'a>(
        &mut self,
        event: Event<'a>,
        events: &mut impl Iterator<Item = Event<'a>>,
        anchors: &mut HashMap<usize, usize>,
    ) -> Option<usize> {
        let tag_name = |tag: Option<Cow<'_, saphyr_parser::Tag>>| tag.map(|t| format!("{t:?}"));
        let (meaning, anchor) = match event {
            Event::Alias(id) => {
                return Some(match anchors.get(&id) {
                    Some(&meaning) => meaning,
                    None => self.id(Meaning::Cycle),
                });
            }
            Event::Scalar(text, style, anchor, tag) => {
                let meaning = Meaning::Scalar {
                    text: text.into_owned(),
                    plain: style == ScalarStyle::Plain,
                    tag: tag_name(tag),
                };
                (meaning, anchor)
            }
            Event::SequenceStart(anchor, tag) => {
                let mut items = Vec::new();
                loop {
                    let event = events.next()?;
                    if matches!(event, Event::SequenceEnd) {
                        break;
                    }
                    items.push(self.node(event, events, anchors)?);
                }
                let tag = tag_name(tag);
                (Meaning::Seq { items, tag }, anchor)
            }
            Event::MappingStart(anchor, tag) => {
                let mut items = Vec::new();
                loop {
                    let event = events.next()?;
                    if matches!(event, Event::MappingEnd) {
                        break;
                    }
                    items.push(self.node(event, events, anchors)?);
                }
                let tag = tag_name(tag);
                (Meaning::Map { items, tag }, anchor)
            }
            _ => return None,
        };
        let id = self.id(meaning);
        if anchor != 0 {
            anchors.insert(anchor, id);
        }
        Some(id)
    }

    fn id(&mut self, meaning: Meaning) -> usize {
        let next = self.ids.len();
        *self.ids.entry(meaning).or_insert(next)
    }
}

/// One YAML node. `span` is in the note's bytes, ending at the node's last
/// character. In [`Kind`], `tagged` means it carries an anchor or a tag.
struct Node<'a> {
    span: Range<usize>,
    kind: Kind<'a>,
    shape: Shape,
}

/// What the index reads of a node: a string for a scalar that is one (or an
/// integer), a sequence's scalars, nothing else. Kept for aliases to resolve.
#[derive(Clone)]
enum Shape {
    Scalar(Option<String>),
    List(Vec<Option<String>>),
    Other,
}

impl Shape {
    /// The [`Prop::index_value`] of a value of this shape.
    fn index_value(&self) -> Value {
        let keep = |s: &Option<String>| s.clone().filter(|s| !s.trim().is_empty());
        match self {
            Shape::Scalar(s) => keep(s).map_or(Value::Empty, Value::Text),
            Shape::List(items) => {
                let items: Vec<String> = items.iter().filter_map(keep).collect();
                if items.is_empty() {
                    Value::Empty
                } else {
                    Value::List {
                        items,
                        style: ListStyle::Flow,
                    }
                }
            }
            Shape::Other => Value::Empty,
        }
    }
}

/// A scalar's string for the index: any quoted or block string, a plain
/// string, a plain integer as the number it names. Floats, booleans and null
/// are not strings.
fn scalar_string(text: &str, style: ScalarStyle) -> Option<String> {
    if style != ScalarStyle::Plain {
        return Some(text.to_string());
    }
    match plain_scalar(text) {
        Value::Text(s) => Some(s),
        Value::Number(n) => integer(&n).map(|i| i.to_string()),
        _ => None,
    }
}

/// An integer in YAML 1.2's core schema: decimal, `0o` octal or `0x` hex.
fn integer(n: &str) -> Option<i64> {
    if let Some(o) = n.strip_prefix("0o") {
        i64::from_str_radix(o, 8).ok()
    } else if let Some(h) = n.strip_prefix("0x") {
        i64::from_str_radix(h, 16).ok()
    } else {
        n.parse().ok()
    }
}

enum Kind<'a> {
    Scalar {
        text: Cow<'a, str>,
        style: ScalarStyle,
        tagged: bool,
    },
    Alias,
    Seq {
        items: Vec<Node<'a>>,
        tagged: bool,
    },
    Map {
        tagged: bool,
        /// The entries' values, in order (keys aren't kept).
        values: Vec<Node<'a>>,
    },
}

impl Node<'_> {
    /// `key:` or `-` with nothing after it.
    fn is_empty_scalar(&self) -> bool {
        matches!(
            &self.kind,
            Kind::Scalar { text, style: ScalarStyle::Plain, tagged: false } if text.is_empty()
        )
    }
}

struct Walk<'a> {
    text: &'a str,
    body: Range<usize>,
    /// The note's byte offset of each character of the body, then its end.
    chars: Vec<usize>,
    events: Peekable<IntoIter<(Event<'a>, Span)>>,
    /// Each anchored node's shape, by the parser's anchor id.
    anchors: HashMap<usize, Shape>,
}

impl<'a> Walk<'a> {
    /// The whole stream: nothing at all (an empty map), or one block map.
    ///
    /// A flow map (`{a: 1}`) and a document closed by `...` are refused: both
    /// are valid YAML, but a key added on a new line at the end of the body
    /// wouldn't join the map, so they can't be edited surgically (PROP-05).
    fn document(&mut self) -> Option<Vec<Prop>> {
        matches!(self.events.next()?.0, Event::StreamStart).then_some(())?;
        match self.events.next()?.0 {
            // An empty stream holds only comments, blanks and `...` lines.
            Event::StreamEnd => {
                let mut lines = self.text[self.body.clone()].split(['\n', '\r']);
                return (!lines.any(|l| l.starts_with("..."))).then(Vec::new);
            }
            Event::DocumentStart(_) => {}
            _ => return None,
        }
        matches!(self.events.next()?.0, Event::MappingStart(..)).then_some(())?;
        let mut entries = Vec::new();
        loop {
            if let Some((Event::MappingEnd, span)) = self.events.peek() {
                if span.start.index() != span.end.index() {
                    return None;
                }
                self.events.next();
                break;
            }
            let key = self.node()?;
            let value = self.node()?;
            entries.push(self.prop(key, value)?);
        }
        let (end, span) = self.events.next()?;
        if !matches!(end, Event::DocumentEnd) || span.start.index() != span.end.index() {
            return None;
        }
        matches!(self.events.next()?.0, Event::StreamEnd).then_some(())?;
        separate_lines(&entries).then(|| mark_duplicates(entries))
    }

    /// Reads the next node and everything inside it.
    fn node(&mut self) -> Option<Node<'a>> {
        let (event, span) = self.events.next()?;
        let start = self.byte(span.start.index());
        let end = self.byte(span.end.index());
        Some(match event {
            Event::Scalar(text, style, anchor, tag) => {
                let tagged = anchor != 0 || tag.is_some();
                let end = self.scalar_end(start, end, style, text.is_empty() && !tagged);
                let shape = Shape::Scalar(scalar_string(&text, style));
                self.anchor(anchor, &shape);
                Node {
                    shape,
                    // An empty block scalar's marker is after its header.
                    span: start.min(end)..end,
                    kind: Kind::Scalar {
                        text,
                        style,
                        tagged,
                    },
                }
            }
            Event::Alias(id) => Node {
                span: start..self.trim_end(end),
                kind: Kind::Alias,
                shape: self.anchors.get(&id).cloned().unwrap_or(Shape::Other),
            },
            Event::SequenceStart(anchor, tag) => {
                let mut items = Vec::new();
                let mut last = start;
                let end = loop {
                    if let Some((Event::SequenceEnd, close)) = self.events.peek() {
                        let close = *close;
                        self.events.next();
                        break self.collection_end(close, last);
                    }
                    let item = self.node()?;
                    last = last.max(item.span.end);
                    items.push(item);
                };
                let shape = Shape::List(
                    items
                        .iter()
                        .map(|i| match &i.shape {
                            Shape::Scalar(s) => s.clone(),
                            _ => None,
                        })
                        .collect(),
                );
                self.anchor(anchor, &shape);
                Node {
                    shape,
                    span: start..end,
                    kind: Kind::Seq {
                        items,
                        tagged: anchor != 0 || tag.is_some(),
                    },
                }
            }
            Event::MappingStart(anchor, tag) => {
                let mut last = start;
                let mut values = Vec::new();
                let mut is_key = true;
                let end = loop {
                    if let Some((Event::MappingEnd, close)) = self.events.peek() {
                        let close = *close;
                        self.events.next();
                        break self.collection_end(close, last);
                    }
                    let node = self.node()?;
                    last = last.max(node.span.end);
                    if !is_key {
                        values.push(node);
                    }
                    is_key = !is_key;
                };
                self.anchor(anchor, &Shape::Other);
                Node {
                    shape: Shape::Other,
                    span: start..end,
                    kind: Kind::Map {
                        tagged: anchor != 0 || tag.is_some(),
                        values,
                    },
                }
            }
            _ => return None,
        })
    }

    /// Remembers an anchored node's shape for the aliases that follow.
    fn anchor(&mut self, anchor: usize, shape: &Shape) {
        if anchor != 0 {
            self.anchors.insert(anchor, shape.clone());
        }
    }

    /// The note's byte offset of a marker's character index.
    fn byte(&self, index: usize) -> usize {
        self.chars[index.min(self.chars.len() - 1)]
    }

    fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    /// `end`, moved back over any spaces and line breaks.
    fn trim_end(&self, mut end: usize) -> usize {
        while end > self.body.start && matches!(self.bytes()[end - 1], b' ' | b'\t' | b'\n' | b'\r')
        {
            end -= 1;
        }
        end
    }

    /// Where a scalar's text really ends. `bare` is a scalar with no text
    /// and no anchor or tag.
    fn scalar_end(&self, start: usize, end: usize, style: ScalarStyle, bare: bool) -> usize {
        match style {
            ScalarStyle::SingleQuoted | ScalarStyle::DoubleQuoted => {
                self.closing_quote(self.after_properties(start))
            }
            ScalarStyle::Plain if bare => {
                // A mapping's empty value is marked before its `:`, a
                // sequence's empty item after its `-`.
                let colon = self.skip_spaces(start);
                if self.bytes().get(colon) == Some(&b':') {
                    colon + 1
                } else {
                    start
                }
            }
            _ => self.trim_end(end),
        }
    }

    /// The end of a collection: its closing bracket, when it has one, or
    /// `last`, the end of its last child.
    fn collection_end(&self, close: Span, last: usize) -> usize {
        let at = self.byte(close.start.index());
        let flow = close.start.index() != close.end.index()
            && matches!(self.bytes().get(at), Some(b']' | b'}'));
        if flow { at + 1 } else { last }
    }

    fn skip_spaces(&self, mut i: usize) -> usize {
        while i < self.body.end && matches!(self.bytes()[i], b' ' | b'\t') {
            i += 1;
        }
        i
    }

    /// The next byte from `i` that isn't a space, a line break or a comment.
    fn skip_blank(&self, mut i: usize) -> usize {
        while i < self.body.end {
            match self.bytes()[i] {
                b' ' | b'\t' | b'\n' | b'\r' => i += 1,
                b'#' => i = self.line_end(i),
                _ => break,
            }
        }
        i
    }

    /// The first byte at or after `i` that ends its line.
    fn line_end(&self, i: usize) -> usize {
        self.text[i..self.body.end]
            .find(['\n', '\r'])
            .map_or(self.body.end, |n| i + n)
    }

    /// The start of the line after the one holding `i`.
    fn next_line(&self, i: usize) -> usize {
        let end = self.line_end(i);
        let rest = &self.text[end..self.body.end];
        end + if rest.starts_with("\r\n") {
            2
        } else {
            usize::from(!rest.is_empty())
        }
    }

    /// The start of the line holding `i`.
    fn line_start(&self, i: usize) -> usize {
        self.text[self.body.start..i]
            .rfind(['\n', '\r'])
            .map_or(self.body.start, |n| self.body.start + n + 1)
    }

    /// Skips a scalar's anchor and tag, which come before its text.
    fn after_properties(&self, mut i: usize) -> usize {
        loop {
            i = self.skip_blank(i);
            match self.bytes().get(i) {
                Some(b'&' | b'!') => {
                    while i < self.body.end
                        && !matches!(self.bytes()[i], b' ' | b'\t' | b'\n' | b'\r')
                    {
                        i += 1;
                    }
                }
                _ => return i,
            }
        }
    }

    /// The end of the quoted scalar opening at `open`. Quotes and backslashes
    /// are ASCII, so stepping by bytes can't stop inside a character.
    fn closing_quote(&self, open: usize) -> usize {
        let bytes = self.bytes();
        let Some(&quote) = bytes.get(open) else {
            return self.body.end;
        };
        let mut i = open + 1;
        while i < self.body.end {
            match bytes[i] {
                b'\\' if quote == b'"' => i += 2,
                b'\'' if quote == b'\'' && bytes.get(i + 1) == Some(&b'\'') => i += 2,
                b if b == quote => return i + 1,
                _ => i += 1,
            }
        }
        self.body.end
    }

    /// Whether a tab separates the `:` ending at `colon_end` from the value
    /// at `value`. Comments in between don't count.
    ///
    /// saphyr accepts this before some values (`a:\t'q'`) and rejects it
    /// before others (`a:\tword`), so an edit could turn a valid block
    /// invalid. Refusing them all treats every form alike.
    fn tab_before_value(&self, colon_end: usize, value: usize) -> bool {
        self.text.get(colon_end..value).is_some_and(|gap| {
            gap.split(['\n', '\r'])
                .any(|line| line.split('#').next().is_some_and(|l| l.contains('\t')))
        })
    }

    /// Builds a property, and says whether its key is a scalar (so a key
    /// given twice can be found). `None` when the block must be refused.
    fn prop(&self, key: Node<'a>, value: Node<'a>) -> Option<Entry> {
        // An empty key is marked at its `:`, which isn't part of the key.
        let key_span = if key.is_empty_scalar() {
            key.span.start..key.span.start
        } else {
            key.span.clone()
        };
        let key_end = key_span.end;
        let after_key = self.skip_spaces(key_end);
        let same_line = self.bytes().get(after_key) == Some(&b':');
        let colon = if same_line {
            Some(after_key)
        } else {
            // `? key` then `: value` on a later line.
            Some(self.skip_blank(key_end)).filter(|&i| self.bytes().get(i) == Some(&b':'))
        };
        let colon_end = colon.map_or(key_end, |c| c + 1);
        let value_span = if value.is_empty_scalar() {
            colon_end..colon_end
        } else {
            let start = self.skip_blank(colon_end).min(value.span.start);
            start..value.span.end.max(start)
        };
        if self.tab_before_value(colon_end, value_span.start) {
            return None;
        }

        let raw_key = &self.text[key_span.clone()];
        let plain_line = self.text[self.line_start(key.span.start)..key.span.start]
            .trim_matches([' ', '\t'])
            .is_empty();
        let (name, scalar_key, simple) = match &key.kind {
            Kind::Scalar {
                text,
                style,
                tagged,
            } => {
                let unnamed = text.is_empty() && *style == ScalarStyle::Plain;
                let simple = !tagged && !unnamed && same_line && plain_line && fits_one_line(text);
                (text.to_string(), true, simple)
            }
            _ => (raw_key.to_string(), false, false),
        };

        let classified = if simple {
            self.classify(&value, &value_span)
        } else {
            Err(ReadOnly::ComplexKey)
        };
        let (value_out, read_only) = match classified {
            Ok(v) => (v, None),
            Err(why) => (Value::Empty, Some(why)),
        };
        let item_spans = match (&value.kind, &value_out) {
            (Kind::Seq { items, .. }, Value::List { .. }) => {
                items.iter().map(|item| item.span.clone()).collect()
            }
            _ => Vec::new(),
        };
        let mut scalar_spans = Vec::new();
        self.leaves(&value, &mut scalar_spans);
        let last = value_span.end.max(colon_end);
        Some(Entry {
            scalar_key,
            prop: Prop {
                key: name,
                key_span,
                value_span: value_span.clone(),
                entry_span: self.line_start(key.span.start)..self.next_line(last),
                value: value_out,
                item_spans,
                scalar_spans,
                read_only,
                raw: self.text[value_span].to_string(),
                index_value: value.shape.index_value(),
            },
        })
    }

    /// The text of every scalar in `node`: itself, a sequence's items, a
    /// map's values (never its keys), recursively. Anchors and tags are left
    /// out, a block scalar starts on the line after its header, and empty
    /// scalars and aliases have none.
    fn leaves(&self, node: &Node<'a>, out: &mut Vec<Range<usize>>) {
        match &node.kind {
            Kind::Scalar { .. } if node.is_empty_scalar() => {}
            Kind::Scalar { style, .. } => {
                let mut start = self.after_properties(node.span.start).min(node.span.end);
                if matches!(style, ScalarStyle::Literal | ScalarStyle::Folded)
                    && matches!(self.bytes().get(start), Some(b'|' | b'>'))
                {
                    start = self.next_line(start).min(node.span.end);
                }
                if start < node.span.end {
                    out.push(start..node.span.end);
                }
            }
            Kind::Alias => {}
            Kind::Seq { items, .. } => {
                for item in items {
                    self.leaves(item, out);
                }
            }
            Kind::Map { values, .. } => {
                for v in values {
                    self.leaves(v, out);
                }
            }
        }
    }

    /// A value Burrow can edit, or why it can't.
    fn classify(&self, node: &Node<'a>, span: &Range<usize>) -> Result<Value, ReadOnly> {
        match &node.kind {
            Kind::Scalar { text, style, .. } => {
                self.check_scalar(node, span)?;
                Ok(match style {
                    ScalarStyle::Plain => plain_scalar(text),
                    _ => Value::Text(text.to_string()),
                })
            }
            Kind::Alias => Err(ReadOnly::AnchorOrAlias),
            Kind::Map { tagged: true, .. } | Kind::Seq { tagged: true, .. } => {
                Err(ReadOnly::AnchorOrAlias)
            }
            Kind::Map { tagged: false, .. } => Err(ReadOnly::Nested),
            Kind::Seq { items, .. } => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    match &item.kind {
                        Kind::Scalar { text, .. } => {
                            self.check_scalar(item, &item.span)?;
                            out.push(text.to_string());
                        }
                        Kind::Alias => return Err(ReadOnly::AnchorOrAlias),
                        Kind::Seq { .. } | Kind::Map { .. } => return Err(ReadOnly::Nested),
                    }
                }
                let style = if self.bytes().get(span.start) == Some(&b'[') {
                    ListStyle::Flow
                } else {
                    ListStyle::Block
                };
                // A comment on the last item's line belongs to that item, and
                // adding an item after it would leave it between two items.
                let after_last = style == ListStyle::Block
                    && self.text[span.end..self.line_end(span.end)].contains('#');
                if after_last || self.comment_between_items(items, span) {
                    return Err(ReadOnly::CommentInList);
                }
                Ok(Value::List { items: out, style })
            }
        }
    }

    /// Whether the list's own span holds a comment: before its first item,
    /// between items, or before a flow list's `]`. Those gaps hold only
    /// separators, spaces and comments, so any `#` starts a comment.
    fn comment_between_items(&self, items: &[Node<'a>], span: &Range<usize>) -> bool {
        let mut from = span.start;
        for item in items {
            if self.text[from..item.span.start.max(from)].contains('#') {
                return true;
            }
            from = from.max(item.span.end);
        }
        self.text[from..span.end.max(from)].contains('#')
    }

    /// Whether a scalar is one Burrow can rewrite.
    fn check_scalar(&self, node: &Node<'a>, span: &Range<usize>) -> Result<(), ReadOnly> {
        let Kind::Scalar {
            text,
            style,
            tagged,
            ..
        } = &node.kind
        else {
            return Ok(());
        };
        if *tagged {
            return Err(ReadOnly::AnchorOrAlias);
        }
        let block = matches!(style, ScalarStyle::Literal | ScalarStyle::Folded);
        if block || self.text[span.clone()].contains(['\n', '\r']) || !fits_one_line(text) {
            return Err(ReadOnly::MultiLine);
        }
        Ok(())
    }
}

/// Whether a decoded scalar can be shown and edited on one line. An escape
/// can put NUL, which ends a string in GTK, or a line break in a quoted value.
fn fits_one_line(text: &str) -> bool {
    !text.contains('\0') && super::edit::is_single_line(text)
}

struct Entry {
    prop: Prop,
    scalar_key: bool,
}

/// Whether every entry has lines of its own. Malformed explicit keys
/// (`? a` then `:b: 1`) can break this, and removing such an entry would
/// delete another's line.
fn separate_lines(entries: &[Entry]) -> bool {
    let spans = || entries.iter().map(|e| &e.prop.entry_span);
    spans().all(|s| !s.is_empty()) && spans().zip(spans().skip(1)).all(|(a, b)| a.end <= b.start)
}

/// §20: every occurrence of a key given twice is read-only.
fn mark_duplicates(entries: Vec<Entry>) -> Vec<Prop> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for e in entries.iter().filter(|e| e.scalar_key) {
        *counts.entry(e.prop.key.clone()).or_default() += 1;
    }
    entries
        .into_iter()
        .map(|mut e| {
            if e.scalar_key && counts[&e.prop.key] > 1 {
                e.prop.read_only = Some(ReadOnly::DuplicateKey);
                e.prop.value = Value::Empty;
                e.prop.item_spans.clear();
            }
            e.prop
        })
        .collect()
}
