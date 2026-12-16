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
    /// A type that isn't one of them renders as a note.
    pub fn from_type(name: &str) -> Self {
        Self::known(name).unwrap_or(Self::Note)
    }

    /// The kind a type name is written for: the four kinds' names and their
    /// aliases (ED-15: the type picker's current type). `None` for any
    /// other type (`abstract`, `todo`, …).
    pub fn known(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "note" | "info" => Self::Note,
            "tip" | "success" | "check" | "done" | "hint" | "important" => Self::Tip,
            "warning" | "caution" | "attention" | "question" | "help" | "faq" => Self::Warning,
            "danger" | "error" | "failure" | "fail" | "missing" | "bug" => Self::Danger,
            _ => return None,
        })
    }

    /// The type name Burrow writes (`[!note]`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Tip => "tip",
            Self::Warning => "warning",
            Self::Danger => "danger",
        }
    }

    /// The alias the type picker shows beside the name (board B7: "also
    /// info").
    pub fn alias(self) -> Option<&'static str> {
        match self {
            Self::Note => Some("info"),
            Self::Tip => Some("success"),
            Self::Warning => None,
            Self::Danger => Some("error"),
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
    /// A fenced code block's fence line (opening, and closing if any): it
    /// takes the code's inset, so a revealed fence lines up with the code.
    /// Margins only.
    CodeFence,
    /// First line of a boxed block (padding inside the box): the opening
    /// fence of a fenced one, which may be hidden (its space carries to the
    /// next line that shows, §6.1 G11).
    BlockFirst,
    /// The line after a boxed block: the block's bottom padding is space
    /// above this line, never below the block's last line (§6.1 G11). Not
    /// emitted when the block ends the note.
    BlockAfter,
    /// The line after a heading of this level, for the same reason.
    HeadingAfter(u8),
    TaskDone,
    ListMarker,
    FrontMatter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElementKind {
    Heading,
    Inline,
    Link,
    WikiLink,
    Quote,
    Callout,
    CodeBlock,
    /// A fenced block with no code lines. Its first marker (the opening
    /// fence) is drawn transparent, not hidden, so the block keeps one
    /// code line's height as an empty box; the closing fence, if any, hides.
    EmptyCodeBlock,
    ListItem,
    Task,
    Table,
    Image,
    Rule,
    FrontMatter,
}

impl ElementKind {
    /// A fenced code block, with or without code lines.
    pub fn is_code_block(self) -> bool {
        matches!(self, Self::CodeBlock | Self::EmptyCodeBlock)
    }
}

/// Something whose syntax `markers` hide unless it is active (spec ED-03).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Element {
    pub kind: ElementKind,
    pub range: Range,
    pub markers: Vec<Range>,
    /// Front matter is never revealed by the cursor (spec ED-05).
    pub never_reveal: bool,
    /// The nearest enclosing element, as an index into `Model::elements`
    /// (always smaller than this element's own index). ED-03: an active
    /// element's ancestors are active too.
    pub parent: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageSource {
    /// `![alt](path)`: path as written (may be URL-encoded).
    Path(String),
    /// `![alt](http(s)://…)`: never fetched, for privacy (spec ED-11).
    Remote(String),
    /// `![[name.png]]`: resolved by filename (spec ED-11).
    Embed(String),
}

/// Obsidian size hint: `|300` or `|300x200`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SizeHint {
    pub width: u32,
    pub height: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
        /// The alt text (Markdown) or alias (embed), without the size hint
        /// (ED-23): what a screen reader says for the image.
        alt: Option<String>,
    },
    Table {
        element: usize,
        first_line: i32,
        last_line: i32,
        /// Where the table starts on its first line (bytes): after a list
        /// item's marker or a quote's `>` (ED-14 keeps that prefix).
        start_col: i32,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    Quote,
    Callout(CalloutKind),
    Code,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PillKind {
    Tag,
    Code,
    Highlight,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
    /// Language label drawn at the top right of a code block, on `line`
    /// (the first code line, or the fence when the block has none). `fence`
    /// is the block's opening fence line, which keys its box.
    CodeLang { line: i32, fence: i32, lang: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinkKind {
    Wiki,
    Markdown,
    Auto,
}

/// A link found in the note, for the index and for clicks (spec §8).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LinkRef {
    pub kind: LinkKind,
    pub range: Range,
    /// Wiki: note name or path without `#heading`; Markdown/Auto: the URL.
    pub target: String,
    pub heading: Option<String>,
    pub alias: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TagRef {
    pub range: Range,
    /// Without the leading `#`.
    pub name: String,
}

/// Every model type is `Eq + Hash`, so the editor can diff models line by
/// line (PERF-01).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Model {
    pub styles: Vec<(Style, Range)>,
    pub elements: Vec<Element>,
    pub widgets: Vec<Widget>,
    pub decos: Vec<Deco>,
    pub links: Vec<LinkRef>,
    pub tags: Vec<TagRef>,
    /// Every `![[…]]` embed on one line (images, notes and files alike), in
    /// document order. Embeds in table cells are included; a block reference
    /// (`![[Note#^id]]`) is too. Spell check skips them (ED-22): their
    /// targets are file and note names.
    pub embeds: Vec<Range>,
    /// The front matter block, if any: from (0, 0) through its closing `---`
    /// line. The range ends at (n + 1, 0) after that line, or at (n, len) when
    /// the closing line is the last one and has no line break.
    pub front_matter: Option<Range>,
}
