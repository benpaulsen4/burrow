//! Wikilink autocomplete (spec ED-16, board B3).
//!
//! Typing `[[` closes the link with `]]` and opens Burrow's own popover at
//! the cursor (never GtkSourceCompletion, §6.1 G2). Focus stays in the
//! editor: a capture-phase key controller on the view routes Up, Down,
//! Enter, Tab and Esc to the popover while it is open. The popover is
//! pointed at the cursor with the view's cursor locations (§6.1 G1).
//!
//! The editor never sees the vault: the app supplies a `Source` that ranks
//! notes, resolves a typed target, lists a note's headings and creates a
//! note (`app/window/pane.rs`).
//!
//! What the cursor is in is worked out from the cursor's line alone
//! (`context`), so the popover follows the text however the cursor got
//! there. Typing `[[`, or editing a link that is there already, starts a
//! session tied to that one link; it ends on a choice, Esc, the cursor
//! leaving that link (into another one too), or focus leaving the view.

use super::{Inner, LiveEditor, palette, to_pos};
use crate::i18n::{gettext, gettext_f};
use burrow_core::edit::Splice;
use burrow_core::fuzzy::{fuzzy_match, highlight_ranges};
use burrow_core::markdown::{Pos, Style};
use relm4::adw;
// `view!` by its own name: xgettext skips a macro called by its path
// (`relm4::view!`), and the strings in it would miss the catalog (§15).
use relm4::gtk::{self, gdk, glib, pango, prelude::*};
use relm4::view;
use std::cell::{Cell, RefCell};

/// How many results the list shows.
pub const MAX_RESULTS: usize = 6;

/// One result row: a note, an alias of one, or a heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// The row's main text; `positions` (character indices) are highlighted.
    pub label: String,
    pub positions: Vec<usize>,
    /// The dim second line: the folder (a note) or the folder and note (an
    /// alias).
    pub detail: String,
    /// What a choice writes between the brackets (the link target, LINK-06,
    /// or a heading's text).
    pub insert: String,
    /// An alias result writes `[[insert|alias]]`.
    pub alias: Option<String>,
}

/// The notes that match what is typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    pub items: Vec<Suggestion>,
    /// The typed target when "Create note “…”" is offered.
    pub create: Option<String>,
}

pub type NotesFn = Box<dyn Fn(&str) -> Option<Notes>>;
pub type HeadingsFn = Box<dyn Fn(&str) -> Option<Vec<String>>>;
pub type CreateFn = Box<dyn Fn(&str) -> Option<String>>;

/// What the app tells the editor about the vault.
pub struct Source {
    /// The best notes for a typed target. `None`: the index isn't ready.
    pub notes: NotesFn,
    /// Does this typed target name a note already?
    pub resolves: Box<dyn Fn(&str) -> bool>,
    /// The headings of the note a target names, in order; `None` if it
    /// names no note.
    pub headings: HeadingsFn,
    /// Create the note a typed target names now (NOTE-02), and say what the
    /// link should read. `None`: it couldn't be made.
    pub create: CreateFn,
}

/// Which part of a link the cursor is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Target,
    Heading,
    Alias,
}

/// The link the cursor is in, from its line's text. Columns are bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    pub stage: Stage,
    /// Just after `[[`.
    pub start: usize,
    /// What is typed for the part being completed, up to the cursor.
    pub query: String,
    /// The target typed so far (the part before `#` and `|`).
    pub target: String,
    /// The columns a choice replaces.
    pub replace: (usize, usize),
    /// Where `]]` starts, when the link is closed on this line.
    pub close: Option<usize>,
    /// There is a `|alias` after the target already.
    pub has_alias: bool,
    /// There is a `#heading` after the target already.
    pub has_heading: bool,
}

/// The link the cursor at byte `cursor` of `line` is inside, if any: after a
/// `[[` and before its `]]` (or the line's end).
pub fn context(line: &str, cursor: usize) -> Option<Context> {
    let before = line.get(..cursor)?;
    let open = before.rfind("[[")?;
    let start = open + 2;
    if before[start..].contains([']', '[']) {
        return None;
    }
    // The link's end: the next `]]`, unless another link opens first.
    let close = line[cursor..]
        .find("]]")
        .map(|i| cursor + i)
        .filter(|&c| !line[cursor..c].contains("[["));
    let inner_end = close.unwrap_or(cursor);
    let inner = &line[start..inner_end];
    let rel = cursor - start;
    let pipe = inner.find('|');
    let hash = inner[..pipe.unwrap_or(inner.len())].find('#');
    let (stage, query, target, replace) = match (pipe, hash) {
        (Some(p), _) if rel > p => (
            Stage::Alias,
            &inner[p + 1..rel],
            &inner[..hash.unwrap_or(p)],
            (start + p + 1, inner_end),
        ),
        (_, Some(h)) if rel > h => (
            Stage::Heading,
            &inner[h + 1..rel],
            &inner[..h],
            (start + h + 1, start + pipe.unwrap_or(inner.len())),
        ),
        _ => {
            let end = hash.or(pipe).unwrap_or(inner.len());
            (
                Stage::Target,
                &inner[..rel],
                &inner[..rel],
                (start, start + end),
            )
        }
    };
    Some(Context {
        stage,
        start,
        query: query.to_string(),
        target: target.to_string(),
        replace,
        close,
        has_alias: pipe.is_some(),
        has_heading: hash.is_some(),
    })
}

/// A change to one line, in byte columns, and where the cursor goes after
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fill {
    pub splice: Splice,
    pub cursor: usize,
}

impl Fill {
    /// The columns it replaces already hold its text.
    fn changes_nothing(&self, line: &str) -> bool {
        line.get(self.splice.range.clone()) == Some(self.splice.text.as_str())
    }
}

/// What a choice writes: `insert` for the part being completed (plus
/// `|alias` for an alias result, `filled`), and the cursor after the
/// closing `]]`, which is added if the link has none.
pub fn splice_choice(ctx: &Context, insert: &str, alias: Option<&str>) -> Fill {
    let (from, to) = ctx.replace;
    let mut text = filled(ctx, insert, alias);
    let cursor = match ctx.close {
        Some(close) => close + text.len() - (to - from) + 2,
        None => {
            text.push_str("]]");
            from + text.len()
        }
    };
    Fill {
        splice: Splice::new(from..to, text),
        cursor,
    }
}

/// The text a choice writes over `ctx.replace`: the cleaned `insert`, and
/// `|alias` for an alias result on a target that has no alias or heading
/// after it yet (a `#heading` stays where it is, so the alias would land
/// before it).
fn filled(ctx: &Context, insert: &str, alias: Option<&str>) -> String {
    let mut text = clean(insert, ctx.stage);
    if ctx.stage == Stage::Target
        && !ctx.has_alias
        && !ctx.has_heading
        && let Some(a) = alias
    {
        text.push('|');
        text.push_str(&clean(a, Stage::Alias));
    }
    text
}

/// Tab (ED-16): fill the chosen result in where
/// the typed part was, and leave the cursor at its end, still inside the
/// link, so `#`, `|` or Enter can follow. An alias result fills
/// `Target|alias` with the cursor after the alias. A link with no `]]` yet
/// gets one, after the cursor.
pub fn splice_tab(ctx: &Context, insert: &str, alias: Option<&str>) -> Fill {
    let (from, to) = ctx.replace;
    let mut text = filled(ctx, insert, alias);
    let cursor = from + text.len();
    if ctx.close.is_none() {
        text.push_str("]]");
    }
    Fill {
        splice: Splice::new(from..to, text),
        cursor,
    }
}

/// Typing `|` over a target: write the chosen target, then the pipe, and
/// leave the cursor after it for the alias. `None` when the link isn't
/// plain `[[target…` (a `#heading` or an alias is already there).
pub fn splice_pipe(ctx: &Context, insert: &str, cursor: usize) -> Option<Fill> {
    if ctx.stage != Stage::Target || ctx.has_alias || ctx.has_heading {
        return None;
    }
    let (from, to) = ctx.replace;
    // The text after the cursor stays; a missing `]]` is added after it.
    let mut text = format!("{}|", clean(insert, Stage::Target));
    let end = text.len();
    if ctx.close.is_none() && to == cursor {
        text.push_str("]]");
    }
    Some(Fill {
        splice: Splice::new(from..to, text),
        cursor: from + end,
    })
}

/// Typing `#` over a target: write the chosen target and the `#`, with the
/// cursor after it, for the heading.
pub fn splice_hash(ctx: &Context, insert: &str) -> Option<Fill> {
    if ctx.stage != Stage::Target || ctx.has_heading {
        return None;
    }
    let (from, to) = ctx.replace;
    let text = format!("{}#", clean(insert, Stage::Target));
    Some(Fill {
        cursor: from + text.len(),
        splice: Splice::new(from..to, text),
    })
}

/// Text fit to go in a link: the characters that would end or split it are
/// dropped from headings and aliases (Obsidian does the same), and runs of
/// white space become one space.
fn clean(text: &str, stage: Stage) -> String {
    match stage {
        Stage::Target => text.to_string(),
        _ => text
            .chars()
            .filter(|c| !matches!(c, '[' | ']' | '|' | '#' | '^' | '\n' | '\r'))
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Rank a note's headings against what is typed after `#`, best first.
pub fn rank_headings(headings: &[String], query: &str) -> Vec<Suggestion> {
    let mut hits: Vec<(i32, usize, Suggestion)> = headings
        .iter()
        .enumerate()
        .filter_map(|(i, h)| {
            let m = fuzzy_match(query, h)?;
            Some((
                m.score,
                i,
                Suggestion {
                    label: h.clone(),
                    positions: m.positions,
                    detail: String::new(),
                    insert: h.clone(),
                    alias: None,
                },
            ))
        })
        .collect();
    // Best first; document order among equals.
    hits.sort_by_key(|(score, i, _)| (std::cmp::Reverse(*score), *i));
    hits.into_iter()
        .take(MAX_RESULTS)
        .map(|(_, _, s)| s)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// The index isn't ready (VLT-07).
    Waiting,
    Item(Suggestion),
    Create(String),
}

impl Entry {
    /// What a screen reader says for the row.
    pub(crate) fn spoken(&self) -> String {
        match self {
            Entry::Waiting => gettext("Indexing the vault…"),
            Entry::Item(s) if s.detail.is_empty() => s.label.clone(),
            Entry::Item(s) => format!("{}, {}", s.label, s.detail),
            Entry::Create(t) => create_label(t),
        }
    }
}

fn create_label(title: &str) -> String {
    gettext_f("Create note “{title}”", &[("title", title)])
}

/// The popover and what it shows. Built with the view; wired to the editor
/// by `Inner::install_completion`.
pub(super) struct Completion {
    ui: LinkPopover,
    /// The popover and its list, from `ui`.
    popover: gtk::Popover,
    list: gtk::ListBox,
    source: RefCell<Option<Source>>,
    /// A session is on: `[[` was typed and the cursor hasn't left it.
    active: Cell<bool>,
    shown: RefCell<Shown>,
    /// An idle update is queued.
    pending: Cell<bool>,
    /// An input method is composing text in the view (a preedit): the
    /// popover's keys and the bracket rules stay out of its way.
    preedit: Cell<bool>,
    /// Where the `]]` this session added starts; `]` steps over it only
    /// there (ED-16).
    closer: RefCell<Option<gtk::TextMark>>,
    /// The key being handled can edit the text (a character, Backspace,
    /// Delete): a change it makes counts as the user's edit.
    edit_key: Cell<bool>,
    /// The user edited the text since the last update: an edit inside a
    /// link opens the list (`open_on_edit`).
    edited: Cell<bool>,
    /// Just after the `[[` of the link this session started in: a choice
    /// may only rewrite that link.
    anchor: RefCell<Option<gtk::TextMark>>,
    /// Just after the `[[` of the link Esc closed the list in: edits there
    /// leave it closed until the user edits somewhere else. A mark, so it
    /// stays with the link when lines come and go above it.
    dismissed: RefCell<Option<gtk::TextMark>>,
}

#[derive(Default)]
struct Shown {
    entries: Vec<Entry>,
    selected: usize,
    /// What the rows were made for, so a scroll doesn't reset the choice.
    key: Option<(Stage, String)>,
}

/// The popover itself: the result list and the footer of key hints (B3).
/// The editor's autocomplete and the property values' (`properties/
/// link_entry.rs`) show the same one.
pub(crate) struct LinkPopover {
    pub popover: gtk::Popover,
    pub list: gtk::ListBox,
    /// `Enter Link` in the footer: it reads `Enter Insert` for headings.
    enter_hint: gtk::Label,
    alias_hint: gtk::Box,
}

impl LinkPopover {
    /// Unparented: the caller parents it to the widget it points into.
    #[expect(
        clippy::disallowed_methods,
        reason = "arrowless popover, so no arrow to clear and its own x offset; pointed with point_plain (spec 6.1)"
    )]
    pub(crate) fn new() -> Self {
        view! {
            popover = gtk::Popover {
                // The editor keeps the focus and the keys; the popover only
                // shows (ED-16).
                set_autohide: false,
                set_has_arrow: false,
                set_focusable: false,
                set_position: gtk::PositionType::Bottom,
                set_halign: gtk::Align::Start,
                set_offset: (-18, 4),
                add_css_class: "wikilink-complete",

                #[wrap(Some)]
                set_child = &gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    set_width_request: 330,

                    #[name = "list"]
                    gtk::ListBox {
                        set_selection_mode: gtk::SelectionMode::Browse,
                        set_focusable: false,
                        add_css_class: "navigation-sidebar",
                        update_property: &[gtk::accessible::Property::Label(&gettext("Link Suggestions"))],
                    },

                    gtk::Box {
                        add_css_class: "complete-hints",
                        set_spacing: 12,

                        gtk::Box {
                            set_spacing: 6,
                            gtk::Label {
                                set_label: "↑↓",
                                add_css_class: "keycap",
                            },
                            gtk::Label {
                                set_label: &gettext("Choose"),
                                add_css_class: "dim-label",
                            },
                        },
                        gtk::Box {
                            set_spacing: 6,
                            gtk::Label {
                                set_label: &gettext("Tab"),
                                add_css_class: "keycap",
                            },
                            gtk::Label {
                                // Tab fills the chosen result in and stays
                                // in the link (ED-16).
                                set_label: &gettext("Complete"),
                                add_css_class: "dim-label",
                            },
                        },
                        gtk::Box {
                            set_spacing: 6,
                            gtk::Label {
                                set_label: &gettext("Enter"),
                                add_css_class: "keycap",
                            },
                            #[name = "enter_hint"]
                            gtk::Label {
                                set_label: &gettext("Link"),
                                add_css_class: "dim-label",
                            },
                        },
                        #[name = "alias_hint"]
                        gtk::Box {
                            set_spacing: 6,
                            gtk::Label {
                                set_label: "|",
                                add_css_class: "keycap",
                            },
                            gtk::Label {
                                set_label: &gettext("Add alias"),
                                add_css_class: "dim-label",
                            },
                        },
                    },
                },
            }
        }
        // The separator above "Create note" is the list's header for that
        // row.
        list.set_header_func(|row, _| {
            let create = row.widget_name() == "create";
            let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
            row.set_header(create.then_some(&rule));
        });
        Self {
            popover,
            list,
            enter_hint,
            alias_hint,
        }
    }

    /// The footer for the part of the link being completed.
    pub(crate) fn set_stage(&self, stage: Stage) {
        self.enter_hint.set_label(&match stage {
            Stage::Heading => gettext("Insert"),
            _ => gettext("Link"),
        });
        self.alias_hint.set_visible(stage == Stage::Target);
    }

    /// Show `entries` as rows. Returns the first row that can be chosen,
    /// for the caller to `select` once it holds the entries.
    pub(crate) fn fill(&self, entries: &[Entry]) -> usize {
        self.list.remove_all();
        for e in entries {
            self.list.append(&row_for(e));
        }
        entries
            .iter()
            .position(|e| !matches!(e, Entry::Waiting))
            .unwrap_or(0)
    }

    /// Select row `at`, if it can be chosen.
    pub(crate) fn select(&self, at: usize) {
        if let Some(row) = self.list.row_at_index(at as i32)
            && row.is_selectable()
        {
            self.list.select_row(Some(&row));
        }
    }
}

/// The rows for what is typed in a link's target or heading, from the
/// vault. The editor answers `[[#` (the note's own headings) itself.
pub(crate) fn vault_entries(src: &Source, ctx: &Context) -> Vec<Entry> {
    match ctx.stage {
        Stage::Target => match (src.notes)(&ctx.query) {
            None => vec![Entry::Waiting],
            Some(n) => n
                .items
                .into_iter()
                .map(Entry::Item)
                .chain(n.create.map(Entry::Create))
                .collect(),
        },
        Stage::Heading => (src.headings)(ctx.target.trim())
            .map(|h| rank_headings(&h, &ctx.query))
            .unwrap_or_default()
            .into_iter()
            .map(Entry::Item)
            .collect(),
        Stage::Alias => Vec::new(),
    }
}

/// What choosing `entry` writes between the brackets, and the alias for an
/// alias result. `None`: nothing to write (the waiting row, or a note that
/// couldn't be made).
pub(crate) fn chosen_text(src: &Source, entry: Entry) -> Option<(String, Option<String>)> {
    match entry {
        Entry::Waiting => None,
        Entry::Item(s) => Some((s.insert, s.alias)),
        Entry::Create(title) => (src.create)(&title).map(|text| (text, None)),
    }
}

impl Completion {
    pub(super) fn new(view: &gtk::TextView) -> Self {
        let ui = LinkPopover::new();
        ui.popover.set_parent(view);
        Self {
            popover: ui.popover.clone(),
            list: ui.list.clone(),
            ui,
            source: RefCell::new(None),
            active: Cell::new(false),
            shown: RefCell::default(),
            pending: Cell::new(false),
            preedit: Cell::new(false),
            closer: RefCell::new(None),
            edit_key: Cell::new(false),
            edited: Cell::new(false),
            anchor: RefCell::default(),
            dismissed: RefCell::default(),
        }
    }

    pub(super) fn set_source(&self, source: Source) {
        *self.source.borrow_mut() = Some(source);
    }

    pub(super) fn is_active(&self) -> bool {
        self.active.get()
    }

    /// The rows are stale: the next update makes them again.
    pub(super) fn forget_rows(&self) {
        self.shown.borrow_mut().key = None;
    }

    /// An input method is composing: its keys are its own (ED-16, ED-17).
    pub(super) fn composing(&self) -> bool {
        self.preedit.get()
    }

    pub(super) fn popover(&self) -> &gtk::Popover {
        &self.popover
    }

    /// The popover is on screen.
    pub(super) fn is_open(&self) -> bool {
        self.popover.is_visible()
    }

    /// Before the view goes: a popover left parented to it would warn.
    pub(super) fn dispose(&self) {
        drop_mark(&self.closer);
        drop_mark(&self.anchor);
        drop_mark(&self.dismissed);
        self.popover.popdown();
        self.popover.unparent();
    }

    pub(super) fn close(&self) {
        self.stop();
        drop_mark(&self.closer);
    }

    /// The session is over, but the `]]` it added can still be stepped over.
    fn stop(&self) {
        self.active.set(false);
        drop_mark(&self.anchor);
        self.hide();
    }

    fn hide(&self) {
        if self.popover.is_visible() {
            self.popover.popdown();
        }
        *self.shown.borrow_mut() = Shown::default();
    }
}

/// Take a mark out of its slot and out of the buffer.
fn drop_mark(slot: &RefCell<Option<gtk::TextMark>>) {
    let mark = slot.borrow_mut().take();
    if let Some(m) = mark
        && let Some(b) = m.buffer()
    {
        b.delete_mark(&m);
    }
}

/// A result row: the label with its matched characters in the accent colour
/// and bold, and the dim second line.
pub(crate) fn row_for(entry: &Entry) -> gtk::ListBoxRow {
    let row = match entry {
        Entry::Item(s) => {
            view! {
                row = gtk::ListBoxRow {
                    #[wrap(Some)]
                    set_child = &gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 2,

                        gtk::Label {
                            set_xalign: 0.0,
                            set_ellipsize: pango::EllipsizeMode::End,
                            set_label: &s.label,
                            set_attributes: Some(&highlight(&s.label, &s.positions)),
                        },
                        gtk::Label {
                            set_xalign: 0.0,
                            set_ellipsize: pango::EllipsizeMode::End,
                            set_label: &s.detail,
                            set_visible: !s.detail.is_empty(),
                            add_css_class: "caption",
                            add_css_class: "dim-label",
                        },
                    },
                }
            }
            row
        }
        Entry::Create(title) => {
            view! {
                row = gtk::ListBoxRow {
                    set_widget_name: "create",

                    #[wrap(Some)]
                    set_child = &gtk::Box {
                        set_spacing: 10,

                        gtk::Image {
                            set_icon_name: Some("list-add-symbolic"),
                        },
                        gtk::Label {
                            set_xalign: 0.0,
                            set_ellipsize: pango::EllipsizeMode::End,
                            set_label: &create_label(title),
                        },
                    },
                }
            }
            row
        }
        Entry::Waiting => {
            view! {
                row = gtk::ListBoxRow {
                    set_activatable: false,
                    set_selectable: false,

                    #[wrap(Some)]
                    set_child = &gtk::Box {
                        set_spacing: 10,

                        adw::Spinner {},
                        gtk::Label {
                            set_xalign: 0.0,
                            set_label: &gettext("Indexing the vault…"),
                            add_css_class: "dim-label",
                        },
                    },
                }
            }
            row
        }
    };
    row.set_focusable(false);
    row.update_property(&[gtk::accessible::Property::Label(&entry.spoken())]);
    row
}

/// Bold accent-coloured Pango attributes over the characters at `positions`
/// (and the combining marks after them).
pub(crate) fn highlight(text: &str, positions: &[usize]) -> pango::AttrList {
    let list = pango::AttrList::new();
    let accent = palette::current().accent_text;
    let to16 = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    for (start, end) in highlight_ranges(text, positions) {
        let (start, end) = (start as u32, end as u32);
        let mut colour = pango::AttrColor::new_foreground(
            to16(accent.red()),
            to16(accent.green()),
            to16(accent.blue()),
        );
        colour.set_start_index(start);
        colour.set_end_index(end);
        let mut weight = pango::AttrInt::new_weight(pango::Weight::Bold);
        weight.set_start_index(start);
        weight.set_end_index(end);
        list.insert(colour);
        list.insert(weight);
    }
    list
}

impl Inner {
    /// Wire the popover to this editor: row clicks, selection, focus, and
    /// the key controller. Called once, after the editor is in its `Rc`.
    pub(super) fn install_completion(self: &std::rc::Rc<Self>) {
        let w = std::rc::Rc::downgrade(self);
        self.complete.list.connect_row_activated(move |_, row| {
            if let Some(i) = w.upgrade() {
                i.complete.shown.borrow_mut().selected = row.index().max(0) as usize;
                i.complete_choose();
            }
        });
        let w = std::rc::Rc::downgrade(self);
        self.complete.list.connect_row_selected(move |_, row| {
            let (Some(i), Some(row)) = (w.upgrade(), row) else {
                return;
            };
            let n = row.index().max(0) as usize;
            let spoken = {
                let mut shown = i.complete.shown.borrow_mut();
                shown.selected = n;
                shown.entries.get(n).map(Entry::spoken)
            };
            // The focus stays in the editor, so the selection is announced
            // (ED-16, accessibility).
            if let Some(s) = spoken {
                i.complete
                    .popover
                    .announce(&s, gtk::AccessibleAnnouncementPriority::Medium);
            }
        });
        // Keys: capture phase, so the popover sees them before the view.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.set_name(Some("burrow-keys"));
        let w = std::rc::Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, mods| match w.upgrade() {
            Some(i) if i.complete_key(key, mods) => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        });
        self.view.add_controller(keys);
        // The session ends when the editor loses focus.
        let focus = gtk::EventControllerFocus::new();
        let w = std::rc::Rc::downgrade(self);
        focus.connect_leave(move |_| {
            if let Some(i) = w.upgrade() {
                i.complete.close();
            }
        });
        self.view.add_controller(focus);
        // An input method's composition (Japanese and the like) owns Enter,
        // Esc and the arrows until it commits.
        let w = std::rc::Rc::downgrade(self);
        self.view.connect_preedit_changed(move |_, text| {
            if let Some(i) = w.upgrade() {
                i.complete.preedit.set(!text.is_empty());
            }
        });
        // Accessibility: the view says it has a list open, and which.
        self.view
            .update_relation(&[gtk::accessible::Relation::Controls(&[self
                .complete
                .list
                .upcast_ref()])]);
        self.view
            .update_state(&[gtk::accessible::State::Expanded(Some(false))]);
        let w = self.view.downgrade();
        self.complete.popover.connect_map(move |_| {
            if let Some(v) = w.upgrade() {
                v.update_state(&[gtk::accessible::State::Expanded(Some(true))]);
            }
        });
        let w = self.view.downgrade();
        self.complete.popover.connect_unmap(move |_| {
            if let Some(v) = w.upgrade() {
                v.update_state(&[gtk::accessible::State::Expanded(Some(false))]);
            }
        });
        // The popover stays at the cursor when the view scrolls or rewraps:
        // the scroll position and the content's height change.
        let w = std::rc::Rc::downgrade(self);
        let follow = move |a: &gtk::Adjustment| {
            let w = w.clone();
            a.connect_value_changed({
                let w = w.clone();
                move |_| {
                    if let Some(i) = w.upgrade() {
                        i.schedule_completion();
                    }
                }
            });
            a.connect_changed(move |_| {
                if let Some(i) = w.upgrade() {
                    i.schedule_completion();
                }
            });
        };
        if let Some(a) = self.view.vadjustment() {
            follow(&a);
        }
        // A scrolled window gives the view its own adjustments later.
        self.view
            .connect_notify_local(Some("vadjustment"), move |v, _| {
                if let Some(a) = v.vadjustment() {
                    follow(&a);
                }
            });
        // The popover follows the text and the cursor. A change made by a
        // key that edits is the user's (`open_on_edit`).
        let w = std::rc::Rc::downgrade(self);
        self.buffer.connect_changed(move |_| {
            if let Some(i) = w.upgrade() {
                if i.complete.edit_key.get() {
                    i.complete.edited.set(true);
                }
                i.schedule_completion();
            }
        });
        let w = std::rc::Rc::downgrade(self);
        self.buffer
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.schedule_completion();
                }
            });
    }

    /// Update the popover once the edit that asked for it has settled: after
    /// the re-parse and GTK's line validation (§6.1 G9), so the cursor's
    /// rectangle is right.
    pub(super) fn schedule_completion(&self) {
        let c = &self.complete;
        if (!c.active.get() && c.closer.borrow().is_none() && !c.edited.get())
            || c.pending.replace(true)
        {
            return;
        }
        let w = self.me.borrow().clone();
        glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            if let Some(i) = w.upgrade() {
                i.complete.pending.set(false);
                i.update_completion();
            }
            glib::ControlFlow::Break
        });
    }

    /// The link the (collapsed) cursor is in.
    fn link_context(&self) -> Option<(Context, Pos)> {
        let b = &self.buffer;
        let cur = b.iter_at_mark(&b.get_insert());
        if cur != b.iter_at_mark(&b.selection_bound()) {
            return None;
        }
        let at = to_pos(&cur);
        let mut start = cur;
        start.set_line_offset(0);
        let mut end = cur;
        if !end.ends_line() {
            end.forward_to_line_end();
        }
        let line = b.text(&start, &end, true);
        Some((context(line.as_str(), at.col as usize)?, at))
    }

    /// A mark just after the `[[` of the link at `ctx` on the cursor's line.
    /// Left gravity: text typed right there goes after it, so it stays put.
    fn link_mark(&self, ctx: &Context, at: Pos) -> gtk::TextMark {
        let it = self.view.iter_at(Pos::new(at.line, ctx.start as i32));
        self.buffer.create_mark(None, &it, true)
    }

    /// Does `mark` stand just after the `[[` of the link at `ctx`?
    fn marks_link(&self, mark: &gtk::TextMark, ctx: &Context, at: Pos) -> bool {
        let it = self.buffer.iter_at_mark(mark);
        it.line() == at.line && it.line_index() as usize == ctx.start
    }

    /// The link the cursor is in, if it is the one this session started in.
    fn session_link(&self) -> Option<(Context, Pos)> {
        let (ctx, at) = self.link_context()?;
        let anchor = self.complete.anchor.borrow();
        self.marks_link(anchor.as_ref()?, &ctx, at)
            .then_some((ctx, at))
    }

    /// End a session whose cursor has left its link. Keys check this too:
    /// a key can arrive before the idle update that follows a click.
    fn leave_moved_session(&self) {
        let c = &self.complete;
        if !c.active.get() || self.session_link().is_some() {
            return;
        }
        if self.cursor_at_closer() {
            // Between the two `]` of a step: the list is done, the second
            // `]` may still step over (ED-16).
            c.stop();
        } else {
            c.close();
        }
    }

    /// ED-16: typing or deleting inside the
    /// target or the heading of a link that is there already starts a
    /// session, as typing `[[` does, so the list shows what the link could
    /// say. Moving the cursor into a link doesn't; nor does an edit in the
    /// alias, in code, or in the link Esc was pressed in.
    fn open_on_edit(&self) {
        let c = &self.complete;
        if !c.edited.replace(false) || c.active.get() || !self.view.is_editable() {
            return;
        }
        let Some((ctx, at)) = self.link_context() else {
            drop_mark(&c.dismissed);
            return;
        };
        let held = c
            .dismissed
            .borrow()
            .as_ref()
            .is_some_and(|m| self.marks_link(m, &ctx, at));
        if held {
            return;
        }
        drop_mark(&c.dismissed);
        if ctx.close.is_none() || ctx.stage == Stage::Alias || self.in_code(at) {
            return;
        }
        drop_mark(&c.anchor);
        *c.anchor.borrow_mut() = Some(self.link_mark(&ctx, at));
        c.active.set(true);
    }

    /// Re-read the cursor's link and show, move or hide the popover.
    pub(super) fn update_completion(&self) {
        let c = &self.complete;
        self.leave_moved_session();
        self.open_on_edit();
        if !c.active.get() {
            c.hide();
            // The closer is only good for the `]` typed right at it.
            if !self.cursor_at_closer() {
                c.close();
            }
            return;
        }
        let Some((ctx, at)) = self.session_link() else {
            c.close();
            return;
        };
        if ctx.stage == Stage::Alias {
            c.close();
            return;
        }
        let key = (ctx.stage, ctx.query.clone());
        if c.shown.borrow().key.as_ref() != Some(&key) {
            let entries = self.entries_for(&ctx);
            if entries.is_empty() {
                // No results: nothing to show, but typing on may bring some.
                c.hide();
                return;
            }
            self.show_entries(entries, key);
        } else if c.shown.borrow().entries.is_empty() {
            return;
        }
        c.ui.set_stage(ctx.stage);
        self.point_popover(at);
    }

    /// The rows for what is typed.
    fn entries_for(&self, ctx: &Context) -> Vec<Entry> {
        let src = self.complete.source.borrow();
        let Some(src) = src.as_ref() else {
            return Vec::new();
        };
        if ctx.stage == Stage::Heading && ctx.target.trim().is_empty() {
            // `[[#`: this note's own headings, as typed now.
            self.reparse_if_stale();
            let st = self.state.borrow();
            let own: Vec<String> = burrow_core::index::headings(&self.text(), &st.model)
                .into_iter()
                .map(|h| h.text)
                .collect();
            return rank_headings(&own, &ctx.query)
                .into_iter()
                .map(Entry::Item)
                .collect();
        }
        vault_entries(src, ctx)
    }

    fn show_entries(&self, entries: Vec<Entry>, key: (Stage, String)) {
        let c = &self.complete;
        let first = c.ui.fill(&entries);
        *c.shown.borrow_mut() = Shown {
            entries,
            selected: first,
            key: Some(key),
        };
        c.ui.select(first);
    }

    /// Point the popover at the cursor (§6.1 G1: the cursor's own location,
    /// never `iter_location`) and show it.
    fn point_popover(&self, at: Pos) {
        let it = self.view.iter_at(at);
        let r = self.view.pos_rect(&it);
        let (x, y) = self
            .view
            .buffer_to_window_coords(gtk::TextWindowType::Widget, r.x(), r.y());
        let p = &self.complete.popover;
        crate::popover_anchor::point_plain(p, &gdk::Rectangle::new(x, y, 1, r.height()));
        if p.is_visible() {
            p.present();
        } else {
            p.popup();
        }
    }

    /// Move the selection by `by` rows, wrapping, over the selectable ones.
    fn complete_move(&self, by: i32) {
        let c = &self.complete;
        let n = c.shown.borrow().entries.len() as i32;
        let waiting = matches!(c.shown.borrow().entries.first(), Some(Entry::Waiting));
        if n == 0 || waiting {
            return;
        }
        let at = c.shown.borrow().selected as i32;
        let to = (at + by).rem_euclid(n);
        if let Some(row) = c.list.row_at_index(to) {
            c.list.select_row(Some(&row));
        }
    }

    /// Choose the selected row.
    fn complete_choose(&self) {
        let (entry, ctx) = {
            let shown = self.complete.shown.borrow();
            let Some(entry) = shown.entries.get(shown.selected).cloned() else {
                return;
            };
            drop(shown);
            let Some((ctx, _)) = self.session_link() else {
                self.complete.close();
                return;
            };
            (entry, ctx)
        };
        if entry == Entry::Waiting {
            return;
        }
        let chosen = {
            let src = self.complete.source.borrow();
            src.as_ref().and_then(|s| chosen_text(s, entry))
        };
        let Some((insert, alias)) = chosen else {
            // A note that couldn't be made.
            self.complete.close();
            return;
        };
        self.apply_splice(&splice_choice(&ctx, &insert, alias.as_deref()));
        self.complete.close();
    }

    /// Tab: fill the selected result in and stay in the link with the list
    /// open (`splice_tab`), as one undo step. On "Create note" the typed
    /// text stays as it is.
    fn complete_tab(&self) {
        let suggestion = {
            let shown = self.complete.shown.borrow();
            match shown.entries.get(shown.selected) {
                Some(Entry::Item(s)) => Some(s.clone()),
                _ => None,
            }
        };
        let Some(s) = suggestion else { return };
        let Some((ctx, _)) = self.session_link() else {
            self.complete.close();
            return;
        };
        // The update after the edit lists what the link now says.
        self.apply_splice(&splice_tab(&ctx, &s.insert, s.alias.as_deref()));
    }

    /// Replace the columns a splice names on the cursor's line, as one
    /// undo step, and put the cursor where it says (§6.1 G3: columns are
    /// clamped by `iter_at`). A splice that would write what is there only
    /// moves the cursor, so it adds no empty undo step.
    fn apply_splice(&self, s: &Fill) {
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        if s.changes_nothing(&self.cursor_line().0) {
            b.place_cursor(&self.view.iter_at(Pos::new(line, s.cursor as i32)));
            return;
        }
        b.begin_user_action();
        let mut from = self
            .view
            .iter_at(Pos::new(line, s.splice.range.start as i32));
        let mut to = self.view.iter_at(Pos::new(line, s.splice.range.end as i32));
        if from != to {
            b.delete(&mut from, &mut to);
        }
        let mut at = self
            .view
            .iter_at(Pos::new(line, s.splice.range.start as i32));
        b.insert(&mut at, &s.splice.text);
        b.end_user_action();
        b.place_cursor(&self.view.iter_at(Pos::new(line, s.cursor as i32)));
    }

    /// Is `p` inside inline code or a code block? (ED-16: no auto-brackets
    /// there.)
    pub(super) fn in_code(&self, p: Pos) -> bool {
        self.reparse_if_stale();
        self.state
            .borrow()
            .model
            .styles
            .iter()
            .any(|(s, r)| match s {
                Style::InlineCode => r.start < p && p < r.end,
                Style::CodeBlock => r.start.line <= p.line && p.line <= r.end.line,
                _ => false,
            })
    }

    /// The text of the cursor's line and the cursor's byte column.
    fn cursor_line(&self) -> (String, usize) {
        let b = &self.buffer;
        let cur = b.iter_at_mark(&b.get_insert());
        let mut start = cur;
        start.set_line_offset(0);
        let mut end = cur;
        if !end.ends_line() {
            end.forward_to_line_end();
        }
        (
            b.text(&start, &end, true).to_string(),
            cur.line_index() as usize,
        )
    }

    fn collapsed(&self) -> bool {
        let b = &self.buffer;
        b.iter_at_mark(&b.get_insert()) == b.iter_at_mark(&b.selection_bound())
    }

    /// The link popup's result list (the view's `Controls` relation names
    /// it with the callout picker's, ED-23).
    pub(super) fn complete_list(&self) -> &gtk::ListBox {
        &self.complete.list
    }

    /// A key on the view. True if the popover or a bracket rule took it.
    pub(super) fn complete_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        // An input method is composing: its keys are its own.
        if self.complete.preedit.get() {
            return false;
        }
        self.note_edit_key(key, mods);
        self.leave_moved_session();
        if self.complete.is_open() && mods.is_empty() {
            match key {
                gdk::Key::Escape => {
                    // Closes it and leaves the text as it is; edits in this
                    // link don't open it again (`open_on_edit`).
                    let here = self
                        .link_context()
                        .map(|(ctx, at)| self.link_mark(&ctx, at));
                    drop_mark(&self.complete.dismissed);
                    *self.complete.dismissed.borrow_mut() = here;
                    self.complete.close();
                    return true;
                }
                gdk::Key::Up | gdk::Key::KP_Up => {
                    self.complete_move(-1);
                    return true;
                }
                gdk::Key::Down | gdk::Key::KP_Down => {
                    self.complete_move(1);
                    return true;
                }
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::Tab => {
                    // While the vault is indexing there is nothing to
                    // choose: close, and the key does what it always does.
                    if self.waiting() {
                        self.complete.close();
                        return false;
                    }
                    if key == gdk::Key::Tab {
                        self.complete_tab();
                    } else {
                        self.complete_choose();
                    }
                    return true;
                }
                _ => {}
            }
        }
        // Shift makes `|` and `#` on most layouts; nothing else may be held.
        if !(mods - gdk::ModifierType::SHIFT_MASK).is_empty()
            || !self.view.is_editable()
            || !self.collapsed()
        {
            return false;
        }
        if key == gdk::Key::BackSpace && mods.is_empty() {
            return self.backspace_pairs();
        }
        match key.to_unicode() {
            Some('[') => self.open_brackets(),
            Some(']') => self.step_over(),
            Some('|') => self.complete_pipe(),
            Some('#') => self.complete_hash(),
            _ => false,
        }
    }

    /// Remember that the key being handled can edit the text, until GTK is
    /// done with it (`open_on_edit`). Pasting, undo and the like don't count.
    fn note_edit_key(&self, key: gdk::Key, mods: gdk::ModifierType) {
        let edits = match key {
            gdk::Key::BackSpace | gdk::Key::Delete | gdk::Key::KP_Delete => true,
            _ => {
                (mods - gdk::ModifierType::SHIFT_MASK).is_empty()
                    && key.to_unicode().is_some_and(|c| !c.is_control())
            }
        };
        if !edits || self.complete.edit_key.replace(true) {
            return;
        }
        // The key's own change happens while it is handled, before any idle.
        let w = self.me.borrow().clone();
        glib::idle_add_local_once(move || {
            if let Some(i) = w.upgrade() {
                i.complete.edit_key.set(false);
            }
        });
    }

    /// The second `[` of `[[`: close the link and open the popover.
    fn open_brackets(&self) -> bool {
        let (line, col) = self.cursor_line();
        let (before, after) = (&line[..col], &line[col..]);
        if !before.ends_with('[') || before.ends_with("[[") || after.starts_with("]]") {
            return false;
        }
        let at = to_pos(&self.buffer.iter_at_mark(&self.buffer.get_insert()));
        if self.in_code(at) {
            return false;
        }
        let b = &self.buffer;
        b.begin_user_action();
        b.insert_at_cursor("[]]");
        b.end_user_action();
        let mut cur = b.iter_at_mark(&b.get_insert());
        cur.backward_chars(2);
        b.place_cursor(&cur);
        self.complete.close();
        drop_mark(&self.complete.dismissed);
        *self.complete.closer.borrow_mut() = Some(b.create_mark(None, &cur, false));
        *self.complete.anchor.borrow_mut() = Some(b.create_mark(None, &cur, true));
        self.complete.active.set(true);
        self.schedule_completion();
        true
    }

    /// The cursor is where the `]]` this session added starts (or, after
    /// one `]`, between its two).
    fn cursor_at_closer(&self) -> bool {
        let mark = self.complete.closer.borrow();
        let Some(m) = mark.as_ref() else {
            return false;
        };
        let b = &self.buffer;
        b.iter_at_mark(m) == b.iter_at_mark(&b.get_insert())
    }

    /// `]` over the `]]` the editor added, and only that one (ED-16): step
    /// over it. The first `]` moves the mark along, the second ends it.
    fn step_over(&self) -> bool {
        if !self.cursor_at_closer() {
            return false;
        }
        let b = &self.buffer;
        let mut cur = b.iter_at_mark(&b.get_insert());
        if cur.char() != ']' {
            return false;
        }
        cur.forward_char();
        b.place_cursor(&cur);
        let mark = self.complete.closer.borrow().clone();
        if let Some(m) = mark {
            if cur.char() == ']' {
                b.move_mark(&m, &cur);
            } else {
                self.complete.close();
            }
        }
        true
    }

    /// The selected row is the "Indexing the vault…" one.
    fn waiting(&self) -> bool {
        let shown = self.complete.shown.borrow();
        matches!(shown.entries.get(shown.selected), Some(Entry::Waiting))
    }

    /// Backspace straight after `[[` and before `]]` removes both pairs.
    fn backspace_pairs(&self) -> bool {
        let (line, col) = self.cursor_line();
        if !(line[..col].ends_with("[[") && line[col..].starts_with("]]")) {
            return false;
        }
        let b = &self.buffer;
        let n = Pos::new(b.iter_at_mark(&b.get_insert()).line(), col as i32);
        b.begin_user_action();
        let mut from = self.view.iter_at(Pos::new(n.line, n.col - 2));
        let mut to = self.view.iter_at(Pos::new(n.line, n.col + 2));
        b.delete(&mut from, &mut to);
        b.end_user_action();
        self.complete.close();
        true
    }

    /// The selected note's link target, for `|` and `#`.
    fn selected_target(&self) -> Option<String> {
        let shown = self.complete.shown.borrow();
        match shown.entries.get(shown.selected)? {
            Entry::Item(s) => Some(s.insert.clone()),
            _ => None,
        }
    }

    /// `|`: complete the selected target and move on to the alias.
    fn complete_pipe(&self) -> bool {
        if !self.complete.is_open() {
            return false;
        }
        let Some((ctx, at)) = self.link_context() else {
            return false;
        };
        let Some(target) = self.selected_target() else {
            // Create is selected (or nothing): the typed text stays.
            return false;
        };
        let Some(s) = splice_pipe(&ctx, &target, at.col as usize) else {
            return false;
        };
        self.apply_splice(&s);
        // The alias is free text: the popover has nothing for it.
        self.complete.close();
        true
    }

    /// `#`: after a complete target, list its headings. A target that isn't
    /// complete yet is completed to the selected note first (as `|` does).
    fn complete_hash(&self) -> bool {
        if !self.complete.is_open() {
            return false;
        }
        let Some((ctx, _)) = self.link_context() else {
            return false;
        };
        // `[[#` is the note's own headings: nothing to complete first.
        if ctx.stage != Stage::Target || ctx.query.trim().is_empty() {
            return false;
        }
        let complete = {
            let src = self.complete.source.borrow();
            src.as_ref().is_some_and(|s| (s.resolves)(ctx.query.trim()))
        };
        if complete {
            // The typed text names a note: just type the `#`.
            return false;
        }
        let Some(target) = self.selected_target() else {
            return false;
        };
        match splice_hash(&ctx, &target) {
            Some(s) => {
                self.apply_splice(&s);
                true
            }
            None => false,
        }
    }
}

impl LiveEditor {
    /// ED-16: where the popover gets its notes and headings.
    pub fn set_completion(&self, source: Source) {
        self.inner.complete.set_source(source);
    }
}

#[cfg(feature = "dev")]
impl LiveEditor {
    /// A key press, as the view's key controller sees it. True if
    /// the autocomplete or a bracket rule took it.
    pub fn complete_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        self.inner.complete_key(key, mods)
    }

    /// Type `text` at the cursor, one character at a time, as
    /// the view would: the bracket and popover rules first, then the
    /// character itself as one undo step.
    pub fn type_text(&self, text: &str) {
        for ch in text.chars() {
            let key = {
                use glib::translate::FromGlib;
                // SAFETY: any keyval is a valid `Key`.
                unsafe { gdk::Key::from_glib(gdk::unicode_to_keyval(ch as u32)) }
            };
            if !self.inner.complete_key(key, gdk::ModifierType::empty()) {
                let b = &self.inner.buffer;
                b.begin_user_action();
                b.insert_at_cursor(&ch.to_string());
                b.end_user_action();
            }
            // What GTK's idles would have done between two keys.
            self.flush_completion();
        }
    }

    /// Run the popover's queued update now.
    pub fn flush_completion(&self) {
        let c = &self.inner.complete;
        if c.pending.replace(false) || c.active.get() || c.closer.borrow().is_some() {
            self.inner.update_completion();
        }
    }

    /// The rows on show (what a screen reader would read) and
    /// the selected one; `None` when the popover is closed.
    pub fn completion_rows(&self) -> Option<(Vec<String>, usize)> {
        let c = &self.inner.complete;
        if !c.is_open() {
            return None;
        }
        let shown = c.shown.borrow();
        Some((
            shown.entries.iter().map(Entry::spoken).collect(),
            shown.selected,
        ))
    }

    /// An input method's preedit, as GTK reports it (an empty
    /// string ends it).
    pub fn test_preedit(&self, text: &str) {
        self.inner
            .view
            .emit_by_name::<()>("preedit-changed", &[&text]);
    }

    /// The popover, to screenshot or measure.
    pub fn completion_popover(&self) -> gtk::Popover {
        self.inner.complete.popover.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(line: &str) -> Context {
        // The cursor is where `|` stands in the test's marked-up line... but
        // `|` is also link syntax, so the cursor is marked with `^`.
        let at = line.find('^').expect("a ^ for the cursor");
        let line = line.replacen('^', "", 1);
        context(&line, at).expect("inside a link")
    }

    #[test]
    fn no_link_no_context() {
        assert!(context("plain text", 5).is_none());
        assert!(context("[[done]] after", 10).is_none());
        // Inside the brackets of an earlier link, between `[[` and `]]`.
        assert!(context("[[a]] and [b", 12).is_none());
    }

    #[test]
    fn typing_a_target() {
        let c = ctx("see [[Net^]] now");
        assert_eq!(c.stage, Stage::Target);
        assert_eq!(c.query, "Net");
        assert_eq!(c.start, 6);
        assert_eq!(c.replace, (6, 9));
        assert_eq!(c.close, Some(9));
        assert!(!c.has_alias && !c.has_heading);
    }

    #[test]
    fn the_query_is_what_comes_before_the_cursor() {
        let c = ctx("[[Ne^twork]]");
        assert_eq!(c.query, "Ne");
        // A choice replaces the whole target.
        assert_eq!(c.replace, (2, 9));
    }

    #[test]
    fn an_unclosed_link_replaces_only_up_to_the_cursor() {
        let c = ctx("[[Net^ and more");
        assert_eq!(c.close, None);
        assert_eq!(c.replace, (2, 5));
        // Another link opening after the cursor isn't this link's end.
        let c = ctx("[[Net^ and [[other]]");
        assert_eq!(c.close, None);
    }

    #[test]
    fn a_heading_after_a_hash() {
        let c = ctx("[[Network notes#Se^tup]]");
        assert_eq!(c.stage, Stage::Heading);
        assert_eq!(c.target, "Network notes");
        assert_eq!(c.query, "Se");
        assert_eq!(c.replace, (16, 21));
        assert!(c.has_heading);
    }

    #[test]
    fn the_hash_itself_is_still_the_target() {
        let c = ctx("[[Network notes^#Setup]]");
        assert_eq!(c.stage, Stage::Target);
        assert_eq!(c.replace, (2, 15));
        assert!(c.has_heading);
    }

    #[test]
    fn after_a_pipe_it_is_the_alias() {
        let c = ctx("[[Network notes|my ^alias]]");
        assert_eq!(c.stage, Stage::Alias);
        assert_eq!(c.query, "my ");
        let c = ctx("[[Network notes#Setup|a^]]");
        assert_eq!(c.stage, Stage::Alias);
        assert_eq!(c.target, "Network notes");
    }

    #[test]
    fn a_target_before_an_existing_alias() {
        let c = ctx("[[Net^|alias]]");
        assert_eq!(c.stage, Stage::Target);
        assert!(c.has_alias);
        assert_eq!(c.replace, (2, 5));
    }

    #[test]
    fn choosing_a_target_puts_the_cursor_after_the_brackets() {
        let c = ctx("a [[Net^]] b");
        let s = splice_choice(&c, "Homelab/Network notes", None);
        assert_eq!(s.splice.text, "Homelab/Network notes");
        assert_eq!(s.splice.range, 4..7);
        // `a [[Homelab/Network notes]]`: the cursor is after `]]`.
        assert_eq!(s.cursor, 4 + "Homelab/Network notes".len() + 2);
    }

    #[test]
    fn an_alias_result_writes_the_alias() {
        let c = ctx("[[Nic^]]");
        let s = splice_choice(&c, "Aliased", Some("Nick"));
        assert_eq!(s.splice.text, "Aliased|Nick");
        assert_eq!(s.cursor, 2 + "Aliased|Nick".len() + 2);
        // Not over an alias that is there.
        let c = ctx("[[Nic^|mine]]");
        assert_eq!(
            splice_choice(&c, "Aliased", Some("Nick")).splice.text,
            "Aliased"
        );
    }

    #[test]
    fn a_missing_closer_is_added() {
        let c = ctx("[[Net^ and more");
        let s = splice_choice(&c, "Network", None);
        assert_eq!(s.splice.text, "Network]]");
        assert_eq!(s.cursor, 2 + "Network]]".len());
    }

    #[test]
    fn a_heading_choice_replaces_the_heading_part() {
        let c = ctx("[[Note#Se^]]");
        let s = splice_choice(&c, "Setup  and\tusage", None);
        assert_eq!(s.splice.text, "Setup and usage");
        assert_eq!(s.splice.range, 7..9);
        assert_eq!(s.cursor, 7 + "Setup and usage".len() + 2);
        // Characters that would break the link are dropped.
        let s = splice_choice(&c, "A [b] | c#d^e", None);
        assert_eq!(s.splice.text, "A b cde");
    }

    #[test]
    fn a_pipe_completes_the_target_and_moves_on() {
        let c = ctx("[[Net^]]");
        let s = splice_pipe(&c, "Network notes", 5).unwrap();
        assert_eq!(s.splice.text, "Network notes|");
        assert_eq!(s.cursor, 2 + "Network notes|".len());
        // Not once there is a heading or an alias.
        assert!(splice_pipe(&ctx("[[Net^#H]]"), "Network", 5).is_none());
        assert!(splice_pipe(&ctx("[[Net^|a]]"), "Network", 5).is_none());
        // An unclosed link gets its `]]`, after the cursor.
        let c = ctx("[[Net^");
        assert_eq!(
            splice_pipe(&c, "Network", 5).unwrap().splice.text,
            "Network|]]"
        );
    }

    #[test]
    fn a_hash_completes_the_target_for_its_headings() {
        let c = ctx("[[Net^]]");
        let s = splice_hash(&c, "Network notes").unwrap();
        assert_eq!(s.splice.text, "Network notes#");
        assert_eq!(s.cursor, 2 + "Network notes#".len());
        assert!(splice_hash(&ctx("[[Net^#H]]"), "Network").is_none());
    }

    #[test]
    fn tab_fills_the_target_and_stays_in_the_link() {
        let c = ctx("a [[Net^]] b");
        let s = splice_tab(&c, "Homelab/Network notes", None);
        assert_eq!(s.splice.text, "Homelab/Network notes");
        assert_eq!(s.splice.range, 4..7);
        // `a [[Homelab/Network notes|]]`: the cursor is before `]]`.
        assert_eq!(s.cursor, 4 + "Homelab/Network notes".len());
        // An unclosed link gets its `]]` after the cursor.
        let s = splice_tab(&ctx("[[Net^ and more"), "Network", None);
        assert_eq!(s.splice.text, "Network]]");
        assert_eq!(s.cursor, 2 + "Network".len());
    }

    #[test]
    fn tab_on_an_alias_leaves_the_cursor_after_the_alias() {
        let s = splice_tab(&ctx("[[Nic^]]"), "Aliased", Some("Nick"));
        assert_eq!(s.splice.text, "Aliased|Nick");
        assert_eq!(s.cursor, 2 + "Aliased|Nick".len());
    }

    #[test]
    fn tab_on_a_heading_fills_the_heading() {
        let c = ctx("[[Note#Se^|alias]]");
        let s = splice_tab(&c, "Setup", None);
        assert_eq!(s.splice.range, 7..9);
        assert_eq!(s.splice.text, "Setup");
        assert_eq!(s.cursor, 7 + "Setup".len());
    }

    #[test]
    fn a_second_tab_changes_nothing() {
        let line = "a [[Network notes]] b";
        let c = ctx("a [[Network notes^]] b");
        assert!(splice_tab(&c, "Network notes", None).changes_nothing(line));
        assert!(!splice_tab(&c, "Network printer", None).changes_nothing(line));
        // A link with no `]]` yet still gets one.
        let c = ctx("[[Net^ and more");
        assert!(!splice_tab(&c, "Net", None).changes_nothing("[[Net and more"));
    }

    #[test]
    fn editing_a_target_replaces_all_of_it_and_keeps_the_rest() {
        // The cursor in the middle of a link that is there already: the
        // query is what comes before it, a choice replaces the whole target
        // up to the `#heading` and `|alias`, which stay.
        let c = ctx("See [[Netw^ork printer#Setup|the printer]] now");
        assert_eq!(c.stage, Stage::Target);
        assert_eq!(c.query, "Netw");
        let s = splice_choice(&c, "Network notes", None);
        assert_eq!(s.splice.range, 6..21);
        let line = "See [[Network printer#Setup|the printer]] now";
        let out = format!(
            "{}{}{}",
            &line[..s.splice.range.start],
            s.splice.text,
            &line[s.splice.range.end..]
        );
        assert_eq!(out, "See [[Network notes#Setup|the printer]] now");
        // Enter: the cursor after the link's `]]`.
        assert_eq!(&out[s.cursor - 2..s.cursor], "]]");
        assert_eq!(&out[s.cursor..], " now");
        // An embed is a link too.
        assert_eq!(ctx("![[Pic^]]").stage, Stage::Target);
    }

    #[test]
    fn an_alias_result_never_goes_before_a_heading() {
        // `[[Aliased|Nick#Setup]]` would be a broken link: the alias is
        // left out when a heading follows.
        let c = ctx("[[Nic^#Setup]]");
        assert_eq!(
            splice_choice(&c, "Aliased", Some("Nick")).splice.text,
            "Aliased"
        );
        assert_eq!(
            splice_tab(&c, "Aliased", Some("Nick")).splice.text,
            "Aliased"
        );
    }

    #[test]
    fn headings_rank_by_match_then_by_order() {
        let hs: Vec<String> = ["Setup", "Services", "Notes on setup", "Usage"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let got: Vec<String> = rank_headings(&hs, "se")
            .into_iter()
            .map(|s| s.label)
            .collect();
        // `Usage` has an s and then an e too: a fuzzy match, ranked last.
        assert_eq!(got, ["Setup", "Services", "Notes on setup", "Usage"]);
        // No query: all, in document order.
        let got: Vec<String> = rank_headings(&hs, "")
            .into_iter()
            .map(|s| s.label)
            .collect();
        assert_eq!(got, hs);
    }
}
