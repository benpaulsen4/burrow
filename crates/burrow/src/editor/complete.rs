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
//!
//! The keys, the bracket rules and the choices (`Links`) are written over
//! `LinkText`, the text and cursor they work on: the editor's buffer here,
//! a property value's entry in `properties/link_entry.rs`.

use super::{Inner, LiveEditor, to_pos, view};
use crate::i18n::gettext;
use crate::ui::keys::{self, Nav};
use crate::ui::suggest::{Entry, row_for};
use burrow_core::edit::Splice;
pub use burrow_core::links::complete::{
    Context, Fill, MAX_RESULTS, Stage, Suggestion, context, rank_headings, splice_choice,
    splice_hash, splice_pipe, splice_tab,
};
use burrow_core::markdown::{Pos, Style};
// `view!` by its own name: xgettext skips a macro called by its path
// (`relm4::view!`), and the strings in it would miss the catalog (§15).
use relm4::gtk::{self, gdk, glib, prelude::*};
use relm4::view;
use std::cell::{Cell, RefCell};
use std::ops::Range;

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

/// The editor's autocomplete: the controller, and the session it keeps
/// around it. Built with the view; wired to the editor by
/// `Inner::install_completion`.
pub(super) struct Completion {
    links: Links<gtk::TextMark>,
    source: RefCell<Option<Source>>,
    /// A session is on: `[[` was typed and the cursor hasn't left it.
    active: Cell<bool>,
    /// An idle update is queued.
    pending: Cell<bool>,
    /// The key being handled can edit the text (a character, Backspace,
    /// Delete): a change it makes counts as the user's edit.
    edit_key: Cell<bool>,
    /// The user edited the text since the last update: an edit inside a
    /// link opens the list (`open_on_edit`).
    edited: Cell<bool>,
    /// Just after the `[[` of the link this session started in: a choice
    /// may only rewrite that link.
    anchor: RefCell<Option<gtk::TextMark>>,
}

#[derive(Default)]
struct Shown {
    entries: Vec<Entry>,
    selected: usize,
    /// What the rows were made for, so a scroll doesn't reset the choice.
    key: Option<(Stage, String)>,
}

/// The popover itself: the result list and the footer of key hints (B3).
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

/// What a key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    /// Not the autocomplete's: the text and its owner handle it.
    Pass,
    /// Handled here.
    Took,
    /// Enter wrote a choice, and the popover closed.
    Chose,
}

/// A place `LinkText` keeps in its text for `Links`.
pub(crate) trait LinkMark: Clone {
    /// Take it out of the text.
    fn delete(self);
}

impl LinkMark for gtk::TextMark {
    fn delete(self) {
        if let Some(b) = self.buffer() {
            b.delete_mark(&self);
        }
    }
}

/// The text a link is completed in, with its cursor: the editor's buffer
/// and view, or a property value's entry. `Links` works through it.
/// Columns are bytes of the cursor's line.
pub(crate) trait LinkText {
    type Mark: LinkMark;
    /// The keys are the controller's: no input method is composing, and
    /// the text completes links now.
    fn completes(&self) -> bool;
    /// The bracket rules may edit the text.
    fn editable(&self) -> bool;
    /// The cursor's line (an entry's whole text) and the cursor's column in
    /// it. `None` while text is selected.
    fn cursor_line(&self) -> Option<(String, usize)>;
    /// The cursor's column; the editor gives it while text is selected too
    /// (its closer is kept then), an entry doesn't.
    fn cursor_col(&self) -> Option<usize> {
        self.cursor_line().map(|(_, col)| col)
    }
    /// The link the list is for, while the cursor is in it.
    fn list_link(&self) -> Option<Context>;
    /// Replace `range` of the cursor's line with `text`, as one undo step,
    /// and put the cursor at `cursor`.
    fn replace(&self, range: Range<usize>, text: &str, cursor: usize);
    /// Put the cursor at `col` of its line.
    fn set_cursor(&self, col: usize);
    /// A mark at `col` of the cursor's line. `left`: text typed right at it
    /// goes after it, so it stays put.
    fn mark(&self, col: usize, left: bool) -> Self::Mark;
    /// The mark's column, if it is on the cursor's line.
    fn mark_col(&self, mark: &Self::Mark) -> Option<usize>;
    /// Move the mark to `col` of the cursor's line.
    fn move_mark(&self, mark: &mut Self::Mark, col: usize);
    /// Is `col` in code? No pairs there (ED-16).
    fn code_at(&self, col: usize) -> bool;
    /// Where the popover points, in its parent's coordinates.
    fn anchor(&self) -> Option<gdk::Rectangle>;
    /// Ask the vault; `None` if nothing can be asked.
    fn with_source<R>(&self, f: impl FnOnce(&Source) -> R) -> Option<R>;
    /// End the list, and whatever the text keeps with it. It must call
    /// `Links::close`, which drops the closer.
    fn close(&self);
    /// Before `Links::key` handles a key.
    fn before_key(&self, _key: gdk::Key, _mods: gdk::ModifierType) {}
    /// `[[` was typed: the list is for the link the cursor is in now.
    fn started(&self) {}
}

/// The second `[` of `[[`, typed at `col` of `line`: `[]]` goes in, with
/// the cursor inside the link. Not after `[[`, nor before a `]]` already
/// there.
fn open_pair(line: &str, col: usize) -> Option<Fill> {
    let (before, after) = (line.get(..col)?, &line[col..]);
    if !before.ends_with('[') || before.ends_with("[[") || after.starts_with("]]") {
        return None;
    }
    Some(Fill {
        splice: Splice::new(col..col, "[]]"),
        cursor: col + 1,
    })
}

/// Backspace at `col` of `line`, just after `[[` and before `]]`: both
/// pairs go.
fn backspace_pair(line: &str, col: usize) -> Option<Fill> {
    let (before, after) = (line.get(..col)?, &line[col..]);
    (before.ends_with("[[") && after.starts_with("]]")).then(|| Fill {
        splice: Splice::new(col - 2..col + 2, ""),
        cursor: col - 2,
    })
}

/// The wikilink autocomplete of one text: the popover and its rows, the
/// keys while it is open, the bracket rules, and the choices (ED-16). The
/// editor's view and a property value's entry each have one, and drive it
/// through `LinkText`.
pub(crate) struct Links<M> {
    pub(crate) ui: LinkPopover,
    shown: RefCell<Shown>,
    /// Where the `]]` added by `[[` starts: `]` steps over it only there,
    /// never over brackets the user wrote (ED-16, §20).
    closer: RefCell<Option<M>>,
    /// Just after the `[[` of the link Esc closed the list in: edits there
    /// leave it closed until the user edits somewhere else.
    dismissed: RefCell<Option<M>>,
}

/// Take a mark out of its slot and out of the text.
fn drop_mark<M: LinkMark>(slot: &RefCell<Option<M>>) {
    let mark = slot.borrow_mut().take();
    if let Some(m) = mark {
        m.delete();
    }
}

impl<M: LinkMark> Links<M> {
    /// With the popover parented to `parent`.
    pub(crate) fn new(parent: &impl IsA<gtk::Widget>) -> Self {
        let ui = LinkPopover::new();
        ui.popover.set_parent(parent);
        Self {
            ui,
            shown: RefCell::default(),
            closer: RefCell::new(None),
            dismissed: RefCell::new(None),
        }
    }

    /// `owner` says whether it has the list open (accessibility).
    pub(crate) fn expand_on(&self, owner: &impl IsA<gtk::Widget>) {
        for (signal, open) in [("map", true), ("unmap", false)] {
            let w = owner.as_ref().downgrade();
            self.ui.popover.connect_local(signal, false, move |_| {
                if let Some(w) = w.upgrade() {
                    w.update_state(&[gtk::accessible::State::Expanded(Some(open))]);
                }
                None
            });
        }
    }

    /// Before the popover's parent goes: a popover left parented to it
    /// would warn.
    pub(crate) fn dispose(&self) {
        drop_mark(&self.closer);
        drop_mark(&self.dismissed);
        if self.ui.popover.parent().is_some() {
            self.ui.popover.popdown();
            self.ui.popover.unparent();
        }
    }

    /// The popover is on screen.
    pub(crate) fn is_open(&self) -> bool {
        self.ui.popover.is_visible()
    }

    pub(crate) fn hide(&self) {
        if self.ui.popover.is_visible() {
            self.ui.popover.popdown();
        }
        *self.shown.borrow_mut() = Shown::default();
    }

    /// The list is done, and so is the `]]` it could step over.
    pub(crate) fn close(&self) {
        self.hide();
        drop_mark(&self.closer);
    }

    /// The rows are stale: the next `show` makes them again.
    pub(crate) fn forget_rows(&self) {
        self.shown.borrow_mut().key = None;
    }

    /// There is a `]]` that `]` can step over.
    pub(crate) fn has_closer(&self) -> bool {
        self.closer.borrow().is_some()
    }

    /// The cursor is where the `]]` added by `[[` starts (or, after one
    /// `]`, between its two).
    pub(crate) fn at_closer(&self, t: &impl LinkText<Mark = M>) -> bool {
        let closer = self.closer.borrow();
        let (Some(m), Some(col)) = (closer.as_ref(), t.cursor_col()) else {
            return false;
        };
        t.mark_col(m) == Some(col)
    }

    /// Keep the closer only while the cursor is in the link it closes, or
    /// at it.
    pub(crate) fn keep_closer(&self, t: &impl LinkText<Mark = M>) {
        let kept = {
            let closer = self.closer.borrow();
            let Some(m) = closer.as_ref() else { return };
            let at = t.mark_col(m);
            at.zip(t.cursor_line()).is_some_and(|(at, (line, col))| {
                at == col || context(&line, col).is_some_and(|c| c.close == Some(at))
            })
        };
        if !kept {
            drop_mark(&self.closer);
        }
    }

    /// Esc closed the list in the link `ctx`, and it stays closed there.
    pub(crate) fn dismissed_at(&self, t: &impl LinkText<Mark = M>, ctx: &Context) -> bool {
        (self.dismissed.borrow().as_ref()).is_some_and(|m| t.mark_col(m) == Some(ctx.start))
    }

    pub(crate) fn forget_dismissed(&self) {
        drop_mark(&self.dismissed);
    }

    /// Show the rows for the link `ctx` (`rows` makes them, unless they are
    /// on show already) and point the popover at the text. No rows: it
    /// hides, but typing on may bring some.
    pub(crate) fn show(
        &self,
        t: &impl LinkText<Mark = M>,
        ctx: &Context,
        rows: impl FnOnce() -> Vec<Entry>,
    ) {
        let key = (ctx.stage, ctx.query.clone());
        if self.shown.borrow().key.as_ref() != Some(&key) {
            let entries = rows();
            if entries.is_empty() {
                self.hide();
                return;
            }
            let first = self.ui.fill(&entries);
            *self.shown.borrow_mut() = Shown {
                entries,
                selected: first,
                key: Some(key),
            };
            self.ui.select(first);
        } else if self.shown.borrow().entries.is_empty() {
            return;
        }
        self.ui.set_stage(ctx.stage);
        let p = &self.ui.popover;
        if let Some(r) = t.anchor() {
            crate::popover_anchor::point_plain(p, &r);
        }
        if p.is_visible() {
            p.present();
        } else {
            p.popup();
        }
    }

    /// Row `n` is selected: the focus stays in the text, so it is announced
    /// (ED-16, accessibility).
    pub(crate) fn row_selected(&self, n: usize) {
        let spoken = {
            let mut shown = self.shown.borrow_mut();
            shown.selected = n;
            shown.entries.get(n).map(Entry::spoken)
        };
        if let Some(s) = spoken {
            self.ui
                .popover
                .announce(&s, gtk::AccessibleAnnouncementPriority::Medium);
        }
    }

    /// Row `n` was clicked: choose it. False if nothing was written.
    pub(crate) fn row_activated(&self, t: &impl LinkText<Mark = M>, n: usize) -> bool {
        self.shown.borrow_mut().selected = n;
        self.choose(t)
    }

    /// A key on the text, before the text sees it.
    pub(crate) fn key(
        &self,
        t: &impl LinkText<Mark = M>,
        key: gdk::Key,
        mods: gdk::ModifierType,
    ) -> KeyOutcome {
        use KeyOutcome::{Pass, Took};
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        // An input method is composing (Japanese and the like): Enter, Esc
        // and the arrows are its own until it commits.
        if !t.completes() {
            return Pass;
        }
        t.before_key(key, mods);
        if self.is_open() && mods.is_empty() {
            match (Nav::of(key, mods), key) {
                (_, gdk::Key::Escape) => {
                    // Closes it and leaves the text as it is; edits in this
                    // link don't open it again.
                    let here = t
                        .cursor_line()
                        .and_then(|(line, col)| context(&line, col))
                        .map(|ctx| t.mark(ctx.start, true));
                    drop_mark(&self.dismissed);
                    *self.dismissed.borrow_mut() = here;
                    t.close();
                    return Took;
                }
                (Some(n @ (Nav::Up | Nav::Down)), _) => {
                    self.step(n.by());
                    return Took;
                }
                (Some(Nav::Enter), _) | (_, gdk::Key::Tab) => {
                    // While the vault is indexing there is nothing to
                    // choose: close, and the key does what it always does.
                    if self.waiting() {
                        t.close();
                        return Pass;
                    }
                    if key == gdk::Key::Tab {
                        self.tab(t);
                        return Took;
                    }
                    return if self.choose(t) {
                        KeyOutcome::Chose
                    } else {
                        Took
                    };
                }
                _ => {}
            }
        }
        // Shift makes `|` and `#` on most layouts; nothing else may be held.
        if !(mods - gdk::ModifierType::SHIFT_MASK).is_empty() || !t.editable() {
            return Pass;
        }
        let Some((line, col)) = t.cursor_line() else {
            return Pass;
        };
        let took = match (key, key.to_unicode()) {
            (gdk::Key::BackSpace, _) if mods.is_empty() => self.backspace_pairs(t, &line, col),
            (_, Some('[')) => self.open_brackets(t, &line, col),
            (_, Some(']')) => self.step_over(t, &line, col),
            (_, Some('|')) => self.pipe(t, &line, col),
            (_, Some('#')) => self.hash(t, &line, col),
            _ => false,
        };
        if took { Took } else { Pass }
    }

    /// Move the selection by `by` rows, wrapping (§20).
    fn step(&self, by: i32) {
        if self.waiting() {
            return;
        }
        let (at, n) = {
            let shown = self.shown.borrow();
            (shown.selected, shown.entries.len())
        };
        if let Some(to) = keys::step(Some(at), by, n) {
            self.ui.select(to);
        }
    }

    fn selected(&self) -> Option<Entry> {
        let shown = self.shown.borrow();
        shown.entries.get(shown.selected).cloned()
    }

    /// The selected row is the "Indexing the vault…" one.
    fn waiting(&self) -> bool {
        matches!(self.selected(), Some(Entry::Waiting))
    }

    /// The selected note's link target, for `|` and `#`.
    fn selected_target(&self) -> Option<String> {
        match self.selected()? {
            Entry::Item(s) => Some(s.insert),
            _ => None,
        }
    }

    fn apply(&self, t: &impl LinkText<Mark = M>, s: &Fill) {
        t.replace(s.splice.range.clone(), &s.splice.text, s.cursor);
    }

    /// Write the selected row and close. False if nothing was written.
    fn choose(&self, t: &impl LinkText<Mark = M>) -> bool {
        let Some(entry) = self.selected() else {
            return false;
        };
        let Some(ctx) = t.list_link() else {
            t.close();
            return false;
        };
        if entry == Entry::Waiting {
            return false;
        }
        let Some((insert, alias)) = t.with_source(|s| chosen_text(s, entry)).flatten() else {
            // A note that couldn't be made.
            t.close();
            return false;
        };
        self.apply(t, &splice_choice(&ctx, &insert, alias.as_deref()));
        t.close();
        true
    }

    /// Tab: fill the selected result in and stay in the link with the list
    /// open (`splice_tab`), as one undo step. On "Create note" the typed
    /// text stays as it is.
    fn tab(&self, t: &impl LinkText<Mark = M>) {
        let Some(Entry::Item(s)) = self.selected() else {
            return;
        };
        let Some(ctx) = t.list_link() else {
            t.close();
            return;
        };
        // The update after the edit lists what the link now says.
        self.apply(t, &splice_tab(&ctx, &s.insert, s.alias.as_deref()));
    }

    /// The second `[` of `[[`: close the link and open the popover.
    fn open_brackets(&self, t: &impl LinkText<Mark = M>, line: &str, col: usize) -> bool {
        let Some(fill) = open_pair(line, col) else {
            return false;
        };
        if t.code_at(col) {
            return false;
        }
        // The list before this one is over; this link isn't dismissed.
        t.close();
        drop_mark(&self.dismissed);
        self.apply(t, &fill);
        *self.closer.borrow_mut() = Some(t.mark(fill.cursor, false));
        t.started();
        true
    }

    /// `]` over the `]]` that `[[` added, and only that one (ED-16, §20):
    /// step over it. The first `]` moves the mark along, the second ends it.
    fn step_over(&self, t: &impl LinkText<Mark = M>, line: &str, col: usize) -> bool {
        if !self.at_closer(t) || !line[col..].starts_with(']') {
            return false;
        }
        if line[col + 1..].starts_with(']') {
            // The mark first: the cursor's move asks where it is.
            let mut mark = self.closer.borrow_mut().take();
            if let Some(m) = mark.as_mut() {
                t.move_mark(m, col + 1);
            }
            *self.closer.borrow_mut() = mark;
            t.set_cursor(col + 1);
        } else {
            t.set_cursor(col + 1);
            t.close();
        }
        true
    }

    /// Backspace straight after `[[` and before `]]` removes both pairs.
    fn backspace_pairs(&self, t: &impl LinkText<Mark = M>, line: &str, col: usize) -> bool {
        let Some(fill) = backspace_pair(line, col) else {
            return false;
        };
        self.apply(t, &fill);
        t.close();
        true
    }

    /// `|`: complete the selected target and move on to the alias.
    fn pipe(&self, t: &impl LinkText<Mark = M>, line: &str, col: usize) -> bool {
        if !self.is_open() {
            return false;
        }
        let Some(ctx) = context(line, col) else {
            return false;
        };
        let Some(target) = self.selected_target() else {
            // Create is selected (or nothing): the typed text stays.
            return false;
        };
        let Some(s) = splice_pipe(&ctx, &target, col) else {
            return false;
        };
        self.apply(t, &s);
        // The alias is free text: the popover has nothing for it.
        t.close();
        true
    }

    /// `#`: after a complete target, list its headings. A target that isn't
    /// complete yet is completed to the selected note first (as `|` does).
    fn hash(&self, t: &impl LinkText<Mark = M>, line: &str, col: usize) -> bool {
        if !self.is_open() {
            return false;
        }
        let Some(ctx) = context(line, col) else {
            return false;
        };
        // `[[#` is the note's own headings: nothing to complete first.
        if ctx.stage != Stage::Target || ctx.query.trim().is_empty() {
            return false;
        }
        if t.with_source(|s| (s.resolves)(ctx.query.trim())) == Some(true) {
            // The typed text names a note: just type the `#`.
            return false;
        }
        let Some(target) = self.selected_target() else {
            return false;
        };
        match splice_hash(&ctx, &target) {
            Some(s) => {
                self.apply(t, &s);
                true
            }
            None => false,
        }
    }

    /// The rows on show (what a screen reader would read) and the selected
    /// one.
    #[cfg(feature = "dev")]
    pub(crate) fn rows(&self) -> (Vec<String>, usize) {
        let shown = self.shown.borrow();
        (
            shown.entries.iter().map(Entry::spoken).collect(),
            shown.selected,
        )
    }
}

impl Completion {
    pub(super) fn new(view: &gtk::TextView) -> Self {
        Self {
            links: Links::new(view),
            source: RefCell::new(None),
            active: Cell::new(false),
            pending: Cell::new(false),
            edit_key: Cell::new(false),
            edited: Cell::new(false),
            anchor: RefCell::default(),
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
        self.links.forget_rows();
    }

    pub(super) fn popover(&self) -> &gtk::Popover {
        &self.links.ui.popover
    }

    /// The popover is on screen.
    pub(super) fn is_open(&self) -> bool {
        self.links.is_open()
    }

    /// Before the view goes: a popover left parented to it would warn.
    pub(super) fn dispose(&self) {
        drop_mark(&self.anchor);
        self.links.dispose();
    }

    pub(super) fn close(&self) {
        self.stop();
        self.links.close();
    }

    /// The session is over, but the `]]` it added can still be stepped over.
    fn stop(&self) {
        self.active.set(false);
        drop_mark(&self.anchor);
        self.links.hide();
    }
}

/// The editor's text for its autocomplete: the buffer at the cursor's line.
impl LinkText for Inner {
    type Mark = gtk::TextMark;

    fn completes(&self) -> bool {
        !self.preedit.composing()
    }

    fn editable(&self) -> bool {
        self.view.is_editable()
    }

    fn cursor_line(&self) -> Option<(String, usize)> {
        let b = &self.buffer;
        let cur = b.iter_at_mark(&b.get_insert());
        (cur == b.iter_at_mark(&b.selection_bound()))
            .then(|| (view::line_str(&cur).to_string(), cur.line_index() as usize))
    }

    fn cursor_col(&self) -> Option<usize> {
        let b = &self.buffer;
        Some(b.iter_at_mark(&b.get_insert()).line_index() as usize)
    }

    fn list_link(&self) -> Option<Context> {
        self.session_link().map(|(ctx, _)| ctx)
    }

    /// §6.1 G3: columns are clamped by `iter_at`. A replace that would write
    /// what is there only moves the cursor, so it adds no empty undo step.
    fn replace(&self, range: Range<usize>, text: &str, cursor: usize) {
        let b = &self.buffer;
        let cur = b.iter_at_mark(&b.get_insert());
        let line = cur.line();
        if view::line_str(&cur).get(range.clone()) == Some(text) {
            self.set_cursor(cursor);
            return;
        }
        b.begin_user_action();
        let mut from = self.view.iter_at(Pos::new(line, range.start as i32));
        let mut to = self.view.iter_at(Pos::new(line, range.end as i32));
        if from != to {
            b.delete(&mut from, &mut to);
        }
        let mut at = self.view.iter_at(Pos::new(line, range.start as i32));
        b.insert(&mut at, text);
        b.end_user_action();
        b.place_cursor(&self.view.iter_at(Pos::new(line, cursor as i32)));
    }

    fn set_cursor(&self, col: usize) {
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        b.place_cursor(&self.view.iter_at(Pos::new(line, col as i32)));
    }

    fn mark(&self, col: usize, left: bool) -> gtk::TextMark {
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        b.create_mark(None, &self.view.iter_at(Pos::new(line, col as i32)), left)
    }

    fn mark_col(&self, mark: &gtk::TextMark) -> Option<usize> {
        let b = &self.buffer;
        let it = b.iter_at_mark(mark);
        (it.line() == b.iter_at_mark(&b.get_insert()).line()).then(|| it.line_index() as usize)
    }

    fn move_mark(&self, mark: &mut gtk::TextMark, col: usize) {
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        b.move_mark(mark, &self.view.iter_at(Pos::new(line, col as i32)));
    }

    fn code_at(&self, col: usize) -> bool {
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        self.in_code(Pos::new(line, col as i32))
    }

    /// The cursor's own location (§6.1 G1), never `iter_location`.
    fn anchor(&self) -> Option<gdk::Rectangle> {
        let b = &self.buffer;
        let r = self.view.pos_rect(&b.iter_at_mark(&b.get_insert()));
        let (x, y) = self
            .view
            .buffer_to_window_coords(gtk::TextWindowType::Widget, r.x(), r.y());
        Some(gdk::Rectangle::new(x, y, 1, r.height()))
    }

    fn with_source<R>(&self, f: impl FnOnce(&Source) -> R) -> Option<R> {
        self.complete.source.borrow().as_ref().map(f)
    }

    fn close(&self) {
        self.complete.close();
    }

    fn before_key(&self, key: gdk::Key, mods: gdk::ModifierType) {
        self.note_edit_key(key, mods);
        self.leave_moved_session();
    }

    fn started(&self) {
        let c = &self.complete;
        let b = &self.buffer;
        let cur = b.iter_at_mark(&b.get_insert());
        drop_mark(&c.anchor);
        *c.anchor.borrow_mut() = Some(b.create_mark(None, &cur, true));
        c.active.set(true);
        self.schedule_completion();
    }
}

impl Inner {
    /// Wire the popover to this editor: row clicks, selection, focus, and
    /// the key controller. Called once, after the editor is in its `Rc`.
    pub(super) fn install_completion(self: &std::rc::Rc<Self>) {
        let list = &self.complete.links.ui.list;
        let w = std::rc::Rc::downgrade(self);
        list.connect_row_activated(move |_, row| {
            if let Some(i) = w.upgrade() {
                i.complete
                    .links
                    .row_activated(&*i, row.index().max(0) as usize);
            }
        });
        let w = std::rc::Rc::downgrade(self);
        list.connect_row_selected(move |_, row| {
            if let (Some(i), Some(row)) = (w.upgrade(), row) {
                i.complete.links.row_selected(row.index().max(0) as usize);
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
        // Accessibility: the view says it has a list open, and which.
        self.view
            .update_relation(&[gtk::accessible::Relation::Controls(&[list.upcast_ref()])]);
        self.view
            .update_state(&[gtk::accessible::State::Expanded(Some(false))]);
        self.complete.links.expand_on(&self.view);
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
        if (!c.active.get() && !c.links.has_closer() && !c.edited.get()) || c.pending.replace(true)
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
        let line = view::line_str(&cur);
        Some((context(line.as_str(), at.col as usize)?, at))
    }

    /// The link the cursor is in, if it is the one this session started in.
    fn session_link(&self) -> Option<(Context, Pos)> {
        let (ctx, at) = self.link_context()?;
        let anchor = self.complete.anchor.borrow();
        (self.mark_col(anchor.as_ref()?) == Some(ctx.start)).then_some((ctx, at))
    }

    /// End a session whose cursor has left its link. Keys check this too:
    /// a key can arrive before the idle update that follows a click.
    fn leave_moved_session(&self) {
        let c = &self.complete;
        if !c.active.get() || self.session_link().is_some() {
            return;
        }
        if c.links.at_closer(self) {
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
            c.links.forget_dismissed();
            return;
        };
        if c.links.dismissed_at(self, &ctx) {
            return;
        }
        c.links.forget_dismissed();
        if ctx.close.is_none() || ctx.stage == Stage::Alias || self.in_code(at) {
            return;
        }
        drop_mark(&c.anchor);
        *c.anchor.borrow_mut() = Some(self.mark(ctx.start, true));
        c.active.set(true);
    }

    /// Re-read the cursor's link and show, move or hide the popover.
    pub(super) fn update_completion(&self) {
        let c = &self.complete;
        self.leave_moved_session();
        self.open_on_edit();
        if !c.active.get() {
            c.links.hide();
            // The closer is only good for the `]` typed right at it.
            if !c.links.at_closer(self) {
                c.close();
            }
            return;
        }
        let Some((ctx, _)) = self.session_link() else {
            c.close();
            return;
        };
        if ctx.stage == Stage::Alias {
            c.close();
            return;
        }
        c.links.show(self, &ctx, || self.entries_for(&ctx));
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

    /// The link popup's result list (the view's `Controls` relation names
    /// it with the callout picker's, ED-23).
    pub(super) fn complete_list(&self) -> &gtk::ListBox {
        &self.complete.links.ui.list
    }

    /// A key on the view. True if the popover or a bracket rule took it.
    pub(super) fn complete_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        self.complete.links.key(self, key, mods) != KeyOutcome::Pass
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
        if c.pending.replace(false) || c.active.get() || c.links.has_closer() {
            self.inner.update_completion();
        }
    }

    /// The rows on show (what a screen reader would read) and
    /// the selected one; `None` when the popover is closed.
    pub fn completion_rows(&self) -> Option<(Vec<String>, usize)> {
        let c = &self.inner.complete;
        c.is_open().then(|| c.links.rows())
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
        self.inner.complete.popover().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(line: &str, f: &Fill) -> (String, usize) {
        let mut s = line.to_string();
        f.splice.apply(&mut s);
        (s, f.cursor)
    }

    #[test]
    fn the_second_bracket_closes_the_link() {
        let f = open_pair("See [", 5).unwrap();
        assert_eq!(applied("See [", &f), ("See [[]]".into(), 6));
        // Not after `[[`, nor before a `]]` already there, nor after one `[`
        // that isn't just before the cursor.
        assert_eq!(open_pair("[[", 2), None);
        assert_eq!(open_pair("[]]", 1), None);
        assert_eq!(open_pair("a", 1), None);
        // Byte columns.
        let f = open_pair("é[", 3).unwrap();
        assert_eq!(applied("é[", &f), ("é[[]]".into(), 4));
    }

    #[test]
    fn backspace_in_empty_brackets_removes_both_pairs() {
        let f = backspace_pair("x [[]] y", 4).unwrap();
        assert_eq!(applied("x [[]] y", &f), ("x  y".into(), 2));
        assert_eq!(backspace_pair("[[a]]", 3), None);
    }
}
