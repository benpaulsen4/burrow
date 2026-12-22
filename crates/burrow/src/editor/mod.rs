//! The live Markdown editor (spec §6): `LiveView` plus its controller.
//!
//! The buffer always holds exactly the file's text (ED-01). Styling is tags;
//! syntax hides with an invisible tag unless its element is active (ED-03).

pub mod attach;
mod callout;
mod clipboard;
pub mod complete;
pub mod find;
mod front_guard;
pub mod highlight;
pub mod images;
mod insert_menu;
pub mod links;
mod overlays;
pub mod palette;
pub mod prefs;
#[cfg(feature = "dev")]
mod probe;
mod restyle;
mod reveal;
mod spacing;
pub mod spell;
mod tables;
pub mod tags;
pub mod view;
mod writing;

use crate::ui::debounce::Debounce;
use crate::ui::keys::{Nav, Preedit};
use burrow_core::frontmatter::Parsed;
use burrow_core::fs::LineEnding;
use burrow_core::markdown::{Edit, LineSpan, Model, Pos, Range};
use burrow_core::search::{self, MatchGroup, Query};
use front_guard::FrontMatterHandler;
use relm4::adw;
use relm4::gtk::{self, glib, prelude::*};
use sourceview5::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Instant;
use tags::Tags;
use view::LiveView;

/// How long the last re-parse and restyle took, in microseconds.
#[derive(Clone, Copy, Debug, Default)]
#[cfg_attr(
    not(feature = "dev"),
    expect(dead_code, reason = "only the developer harness reads the timings")
)]
pub struct Timing {
    pub parse_us: u128,
    pub style_us: u128,
}

#[derive(Default)]
struct State {
    model: Model,
    /// One flag per model element: are its markers showing? (ED-03)
    active: Vec<bool>,
    /// Show Markdown Syntax (ED-06).
    raw: bool,
    /// A re-parse is queued at `HIGH_IDLE`.
    scheduled: bool,
    timing: Timing,
    /// A mouse button is down: reveal changes wait for its release (ED-04).
    pointer_down: bool,
    /// A reveal change was skipped while the button was down.
    deferred: bool,
    /// The buffer is running an undo or redo, which the front-matter guard
    /// must let through: refusing one would consume its history entry.
    undoing: bool,
    /// `update_active` is moving the cursor out of front matter.
    guarding: bool,
    /// Where the cursor was at the last reveal update (ED-12 redirect).
    last_cursor: Option<Pos>,
    /// A keyboard move by lines is under way: +1 down, -1 up.
    line_move: Option<i32>,
    /// Lines changed since the last re-parse, from the buffer's change
    /// signals (PERF-01).
    pending_edit: Option<Edit>,
    /// Per-line model signatures from the last re-parse.
    sigs: Vec<u64>,
    /// The last model's styles, elements and widgets by line.
    index: restyle::LineIndex,
    /// Lines still to restyle in idle chunks, in the last model's lines.
    queue: Vec<LineSpan>,
    /// Restyle everything at the next re-parse (load, raw mode switched).
    full_restyle: bool,
    /// Code blocks to highlight again, in the last model's lines (ED-20).
    hl_pending: Vec<LineSpan>,
    /// Every block needs highlighting (the text was replaced).
    highlight_all: bool,
    /// How long the last `load` took, in µs (PERF-03).
    load_us: u128,
    /// The front matter's text at the last re-parse, through its closing
    /// fence, and what it parsed to: parsed again only when it changes, so
    /// typing in the body costs nothing (PERF-01).
    front_text: Option<String>,
    front_parsed: Option<Rc<Parsed>>,
    /// The front matter's range at the last re-parse, hidden or not.
    front_range: Option<Range>,
    /// The front matter shows as text and ED-05 doesn't guard it: it isn't
    /// valid (PROP-06), or the user is typing in it. Valid front matter stays
    /// open until the cursor leaves the block (§20).
    front_open: bool,
    /// The pane hasn't heard about the latest front matter: valid text that
    /// is still being typed waits until the cursor leaves.
    front_held: bool,
    /// An undo or redo ran since the last re-parse: a block it brought back
    /// wasn't typed.
    undid: bool,
    /// Burrow itself changed the text since the last re-parse (a property
    /// edit or a link rewrite, through `apply_edits`): front matter it
    /// wrote or changed was never typed, so it closes as usual and the pane
    /// hears about it at once (ED-05, ED-24, §20).
    burrow_edit: bool,
    /// Each line's text hash at the last re-parse (debug builds check that
    /// lines outside a recorded edit didn't change).
    #[cfg(debug_assertions)]
    line_hashes: Vec<u64>,
}

struct Inner {
    view: LiveView,
    buffer: sourceview5::Buffer,
    tags: Tags,
    /// The note's folder, for resolving images.
    base_dir: RefCell<PathBuf>,
    state: RefCell<State>,
    overlays: RefCell<overlays::Pools>,
    /// Decoded images by path (ED-11).
    textures: RefCell<std::collections::HashMap<PathBuf, overlays::Cached>>,
    /// Bumped when the vault's files change (`links_changed`): a texture
    /// cached before is decoded again on its next use, and a decode started
    /// before doesn't put its (maybe stale) result back.
    texture_generation: Cell<u64>,
    /// Space-reserving tags, one per (above?, height) (§6.1 G4, G11).
    space_tags: RefCell<std::collections::HashMap<(bool, i32), gtk::TextTag>>,
    /// Measured table grid heights, by (rows hash, column width).
    table_heights: RefCell<std::collections::HashMap<(u64, i32), i32>>,
    /// Width of a space in the body font, with the font and scale it was
    /// measured at; remeasured when either changes (or the monospace font does).
    space_width: RefCell<Option<(String, f32)>>,
    /// The view's font and scale the code tab stops were measured for
    /// (empty: measure again).
    code_tab_key: RefCell<String>,
    /// An idle overlay-positioning pass is queued.
    position_pending: Cell<bool>,
    /// An idle restyle-chunk handler is queued.
    chunks_pending: Cell<bool>,
    /// An idle code-highlighting handler is queued (ED-20).
    highlight_idle: Cell<bool>,
    /// The wait for typing to pause before that.
    highlight_wait: Debounce,
    /// The hidden buffer that highlights code blocks; made on first use.
    highlighter: RefCell<Option<highlight::Highlighter>>,
    /// Overlays moved or newly placed so far (bench: PERF-02).
    moved: Cell<usize>,
    me: RefCell<Weak<Inner>>,
    /// Handlers on the app-wide `adw::StyleManager`, which outlives every
    /// editor: disconnected on drop, or each note switch leaks two (spike
    /// findings §6).
    style_handlers: RefCell<Vec<glib::SignalHandlerId>>,
    /// Handlers on the app's settings (`follow_preferences`), which outlive
    /// every editor: disconnected on drop.
    pref_handlers: RefCell<Option<(gtk::gio::Settings, Vec<glib::SignalHandlerId>)>>,
    /// The `value-changed` and `changed` handlers on the scroller's
    /// vertical adjustment, which the editor does not own: disconnected on
    /// drop and when the adjustment is replaced (spike findings §6).
    adj_handlers: RefCell<Vec<(glib::WeakRef<gtk::Adjustment>, glib::SignalHandlerId)>>,
    /// FILE-01: the line ending that typed and pasted text is converted to.
    /// `None` leaves text as it comes (a load, and the developer modes).
    ending: Cell<Option<LineEnding>>,
    /// ED-07: asks whether a wikilink resolves (the app supplies it).
    link_resolver: RefCell<Option<links::LinkResolver>>,
    /// ED-11: asks where an image is.
    image_resolver: RefCell<Option<links::ImageResolver>>,
    /// What the resolver said, by wikilink target: the state the restyle
    /// applies, kept until `links_changed` (LINK-05).
    link_states: RefCell<HashMap<String, links::LinkState>>,
    /// Where each image source was found, kept the same way.
    image_located: RefCell<HashMap<burrow_core::markdown::ImageSource, images::Located>>,
    /// ED-10: called when a link is followed.
    on_follow: RefCell<Option<links::FollowHandler>>,
    /// NAV-06: where a clicked tag goes (`LiveEditor::connect_tag`).
    on_tag: RefCell<Option<links::TagHandler>>,
    /// A press on a link that its release will follow (ED-10).
    press: RefCell<Option<links::Press>>,
    /// Where the last button went down, on the surface, to tell a click
    /// from a drag.
    press_at: Cell<Option<(f64, f64)>>,
    /// ED-16: the wikilink autocomplete popover.
    complete: complete::Completion,
    /// PROP-01: called when the front matter's text changes.
    on_front_matter: RefCell<Option<FrontMatterHandler>>,
    /// PROP-06: the warning at the end of the opening line of front matter
    /// that isn't valid.
    front_warning: gtk::Image,
    /// Where the warning was last moved to.
    front_warning_at: Cell<Option<(i32, i32)>>,
    /// ED-21: find in note owns the matches drawn: it moves them with the
    /// edits and finds them again, so an edit doesn't clear them.
    find_active: Cell<bool>,
    /// ED-18: pasted and dropped attachments.
    attach: attach::Attach,
    /// ED-22: spell check, once the app turns it on for this editor.
    spell: RefCell<Option<spell::Spell>>,
    /// ED-14: the table visit and the hint bar.
    tables: tables::Tables,
    /// ED-15: the Callout Type picker.
    callouts: callout::Callouts,
    /// ED-13: the insert menu.
    insert_menu: insert_menu::InsertMenu,
    /// ED-17: renumbering ordered lists after plain edits (§20).
    renumber: writing::Renumber,
    /// An input method composing text in the view: its keys are its own
    /// until it commits (ED-16, ED-17).
    preedit: Preedit,
}

impl Inner {
    /// The editor's capture-phase keys, after the link popup's (ED-16):
    /// the insert menu's (ED-13: `/`, Ctrl+/, and its keys while it is
    /// open), the Callout Type picker while it is open (ED-15), Ctrl+Enter (a task,
    /// or a callout's picker, ED-23), Alt+Enter (ED-10), then the writing
    /// helpers (ED-17). `code` is the hardware keycode, 0 if unknown. True:
    /// the key was taken.
    fn editor_key(&self, key: gtk::gdk::Key, code: u32, mods: gtk::gdk::ModifierType) -> bool {
        use gtk::gdk::ModifierType as M;
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        if self.insert_menu_key(key, code, mods) {
            return true;
        }
        if self.callout_key(key, mods) {
            return true;
        }
        let enter = Nav::key(key) == Some(Nav::Enter);
        if enter
            && mods == M::CONTROL_MASK
            && (self.toggle_task_at_cursor() || self.callout_picker_at_cursor())
        {
            return true;
        }
        // ED-10: Alt+Enter follows the link under the cursor, and
        // Ctrl+Alt+Enter opens it in a new window.
        if enter
            && (mods == M::ALT_MASK || mods == M::ALT_MASK | M::CONTROL_MASK)
            && self.follow_at_cursor(mods.contains(M::CONTROL_MASK))
        {
            return true;
        }
        // ED-17: lists, quotes and the formatting keys.
        self.writing_key(key, code, mods)
    }

    /// The editor's capture-phase keys (`editor_key`).
    fn install_keys(self: &Rc<Self>) {
        // ED-23: Ctrl+Enter toggles the task on the cursor's line. The link
        // popup's controller (`install_completion`) was added first, so it
        // sees keys before this one.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        // Named, so the accessibility audit can press keys through it alone
        // (`dev::a11y`).
        keys.set_name(Some("burrow-keys"));
        let w = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, code, mods| match w.upgrade() {
            Some(i) if i.editor_key(key, code, mods) => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        });
        self.view.add_controller(keys);
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.complete.dispose();
        self.tables.dispose();
        self.callouts.dispose();
        self.insert_menu.dispose();
        let sm = adw::StyleManager::default();
        for h in self.style_handlers.take() {
            sm.disconnect(h);
        }
        if let Some((settings, handlers)) = self.pref_handlers.take() {
            for h in handlers {
                settings.disconnect(h);
            }
        }
        self.disconnect_adjustment();
    }
}

/// A non-owning handle on an editor, for callbacks that outlive it.
#[derive(Clone)]
pub struct WeakEditor(Weak<Inner>);

impl WeakEditor {
    pub fn upgrade(&self) -> Option<LiveEditor> {
        self.0.upgrade().map(|inner| LiveEditor { inner })
    }
}

/// The editor controller. Cheap to clone; clones share one editor.
#[derive(Clone)]
pub struct LiveEditor {
    inner: Rc<Inner>,
}

impl LiveEditor {
    pub fn new(base_dir: PathBuf) -> Self {
        let buffer = sourceview5::Buffer::new(None::<&gtk::TextTagTable>);
        // No language, no highlighting: Burrow's tags do the styling (ED-01).
        buffer.set_language(None);
        buffer.set_highlight_syntax(false);
        buffer.set_highlight_matching_brackets(false);
        // No style scheme: GtkSourceView's default one paints a fixed light
        // background, so dark mode would break (THEME-01). Without it the
        // view takes libadwaita's colours.
        buffer.set_style_scheme(None::<&sourceview5::StyleScheme>);
        let tags = Tags::new(&buffer.tag_table());
        tags.set_monospace(&tags::monospace_family());
        let view = LiveView::new(&buffer);
        // A tab is four columns wide, in prose (GtkSourceView's own
        // stops) and in code (`sync_code_tabs`).
        view.set_tab_width(4);
        // ED-23: a screen reader names the text it reads.
        view.update_property(&[gtk::accessible::Property::Label(&crate::i18n::gettext(
            "Note Text",
        ))]);
        let preedit = Preedit::text_view(&view);
        let complete = complete::Completion::new(view.upcast_ref());
        let tables = tables::Tables::new(view.upcast_ref());
        let callouts = callout::Callouts::new(view.upcast_ref());
        let insert_menu = insert_menu::InsertMenu::new(view.upcast_ref());
        let front_warning = overlays::front_matter_warning();
        view.add_overlay(&front_warning, 0, 0);
        let inner = Rc::new(Inner {
            view,
            buffer,
            tags,
            base_dir: RefCell::new(base_dir),
            state: RefCell::default(),
            overlays: RefCell::default(),
            textures: RefCell::default(),
            texture_generation: Cell::new(0),
            space_tags: RefCell::default(),
            table_heights: RefCell::default(),
            space_width: RefCell::new(None),
            code_tab_key: RefCell::new(String::new()),
            position_pending: Cell::new(false),
            chunks_pending: Cell::new(false),
            highlight_idle: Cell::new(false),
            highlight_wait: Debounce::default(),
            highlighter: RefCell::new(None),
            moved: Cell::new(0),
            me: RefCell::default(),
            style_handlers: RefCell::default(),
            pref_handlers: RefCell::default(),
            adj_handlers: RefCell::default(),
            ending: Cell::new(None),
            link_resolver: RefCell::default(),
            image_resolver: RefCell::default(),
            link_states: RefCell::default(),
            image_located: RefCell::default(),
            on_follow: RefCell::default(),
            on_tag: RefCell::default(),
            press: RefCell::default(),
            press_at: Cell::new(None),
            complete,
            on_front_matter: RefCell::new(None),
            front_warning,
            front_warning_at: Cell::new(None),
            find_active: Cell::new(false),
            attach: attach::Attach::default(),
            spell: RefCell::default(),
            tables,
            callouts,
            insert_menu,
            renumber: writing::Renumber::default(),
            preedit,
        });
        *inner.me.borrow_mut() = Rc::downgrade(&inner);
        // GTK runs a signal's handlers, and a phase's event controllers, in
        // the order they were connected: keep this order.
        inner.install_completion();
        inner.install_attach();
        inner.install_callouts();
        inner.install_insert_menu();
        inner.apply_palette();
        inner.install_clicks();
        inner.install_keys();
        inner.install_clipboard();
        inner.install_positioning();
        inner.install_reparse();
        inner.install_reveal();
        // ED-14: the hint bar returns when another popover closes.
        Inner::watch_popovers(&inner);
        inner.install_front_guard();
        // ED-17: list starts a deletion takes first items from, read from
        // the model before the recorder below marks it stale (§20).
        Inner::install_deleted_starts(&inner);
        inner.install_edits();
        // ED-17: renumbering after edits that add or remove line breaks.
        Inner::install_renumber(&inner);
        inner.install_theme();
        Self { inner }
    }

    /// §12, ED-09: follow the app's Line Width preference from now on, live.
    /// The editor font is one rule for every editor (`prefs::EditorFont`);
    /// spell check follows its key through `enable_spell_check`.
    pub fn follow_preferences(&self, settings: &gtk::gio::Settings) {
        let apply = {
            let w = self.downgrade();
            move |s: &gtk::gio::Settings| {
                if let Some(ed) = w.upgrade() {
                    ed.view()
                        .set_line_width(prefs::line_width(&s.string("line-width")));
                }
            }
        };
        apply(settings);
        let h = settings.connect_changed(Some("line-width"), move |s, _| apply(s));
        let old = self
            .inner
            .pref_handlers
            .replace(Some((settings.clone(), vec![h])));
        if let Some((s, hs)) = old {
            for h in hs {
                s.disconnect(h);
            }
        }
    }

    pub fn downgrade(&self) -> WeakEditor {
        WeakEditor(Rc::downgrade(&self.inner))
    }

    /// FILE-01: from now on typed and pasted line breaks become `nl` (`"\n"`
    /// or `"\r\n"`), as one undo step with the text they come with. Call it
    /// after `load`, with the note's own ending.
    pub fn set_newline(&self, nl: &'static str) {
        let ending = if nl == "\r\n" {
            LineEnding::CrLf
        } else {
            LineEnding::Lf
        };
        self.inner.ending.set(Some(ending));
    }

    pub fn view(&self) -> &LiveView {
        &self.inner.view
    }

    pub fn buffer(&self) -> &sourceview5::Buffer {
        &self.inner.buffer
    }

    /// The note moved: images found by the fallback (no index) are looked
    /// for next to its new place.
    pub fn set_base_dir(&self, dir: PathBuf) {
        if *self.inner.base_dir.borrow() != dir {
            *self.inner.base_dir.borrow_mut() = dir;
            self.inner.links_changed();
        }
    }

    /// NAV-05: highlight these search matches (byte ranges, each on one
    /// line) until the text changes, which clears them. Set them after a
    /// load: loading changes the text.
    pub fn set_matches(&self, ranges: Vec<Range>) {
        self.inner.view.set_matches(ranges);
    }

    /// ED-21: find in note owns the drawn matches while it is open: an
    /// edit no longer clears them (`find::Finder` moves them along).
    pub fn set_find_active(&self, on: bool) {
        self.inner.find_active.set(on);
    }

    /// `search::match_groups` of the text, its marks from the model the
    /// editor already holds (re-parsed first if an edit left it stale), so
    /// find and match highlighting don't parse the note again (NAV-05,
    /// ED-21).
    pub fn match_groups(&self, query: &Query) -> Vec<MatchGroup> {
        self.inner.reparse_if_stale();
        let text = self.text();
        let st = self.inner.state.borrow();
        search::match_groups_with(&text, &st.model, query)
    }

    /// Replace the text (not undoable), style it, and put the cursor at the
    /// first body position (ED-05).
    pub fn load(&self, text: &str) {
        let t = Instant::now();
        let b = &self.inner.buffer;
        self.inner.forget_table_visit();
        // ED-18: a paste or drop still finishing goes in at the cursor.
        self.inner.text_replaced();
        // ED-13: a load closes the insert menu, changing nothing.
        self.inner.close_insert_menu();
        // Loading is verbatim (ED-01): no conversion, whatever `set_newline`
        // said for the text before. The caller sets it again afterwards.
        self.inner.ending.set(None);
        {
            let mut st = self.inner.state.borrow_mut();
            st.full_restyle = true;
            st.highlight_all = true;
            st.front_open = false;
        }
        // §6.1 G8: replacing tagged text is pathologically slow in GTK (17 s
        // for a fully styled 1 MB note, measured for the plan); clearing the
        // tags first takes a fraction of that.
        b.remove_all_tags(&b.start_iter(), &b.end_iter());
        // A newly opened note shows from its start. GTK hasn't measured the
        // new lines (§6.1 G9), so the first screen is counted from line 0.
        if let Some(adj) = self.inner.view.vadjustment() {
            adj.set_value(0.0);
        }
        // Loaded text is the file's: lists aren't renumbered (ED-17, §20).
        self.inner.quietly(|| {
            b.begin_irreversible_action();
            b.set_text(text);
            b.end_irreversible_action();
        });
        self.inner.reparse_now();
        let first = self.first_body_pos();
        self.place_cursor(first);
        self.inner.state.borrow_mut().load_us = t.elapsed().as_micros();
    }

    /// VLT-08: the note changed on disk and the buffer has no edits: show
    /// `text` instead, silently. It isn't an edit and isn't undoable (the
    /// history is dropped, so no undo can land in text that is no longer
    /// there). The cursor stays where it was, clamped to the new text, and so
    /// does the scroll position (by line). Loading is verbatim like `load`:
    /// the caller sets the line ending again afterwards.
    pub fn reload_keeping_position(&self, text: &str) {
        self.replace_keeping_position(text, false);
    }

    /// VLT-08, Reload on the conflict banner: the same, but one undo step,
    /// so Ctrl+Z brings the text that was replaced back. Not a `load`: the
    /// history is kept.
    pub fn replace_text(&self, text: &str) {
        self.replace_keeping_position(text, true);
    }

    /// NOTE-05: put `new` over each byte range of the buffer's text, as one
    /// undo step (Ctrl+Z brings every link back at once). `expected` is the
    /// text the ranges were computed from: if the buffer holds anything else
    /// nothing is changed and this returns false. The ranges must be in
    /// order and not overlap. The edits go through the front-matter guard
    /// (ED-05) as an undo would, since a link in a quoted front-matter
    /// string is rewritten too.
    pub fn apply_edits(&self, expected: &str, edits: &[(std::ops::Range<usize>, String)]) -> bool {
        if self.text() != expected {
            return false;
        }
        // Character offsets, in one forward pass.
        let mut spans: Vec<(i32, i32, &str)> = Vec::with_capacity(edits.len());
        let (mut at, mut chars) = (0usize, 0i32);
        for (r, new) in edits {
            chars += expected[at..r.start].chars().count() as i32;
            let len = expected[r.clone()].chars().count() as i32;
            spans.push((chars, chars + len, new));
            chars += len;
            at = r.end;
        }
        let b = &self.inner.buffer;
        // ED-14: Burrow's edit isn't the user's change to a table.
        self.inner.forget_table_visit();
        self.inner.state.borrow_mut().undoing = true;
        // Burrow's edit: lists aren't renumbered (ED-17, §20).
        self.inner.quietly(|| {
            b.begin_user_action();
            // Back to front, so earlier offsets stay valid.
            for (s, e, new) in spans.into_iter().rev() {
                let mut start = b.iter_at_offset(s);
                let mut end = b.iter_at_offset(e);
                b.delete(&mut start, &mut end);
                let mut at = b.iter_at_offset(s);
                b.insert(&mut at, new);
            }
            b.end_user_action();
        });
        {
            let mut st = self.inner.state.borrow_mut();
            st.undoing = false;
            st.burrow_edit = true;
        }
        self.inner.reparse_now();
        self.inner.leave_front_matter();
        true
    }

    fn replace_keeping_position(&self, text: &str, undoable: bool) {
        let b = &self.inner.buffer;
        // ED-14: new text from disk isn't the user's change to a table.
        self.inner.forget_table_visit();
        // ED-18: a paste or drop still finishing goes in at the cursor.
        self.inner.text_replaced();
        // ED-13: nor is it a `/query`; the insert menu closes.
        self.inner.close_insert_menu();
        let cursor = self.cursor_pos();
        // `visible_lines` takes no x position, so it is safe on hidden text
        // (§6.1 G2).
        let top = self.inner.view.visible_lines().0;
        // With the note header in view, the top line is the body's first,
        // and scrolling to it would push the header away (ED-24). The view
        // keeps its distance from the text's start instead.
        let margin = f64::from(self.inner.view.top_margin());
        let above_text = self
            .inner
            .view
            .vadjustment()
            .map(|a| a.value() - margin)
            .filter(|offset| *offset < 0.0);
        self.inner.ending.set(None);
        {
            let mut st = self.inner.state.borrow_mut();
            st.full_restyle = true;
            st.highlight_all = true;
            st.front_open = false;
        }
        // §6.1 G8: replacing tagged text is slow, so clear the tags first.
        b.remove_all_tags(&b.start_iter(), &b.end_iter());
        // The text from disk is the file's: lists aren't renumbered (ED-17,
        // §20).
        self.inner.quietly(|| {
            if undoable {
                // One user action: a single undo. Deleting everything is
                // allowed through the front-matter guard (ED-05), which only
                // refuses deletions that reach into part of it.
                b.begin_user_action();
                let (mut s, mut e) = b.bounds();
                b.delete(&mut s, &mut e);
                let mut at = b.start_iter();
                b.insert(&mut at, text);
                b.end_user_action();
            } else {
                b.begin_irreversible_action();
                b.set_text(text);
                b.end_irreversible_action();
            }
        });
        self.inner.reparse_now();
        // §6.1 G3: `iter_at` clamps the old position to the new text.
        self.place_cursor(cursor);
        self.inner.leave_front_matter();
        if let (Some(offset), Some(adj)) = (above_text, self.inner.view.vadjustment()) {
            // The header's new height is in the margin by now.
            let value = (f64::from(self.inner.view.top_margin()) + offset).max(0.0);
            // GTK hasn't measured the new text (§6.1 G9): the view sets the
            // real upper bound at its next allocation.
            adj.set_upper(adj.upper().max(value + adj.page_size()));
            adj.set_value(value);
            // §6.1 G9: measuring the new lines moves the view again, so the
            // position is put back once GTK's validation idles have run.
            // Only while the view is still in a window: a note switched away
            // from in between leaves the adjustment with the freed view's
            // handler on it, and GTK aborts (as `note_header`'s idle, ED-23).
            let (adj, view) = (adj.downgrade(), self.inner.view.downgrade());
            glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
                if let (Some(adj), Some(view)) = (adj.upgrade(), view.upgrade())
                    && view.root().is_some()
                {
                    adj.set_value(value);
                }
                glib::ControlFlow::Break
            });
        } else if top > 0 {
            // §6.1 G10: scrolls once the lines are measured.
            self.inner.view.scroll_to_pos(Pos::new(top, 0), 0.0);
        } else if let Some(adj) = self.inner.view.vadjustment() {
            adj.set_value(0.0);
        }
    }

    /// The buffer's exact text, hidden syntax included.
    pub fn text(&self) -> String {
        let b = &self.inner.buffer;
        b.text(&b.start_iter(), &b.end_iter(), true).to_string()
    }

    /// The first position after the front matter, or the start.
    pub fn first_body_pos(&self) -> Pos {
        let st = self.inner.state.borrow();
        st.model.front_matter.map_or(Pos::new(0, 0), |r| r.end)
    }

    pub fn place_cursor(&self, p: Pos) {
        let it = self.inner.view.iter_at(p);
        self.inner.buffer.place_cursor(&it);
    }

    pub fn cursor_pos(&self) -> Pos {
        let b = &self.inner.buffer;
        to_pos(&b.iter_at_mark(&b.get_insert()))
    }

    /// Show Markdown Syntax (ED-06): every marker visible.
    pub fn set_raw(&self, raw: bool) {
        {
            let mut st = self.inner.state.borrow_mut();
            st.raw = raw;
            st.full_restyle = true;
            st.highlight_all = true;
            st.front_open = false;
        }
        self.inner.reparse_now();
        self.inner.leave_front_matter();
    }

    pub fn raw(&self) -> bool {
        self.inner.state.borrow().raw
    }
}

fn to_pos(it: &gtk::TextIter) -> Pos {
    Pos::new(it.line(), it.line_index())
}

impl Inner {
    fn iter(&self, p: Pos) -> gtk::TextIter {
        self.view.iter_at(p)
    }

    fn text(&self) -> String {
        let b = &self.buffer;
        b.text(&b.start_iter(), &b.end_iter(), true).to_string()
    }
}
