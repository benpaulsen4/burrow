//! Syntax highlighting inside fenced code blocks (spec ED-20).
//!
//! The block's text goes into a hidden `GtkSourceBuffer` with the fence's
//! language set; `ensure_highlight` runs GtkSourceView's own engine over
//! it, and each token's tag is mapped back to one of Burrow's token
//! categories (a `GtkSourceTag` doesn't say which style made it, and the
//! engine's context classes only cover comments and strings). Burrow's own
//! tags, coloured from the palette (THEME-01), are then applied to the real
//! buffer's text: nothing is written to it (FILE-03, §6.1 G11).
//!
//! The editor has no style scheme (the view never draws one). The hidden
//! buffer has a scheme of its own, written once to a temporary folder, that
//! gives every `def:` style a foreground that encodes its category (the
//! blue channel is the category's index plus one). Those colours are codes,
//! never drawn, so THEME-01 doesn't apply to them. Stock schemes can't do
//! this: they leave most styles inheriting from others.

use super::Inner;
use super::restyle::outside;
use crate::ui::debounce::Debounce;
use burrow_core::markdown::{Deco, LineSpan, Model, Pos, merge_spans};
use relm4::gtk::{self, gdk::RGBA, glib, prelude::*};
use sourceview5 as sv;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Instant;
use sv::prelude::*;

/// A kind of token, each with its own palette colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cat {
    Comment,
    Str,
    Number,
    Keyword,
    Type,
    Function,
    Special,
}

pub const CATS: [Cat; 7] = [
    Cat::Comment,
    Cat::Str,
    Cat::Number,
    Cat::Keyword,
    Cat::Type,
    Cat::Function,
    Cat::Special,
];

impl Cat {
    pub fn index(self) -> usize {
        CATS.iter().position(|c| *c == self).unwrap_or(0)
    }
}

/// GtkSourceView's `def:` style ids per category.
const STYLES: &[(Cat, &[&str])] = &[
    (
        Cat::Comment,
        &["def:comment", "def:shebang", "def:doc-comment-element"],
    ),
    (Cat::Str, &["def:string", "def:character", "def:added-line"]),
    (
        Cat::Special,
        &[
            "def:preprocessor",
            "def:special-char",
            "def:error",
            "def:special-constant",
            "def:removed-line",
            "def:warning",
        ],
    ),
    (
        Cat::Number,
        &[
            "def:number",
            "def:decimal",
            "def:base-n-integer",
            "def:floating-point",
            "def:boolean",
            "def:constant",
            "def:complex",
        ],
    ),
    (Cat::Type, &["def:type"]),
    (Cat::Function, &["def:function", "def:builtin"]),
    (
        Cat::Keyword,
        &["def:keyword", "def:statement", "def:changed-line"],
    ),
];

/// The category scheme's XML.
fn scheme_xml() -> String {
    let mut x = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<style-scheme id=\"burrow-tokens\" \
         name=\"Burrow tokens\" version=\"1.0\">\n",
    );
    for (cat, ids) in STYLES {
        for id in *ids {
            x.push_str(&format!(
                "<style name=\"{id}\" foreground=\"#0000{:02x}\"/>\n",
                cat.index() + 1
            ));
        }
    }
    x.push_str("</style-scheme>\n");
    x
}

thread_local! {
    /// The category scheme, loaded once for every editor (main thread
    /// only), or `None` if it couldn't be.
    static SCHEME: std::cell::OnceCell<Option<sv::StyleScheme>> =
        const { std::cell::OnceCell::new() };
}

/// The category scheme, loaded on first use (`load_token_scheme`).
fn token_scheme() -> Option<sv::StyleScheme> {
    SCHEME.with(|s| {
        s.get_or_init(|| {
            let scheme = load_token_scheme();
            if scheme.is_none() {
                eprintln!("burrow: code highlighting is off: no token scheme");
            }
            scheme
        })
        .clone()
    })
}

/// Load the category scheme. It's written to a folder made for this
/// purpose (mode 0700, a name that can't be predicted, in the user's runtime
/// directory), and removed again: GtkSourceView reads schemes only from
/// folders.
fn load_token_scheme() -> Option<sv::StyleScheme> {
    use std::os::unix::fs::DirBuilderExt;
    let base = glib::user_runtime_dir();
    let base = if base.is_dir() {
        base
    } else {
        std::env::temp_dir()
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let dir = base.join(format!("burrow-hl-{}-{nanos:08x}", std::process::id()));
    // `create` fails if the name exists, so the folder is ours.
    std::fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
    let written = std::fs::write(dir.join("burrow-tokens.xml"), scheme_xml());
    let manager = sv::StyleSchemeManager::new();
    manager.append_search_path(dir.to_str()?);
    let scheme = written.ok().and_then(|_| manager.scheme("burrow-tokens"));
    std::fs::remove_dir_all(&dir).ok();
    scheme
}

/// Extra names for info strings that aren't a language id.
const ALIASES: &[(&str, &str)] = &[
    ("py", "python3"),
    ("python", "python3"),
    ("javascript", "js"),
    ("ts", "typescript"),
    ("bash", "sh"),
    ("zsh", "sh"),
    ("shell", "sh"),
    ("console", "sh"),
    ("yml", "yaml"),
    ("rs", "rust"),
    ("c++", "cpp"),
    ("cs", "c-sharp"),
    ("csharp", "c-sharp"),
    ("md", "markdown"),
    ("tex", "latex"),
    ("rb", "ruby"),
    ("golang", "go"),
    ("kt", "kotlin"),
    ("ps1", "powershell"),
];

/// A token: char offsets within the block's text, and its category.
pub type Token = (i32, i32, Cat);

pub struct Highlighter {
    buffer: sv::Buffer,
    langs: HashMap<String, Option<sv::Language>>,
}

impl Highlighter {
    pub fn new() -> Self {
        let buffer = sv::Buffer::new(None::<&gtk::TextTagTable>);
        // Every block replaces the text: no history to keep.
        buffer.set_enable_undo(false);
        buffer.set_highlight_syntax(true);
        buffer.set_highlight_matching_brackets(false);
        if let Some(scheme) = token_scheme() {
            buffer.set_style_scheme(Some(&scheme));
        }
        Self {
            buffer,
            langs: HashMap::new(),
        }
    }

    /// The language for a fence's info string, if GtkSourceView knows it.
    fn language(&mut self, info: &str) -> Option<sv::Language> {
        let key = info.to_ascii_lowercase();
        self.langs
            .entry(key.clone())
            .or_insert_with(|| {
                let lm = sv::LanguageManager::default();
                let id = ALIASES
                    .iter()
                    .find(|(a, _)| *a == key)
                    .map_or(key.as_str(), |(_, id)| id);
                lm.language(id)
                    .or_else(|| lm.guess_language(Some(format!("x.{key}")), None))
            })
            .clone()
    }

    /// The tokens of `code` in language `info`, or none for an unknown one.
    pub fn tokens(&mut self, info: &str, code: &str) -> Vec<Token> {
        let Some(lang) = self.language(info) else {
            return Vec::new();
        };
        self.buffer.set_language(Some(&lang));
        self.buffer.set_text(code);
        let (start, end) = self.buffer.bounds();
        self.buffer.ensure_highlight(&start, &end);
        let mut out: Vec<Token> = Vec::new();
        let mut from = start;
        let mut it = start;
        loop {
            let more = it.forward_to_tag_toggle(None::<&gtk::TextTag>);
            if let Some(cat) = Self::category(&from) {
                let (a, b) = (from.offset(), it.offset());
                match out.last_mut() {
                    Some(last) if last.1 == a && last.2 == cat => last.1 = b,
                    _ => out.push((a, b, cat)),
                }
            }
            from = it;
            if !more {
                break;
            }
        }
        out
    }

    /// The category of the text at `at`: from the highest-priority tag
    /// that sets a foreground.
    fn category(at: &gtk::TextIter) -> Option<Cat> {
        for tag in at.tags().iter().rev() {
            if tag.property::<bool>("foreground-set") {
                let c = tag.property::<RGBA>("foreground-rgba");
                let code = (c.blue() * 255.0).round() as usize;
                return code.checked_sub(1).and_then(|i| CATS.get(i)).copied();
            }
        }
        None
    }
}

/// Fenced blocks with more code lines than this stay monospace-only. A
/// block is highlighted in one idle callback, and measured at 300 dense
/// lines that takes 14 ms (the engine 7.6 ms, applying the tags the rest);
/// 150 lines keeps the worst case within PERF-01's 8 ms idle chunk. Longer
/// blocks are logged for v1.x.
pub const MAX_LINES: i32 = 150;

/// At most this many characters of a block go through the engine on a
/// keystroke (`highlight_edited`); a longer stretch waits for the pause.
const SYNC_HL_CHARS: i32 = 16 * 1024;

/// How long typing in a block must pause before the block is highlighted
/// again.
const HIGHLIGHT_DELAY: std::time::Duration = std::time::Duration::from_millis(150);

/// A fenced code block: its code lines `first..=last` (empty when
/// `last < first`), and the info string's language word.
#[derive(Debug, PartialEq)]
pub(super) struct Block {
    pub fence: i32,
    pub first: i32,
    pub last: i32,
    pub lang: Option<String>,
}

/// The fenced code blocks of `m`, in order.
pub(super) fn blocks(m: &Model) -> Vec<Block> {
    let langs: HashMap<i32, &String> = m
        .decos
        .iter()
        .filter_map(|d| match d {
            Deco::CodeLang { fence, lang, .. } => Some((*fence, lang)),
            _ => None,
        })
        .collect();
    m.elements
        .iter()
        .filter(|e| e.kind.is_code_block() && !e.markers.is_empty())
        .map(|e| {
            let fence = e.range.start.line;
            let closed = e.markers.len() > 1;
            Block {
                fence,
                first: fence + 1,
                last: e.range.end.line - i32::from(closed),
                lang: langs.get(&fence).map(|l| (*l).clone()),
            }
        })
        .collect()
}

/// Highlighting code blocks, after typing pauses (ED-20).
#[derive(Default)]
pub(super) struct Highlighting {
    /// An idle code-highlighting handler is queued (ED-20).
    pub(super) idle: Cell<bool>,
    /// The wait for typing to pause before that.
    pub(super) wait: Debounce,
    /// The hidden buffer that highlights code blocks; made on first use.
    pub(super) highlighter: RefCell<Option<Highlighter>>,
}

impl Inner {
    /// After a re-parse: queue the code blocks the edit touched for
    /// highlighting (`full`: every block; a load drops the tags with the
    /// text, so it queues every block too), and clear stale highlighting
    /// from lines that aren't code any more. Code lines keep their old
    /// tags until their block is highlighted again, so typing in a block
    /// never flashes it plain (ED-20).
    pub(super) fn note_highlights(&self, dirty: &[LineSpan], full: bool) {
        let lines = self.buffer.line_count();
        let everything;
        let queued = {
            let mut st = self.state.borrow_mut();
            everything = std::mem::take(&mut st.highlight_all) || full;
            let all = everything;
            let spans = if all {
                vec![LineSpan {
                    first: 0,
                    last: lines - 1,
                }]
            } else {
                dirty.to_vec()
            };
            let code = blocks(&st.model);
            // Lines outside every block's code lines lose their tokens.
            let mut plain = spans.clone();
            for b in &code {
                plain = outside(&plain, b.first, b.last);
            }
            for s in &plain {
                self.clear_tokens(
                    &self.iter(Pos::new(s.first, 0)),
                    &self.iter(Pos::new(s.last + 1, 0)),
                );
            }
            // Only spans that touch a block's lines need a pass.
            let touching = spans.into_iter().filter(|s| {
                code.iter()
                    .any(|b| s.last >= b.fence && s.first <= b.last.max(b.fence))
            });
            st.hl_pending.extend(touching);
            st.hl_pending = merge_spans(std::mem::take(&mut st.hl_pending));
            !st.hl_pending.is_empty()
        };
        if queued {
            // A load or a restyle of everything has nothing to wait for; an
            // edit waits for a pause in the typing, so a block is never
            // highlighted again per keystroke (PERF-01).
            self.schedule_highlight(!everything);
        }
    }

    fn schedule_highlight(&self, debounce: bool) {
        if debounce {
            // Each edit restarts the wait: only the newest timer acts.
            let w = self.me.borrow().clone();
            self.hl.wait.arm(HIGHLIGHT_DELAY, move || {
                if let Some(i) = w.upgrade() {
                    i.schedule_highlight(false);
                }
            });
            return;
        }
        // Not waiting any more: a timer still out is void.
        self.hl.wait.cancel();
        if self.hl.idle.replace(true) {
            return;
        }
        let w = self.me.borrow().clone();
        // After painting: a block is never on the keystroke path.
        glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            let Some(i) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if i.highlight_one().is_some() {
                glib::ControlFlow::Continue
            } else {
                i.hl.idle.set(false);
                glib::ControlFlow::Break
            }
        });
    }

    /// Highlight the queued block nearest the top of the screen. Returns
    /// how long it took (µs), or None when nothing is queued (or the model
    /// is stale: the re-parse queues again).
    pub(super) fn highlight_one(&self) -> Option<u128> {
        let top = self.first_screen().0;
        let t = Instant::now();
        let block = {
            let mut st = self.state.borrow_mut();
            if st.scheduled || st.hl_pending.is_empty() {
                return None;
            }
            let found = blocks(&st.model)
                .into_iter()
                .filter(|b| {
                    st.hl_pending
                        .iter()
                        .any(|s| s.last >= b.fence && s.first <= b.last.max(b.fence))
                })
                .min_by_key(|b| (b.fence - top).abs());
            let Some(block) = found else {
                st.hl_pending.clear();
                return None;
            };
            st.hl_pending = outside(&st.hl_pending, block.fence, block.last.max(block.fence));
            block
        };
        self.highlight_block(&block);
        Some(t.elapsed().as_micros())
    }

    /// Highlight lines `first..=last`, just edited, now: the text typed
    /// into a token (a comment, say) takes its look on the keystroke's own
    /// frame instead of showing plain until the block's pass after a pause.
    /// The block's code from its first line to `last` goes through the
    /// engine, so those lines have their context; lines below wait for the
    /// block's pass, which is still queued (PERF-01: at most `MAX_LINES`).
    pub(super) fn highlight_edited(&self, first: i32, last: i32) {
        let block = {
            let st = self.state.borrow();
            // Most edits aren't in code: skip listing the blocks for them.
            if !st
                .index
                .elements(&st.model, first, first)
                .any(|i| st.model.elements[i].kind.is_code_block())
            {
                return;
            }
            blocks(&st.model)
                .into_iter()
                .find(|b| b.first <= first && last <= b.last)
        };
        let Some(b) = block else { return };
        let Some(lang) = b.lang.as_deref().filter(|_| b.last - b.first < MAX_LINES) else {
            return;
        };
        let s = self.iter(Pos::new(b.first, 0));
        let e = self.iter(Pos::new(last + 1, 0));
        // Long lines (minified JSON, say) wait for the block's pass: the
        // engine's cost follows the bytes, not the lines.
        if e.offset() - s.offset() > SYNC_HL_CHARS {
            return;
        }
        let from = self.iter(Pos::new(first, 0));
        self.apply_tokens(&s, &e, &from, &e, lang);
    }

    /// Replace the token tags on a block's code lines.
    fn highlight_block(&self, b: &Block) {
        if b.last < b.first {
            return;
        }
        let (s, e) = (
            self.iter(Pos::new(b.first, 0)),
            self.iter(Pos::new(b.last + 1, 0)),
        );
        match b.lang.as_deref().filter(|_| b.last - b.first < MAX_LINES) {
            Some(lang) => self.apply_tokens(&s, &e, &s, &e, lang),
            // No language, or too long: the block is plain.
            None => self.clear_tokens(&s, &e),
        }
    }

    /// Take every token tag off `a..b`.
    fn clear_tokens(&self, a: &gtk::TextIter, b: &gtk::TextIter) {
        for t in self.tags.token_tags() {
            self.buffer.remove_tag(t, a, b);
        }
    }

    /// Give `clip_lo..clip_hi` the token tags of `lang`'s tokens, replacing
    /// the ones it had. The engine reads the code `s..e` (which holds the
    /// clip range), so the clip range has its context; tokens outside the
    /// clip range are dropped.
    fn apply_tokens(
        &self,
        s: &gtk::TextIter,
        e: &gtk::TextIter,
        clip_lo: &gtk::TextIter,
        clip_hi: &gtk::TextIter,
        lang: &str,
    ) {
        // The hidden buffer sees exactly the characters the real one has
        // here (hidden ones too, so offsets line up).
        let code = self.buffer.text(s, e, true);
        let tokens = self
            .hl
            .highlighter
            .borrow_mut()
            .get_or_insert_with(Highlighter::new)
            .tokens(lang, &code);
        self.clear_tokens(clip_lo, clip_hi);
        let (base, lo, hi) = (s.offset(), clip_lo.offset(), clip_hi.offset());
        for (a, z, cat) in tokens {
            let (a, z) = ((base + a).max(lo), (base + z).min(hi));
            if a < z {
                self.buffer.apply_tag(
                    self.tags.token(cat),
                    &self.buffer.iter_at_offset(a),
                    &self.buffer.iter_at_offset(z),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use burrow_core::markdown::parse;

    #[test]
    fn finds_fenced_blocks_and_their_code_lines() {
        let m = parse("# T\n\n```python\na = 1\nb = 2\n```\n\n```\nplain\n```\n\n```sh\nopen");
        let b = blocks(&m);
        assert_eq!(
            b,
            [
                Block {
                    fence: 2,
                    first: 3,
                    last: 4,
                    lang: Some("python".into())
                },
                Block {
                    fence: 7,
                    first: 8,
                    last: 8,
                    lang: None
                },
                // Not closed: the code runs to the end of the note.
                Block {
                    fence: 11,
                    first: 12,
                    last: 12,
                    lang: Some("sh".into())
                },
            ]
        );
    }

    #[test]
    fn an_empty_block_has_no_code_lines() {
        let m = parse("```rust\n```\n");
        let b = blocks(&m);
        assert_eq!(b.len(), 1);
        assert!(b[0].last < b[0].first);
    }

    #[test]
    fn indented_code_is_not_a_fenced_block() {
        assert!(blocks(&parse("para\n\n    indented\n")).is_empty());
    }

    #[test]
    fn the_scheme_gives_every_category_its_own_code() {
        let xml = scheme_xml();
        for (i, c) in CATS.iter().enumerate() {
            assert_eq!(c.index(), i);
            assert!(xml.contains(&format!("foreground=\"#0000{:02x}\"", i + 1)));
        }
        // Each style id appears once.
        for (_, ids) in STYLES {
            for id in *ids {
                assert_eq!(xml.matches(&format!("name=\"{id}\"")).count(), 1, "{id}");
            }
        }
    }
}
