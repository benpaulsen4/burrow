//! What the editor needs to render a note: styles to apply, elements whose
//! syntax markers hide and reveal, widgets to float over the text, and
//! rounded decorations to draw underneath. Plus the links and tags found,
//! for the vault index.

use super::pos::{Pos, Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CalloutKind {
    Note,
    Tip,
    Warning,
    Danger,
}

impl CalloutKind {
    /// Obsidian callout type names, mapped to the four v1 kinds (spec ED-07).
    pub fn from_type(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "tip" | "success" | "check" | "done" | "hint" | "important" => Self::Tip,
            "warning" | "caution" | "attention" | "question" | "help" | "faq" => Self::Warning,
            "danger" | "error" | "failure" | "fail" | "missing" | "bug" => Self::Danger,
            _ => Self::Note,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Heading(u8),
    Strong,
    Emph,
    Strike,
    Highlight,
    InlineCode,
    Link,
    WikiLink,
    Tag,
    Quote,
    Callout(CalloutKind),
    CalloutTitle(CalloutKind),
    CodeBlock,
    /// First and last content line of a boxed block (padding inside the box).
    BlockFirst,
    BlockLast,
    TaskDone,
    ListMarker,
    FrontMatter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementKind {
    Heading,
    Inline,
    Link,
    WikiLink,
    Quote,
    Callout,
    CodeBlock,
    ListItem,
    Task,
    Table,
    Image,
    Rule,
    FrontMatter,
}

/// Something whose syntax `markers` hide unless it is active (spec ED-03).
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub kind: ElementKind,
    pub range: Range,
    pub markers: Vec<Range>,
    /// Front matter is never revealed by the cursor (spec ED-05).
    pub never_reveal: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImageSource {
    /// `![alt](path)`: path as written (may be URL-encoded).
    Path(String),
    /// `![[name.png]]`: resolved by filename (spec ED-11).
    Embed(String),
}

/// Obsidian size hint: `|300` or `|300x200`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeHint {
    pub width: u32,
    pub height: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Widget {
    Task {
        element: usize,
        line: i32,
        /// First visible character after the hidden `- [ ] ` marker.
        text_start: Pos,
        /// The character between the brackets.
        symbol: Pos,
        checked: bool,
    },
    Image {
        element: usize,
        line: i32,
        source: ImageSource,
        size: Option<SizeHint>,
    },
    Table {
        element: usize,
        first_line: i32,
        last_line: i32,
        rows: Vec<Vec<String>>,
    },
}

impl Widget {
    pub fn element(&self) -> usize {
        match self {
            Widget::Task { element, .. }
            | Widget::Image { element, .. }
            | Widget::Table { element, .. } => *element,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Quote,
    Callout(CalloutKind),
    Code,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillKind {
    Tag,
    Code,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Deco {
    /// Rounded box behind lines `first..=last`.
    Block {
        kind: BlockKind,
        first: i32,
        last: i32,
    },
    /// Rounded pill behind a single-line range.
    Pill { kind: PillKind, range: Range },
    /// Bullet glyph drawn where a hidden `-`/`*`/`+` list marker sits.
    Bullet { at: Pos, depth: u8 },
    /// Horizontal rule drawn across line `line`.
    Rule { line: i32 },
    /// Language label drawn at the top right of a code block.
    CodeLang { line: i32, lang: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Wiki,
    Markdown,
    Auto,
}

/// A link found in the note, for the index and for clicks (spec §8).
#[derive(Clone, Debug, PartialEq)]
pub struct LinkRef {
    pub kind: LinkKind,
    pub range: Range,
    /// Wiki: note name or path without `#heading`; Markdown/Auto: the URL.
    pub target: String,
    pub heading: Option<String>,
    pub alias: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TagRef {
    pub range: Range,
    /// Without the leading `#`.
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub styles: Vec<(Style, Range)>,
    pub elements: Vec<Element>,
    pub widgets: Vec<Widget>,
    pub decos: Vec<Deco>,
    pub links: Vec<LinkRef>,
    pub tags: Vec<TagRef>,
    /// The front matter block, if any: from (0, 0) through its closing `---`
    /// line. The range ends at (n + 1, 0) after that line, or at (n, len) when
    /// the closing line is the last one and has no line break.
    pub front_matter: Option<Range>,
}
