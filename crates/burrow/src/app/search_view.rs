//! The sidebar's search page (NAV-05, boards C2 and C4): a search entry over
//! the vault's text, then "N results in M notes" and the matching notes,
//! each with its title, its folder and up to five matching lines, or C4's
//! "No Results", or, if the notes couldn't be read, C4's layout with
//! "Search Unavailable".
//!
//! - **Asking.** The entry waits 150 ms after the last keystroke (its own
//!   `search-delay`), then the page tells the window the query
//!   (`SearchOut::Query`). The window asks `Vault::search` with a new
//!   generation and hands the answer back (`SearchMsg::Found`), or says the
//!   vault's text isn't read yet (`SearchMsg::Indexing`) or couldn't be read
//!   (`SearchMsg::Unavailable`).
//! - **The list** is a `gtk::ListView` (virtualized: a common word lists
//!   every note in a 5,000-note vault). Its rows are `Row`s, made by `rows`:
//!   a note's title row, its line rows, then "{n} more in this note".
//! - **Keys.** Down in the entry moves into the list; Up on the first row
//!   goes back. Enter opens the selected row, Shift+Enter (or Ctrl+click, or
//!   a middle click) in a new window. Esc anywhere on the page closes the
//!   search (`SearchOut::Close`).
//! - **Opening** is the window's (`SearchOut::Open`): the note opens at the
//!   row's match, and keyboard focus stays on this page.

use crate::app::click::{OpenKind, open_kind};
use crate::app::window::backlinks::{chipped_all, snippet_attrs};
use crate::app::window::pane::Goto;
use crate::editor::palette;
use crate::i18n::{gettext, gettext_f, ngettext_f};
use burrow_core::edit::{Prefix, prefix};
use burrow_core::markdown::Pos;
use burrow_core::search::{Query, Results};
use burrow_core::title::of_path;
use relm4::adw::prelude::*;
use relm4::gtk::{gdk, gio, glib, pango};
use relm4::prelude::*;
use relm4::typed_view::list::{RelmListItem, TypedListView};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::{adw, gtk, view};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// NAV-05: searching waits this long after the last keystroke.
pub const DEBOUNCE_MS: u32 = 150;

/// A line row and the "more" row are indented to the title's text: the
/// note icon's 16 px and the 8 px after it (board C2).
const INDENT: i32 = 24;

/// What one row of the results shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// The note: its title (matches in `ranges`, bytes) and its folder
    /// (empty at the vault's root).
    Note {
        title: String,
        ranges: Vec<Range<usize>>,
        folder: String,
    },
    /// A matching line: where its first match is (`col`, bytes), the
    /// snippet with its matches (as search cut it: `shown` makes what the
    /// row shows, only for the rows on screen), and whether it is a
    /// front-matter value's.
    Line {
        line: i32,
        col: i32,
        snippet: String,
        ranges: Vec<Range<usize>>,
        front: bool,
    },
    /// "{n} more in this note", after the note's last listed line.
    More { n: usize, after: i32 },
}

/// A row of the results: a note's, and what it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    pub item: Item,
}

/// What a row is, across a re-run of the query: the selection is kept on
/// the row with the same key (NAV-05, live updates).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Note(PathBuf),
    Line(PathBuf, i32),
    More(PathBuf),
}

impl Row {
    pub fn key(&self) -> Key {
        let path = self.path.clone();
        match &self.item {
            Item::Note { .. } => Key::Note(path),
            Item::Line { line, .. } => Key::Line(path, *line),
            Item::More { .. } => Key::More(path),
        }
    }

    /// Where the note opens for this row (NAV-05): a line at its first
    /// match, a front-matter line at the block (§20), "{n} more" at the
    /// sixth matching line, a title at the top.
    pub fn target(&self) -> Goto {
        match &self.item {
            Item::Note { .. } => Goto::Top,
            Item::Line {
                line,
                col,
                front: true,
                ..
            } => Goto::Front(Pos::new(*line, *col)),
            Item::Line { line, col, .. } => Goto::Pos(Pos::new(*line, *col)),
            Item::More { after, .. } => Goto::After(*after),
        }
    }
}

/// What a line row shows: its snippet without Markdown's markers, cut to
/// about three lines, and its matches there.
pub fn shown(snippet: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let (text, ranges) = plain(snippet, ranges);
    shorten(&text, &ranges, SNIPPET_CHARS)
}

/// A key's modifiers that count: Caps Lock (and Num Lock) don't.
pub(crate) fn key_mods(mods: gdk::ModifierType) -> gdk::ModifierType {
    // GTK's default modifier mask (`accelerator_get_default_mod_mask`),
    // spelled out so it needs no initialised GTK.
    use gdk::ModifierType as M;
    mods & (M::SHIFT_MASK
        | M::CONTROL_MASK
        | M::ALT_MASK
        | M::SUPER_MASK
        | M::HYPER_MASK
        | M::META_MASK)
}

/// The folder a result names: its vault-relative folder, empty at the root.
fn folder_of(path: &Path) -> String {
    path.parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The length of a block marker at the start of `s` (a heading's `#`s, a
/// quote's `>`, a list's bullet or number, a task's box), with the blanks
/// after it; 0 if there is none.
fn block_marker(s: &str) -> usize {
    let b = s.as_bytes();
    let spaced = |n: usize| (b.get(n) == Some(&b' ')).then_some(n + 1);
    let hashes = b.iter().take_while(|c| **c == b'#').count();
    if (1..=6).contains(&hashes) {
        return spaced(hashes).unwrap_or(0);
    }
    if b.first() == Some(&b'>') {
        return spaced(1).unwrap_or(1);
    }
    // A list or task marker is the editor's (`edit::prefix`).
    match prefix(s) {
        Prefix {
            quote: 0,
            item: Some(item),
            ..
        } => item.content,
        _ => 0,
    }
}

/// A snippet as C2 shows it: plain text, without Markdown's markers (a
/// heading's `#`s, list bullets and task boxes at the start; `**`, `__`,
/// `~~`, `==` and backtick pairs; a wikilink's brackets and target when it
/// has an alias; a link's URL), its matches (`ranges`, bytes) moved with
/// it. A marker inside a match is kept, so no match loses its text. Single
/// `*` and `_` emphasis stays: telling it from `2 * 3` or `snake_case`
/// needs the parser, and a stray mark is harmless here.
pub fn plain(text: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let b = text.as_bytes();
    let mut drop = vec![false; b.len()];
    let mut at = 0;
    loop {
        let n = block_marker(&text[at..]);
        if n == 0 {
            break;
        }
        drop[at..at + n].fill(true);
        at += n;
    }
    let find =
        |from: usize, pat: &str| text.get(from..).and_then(|t| t.find(pat)).map(|i| from + i);
    while at < b.len() {
        let rest = &text.as_bytes()[at..];
        if rest.starts_with(b"[[") || rest.starts_with(b"![[") {
            let open = if rest[0] == b'!' { 3 } else { 2 };
            if let Some(close) = find(at + open, "]]") {
                let inner = &text[at + open..close];
                // `[[target|alias]]` shows the alias, `[[target]]` the target.
                let shown = inner.rfind('|').map_or(at + open, |i| at + open + i + 1);
                drop[at..shown].fill(true);
                drop[close..close + 2].fill(true);
                at = close + 2;
                continue;
            }
        }
        // `[text](url)`: the first `]` after the `[` must open the URL.
        if rest[0] == b'['
            && let Some(mid) = find(at + 1, "]")
            && b.get(mid + 1) == Some(&b'(')
            && let Some(close) = find(mid + 2, ")")
        {
            drop[at] = true;
            if at > 0 && b[at - 1] == b'!' {
                drop[at - 1] = true;
            }
            drop[mid..=close].fill(true);
            at = mid;
            continue;
        }
        let pair = ["**", "__", "~~", "=="]
            .into_iter()
            .find(|d| rest.starts_with(d.as_bytes()));
        if let Some(d) = pair
            && !matches!(b.get(at + 2), None | Some(b' '))
            && let Some(close) = find(at + 2, d)
        {
            drop[at..at + 2].fill(true);
            drop[close..close + 2].fill(true);
            at += 2;
            continue;
        }
        if rest[0] == b'`'
            && let Some(close) = find(at + 1, "`")
            && close > at + 1
        {
            drop[at] = true;
            drop[close] = true;
            at = close + 1;
            continue;
        }
        at += 1;
    }
    for r in ranges {
        if let Some(d) = drop.get_mut(r.clone()) {
            d.fill(false);
        }
    }
    // Where each byte of `text` lands in the result.
    let mut kept = Vec::with_capacity(b.len() + 1);
    let mut out = Vec::with_capacity(b.len());
    for (i, byte) in b.iter().enumerate() {
        kept.push(out.len());
        if !drop[i] {
            out.push(*byte);
        }
    }
    kept.push(out.len());
    // Only ASCII bytes are dropped, so the result is still UTF-8.
    let out = String::from_utf8(out).unwrap_or_else(|_| text.to_string());
    let moved = ranges
        .iter()
        .filter(|r| r.end <= b.len() && r.start < r.end)
        .map(|r| kept[r.start]..kept[r.end])
        .filter(|r| r.start < r.end)
        .collect();
    (out, moved)
}

/// A snippet is cut to about this many characters, a third of them
/// before its first match: three lines or so of the sidebar (C2's are one
/// or two).
const SNIPPET_CHARS: usize = 120;

/// `text` cut to `max` characters around its first match, with "…" where
/// it was cut; the matches that are still whole move with it.
pub fn shorten(text: &str, ranges: &[Range<usize>], max: usize) -> (String, Vec<Range<usize>>) {
    let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let total = starts.len();
    if total <= max {
        return (text.to_string(), ranges.to_vec());
    }
    let first = ranges.first().map_or(0, |r| r.start);
    let at = starts.partition_point(|b| *b < first);
    let to = (at.saturating_sub(max / 3) + max).min(total);
    let from = to.saturating_sub(max);
    let byte = |c: usize| starts.get(c).copied().unwrap_or(text.len());
    let (lo, hi) = (byte(from), byte(to));
    let mut out = String::with_capacity(hi - lo + 6);
    if from > 0 {
        out.push('…');
    }
    let shift = out.len();
    out.push_str(&text[lo..hi]);
    if to < total {
        out.push('…');
    }
    let moved = (ranges.iter())
        .filter(|r| r.start >= lo && r.end <= hi)
        .map(|r| r.start - lo + shift..r.end - lo + shift)
        .collect();
    (out, moved)
}

/// The rows for `results`, in its order (title matches first, §20).
pub fn rows(results: &Results) -> Vec<Row> {
    let mut out = Vec::new();
    for note in &results.notes {
        let title = if note.title.is_empty() {
            of_path(&note.path)
        } else {
            note.title.clone()
        };
        out.push(Row {
            path: note.path.clone(),
            item: Item::Note {
                title,
                ranges: note.title_ranges.clone(),
                folder: folder_of(&note.path),
            },
        });
        for hit in &note.lines {
            out.push(Row {
                path: note.path.clone(),
                item: Item::Line {
                    line: hit.line,
                    col: hit.ranges.first().map_or(0, |r| r.start as i32),
                    snippet: hit.snippet.clone(),
                    ranges: hit.snippet_ranges.clone(),
                    front: hit.property.is_some(),
                },
            });
        }
        if note.more_lines > 0 {
            out.push(Row {
                path: note.path.clone(),
                item: Item::More {
                    n: note.more_lines,
                    after: note.lines.last().map_or(-1, |h| h.line),
                },
            });
        }
    }
    out
}

/// The row selected in a fresh list (NAV-05): the first note's first line,
/// or the first note when only its title matched.
pub fn first_choice(rows: &[Row]) -> Option<usize> {
    let first = rows.first()?;
    match rows.get(1) {
        Some(r) if r.path == first.path && matches!(r.item, Item::Line { .. }) => Some(1),
        _ => Some(0),
    }
}

/// The row to select after a re-run of the same query: the one with the
/// same key; else that note's first row; else the first choice.
pub fn keep_selection(rows: &[Row], was: Option<&Key>) -> Option<usize> {
    let Some(was) = was else {
        return first_choice(rows);
    };
    if let Some(i) = rows.iter().position(|r| &r.key() == was) {
        return Some(i);
    }
    let path = match was {
        Key::Note(p) | Key::Line(p, _) | Key::More(p) => p,
    };
    rows.iter()
        .position(|r| &r.path == path)
        .or_else(|| first_choice(rows))
}

/// C2's caption, "4 results in 2 notes", each number with its own plural.
pub fn caption(total: usize, notes: usize) -> String {
    let count = |n: usize| n.min(u32::MAX as usize) as u32;
    let results = ngettext_f(
        "{n} result",
        "{n} results",
        count(total),
        &[("n", &total.to_string())],
    );
    ngettext_f(
        "{results} in {n} note",
        "{results} in {n} notes",
        count(notes),
        &[("results", &results), ("n", &notes.to_string())],
    )
}

/// What a row says to a screen reader.
fn spoken(row: &Row) -> String {
    match &row.item {
        Item::Note { title, folder, .. } if folder.is_empty() => title.clone(),
        Item::Note { title, folder, .. } => {
            gettext_f("{title}, {folder}", &[("title", title), ("folder", folder)])
        }
        Item::Line {
            snippet, ranges, ..
        } => shown(snippet, ranges).0,
        Item::More { n, .. } => more_text(*n),
    }
}

fn more_text(n: usize) -> String {
    ngettext_f(
        "{n} more in this note",
        "{n} more in this note",
        n.min(u32::MAX as usize) as u32,
        &[("n", &n.to_string())],
    )
}

/// One row of the list (the typed list's item).
pub struct ResultRow(Row);

pub struct RowWidgets {
    /// The list item: screen readers name the row from its label.
    item: glib::WeakRef<gtk::ListItem>,
    note: gtk::Box,
    title: gtk::Label,
    folder: gtk::Label,
    line: gtk::Label,
    more: gtk::Label,
}

impl RelmListItem for ResultRow {
    type Root = gtk::Box;
    type Widgets = RowWidgets;

    fn setup(item: &gtk::ListItem) -> (gtk::Box, RowWidgets) {
        // The row's own gesture opens it (below): the list's Enter is the
        // page's key controller's, and a double click opens it once.
        item.set_activatable(false);
        view! {
            root = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                add_css_class: "search-row",

                #[name = "note"]
                gtk::Box {
                    set_spacing: 8,

                    gtk::Image {
                        set_icon_name: Some("text-x-generic-symbolic"),
                    },
                    #[name = "title"]
                    gtk::Label {
                        set_xalign: 0.0,
                        set_hexpand: true,
                        set_ellipsize: pango::EllipsizeMode::End,
                        add_css_class: "heading",
                    },
                    #[name = "folder"]
                    gtk::Label {
                        set_xalign: 1.0,
                        set_ellipsize: pango::EllipsizeMode::Start,
                        set_max_width_chars: 14,
                        add_css_class: "dim-label",
                        add_css_class: "search-folder",
                    },
                },
                #[name = "line"]
                gtk::Label {
                    set_xalign: 0.0,
                    set_margin_start: INDENT,
                    set_wrap: true,
                    set_wrap_mode: pango::WrapMode::WordChar,
                    set_max_width_chars: 10,
                    add_css_class: "search-snippet",
                },
                #[name = "more"]
                gtk::Label {
                    set_xalign: 0.0,
                    set_margin_start: INDENT,
                    add_css_class: "dim-label",
                    add_css_class: "search-more",
                },
            }
        }
        // A plain click opens the row; Ctrl+click and a middle click open
        // it in a new window, as backlinks and the tree do (WIN-01). A
        // modifier click is claimed at the press, so the list doesn't
        // toggle its selection. The page's `search.open` actions do it.
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let weak = item.downgrade();
        click.connect_pressed(move |g, _, _, _| {
            let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
            if open_kind(g.current_button(), mods) != Some(OpenKind::NewWindow) {
                return;
            }
            g.set_state(gtk::EventSequenceState::Claimed);
            if let (Some(item), Some(w)) = (weak.upgrade(), g.widget()) {
                w.activate_action("search.open-new", Some(&item.position().to_variant()))
                    .ok();
            }
        });
        let weak = item.downgrade();
        click.connect_released(move |g, n_press, _, _| {
            let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
            if n_press != 1 || g.current_button() != gdk::BUTTON_PRIMARY || !mods.is_empty() {
                return;
            }
            if let (Some(item), Some(w)) = (weak.upgrade(), g.widget()) {
                w.activate_action("search.open", Some(&item.position().to_variant()))
                    .ok();
            }
        });
        root.add_controller(click);
        let widgets = RowWidgets {
            item: item.downgrade(),
            note,
            title,
            folder,
            line,
            more,
        };
        (root, widgets)
    }

    fn bind(&mut self, w: &mut RowWidgets, root: &mut gtk::Box) {
        let row = &self.0;
        let hit = palette::current().hit_bg;
        // The row's padding is its kind's (`style.css`, C2's spacing).
        for (class, on) in [
            ("note", matches!(row.item, Item::Note { .. })),
            ("line", matches!(row.item, Item::Line { .. })),
            ("more", matches!(row.item, Item::More { .. })),
        ] {
            if on {
                root.add_css_class(class);
            } else {
                root.remove_css_class(class);
            }
        }
        w.note.set_visible(matches!(row.item, Item::Note { .. }));
        w.line.set_visible(matches!(row.item, Item::Line { .. }));
        w.more.set_visible(matches!(row.item, Item::More { .. }));
        match &row.item {
            Item::Note {
                title,
                ranges,
                folder,
            } => {
                let (shown, chips) = chipped_all(title, ranges);
                w.title.set_label(&shown);
                w.title
                    .set_attributes(Some(&snippet_attrs(shown.len(), &chips, hit, false)));
                w.folder.set_label(folder);
                w.folder.set_visible(!folder.is_empty());
            }
            Item::Line {
                snippet, ranges, ..
            } => {
                let (text, ranges) = shown(snippet, ranges);
                let (shown, chips) = chipped_all(&text, &ranges);
                w.line.set_label(&shown);
                w.line
                    .set_attributes(Some(&snippet_attrs(shown.len(), &chips, hit, true)));
                if let Some(item) = w.item.upgrade() {
                    item.set_accessible_label(&text);
                }
            }
            Item::More { n, .. } => w.more.set_label(&more_text(*n)),
        }
        // A line row's label is set above, from the text it shows.
        if !matches!(row.item, Item::Line { .. })
            && let Some(item) = w.item.upgrade()
        {
            item.set_accessible_label(&spoken(row));
        }
    }
}

/// Which page of the search shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// No query: nothing.
    Empty,
    /// The vault's text isn't read yet (VLT-07).
    Indexing,
    Results,
    /// C4.
    NoResults,
    /// The vault's text couldn't be read (C4's layout).
    Unavailable,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Page::Empty => "empty",
            Page::Indexing => "indexing",
            Page::Results => "results",
            Page::NoResults => "none",
            Page::Unavailable => "unavailable",
        }
    }
}

/// The window opens `path` at `to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub path: PathBuf,
    pub to: Goto,
    pub new_window: bool,
}

#[derive(Debug)]
pub enum SearchMsg {
    /// The entry's text changed (after its delay).
    Changed,
    /// Enter (or Shift+Enter: a new window) in the entry.
    Activate(bool),
    /// The answer for `query`.
    Found {
        query: String,
        results: Arc<Results>,
    },
    /// The vault's text isn't read yet; the answer for `query` follows.
    Indexing(String),
    /// The vault's text couldn't be read: nothing can be said of `query`.
    Unavailable(String),
    /// Open row `pos` (a click, Enter in the list), in a new window or not.
    OpenRow(u32, bool),
    /// Enter or Shift+Enter in the list: the selected row.
    OpenSelected(bool),
    /// Down in the entry: into the list.
    IntoList,
    /// Up on the list's first row: back to the entry.
    ToEntry,
    /// The search opened, or Ctrl+Shift+F again: the entry takes focus,
    /// its text selected.
    Focus,
    /// The search closed: no text, no results.
    Clear,
    /// Search for this (the leak probe).
    SetText(String),
    /// The dark style or the accent changed: draw the rows again.
    Restyle,
}

#[derive(Debug)]
pub enum SearchOut {
    /// Search for this (empty: nothing).
    Query(String),
    Open(Open),
    /// Esc: close the search.
    Close,
}

pub struct SearchView {
    entry: gtk::SearchEntry,
    list: TypedListView<ResultRow, gtk::SingleSelection>,
    /// What the list shows.
    rows: Vec<Row>,
    page: Page,
    /// The query the list's rows answer.
    shown: String,
    /// The query last told to the window.
    asked: String,
    caption: String,
    no_results: String,
    /// Enter came before the answer for the entry's text: open the
    /// selected row when it arrives (in a new window or not).
    pending: Option<bool>,
    style_ids: Vec<glib::SignalHandlerId>,
}

impl SearchView {
    /// The text as asked: the entry's, or empty if it has no terms.
    fn query(&self) -> String {
        let text = self.entry.text().to_string();
        if Query::parse(&text).is_empty() {
            String::new()
        } else {
            text
        }
    }

    fn ask(&mut self, sender: &ComponentSender<Self>) {
        let q = self.query();
        if q == self.asked {
            return;
        }
        self.asked = q.clone();
        // An Enter made for the text before this one is dropped: it chose
        // a row of an answer that will never show.
        self.pending = None;
        if q.is_empty() {
            self.show_rows(Vec::new(), None);
            self.page = Page::Empty;
            self.shown.clear();
            self.pending = None;
        }
        sender.output(SearchOut::Query(q)).ok();
    }

    fn selected(&self) -> Option<u32> {
        let s = self.list.selection_model.selected();
        (s != gtk::INVALID_LIST_POSITION).then_some(s)
    }

    /// Whether keyboard focus is in the list.
    fn list_focused(&self) -> bool {
        (self.list.view.state_flags()).contains(gtk::StateFlags::FOCUS_WITHIN)
    }

    /// Put `rows` in the list and select `select`.
    fn show_rows(&mut self, rows: Vec<Row>, select: Option<usize>) {
        self.list.clear();
        self.list
            .extend_from_iter(rows.iter().cloned().map(ResultRow));
        self.rows = rows;
        let at = select.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
        self.list.selection_model.set_selected(at);
    }

    /// The selected row in view: a fresh list from its top (the first
    /// note's title shows above its selected line), a kept selection where
    /// it is.
    /// `focus`: the list had keyboard focus, which goes back to the
    /// selected row (the rebuild destroyed the focused row widget).
    fn reveal(&self, fresh: bool, focus: bool) {
        let flags = if focus {
            gtk::ListScrollFlags::FOCUS
        } else {
            gtk::ListScrollFlags::NONE
        };
        match self.selected() {
            Some(i) if !fresh => self.list.view.scroll_to(i, flags, None),
            _ if !self.rows.is_empty() => self.list.view.scroll_to(0, flags, None),
            _ => {}
        }
    }

    fn found(&mut self, query: String, results: &Results, sender: &ComponentSender<Self>) {
        // An answer for a query the entry no longer has is dropped (the
        // window drops older generations; this is the entry's own text).
        if query != self.asked {
            return;
        }
        let t0 = std::time::Instant::now();
        let rows = rows(results);
        let again = query == self.shown && self.page == Page::Results;
        // A re-run with the same rows (an unrelated note was saved): the
        // list, its selection, focus and scroll stay as they are.
        if again && rows == self.rows {
            self.caption = caption(results.total, results.notes.len());
            if let Some(new_window) = self.pending.take() {
                self.open_selected(new_window, sender);
            }
            return;
        }
        let select = if again {
            let was = self
                .selected()
                .and_then(|i| self.rows.get(i as usize))
                .map(Row::key);
            keep_selection(&rows, was.as_ref())
        } else {
            first_choice(&rows)
        };
        self.caption = caption(results.total, results.notes.len());
        self.no_results = gettext_f("No notes contain “{query}”.", &[("query", query.trim())]);
        self.page = if rows.is_empty() {
            Page::NoResults
        } else {
            Page::Results
        };
        self.shown = query;
        let count = rows.len();
        let built = t0.elapsed();
        let focus = self.list_focused();
        self.show_rows(rows, select);
        self.reveal(!again, focus);
        if crate::app::vault::trace_index() {
            eprintln!(
                "burrow: search: {count} rows shown in {:.1} ms ({:.1} ms making them)",
                t0.elapsed().as_secs_f64() * 1000.0,
                built.as_secs_f64() * 1000.0
            );
        }
        if let Some(new_window) = self.pending.take() {
            self.open_selected(new_window, sender);
        }
    }

    fn open(&self, pos: u32, new_window: bool, sender: &ComponentSender<Self>) {
        let Some(row) = self.rows.get(pos as usize) else {
            return;
        };
        sender
            .output(SearchOut::Open(Open {
                path: row.path.clone(),
                to: row.target(),
                new_window,
            }))
            .ok();
    }

    fn open_selected(&self, new_window: bool, sender: &ComponentSender<Self>) {
        if let Some(pos) = self.selected() {
            self.open(pos, new_window, sender);
        }
    }
}

#[relm4::component(pub)]
impl Component for SearchView {
    type Init = ();
    type Input = SearchMsg;
    type Output = SearchOut;
    type CommandOutput = ();

    view! {
        #[root]
        gtk::Box {
            set_orientation: gtk::Orientation::Vertical,
            add_css_class: "search-page",

            // Esc anywhere on the page closes the search (NAV-05); the
            // capture phase sees it before the entry does.
            add_controller = gtk::EventControllerKey {
                set_propagation_phase: gtk::PropagationPhase::Capture,
                connect_key_pressed[sender] => move |_, key, _, mods| {
                    let mods = key_mods(mods);
                    if key == gdk::Key::Escape && mods.is_empty() {
                        sender.output(SearchOut::Close).ok();
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                },
            },

            #[local_ref]
            entry -> gtk::SearchEntry {
                set_search_delay: DEBOUNCE_MS,
                set_placeholder_text: Some(&gettext("Search notes")),
                update_property: &[gtk::accessible::Property::Label(&gettext("Search notes"))],
                add_css_class: "search-entry",
                connect_search_changed[sender] => move |_| {
                    sender.input_sender().send(SearchMsg::Changed).ok();
                },
                connect_activate[sender] => move |_| {
                    sender.input_sender().send(SearchMsg::Activate(false)).ok();
                },
                add_controller = gtk::EventControllerKey {
                    set_propagation_phase: gtk::PropagationPhase::Capture,
                    connect_key_pressed[sender] => move |_, key, _, mods| {
                        let mods = key_mods(mods);
                        let enter = matches!(
                            key,
                            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                        );
                        if enter && mods == gdk::ModifierType::SHIFT_MASK {
                            sender.input_sender().send(SearchMsg::Activate(true)).ok();
                            return glib::Propagation::Stop;
                        }
                        if matches!(key, gdk::Key::Down | gdk::Key::KP_Down) && mods.is_empty() {
                            sender.input_sender().send(SearchMsg::IntoList).ok();
                            return glib::Propagation::Stop;
                        }
                        glib::Propagation::Proceed
                    },
                },
            },

            gtk::Stack {
                set_vexpand: true,
                set_hhomogeneous: false,
                set_vhomogeneous: false,

                add_named[Some(Page::Empty.name())] = &gtk::Box {},

                // VLT-07: the vault's text is still being read.
                add_named[Some(Page::Indexing.name())] = &gtk::Box {
                    set_spacing: 10,
                    set_valign: gtk::Align::Start,
                    add_css_class: "search-indexing",

                    adw::Spinner {},
                    gtk::Label {
                        set_xalign: 0.0,
                        set_label: &gettext("Indexing the vault…"),
                        add_css_class: "dim-label",
                    },
                },

                add_named[Some(Page::Results.name())] = &gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,

                    gtk::Label {
                        #[watch]
                        set_label: &model.caption,
                        set_xalign: 0.0,
                        add_css_class: "caption",
                        add_css_class: "dim-label",
                        add_css_class: "search-caption",
                    },
                    gtk::ScrolledWindow {
                        set_vexpand: true,
                        set_hscrollbar_policy: gtk::PolicyType::Never,

                        #[local_ref]
                        list_view -> gtk::ListView {
                            add_css_class: "navigation-sidebar",
                            add_css_class: "search-results",
                            update_property: &[gtk::accessible::Property::Label(&gettext("Search Results"))],
                            // Enter and Shift+Enter open the selected row
                            // (the rows aren't activatable: their own
                            // gesture opens them); Up on the first row goes
                            // back to the entry.
                            add_controller = gtk::EventControllerKey {
                                set_propagation_phase: gtk::PropagationPhase::Capture,
                                connect_key_pressed[sender, selection] => move |_, key, _, mods| {
                                    let mods = key_mods(mods);
                                    let enter = matches!(
                                        key,
                                        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                                    );
                                    if enter && (mods.is_empty() || mods == gdk::ModifierType::SHIFT_MASK) {
                                        sender.input_sender().send(SearchMsg::OpenSelected(!mods.is_empty())).ok();
                                        return glib::Propagation::Stop;
                                    }
                                    let up = matches!(key, gdk::Key::Up | gdk::Key::KP_Up);
                                    if up && mods.is_empty() && selection.selected() == 0 {
                                        sender.input_sender().send(SearchMsg::ToEntry).ok();
                                        return glib::Propagation::Stop;
                                    }
                                    glib::Propagation::Proceed
                                },
                            },
                        },
                    },
                },

                // C4.
                add_named[Some(Page::NoResults.name())] = &adw::StatusPage {
                    set_icon_name: Some("system-search-symbolic"),
                    set_title: &gettext("No Results"),
                    #[watch]
                    set_description: Some(&model.no_results),
                    add_css_class: "compact",
                    set_valign: gtk::Align::Start,
                },

                // C4's layout: the notes couldn't be read.
                add_named[Some(Page::Unavailable.name())] = &adw::StatusPage {
                    set_icon_name: Some("dialog-warning-symbolic"),
                    set_title: &gettext("Search Unavailable"),
                    set_description: Some(&gettext("Burrow couldn’t read the notes for search.")),
                    add_css_class: "compact",
                    set_valign: gtk::Align::Start,
                },

                #[watch]
                set_visible_child_name: model.page.name(),
            },
        }
    }

    fn init(_: (), root: Self::Root, sender: ComponentSender<Self>) -> ComponentParts<Self> {
        let list = TypedListView::<ResultRow, gtk::SingleSelection>::new();
        // A fresh list selects its first row itself; `found` chooses.
        list.selection_model.set_autoselect(false);
        list.selection_model.set_can_unselect(true);
        let selection = list.selection_model.clone();
        let entry = gtk::SearchEntry::new();
        let list_view = list.view.clone();
        let mut model = SearchView {
            entry: entry.clone(),
            list,
            rows: Vec::new(),
            page: Page::Empty,
            shown: String::new(),
            asked: String::new(),
            caption: String::new(),
            no_results: String::new(),
            pending: None,
            style_ids: Vec::new(),
        };
        // The rows' clicks (`ResultRow::setup`) come back through these.
        let actions = gio::SimpleActionGroup::new();
        for (name, new_window) in [("open", false), ("open-new", true)] {
            let act = gio::SimpleAction::new(name, Some(glib::VariantTy::UINT32));
            let s = sender.input_sender().clone();
            act.connect_activate(move |_, p| {
                if let Some(pos) = p.and_then(|p| p.get::<u32>()) {
                    s.send(SearchMsg::OpenRow(pos, new_window)).ok();
                }
            });
            actions.add_action(&act);
        }
        root.insert_action_group("search", Some(&actions));
        // THEME-01: the highlight's colours are read when a row is bound.
        let sm = adw::StyleManager::default();
        for prop in ["dark", "accent-color"] {
            let s = sender.input_sender().clone();
            model
                .style_ids
                .push(sm.connect_notify_local(Some(prop), move |_, _| {
                    s.send(SearchMsg::Restyle).ok();
                }));
        }
        let widgets = view_output!();
        // Typing while the list has focus goes on in the entry.
        model.entry.set_key_capture_widget(Some(&root));
        ComponentParts { model, widgets }
    }

    fn shutdown(&mut self, _: &mut Self::Widgets, _: relm4::Sender<Self::Output>) {
        let sm = adw::StyleManager::default();
        for id in self.style_ids.drain(..) {
            sm.disconnect(id);
        }
    }

    fn update(&mut self, msg: SearchMsg, sender: ComponentSender<Self>, _: &Self::Root) {
        match msg {
            SearchMsg::Changed => self.ask(&sender),
            SearchMsg::Activate(new_window) => {
                // The entry's text may be newer than the rows (Enter inside
                // the delay): ask now, and open when the answer comes.
                self.ask(&sender);
                if self.asked.is_empty() {
                    return;
                }
                if self.shown == self.asked && self.page != Page::Indexing {
                    self.open_selected(new_window, &sender);
                } else {
                    self.pending = Some(new_window);
                }
            }
            SearchMsg::Found { query, results } => self.found(query, &results, &sender),
            SearchMsg::Indexing(query) => {
                // A re-run while results show keeps them until the answer.
                if query == self.asked && !(query == self.shown && self.page == Page::Results) {
                    self.page = Page::Indexing;
                }
            }
            SearchMsg::Unavailable(query) => {
                if query == self.asked {
                    // Like no results: nothing to open, and an Enter made
                    // for this query has nothing to wait for.
                    let focus = self.list_focused();
                    self.show_rows(Vec::new(), None);
                    self.shown = query;
                    self.page = Page::Unavailable;
                    self.pending = None;
                    if focus {
                        self.entry.grab_focus();
                    }
                }
            }
            SearchMsg::OpenRow(pos, new_window) => self.open(pos, new_window, &sender),
            SearchMsg::OpenSelected(new_window) => self.open_selected(new_window, &sender),
            SearchMsg::IntoList => {
                if self.page == Page::Results {
                    let at = self.selected().unwrap_or(0);
                    // `scroll_to`'s FOCUS moves focus within the list only:
                    // the list takes it first.
                    self.list.view.grab_focus();
                    self.list.view.scroll_to(
                        at,
                        gtk::ListScrollFlags::FOCUS | gtk::ListScrollFlags::SELECT,
                        None,
                    );
                }
            }
            SearchMsg::ToEntry => {
                self.entry.grab_focus();
                self.entry.set_position(-1);
            }
            SearchMsg::Focus => {
                self.entry.grab_focus();
                self.entry.select_region(0, -1);
            }
            SearchMsg::Clear => {
                self.entry.set_text("");
                self.asked.clear();
                self.shown.clear();
                self.pending = None;
                self.show_rows(Vec::new(), None);
                self.page = Page::Empty;
            }
            SearchMsg::SetText(text) => {
                self.entry.set_text(&text);
                self.ask(&sender);
            }
            SearchMsg::Restyle => {
                // The rows bind again with the new colours; the selection,
                // and focus if the list had it, come back into view.
                let select = self.selected().map(|i| i as usize);
                let focus = self.list_focused();
                let rows = std::mem::take(&mut self.rows);
                self.show_rows(rows, select);
                self.reveal(false, focus);
            }
        }
    }
}

#[cfg(test)]
// One match per line reads best as `vec![a..b]`.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;
    use burrow_core::search::{LineHit, NoteResult};

    fn hit(line: i32, at: usize, text: &str) -> LineHit {
        LineHit {
            line,
            ranges: vec![at..at + 3],
            snippet: text.to_string(),
            snippet_ranges: vec![0..3],
            property: None,
        }
    }

    fn note(path: &str, lines: Vec<LineHit>, more: usize) -> NoteResult {
        NoteResult {
            path: PathBuf::from(path),
            title: of_path(Path::new(path)),
            title_ranges: Vec::new(),
            matches: lines.len() + more,
            lines,
            more_lines: more,
        }
    }

    fn results() -> Results {
        let mut fm = hit(1, 8, "res");
        fm.property = Some("status".into());
        Results {
            total: 9,
            notes: vec![
                NoteResult {
                    title_ranges: vec![0..6],
                    ..note("Restic.md", Vec::new(), 0)
                },
                note(
                    "Homelab/Home server.md",
                    vec![
                        fm,
                        hit(4, 2, "res"),
                        hit(5, 0, "res"),
                        hit(9, 0, "res"),
                        hit(12, 0, "res"),
                    ],
                    2,
                ),
            ],
        }
    }

    #[test]
    fn a_note_is_its_title_then_its_lines_then_how_many_more() {
        let r = rows(&results());
        let keys: Vec<Key> = r.iter().map(Row::key).collect();
        let home = PathBuf::from("Homelab/Home server.md");
        assert_eq!(
            keys,
            [
                Key::Note("Restic.md".into()),
                Key::Note(home.clone()),
                Key::Line(home.clone(), 1),
                Key::Line(home.clone(), 4),
                Key::Line(home.clone(), 5),
                Key::Line(home.clone(), 9),
                Key::Line(home.clone(), 12),
                Key::More(home.clone()),
            ]
        );
        assert_eq!(
            r[0].item,
            Item::Note {
                title: "Restic".into(),
                ranges: vec![0..6],
                folder: String::new(),
            }
        );
        assert!(matches!(&r[1].item, Item::Note { folder, .. } if folder == "Homelab"));
        assert_eq!(r[7].item, Item::More { n: 2, after: 12 });
    }

    #[test]
    fn each_row_opens_where_its_match_is() {
        let r = rows(&results());
        // A title: the top. A front-matter value: the block (§20).
        assert_eq!(r[0].target(), Goto::Top);
        assert_eq!(r[1].target(), Goto::Top);
        assert_eq!(r[2].target(), Goto::Front(Pos::new(1, 8)));
        assert_eq!(r[3].target(), Goto::Pos(Pos::new(4, 2)));
        // "{n} more": the first match after the last listed line.
        assert_eq!(r[7].target(), Goto::After(12));
    }

    #[test]
    fn the_first_line_is_chosen_or_a_title_only_note() {
        let r = rows(&results());
        // The first note matched only its title.
        assert_eq!(first_choice(&r), Some(0));
        // Without it, the first note's first line.
        assert_eq!(first_choice(&r[1..]), Some(1));
        assert_eq!(first_choice(&[]), None);
    }

    #[test]
    fn a_re_run_keeps_the_selected_row_by_note_and_line() {
        let before = rows(&results());
        let was = before[4].key();
        // A note added in front, and a line gone, in the next answer.
        let mut next = results();
        next.notes
            .insert(0, note("A.md", vec![hit(0, 0, "res")], 0));
        next.notes[2].lines.remove(1);
        let after = rows(&next);
        let at = keep_selection(&after, Some(&was)).unwrap();
        assert_eq!(after[at].key(), was);
        // The line went: the same note's first row.
        let gone = before[3].key();
        let at = keep_selection(&after, Some(&gone)).unwrap();
        assert_eq!(after[at].key(), Key::Note("Homelab/Home server.md".into()));
        // The note went: the first choice.
        let at = keep_selection(&rows(&next), Some(&Key::Note("Gone.md".into())));
        assert_eq!(at, first_choice(&after));
        assert_eq!(keep_selection(&after, None), first_choice(&after));
    }

    #[test]
    fn snippets_show_without_markdown_markers() {
        let p = |t: &str, r: Vec<Range<usize>>| {
            let (s, r) = plain(t, &r);
            let hits: Vec<String> = r.iter().map(|r| s[r.clone()].to_string()).collect();
            (s, hits)
        };
        // C2: a task, its bold, and the tag kept.
        assert_eq!(
            p("- [ ] Configure **restic** backups #todo", vec![18..24]),
            (
                "Configure restic backups #todo".into(),
                vec!["restic".into()]
            )
        );
        assert_eq!(p("## Backups", vec![3..10]).0, "Backups");
        // The editor's list rule: a tab after the marker, any blanks, an
        // empty item; but an over-long number or a bare box is text.
        assert_eq!(p("-\tx", vec![]).0, "x");
        assert_eq!(p("-  x", vec![]).0, "x");
        assert_eq!(p("1.\tx", vec![]).0, "x");
        assert_eq!(p("-", vec![]).0, "");
        assert_eq!(p("1234567890. x", vec![]).0, "1234567890. x");
        assert_eq!(p("[ ] x", vec![]).0, "[ ] x");
        assert_eq!(p("12. restic init", vec![4..10]).1, ["restic"]);
        assert_eq!(p("> quoted `code` here", vec![]).0, "quoted code here");
        // Links show their text.
        assert_eq!(
            p("for [[Home server setup]] and [[NAS|the box]]", vec![]).0,
            "for Home server setup and the box"
        );
        assert_eq!(
            p("see [the docs](https://x.y/restic) now", vec![5..13]),
            ("see the docs now".into(), vec!["the docs".into()])
        );
        // A marker inside a match stays, and so does a lone or spaced one.
        assert_eq!(p("a **b** c", vec![2..5]).1, ["**b"]);
        assert_eq!(p("x == y and 2 * 3", vec![]).0, "x == y and 2 * 3");
        assert_eq!(p("snake_case_name", vec![]).0, "snake_case_name");
        // A bracket that isn't a link's stays.
        assert_eq!(
            p("see [x] and [docs](u) now", vec![]).0,
            "see [x] and docs now"
        );
        // Multibyte text around markers.
        assert_eq!(
            p("é **ünï** ü", vec![5..10]),
            ("é ünï ü".into(), vec!["ünï".into()])
        );
    }

    #[test]
    fn a_long_snippet_is_cut_around_its_first_match() {
        let text = format!("{}restic and restic{}", "a ".repeat(100), " b".repeat(100));
        let at = text.find("restic").unwrap();
        let (s, r) = shorten(&text, &[at..at + 6, at + 11..at + 17], 40);
        assert!(s.starts_with('…') && s.ends_with('…'), "{s}");
        assert_eq!(s.chars().count(), 42);
        let shown: Vec<&str> = r.iter().map(|r| &s[r.clone()]).collect();
        assert_eq!(shown, ["restic", "restic"]);
        // A match the cut leaves out is dropped; a short line is left alone.
        let (_, r) = shorten(&text, &[at..at + 6, text.len() - 2..text.len()], 40);
        assert_eq!(r.len(), 1);
        assert_eq!(
            shorten("short", &[0..2], 40),
            ("short".to_string(), vec![0..2])
        );
    }

    #[test]
    fn the_caption_counts_results_and_notes_each_in_its_plural() {
        assert_eq!(caption(4, 2), "4 results in 2 notes");
        assert_eq!(caption(1, 1), "1 result in 1 note");
        assert_eq!(caption(3, 1), "3 results in 1 note");
        assert_eq!(caption(198_157, 4970), "198157 results in 4970 notes");
    }

    #[test]
    fn caps_lock_is_not_a_modifier() {
        let lock = gdk::ModifierType::LOCK_MASK;
        assert!(key_mods(lock).is_empty());
        assert_eq!(
            key_mods(lock | gdk::ModifierType::SHIFT_MASK),
            gdk::ModifierType::SHIFT_MASK
        );
    }

    #[test]
    fn rows_are_spoken_with_their_note() {
        let r = rows(&results());
        assert_eq!(spoken(&r[0]), "Restic");
        assert_eq!(spoken(&r[1]), "Home server, Homelab");
        assert_eq!(spoken(&r[3]), "res");
        assert_eq!(spoken(&r[7]), "2 more in this note");
    }
}
