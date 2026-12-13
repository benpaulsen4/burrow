//! The live Markdown editor (spec §6): `LiveView` plus its controller.
//!
//! The buffer always holds exactly the file's text (ED-01). Styling is tags;
//! syntax hides with an invisible tag unless its element is active (ED-03).

pub mod attach;
mod callout;
pub mod complete;
pub mod find;
pub mod highlight;
pub mod images;
mod insert_menu;
pub mod links;
mod overlays;
pub mod palette;
pub mod prefs;
mod restyle;
pub mod spell;
mod tables;
pub mod tags;
pub mod view;
mod writing;

use burrow_core::frontmatter::{self, Parsed};
use burrow_core::fs::{LineEnding, normalize_line_endings};
use burrow_core::markdown::{
    BlockKind, Caret, Cursor, Deco, Edit, ElementKind, LineSpan, Model, PillKind, Pos, Range,
    Style, Widget, active_elements,
};
use burrow_core::search::{self, MatchGroup, Query};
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

/// How far from the last line a line can be and still be the one that takes
/// the empty last line's space (§6.1 G14): the only lines that are fully
/// hidden between them are single closing fences.
const TAIL_REACH: i32 = 2;

/// How long the last re-parse and restyle took, in microseconds.
#[derive(Clone, Copy, Debug, Default)]
#[cfg_attr(not(feature = "dev"), allow(dead_code))]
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
    /// The note's folder, for resolving images (Task 15).
    base_dir: RefCell<PathBuf>,
    state: RefCell<State>,
    overlays: RefCell<overlays::Pools>,
    /// Decoded images by path (ED-11).
    textures: RefCell<std::collections::HashMap<PathBuf, overlays::Texture>>,
    /// Space-reserving tags, one per (above?, height) (§6.1 G4, G11).
    space_tags: RefCell<std::collections::HashMap<(bool, i32), gtk::TextTag>>,
    /// Measured table grid heights, by (rows hash, column width).
    table_heights: RefCell<std::collections::HashMap<(u64, i32), i32>>,
    /// Width of a space in the body font, with the font and scale it was
    /// measured at; remeasured when either changes (or the monospace font does).
    space_width: RefCell<Option<(String, f32)>>,
    /// The view's font and scale the code tab stops were measured for
    /// (B3; empty: measure again).
    code_tab_key: RefCell<String>,
    /// An idle overlay-positioning pass is queued.
    position_pending: Cell<bool>,
    /// An idle restyle-chunk handler is queued.
    chunks_pending: Cell<bool>,
    /// An idle code-highlighting handler is queued (ED-20).
    highlight_idle: Cell<bool>,
    /// Generation of the timer that waits for typing to pause before that
    /// (0: none).
    highlight_wait: Cell<u32>,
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
    /// that isn't valid (Ben, 2026-11-23).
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
        let enter = matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter);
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

    fn disconnect_adjustment(&self) {
        for (adj, id) in self.adj_handlers.take() {
            if let Some(adj) = adj.upgrade() {
                adj.disconnect(id);
            }
        }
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

/// Hears what the note's front matter says now (PROP-01).
type FrontMatterHandler = Rc<dyn Fn(&Parsed)>;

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
        // B3: a tab is four columns wide, in prose (GtkSourceView's own
        // stops) and in code (`sync_code_tabs`).
        view.set_tab_width(4);
        // ED-23: a screen reader names the text it reads.
        view.update_property(&[gtk::accessible::Property::Label(&crate::i18n::gettext(
            "Note Text",
        ))]);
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
            space_tags: RefCell::default(),
            table_heights: RefCell::default(),
            space_width: RefCell::new(None),
            code_tab_key: RefCell::new(String::new()),
            position_pending: Cell::new(false),
            chunks_pending: Cell::new(false),
            highlight_idle: Cell::new(false),
            highlight_wait: Cell::new(0),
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
        });
        *inner.me.borrow_mut() = Rc::downgrade(&inner);
        inner.install_completion();
        inner.install_attach();
        inner.install_callouts();
        inner.install_insert_menu();
        inner.apply_palette();

        // §6.1 G5: overlays never get clicks, so hit-test them here, before
        // the text view sees the press.
        let click = gtk::GestureClick::new();
        // Every button: a middle click on a link opens it (ED-10).
        click.set_button(0);
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(&inner);
        click.connect_pressed(move |g, n_press, x, y| {
            let Some(i) = w.upgrade() else { return };
            let button = g.current_button();
            // ED-22: a right-click puts the cursor on the word under the
            // pointer first, so the menu's suggestions are for that word.
            if button == gtk::gdk::BUTTON_SECONDARY && n_press == 1 {
                i.spell_at_point(x, y);
            }
            // A second click of a double click selects a word, as before.
            // ED-15: a callout's icon opens the Callout Type picker.
            let claimed = if button == 1 {
                i.click_overlay(x, y)
                    || i.click_callout_icon(x, y, n_press)
                    || (n_press == 1 && i.link_pressed(button, g.current_event_state(), x, y))
            } else {
                n_press == 1 && i.link_pressed(button, g.current_event_state(), x, y)
            };
            if claimed {
                g.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        inner.view.add_controller(click);
        // ED-23: Ctrl+Enter toggles the task on the cursor's line. The link
        // popup's controller (`install_completion`) was added first, so it
        // sees keys before this one.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        // Named, so the accessibility audit can press keys through it alone
        // (`dev::a11y`).
        keys.set_name(Some("burrow-keys"));
        let w = Rc::downgrade(&inner);
        keys.connect_key_pressed(move |_, key, code, mods| match w.upgrade() {
            Some(i) if i.editor_key(key, code, mods) => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        });
        inner.view.add_controller(keys);
        // Ruling 17: copy and cut take the raw Markdown. GTK's own handlers
        // (which run last) copy only the visible text, which would drop
        // hidden markers and front matter.
        let w = Rc::downgrade(&inner);
        inner.view.connect_copy_clipboard(move |v| {
            if let Some(i) = w.upgrade()
                && i.copy_raw()
            {
                v.stop_signal_emission_by_name("copy-clipboard");
            }
        });
        let w = Rc::downgrade(&inner);
        inner.view.connect_cut_clipboard(move |v| {
            if let Some(i) = w.upgrade()
                && i.cut_raw()
            {
                v.stop_signal_emission_by_name("cut-clipboard");
            }
        });
        // PERF-02: re-position overlays when the text re-wraps or scrolls.
        let w = Rc::downgrade(&inner);
        inner.view.connect_width_changed(move |_| {
            if let Some(i) = w.upgrade() {
                i.column_changed();
                i.schedule_position();
            }
        });
        // The note header sets the top margin, which moves every overlay.
        let w = Rc::downgrade(&inner);
        inner
            .view
            .connect_notify_local(Some("top-margin"), move |v, _| {
                // GTK 4.24 doesn't update its overlay children's scroll offset
                // when the top margin changes, so they end up off by the
                // change until the next scroll (measured under Xvfb). Emitting
                // value-changed makes the view recompute that offset.
                if let Some(adj) = v.vadjustment() {
                    adj.emit_by_name::<()>("value-changed", &[]);
                }
                if let Some(i) = w.upgrade() {
                    i.schedule_position();
                }
            });
        let w = Rc::downgrade(&inner);
        inner
            .view
            .connect_notify_local(Some("vadjustment"), move |v, _| {
                let Some(adj) = v.vadjustment() else { return };
                if let Some(i) = w.upgrade() {
                    i.disconnect_adjustment();
                }
                // value-changed: scrolling. changed: the text's height
                // changed, which is how GTK's lazy line validation (or a
                // restyle) shows that lines above may have moved.
                let w2 = w.clone();
                let a = adj.connect_value_changed(move |_| {
                    if let Some(i) = w2.upgrade() {
                        i.schedule_position();
                    }
                });
                let w2 = w.clone();
                let b = adj.connect_changed(move |_| {
                    if let Some(i) = w2.upgrade() {
                        i.schedule_position();
                    }
                });
                if let Some(i) = w.upgrade() {
                    let mut hs = i.adj_handlers.borrow_mut();
                    hs.push((adj.downgrade(), a));
                    hs.push((adj.downgrade(), b));
                }
            });

        let w = Rc::downgrade(&inner);
        inner.buffer.connect_changed(move |_| {
            if let Some(i) = w.upgrade() {
                // NAV-05: search matches were found in the text as it was;
                // any change (an edit, a load, a reload) clears them. Find
                // in note's follow the edit instead (ED-21, `find`).
                if !i.find_active.get() {
                    i.view.set_matches(Vec::new());
                }
                Inner::schedule(&i);
            }
        });
        let w = Rc::downgrade(&inner);
        inner
            .buffer
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.update_active();
                }
            });
        let w = Rc::downgrade(&inner);
        inner.buffer.connect_mark_set(move |b, _, mark| {
            if mark == &b.selection_bound()
                && let Some(i) = w.upgrade()
            {
                i.update_active();
            }
        });
        // ED-04: while a button is held (a click or a drag selection), the
        // text mustn't shift under the pointer. A legacy controller sees
        // presses and releases without claiming them, whoever handles them.
        let pointer = gtk::EventControllerLegacy::new();
        pointer.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(&inner);
        pointer.connect_event(move |_, event| {
            if let Some(i) = w.upgrade() {
                match event.event_type() {
                    gtk::gdk::EventType::ButtonPress => {
                        i.press_at.set(event.position());
                        i.set_pointer_down(true);
                    }
                    gtk::gdk::EventType::ButtonRelease => {
                        i.set_pointer_down(false);
                        // ED-10: a click on a link follows it on release.
                        if let Some(b) = event.downcast_ref::<gtk::gdk::ButtonEvent>() {
                            i.link_released(b.button(), i.press_at.get(), event.position());
                        }
                    }
                    _ => {}
                }
            }
            glib::Propagation::Proceed
        });
        inner.view.add_controller(pointer);
        // ED-12: note keyboard moves by lines, so the cursor can be sent
        // into a collapsed table instead of jumping over it (§6.1 G6). The
        // handler runs before the default one, which moves the cursor.
        let w = Rc::downgrade(&inner);
        inner
            .view
            .connect_move_cursor(move |_, step, count, extend| {
                if let Some(i) = w.upgrade()
                    && !extend
                    && matches!(
                        step,
                        gtk::MovementStep::DisplayLines | gtk::MovementStep::Paragraphs
                    )
                {
                    i.state.borrow_mut().line_move = Some(count.signum());
                }
            });
        // After the default handler has run, the move is over: a move that
        // went nowhere sends no notify, and mustn't leave `line_move` for the
        // next, unrelated cursor change.
        let w = Rc::downgrade(&inner);
        inner.view.connect_local("move-cursor", true, move |_| {
            if let Some(i) = w.upgrade() {
                i.state.borrow_mut().line_move = None;
            }
            None
        });
        // ED-05: the front-matter guard lets undo and redo through (see
        // `undoing`): note when the buffer is running one.
        for name in ["undo", "redo"] {
            for after in [false, true] {
                let w = Rc::downgrade(&inner);
                inner.buffer.connect_local(name, after, move |_| {
                    if let Some(i) = w.upgrade() {
                        let mut st = i.state.borrow_mut();
                        st.undoing = !after;
                        st.undid = true;
                    }
                    None
                });
            }
        }
        // ED-04: a lost release (focus leaves mid-click) mustn't leave
        // reveal deferred for good.
        let focus = gtk::EventControllerFocus::new();
        let w = Rc::downgrade(&inner);
        focus.connect_leave(move |_| {
            if let Some(i) = w.upgrade() {
                i.set_pointer_down(false);
                // ED-14: the hint bar is for a table being edited.
                i.end_table_hint();
                // ED-15: the picker closes, changing nothing.
                i.close_callout_picker();
                // ED-13: so does the insert menu.
                i.close_insert_menu();
            }
        });
        let w = Rc::downgrade(&inner);
        focus.connect_enter(move |_| {
            if let Some(i) = w.upgrade() {
                // ED-14: back in a table, its hint bar returns.
                i.resume_table_hint();
            }
        });
        inner.view.add_controller(focus);
        // ED-14: the hint bar returns when another popover closes.
        Inner::watch_popovers(&inner);
        // ED-05: refuse deletions that cross into hidden front matter. The
        // handler runs before the default one (delete-range is RUN_LAST).
        let w = Rc::downgrade(&inner);
        inner.buffer.connect_delete_range(move |b, s, e| {
            if let Some(i) = w.upgrade()
                && !i.deletion_allowed(s, e)
            {
                b.stop_signal_emission_by_name("delete-range");
            }
        });
        // ED-17: list starts a deletion takes first items from, read from
        // the model before the recorder below marks it stale (§20).
        Inner::install_deleted_starts(&inner);
        // PERF-01: note which lines each edit touches, before GTK applies
        // it. Connected after the guard, so a refused deletion is never
        // recorded.
        let w = Rc::downgrade(&inner);
        inner.buffer.connect_delete_range(move |_, s, e| {
            if let Some(i) = w.upgrade() {
                let (a, b) = (s.line().min(e.line()), s.line().max(e.line()));
                i.note_edit(Edit::delete(a, b));
            }
        });
        // FILE-01: typed and pasted line breaks take the file's ending. This
        // is connected before the edit recorder below, so the original
        // insertion (stopped here) is never recorded, only the converted one.
        // The converted text goes in as one insertion inside the user's
        // action, so undo stays a single step.
        let w = Rc::downgrade(&inner);
        inner.buffer.connect_insert_text(move |b, at, text| {
            let Some(i) = w.upgrade() else { return };
            let Some(ending) = i.ending.get() else { return };
            if let std::borrow::Cow::Owned(converted) = normalize_line_endings(text, ending) {
                b.insert(at, &converted);
                b.stop_signal_emission_by_name("insert-text");
            }
        });
        let w = Rc::downgrade(&inner);
        inner.buffer.connect_insert_text(move |_, at, text| {
            if let Some(i) = w.upgrade() {
                i.note_edit(Edit::insert(at.line(), restyle::line_breaks(text)));
            }
        });
        // ED-17: renumbering after edits that add or remove line breaks.
        Inner::install_renumber(&inner);
        let w = Rc::downgrade(&inner);
        inner.view.connect_margin_changed(move |m| {
            if let Some(i) = w.upgrade() {
                i.tags.set_margin(m);
                i.sync_code_tabs();
            }
        });
        // THEME-01: re-colour when the style or the accent changes.
        let sm = adw::StyleManager::default();
        for prop in ["dark", "accent-color"] {
            let w = Rc::downgrade(&inner);
            let h = sm.connect_notify_local(Some(prop), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.apply_palette();
                }
            });
            inner.style_handlers.borrow_mut().push(h);
        }
        // THEME-03: the system monospace font changed.
        let w = Rc::downgrade(&inner);
        let h = sm.connect_notify_local(Some("monospace-font-name"), move |_, _| {
            if let Some(i) = w.upgrade() {
                i.tags.set_monospace(&tags::monospace_family());
                *i.space_width.borrow_mut() = None;
                i.code_tab_key.borrow_mut().clear();
                i.sync_code_tabs();
            }
        });
        inner.style_handlers.borrow_mut().push(h);
        // §12, THEME-03: the editor font (or the system's) changed: what was
        // measured in the old font is measured again, and the note restyled.
        let w = Rc::downgrade(&inner);
        inner.view.connect_font_changed(move || {
            if let Some(i) = w.upgrade() {
                i.font_changed();
            }
        });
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

    /// PROP-01: `f` runs whenever the front matter's text has changed, after
    /// the re-parse that found it.
    pub fn connect_front_matter(&self, f: impl Fn(&Parsed) + 'static) {
        *self.inner.on_front_matter.borrow_mut() = Some(Rc::new(f));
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

    #[cfg(feature = "dev")]
    pub fn base_dir(&self) -> PathBuf {
        self.inner.base_dir.borrow().clone()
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

    /// ED-05: the front matter's range while it is hidden (the properties
    /// block shows it instead), or `None`: Show Markdown Syntax is on, the
    /// block is open for typing or isn't valid, or there is none.
    pub fn hidden_front_matter(&self) -> Option<Range> {
        self.inner.hidden_front_matter()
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

    /// The search matches drawn now (the fidelity checks).
    #[cfg(feature = "dev")]
    pub fn matches(&self) -> Vec<Range> {
        self.inner.view.matches()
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

    /// §20: front matter the user is typing in closes now, as if the cursor
    /// had left it, and the pane hears what it says: a property edit acts
    /// on the note as it is, even one that changes nothing or is refused.
    /// Invalid front matter stays open (PROP-06).
    pub fn close_front_matter(&self) {
        {
            let mut st = self.inner.state.borrow_mut();
            if !st.front_open {
                return;
            }
            st.burrow_edit = true;
        }
        self.inner.reparse_now();
        self.inner.leave_front_matter();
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

    /// How long the last `load` took, in µs (PERF-03).
    #[cfg(feature = "dev")]
    pub fn load_us(&self) -> u128 {
        self.inner.state.borrow().load_us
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

    /// PROP-06: whether the warning after the opening line of front matter
    /// that isn't valid shows (fidelity checks).
    #[cfg(feature = "dev")]
    pub fn front_warning_shown(&self) -> bool {
        self.inner.front_warning.is_visible()
    }

    /// How long the most recent re-parse and restyle took (PERF-01 split).
    #[cfg(feature = "dev")]
    pub fn last_timing(&self) -> Timing {
        self.inner.state.borrow().timing
    }

    /// Re-parse and restyle now, as the idle handler would.
    #[cfg(feature = "dev")]
    pub fn reparse_now(&self) -> Timing {
        self.inner.reparse_now()
    }

    /// Hold back reveal changes while a mouse button is down (ED-04). The
    /// editor calls this itself from its pointer events; tests call it too.
    #[cfg(feature = "dev")]
    pub fn set_pointer_down(&self, down: bool) {
        self.inner.set_pointer_down(down);
    }

    #[cfg(feature = "dev")]
    pub fn task_count(&self) -> usize {
        self.with_model(|m| {
            m.widgets
                .iter()
                .filter(|w| matches!(w, burrow_core::markdown::Widget::Task { .. }))
                .count()
        })
    }

    /// Click the `n`th task's checkbox the way a pointer would: hit-test
    /// its overlay's centre, then act on what was hit (§6.1 G5). Returns
    /// false if no overlay was found there.
    #[cfg(feature = "dev")]
    pub fn click_nth_task(&self, n: usize) -> bool {
        let Some(wi) = self.inner.nth_task(n) else {
            return false;
        };
        // Overlays exist only near the screen: bring the task there first.
        // §6.1 G10: scroll_to_mark waits for line heights to be known
        // (scroll_to_iter doesn't, and lands short on a long note).
        let line = self.with_model(|m| overlays::anchor_line(&m.widgets[wi]));
        self.inner.view.scroll_to_pos(Pos::new(line, 0), 0.5);
        let ctx = glib::MainContext::default();
        for _ in 0..10 {
            while ctx.pending() {
                ctx.iteration(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.inner.position_overlays();
        let Some((x, y)) = self.inner.overlay_centre(wi) else {
            return false;
        };
        match self.inner.overlay_at(x, y) {
            Some(hit) if hit == wi => {
                self.inner.activate_widget(hit);
                true
            }
            _ => false,
        }
    }

    /// Position the overlays now; returns how long it took, in µs (PERF-02).
    #[cfg(feature = "dev")]
    pub fn position_now(&self) -> u128 {
        self.position_pass().0
    }

    /// One positioning pass: how long it took in µs, and how many overlays
    /// it moved or newly placed.
    #[cfg(feature = "dev")]
    pub fn position_pass(&self) -> (u128, usize) {
        let before = self.inner.moved.get();
        let t = Instant::now();
        self.inner.position_overlays();
        (t.elapsed().as_micros(), self.inner.moved.get() - before)
    }

    /// Forget every overlay's position, so the next pass moves them all.
    #[cfg(feature = "dev")]
    pub fn invalidate_positions(&self) {
        self.inner.invalidate_positions();
    }

    /// Run any restyling still queued for idle time to completion, and
    /// return how long each idle chunk took, in µs (PERF-01).
    #[cfg(feature = "dev")]
    pub fn drain_restyle(&self) -> Vec<u128> {
        let chunks = std::iter::from_fn(|| self.inner.restyle_chunk()).collect();
        self.drain_highlights();
        chunks
    }

    /// Highlight every queued code block now (ED-20; for checks). Returns
    /// each block's time in µs.
    #[cfg(feature = "dev")]
    pub fn drain_highlights(&self) -> Vec<u128> {
        std::iter::from_fn(|| self.inner.highlight_one()).collect()
    }

    /// Run one idle restyle chunk now; its time in µs, or None if nothing
    /// was queued (PERF-01; for fidelity checks).
    #[cfg(feature = "dev")]
    pub fn one_chunk(&self) -> Option<u128> {
        self.inner.restyle_chunk()
    }

    /// For tests: the code token category tagged at `p` (ED-20).
    #[cfg(feature = "dev")]
    pub fn token_at(&self, p: Pos) -> Option<highlight::Cat> {
        let it = self.inner.iter(p);
        highlight::CATS
            .into_iter()
            .find(|c| it.has_tag(self.inner.tags.token(*c)))
    }

    /// For tests: every overlay showing now, with the model widget it's
    /// placed for (None: showing but not placed) and its position.
    #[cfg(feature = "dev")]
    pub fn overlay_spots(&self) -> Vec<overlays::OverlaySpot> {
        self.inner.overlay_spots()
    }

    /// Restyle the whole note from scratch, synchronously.
    #[cfg(feature = "dev")]
    pub fn restyle_all(&self) {
        self.inner.state.borrow_mut().full_restyle = true;
        self.inner.reparse_now();
        self.drain_restyle();
    }

    /// One value per character: which editor tags cover it, and the height
    /// any space tag on it reserves. For checking that incremental
    /// restyling matches a full one.
    #[cfg(feature = "dev")]
    pub fn style_snapshot(&self) -> Vec<u64> {
        let tags = self.inner.tags.all();
        // ED-22: misspellings are libspelling's, found asynchronously, not
        // the restyle's.
        let spelling = self.spell_adapter().and_then(|a| a.tag());
        let b = &self.inner.buffer;
        let mut out = Vec::with_capacity(b.char_count() as usize);
        let mut it = b.start_iter();
        while !it.is_end() {
            // A hash of the tag indices and space heights, so the number of
            // tags is unlimited (FNV-1a).
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            let mut mix = |v: u64| h = (h ^ v).wrapping_mul(0x0100_0000_01b3);
            let on = it.tags();
            for (i, t) in tags.iter().enumerate() {
                if on.contains(t) {
                    mix(i as u64);
                }
            }
            for t in &on {
                if !tags.contains(t)
                    && !self.inner.tags.token_tags().contains(t)
                    && spelling.as_ref() != Some(t)
                {
                    mix(1 << 32 | t.pixels_above_lines() as u64);
                    mix(2 << 32 | t.pixels_below_lines() as u64);
                }
            }
            out.push(h);
            it.forward_char();
        }
        out
    }

    /// Restyling (a re-parse or idle chunks) or overlay positioning is
    /// still queued.
    #[cfg(feature = "dev")]
    pub fn work_pending(&self) -> bool {
        self.restyle_pending()
            || self.inner.position_pending.get()
            || self.inner.chunks_pending.get()
            || self.inner.highlight_idle.get()
            || self.inner.highlight_wait.get() != 0
    }

    /// A re-parse or restyle is still queued (PERF-01).
    #[cfg(feature = "dev")]
    pub fn restyle_pending(&self) -> bool {
        let st = self.inner.state.borrow();
        st.scheduled || !st.queue.is_empty()
    }

    /// How many visible lines have tags that disagree with the model:
    /// body tag missing, a style missing, or a marker not hidden when it
    /// should be. 0 means the first screen is styled (PERF-03).
    #[cfg(feature = "dev")]
    pub fn visible_style_mismatches(&self) -> usize {
        let (first, last) = self.inner.first_screen();
        self.inner.style_mismatches(first, last)
    }

    /// `visible_style_mismatches` over the whole note (a check, not the bench).
    #[cfg(feature = "dev")]
    pub fn style_mismatches_all(&self) -> usize {
        self.inner
            .style_mismatches(0, self.inner.buffer.line_count() - 1)
    }

    /// Remove every pill room and indent tag, as a check's way of breaking
    /// the styling. Returns how many characters had one.
    #[cfg(feature = "dev")]
    pub fn strip_pill_tags(&self) -> usize {
        let b = &self.inner.buffer;
        let mut n = 0;
        let mut it = b.start_iter();
        while !it.is_end() {
            n += self.inner.tags.pill_tags().any(|t| it.has_tag(t)) as usize;
            it.forward_char();
        }
        for t in self.inner.tags.pill_tags() {
            b.remove_tag(t, &b.start_iter(), &b.end_iter());
        }
        n
    }

    /// Each image widget's displayed size, and whether its picture (rather
    /// than a placeholder) shows, in model order.
    #[cfg(feature = "dev")]
    pub fn image_states(&self) -> Vec<((i32, i32), bool)> {
        self.inner.image_states()
    }

    /// For the bench: the image slots' placeholder icons.
    #[cfg(feature = "dev")]
    pub fn image_slot_icons(&self) -> Vec<gtk::Image> {
        self.inner.image_slot_icons()
    }

    /// For tests: each image frame's allocated size.
    #[cfg(feature = "dev")]
    pub fn image_allocations(&self) -> Vec<(i32, i32)> {
        self.inner.image_allocations()
    }

    /// For tests: does each image frame sit inside its line's space?
    #[cfg(feature = "dev")]
    pub fn image_fits(&self) -> Vec<bool> {
        self.inner.image_fits()
    }

    /// For tests: how many overlays are showing.
    #[cfg(feature = "dev")]
    pub fn visible_overlays(&self) -> usize {
        self.inner.visible_overlays()
    }

    /// For tests: the model widget a click at (x, y) would hit.
    #[cfg(feature = "dev")]
    pub fn overlay_hit(&self, x: f64, y: f64) -> Option<usize> {
        self.inner.overlay_at(x, y)
    }

    /// For tests: what Ctrl+Enter does (ED-23). Returns false when the
    /// cursor's line has no task.
    #[cfg(feature = "dev")]
    pub fn ctrl_enter(&self) -> bool {
        self.inner.toggle_task_at_cursor()
    }

    /// ED-22: check spelling while the `spell-check` setting is on, in the
    /// app's language (`spell-language`). The app calls this once per
    /// editor; a plain, too-large note has no editor and no checking.
    pub fn enable_spell_check(&self, settings: &gtk::gio::Settings) {
        if self.inner.spell.borrow().is_some() {
            return;
        }
        let view: &gtk::TextView = self.inner.view.upcast_ref();
        let s = spell::Spell::new(&self.inner.buffer, view, settings);
        let tag = s.plain_tag();
        // The view draws the misspellings and keeps them between frames: a
        // change to its tag redraws, and any tag change or edit (which can
        // move text) makes it draw them afresh.
        for remove in [false, true] {
            let (t, v) = (tag.clone(), self.inner.view.downgrade());
            let changed = move |tg: &gtk::TextTag| {
                if let Some(v) = v.upgrade() {
                    v.spell_changed();
                    if t.as_ref() == Some(tg) {
                        v.queue_draw();
                    }
                }
            };
            if remove {
                self.inner
                    .buffer
                    .connect_remove_tag(move |_, tg, _, _| changed(tg));
            } else {
                self.inner
                    .buffer
                    .connect_apply_tag(move |_, tg, _, _| changed(tg));
            }
        }
        let v = self.inner.view.downgrade();
        self.inner.buffer.connect_changed(move |_| {
            if let Some(v) = v.upgrade() {
                v.spell_changed();
            }
        });
        self.inner.view.set_spell_tag(tag);
        *self.inner.spell.borrow_mut() = Some(s);
    }

    /// For tests: the spell check adapter, once checking is set up.
    #[cfg(feature = "dev")]
    pub fn spell_adapter(&self) -> Option<libspelling::TextBufferAdapter> {
        self.inner.spell.borrow().as_ref().map(|s| s.adapter())
    }

    /// For tests: what a right-click at (x, y) in the view's widget
    /// coordinates does before the menu opens (ED-22).
    #[cfg(feature = "dev")]
    pub fn spell_right_click(&self, x: f64, y: f64) {
        self.inner.spell_at_point(x, y);
    }

    /// For tests: a pointer press at (x, y) in the view's widget
    /// coordinates, as the editor's click handler sees it (§6.1 G5).
    /// Returns true if it hit an overlay or a callout's icon (ED-15).
    #[cfg(feature = "dev")]
    pub fn click_at(&self, x: f64, y: f64) -> bool {
        self.inner.click_overlay(x, y) || self.inner.click_callout_icon(x, y, 1)
    }

    /// For tests: what the editor's capture-phase key controller does with
    /// a key (after the link popup's). True: the key was taken.
    #[cfg(feature = "dev")]
    pub fn key_press(&self, key: gtk::gdk::Key, mods: gtk::gdk::ModifierType) -> bool {
        self.inner.editor_key(key, 0, mods)
    }

    /// For tests: the centre of the `n`th task's checkbox, if it's showing.
    #[cfg(feature = "dev")]
    pub fn task_centre(&self, n: usize) -> Option<(f64, f64)> {
        self.inner.overlay_centre(self.inner.nth_task(n)?)
    }

    /// For tests: toggle the `n`th task directly, with no hit-test.
    #[cfg(feature = "dev")]
    pub fn toggle_nth_task(&self, n: usize) {
        if let Some(wi) = self.inner.nth_task(n) {
            self.inner.toggle_task(wi);
        }
    }

    /// For tests: where the `n`th task's `[ ]` symbol is.
    #[cfg(feature = "dev")]
    pub fn nth_task_symbol(&self, n: usize) -> Option<Pos> {
        let wi = self.inner.nth_task(n)?;
        match self.inner.state.borrow().model.widgets.get(wi) {
            Some(burrow_core::markdown::Widget::Task { symbol, .. }) => Some(*symbol),
            _ => None,
        }
    }

    /// For tests: scroll so the `n`th task is at the top of the view.
    #[cfg(feature = "dev")]
    pub fn scroll_to_nth_task(&self, n: usize) {
        if let Some(p) = self.nth_task_symbol(n) {
            self.inner.view.scroll_to_pos(p, 0.0);
        }
    }

    /// Which elements are active (one flag per model element).
    #[cfg(feature = "dev")]
    pub fn active(&self) -> Vec<bool> {
        self.inner.state.borrow().active.clone()
    }

    /// For tests: how many characters on `line` carry a hiding tag or an
    /// inline style.
    #[cfg(feature = "dev")]
    pub fn hidden_or_styled_chars(&self, line: i32) -> usize {
        let mut it = self.inner.view.iter_at(Pos::new(line, 0));
        let mut n = 0;
        while it.line() == line && !it.ends_line() {
            if it
                .tags()
                .iter()
                .any(|t| self.inner.tags.is_hiding_or_inline(t))
            {
                n += 1;
            }
            it.forward_char();
        }
        n
    }

    /// For tests (ED-08, §6.1 G14): every block's box (code, quote or
    /// callout) as (first line, last line, top y, bottom y), as it's drawn.
    #[cfg(feature = "dev")]
    pub fn block_boxes(&self) -> Vec<(i32, i32, i32, i32)> {
        use burrow_core::markdown::Deco;
        let st = self.inner.state.borrow();
        st.model
            .decos
            .iter()
            .filter_map(|d| match d {
                Deco::Block { first, last, .. } => {
                    let (top, bottom) = self.inner.view.block_span(*first, *last);
                    Some((*first, *last, top, bottom))
                }
                _ => None,
            })
            .collect()
    }

    /// For tests: where `line`'s text really is, as (top y, bottom y): its
    /// layout line less the space tags applied to it. Measured from the
    /// tags, not the model, so it shows what GTK lays out.
    #[cfg(feature = "dev")]
    pub fn text_extent(&self, line: i32) -> (i32, i32) {
        let it = self.inner.view.iter_at(Pos::new(line, 0));
        let (y, h) = self.inner.view.line_yrange(&it);
        let (mut above, mut below) = (0, 0);
        for t in it.tags() {
            above = above.max(t.pixels_above_lines());
            below = below.max(t.pixels_below_lines());
        }
        (y + above, y + h - below)
    }

    /// For tests (§6.1 G11): lines where a character carrying the `hidden`
    /// tag shares its line with a tag that has `pixels-below-lines`, which
    /// makes GTK's layout crash on that line.
    #[cfg(feature = "dev")]
    pub fn g11_violations(&self) -> Vec<i32> {
        let b = &self.inner.buffer;
        let hidden = &self.inner.tags.hidden;
        (0..b.line_count())
            .filter(|&line| {
                let mut it = self.inner.view.iter_at(Pos::new(line, 0));
                let (mut below, mut has_hidden) = (false, false);
                while it.line() == line && !it.is_end() {
                    for t in it.tags() {
                        below |= t.pixels_below_lines() > 0;
                        has_hidden |= &t == hidden;
                    }
                    if !it.forward_char() {
                        break;
                    }
                }
                below && has_hidden
            })
            .collect()
    }

    /// Read the current model.
    #[cfg(feature = "dev")]
    pub fn with_model<R>(&self, f: impl FnOnce(&Model) -> R) -> R {
        f(&self.inner.state.borrow().model)
    }
}

/// Whether the cursor is in the front matter `block`. A block that ends the
/// note has no body to leave for, so its very end still counts.
fn cursor_in_block(block: Range, cursor: Pos, at_buffer_end: bool) -> bool {
    cursor < block.end || (cursor == block.end && at_buffer_end)
}

fn to_pos(it: &gtk::TextIter) -> Pos {
    Pos::new(it.line(), it.line_index())
}

impl Inner {
    fn iter(&self, p: Pos) -> gtk::TextIter {
        self.view.iter_at(p)
    }

    fn apply(&self, tag: &gtk::TextTag, r: Range) {
        self.buffer
            .apply_tag(tag, &self.iter(r.start), &self.iter(r.end));
    }

    /// ED-22: the part of `r` spell check skips, as buffer offsets: all of
    /// it except the punctuation it starts with. libspelling 0.4.11 never
    /// checks a word that ends exactly where a skipped range starts (its
    /// word scan stops one character short of each checked run), so the
    /// run must end in a character that isn't a letter: `**wrod**` still
    /// has its "wrod" checked. Punctuation holds no words, so leaving it in
    /// is harmless. The result is clipped to `span` after trimming, so a
    /// range the restyle meets in several chunks is skipped the same way
    /// whatever the chunks (PERF-01's incremental restyle matches a full
    /// one).
    fn spell_skip(&self, r: Range, span: Range) -> Option<(i32, i32)> {
        // Outside `span` the clip below empties it anyway: say so without
        // making iterators (a 1,000-row table's markers on each keystroke).
        if r.end <= span.start || r.start >= span.end {
            return None;
        }
        let (mut s, e) = (self.iter(r.start), self.iter(r.end));
        while s < e && !s.char().is_alphanumeric() {
            s.forward_char();
        }
        let a = s.offset().max(self.iter(span.start).offset());
        let b = e.offset().min(self.iter(span.end).offset());
        (a < b).then_some((a, b))
    }

    /// ED-22: make the no-spell-check tag cover exactly `want` (offsets)
    /// between `s` and `e`, touching the buffer only if it differs. Every
    /// apply or remove of the tag makes libspelling clear and re-check that
    /// text, and a restyle redoes unchanged lines (a reveal, an idle
    /// chunk, a whole-note restyle), which mustn't re-check them.
    fn sync_spell_skips(&self, s: &gtk::TextIter, e: &gtk::TextIter, mut want: Vec<(i32, i32)>) {
        want.sort_unstable();
        let mut merged: Vec<(i32, i32)> = Vec::with_capacity(want.len());
        for (a, b) in want {
            match merged.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        let tag = &self.tags.no_spell;
        let end = e.offset();
        let mut have = Vec::new();
        let mut it = *s;
        if !it.has_tag(tag) {
            it.forward_to_tag_toggle(Some(tag));
        }
        while it.offset() < end {
            let mut stop = it;
            stop.forward_to_tag_toggle(Some(tag));
            have.push((it.offset(), stop.offset().min(end)));
            it = stop;
            if it.offset() >= end || !it.forward_to_tag_toggle(Some(tag)) {
                break;
            }
        }
        if have == merged {
            return;
        }
        self.buffer.remove_tag(tag, s, e);
        for (a, b) in merged {
            let (a, b) = (self.buffer.iter_at_offset(a), self.buffer.iter_at_offset(b));
            self.buffer.apply_tag(tag, &a, &b);
        }
    }

    fn unapply(&self, tag: &gtk::TextTag, r: Range) {
        self.buffer
            .remove_tag(tag, &self.iter(r.start), &self.iter(r.end));
    }

    /// The view's font changed (§12, THEME-03): table heights, the space
    /// width and code's tab stops were measured in the old one. Called from
    /// inside an allocation, so the restyle waits for an idle.
    fn font_changed(&self) {
        self.table_heights.borrow_mut().clear();
        self.code_tab_key.borrow_mut().clear();
        *self.space_width.borrow_mut() = None;
        self.state.borrow_mut().full_restyle = true;
        if let Some(me) = self.me.borrow().upgrade() {
            Inner::schedule(&me);
        }
        self.schedule_position();
    }

    fn apply_palette(&self) {
        let p = palette::current();
        self.tags.apply_palette(&p);
        self.view.set_palette(p);
    }

    /// Position overlays once GTK has laid out the text (PERF-02).
    fn schedule_position(&self) {
        if self.position_pending.replace(true) {
            return;
        }
        let w = self.me.borrow().clone();
        glib::idle_add_local_once(move || {
            if let Some(i) = w.upgrade() {
                i.position_pending.set(false);
                i.position_overlays();
                i.place_table_hint();
                i.place_callout_picker();
                i.place_insert_menu();
            }
        });
    }

    fn schedule(this: &Rc<Self>) {
        let mut st = this.state.borrow_mut();
        if st.scheduled {
            return;
        }
        st.scheduled = true;
        // HIGH_IDLE runs before GTK paints the next frame, so typed
        // characters never show unstyled (PERF-01).
        let w: Weak<Self> = Rc::downgrade(this);
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            // `load` (or a dev call) may have re-parsed already.
            if let Some(i) = w.upgrade()
                && i.state.borrow().scheduled
            {
                i.reparse_now();
                i.leave_front_matter();
            }
            glib::ControlFlow::Break
        });
    }

    fn text(&self) -> String {
        let b = &self.buffer;
        b.text(&b.start_iter(), &b.end_iter(), true).to_string()
    }

    /// The cursor or selection, as the reveal rules see it.
    fn cursor(&self) -> Cursor {
        let b = &self.buffer;
        let c = b.iter_at_mark(&b.get_insert());
        let s = b.iter_at_mark(&b.selection_bound());
        if c == s {
            let mut start = c;
            start.set_line_offset(0);
            let mut end = c;
            if !end.ends_line() {
                end.forward_to_line_end();
            }
            let line = b.slice(&start, &end, true);
            Cursor::Caret(Caret::new(to_pos(&c), &line))
        } else {
            Cursor::Selection(to_pos(&c), to_pos(&s))
        }
    }

    /// Whether element `i`'s markers show (ED-03, ED-06).
    fn shown(st: &State, i: usize) -> bool {
        st.raw || st.active.get(i).copied().unwrap_or(false)
    }

    /// The tag that hides marker `k` of element `i`. A bullet's `-` turns
    /// transparent instead, so the drawn bullet takes its place (ED-07); so
    /// does an empty code block's opening fence, which stays as the box's
    /// one line (ED-08, §6.1 G14).
    fn hiding_tag(&self, st: &State, i: usize, k: usize) -> &gtk::TextTag {
        if Self::ghosted(&st.model.elements[i], k) {
            &self.tags.ghost
        } else {
            &self.tags.hidden
        }
    }

    /// Whether marker `k` of `el` is drawn transparent while hidden, so its
    /// line keeps its height and has no hidden text (G11).
    fn ghosted(el: &burrow_core::markdown::Element, k: usize) -> bool {
        el.kind == ElementKind::ListItem || (el.kind == ElementKind::EmptyCodeBlock && k == 0)
    }

    /// Whether the dim marker tag goes on marker `k` of `el`. A transparent
    /// code fence is a code line, not a smaller marker, while it's hidden.
    fn dimmed(el: &burrow_core::markdown::Element, k: usize, hide: bool) -> bool {
        !(hide && el.kind == ElementKind::EmptyCodeBlock && k == 0)
    }

    /// Tags some elements need besides hiding their markers, each with the
    /// range it covers and whether it's wanted now:
    /// - a task's checkbox room (whenever the checkbox shows: hidden marker,
    ///   or raw mode, ED-06), a callout's icon room (while hidden)
    /// - a hidden image's or table's last newline, collapsed to carry the
    ///   widget's reserved space (§6.1 G7)
    /// - a revealed table, in monospace so its columns line up (ED-12).
    ///
    /// An image's or (hidden) table's reserved space isn't a room tag: it's
    /// part of its anchor line's total space above (`space_around`).
    fn rooms(&self, st: &State, i: usize) -> Vec<(gtk::TextTag, Range, bool)> {
        let el = &st.model.elements[i];
        let active = st.active.get(i).copied().unwrap_or(false);
        let shown = Self::shown(st, i);
        let first = el.range.start.line;
        let line = Range::new(Pos::new(first, 0), Pos::new(first + 1, 0));
        let last = el.range.end.line;
        let newline = Range::new(Pos::new(last, i32::MAX), Pos::new(last + 1, 0));
        let t = |tag: &gtk::TextTag| tag.clone();
        match el.kind {
            ElementKind::Task => vec![(t(&self.tags.task_line), line, st.raw || !active)],
            ElementKind::Callout => vec![(t(&self.tags.callout_room), line, !shown)],
            ElementKind::Image => vec![(t(&self.tags.collapse), newline, !shown)],
            ElementKind::Table => vec![
                (t(&self.tags.collapse), newline, !shown),
                (t(&self.tags.table_raw), el.range, shown),
            ],
            _ => Vec::new(),
        }
    }

    /// Whether a marker of a hidden element covers any text of `line`.
    fn line_has_hidden_text(&self, st: &State, line: i32) -> bool {
        let (top, bottom) = (Pos::new(line, 0), Pos::new(line + 1, 0));
        st.index.elements(&st.model, line, line).any(|i| {
            let el = &st.model.elements[i];
            !Self::shown(st, i)
                && el
                    .markers
                    .iter()
                    .enumerate()
                    .any(|(k, m)| !Self::ghosted(el, k) && m.start < bottom && m.end > top)
        })
    }

    /// Whether `line`, newline included, is hidden whole: such a line has
    /// no height, and GTK drops its space above too (§6.1 G7, G11).
    fn line_fully_hidden(&self, st: &State, line: i32) -> bool {
        let (top, bottom) = (Pos::new(line, 0), Pos::new(line + 1, 0));
        st.index.elements(&st.model, line, line).any(|i| {
            let el = &st.model.elements[i];
            !Self::shown(st, i)
                && el
                    .markers
                    .iter()
                    .enumerate()
                    .any(|(k, m)| !Self::ghosted(el, k) && m.start <= top && m.end >= bottom)
        })
    }

    /// The room widgets reserve on `line` right now, as (above, below).
    /// A table's room (while its grid shows) is above its collapsed
    /// newline. An image's is below its line while its source shows and the
    /// line has no hidden text, so the picture follows the source (board
    /// R1); otherwise it's above (§6.1 G11).
    fn rooms_on(&self, st: &State, line: i32) -> (i32, i32) {
        let (mut above, mut below) = (0, 0);
        let mut has_hidden = None;
        for wi in st.index.widgets_on(line, line) {
            let w = &st.model.widgets[wi];
            let Some(h) = self.reserved_height(&st.model, w) else {
                continue;
            };
            match w {
                Widget::Image { element, .. } => {
                    let hidden =
                        *has_hidden.get_or_insert_with(|| self.line_has_hidden_text(st, line));
                    if Self::shown(st, *element) && !hidden {
                        below = below.max(h);
                    } else {
                        above = above.max(h);
                    }
                }
                Widget::Table { element, .. } if !Self::shown(st, *element) => {
                    above = above.max(h);
                }
                _ => {}
            }
        }
        (above, below)
    }

    /// §6.1 G11: the space that belongs on `line`'s own account: its heading
    /// or block padding, the heading or block padding carried from the line
    /// before, and a widget's room above it. Spaces add up the way a below
    /// margin and an above margin did, with one exception that keeps
    /// parity: block padding below a widget's line was always overridden by
    /// the widget's room, so it's dropped.
    fn own_space(&self, st: &State, line: i32) -> i32 {
        use burrow_core::markdown::Style;
        let (mut block_first, mut heading) = (false, 0);
        let (mut block_after, mut heading_after) = (false, 0);
        for si in st.index.styles(&st.model, line, line) {
            match st.model.styles[si].0 {
                Style::BlockFirst => block_first = true,
                Style::Heading(l) => heading = heading.max(tags::heading_above(l)),
                Style::BlockAfter => block_after = true,
                Style::HeadingAfter(l) => heading_after = heading_after.max(tags::heading_below(l)),
                _ => {}
            }
        }
        // A block's padding wins over a heading's, as its tag did.
        let own = if block_first {
            tags::BLOCK_SPACE
        } else {
            heading
        };
        let carried = if block_after {
            tags::BLOCK_SPACE
        } else {
            heading_after
        };
        let carried = if carried > 0 && line > 0 && {
            let (a, b) = self.rooms_on(st, line - 1);
            a + b > 0
        } {
            0
        } else {
            carried
        };
        own + carried
            + self.rooms_on(st, line).0
            + self.item_gap(st, line)
            + self.title_gap(st, line)
    }

    /// The gap R1 puts between a callout's title and its first body line,
    /// inside the box (so `block_skip` leaves it in the box).
    fn title_gap(&self, st: &State, line: i32) -> i32 {
        use burrow_core::markdown::Style;
        let has = |l: i32, f: fn(&Style) -> bool| {
            l >= 0
                && st
                    .index
                    .styles(&st.model, l, l)
                    .any(|si| f(&st.model.styles[si].0))
        };
        let title = |s: &Style| matches!(s, Style::CalloutTitle(_));
        let body = |s: &Style| matches!(s, Style::Callout(_));
        if has(line, body) && !has(line, title) && has(line - 1, title) {
            tags::CALLOUT_TITLE_GAP
        } else {
            0
        }
    }

    /// Whether `line` starts a list item: `Some(true)` for a task.
    fn item_kind(&self, st: &State, line: i32) -> Option<bool> {
        use burrow_core::markdown::Style;
        if st
            .index
            .widgets_on(line, line)
            .any(|wi| matches!(st.model.widgets[wi], Widget::Task { .. }))
        {
            return Some(true);
        }
        st.index
            .styles(&st.model, line, line)
            .any(|si| st.model.styles[si].0 == Style::ListMarker)
            .then_some(false)
    }

    /// Space between consecutive list items or tasks. The body's line height
    /// is R1's wrapped-paragraph pitch, and R1 sets its items further apart
    /// than that (ED-08); it's above the later item (§6.1 G11).
    fn item_gap(&self, st: &State, line: i32) -> i32 {
        if line == 0 {
            return 0;
        }
        match (self.item_kind(st, line), self.item_kind(st, line - 1)) {
            (Some(task), Some(_)) => tags::item_gap(task),
            _ => 0,
        }
    }

    /// The buffer's last line, when it's empty: it has no character, so no
    /// tag reaches it (§6.1 G14).
    pub(super) fn bare_end(&self) -> Option<i32> {
        let end = self.buffer.line_count() - 1;
        (end > 0 && self.buffer.end_iter().line_offset() == 0).then_some(end)
    }

    /// §6.1 G14: the space that belongs above the empty last line, as (the
    /// line below which it goes, its pixels). It goes below the last line
    /// that shows before it, unless that line holds hidden text (G11), when
    /// it's dropped (the pixels are 0, the line is still given).
    fn tail_space(&self, st: &State) -> Option<(i32, i32)> {
        let end = self.bare_end()?;
        let mut above = self.own_space(st, end);
        let mut v = end - 1;
        while v > 0 && self.line_fully_hidden(st, v) {
            above += self.own_space(st, v);
            v -= 1;
        }
        let px = if self.line_has_hidden_text(st, v) {
            0
        } else {
            above
        };
        Some((v, px))
    }

    /// All the vertical space around `line`, as (above, below) pixels
    /// (§6.1 G11). A line that can hold hidden text never gets a below
    /// margin, so space that belongs below a line is above the line after
    /// it. A fully hidden line (a fence, front matter) has no height and
    /// GTK drops its space too, so its space moves to the next line. The
    /// empty last line can't carry space, so its space moves to the line
    /// before it instead (§6.1 G14).
    pub(super) fn space_around(&self, st: &State, line: i32) -> (i32, i32) {
        // Only the last lines can be the empty last line or the line that
        // takes its space, so the rest of a long note doesn't pay for it.
        let end = if line + TAIL_REACH >= self.buffer.line_count() - 1 {
            self.bare_end()
        } else {
            None
        };
        if self.line_fully_hidden(st, line) || end == Some(line) {
            return (0, 0);
        }
        let mut above = self.own_space(st, line);
        let mut k = line - 1;
        while k >= 0 && self.line_fully_hidden(st, k) {
            above += self.own_space(st, k);
            k -= 1;
        }
        let mut below = self.rooms_on(st, line).1;
        // Only the last line that shows before the empty last line can be
        // that line: everything between is hidden (a closing fence).
        if let Some(end) = end
            && (line + 1 == end || self.line_fully_hidden(st, line + 1))
            && let Some((v, px)) = self.tail_space(st)
            && v == line
        {
            below += px;
        }
        (above, below)
    }

    /// The space carried onto a block's first visible line from the line
    /// before it: the box starts below it, not at the line's top. Its first
    /// line may be a hidden fence, so look for the first line that shows;
    /// the block's own top padding (`BlockFirst`, on the fence) is inside
    /// the box, wherever it was carried to.
    fn block_skip(&self, st: &State, first: i32) -> i32 {
        use burrow_core::markdown::Style;
        let padded = |l: i32| {
            st.index
                .styles(&st.model, l, l)
                .any(|si| st.model.styles[si].0 == Style::BlockFirst)
        };
        let mut n = first;
        let mut pad = if padded(n) { tags::BLOCK_SPACE } else { 0 };
        while n + 1 < self.buffer.line_count() && self.line_fully_hidden(st, n) {
            n += 1;
            if padded(n) {
                pad = tags::BLOCK_SPACE;
            }
        }
        // A widget's room on that line is inside the box.
        (self.space_around(st, n).0 - pad - self.rooms_on(st, n).0).max(0)
    }

    /// Put `line`'s space on it (§6.1 G11): replace any shared space tag on
    /// it with the ones for its current totals.
    fn refresh_space_line(&self, st: &State, line: i32) {
        if line < 0 || line >= self.buffer.line_count() {
            return;
        }
        let r = Range::new(Pos::new(line, 0), Pos::new(line + 1, 0));
        for t in self.space_tags() {
            self.unapply(&t, r);
        }
        self.apply_space(st, line, r);
    }

    fn apply_space(&self, st: &State, line: i32, r: Range) {
        let (above, below) = self.space_around(st, line);
        if above > 0 {
            self.apply(&self.space_tag(true, above), r);
        }
        if below > 0 {
            self.apply(&self.space_tag(false, below), r);
        }
    }

    /// Lines `first..=last` whose tags disagree with the model (bench).
    #[cfg(feature = "dev")]
    fn style_mismatches(&self, first: i32, last: i32) -> usize {
        let st = self.state.borrow();
        let span = Range::new(Pos::new(first, 0), Pos::new(last + 1, 0));
        let at = |p: Pos| self.iter(p);
        let mut bad = 0;
        for l in first..=last.min(self.buffer.line_count() - 1) {
            let it = at(Pos::new(l, 0));
            // An empty last line has no character to carry a tag.
            if !it.is_end() && !it.has_tag(&self.tags.body) {
                bad += 1;
            }
        }
        let clip = |r: &Range| -> Option<Range> {
            let a = r.start.max(span.start);
            let b = r.end.min(span.end);
            (a < b).then(|| Range::new(a, b))
        };
        for (style, r) in &st.model.styles {
            if let Some(r) = clip(r)
                && let Some(tag) = self.tags.for_style(*style)
                && !at(r.start).has_tag(tag)
            {
                bad += 1;
            }
        }
        for li in st.index.links(&st.model, first, last + 1) {
            let l = &st.model.links[li];
            if let Some(r) = clip(&l.range)
                && self.is_unresolved(l) != at(r.start).has_tag(&self.tags.unresolved)
            {
                bad += 1;
            }
        }
        for (i, el) in st.model.elements.iter().enumerate() {
            if Self::shown(&st, i) {
                continue;
            }
            for (k, m) in el.markers.iter().enumerate() {
                let Some(m) = clip(m) else { continue };
                if !at(m.start).has_tag(self.hiding_tag(&st, i, k)) {
                    bad += 1;
                }
            }
        }
        for (tag, from, _) in self.pill_plan(&st, first, last.min(self.buffer.line_count() - 1)) {
            if !from.has_tag(&tag) {
                bad += 1;
            }
        }
        bad
    }

    /// Restyle lines `first..=last` from scratch: clear every tag there,
    /// then apply the model's styles and markers, clipped to those lines.
    fn restyle_lines(&self, first: i32, last: i32) {
        // A fully hidden line's space moves to the next line that shows
        // (§6.1 G11), so a span ending in one runs on to that line.
        let last = {
            let st = self.state.borrow();
            let mut l = last;
            while l + 1 < self.buffer.line_count() && self.line_fully_hidden(&st, l) {
                l += 1;
            }
            l
        };
        let span = Range::new(Pos::new(first, 0), Pos::new(last + 1, 0));
        let (s, e) = (self.iter(span.start), self.iter(span.end));
        // The no-spell-check tag is synced at the end instead (ED-22).
        for t in self.tags.all().iter().chain(&self.space_tags()) {
            if t != &self.tags.no_spell {
                self.buffer.remove_tag(t, &s, &e);
            }
        }
        self.buffer.apply_tag(&self.tags.body, &s, &e);
        let mut skips = Vec::new();
        let mut it = s;
        while it < e {
            if it.ends_line() && !it.is_end() {
                let mut next = it;
                next.forward_line();
                self.buffer.apply_tag(&self.tags.blank, &it, &next);
            }
            if !it.forward_line() {
                break;
            }
        }
        let st = self.state.borrow();
        let clip = |r: &Range| -> Option<Range> {
            let a = r.start.max(span.start);
            let b = r.end.min(span.end);
            (a < b).then(|| Range::new(a, b))
        };
        for si in st.index.styles(&st.model, first, last + 1) {
            let (style, r) = &st.model.styles[si];
            if let Some(clipped) = clip(r) {
                if let Some(tag) = self.tags.for_style(*style) {
                    self.apply(tag, clipped);
                }
                if spell::unchecked_style(*style) {
                    skips.extend(self.spell_skip(*r, span));
                }
            }
        }
        // ED-07: wikilinks that don't resolve are dimmed (and drawn with a
        // dashed underline by the view).
        for li in st.index.links(&st.model, first, last + 1) {
            let l = &st.model.links[li];
            if self.is_unresolved(l)
                && let Some(r) = clip(&l.range)
            {
                self.apply(&self.tags.unresolved, r);
            }
            // ED-22: a bare URL isn't prose, nor is a wikilink's target. A
            // Markdown link's URL and an aliased wikilink's `[[target|` are
            // markers; a plain `[[Note]]` shows its target, so it is skipped
            // whole. An alias is prose, and checked (§20).
            let target_shows = l.kind == burrow_core::markdown::LinkKind::Wiki && l.alias.is_none();
            if l.kind == burrow_core::markdown::LinkKind::Auto || target_shows {
                skips.extend(self.spell_skip(l.range, span));
            }
        }
        for i in st.index.elements(&st.model, first, last + 1) {
            let el = &st.model.elements[i];
            if el.range.end < span.start || el.range.start > span.end {
                continue;
            }
            let hide = !Self::shown(&st, i);
            for (k, m) in el.markers.iter().enumerate() {
                // ED-22: syntax is never spell-checked, hidden or shown.
                skips.extend(self.spell_skip(*m, span));
                let Some(m) = clip(m) else { continue };
                // A revealed table is body-coloured monospace (Ben, R1), not
                // dim syntax, so it doesn't get the marker tag.
                if (hide || el.kind != ElementKind::Table) && Self::dimmed(el, k, hide) {
                    self.apply(&self.tags.marker, m);
                }
                if hide {
                    self.apply(self.hiding_tag(&st, i, k), m);
                }
            }
            for (tag, r, wanted) in self.rooms(&st, i) {
                if wanted && let Some(r) = clip(&r) {
                    self.apply(&tag, r);
                }
            }
        }
        // ED-22: `![[…]]` embeds name files and notes; the model keeps a
        // note embed as plain text, so find them in the lines' text.
        for l in first..=last.min(self.buffer.line_count() - 1) {
            let (a, b) = (self.iter(Pos::new(l, 0)), self.iter(Pos::new(l + 1, 0)));
            let text = self.buffer.text(&a, &b, true);
            for (from, to) in spell::embeds(&text) {
                let r = Range::new(Pos::new(l, from as i32), Pos::new(l, to as i32));
                skips.extend(self.spell_skip(r, span));
            }
        }
        self.sync_spell_skips(&s, &e, skips);
        self.restyle_pills(&st, first, last);
        // The tags above were cleared with every space tag, so only the
        // non-zero totals need applying.
        for l in first..=last.min(self.buffer.line_count() - 1) {
            self.apply_space(&st, l, Range::new(Pos::new(l, 0), Pos::new(l + 1, 0)));
        }
    }

    /// Pill room and indent for lines `first..=last`: cleared, then worked
    /// out from the pills on those lines and what is hidden beside them.
    /// Revealing syntax calls this too, so incremental equals full (PERF-01).
    fn restyle_pills(&self, st: &State, first: i32, last: i32) {
        let last = last.min(self.buffer.line_count() - 1);
        if first > last {
            return;
        }
        let (s, e) = (
            self.iter(Pos::new(first, 0)),
            self.iter(Pos::new(last + 1, 0)),
        );
        for t in self.tags.pill_tags() {
            self.buffer.remove_tag(t, &s, &e);
        }
        for (tag, from, to) in self.pill_plan(st, first, last) {
            self.buffer.apply_tag(&tag, &from, &to);
        }
    }

    /// The pill room and indent tags lines `first..=last` should carry, as
    /// (tag, from, to). `restyle_pills` applies them; the bench's mismatch
    /// count checks them.
    fn pill_plan(
        &self,
        st: &State,
        first: i32,
        last: i32,
    ) -> Vec<(gtk::TextTag, gtk::TextIter, gtk::TextIter)> {
        let mut plan = Vec::new();
        let mut pills = Vec::new();
        for si in st.index.styles(&st.model, first, last + 1) {
            let (style, r) = &st.model.styles[si];
            if r.start.line == r.end.line
                && (first..=last).contains(&r.start.line)
                && let Some(kind) = match style {
                    Style::Tag => Some(PillKind::Tag),
                    Style::InlineCode => Some(PillKind::Code),
                    _ => None,
                }
            {
                pills.push((kind, *r));
            }
        }
        if pills.is_empty() {
            return plan;
        }
        let space = self.space_width();
        // A pill's horizontal padding and the gap between pills are letter
        // spacing on the space beside it (the buffer text stays as is,
        // ED-01). A space between two pills serves both.
        let mut room: std::collections::HashMap<(i32, i32), (f32, f32)> = Default::default();
        // The visible character beside a pill, if there is one: not the
        // line's end, and not hidden syntax.
        let beside = |it: &gtk::TextIter, line: i32| -> Option<(i32, i32, f32)> {
            let c = it.char();
            (it.line() == line && !it.is_end() && c != '\n' && !it.has_tag(&self.tags.hidden))
                .then_some((
                    it.line(),
                    it.line_index(),
                    if c == ' ' { space } else { 0.0 },
                ))
        };
        for (kind, r) in pills {
            let want = view::pill_pad_x(kind) + view::PILL_GAP / 2.0;
            let mut before = self.iter(r.start);
            let starts_line = {
                let mut p = self.iter(Pos::new(r.start.line, 0));
                while p < before && p.has_tag(&self.tags.hidden) {
                    p.forward_char();
                }
                p >= before
            };
            if starts_line {
                // Flush with the text column, as on R1.
                if let Some(tag) = self.tags.pill_indent(kind) {
                    let from = self.iter(Pos::new(r.start.line, 0));
                    plan.push((tag.clone(), from, self.iter(r.end)));
                }
            } else if before.backward_char()
                && let Some((l, c, base)) = beside(&before, r.start.line)
            {
                let e = room.entry((l, c)).or_default();
                *e = (e.0 + want, base);
            }
            let after = self.iter(r.end);
            if let Some((l, c, base)) = beside(&after, r.start.line) {
                let e = room.entry((l, c)).or_default();
                *e = (e.0 + want, base);
            }
        }
        for ((line, col), (want, base)) in room {
            let it = self.iter(Pos::new(line, col));
            let mut next = it;
            next.forward_char();
            // Where the character is already wide enough, nothing is added.
            if let Some(tag) = self.tags.pill_room(want - base) {
                plan.push((tag.clone(), it, next));
            }
        }
        plan
    }

    /// B3: code's tab stops every four characters of the code font, as
    /// measured in the view's font at code's scale.
    /// Measured again only when the view's font or scale changed (a text
    /// size or font setting, review Minor 3), or the monospace font did,
    /// so the re-parse can call it on every edit.
    pub(super) fn sync_code_tabs(&self) {
        let ctx = self.view.pango_context();
        let Some(mut fd) = ctx.font_description() else {
            return;
        };
        let key = format!("{fd}@{}", self.view.scale_factor());
        if *self.code_tab_key.borrow() == key {
            return;
        }
        *self.code_tab_key.borrow_mut() = key;
        fd.set_family(&tags::monospace_family());
        let size = (fd.size() as f64 * Tags::CODE_SCALE).round() as i32;
        if fd.is_size_absolute() {
            fd.set_absolute_size(size as f64);
        } else {
            fd.set_size(size);
        }
        let layout = self.view.create_pango_layout(Some("    "));
        layout.set_font_description(Some(&fd));
        self.tags.set_code_tab(layout.size().0);
    }

    /// Width of a space in the body font, in px (the pill gap builds on it).
    /// Measured, so a different font or text size gives the right room.
    fn space_width(&self) -> f32 {
        let font = self
            .view
            .pango_context()
            .font_description()
            .map(|d| d.to_string())
            .unwrap_or_default();
        let key = format!("{font}@{}", self.view.scale_factor());
        if let Some((k, w)) = &*self.space_width.borrow()
            && *k == key
        {
            return *w;
        }
        let layout = self.view.create_pango_layout(Some(" "));
        let w = layout.pixel_size().0 as f32;
        let w = if w >= 1.0 { w } else { view::SPACE_WIDTH };
        *self.space_width.borrow_mut() = Some((key, w));
        w
    }

    /// ED-22: before the right-click menu opens, put the cursor on the
    /// character under the pointer (Burrow's own hit-test, §6.1 G2) and
    /// have libspelling look up that word's suggestions. A selection is
    /// left alone, for the menu's Cut and Copy; so is everything while
    /// checking is off or the note can't be edited (there's no spelling
    /// menu then). The press holds back the reveal the cursor move causes
    /// until its release (ED-04), whatever order GTK runs the press
    /// controllers in.
    fn spell_at_point(&self, x: f64, y: f64) {
        let Some(adapter) = self
            .spell
            .borrow()
            .as_ref()
            .filter(|s| s.enabled())
            .map(|s| s.adapter())
        else {
            return;
        };
        if self.buffer.has_selection() || !self.view.is_editable() {
            return;
        }
        let (bx, by) =
            self.view
                .window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        // No shown character there: the old cursor's suggestions would be
        // for a word elsewhere, so look none up.
        let Some(it) = self.view.iter_at_point(bx, by) else {
            return;
        };
        if !self.state.borrow().pointer_down {
            self.set_pointer_down(true);
        }
        self.buffer.place_cursor(&it);
        adapter.update_corrections();
    }

    fn set_pointer_down(&self, down: bool) {
        let apply = {
            let mut st = self.state.borrow_mut();
            st.pointer_down = down;
            !down && std::mem::take(&mut st.deferred)
        };
        if apply {
            self.update_active();
        }
    }

    /// The hidden front matter, unless Show Markdown Syntax is on or an
    /// undo or redo is running (the guard must let those through).
    ///
    /// While a re-parse is pending the model may be stale, and the guard
    /// can't re-parse from inside a delete-range handler. The model's range
    /// still holds if every pending edit is below it; otherwise read it
    /// again from the buffer's leading lines, which is cheap.
    fn hidden_front_matter(&self) -> Option<Range> {
        let st = self.state.borrow();
        // §20: an open block is judged again only at a re-parse, never in
        // the middle of the edit that is changing it.
        if st.raw || st.undoing || st.front_open {
            return None;
        }
        if !st.scheduled {
            return st.model.front_matter;
        }
        // A block being typed from nothing: the re-parse decides.
        st.model.front_matter?;
        if let (Some(fm), Some(edit)) = (st.model.front_matter, st.pending_edit)
            && Pos::new(edit.first, 0) >= fm.end
        {
            return Some(fm);
        }
        drop(st);
        let b = &self.buffer;
        let lines = (0..b.line_count()).filter_map(|l| {
            let s = b.iter_at_line(l)?;
            let mut e = s;
            if !e.ends_line() {
                e.forward_to_line_end();
            }
            Some(b.text(&s, &e, true))
        });
        burrow_core::markdown::front_matter_in_lines(lines)
    }

    /// Read the front matter from the buffer, and parse it if its text
    /// changed. Open front matter (PROP-06, §20) leaves `model` without its
    /// hidden range or markers, so ED-05's hiding and guard don't apply to
    /// it. Returns whether the pane should hear what it says now.
    pub(super) fn read_front_matter(&self, model: &mut Model) -> bool {
        let range = model.front_matter;
        let b = &self.buffer;
        let text = range.map(|r| b.text(&b.start_iter(), &self.iter(r.end), true).to_string());
        let cursor = b.iter_at_mark(&b.get_insert());
        let inside = range.is_some_and(|r| cursor_in_block(r, to_pos(&cursor), cursor.is_end()));
        let mut st = self.state.borrow_mut();
        let changed = st.front_text != text;
        // Burrow's own edit is never typing: it closes a block the user had
        // open, and a block it wrote from nothing (Add property on an empty
        // note) isn't open either.
        let burrow_edit = std::mem::take(&mut st.burrow_edit);
        // Typed, not loaded or brought back by an undo.
        let appeared = st.front_text.is_none() && text.is_some() && !st.full_restyle && !st.undid;
        if changed {
            st.front_parsed = text.as_deref().map(|t| Rc::new(frontmatter::parse(t)));
            st.front_text = text;
        }
        st.undid = false;
        let invalid = matches!(st.front_parsed.as_deref(), Some(Parsed::Invalid { .. }));
        let typing = inside && !burrow_edit && (st.front_open || appeared);
        let open = range.is_some() && (invalid || typing);
        // Every line of the block changes between hidden and shown.
        st.full_restyle |= open != st.front_open;
        st.front_open = open;
        st.front_range = range;
        if open {
            model.front_matter = None;
            for el in &mut model.elements {
                if el.kind == ElementKind::FrontMatter {
                    el.markers.clear();
                }
            }
        }
        st.front_held |= changed;
        let tell = st.front_held && (!open || invalid);
        if tell {
            st.front_held = false;
        }
        tell
    }

    /// §20: the cursor has left open front matter that is valid now, so
    /// ED-05 applies to it again.
    fn left_open_front_matter(&self, st: &State) -> bool {
        let valid = !matches!(st.front_parsed.as_deref(), Some(Parsed::Invalid { .. }));
        let cursor = self.buffer.iter_at_mark(&self.buffer.get_insert());
        st.front_open
            && valid
            && st
                .front_range
                .is_some_and(|r| !cursor_in_block(r, to_pos(&cursor), cursor.is_end()))
    }

    /// Tell the pane what the front matter says now.
    pub(super) fn emit_front_matter(&self) {
        let handler = self.on_front_matter.borrow().clone();
        let parsed = self.state.borrow().front_parsed.clone();
        if let Some(f) = handler {
            f(parsed.as_deref().unwrap_or(&Parsed::None));
        }
    }

    /// ED-05: a deletion may not reach into hidden front matter, unless it
    /// takes all of it.
    fn deletion_allowed(&self, s: &gtk::TextIter, e: &gtk::TextIter) -> bool {
        let Some(fm) = self.hidden_front_matter() else {
            return true;
        };
        let (a, b) = (to_pos(s).min(to_pos(e)), to_pos(s).max(to_pos(e)));
        a >= fm.end || (a <= fm.start && b >= fm.end)
    }

    /// Ruling 17: put the selection's raw text on the clipboard. Returns
    /// false, leaving it to GTK, when nothing is selected.
    fn copy_raw(&self) -> bool {
        let Some((s, e)) = self.buffer.selection_bounds() else {
            return false;
        };
        self.view
            .clipboard()
            .set_text(&self.buffer.text(&s, &e, true));
        true
    }

    /// Ruling 17: copy the raw selection, then delete it as one undo step.
    /// The deletion goes through the front-matter guard (ED-05), which
    /// allows a selection over all of the front matter.
    fn cut_raw(&self) -> bool {
        if !self.copy_raw() {
            return false;
        }
        let b = &self.buffer;
        b.begin_user_action();
        b.delete_selection(true, self.view.is_editable());
        b.end_user_action();
        self.view.scroll_mark_onscreen(&b.get_insert());
        true
    }

    /// ED-05, after a re-parse: an undo or redo (which the guard lets
    /// through) or switching Show Markdown Syntax off can leave the cursor
    /// in front matter that's now hidden. Move it out, and recompute what
    /// it reveals.
    fn leave_front_matter(&self) {
        if self.keep_cursor_out_of_front_matter() {
            self.update_active();
        }
    }

    /// ED-05: a cursor inside hidden front matter moves to the first body
    /// position. Returns true if it moved.
    fn keep_cursor_out_of_front_matter(&self) -> bool {
        let Some(fm) = self.hidden_front_matter() else {
            return false;
        };
        let b = &self.buffer;
        let insert = b.iter_at_mark(&b.get_insert());
        let bound = b.iter_at_mark(&b.selection_bound());
        if to_pos(&insert) >= fm.end {
            return false;
        }
        // A selection over all of it (Ctrl+A) may start there.
        let (a, z) = (
            to_pos(&insert).min(to_pos(&bound)),
            to_pos(&insert).max(to_pos(&bound)),
        );
        if a <= fm.start && z >= fm.end {
            return false;
        }
        let body = self.iter(fm.end);
        if insert == body {
            return false; // already as far as it can go (end of buffer)
        }
        self.state.borrow_mut().guarding = true;
        if insert == bound {
            b.place_cursor(&body);
        } else {
            b.move_mark(&b.get_insert(), &body);
        }
        self.state.borrow_mut().guarding = false;
        true
    }

    /// ED-12, §6.1 G6: a collapsed table has no visible line to stop on,
    /// so moving down by a line jumps over it. Send the cursor to its first
    /// row when moving down, or its last row when moving up, instead.
    /// Returns true if it moved.
    fn redirect_into_table(&self) -> bool {
        let b = &self.buffer;
        let insert = b.iter_at_mark(&b.get_insert());
        let c = to_pos(&insert);
        let (prev, dir, stale) = {
            let mut st = self.state.borrow_mut();
            let prev = st.last_cursor.replace(c);
            let dir = st.line_move.take();
            (prev, dir, st.scheduled || st.pointer_down)
        };
        let (Some(prev), Some(dir)) = (prev, dir) else {
            return false;
        };
        if stale || insert != b.iter_at_mark(&b.selection_bound()) {
            return false;
        }
        let target = {
            let st = self.state.borrow();
            st.model.widgets.iter().find_map(|w| match w {
                Widget::Table {
                    element,
                    first_line: first,
                    last_line: last,
                    ..
                } if !st.active.get(*element).copied().unwrap_or(true) => {
                    if dir > 0 && prev.line < *first && c.line >= *first && c.line != *first {
                        Some(Pos::new(*first, 0))
                    } else if dir < 0 && prev.line > *last && c.line <= *last && c.line != *last {
                        Some(Pos::new(*last, 0))
                    } else {
                        None
                    }
                }
                _ => None,
            })
        };
        let Some(p) = target else { return false };
        self.state.borrow_mut().last_cursor = Some(p);
        b.place_cursor(&self.iter(p));
        true
    }

    /// Recompute the active set after a cursor or selection change, and
    /// show or hide only the markers that changed (PERF-04).
    fn update_active(&self) {
        if self.state.borrow().guarding {
            return; // the guard is moving the cursor; it recomputes after
        }
        // Moving the cursor re-enters this only while `guarding`, so the
        // active set is recomputed below, once, after the move.
        self.keep_cursor_out_of_front_matter();
        if self.redirect_into_table() {
            return; // moving the cursor re-enters this
        }
        let new = {
            let mut st = self.state.borrow_mut();
            if st.scheduled {
                return; // a re-parse is coming and recomputes everything
            }
            if st.pointer_down {
                st.deferred = true;
                return;
            }
            if self.left_open_front_matter(&st) {
                drop(st);
                if let Some(me) = self.me.borrow().upgrade() {
                    Self::schedule(&me);
                }
                return;
            }
            active_elements(&st.model, self.cursor())
        };
        // ED-14: the cursor may have come into or left a table.
        self.track_table();
        let changed: Vec<usize> = {
            let st = self.state.borrow();
            new.iter()
                .zip(&st.active)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, _)| i)
                .collect()
        };
        if changed.is_empty() {
            return;
        }
        self.state.borrow_mut().active = new;
        let st = self.state.borrow();
        let mut decos_changed = false;
        for &i in &changed {
            let el = &st.model.elements[i];
            let shown = Self::shown(&st, i);
            for (k, m) in el.markers.iter().enumerate() {
                let tag = self.hiding_tag(&st, i, k);
                if shown {
                    self.unapply(tag, *m);
                } else {
                    self.apply(tag, *m);
                }
                if el.kind == ElementKind::EmptyCodeBlock && k == 0 {
                    // The transparent fence takes the dim marker look only
                    // while its text shows.
                    if shown {
                        self.apply(&self.tags.marker, *m);
                    } else {
                        self.unapply(&self.tags.marker, *m);
                    }
                }
            }
            if el.kind == ElementKind::Table {
                // The revealed table takes the body colour, not the dim
                // marker one.
                for m in &el.markers {
                    if shown {
                        self.unapply(&self.tags.marker, *m);
                    } else {
                        self.apply(&self.tags.marker, *m);
                    }
                }
            }
            for (room, r, wanted) in self.rooms(&st, i) {
                if wanted {
                    self.apply(&room, r);
                } else {
                    self.unapply(&room, r);
                }
            }
            // Showing or hiding syntax changes the space on the lines it
            // touches: a table's room, an image's side, a fence line that
            // collapses (its space moves to the next line), and whether a
            // widget's line holds hidden text.
            let (top, bottom) = (el.range.start.line, el.range.end.line);
            // The line before the end can be the last one that shows (a
            // hidden closing fence), which takes the empty last line's
            // space (§6.1 G14).
            let mut lines = vec![top, top + 1, bottom - 1, bottom, bottom + 1];
            lines.extend(
                st.index
                    .widgets_on(top, bottom)
                    .flat_map(|wi| [overlays::anchor_line(&st.model.widgets[wi])].into_iter())
                    .flat_map(|l| [l, l + 1]),
            );
            lines.sort_unstable();
            lines.dedup();
            self.restyle_pills(&st, top, bottom);
            for l in lines {
                self.refresh_space_line(&st, l);
            }
            decos_changed |= el.kind.is_code_block()
                || matches!(
                    el.kind,
                    ElementKind::ListItem
                        | ElementKind::Rule
                        | ElementKind::Callout
                        | ElementKind::Table
                );
        }
        drop(st);
        self.sync_widgets_of(&changed);
        if decos_changed {
            self.refresh_decos();
        }
        self.schedule_position();
    }

    /// Decorations for the view, minus those whose syntax is showing: a
    /// revealed bullet shows its `-`, a revealed rule its `---`, and a
    /// revealed code block its fence instead of the language label.
    fn refresh_decos(&self) {
        use std::collections::{HashMap, HashSet};
        let st = self.state.borrow();
        // Where shown bullets, rules and code blocks start, and which line
        // starts each callout: one pass each, so this stays linear in the
        // model (it was decos x elements).
        let mut shown: HashSet<(ElementKind, i32, i32)> = HashSet::new();
        for (i, e) in st.model.elements.iter().enumerate() {
            if Self::shown(&st, i)
                && (matches!(e.kind, ElementKind::ListItem | ElementKind::Rule)
                    || e.kind.is_code_block())
            {
                let col = if e.kind == ElementKind::ListItem {
                    e.range.start.col
                } else {
                    0
                };
                // Both kinds of code block are keyed as `CodeBlock`.
                let kind = if e.kind.is_code_block() {
                    ElementKind::CodeBlock
                } else {
                    e.kind
                };
                shown.insert((kind, e.range.start.line, col));
            }
        }
        let decos: Vec<Deco> = st
            .model
            .decos
            .iter()
            .filter(|d| match d {
                Deco::Bullet { at, .. } => {
                    !shown.contains(&(ElementKind::ListItem, at.line, at.col))
                }
                Deco::Rule { line } => !shown.contains(&(ElementKind::Rule, *line, 0)),
                Deco::CodeLang { fence, .. } => {
                    !shown.contains(&(ElementKind::CodeBlock, *fence, 0))
                }
                _ => true,
            })
            .cloned()
            .collect();
        let callout_kinds: HashMap<i32, burrow_core::markdown::CalloutKind> = st
            .model
            .decos
            .iter()
            .filter_map(|d| match d {
                Deco::Block {
                    kind: BlockKind::Callout(k),
                    first,
                    ..
                } => Some((*first, *k)),
                _ => None,
            })
            .collect();
        // A hidden callout's icon goes where its title text starts.
        let icons = st
            .model
            .elements
            .iter()
            .enumerate()
            .filter(|(i, e)| e.kind == ElementKind::Callout && !Self::shown(&st, *i))
            .filter_map(|(_, e)| {
                let kind = callout_kinds.get(&e.range.start.line)?;
                Some((e.markers.first()?.end, *kind))
            })
            .collect();
        // Space carried onto a block's first visible line is outside its box.
        let skips = st
            .model
            .decos
            .iter()
            .filter_map(|d| match d {
                Deco::Block { first, .. } => Some((*first, self.block_skip(&st, *first))),
                _ => None,
            })
            .filter(|(_, px)| *px > 0)
            .collect();
        drop(st);
        self.view.set_decos(decos, skips);
        self.view.set_callout_icons(icons);
        self.refresh_unresolved();
    }
}
