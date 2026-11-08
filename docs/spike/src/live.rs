//! THROWAWAY spike code. Keeps a GtkSourceView buffer styled as live markdown:
//! parse on every edit, hide syntax markers outside the element under the
//! cursor, and float real widgets (checkboxes, images, tables) over the text.
//!
//! The buffer always holds exactly the file's text: widgets are overlays, not
//! child anchors, and hiding is done with an `invisible` tag.

use crate::parse::{self, Model, Pos, Range, Style, Widget};
use crate::view::{BLOCK_INSET, LiveView, MARGIN};
use relm4::gtk::{self, gdk, glib, pango, prelude::*};
use sourceview5::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    pub parse_us: u128,
    pub tag_us: u128,
}

struct Tags {
    body: gtk::TextTag,
    headings: Vec<gtk::TextTag>,
    strong: gtk::TextTag,
    emph: gtk::TextTag,
    strike: gtk::TextTag,
    highlight: gtk::TextTag,
    code: gtk::TextTag,
    link: gtk::TextTag,
    wikilink: gtk::TextTag,
    hashtag: gtk::TextTag,
    callout: gtk::TextTag,
    callout_title: gtk::TextTag,
    codeblock: gtk::TextTag,
    block_first: gtk::TextTag,
    block_last: gtk::TextTag,
    task_done: gtk::TextTag,
    task_line: gtk::TextTag,
    frontmatter: gtk::TextTag,
    marker: gtk::TextTag,
    collapse: gtk::TextTag,
    hidden: gtk::TextTag,
}

impl Tags {
    fn new(table: &gtk::TextTagTable) -> Self {
        let add = |t: gtk::TextTag| {
            table.add(&t);
            t
        };
        let fg = |hex: &str| gdk::RGBA::parse(hex).unwrap();
        let block_margin = MARGIN + BLOCK_INSET;
        // Creation order is priority order: later tags win.
        let body = add(gtk::TextTag::builder().line_height(1.45).build());
        let scales = [1.9, 1.45, 1.22, 1.1, 1.0, 1.0];
        let above = [10, 22, 16, 12, 10, 10];
        let headings = (0..6)
            .map(|i| {
                add(gtk::TextTag::builder()
                    .weight(800)
                    .scale(scales[i])
                    .pixels_above_lines(above[i])
                    .pixels_below_lines(4)
                    .build())
            })
            .collect();
        Self {
            body,
            headings,
            strong: add(gtk::TextTag::builder().weight(700).build()),
            emph: add(gtk::TextTag::builder().style(pango::Style::Italic).build()),
            strike: add(gtk::TextTag::builder().strikethrough(true).foreground_rgba(&fg("#66666c")).build()),
            highlight: add(gtk::TextTag::builder().background_rgba(&fg("rgba(248,228,92,0.55)")).build()),
            code: add(gtk::TextTag::builder().family("Monospace").scale(0.9).build()),
            link: add(gtk::TextTag::builder().foreground_rgba(&fg("#0461be")).underline(pango::Underline::Single).build()),
            wikilink: add(gtk::TextTag::builder().foreground_rgba(&fg("#0461be")).weight(500).build()),
            hashtag: add(gtk::TextTag::builder().foreground_rgba(&fg("#0457ad")).weight(500).build()),
            callout: add(gtk::TextTag::builder().left_margin(block_margin).right_margin(block_margin).build()),
            callout_title: add(gtk::TextTag::builder().weight(700).foreground_rgba(&fg("#7a4d00")).build()),
            codeblock: add(gtk::TextTag::builder()
                .family("Monospace")
                .scale(0.9)
                .line_height(1.3)
                .left_margin(block_margin)
                .right_margin(block_margin)
                .build()),
            block_first: add(gtk::TextTag::builder().pixels_above_lines(10).build()),
            block_last: add(gtk::TextTag::builder().pixels_below_lines(10).build()),
            task_done: add(gtk::TextTag::builder().foreground_rgba(&fg("#66666c")).build()),
            task_line: add(gtk::TextTag::builder().left_margin(MARGIN + 28).build()),
            frontmatter: add(gtk::TextTag::builder().family("Monospace").scale(0.9).foreground_rgba(&fg("#77767b")).build()),
            marker: add(gtk::TextTag::builder().foreground_rgba(&fg("#77767b")).build()),
            collapse: add(gtk::TextTag::builder().size_points(1.0).line_height(0.1).build()),
            hidden: add(gtk::TextTag::builder().invisible(true).build()),
        }
    }

    fn all(&self) -> Vec<&gtk::TextTag> {
        let mut v = vec![
            &self.body, &self.strong, &self.emph, &self.strike, &self.highlight, &self.code, &self.link,
            &self.wikilink, &self.hashtag, &self.callout, &self.callout_title, &self.codeblock,
            &self.block_first, &self.block_last, &self.task_done, &self.task_line, &self.frontmatter,
            &self.marker, &self.collapse, &self.hidden,
        ];
        v.extend(self.headings.iter());
        v
    }

    fn for_style(&self, s: Style) -> &gtk::TextTag {
        match s {
            Style::Heading(l) => &self.headings[(l.clamp(1, 6) - 1) as usize],
            Style::Strong => &self.strong,
            Style::Emph => &self.emph,
            Style::Strike => &self.strike,
            Style::Highlight => &self.highlight,
            Style::Code => &self.code,
            Style::Link => &self.link,
            Style::WikiLink => &self.wikilink,
            Style::Tag => &self.hashtag,
            Style::Callout => &self.callout,
            Style::CalloutTitle => &self.callout_title,
            Style::CodeBlock => &self.codeblock,
            Style::BlockFirst => &self.block_first,
            Style::BlockLast => &self.block_last,
            Style::TaskDone => &self.task_done,
            Style::FrontMatter => &self.frontmatter,
        }
    }
}

enum Overlay {
    Task(gtk::CheckButton),
    Image(gtk::Picture, i32),
    Table(gtk::Grid, i32),
}

/// GTK will not remove overlay children from a TextView (4.24 warns "is not a
/// child" and leaves them), so widgets are pooled and reused instead.
#[derive(Default)]
struct Pools {
    tasks: Vec<(gtk::CheckButton, Rc<Cell<usize>>, glib::SignalHandlerId)>,
    images: Vec<gtk::Picture>,
    tables: Vec<(gtk::Grid, Rc<Cell<i32>>)>,
}

#[derive(Default)]
struct State {
    model: Model,
    active: Vec<bool>,
    raw: bool,
    overlays: Vec<Overlay>,
    pools: Pools,
    /// One tag per widget, carrying the vertical space the widget needs.
    space_tags: Vec<Option<gtk::TextTag>>,
    scheduled: bool,
    last: Timing,
    last_cursor: Pos,
}

struct Inner {
    view: LiveView,
    buffer: sourceview5::Buffer,
    tags: Tags,
    base_dir: PathBuf,
    textures: RefCell<HashMap<String, Option<gdk::Texture>>>,
    state: RefCell<State>,
    on_stats: RefCell<Option<Box<dyn Fn(String)>>>,
    me: RefCell<Weak<Inner>>,
}

#[derive(Clone)]
pub struct LiveEditor {
    inner: Rc<Inner>,
}

impl LiveEditor {
    pub fn new(base_dir: PathBuf) -> Self {
        let buffer = sourceview5::Buffer::new(None::<&gtk::TextTagTable>);
        buffer.set_highlight_syntax(false);
        buffer.set_highlight_matching_brackets(false);
        let tags = Tags::new(&buffer.tag_table());
        let view = LiveView::new(&buffer);
        view.set_wrap_mode(gtk::WrapMode::WordChar);
        view.set_left_margin(MARGIN);
        view.set_right_margin(MARGIN);
        view.set_top_margin(28);
        view.set_bottom_margin(120);
        view.set_pixels_inside_wrap(2);
        view.add_css_class("burrow");

        let inner = Rc::new(Inner {
            view,
            buffer,
            tags,
            base_dir,
            textures: RefCell::default(),
            state: RefCell::default(),
            on_stats: RefCell::default(),
            me: RefCell::default(),
        });
        *inner.me.borrow_mut() = Rc::downgrade(&inner);

        let w = Rc::downgrade(&inner);
        inner.buffer.connect_changed(move |_| {
            if let Some(i) = w.upgrade() {
                Inner::schedule(&i);
            }
        });
        let w = Rc::downgrade(&inner);
        inner.buffer.connect_notify_local(Some("cursor-position"), move |_, _| {
            if let Some(i) = w.upgrade() {
                i.update_active();
            }
        });
        let w = Rc::downgrade(&inner);
        inner.buffer.connect_mark_set(move |b, _, mark| {
            if mark == &b.selection_bound() {
                if let Some(i) = w.upgrade() {
                    i.update_active();
                }
            }
        });
        // Overlay children never receive clicks (GtkTextView takes them), so
        // route presses over a widget ourselves, before the text view sees them.
        let click = gtk::GestureClick::new();
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(&inner);
        click.connect_pressed(move |g, _, x, y| {
            let Some(i) = w.upgrade() else { return };
            let picked = i.view.pick(x, y, gtk::PickFlags::DEFAULT);
            if std::env::var_os("SPIKE_TRACE").is_some() {
                eprintln!("press {x:.0},{y:.0} picked {:?}", picked.as_ref().map(|p| p.type_().name()));
            }
            if let Some(wi) = i.overlay_at(x, y) {
                g.set_state(gtk::EventSequenceState::Claimed);
                i.activate_overlay(wi);
            }
        });
        inner.view.add_controller(click);
        let w = Rc::downgrade(&inner);
        inner.view.add_tick_callback(move |_, _| {
            if let Some(i) = w.upgrade() {
                i.position_overlays();
            }
            glib::ControlFlow::Continue
        });
        Self { inner }
    }

    pub fn view(&self) -> &LiveView {
        &self.inner.view
    }

    pub fn buffer(&self) -> &sourceview5::Buffer {
        &self.inner.buffer
    }

    pub fn connect_stats(&self, f: impl Fn(String) + 'static) {
        *self.inner.on_stats.borrow_mut() = Some(Box::new(f));
    }

    pub fn load(&self, text: &str) {
        let b = &self.inner.buffer;
        b.begin_irreversible_action();
        b.set_text(text);
        b.end_irreversible_action();
        b.place_cursor(&b.start_iter());
        self.reparse_now();
    }

    pub fn text(&self) -> String {
        let b = &self.inner.buffer;
        b.text(&b.start_iter(), &b.end_iter(), true).to_string()
    }

    pub fn set_raw(&self, raw: bool) {
        self.inner.state.borrow_mut().raw = raw;
        self.reparse_now();
    }

    pub fn reparse_now(&self) -> Timing {
        self.inner.reparse_now()
    }

    pub fn place_cursor(&self, p: Pos) {
        let it = self.inner.view.iter_at(p);
        self.inner.buffer.place_cursor(&it);
    }

    pub fn task_count(&self) -> usize {
        self.inner.state.borrow().model.widgets.iter().filter(|w| matches!(w, Widget::Task { .. })).count()
    }

    pub fn toggle_nth_task(&self, n: usize) {
        let idx = self
            .inner
            .state
            .borrow()
            .model
            .widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| matches!(w, Widget::Task { .. }))
            .nth(n)
            .map(|(i, _)| i);
        if let Some(i) = idx {
            self.inner.toggle_task(i);
        }
    }

    pub fn incremental_keystroke(&self, line: i32) -> (u128, u128) {
        let t0 = Instant::now();
        let text = self.text();
        let model = parse::parse(&text);
        let t1 = Instant::now();
        {
            let mut st = self.inner.state.borrow_mut();
            st.active = self.inner.compute_active(&model);
            st.model = model;
        }
        self.inner.retag_lines((line - 20).max(0), line + 20);
        (t1.duration_since(t0).as_micros(), t1.elapsed().as_micros())
    }

    pub fn time_position_overlays(&self) -> u128 {
        let t0 = Instant::now();
        self.inner.position_overlays();
        t0.elapsed().as_micros()
    }

    pub fn active_count(&self) -> usize {
        self.inner.state.borrow().active.iter().filter(|a| **a).count()
    }
}

impl Inner {
    fn iter(&self, p: Pos) -> gtk::TextIter {
        self.view.iter_at(p)
    }

    fn apply(&self, tag: &gtk::TextTag, r: Range) {
        self.buffer.apply_tag(tag, &self.iter(r.start), &self.iter(r.end));
    }

    fn unapply(&self, tag: &gtk::TextTag, r: Range) {
        self.buffer.remove_tag(tag, &self.iter(r.start), &self.iter(r.end));
    }

    fn schedule(this: &Rc<Self>) {
        let mut st = this.state.borrow_mut();
        if st.scheduled {
            return;
        }
        st.scheduled = true;
        // HIGH_IDLE runs before GTK paints the next frame, so freshly typed
        // (untagged) characters never flash unstyled.
        let w: Weak<Self> = Rc::downgrade(this);
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let Some(i) = w.upgrade() {
                i.reparse_now();
            }
            glib::ControlFlow::Break
        });
    }

    fn reparse_now(&self) -> Timing {
        let t0 = Instant::now();
        let text = self.buffer.text(&self.buffer.start_iter(), &self.buffer.end_iter(), true).to_string();
        let model = parse::parse(&text);
        let t1 = Instant::now();
        {
            let mut st = self.state.borrow_mut();
            st.scheduled = false;
            st.active = self.compute_active(&model);
            st.model = model;
        }
        self.retag_all();
        let t2 = Instant::now();
        self.rebuild_overlays();
        if std::env::var_os("SPIKE_SPLIT").is_some() { eprintln!("split retag {:.2} ms overlays {:.2} ms", (t2 - t1).as_secs_f64() * 1e3, t2.elapsed().as_secs_f64() * 1e3); }
        let timing = Timing {
            parse_us: (t1 - t0).as_micros(),
            tag_us: t1.elapsed().as_micros(),
        };
        self.state.borrow_mut().last = timing;
        self.report();
        timing
    }

    fn report(&self) {
        let st = self.state.borrow();
        let msg = format!(
            "parse {:.1} ms · style {:.1} ms · {} elements · {} revealed",
            st.last.parse_us as f64 / 1000.0,
            st.last.tag_us as f64 / 1000.0,
            st.model.elements.len(),
            st.active.iter().filter(|a| **a).count()
        );
        drop(st);
        if let Some(f) = self.on_stats.borrow().as_ref() {
            f(msg);
        }
    }

    fn cursor_and_bound(&self) -> (Pos, Pos) {
        let to_pos = |it: gtk::TextIter| Pos::new(it.line(), it.line_index());
        let c = self.buffer.iter_at_mark(&self.buffer.get_insert());
        let s = self.buffer.iter_at_mark(&self.buffer.selection_bound());
        (to_pos(c), to_pos(s))
    }

    fn compute_active(&self, model: &Model) -> Vec<bool> {
        let (c, s) = self.cursor_and_bound();
        model
            .elements
            .iter()
            .map(|e| if c == s { e.range.touches(c) } else { e.range.overlaps(c, s) })
            .collect()
    }

    fn update_active(&self) {
        if std::env::var_os("SPIKE_TRACE").is_some() { let (c, _) = self.cursor_and_bound(); eprintln!("cursor {}:{}", c.line, c.col); }
        let new = {
            let st = self.state.borrow();
            if st.scheduled {
                return; // a reparse is coming and will recompute everything
            }
            self.compute_active(&st.model)
        };
        let changed: Vec<usize> = {
            let st = self.state.borrow();
            new.iter().zip(st.active.iter()).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| i).collect()
        };
        if changed.is_empty() {
            self.state.borrow_mut().last_cursor = self.cursor_and_bound().0;
            return;
        }
        // Entering a collapsed table from above lands on its last (only
        // visible) line; send the cursor to the first row instead.
        let (c, s) = self.cursor_and_bound();
        if c == s {
            let jump = {
                let st = self.state.borrow();
                st.model.widgets.iter().find_map(|w| match w {
                    Widget::Table { element, first_line, last_line, .. }
                        if !st.active[*element] && new[*element] && c.line == *last_line && c.col == 0
                            && st.last_cursor.line < *first_line =>
                    {
                        Some(Pos::new(*first_line, 2))
                    }
                    _ => None,
                })
            };
            if let Some(p) = jump {
                self.state.borrow_mut().last_cursor = p;
                let it = self.iter(p);
                self.buffer.place_cursor(&it);
                return; // place_cursor re-enters update_active
            }
        }
        self.state.borrow_mut().last_cursor = c;
        self.state.borrow_mut().active = new;
        for i in &changed {
            self.apply_element_visibility(*i);
        }
        let widgets: Vec<usize> = {
            let st = self.state.borrow();
            st.model
                .widgets
                .iter()
                .enumerate()
                .filter(|(_, w)| changed.contains(&widget_element(w)))
                .map(|(i, _)| i)
                .collect()
        };
        for w in widgets {
            self.apply_widget_space(w);
        }
        self.report();
    }

    fn apply_element_visibility(&self, i: usize) {
        let st = self.state.borrow();
        let show = st.raw || st.active[i];
        for m in &st.model.elements[i].markers {
            if show {
                self.unapply(&self.tags.hidden, *m);
            } else {
                self.apply(&self.tags.hidden, *m);
            }
        }
    }

    /// The line a block widget sits under, and that line's newline.
    fn newline_of(&self, line: i32) -> Range {
        let start = self.iter(Pos::new(line, 0));
        let mut end = start;
        if !end.ends_line() {
            end.forward_to_line_end();
        }
        let mut nl_end = end;
        nl_end.forward_char();
        Range::new(Pos::new(line, end.line_index()), Pos::new(nl_end.line(), nl_end.line_index()))
    }

    fn apply_widget_space(&self, wi: usize) {
        let st = self.state.borrow();
        let w = &st.model.widgets[wi];
        let active = st.raw || st.active[widget_element(w)];
        let raw = st.raw;
        let space = st.space_tags.get(wi).cloned().flatten();
        match (w, &st.overlays.get(wi)) {
            (Widget::Task { .. }, Some(Overlay::Task(cb))) => cb.set_visible(!active),
            (Widget::Image { line, .. }, Some(Overlay::Image(pic, _))) => {
                let nl = self.newline_of(*line);
                let whole = Range::new(Pos::new(*line, 0), nl.end);
                if active { self.unapply(&self.tags.collapse, nl) } else { self.apply(&self.tags.collapse, nl) }
                if let Some(t) = &space {
                    if raw { self.unapply(t, whole) } else { self.apply(t, whole) }
                }
                pic.set_visible(!raw);
            }
            (Widget::Table { last_line, .. }, Some(Overlay::Table(grid, _))) => {
                let nl = self.newline_of(*last_line);
                let whole = Range::new(Pos::new(*last_line, 0), nl.end);
                if let Some(t) = &space {
                    if active {
                        self.unapply(&self.tags.collapse, nl);
                        self.unapply(t, whole);
                    } else {
                        self.apply(&self.tags.collapse, nl);
                        self.apply(t, whole);
                    }
                }
                grid.set_visible(!active);
            }
            _ => {}
        }
    }

    fn retag_all(&self) {
        let (s, e) = (self.buffer.start_iter(), self.buffer.end_iter());
        for t in self.tags.all() {
            self.buffer.remove_tag(t, &s, &e);
        }
        {
            let mut st = self.state.borrow_mut();
            for t in st.space_tags.drain(..).flatten() {
                self.buffer.tag_table().remove(&t);
            }
        }
        self.buffer.apply_tag(&self.tags.body, &s, &e);
        let st = self.state.borrow();
        for (style, r) in &st.model.styles {
            self.apply(self.tags.for_style(*style), *r);
        }
        for (i, el) in st.model.elements.iter().enumerate() {
            for m in &el.markers {
                self.apply(&self.tags.marker, *m);
                if !st.raw && !st.active[i] {
                    self.apply(&self.tags.hidden, *m);
                }
            }
        }
        for w in &st.model.widgets {
            if let Widget::Task { line, .. } = w {
                let r = Range::new(Pos::new(*line, 0), Pos::new(*line + 1, 0));
                if !st.raw {
                    self.apply(&self.tags.task_line, r);
                }
            }
        }
        self.view.set_decos(st.model.decos.clone());
    }

    /// Spike measurement: re-tag only lines first..=last (what an incremental
    /// implementation would do for the block around an edit).
    fn retag_lines(&self, first: i32, last: i32) {
        let s = self.iter(Pos::new(first, 0));
        let e = self.iter(Pos::new(last + 1, 0));
        for t in self.tags.all() {
            self.buffer.remove_tag(t, &s, &e);
        }
        self.buffer.apply_tag(&self.tags.body, &s, &e);
        let st = self.state.borrow();
        let inside = |r: &Range| r.end.line >= first && r.start.line <= last;
        for (style, r) in st.model.styles.iter().filter(|(_, r)| inside(r)) {
            self.apply(self.tags.for_style(*style), *r);
        }
        for (i, el) in st.model.elements.iter().enumerate().filter(|(_, e)| inside(&e.range)) {
            for m in &el.markers {
                self.apply(&self.tags.marker, *m);
                if !st.raw && !st.active[i] {
                    self.apply(&self.tags.hidden, *m);
                }
            }
        }
    }

    fn texture(&self, url: &str) -> Option<gdk::Texture> {
        self.textures
            .borrow_mut()
            .entry(url.to_string())
            .or_insert_with(|| gdk::Texture::from_filename(self.base_dir.join(url)).ok())
            .clone()
    }

    fn rebuild_overlays(&self) {
        let widgets = self.state.borrow().model.widgets.clone();
        let mut pools = std::mem::take(&mut self.state.borrow_mut().pools);
        let (mut nt, mut ni, mut ng) = (0usize, 0usize, 0usize);
        let mut overlays = Vec::new();
        let mut space_tags = Vec::new();
        for (wi, w) in widgets.iter().enumerate() {
            match w {
                Widget::Task { checked, .. } => {
                    if nt == pools.tasks.len() {
                        let cb = gtk::CheckButton::new();
                        cb.add_css_class("md-task");
                        let idx = Rc::new(Cell::new(0usize));
                        let weak = self.weak_self();
                        let i2 = idx.clone();
                        let hid = cb.connect_toggled(move |_| {
                            if let Some(i) = weak.upgrade() {
                                i.toggle_task(i2.get());
                            }
                        });
                        self.view.add_overlay(&cb, 0, 0);
                        pools.tasks.push((cb, idx, hid));
                    }
                    let (cb, idx, hid) = &pools.tasks[nt];
                    idx.set(wi);
                    cb.block_signal(hid);
                    cb.set_active(*checked);
                    cb.unblock_signal(hid);
                    cb.set_visible(true);
                    overlays.push(Overlay::Task(cb.clone()));
                    space_tags.push(None);
                    nt += 1;
                }
                Widget::Image { url, .. } => {
                    if ni == pools.images.len() {
                        let pic = gtk::Picture::new();
                        pic.set_can_shrink(true);
                        pic.add_css_class("md-image");
                        self.view.add_overlay(&pic, 0, 0);
                        pools.images.push(pic);
                    }
                    let pic = &pools.images[ni];
                    let (w, h) = match self.texture(url) {
                        Some(t) => {
                            pic.set_paintable(Some(&t));
                            let w = t.width().min(560);
                            (w, t.height() * w / t.width().max(1))
                        }
                        None => {
                            pic.set_paintable(None::<&gdk::Paintable>);
                            (240, 60)
                        }
                    };
                    pic.set_size_request(w, h);
                    pic.set_visible(true);
                    let tag = gtk::TextTag::builder().pixels_below_lines(h + 16).build();
                    self.buffer.tag_table().add(&tag);
                    overlays.push(Overlay::Image(pic.clone(), h + 16));
                    space_tags.push(Some(tag));
                    ni += 1;
                }
                Widget::Table { rows, first_line, .. } => {
                    if ng == pools.tables.len() {
                        let grid = gtk::Grid::new();
                        grid.add_css_class("md-table");
                        grid.set_overflow(gtk::Overflow::Hidden);
                        let first = Rc::new(Cell::new(0i32));
                        let click = gtk::GestureClick::new();
                        let weak = self.weak_self();
                        let f2 = first.clone();
                        click.connect_released(move |_, _, _, _| {
                            if let Some(i) = weak.upgrade() {
                                let it = i.iter(Pos::new(f2.get(), 2));
                                i.buffer.place_cursor(&it);
                                i.view.grab_focus();
                            }
                        });
                        grid.add_controller(click);
                        self.view.add_overlay(&grid, 0, 0);
                        pools.tables.push((grid, first));
                    }
                    let (grid, first) = &pools.tables[ng];
                    first.set(*first_line);
                    while let Some(c) = grid.first_child() {
                        grid.remove(&c);
                    }
                    for (r, row) in rows.iter().enumerate() {
                        for (c, cell) in row.iter().enumerate() {
                            let l = gtk::Label::new(Some(cell));
                            l.set_xalign(0.0);
                            l.set_hexpand(true);
                            l.add_css_class(if r == 0 { "head" } else { "cell" });
                            grid.attach(&l, c as i32, r as i32, 1, 1);
                        }
                    }
                    grid.set_visible(true);
                    let tag = gtk::TextTag::builder().pixels_below_lines(0).build();
                    self.buffer.tag_table().add(&tag);
                    overlays.push(Overlay::Table(grid.clone(), 0));
                    space_tags.push(Some(tag));
                    ng += 1;
                }
            }
        }
        for (cb, _, _) in &pools.tasks[nt..] { cb.set_visible(false); }
        for pic in &pools.images[ni..] { pic.set_visible(false); }
        for (g, _) in &pools.tables[ng..] { g.set_visible(false); }
        {
            let mut st = self.state.borrow_mut();
            st.overlays = overlays;
            st.space_tags = space_tags;
            st.pools = pools;
        }
        for wi in 0..widgets.len() {
            self.apply_widget_space(wi);
        }
        self.position_overlays();
    }

    fn weak_self(&self) -> Weak<Inner> {
        self.me.borrow().clone()
    }

    /// Which widget overlay (if any) covers this point in widget coordinates.
    fn overlay_at(&self, x: f64, y: f64) -> Option<usize> {
        let st = self.state.borrow();
        st.overlays.iter().position(|o| {
            let w: gtk::Widget = match o {
                Overlay::Task(w) => w.clone().upcast(),
                Overlay::Image(w, _) => w.clone().upcast(),
                Overlay::Table(w, _) => w.clone().upcast(),
            };
            w.is_visible()
                && w.compute_bounds(&self.view).is_some_and(|b| {
                    b.contains_point(&gtk::graphene::Point::new(x as f32, y as f32))
                })
        })
    }

    fn activate_overlay(&self, wi: usize) {
        let target = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Task { .. }) => None,
            Some(Widget::Table { first_line, .. }) => Some(Pos::new(*first_line, 2)),
            Some(Widget::Image { line, .. }) => Some(Pos::new(*line, 2)),
            None => return,
        };
        match target {
            None => self.toggle_task(wi),
            Some(p) => {
                let it = self.iter(p);
                self.buffer.place_cursor(&it);
                self.view.grab_focus();
            }
        }
    }

    fn toggle_task(&self, wi: usize) {
        let (symbol, checked) = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Task { symbol, checked, .. }) => (*symbol, *checked),
            _ => return,
        };
        let mut a = self.iter(symbol);
        let mut b = a;
        b.forward_char();
        self.buffer.begin_user_action();
        self.buffer.delete(&mut a, &mut b);
        self.buffer.insert(&mut a, if checked { " " } else { "x" });
        self.buffer.end_user_action();
    }

    fn position_overlays(&self) {
        let width = self.view.width();
        if width <= 0 {
            return;
        }
        let mut guard = self.state.borrow_mut();
        let st = &mut *guard;
        for (wi, w) in st.model.widgets.iter().enumerate() {
            match (w, st.overlays.get_mut(wi)) {
                (Widget::Task { text_start, .. }, Some(Overlay::Task(cb))) => {
                    let loc = self.view.pos_rect(&self.iter(*text_start));
                    let (_, h, _, _) = cb.measure(gtk::Orientation::Vertical, -1);
                    move_if_needed(&self.view, cb, MARGIN - 2, loc.y() + (loc.height() - h) / 2);
                }
                (Widget::Image { line, .. }, Some(Overlay::Image(pic, space))) => {
                    let (y, h) = self.view.line_yrange(&self.iter(Pos::new(*line, 0)));
                    if std::env::var_os("SPIKE_TRACE").is_some() { eprintln!("image line {line} y={y} h={h} space={space}"); }
                    move_if_needed(&self.view, pic, MARGIN, y + h - *space + 6);
                }
                (Widget::Table { last_line, .. }, Some(Overlay::Table(grid, space))) => {
                    let gw = width - 2 * MARGIN;
                    if grid.width_request() != gw {
                        grid.set_size_request(gw, -1);
                    }
                    let (_, nat, _, _) = grid.measure(gtk::Orientation::Vertical, gw);
                    if nat + 12 != *space {
                        *space = nat + 12;
                        if let Some(Some(t)) = st.space_tags.get(wi) {
                            t.set_pixels_below_lines(*space);
                        }
                    }
                    let (y, h) = self.view.line_yrange(&self.iter(Pos::new(*last_line, 0)));
                    move_if_needed(&self.view, grid, MARGIN, y + h - *space + 4);
                }
                _ => {}
            }
        }
    }
}

fn move_if_needed(view: &LiveView, w: &impl IsA<gtk::Widget>, x: i32, y: i32) {
    // Overlay children are placed in buffer coordinates and scroll with the text.
    let key = (x, y);
    let prev: Option<(i32, i32)> = unsafe { w.as_ref().data::<(i32, i32)>("burrow-pos").map(|p| *p.as_ptr()) };
    if prev != Some(key) {
        view.move_overlay(w, x, y);
        unsafe { w.as_ref().set_data("burrow-pos", key) };
    }
}

fn widget_element(w: &Widget) -> usize {
    match w {
        Widget::Task { element, .. } | Widget::Image { element, .. } | Widget::Table { element, .. } => *element,
    }
}

