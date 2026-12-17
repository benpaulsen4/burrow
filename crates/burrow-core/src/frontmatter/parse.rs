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

use super::{ListStyle, Prop, PropType, ReadOnly, Value, plain_scalar};
use saphyr_parser::{Event, Parser, ScalarStyle, Span, Tag};
use std::borrow::Cow;
use std::collections::HashMap;
use std::iter::Peekable;
use std::ops::Range;
use std::rc::Rc;
use std::vec::IntoIter;

/// Front matter bigger than this is refused.
const MAX_BYTES: usize = 64 * 1024;
/// Deeper nesting than this is refused. It also bounds the recursion in
/// [`Walk::node`].
const MAX_DEPTH: usize = 64;
/// Aliases that would expand into more nodes than this give the index
/// nothing, as saphyr's loader, the index's reader before, did.
const MAX_ALIAS_NODES: usize = 100_000;
/// Index values longer than this in all, once aliases expand, give the index
/// nothing.
const MAX_INDEX_BYTES: usize = 1024 * 1024;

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
        alias_nodes: 0,
        index_bytes: 0,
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
    /// It carries a tag outside YAML's core schema (`!custom`).
    custom_tag: bool,
}

/// What the index reads of a node: YAML's core schema, as saphyr's loader
/// read it. Shared, so an alias costs no more than its id however big the
/// node it names.
#[derive(Clone)]
struct Shape {
    reading: Reading,
    /// The nodes it expands to, aliases and all, as the loader counted them.
    nodes: usize,
}

#[derive(Clone)]
enum Reading {
    Str(Rc<str>),
    Int(i64),
    List(Rc<[Reading]>),
    /// Anything else: a float, a boolean, null, a map, or a node with a
    /// custom tag or one its tag can't read.
    Other,
}

/// What YAML's core schema reads a scalar as, for the index.
#[derive(Clone, Copy)]
enum Core {
    Str,
    Int(i64),
    Other,
}

/// Reads a scalar as saphyr's loader did (`parse_from_cow_and_metadata`):
/// any quoted scalar is a string, `!!str` and `!!int` force their type,
/// other tags give nothing, and an untagged plain scalar is guessed.
fn core_scalar(text: &str, style: ScalarStyle, tag: Option<&Tag>) -> Core {
    if is_custom(tag) {
        return Core::Other;
    }
    if style != ScalarStyle::Plain {
        return Core::Str;
    }
    if let Some(tag) = tag {
        return match tag.suffix.as_str() {
            "str" => Core::Str,
            "int" => text.parse().map_or(Core::Other, Core::Int),
            _ => Core::Other,
        };
    }
    plain_core(text)
}

/// An untagged plain scalar: an integer (decimal, `0x`, `0o`, `+`), null, a
/// boolean or a float, else a string. A hex or octal integer too big for an
/// `i64` stays a string; a decimal one reads as a float.
fn plain_core(text: &str) -> Core {
    let int = match text.as_bytes() {
        [b'0', b'x', ..] if !text[2..].starts_with(['+', '-']) => {
            i64::from_str_radix(&text[2..], 16).ok()
        }
        [b'0', b'o', ..] if !text[2..].starts_with(['+', '-']) => {
            i64::from_str_radix(&text[2..], 8).ok()
        }
        [b'+', b'0'..=b'9', ..] => text[1..].parse().ok(),
        _ => None,
    };
    if let Some(i) = int.or_else(|| text.parse().ok()) {
        return Core::Int(i);
    }
    let float = match text {
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" | "-.inf" | "-.Inf" | "-.INF"
        | ".nan" | ".NaN" | ".NAN" => true,
        _ => text.bytes().any(|b| b.is_ascii_digit()) && text.parse::<f64>().is_ok(),
    };
    match text {
        "" | "~" | "null" | "Null" | "NULL" | "true" | "True" | "TRUE" | "false" | "False"
        | "FALSE" => Core::Other,
        _ if float => Core::Other,
        _ => Core::Str,
    }
}

/// The node's shape, with every scalar's text copied: for anchors and the
/// index's keys only.
fn shape(node: &Node<'_>) -> Shape {
    let other = Shape {
        reading: Reading::Other,
        nodes: 1,
    };
    if node.custom_tag {
        return other;
    }
    match &node.kind {
        Kind::Scalar {
            text, core, short, ..
        } => Shape {
            reading: match core {
                Core::Str => Reading::Str(Rc::from(if *short {
                    text.strip_suffix('\n').unwrap_or(text)
                } else {
                    text
                })),
                Core::Int(i) => Reading::Int(*i),
                Core::Other => Reading::Other,
            },
            nodes: 1,
        },
        Kind::Alias(named) => named.clone().unwrap_or(other),
        Kind::Seq { items, .. } => {
            let items: Vec<Shape> = items.iter().map(shape).collect();
            Shape {
                nodes: items.iter().fold(1, |n, i| n.saturating_add(i.nodes)),
                reading: Reading::List(items.into_iter().map(|i| i.reading).collect()),
            }
        }
        // The loader counted each key as one node.
        Kind::Map { values, .. } => Shape {
            reading: Reading::Other,
            nodes: values
                .iter()
                .fold(1, |n, v| n.saturating_add(1).saturating_add(shape(v).nodes)),
        },
    }
}

/// A scalar's string for the index, if it reads as one: a string, or an
/// integer as its decimal. Blank strings are left out.
fn index_string(reading: &Reading) -> Option<String> {
    match reading {
        Reading::Str(s) if !s.trim().is_empty() => Some(s.to_string()),
        Reading::Int(i) => Some(i.to_string()),
        _ => None,
    }
}

/// The byte length [`index_string`] would give, without building it.
fn index_len(reading: &Reading) -> Option<usize> {
    match reading {
        Reading::Str(s) if !s.trim().is_empty() => Some(s.len()),
        Reading::Int(i) => {
            let digits = i
                .unsigned_abs()
                .checked_ilog10()
                .map_or(1, |d| d as usize + 1);
            Some(digits + usize::from(*i < 0))
        }
        _ => None,
    }
}

enum Kind<'a> {
    Scalar {
        text: Cow<'a, str>,
        style: ScalarStyle,
        tagged: bool,
        core: Core,
        /// A `+` block scalar that ends the front matter. The index's old
        /// reader was given the lines without their last line break, so it
        /// kept one newline fewer than the text holds.
        short: bool,
    },
    /// The node it names, if it's known.
    Alias(Option<Shape>),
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
            Kind::Scalar { text, style: ScalarStyle::Plain, tagged: false, .. } if text.is_empty()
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
    /// The nodes the aliases so far expand to.
    alias_nodes: usize,
    /// The bytes of the index values so far.
    index_bytes: usize,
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
        if self.alias_nodes > MAX_ALIAS_NODES || self.index_bytes > MAX_INDEX_BYTES {
            for e in &mut entries {
                e.prop.index = None;
            }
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
                let short = self.keeps_to_the_end(start, end, style);
                let end = self.scalar_end(start, end, style, text.is_empty() && !tagged);
                let core = core_scalar(&text, style, tag.as_deref());
                self.anchored(
                    anchor,
                    Node {
                        // An empty block scalar's marker is after its header.
                        span: start.min(end)..end,
                        kind: Kind::Scalar {
                            text,
                            style,
                            tagged,
                            core,
                            short,
                        },
                        custom_tag: is_custom(tag.as_deref()),
                    },
                )
            }
            Event::Alias(id) => {
                let named = self.anchors.get(&id).cloned();
                if let Some(named) = &named {
                    self.alias_nodes = self.alias_nodes.saturating_add(named.nodes);
                }
                Node {
                    span: start..self.trim_end(end),
                    kind: Kind::Alias(named),
                    custom_tag: false,
                }
            }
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
                self.anchored(
                    anchor,
                    Node {
                        span: start..end,
                        custom_tag: is_custom(tag.as_deref()),
                        kind: Kind::Seq {
                            items,
                            tagged: anchor != 0 || tag.is_some(),
                        },
                    },
                )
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
                self.anchored(
                    anchor,
                    Node {
                        span: start..end,
                        custom_tag: is_custom(tag.as_deref()),
                        kind: Kind::Map {
                            tagged: anchor != 0 || tag.is_some(),
                            values,
                        },
                    },
                )
            }
            _ => return None,
        })
    }

    /// `node`, its shape remembered for the aliases that follow if it has an
    /// anchor.
    fn anchored(&mut self, anchor: usize, node: Node<'a>) -> Node<'a> {
        if anchor != 0 {
            self.anchors.insert(anchor, shape(&node));
        }
        node
    }

    /// What the index reads of an entry: `Some` when its key reads as the
    /// string `tags` or `aliases`, with the value read by
    /// [`Prop::index`]'s rules.
    fn index(&mut self, key: &Node<'a>, value: &Node<'a>) -> Option<(PropType, Value)> {
        let key = match (&key.kind, key.custom_tag) {
            (
                Kind::Scalar {
                    core: Core::Str,
                    text,
                    ..
                },
                false,
            ) => PropType::special(text)?,
            (
                Kind::Alias(Some(Shape {
                    reading: Reading::Str(s),
                    ..
                })),
                _,
            ) => PropType::special(s)?,
            _ => return None,
        };
        if self.alias_nodes > MAX_ALIAS_NODES || self.index_bytes > MAX_INDEX_BYTES {
            return Some((key, Value::Empty));
        }
        let reading = shape(value).reading;
        let items = match &reading {
            Reading::List(items) => &items[..],
            one => std::slice::from_ref(one),
        };
        let mut out = Vec::new();
        for item in items {
            let Some(len) = index_len(item) else {
                continue;
            };
            self.index_bytes = self.index_bytes.saturating_add(len);
            if self.index_bytes > MAX_INDEX_BYTES {
                return Some((key, Value::Empty));
            }
            out.extend(index_string(item));
        }
        let value = match reading {
            _ if out.is_empty() => Value::Empty,
            Reading::List(_) => Value::List {
                items: out,
                style: ListStyle::Flow,
            },
            _ => Value::Text(out.remove(0)),
        };
        Some((key, value))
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

    /// Whether this is a block scalar that keeps its trailing newlines (`+`)
    /// and runs to the end of the front matter, where the marker `end` is.
    /// `start` is at its content, so the header is on the last line with
    /// anything on it before that.
    fn keeps_to_the_end(&self, start: usize, end: usize, style: ScalarStyle) -> bool {
        if !matches!(style, ScalarStyle::Literal | ScalarStyle::Folded) || end < self.body.end {
            return false;
        }
        let before = &self.bytes()[self.body.start..start];
        let Some(last) = before.iter().rposition(|b| !b.is_ascii_whitespace()) else {
            return false;
        };
        let line = before[..=last]
            .rsplit(|b| *b == b'\n')
            .next()
            .unwrap_or(&[]);
        // The header is the last word that is a `|` or `>` and its
        // indicators, before any comment.
        line.split(|b| b.is_ascii_whitespace())
            .take_while(|w| !w.starts_with(b"#"))
            .filter(|w| {
                matches!(w.first(), Some(b'|' | b'>'))
                    && w[1..]
                        .iter()
                        .all(|c| matches!(c, b'+' | b'-' | b'0'..=b'9'))
            })
            .last()
            .is_some_and(|w| w.contains(&b'+'))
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
    fn prop(&mut self, key: Node<'a>, value: Node<'a>) -> Option<Entry> {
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
                ..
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
                index: self.index(&key, &value),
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
            Kind::Alias(_) => {}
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
            Kind::Alias(_) => Err(ReadOnly::AnchorOrAlias),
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
                        Kind::Alias(_) => return Err(ReadOnly::AnchorOrAlias),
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

/// Whether a tag is outside YAML's core schema.
fn is_custom(tag: Option<&Tag>) -> bool {
    tag.is_some_and(|t| !t.is_yaml_core_schema())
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
