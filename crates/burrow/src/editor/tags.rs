//! One `GtkTextTag` per render style (spec ED-07, THEME-01, THEME-03).
//!
//! Tags are created once per buffer and never removed. Colours come from the
//! palette and are re-applied when the style or accent changes; margins
//! follow the text column.

use super::highlight::{CATS, Cat};
use super::palette::Palette;
use super::view::{BLOCK_INSET, pill_pad_x};
use burrow_core::markdown::{CalloutKind, PillKind, Style};
use relm4::gtk::{self, gdk, pango, prelude::*};

/// Extra left margin on task lines, where the checkbox sits (ED-07).
pub const TASK_INDENT: i32 = 28;
/// Extra left margin on a callout's title line, where its icon sits.
pub const ICON_INDENT: i32 = 24;

/// Heading sizes relative to the 12 pt body, from the mockups' 16 px body:
/// H1 27 px, H2 21 px, H3 18 px.
const HEADING_SCALE: [f64; 6] = [1.69, 1.31, 1.125, 1.0, 1.0, 0.9];
const HEADING_WEIGHT: [i32; 6] = [800, 700, 700, 700, 700, 700];
/// Space above headings, on top of the blank line before them.
const HEADING_ABOVE: [i32; 6] = [4, 5, 3, 3, 3, 3];
/// Space below headings. It's applied above the next line (§6.1 G11).
const HEADING_BELOW: [i32; 6] = [4, 2, 2, 2, 2, 2];
/// Extra widths in px a space beside a pill can take (see `pill_room`).
const PILL_ROOM: [i32; 6] = [3, 5, 8, 10, 12, 15];
/// Padding above a boxed block's first line, and below its last (as space
/// above the line after it, §6.1 G11).
pub const BLOCK_SPACE: i32 = 12;

/// Extra space between consecutive list items and tasks, over the body's
/// line pitch (R1: items 31 px apart, tasks 33 px, wrapped lines 25.5).
const ITEM_GAP: i32 = 6;
const TASK_GAP: i32 = 8;

/// Space between a callout's title line and its body (R1: 28 px apart over
/// the 25.5 px line).
pub const CALLOUT_TITLE_GAP: i32 = 3;

/// Space above a list item or task that follows another one.
pub fn item_gap(task: bool) -> i32 {
    if task { TASK_GAP } else { ITEM_GAP }
}

/// Vertical space a heading of `level` puts above its own line.
pub fn heading_above(level: u8) -> i32 {
    HEADING_ABOVE[(level.clamp(1, 6) - 1) as usize]
}

/// Vertical space a heading of `level` puts below its line.
pub fn heading_below(level: u8) -> i32 {
    HEADING_BELOW[(level.clamp(1, 6) - 1) as usize]
}

fn callout_index(k: CalloutKind) -> usize {
    match k {
        CalloutKind::Note => 0,
        CalloutKind::Tip => 1,
        CalloutKind::Warning => 2,
        CalloutKind::Danger => 3,
    }
}

pub struct Tags {
    pub body: gtk::TextTag,
    headings: Vec<gtk::TextTag>,
    strong: gtk::TextTag,
    emph: gtk::TextTag,
    strike: gtk::TextTag,
    highlight: gtk::TextTag,
    code: gtk::TextTag,
    link: gtk::TextTag,
    wikilink: gtk::TextTag,
    /// A wikilink whose target doesn't resolve: the accent, dimmed (ED-07).
    /// Applied over `wikilink`, under `marker` so revealed brackets keep
    /// the syntax colour. The dashed underline is drawn by the view.
    pub unresolved: gtk::TextTag,
    tag: gtk::TextTag,
    /// Extra letter spacing on the space beside a pill, which is where the
    /// pill's horizontal padding and the gap between pills come from (ED-07).
    /// One tag per size in `PILL_ROOM` (Pango trims letter spacing at a
    /// run's outer edges, so it can't go on the pill's own characters).
    pill_room: Vec<gtk::TextTag>,
    /// First-line indent for a line that starts with a pill, so the pill's
    /// box is flush with the text column and its text sits one pad in
    /// (board R1). One per pill kind, as the pads differ.
    pill_indent: [gtk::TextTag; 2],
    quote: gtk::TextTag,
    callouts: Vec<gtk::TextTag>,
    callout_titles: Vec<gtk::TextTag>,
    codeblock: gtk::TextTag,
    /// A fence line: the code's inset, nothing else (B2).
    code_fence: gtk::TextTag,
    block_first: gtk::TextTag,
    task_done: gtk::TextTag,
    list_marker: gtk::TextTag,
    front_matter: gtk::TextTag,
    /// A revealed table, in monospace so its columns line up (ED-12).
    pub table_raw: gtk::TextTag,
    /// Room for a task's checkbox (ED-19).
    pub task_line: gtk::TextTag,
    /// Room for a callout's icon on its title line (ED-07).
    pub callout_room: gtk::TextTag,
    /// Revealed syntax: the dim monospace style (board R1).
    pub marker: gtk::TextTag,
    /// A list bullet's `-` while the drawn bullet covers it.
    pub ghost: gtk::TextTag,
    /// An empty line between blocks: shorter than a text line, like the
    /// mockups' 14 px paragraph gap.
    pub blank: gtk::TextTag,
    /// A newline that only carries a widget's reserved space (§6.1 G7).
    pub collapse: gtk::TextTag,
    /// Hidden syntax (ED-01).
    pub hidden: gtk::TextTag,
    /// One tag per code token category (ED-20). Not in `all`: restyling a
    /// code line must not wipe its highlighting, which is applied (and
    /// replaced) block by block, off the keystroke path.
    tokens: Vec<gtk::TextTag>,
    /// Text spell check skips (ED-22): libspelling looks this tag up by
    /// its name. No style of its own.
    pub no_spell: gtk::TextTag,
    all: Vec<gtk::TextTag>,
}

impl Tags {
    pub fn new(table: &gtk::TextTagTable) -> Self {
        let mut all = Vec::new();
        // Creation order is priority order: later tags win.
        let mut add = |b: gtk::TextTag| {
            table.add(&b);
            all.push(b.clone());
            b
        };
        let t = gtk::TextTag::builder;
        let body = add(t().line_height(1.3).build());
        let blank = add(t().scale(0.55).build());
        let headings = (0..6)
            .map(|i| {
                add(t()
                    .weight(HEADING_WEIGHT[i])
                    .scale(HEADING_SCALE[i])
                    .line_height(1.15)
                    .build())
            })
            .collect();
        let strong = add(t().weight(700).build());
        let emph = add(t().style(pango::Style::Italic).build());
        let strike = add(t().strikethrough(true).build());
        let highlight = add(t().build());
        let code = add(t().scale(0.875).build());
        let link = add(t().underline(pango::Underline::Single).build());
        let wikilink = add(t().weight(500).build());
        let unresolved = add(t().build());
        let tag = add(t().weight(500).scale(0.875).build());
        let pill_indent =
            [PillKind::Tag, PillKind::Code].map(|k| add(t().indent(pill_pad_x(k) as i32).build()));
        let pill_room = PILL_ROOM
            .iter()
            .map(|px| add(t().letter_spacing(px * pango::SCALE).build()))
            .collect();
        let quote = add(t().build());
        let callouts = (0..4).map(|_| add(t().build())).collect();
        let callout_titles = (0..4).map(|_| add(t().weight(700).build())).collect();
        let codeblock = add(t().scale(Self::CODE_SCALE).line_height(1.52).build());
        let code_fence = add(t().build());
        // Vertical space around headings and blocks is never a property of
        // these tags: a line that can hold hidden text mustn't have a bottom
        // margin (§6.1 G11), so `Inner::space_around` totals it per line and
        // applies a shared `pixels-above-lines` tag.
        let block_first = add(t().build());
        let task_done = add(t().build());
        let list_marker = add(t().build());
        let front_matter = add(t().scale(0.875).build());
        let table_raw = add(t().line_height(1.75).build());
        let task_line = add(t().build());
        let callout_room = add(t().build());
        let marker = add(t()
            .scale(0.875)
            .weight(400)
            .style(pango::Style::Normal)
            .strikethrough(false)
            .underline(pango::Underline::None)
            .build());
        // Pango treats a foreground alpha of 0 as "unset", so use the
        // smallest alpha it accepts (1/65535). THEME-01 exemption: this
        // colour is never seen (it's transparent in light and dark alike),
        // so it's a literal rather than a palette colour.
        let ghost = add(t()
            .foreground_rgba(&gdk::RGBA::new(0.0, 0.0, 0.0, 1.0 / 65535.0))
            .build());
        let collapse = add(t().size_points(1.0).line_height(0.1).build());
        let hidden = add(t().invisible(true).build());
        let no_spell = add(t().name(super::spell::NO_SPELL_CHECK).build());
        // Created last, so they win over the code block's own tag. Only
        // colour and weight/slant: the block's size and font stay.
        let tokens = CATS
            .iter()
            .map(|c| {
                let b = t();
                let tag = match c {
                    Cat::Keyword => b.weight(500).build(),
                    Cat::Comment => b.style(pango::Style::Italic).build(),
                    _ => b.build(),
                };
                table.add(&tag);
                tag
            })
            .collect();
        Self {
            body,
            blank,
            headings,
            strong,
            emph,
            strike,
            highlight,
            code,
            link,
            wikilink,
            unresolved,
            tag,
            pill_room,
            pill_indent,
            quote,
            callouts,
            callout_titles,
            codeblock,
            code_fence,
            block_first,
            task_done,
            list_marker,
            front_matter,
            table_raw,
            task_line,
            callout_room,
            marker,
            ghost,
            collapse,
            hidden,
            tokens,
            no_spell,
            all,
        }
    }

    /// The tag that widens a space by about `px` more pixels, or none when
    /// that is under 2 px.
    pub fn pill_room(&self, px: f32) -> Option<&gtk::TextTag> {
        if px < 2.0 {
            return None;
        }
        let i = (0..PILL_ROOM.len())
            .min_by(|&a, &b| {
                (PILL_ROOM[a] as f32 - px)
                    .abs()
                    .total_cmp(&(PILL_ROOM[b] as f32 - px).abs())
            })
            .unwrap_or(0);
        Some(&self.pill_room[i])
    }

    /// Every pill room and indent tag, for clearing a span.
    pub fn pill_tags(&self) -> impl Iterator<Item = &gtk::TextTag> {
        self.pill_room.iter().chain(&self.pill_indent)
    }

    /// The first-line indent for a line that starts with a pill of `kind`.
    pub fn pill_indent(&self, kind: PillKind) -> Option<&gtk::TextTag> {
        match kind {
            PillKind::Tag => Some(&self.pill_indent[0]),
            PillKind::Code => Some(&self.pill_indent[1]),
            PillKind::Highlight => None,
        }
    }

    /// Is `t` one that hides text or gives it inline styling (for tests)?
    #[cfg(feature = "dev")]
    pub fn is_hiding_or_inline(&self, t: &gtk::TextTag) -> bool {
        [
            &self.hidden,
            &self.ghost,
            &self.marker,
            &self.strong,
            &self.emph,
            &self.strike,
            &self.highlight,
            &self.code,
            &self.link,
            &self.wikilink,
            &self.unresolved,
            &self.tag,
        ]
        .contains(&t)
    }

    /// The tag for code tokens of `cat` (ED-20).
    pub fn token(&self, cat: Cat) -> &gtk::TextTag {
        &self.tokens[cat.index()]
    }

    /// Every code token tag, for clearing a span.
    pub fn token_tags(&self) -> &[gtk::TextTag] {
        &self.tokens
    }

    /// Every tag, for clearing a span.
    pub fn all(&self) -> &[gtk::TextTag] {
        &self.all
    }

    pub fn for_style(&self, s: Style) -> Option<&gtk::TextTag> {
        Some(match s {
            Style::Heading(l) => &self.headings[(l.clamp(1, 6) - 1) as usize],
            Style::Strong => &self.strong,
            Style::Emph => &self.emph,
            Style::Strike => &self.strike,
            Style::Highlight => &self.highlight,
            Style::InlineCode => &self.code,
            Style::Link => &self.link,
            Style::WikiLink => &self.wikilink,
            Style::Tag => &self.tag,
            Style::Quote => &self.quote,
            Style::Callout(k) => &self.callouts[callout_index(k)],
            Style::CalloutTitle(k) => &self.callout_titles[callout_index(k)],
            Style::CodeBlock => &self.codeblock,
            Style::CodeFence => &self.code_fence,
            Style::BlockFirst => &self.block_first,
            // Spacing only; applied per line by `Inner::space_around`.
            Style::BlockAfter | Style::HeadingAfter(_) => return None,
            Style::TaskDone => &self.task_done,
            Style::ListMarker => &self.list_marker,
            Style::FrontMatter => &self.front_matter,
        })
    }

    /// Colours from the palette (THEME-01). Called at start-up and whenever
    /// the style or the accent colour changes.
    pub fn apply_palette(&self, p: &Palette) {
        let fg = |t: &gtk::TextTag, c: &gdk::RGBA| t.set_foreground_rgba(Some(c));
        fg(&self.strike, &p.dim);
        fg(&self.link, &p.accent_text);
        fg(&self.wikilink, &p.accent_text);
        fg(&self.unresolved, &p.unresolved);
        fg(&self.tag, &p.accent_text);
        fg(&self.quote, &p.dim);
        for k in [
            CalloutKind::Note,
            CalloutKind::Tip,
            CalloutKind::Warning,
            CalloutKind::Danger,
        ] {
            fg(&self.callout_titles[callout_index(k)], &p.callout(k).fg);
        }
        fg(&self.task_done, &p.dim);
        fg(&self.list_marker, &p.dim);
        fg(&self.front_matter, &p.syntax);
        fg(&self.marker, &p.syntax);
        for c in CATS {
            fg(self.token(c), &p.token(c));
        }
    }

    /// The system monospace family, for code and raw syntax (THEME-03).
    pub fn set_monospace(&self, family: &str) {
        for t in [
            &self.code,
            &self.codeblock,
            &self.front_matter,
            &self.marker,
            &self.table_raw,
        ] {
            t.set_family(Some(family));
        }
    }

    /// Tab stops every four columns of the code font (Ben, 2026-12-01: B3):
    /// `width` is four of its characters, in Pango units.
    pub fn set_code_tab(&self, width: i32) {
        let mut tabs = pango::TabArray::new(1, false);
        tabs.set_tab(0, pango::TabAlign::Left, width.max(1));
        self.codeblock.set_tabs(Some(&tabs));
    }

    /// Code's scale against the body font, for measuring it.
    pub const CODE_SCALE: f64 = 0.84;

    /// Follow the text column: boxes are inset by `BLOCK_INSET` inside it,
    /// and task lines leave room for the checkbox. Tag margins replace the
    /// view's, so they must be absolute.
    pub fn set_margin(&self, m: i32) {
        // Every line has the body tag, so the view's own margin is left to
        // the empty last line, which no tag reaches (`LiveView::set_tail_inset`).
        self.body.set_left_margin(m);
        self.body.set_right_margin(m);
        let inset = m + BLOCK_INSET;
        for t in self
            .callouts
            .iter()
            .chain([&self.quote, &self.codeblock, &self.code_fence])
        {
            t.set_left_margin(inset);
            t.set_right_margin(inset);
        }
        self.task_line.set_left_margin(m + TASK_INDENT);
        self.callout_room.set_left_margin(inset + ICON_INDENT);
        self.callout_room.set_right_margin(inset);
    }
}

/// The family of the system monospace font, from libadwaita (THEME-03).
pub fn monospace_family() -> String {
    let name = relm4::adw::StyleManager::default().monospace_font_name();
    pango::FontDescription::from_string(&name)
        .family()
        .map(|f| f.to_string())
        .unwrap_or_else(|| "Monospace".into())
}
