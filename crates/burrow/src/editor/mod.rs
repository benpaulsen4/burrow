//! The live Markdown editor (spec §6): `LiveView` plus its controller.
//!
//! The buffer always holds exactly the file's text (ED-01). Styling is tags;
//! syntax hides with an invisible tag unless its element is active (ED-03).

// `burrow` is a binary, so editor API that only later tasks and milestones
// call (developer modes, the window in milestone 3) counts as dead code.
// Task 21 removes this once everything is wired.
#![allow(dead_code)]

pub mod images;
mod overlays;
pub mod palette;
pub mod tags;
pub mod view;

use burrow_core::markdown::{
    BlockKind, Caret, Cursor, Deco, ElementKind, Model, Pos, Range, active_elements, parse,
};
use relm4::adw;
use relm4::gtk::{self, glib, prelude::*};
use sourceview5::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Instant;
use tags::Tags;
use view::LiveView;

/// How long the last re-parse and restyle took, in microseconds.
#[derive(Clone, Copy, Debug, Default)]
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
}

struct Inner {
    view: LiveView,
    buffer: sourceview5::Buffer,
    tags: Tags,
    /// The note's folder, for resolving images (Task 15).
    base_dir: PathBuf,
    state: RefCell<State>,
    overlays: RefCell<overlays::Pools>,
    /// Decoded images by path (ED-11).
    textures: RefCell<std::collections::HashMap<PathBuf, overlays::Texture>>,
    /// An idle overlay-positioning pass is queued.
    position_pending: Cell<bool>,
    me: RefCell<Weak<Inner>>,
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
        let inner = Rc::new(Inner {
            view,
            buffer,
            tags,
            base_dir,
            state: RefCell::default(),
            overlays: RefCell::default(),
            textures: RefCell::default(),
            position_pending: Cell::new(false),
            me: RefCell::default(),
        });
        *inner.me.borrow_mut() = Rc::downgrade(&inner);
        inner.apply_palette();

        // §6.1 G5: overlays never get clicks, so hit-test them here, before
        // the text view sees the press.
        let click = gtk::GestureClick::new();
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(&inner);
        click.connect_pressed(move |g, _, x, y| {
            if let Some(i) = w.upgrade()
                && let Some(wi) = i.overlay_at(x, y)
            {
                g.set_state(gtk::EventSequenceState::Claimed);
                i.activate_widget(wi);
            }
        });
        inner.view.add_controller(click);
        // ED-23: Ctrl+Enter toggles the task on the cursor's line.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(&inner);
        keys.connect_key_pressed(move |_, key, _, mods| {
            let ctrl_enter = matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter)
                && mods & gtk::accelerator_get_default_mod_mask()
                    == gtk::gdk::ModifierType::CONTROL_MASK;
            match w.upgrade() {
                Some(i) if ctrl_enter && i.toggle_task_at_cursor() => glib::Propagation::Stop,
                _ => glib::Propagation::Proceed,
            }
        });
        inner.view.add_controller(keys);
        // PERF-02: re-position overlays when the text re-wraps or scrolls.
        let w = Rc::downgrade(&inner);
        inner.view.connect_width_changed(move |_| {
            if let Some(i) = w.upgrade() {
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
                // value-changed: scrolling. changed: the text's height
                // changed, which is how GTK's lazy line validation (or a
                // restyle) shows that lines above may have moved.
                let w2 = w.clone();
                adj.connect_value_changed(move |_| {
                    if let Some(i) = w2.upgrade() {
                        i.schedule_position();
                    }
                });
                let w2 = w.clone();
                adj.connect_changed(move |_| {
                    if let Some(i) = w2.upgrade() {
                        i.schedule_position();
                    }
                });
            });

        let w = Rc::downgrade(&inner);
        inner.buffer.connect_changed(move |_| {
            if let Some(i) = w.upgrade() {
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
                    gtk::gdk::EventType::ButtonPress => i.set_pointer_down(true),
                    gtk::gdk::EventType::ButtonRelease => i.set_pointer_down(false),
                    _ => {}
                }
            }
            glib::Propagation::Proceed
        });
        inner.view.add_controller(pointer);
        // ED-05: refuse deletions that cross into hidden front matter. The
        // handler runs before the default one (delete-range is RUN_LAST).
        for name in ["undo", "redo"] {
            for after in [false, true] {
                let w = Rc::downgrade(&inner);
                inner.buffer.connect_local(name, after, move |_| {
                    if let Some(i) = w.upgrade() {
                        i.state.borrow_mut().undoing = !after;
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
            }
        });
        inner.view.add_controller(focus);
        let w = Rc::downgrade(&inner);
        inner.buffer.connect_delete_range(move |b, s, e| {
            if let Some(i) = w.upgrade()
                && !i.deletion_allowed(s, e)
            {
                b.stop_signal_emission_by_name("delete-range");
            }
        });
        let w = Rc::downgrade(&inner);
        inner.view.connect_margin_changed(move |m| {
            if let Some(i) = w.upgrade() {
                i.tags.set_margin(m);
            }
        });
        // THEME-01: re-colour when the style or the accent changes.
        let sm = adw::StyleManager::default();
        for prop in ["dark", "accent-color"] {
            let w = Rc::downgrade(&inner);
            sm.connect_notify_local(Some(prop), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.apply_palette();
                }
            });
        }
        Self { inner }
    }

    pub fn view(&self) -> &LiveView {
        &self.inner.view
    }

    pub fn buffer(&self) -> &sourceview5::Buffer {
        &self.inner.buffer
    }

    pub fn base_dir(&self) -> &std::path::Path {
        &self.inner.base_dir
    }

    /// Replace the text (not undoable), style it, and put the cursor at the
    /// first body position (ED-05).
    pub fn load(&self, text: &str) {
        let b = &self.inner.buffer;
        b.begin_irreversible_action();
        b.set_text(text);
        b.end_irreversible_action();
        self.inner.reparse_now();
        let first = self.first_body_pos();
        self.place_cursor(first);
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
        self.inner.state.borrow_mut().raw = raw;
        self.inner.reparse_now();
    }

    pub fn raw(&self) -> bool {
        self.inner.state.borrow().raw
    }

    /// Re-parse and restyle now, as the idle handler would.
    pub fn reparse_now(&self) -> Timing {
        self.inner.reparse_now()
    }

    /// Hold back reveal changes while a mouse button is down (ED-04). The
    /// editor calls this itself from its pointer events; tests call it too.
    pub fn set_pointer_down(&self, down: bool) {
        self.inner.set_pointer_down(down);
    }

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
    pub fn click_nth_task(&self, n: usize) -> bool {
        self.inner.position_overlays();
        let Some(wi) = self.inner.nth_task(n) else {
            return false;
        };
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

    /// Each image widget's displayed size, and whether its picture (rather
    /// than a placeholder) shows, in model order.
    pub fn image_states(&self) -> Vec<((i32, i32), bool)> {
        self.inner.image_states()
    }

    /// For tests: each image frame's allocated size.
    pub fn image_allocations(&self) -> Vec<(i32, i32)> {
        self.inner.image_allocations()
    }

    /// For tests: does each image frame sit inside its line's space?
    pub fn image_fits(&self) -> Vec<bool> {
        self.inner.image_fits()
    }

    /// For tests: how many overlays are showing.
    pub fn visible_overlays(&self) -> usize {
        self.inner.visible_overlays()
    }

    /// For tests: the model widget a click at (x, y) would hit.
    pub fn overlay_hit(&self, x: f64, y: f64) -> Option<usize> {
        self.inner.overlay_at(x, y)
    }

    /// For tests: toggle the `n`th task directly, with no hit-test.
    pub fn toggle_nth_task(&self, n: usize) {
        if let Some(wi) = self.inner.nth_task(n) {
            self.inner.toggle_task(wi);
        }
    }

    /// For tests: where the `n`th task's `[ ]` symbol is.
    pub fn nth_task_symbol(&self, n: usize) -> Option<Pos> {
        let wi = self.inner.nth_task(n)?;
        match self.inner.state.borrow().model.widgets.get(wi) {
            Some(burrow_core::markdown::Widget::Task { symbol, .. }) => Some(*symbol),
            _ => None,
        }
    }

    /// For tests: scroll so the `n`th task is at the top of the view.
    pub fn scroll_to_nth_task(&self, n: usize) {
        if let Some(p) = self.nth_task_symbol(n) {
            let mut it = self.inner.view.iter_at(p);
            self.inner.view.scroll_to_iter(&mut it, 0.0, true, 0.0, 0.0);
        }
    }

    /// Which elements are active (one flag per model element).
    pub fn active(&self) -> Vec<bool> {
        self.inner.state.borrow().active.clone()
    }

    pub fn active_count(&self) -> usize {
        self.inner
            .state
            .borrow()
            .active
            .iter()
            .filter(|a| **a)
            .count()
    }

    /// Read the current model.
    pub fn with_model<R>(&self, f: impl FnOnce(&Model) -> R) -> R {
        f(&self.inner.state.borrow().model)
    }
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

    fn unapply(&self, tag: &gtk::TextTag, r: Range) {
        self.buffer
            .remove_tag(tag, &self.iter(r.start), &self.iter(r.end));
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
            if let Some(i) = w.upgrade() {
                i.reparse_now();
            }
            glib::ControlFlow::Break
        });
    }

    fn text(&self) -> String {
        let b = &self.buffer;
        b.text(&b.start_iter(), &b.end_iter(), true).to_string()
    }

    fn reparse_now(&self) -> Timing {
        let t0 = Instant::now();
        let model = parse(&self.text());
        let t1 = Instant::now();
        let active = active_elements(&model, self.cursor());
        {
            let mut st = self.state.borrow_mut();
            st.scheduled = false;
            st.model = model;
            st.active = active;
        }
        self.restyle_lines(0, self.buffer.line_count() - 1);
        self.refresh_decos();
        self.rebind_overlays();
        self.schedule_position();
        let timing = Timing {
            parse_us: (t1 - t0).as_micros(),
            style_us: t1.elapsed().as_micros(),
        };
        self.state.borrow_mut().timing = timing;
        timing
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

    /// The tag that hides element `i`'s markers. A bullet's `-` turns
    /// transparent instead, so the drawn bullet takes its place (ED-07).
    fn hiding_tag(&self, st: &State, i: usize) -> &gtk::TextTag {
        if st.model.elements[i].kind == ElementKind::ListItem {
            &self.tags.ghost
        } else {
            &self.tags.hidden
        }
    }

    /// Extra room some elements need on their first line: a task's
    /// checkbox (whenever it shows: hidden marker, or raw mode, ED-06) and a
    /// callout's icon (while its markers are hidden). Returns the tag, the
    /// line, and whether the room is wanted now.
    fn room(&self, st: &State, i: usize) -> Option<(&gtk::TextTag, Range, bool)> {
        let el = &st.model.elements[i];
        let active = st.active.get(i).copied().unwrap_or(false);
        let (tag, wanted) = match el.kind {
            ElementKind::Task => (&self.tags.task_line, st.raw || !active),
            ElementKind::Callout => (&self.tags.callout_room, !Self::shown(st, i)),
            ElementKind::Image => {
                // §6.1 G7: a hidden image's line collapses to its newline,
                // in a tiny font, which carries the image's reserved space.
                let l = el.range.end.line;
                let newline = Range::new(Pos::new(l, i32::MAX), Pos::new(l + 1, 0));
                return Some((&self.tags.collapse, newline, !Self::shown(st, i)));
            }
            _ => return None,
        };
        let l = el.range.start.line;
        Some((tag, Range::new(Pos::new(l, 0), Pos::new(l + 1, 0)), wanted))
    }

    /// Restyle lines `first..=last` from scratch: clear every tag there,
    /// then apply the model's styles and markers, clipped to those lines.
    fn restyle_lines(&self, first: i32, last: i32) {
        let span = Range::new(Pos::new(first, 0), Pos::new(last + 1, 0));
        let (s, e) = (self.iter(span.start), self.iter(span.end));
        for t in self.tags.all() {
            self.buffer.remove_tag(t, &s, &e);
        }
        self.buffer.apply_tag(&self.tags.body, &s, &e);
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
        for (style, r) in &st.model.styles {
            if let Some(r) = clip(r) {
                self.apply(self.tags.for_style(*style), r);
            }
        }
        for (i, el) in st.model.elements.iter().enumerate() {
            if el.range.end < span.start || el.range.start > span.end {
                continue;
            }
            let hide = !Self::shown(&st, i);
            for m in el.markers.iter().filter_map(clip) {
                self.apply(&self.tags.marker, m);
                if hide {
                    self.apply(self.hiding_tag(&st, i), m);
                }
            }
            if let Some((tag, r, true)) = self.room(&st, i)
                && let Some(r) = clip(&r)
            {
                self.apply(tag, r);
            }
        }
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

    /// The hidden front matter, unless Show Markdown Syntax is on.
    /// None while a re-parse is pending, because the model is stale then.
    fn hidden_front_matter(&self) -> Option<Range> {
        let st = self.state.borrow();
        if st.raw || st.scheduled || st.undoing {
            None
        } else {
            st.model.front_matter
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

    /// Recompute the active set after a cursor or selection change, and
    /// show or hide only the markers that changed (PERF-04).
    fn update_active(&self) {
        if self.state.borrow().guarding {
            return; // the guard is moving the cursor; it recomputes after
        }
        // Moving the cursor re-enters this only while `guarding`, so the
        // active set is recomputed below, once, after the move.
        self.keep_cursor_out_of_front_matter();
        let new = {
            let mut st = self.state.borrow_mut();
            if st.scheduled {
                return; // a re-parse is coming and recomputes everything
            }
            if st.pointer_down {
                st.deferred = true;
                return;
            }
            active_elements(&st.model, self.cursor())
        };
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
            let tag = self.hiding_tag(&st, i);
            let shown = Self::shown(&st, i);
            for m in &el.markers {
                if shown {
                    self.unapply(tag, *m);
                } else {
                    self.apply(tag, *m);
                }
            }
            if let Some((room, r, wanted)) = self.room(&st, i) {
                if wanted {
                    self.apply(room, r);
                } else {
                    self.unapply(room, r);
                }
            }
            decos_changed |= matches!(
                el.kind,
                ElementKind::ListItem
                    | ElementKind::Rule
                    | ElementKind::CodeBlock
                    | ElementKind::Callout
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
        let st = self.state.borrow();
        let shown_at = |kind: ElementKind, line: i32, col: Option<i32>| {
            st.model.elements.iter().enumerate().any(|(i, e)| {
                e.kind == kind
                    && e.range.start.line == line
                    && col.is_none_or(|c| e.range.start.col == c)
                    && Self::shown(&st, i)
            })
        };
        let decos: Vec<Deco> = st
            .model
            .decos
            .iter()
            .filter(|d| match d {
                Deco::Bullet { at, .. } => !shown_at(ElementKind::ListItem, at.line, Some(at.col)),
                Deco::Rule { line } => !shown_at(ElementKind::Rule, *line, None),
                Deco::CodeLang { line, .. } => !shown_at(ElementKind::CodeBlock, line - 1, None),
                _ => true,
            })
            .cloned()
            .collect();
        // A hidden callout's icon goes where its title text starts.
        let icons = st
            .model
            .elements
            .iter()
            .enumerate()
            .filter(|(i, e)| e.kind == ElementKind::Callout && !Self::shown(&st, *i))
            .filter_map(|(_, e)| {
                let line = e.range.start.line;
                let kind = st.model.decos.iter().find_map(|d| match d {
                    Deco::Block {
                        kind: BlockKind::Callout(k),
                        first,
                        ..
                    } if *first == line => Some(*k),
                    _ => None,
                })?;
                Some((e.markers.first()?.end, kind))
            })
            .collect();
        drop(st);
        self.view.set_decos(decos);
        self.view.set_callout_icons(icons);
    }
}
