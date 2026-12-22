//! Widgets floated over the text: task checkboxes, images and table grids.
//!
//! - **Only near the screen.** Widgets are bound to overlays only for the
//!   visible lines plus `WINDOW_SLACK` either side; the rest of a long note
//!   has none. A 1 MB note has thousands of tasks, images and tables, and
//!   GTK allocates every overlay child on every layout (PERF-02, PERF-03).
//! - **Pooled.** GTK can't remove a text view's overlay children (§6.1 G4),
//!   so overlays come from per-kind pools and are reused; spare ones are
//!   hidden.
//! - **Shown only once placed.** A slot is shown and hit-tested only after
//!   the positioning pass has put it where its current widget is; until
//!   then it sits at (0, 0) or at its previous widget's spot (§6.1 G5).
//! - **Space without widgets.** Every image and table reserves its height
//!   above its anchor line (never below it, §6.1 G11) with a shared,
//!   height-keyed `pixels-above-lines` tag (`Inner::space_tag`, totalled
//!   with the line's other space by `Inner::space_around`), applied by the
//!   restyle whether the widget is
//!   bound or not, so scrolling never jumps. The tag table grows with the
//!   number of distinct heights, not with edits (G4).
//! - **Routed clicks.** Overlay children never get clicks (§6.1 G5). A
//!   capture-phase click gesture on the view hit-tests them and acts for
//!   them, so they're display widgets only.

use super::Inner;
use super::images::{self, Located};
use super::tags::TASK_INDENT;
use super::view::BLOCK_INSET;
use crate::i18n::gettext;
use burrow_core::links::percent_decode;
use burrow_core::markdown::{ElementKind, ImageSource, Model, Pos, Widget};
use relm4::gtk::{self, gdk, glib, graphene, prelude::*};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;

/// Lines beyond the visible ones whose widgets are bound and positioned,
/// so they're already in place when they scroll in.
const WINDOW_SLACK: i32 = 60;
/// Space between an image or table and the text below it.
pub(super) const WIDGET_GAP: i32 = 12;
/// Estimated height of a table row, until the grid is measured.
const ROW_ESTIMATE: i32 = 37;

pub(super) struct TaskSlot {
    button: gtk::CheckButton,
    /// Last position given to `move_overlay`, to skip no-op moves.
    at: Option<(i32, i32)>,
    /// Positioned for its current binding. Only a placed slot is shown or
    /// hit-tested.
    placed: bool,
    /// The model widget bound to it.
    wi: Option<usize>,
}

pub(super) struct ImageSlot {
    frame: gtk::Box,
    picture: gtk::Picture,
    placeholder: gtk::Box,
    icon: gtk::Image,
    title: gtk::Label,
    note: gtk::Label,
    size: (i32, i32),
    at: Option<(i32, i32)>,
    /// Positioned for its current binding (see `TaskSlot::placed`).
    placed: bool,
    wi: Option<usize>,
    /// The image it was last filled with: an edit re-binds the slots
    /// (`unbind_overlays`), and each image goes back to the slot that
    /// already shows it, so nothing in it changes (PERF-01).
    source: Option<ImageSource>,
    /// What a screen reader is told the image is (ED-23), as last set.
    spoken: String,
}

pub(super) struct TableSlot {
    grid: gtk::Grid,
    /// Hash of the rows the grid shows, to skip rebuilding unchanged grids.
    rows: u64,
    width: i32,
    at: Option<(i32, i32)>,
    /// Positioned for its current binding (see `TaskSlot::placed`).
    placed: bool,
    wi: Option<usize>,
}

/// A decoded image, or why there isn't one.
#[derive(Clone)]
pub(super) enum Texture {
    Loading,
    Ready(gdk::Texture),
    Failed,
}

/// A cached texture, with the `texture_generation` it was decoded (or is
/// being decoded) for.
pub(super) struct Cached {
    texture: Texture,
    generation: u64,
}

/// An image overlay's size, and whether its picture (not a placeholder)
/// shows.
pub type ImageState = ((i32, i32), bool);

/// A showing overlay: the widget it's placed for (None if it isn't placed)
/// and where it was put.
#[cfg(feature = "dev")]
pub type OverlaySpot = (Option<usize>, Option<(i32, i32)>);

/// The pools, and which slot each bound model widget uses.
#[derive(Default)]
pub(super) struct Pools {
    tasks: Vec<TaskSlot>,
    images: Vec<ImageSlot>,
    tables: Vec<TableSlot>,
    /// Model widget index → its slot, for the widgets near the screen.
    bound: HashMap<usize, Slot>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Task(usize),
    Image(usize),
    Table(usize),
}

impl Pools {
    fn widget(&self, slot: Slot) -> gtk::Widget {
        match slot {
            Slot::Task(k) => self.tasks[k].button.clone().upcast(),
            Slot::Image(k) => self.images[k].frame.clone().upcast(),
            Slot::Table(k) => self.tables[k].grid.clone().upcast(),
        }
    }

    fn placed(&self, slot: Slot) -> bool {
        match slot {
            Slot::Task(k) => self.tasks[k].placed,
            Slot::Image(k) => self.images[k].placed,
            Slot::Table(k) => self.tables[k].placed,
        }
    }

    /// Unbind a slot: not placed, so not shown.
    fn release(&mut self, slot: Slot) {
        match slot {
            Slot::Task(k) => {
                let s = &mut self.tasks[k];
                (s.wi, s.placed) = (None, false);
                s.button.set_visible(false);
            }
            Slot::Image(k) => {
                let s = &mut self.images[k];
                (s.wi, s.placed) = (None, false);
                s.frame.set_visible(false);
            }
            Slot::Table(k) => {
                let s = &mut self.tables[k];
                (s.wi, s.placed) = (None, false);
                s.grid.set_visible(false);
            }
        }
    }

    /// Hide every slot the last pass didn't place.
    fn hide_unplaced(&mut self) {
        for s in self.tasks.iter().filter(|s| !s.placed) {
            s.button.set_visible(false);
        }
        for s in self.images.iter().filter(|s| !s.placed) {
            s.frame.set_visible(false);
        }
        for s in self.tables.iter().filter(|s| !s.placed) {
            s.grid.set_visible(false);
        }
    }
}

fn hash_rows(rows: &[Vec<String>]) -> u64 {
    let mut h = DefaultHasher::new();
    rows.hash(&mut h);
    h.finish()
}

/// The line a widget's overlay hangs from: its own line, or a table's last.
pub(super) fn anchor_line(w: &Widget) -> i32 {
    match w {
        Widget::Task { line, .. } | Widget::Image { line, .. } => *line,
        Widget::Table { last_line, .. } => *last_line,
    }
}

/// A table inside a quote or callout sits within the box's padding, like
/// the text does (ED-08).
fn table_inset(m: &Model, element: usize) -> i32 {
    let mut p = m.elements.get(element).and_then(|e| e.parent);
    while let Some(j) = p {
        let e = &m.elements[j];
        if matches!(e.kind, ElementKind::Quote | ElementKind::Callout) {
            return BLOCK_INSET;
        }
        p = e.parent;
    }
    0
}

/// Decoded images by path, and their generation.
#[derive(Default)]
pub(super) struct TextureCache {
    /// Decoded images by path (ED-11).
    pub(super) textures: RefCell<std::collections::HashMap<PathBuf, Cached>>,
    /// Bumped when the vault's files change (`links_changed`): a texture
    /// cached before is decoded again on its next use, and a decode started
    /// before doesn't put its (maybe stale) result back.
    pub(super) generation: Cell<u64>,
}

impl Inner {
    /// §6.1 G5: the capture-phase click that routes presses to overlays,
    /// callout icons and links, and moves the cursor for the spelling menu.
    pub(super) fn install_clicks(self: &Rc<Self>) {
        // §6.1 G5: overlays never get clicks, so hit-test them here, before
        // the text view sees the press.
        let click = gtk::GestureClick::new();
        // Every button: a middle click on a link opens it (ED-10).
        click.set_button(0);
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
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
        self.view.add_controller(click);
    }

    /// PERF-02: overlays are positioned again when the text re-wraps,
    /// scrolls or changes height, or the top margin moves.
    pub(super) fn install_positioning(self: &Rc<Self>) {
        // PERF-02: re-position overlays when the text re-wraps or scrolls.
        let w = Rc::downgrade(self);
        self.view.connect_width_changed(move |_| {
            if let Some(i) = w.upgrade() {
                i.column_changed();
                i.schedule_position();
            }
        });
        // The note header sets the top margin, which moves every overlay.
        let w = Rc::downgrade(self);
        self.view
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
        let w = Rc::downgrade(self);
        self.view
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
                    let mut hs = i.handlers.adjustment.borrow_mut();
                    hs.push((adj.downgrade(), a));
                    hs.push((adj.downgrade(), b));
                }
            });
    }

    pub(super) fn disconnect_adjustment(&self) {
        for (adj, id) in self.handlers.adjustment.take() {
            if let Some(adj) = adj.upgrade() {
                adj.disconnect(id);
            }
        }
    }

    /// Position overlays once GTK has laid out the text (PERF-02).
    pub(super) fn schedule_position(&self) {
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

    /// The text column's width, or effectively unlimited before the view has
    /// been allocated (a width of 0 would give a negative column). The first
    /// allocation re-reserves every image's and table's space
    /// (`column_changed`).
    fn column_width(&self) -> i32 {
        let w = self.view.width();
        if w <= 0 {
            i32::MAX
        } else {
            (w - 2 * self.view.column_margin()).max(1)
        }
    }

    /// The texture for `path` if one is cached, without starting a load.
    fn cached_texture(&self, path: &PathBuf) -> Option<Texture> {
        self.images
            .textures
            .borrow()
            .get(path)
            .map(|c| c.texture.clone())
    }

    /// An image widget's display size, and whether it's a decoded picture
    /// (ED-11). A missing, failed or remote image is always the 240 x 60
    /// placeholder, whatever its hint; one not decoded yet takes the hinted
    /// size.
    fn image_size(&self, w: &Widget) -> ImageState {
        let Widget::Image { source, size, .. } = w else {
            return ((0, 0), false);
        };
        let tex = match self.locate_image(source) {
            Located::File(p) => Some(self.cached_texture(&p)),
            Located::Missing => Some(Some(Texture::Failed)),
            Located::Remote => None,
        };
        match tex {
            Some(Some(Texture::Ready(t))) => (
                images::display_size(Some((t.width(), t.height())), *size, self.column_width()),
                true,
            ),
            Some(None) | Some(Some(Texture::Loading)) => (
                images::display_size(None, *size, self.column_width()),
                false,
            ),
            Some(Some(Texture::Failed)) | None => (images::PLACEHOLDER, false),
        }
    }

    /// The height to reserve under widget `w`'s line, gap included: the
    /// image's display size (ED-11), or the table grid's measured (else
    /// estimated) height (ED-12).
    pub(super) fn reserved_height(&self, m: &Model, w: &Widget) -> Option<i32> {
        match w {
            Widget::Image { .. } => Some(self.image_size(w).0.1 + WIDGET_GAP),
            Widget::Table { element, rows, .. } => {
                let column = self.column_width() - 2 * table_inset(m, *element);
                let measured = self
                    .measured
                    .table_heights
                    .borrow()
                    .get(&(hash_rows(rows), column))
                    .copied();
                Some(measured.unwrap_or(rows.len() as i32 * ROW_ESTIMATE + 2) + WIDGET_GAP)
            }
            Widget::Task { .. } => None,
        }
    }

    /// Restyle the line carrying widget `wi`'s space if its height changed
    /// (an image decoded, a grid measured, the column resized).
    pub(super) fn refresh_space(&self, wi: usize) {
        let (line, want) = {
            let st = self.state.borrow();
            let Some(w) = st.model.widgets.get(wi) else {
                return;
            };
            let line = anchor_line(w);
            (line, self.space_around(&st, line))
        };
        let it = self.iter(Pos::new(line, 0));
        let (mut above, mut below) = (0, 0);
        for t in self.space_tags().iter().filter(|t| it.has_tag(*t)) {
            above = above.max(t.pixels_above_lines());
            below = below.max(t.pixels_below_lines());
        }
        if (above, below) == want {
            return;
        }
        // Totals on the line after depend on this room too (`space_around`).
        self.refresh_lines(line, line + 1);
    }

    /// Forget every binding (after a re-parse, widget indices change).
    /// With `hide`, every slot hides until a positioning pass places it
    /// again: after a load, or anything else that changes every line's
    /// height, no line is measured yet (§6.1 G9), so nothing may show at a
    /// stale position. Without it, the slots stay as they are until the
    /// pass that follows binds them again (mostly to the same widgets, so
    /// nothing moves) or hides them.
    pub(super) fn unbind_overlays(&self, hide: bool) {
        let mut pools = self.overlays.borrow_mut();
        pools.bound.clear();
        for s in &mut pools.tasks {
            (s.wi, s.placed) = (None, false);
        }
        for s in &mut pools.images {
            (s.wi, s.placed) = (None, false);
        }
        for s in &mut pools.tables {
            (s.wi, s.placed) = (None, false);
        }
        if hide {
            pools.hide_unplaced();
        }
    }

    /// Bind the widgets on lines `top..=bottom` that aren't bound yet, and
    /// unbind the ones that left that window.
    fn bind_window(&self, top: i32, bottom: i32) {
        let st = self.state.borrow();
        let widgets = &st.model.widgets;
        {
            let mut pools = self.overlays.borrow_mut();
            let gone: Vec<usize> = pools
                .bound
                .keys()
                .copied()
                .filter(|wi| {
                    widgets
                        .get(*wi)
                        .is_none_or(|w| anchor_line(w) < top || anchor_line(w) > bottom)
                })
                .collect();
            for wi in gone {
                if let Some(slot) = pools.bound.remove(&wi) {
                    pools.release(slot);
                }
            }
        }
        let window: Vec<usize> = st.index.widgets_on(top, bottom).collect();
        for wi in window {
            if self.overlays.borrow().bound.contains_key(&wi) {
                continue;
            }
            let w = &widgets[wi];
            let slot = self.free_slot(w);
            self.fill(w, slot);
            let mut pools = self.overlays.borrow_mut();
            pools.bound.insert(wi, slot);
            match slot {
                Slot::Task(k) => pools.tasks[k].wi = Some(wi),
                Slot::Image(k) => pools.images[k].wi = Some(wi),
                Slot::Table(k) => pools.tables[k].wi = Some(wi),
            }
        }
    }

    /// A free slot for widget `w`, creating one if its pool is used up.
    fn free_slot(&self, w: &Widget) -> Slot {
        let mut pools = self.overlays.borrow_mut();
        match w {
            Widget::Task { .. } => {
                if let Some(k) = pools.tasks.iter().position(|s| s.wi.is_none()) {
                    return Slot::Task(k);
                }
                let button = gtk::CheckButton::new();
                button.set_can_focus(false);
                button.add_css_class("md-task");
                // ED-23: its state is read with its name; Ctrl+Enter is its
                // key (the text keeps the focus).
                button.update_property(&[gtk::accessible::Property::Label(&gettext("Task"))]);
                button.set_visible(false);
                self.view.add_overlay(&button, 0, 0);
                pools.tasks.push(TaskSlot {
                    button,
                    at: None,
                    placed: false,
                    wi: None,
                });
                Slot::Task(pools.tasks.len() - 1)
            }
            Widget::Image { source, .. } => {
                // The slot already showing this image first, then any free
                // one.
                let same = pools
                    .images
                    .iter()
                    .position(|s| s.wi.is_none() && s.source.as_ref() == Some(source));
                if let Some(k) = same.or_else(|| pools.images.iter().position(|s| s.wi.is_none())) {
                    return Slot::Image(k);
                }
                pools.images.push(self.new_image_slot());
                Slot::Image(pools.images.len() - 1)
            }
            Widget::Table { .. } => {
                if let Some(k) = pools.tables.iter().position(|s| s.wi.is_none()) {
                    return Slot::Table(k);
                }
                let grid = gtk::Grid::new();
                grid.add_css_class("md-table");
                grid.set_overflow(gtk::Overflow::Hidden);
                grid.set_column_homogeneous(false);
                grid.set_visible(false);
                self.view.add_overlay(&grid, 0, 0);
                pools.tables.push(TableSlot {
                    grid,
                    rows: 0,
                    width: 0,
                    at: None,
                    placed: false,
                    wi: None,
                });
                Slot::Table(pools.tables.len() - 1)
            }
        }
    }

    fn new_image_slot(&self) -> ImageSlot {
        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_can_shrink(true);
        // The placeholder's icon says nothing its file name beside it
        // doesn't (ED-23): left out of the accessible tree.
        let icon = gtk::Image::builder()
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        // Labels that shrink to whatever room there is, so a long name never
        // widens the placeholder past its fixed size.
        let title = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .width_chars(0)
            .max_width_chars(1)
            .xalign(0.0)
            .hexpand(true)
            .build();
        let note = gtk::Label::builder()
            .css_classes(["dim-label"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .width_chars(0)
            .max_width_chars(1)
            .xalign(0.0)
            .hexpand(true)
            .build();
        let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
        text.set_valign(gtk::Align::Center);
        text.set_hexpand(true);
        text.append(&title);
        text.append(&note);
        let placeholder = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        placeholder.add_css_class("md-image-placeholder");
        placeholder.set_hexpand(true);
        placeholder.set_vexpand(true);
        placeholder.append(&icon);
        placeholder.append(&text);
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.add_css_class("md-image");
        frame.set_overflow(gtk::Overflow::Hidden);
        frame.append(&picture);
        frame.append(&placeholder);
        frame.set_visible(false);
        self.view.add_overlay(&frame, 0, 0);
        ImageSlot {
            frame,
            picture,
            placeholder,
            icon,
            title,
            note,
            size: (0, 0),
            at: None,
            placed: false,
            wi: None,
            source: None,
            spoken: String::new(),
        }
    }

    /// Put widget `w`'s content into its slot.
    fn fill(&self, w: &Widget, slot: Slot) {
        match (w, slot) {
            (Widget::Task { checked, .. }, Slot::Task(k)) => {
                self.overlays.borrow().tasks[k].button.set_active(*checked);
            }
            (Widget::Table { rows, .. }, Slot::Table(k)) => {
                let mut pools = self.overlays.borrow_mut();
                let s = &mut pools.tables[k];
                let h = hash_rows(rows);
                if s.rows != h {
                    fill_grid(&s.grid, rows);
                    s.rows = h;
                }
            }
            (Widget::Image { source, alt, .. }, Slot::Image(k)) => {
                // Remote sources are never fetched (ED-11), and a path is
                // only ever a filesystem path (`images::resolve`).
                let tex = match self.locate_image(source) {
                    Located::File(f) => Some(self.texture(&f)),
                    Located::Missing => Some(Texture::Failed),
                    Located::Remote => None,
                };
                let name = match source {
                    ImageSource::Path(p) | ImageSource::Embed(p) => {
                        let p = percent_decode(p);
                        p.rsplit('/').next().unwrap_or(&p).to_string()
                    }
                    ImageSource::Remote(url) => url.clone(),
                };
                let remote_note = gettext("Remote images aren’t loaded");
                let (icon, note) = match &tex {
                    Some(Texture::Ready(_)) | Some(Texture::Loading) => ("", ""),
                    Some(Texture::Failed) => ("image-missing-symbolic", ""),
                    None => ("web-browser-symbolic", remote_note.as_str()),
                };
                {
                    let mut pools = self.overlays.borrow_mut();
                    let s = &mut pools.images[k];
                    if s.source.as_ref() != Some(source) {
                        s.source = Some(source.clone());
                    }
                }
                // A shared borrow while GTK runs: its handlers may look too.
                let pools = self.overlays.borrow();
                let s = &pools.images[k];
                match &tex {
                    Some(Texture::Ready(t)) => s.picture.set_paintable(Some(t)),
                    _ => s.picture.set_paintable(None::<&gdk::Paintable>),
                }
                let loaded = matches!(tex, Some(Texture::Ready(_)));
                s.picture.set_visible(loaded);
                s.placeholder.set_visible(!loaded);
                // Every edit re-binds the slots on screen (`unbind_overlays`),
                // so this runs on each keystroke. Only a changed name is
                // set: `gtk_image_set_from_icon_name` clears the image even
                // for the same name, and GTK then looks the icon up again,
                // re-checking the icon theme's folders (PERF-01; measured:
                // about 22 sets a keystroke on long-5000 before this).
                let want = Some(icon).filter(|i| !i.is_empty());
                if s.icon.icon_name().as_deref() != want {
                    s.icon.set_icon_name(want);
                }
                let title = if icon.is_empty() { "" } else { name.as_str() };
                if s.title.label() != title {
                    s.title.set_label(title);
                }
                if s.note.label() != note {
                    s.note.set_label(note);
                }
                s.note.set_visible(!note.is_empty());
                // ED-23: the image's alt text, else its file name, for a
                // screen reader (a placeholder shows the name as text). Set
                // only when it changes: a re-bind runs on each keystroke
                // (PERF-01).
                let spoken = alt.as_deref().unwrap_or(&name);
                if s.spoken != spoken {
                    let picture = s.picture.clone();
                    drop(pools);
                    self.overlays.borrow_mut().images[k].spoken = spoken.to_string();
                    picture.set_alternative_text(Some(spoken));
                    // GTK reads the alternative text as the description;
                    // the name is what is read first.
                    picture.update_property(&[gtk::accessible::Property::Label(spoken)]);
                }
            }
            _ => {}
        }
    }

    /// The texture for `path`: from the cache, or start decoding it on a
    /// worker thread (ED-11: images are decoded off the main thread). When
    /// it's ready, the space of every image showing it is re-reserved and
    /// the overlays near the screen are filled again. One cached before the
    /// vault's files last changed is decoded again, and shows as it was
    /// until then, so the page doesn't jump.
    fn texture(&self, path: &PathBuf) -> Texture {
        let generation = self.images.generation.get();
        let shown = {
            let mut textures = self.images.textures.borrow_mut();
            match textures.get_mut(path) {
                Some(c) if c.generation == generation => return c.texture.clone(),
                Some(c) => {
                    c.generation = generation;
                    c.texture.clone()
                }
                None => {
                    textures.insert(
                        path.clone(),
                        Cached {
                            texture: Texture::Loading,
                            generation,
                        },
                    );
                    Texture::Loading
                }
            }
        };
        let p = path.clone();
        // gdk_texture_new_from_filename is thread-safe (GTK documents it).
        let job = gtk::gio::spawn_blocking(move || gdk::Texture::from_filename(&p).ok());
        let w = self.me.borrow().clone();
        let path = path.clone();
        glib::spawn_future_local(async move {
            let tex = job.await.ok().flatten();
            if let Some(i) = w.upgrade() {
                // The vault's files changed while this decoded: what it read
                // may be stale, and the next use decodes again.
                if i.images.generation.get() != generation {
                    return;
                }
                let texture = tex.map_or(Texture::Failed, Texture::Ready);
                i.images.textures.borrow_mut().insert(
                    path.clone(),
                    Cached {
                        texture,
                        generation,
                    },
                );
                let wis: Vec<usize> = {
                    let st = i.state.borrow();
                    st.model
                        .widgets
                        .iter()
                        .enumerate()
                        .filter(|(_, w)| match w {
                            Widget::Image { source, .. } => {
                                i.locate_image(source) == Located::File(path.clone())
                            }
                            _ => false,
                        })
                        .map(|(wi, _)| wi)
                        .collect()
                };
                for wi in wis {
                    i.refresh_space(wi);
                }
                // The new space changes line heights GTK hasn't measured
                // yet (§6.1 G9): position once it has.
                i.unbind_overlays(false);
                i.schedule_position();
            }
        });
        shown
    }

    /// Show or hide widget `wi`'s overlay to match its element's state.
    pub(super) fn sync_widget(&self, wi: usize) {
        let st = self.state.borrow();
        let Some(w) = st.model.widgets.get(wi) else {
            return;
        };
        let mut pools = self.overlays.borrow_mut();
        let active = st.active.get(w.element()).copied().unwrap_or(false);
        match pools.bound.get(&wi).copied() {
            Some(Slot::Task(k)) => {
                // ED-03: the checkbox becomes the raw `[ ]` while active.
                // ED-06: in raw mode it shows beside the raw marker. Hiding
                // un-places it; the pass that follows places it again.
                let s = &mut pools.tasks[k];
                if !(st.raw || !active) {
                    s.placed = false;
                }
                s.button.set_visible(s.placed);
            }
            Some(Slot::Table(k)) => {
                // ED-12: the grid hides while the raw table shows; ED-06:
                // in raw mode only the raw text shows. Its reserved space
                // goes with it (`rooms`).
                if st.raw || active {
                    let s = &mut pools.tables[k];
                    s.placed = false;
                    s.grid.set_visible(false);
                }
            }
            // Images always show once placed; revealing only shows their
            // source line above them (ED-11), which the `collapse` room tag
            // handles.
            Some(Slot::Image(_)) | None => {}
        }
    }

    /// Re-sync the overlays of the widgets belonging to these elements.
    pub(super) fn sync_widgets_of(&self, elements: &[usize]) {
        let wis: Vec<usize> = {
            let st = self.state.borrow();
            elements
                .iter()
                .filter_map(|e| st.index.widget_of(*e))
                .collect()
        };
        for wi in wis {
            self.sync_widget(wi);
        }
    }

    /// Bind, size and move into place the overlays on (and near) the
    /// visible lines (PERF-02). Called when something may have moved them;
    /// a slot already where it belongs isn't touched.
    pub(super) fn position_overlays(&self) {
        if self.view.width() <= 0 {
            self.overlays.borrow_mut().hide_unplaced();
            return;
        }
        let (top, bottom) = self.first_screen();
        // Queued lines that scrolled into view are styled before they show.
        self.restyle_shown_queue(top, bottom);
        let (top, bottom) = (top - WINDOW_SLACK, bottom + WINDOW_SLACK);
        self.bind_window(top, bottom);
        let margin = self.view.column_margin();
        let column = self.column_width();
        let mut bound: Vec<(usize, Slot)> = self
            .overlays
            .borrow()
            .bound
            .iter()
            .map(|(a, b)| (*a, *b))
            .collect();
        bound.sort_unstable_by_key(|(wi, _)| *wi);

        // First the sizes: a grid measured for the first time at this width,
        // or an image whose size changed, needs its space re-reserved before
        // anything is positioned against it.
        let mut resized = Vec::new();
        // A cache keyed by width grows with every width a window drag passes
        // through: start again past 256, once per pass.
        if self.measured.table_heights.borrow().len() > 256 {
            self.measured.table_heights.borrow_mut().clear();
        }
        {
            let st = self.state.borrow();
            let mut pools = self.overlays.borrow_mut();
            for &(wi, slot) in &bound {
                let Some(w) = st.model.widgets.get(wi) else {
                    continue;
                };
                match (w, slot) {
                    (Widget::Table { element, rows, .. }, Slot::Table(k)) => {
                        if st.raw || st.active.get(*element).copied().unwrap_or(false) {
                            continue;
                        }
                        let column = column - 2 * table_inset(&st.model, *element);
                        let s = &mut pools.tables[k];
                        if s.width != column {
                            s.width = column;
                            s.grid.set_size_request(column, -1);
                        }
                        let key = (hash_rows(rows), column);
                        if !self.measured.table_heights.borrow().contains_key(&key) {
                            // A hidden widget measures as 0: show it first. It
                            // isn't placed, so the pass below positions it
                            // before anything is drawn.
                            s.grid.set_visible(true);
                            let (_, nat, _, _) = s.grid.measure(gtk::Orientation::Vertical, column);
                            self.measured.table_heights.borrow_mut().insert(key, nat);
                        }
                        // Every table with this key gets the measured height,
                        // not only the one measured: the others (bound now or
                        // later) reserved the estimate. `refresh_space`
                        // returns early where the space is right already.
                        resized.push(wi);
                    }
                    (Widget::Image { .. }, Slot::Image(k)) => {
                        let (size, _) = self.image_size(w);
                        let s = &mut pools.images[k];
                        if s.size != size {
                            s.size = size;
                            s.frame.set_size_request(size.0, size.1);
                            resized.push(wi);
                        }
                    }
                    _ => {}
                }
            }
        }
        for wi in resized {
            self.refresh_space(wi);
        }

        let st = self.state.borrow();
        let mut pools = self.overlays.borrow_mut();
        for (wi, slot) in bound {
            let Some(w) = st.model.widgets.get(wi) else {
                continue;
            };
            match (w, slot) {
                (Widget::Task { element, .. }, Slot::Task(k)) => {
                    let active = st.active.get(*element).copied().unwrap_or(false);
                    let s = &mut pools.tasks[k];
                    // Showing its raw marker instead: not placed, so not
                    // shown and not hit-testable.
                    if !(st.raw || !active) {
                        s.placed = false;
                        continue;
                    }
                    let start = st.model.elements[*element].range.start;
                    let rect = self.view.pos_rect(&self.view.iter_at(start));
                    let (_, h, _, _) = s.button.measure(gtk::Orientation::Vertical, -1);
                    let (_, bw, _, _) = s.button.measure(gtk::Orientation::Horizontal, -1);
                    let x = rect.x() - TASK_INDENT + (TASK_INDENT - bw) / 2 - 4;
                    let y = rect.y() + (rect.height() - h) / 2;
                    self.place(&s.button.clone().upcast(), &mut s.at, &mut s.placed, x, y);
                }
                (
                    Widget::Table {
                        element, last_line, ..
                    },
                    Slot::Table(k),
                ) => {
                    if st.raw || st.active.get(*element).copied().unwrap_or(false) {
                        pools.tables[k].placed = false;
                        continue;
                    }
                    let inset = table_inset(&st.model, *element);
                    let reserved = self.reserved_height(&st.model, w).unwrap_or(0);
                    let (y, h) = self
                        .view
                        .line_yrange(&self.view.iter_at(Pos::new(*last_line, 0)));
                    let (x, y) = (margin + inset, y + h - reserved + WIDGET_GAP / 2);
                    let s = &mut pools.tables[k];
                    self.place(&s.grid.clone().upcast(), &mut s.at, &mut s.placed, x, y);
                }
                (Widget::Image { line, element, .. }, Slot::Image(k)) => {
                    let s = &mut pools.images[k];
                    let (y, h) = self
                        .view
                        .line_yrange(&self.view.iter_at(Pos::new(*line, 0)));
                    let room = s.size.1 + WIDGET_GAP;
                    // The room is the line's bottom (below the source while
                    // it shows, board R1, or above a collapsed newline
                    // while hidden), unless the line holds other hidden
                    // text, which forces the room above the source
                    // (§6.1 G11).
                    let (above, below) = self.space_around(&st, *line);
                    let bottom = if Self::shown(&st, *element) && below == 0 {
                        y + above
                    } else {
                        y + h
                    };
                    let (x, y) = (margin, bottom - room + WIDGET_GAP / 2);
                    self.place(&s.frame.clone().upcast(), &mut s.at, &mut s.placed, x, y);
                }
                _ => {}
            }
        }
        pools.hide_unplaced();
        drop(pools);
        self.place_front_warning(&st);
    }

    /// PROP-06: the warning sits after the opening `---` of front matter
    /// that isn't valid, in normal and raw mode alike. It is an overlay, so
    /// the text (and the file) has nothing added to it.
    fn place_front_warning(&self, st: &super::State) {
        let icon = &self.front_ui.warning;
        let invalid = matches!(
            st.front.parsed.as_deref(),
            Some(burrow_core::frontmatter::Parsed::Invalid { .. })
        );
        if !(invalid && st.front.range.is_some()) {
            icon.set_visible(false);
            return;
        }
        let rect = self
            .view
            .pos_rect(&self.view.iter_at(Pos::new(0, i32::MAX)));
        let x = rect.x() + FRONT_WARNING_GAP;
        let y = rect.y() + (rect.height() - FRONT_WARNING_SIZE) / 2;
        // Moving an overlay queues an allocation: only when it moved
        // (PERF-02), as `place` does.
        if self.front_ui.warning_at.replace(Some((x, y))) != Some((x, y)) {
            self.view.move_overlay(icon, x, y);
        }
        icon.set_visible(true);
    }

    /// Move an overlay to (x, y) unless it's there already, and show it.
    fn place(
        &self,
        w: &gtk::Widget,
        at: &mut Option<(i32, i32)>,
        placed: &mut bool,
        x: i32,
        y: i32,
    ) {
        if *at != Some((x, y)) {
            self.view.move_overlay(w, x, y);
            self.moved.set(self.moved.get() + 1);
            *at = Some((x, y));
        }
        if !*placed {
            self.moved.set(self.moved.get() + 1);
            *placed = true;
        }
        w.set_visible(true);
    }

    /// After the column width changed: images and tables re-size, so their
    /// reserved space changes too (and, at the first allocation, gets its
    /// first real column width).
    pub(super) fn column_changed(&self) {
        let n = self.state.borrow().model.widgets.len();
        for wi in 0..n {
            self.refresh_space(wi);
        }
    }

    /// The model widget whose visible overlay covers (x, y), in the view's
    /// widget coordinates (§6.1 G5).
    pub(super) fn overlay_at(&self, x: f64, y: f64) -> Option<usize> {
        let pools = self.overlays.borrow();
        let point = graphene::Point::new(x as f32, y as f32);
        let mut hits: Vec<usize> = pools
            .bound
            .iter()
            .filter(|(_, slot)| {
                let w = pools.widget(**slot);
                pools.placed(**slot)
                    && w.is_visible()
                    && w.compute_bounds(&self.view)
                        .is_some_and(|b| b.contains_point(&point))
            })
            .map(|(wi, _)| *wi)
            .collect();
        hits.sort_unstable();
        hits.first().copied()
    }

    /// A pointer press at (x, y): activate the overlay there, if any.
    /// Returns true if one was hit (the press is then claimed).
    pub(super) fn click_overlay(&self, x: f64, y: f64) -> bool {
        // Hit-testing reads the model, which is stale until the HIGH_IDLE
        // re-parse. Re-parsing after an edit also re-positions the
        // overlays; after a full one they hide until GTK has measured the
        // lines (§6.1 G9), and the click hits nothing.
        self.reparse_if_stale();
        let Some(wi) = self.overlay_at(x, y) else {
            return false;
        };
        self.activate_widget(wi);
        true
    }

    /// What a click on widget `wi` does: a checkbox toggles; an image puts
    /// the cursor on its line; a table puts it on its first row, which shows
    /// the raw table (ED-12).
    pub(super) fn activate_widget(&self, wi: usize) {
        let target = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Task { .. }) => None,
            Some(Widget::Image { line, .. }) => Some(Pos::new(*line, i32::MAX)),
            Some(Widget::Table { first_line, .. }) => Some(Pos::new(*first_line, 0)),
            None => return,
        };
        match target {
            None => self.toggle_task(wi),
            // ED-11: clicking an image puts the cursor on its line, which
            // shows its source.
            Some(p) => {
                self.buffer.place_cursor(&self.iter(p));
                self.view.grab_focus();
            }
        }
    }

    /// ED-19: toggle `[ ]`/`[x]` in the source: exactly one character, as
    /// one undo step.
    pub(super) fn toggle_task(&self, wi: usize) {
        let (symbol, checked) = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Task {
                symbol, checked, ..
            }) => (*symbol, *checked),
            _ => return,
        };
        let mut a = self.iter(symbol);
        // Only ever replace a checkbox symbol: a stale model's position
        // could hold any character (FILE-03).
        if !matches!(a.char(), ' ' | 'x' | 'X') {
            return;
        }
        let mut b = a;
        b.forward_char();
        // The replace would push a caret sitting right before the symbol
        // past the new character: put the selection back where it was.
        let (insert, bound) = (
            self.buffer.iter_at_mark(&self.buffer.get_insert()).offset(),
            self.buffer
                .iter_at_mark(&self.buffer.selection_bound())
                .offset(),
        );
        self.buffer.begin_user_action();
        self.buffer.delete(&mut a, &mut b);
        self.buffer.insert(&mut a, if checked { " " } else { "x" });
        let at = |o: i32| self.buffer.iter_at_offset(o);
        if (
            self.buffer.iter_at_mark(&self.buffer.get_insert()).offset(),
            self.buffer
                .iter_at_mark(&self.buffer.selection_bound())
                .offset(),
        ) != (insert, bound)
        {
            self.buffer.select_range(&at(insert), &at(bound));
        }
        self.buffer.end_user_action();
    }

    /// ED-23: Ctrl+Enter toggles the task on the cursor's line. Returns
    /// false when the line has no task.
    pub(super) fn toggle_task_at_cursor(&self) -> bool {
        // The key may arrive before the HIGH_IDLE re-parse of an edit.
        self.reparse_if_stale();
        let line = {
            let b = &self.buffer;
            b.iter_at_mark(&b.get_insert()).line()
        };
        let wi = self
            .state
            .borrow()
            .model
            .widgets
            .iter()
            .position(|w| matches!(w, Widget::Task { line: l, .. } if *l == line));
        match wi {
            Some(wi) => {
                self.toggle_task(wi);
                true
            }
            None => false,
        }
    }
}

/// Space between the opening `---` and the PROP-06 warning, in px.
const FRONT_WARNING_GAP: i32 = 8;
/// The PROP-06 warning's size, in px: fixed, so it is placed without being
/// measured (a hidden widget measures 0).
const FRONT_WARNING_SIZE: i32 = 16;

/// The PROP-06 warning shown after the opening line of front matter that
/// isn't valid: why it shows as text, as a tooltip and to a screen reader.
pub(super) fn front_matter_warning() -> gtk::Image {
    let message = gettext("This front matter isn’t valid YAML, so it is shown as text.");
    let label = gettext("Warning");
    relm4::view! {
        icon = gtk::Image {
            set_icon_name: Some("dialog-warning-symbolic"),
            set_pixel_size: FRONT_WARNING_SIZE,
            set_visible: false,
            add_css_class: "warning",
            add_css_class: "front-matter-warning",
            set_tooltip_text: Some(&message),
            update_property: &[
                gtk::accessible::Property::Label(&label),
                gtk::accessible::Property::Description(&message),
            ],
        }
    }
    icon
}

/// Rebuild a grid's labels: a header row, then the body rows (ED-12). Cell
/// Markdown shows as raw text (rendered cells are v2).
fn fill_grid(grid: &gtk::Grid, rows: &[Vec<String>]) {
    while let Some(c) = grid.first_child() {
        grid.remove(&c);
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let l = gtk::Label::new(Some(cell));
            l.set_xalign(0.0);
            l.set_hexpand(true);
            l.set_wrap(true);
            l.add_css_class(if r == 0 { "head" } else { "cell" });
            grid.attach(&l, c as i32, r as i32, 1, 1);
        }
    }
}

#[cfg(feature = "dev")]
impl Inner {
    /// Forget where every overlay was put, so the next pass places them all
    /// again (the bench's worst case for PERF-02).
    pub(super) fn invalidate_positions(&self) {
        let mut pools = self.overlays.borrow_mut();
        for t in &mut pools.tasks {
            t.at = None;
            t.placed = false;
        }
        for t in &mut pools.tables {
            t.at = None;
            t.placed = false;
        }
        for t in &mut pools.images {
            t.at = None;
            t.placed = false;
        }
    }

    /// The model widget index of the `n`th task.
    pub(super) fn nth_task(&self, n: usize) -> Option<usize> {
        self.state
            .borrow()
            .model
            .widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| matches!(w, Widget::Task { .. }))
            .nth(n)
            .map(|(i, _)| i)
    }

    /// How many overlays are showing.
    pub(super) fn visible_overlays(&self) -> usize {
        let pools = self.overlays.borrow();
        pools.tasks.iter().filter(|t| t.button.is_visible()).count()
            + pools.images.iter().filter(|t| t.frame.is_visible()).count()
            + pools.tables.iter().filter(|t| t.grid.is_visible()).count()
    }

    /// Each showing slot's placed widget (None if it isn't
    /// placed) and where it was put.
    pub(super) fn overlay_spots(&self) -> Vec<OverlaySpot> {
        let pools = self.overlays.borrow();
        let tasks = pools
            .tasks
            .iter()
            .map(|s| (s.button.is_visible(), s.placed, s.wi, s.at));
        let images = pools
            .images
            .iter()
            .map(|s| (s.frame.is_visible(), s.placed, s.wi, s.at));
        let tables = pools
            .tables
            .iter()
            .map(|s| (s.grid.is_visible(), s.placed, s.wi, s.at));
        tasks
            .chain(images)
            .chain(tables)
            .filter(|(visible, ..)| *visible)
            .map(|(_, placed, wi, at)| (wi.filter(|_| placed), at))
            .collect()
    }

    /// The bound image slots, in model order.
    fn bound_images(&self) -> Vec<(usize, usize)> {
        let pools = self.overlays.borrow();
        let mut v: Vec<(usize, usize)> = pools
            .bound
            .iter()
            .filter_map(|(wi, s)| match s {
                Slot::Image(k) => Some((*wi, *k)),
                _ => None,
            })
            .collect();
        v.sort_unstable();
        v
    }

    /// Each bound image frame's real allocated size, in model
    /// order.
    pub(super) fn image_allocations(&self) -> Vec<(i32, i32)> {
        let pools = self.overlays.borrow();
        self.bound_images()
            .into_iter()
            .map(|(_, k)| {
                let f = &pools.images[k].frame;
                (f.width(), f.height())
            })
            .collect()
    }

    /// Is each bound image's frame inside its line's reserved
    /// space? (the frame's bottom is at or above the bottom of the line's
    /// rows).
    pub(super) fn image_fits(&self) -> Vec<bool> {
        let pools = self.overlays.borrow();
        let st = self.state.borrow();
        self.bound_images()
            .into_iter()
            .filter_map(|(wi, k)| {
                let Widget::Image { line, .. } = st.model.widgets.get(wi)? else {
                    return None;
                };
                let f = &pools.images[k].frame;
                let (y, h) = self
                    .view
                    .line_yrange(&self.view.iter_at(Pos::new(*line, 0)));
                let b = f.compute_bounds(&self.view)?;
                let (_, wy) =
                    self.view
                        .buffer_to_window_coords(gtk::TextWindowType::Widget, 0, y + h);
                Some(f.is_visible() && b.y() + b.height() <= wy as f32 + 1.0)
            })
            .collect()
    }

    /// The image slots' placeholder icons (the bench counts
    /// their `icon-name` changes during keystrokes).
    pub(super) fn image_slot_icons(&self) -> Vec<gtk::Image> {
        self.overlays
            .borrow()
            .images
            .iter()
            .map(|s| s.icon.clone())
            .collect()
    }

    /// Every image widget's display size and
    /// whether a picture (not a placeholder) shows, in model order, bound
    /// or not.
    pub(super) fn image_states(&self) -> Vec<ImageState> {
        let st = self.state.borrow();
        st.model
            .widgets
            .iter()
            .filter(|w| matches!(w, Widget::Image { .. }))
            .map(|w| self.image_size(w))
            .collect()
    }

    /// The centre of widget `wi`'s overlay, if it's showing.
    pub(super) fn overlay_centre(&self, wi: usize) -> Option<(f64, f64)> {
        let pools = self.overlays.borrow();
        let slot = pools.bound.get(&wi).copied()?;
        let w = pools.widget(slot);
        if !pools.placed(slot) || !w.is_visible() {
            return None;
        }
        let b = w.compute_bounds(&self.view)?;
        Some((
            (b.x() + b.width() / 2.0) as f64,
            (b.y() + b.height() / 2.0) as f64,
        ))
    }
}
