//! Widgets floated over the text: task checkboxes, images and table grids.
//!
//! - GTK can't remove a text view's overlay children (§6.1 G4), so each
//!   kind of widget comes from a pool and is reused; spare ones are hidden.
//!   Each image slot owns its space-reserving tag, reused with it, so the
//!   tag table never grows (G4).
//! - Overlay children never get clicks (§6.1 G5). A capture-phase click
//!   gesture on the view hit-tests them and acts for them, so they're
//!   display widgets only.
//! - Only overlays on visible lines are positioned, and only when something
//!   may have moved them (PERF-02).

use super::Inner;
use super::images;
use super::tags::TASK_INDENT;
use super::view::BLOCK_INSET;
use burrow_core::markdown::{ElementKind, ImageSource, Pos, SizeHint, Widget};
use relm4::gtk::{self, gdk, glib, graphene, prelude::*};
use std::path::PathBuf;

/// Lines beyond the visible ones that are positioned too, so widgets are
/// already in place when they scroll in.
const POSITION_SLACK: i32 = 40;
/// Space between an image and the text below it.
const IMAGE_GAP: i32 = 12;

pub(super) struct TaskSlot {
    button: gtk::CheckButton,
    /// Last position given to `move_overlay`, to skip no-op moves.
    at: Option<(i32, i32)>,
    /// Positioned for its current binding. Only a placed slot is shown or
    /// hit-tested: an unplaced one sits at (0, 0) or at its old task's spot.
    placed: bool,
}

pub(super) struct ImageSlot {
    frame: gtk::Box,
    picture: gtk::Picture,
    placeholder: gtk::Box,
    icon: gtk::Image,
    title: gtk::Label,
    note: gtk::Label,
    /// Reserves the image's height below its line (§6.1 G7).
    space: gtk::TextTag,
    /// `space` is applied to a line.
    reserved: bool,
    size: (i32, i32),
    /// Missing, failed or remote: always the 240 x 60 placeholder (ED-11),
    /// whatever the size hint. The hint only sizes a still-loading image.
    fixed: bool,
    at: Option<(i32, i32)>,
    /// Positioned for its current binding (see `TaskSlot::placed`).
    placed: bool,
}

pub(super) struct TableSlot {
    grid: gtk::Grid,
    /// The rows the grid shows now, to skip rebuilding unchanged grids.
    rows: Vec<Vec<String>>,
    /// Reserves the grid's height below the table's last line (§6.1 G7).
    space: gtk::TextTag,
    /// `space` is applied to a line.
    reserved: bool,
    height: i32,
    width: i32,
    at: Option<(i32, i32)>,
    /// Positioned for its current binding (see `TaskSlot::placed`).
    placed: bool,
}

/// A decoded image, or why there isn't one.
#[derive(Clone)]
pub(super) enum Texture {
    Loading,
    Ready(gdk::Texture),
    Failed,
}

/// The pools, and which slot each model widget is bound to.
#[derive(Default)]
pub(super) struct Pools {
    tasks: Vec<TaskSlot>,
    images: Vec<ImageSlot>,
    tables: Vec<TableSlot>,
    /// One entry per `model.widgets` entry.
    bound: Vec<Option<Slot>>,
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
}

impl Inner {
    /// Bind every model widget to a pooled overlay, after a re-parse.
    pub(super) fn rebind_overlays(&self) {
        let widgets = self.state.borrow().model.widgets.clone();
        let mut pools = std::mem::take(&mut *self.overlays.borrow_mut());
        pools.bound.clear();
        let (mut tasks, mut imgs, mut grids) = (0, 0, 0);
        for w in &widgets {
            let slot = match w {
                Widget::Task { checked, .. } => {
                    if tasks == pools.tasks.len() {
                        let button = gtk::CheckButton::new();
                        button.set_can_focus(false);
                        button.add_css_class("md-task");
                        self.view.add_overlay(&button, 0, 0);
                        pools.tasks.push(TaskSlot {
                            button,
                            at: None,
                            placed: false,
                        });
                    }
                    pools.tasks[tasks].placed = false;
                    pools.tasks[tasks].button.set_active(*checked);
                    tasks += 1;
                    Some(Slot::Task(tasks - 1))
                }
                Widget::Image {
                    line, source, size, ..
                } => {
                    if imgs == pools.images.len() {
                        pools.images.push(self.new_image_slot());
                    }
                    let slot = &mut pools.images[imgs];
                    slot.placed = false;
                    slot.frame.set_visible(false);
                    self.fill_image(slot, *line, source, *size);
                    imgs += 1;
                    Some(Slot::Image(imgs - 1))
                }
                Widget::Table { rows, .. } => {
                    if grids == pools.tables.len() {
                        pools.tables.push(self.new_table_slot());
                    }
                    let slot = &mut pools.tables[grids];
                    slot.placed = false;
                    slot.grid.set_visible(false);
                    if &slot.rows != rows {
                        fill_grid(&slot.grid, rows);
                        slot.rows = rows.clone();
                        slot.height = 0;
                    }
                    grids += 1;
                    Some(Slot::Table(grids - 1))
                }
            };
            pools.bound.push(slot);
        }
        for spare in &mut pools.tasks[tasks..] {
            spare.placed = false;
            spare.button.set_visible(false);
        }
        for spare in &mut pools.images[imgs..] {
            spare.placed = false;
            spare.frame.set_visible(false);
            self.unreserve(&spare.space, &mut spare.reserved);
        }
        for spare in &mut pools.tables[grids..] {
            spare.placed = false;
            spare.grid.set_visible(false);
            self.unreserve(&spare.space, &mut spare.reserved);
        }
        *self.overlays.borrow_mut() = pools;
        for wi in 0..widgets.len() {
            self.sync_widget(wi);
        }
        // Place the ones in range now, so they don't wait (hidden) for idle.
        self.position_overlays();
    }

    fn new_table_slot(&self) -> TableSlot {
        let grid = gtk::Grid::new();
        grid.add_css_class("md-table");
        grid.set_overflow(gtk::Overflow::Hidden);
        grid.set_column_homogeneous(false);
        grid.set_visible(false);
        self.view.add_overlay(&grid, 0, 0);
        let space = gtk::TextTag::new(None);
        self.buffer.tag_table().add(&space);
        TableSlot {
            grid,
            rows: Vec::new(),
            space,
            reserved: false,
            height: 0,
            width: 0,
            at: None,
            placed: false,
        }
    }

    fn new_image_slot(&self) -> ImageSlot {
        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_can_shrink(true);
        let icon = gtk::Image::new();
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
        let space = gtk::TextTag::new(None);
        self.buffer.tag_table().add(&space);
        ImageSlot {
            frame,
            picture,
            placeholder,
            icon,
            title,
            note,
            space,
            reserved: false,
            size: (0, 0),
            fixed: false,
            at: None,
            placed: false,
        }
    }

    /// The texture for `path`: from the cache, or start decoding it on a
    /// worker thread (ED-11: images are decoded off the main thread).
    fn texture(&self, path: &PathBuf) -> Texture {
        if let Some(t) = self.textures.borrow().get(path) {
            return t.clone();
        }
        self.textures
            .borrow_mut()
            .insert(path.clone(), Texture::Loading);
        let p = path.clone();
        // gdk_texture_new_from_filename is thread-safe (GTK documents it).
        let job = gtk::gio::spawn_blocking(move || gdk::Texture::from_filename(&p).ok());
        let w = self.me.borrow().clone();
        let path = path.clone();
        glib::spawn_future_local(async move {
            let tex = job.await.ok().flatten();
            if let Some(i) = w.upgrade() {
                let t = tex.map_or(Texture::Failed, Texture::Ready);
                i.textures.borrow_mut().insert(path, t);
                i.rebind_overlays();
                i.schedule_position();
            }
        });
        Texture::Loading
    }

    /// Show `source` in an image slot: the picture, or a placeholder. The
    /// frame itself is shown by the positioning pass.
    fn fill_image(
        &self,
        slot: &mut ImageSlot,
        line: i32,
        source: &ImageSource,
        hint: Option<SizeHint>,
    ) {
        // Remote sources are never fetched (ED-11), and a path is only ever
        // a filesystem path (`images::resolve`).
        let file = images::resolve(self.base_dir.as_path(), source);
        let tex = file.as_ref().map(|f| self.texture(f));
        let name = match source {
            ImageSource::Path(p) | ImageSource::Embed(p) => {
                let p = images::percent_decode(p);
                p.rsplit('/').next().unwrap_or(&p).to_string()
            }
            ImageSource::Remote(url) => url.clone(),
        };
        let natural = match &tex {
            Some(Texture::Ready(t)) => {
                slot.picture.set_paintable(Some(t));
                Some((t.width(), t.height()))
            }
            _ => {
                slot.picture.set_paintable(None::<&gdk::Paintable>);
                None
            }
        };
        let (icon, note) = match &tex {
            Some(Texture::Ready(_)) | Some(Texture::Loading) => ("", ""),
            Some(Texture::Failed) => ("image-missing-symbolic", ""),
            None => ("web-browser-symbolic", "Remote images aren't loaded"),
        };
        let loaded = matches!(tex, Some(Texture::Ready(_)));
        slot.picture.set_visible(loaded);
        slot.placeholder.set_visible(!loaded);
        slot.icon
            .set_icon_name(Some(icon).filter(|i| !i.is_empty()));
        slot.title
            .set_label(if icon.is_empty() { "" } else { &name });
        slot.note.set_label(note);
        slot.note.set_visible(!note.is_empty());
        slot.fixed = !matches!(tex, Some(Texture::Ready(_)) | Some(Texture::Loading));
        // Before the first allocation the column isn't known: don't cap by
        // it. The positioning pass corrects the size once the width is known.
        let size = if slot.fixed {
            images::PLACEHOLDER
        } else {
            images::display_size(natural, hint, self.column_width())
        };
        self.size_image(slot, line, size);
    }

    /// The text column's width, or effectively unlimited before the view has
    /// been allocated (a width of 0 would give a negative column).
    fn column_width(&self) -> i32 {
        let w = self.view.width();
        if w <= 0 {
            i32::MAX
        } else {
            (w - 2 * self.view.column_margin()).max(1)
        }
    }

    /// Give an image slot its size, and reserve that height under `line`.
    fn size_image(&self, slot: &mut ImageSlot, line: i32, (w, h): (i32, i32)) {
        if slot.size != (w, h) {
            slot.size = (w, h);
            slot.frame.set_size_request(w, h);
            slot.space.set_pixels_below_lines(h + IMAGE_GAP);
        }
        self.reserve(&slot.space, &mut slot.reserved, Some(line));
    }

    /// Apply a slot's space tag to `line` (or nowhere, for None), moving it
    /// from wherever it was. A no-op when it's already exactly there (text
    /// typed into the line extends the tag, so check both ends).
    fn reserve(&self, space: &gtk::TextTag, reserved: &mut bool, line: Option<i32>) {
        let Some(line) = line else {
            self.unreserve(space, reserved);
            return;
        };
        let (a, b) = (
            self.iter(Pos::new(line, 0)),
            self.iter(Pos::new(line + 1, 0)),
        );
        if *reserved && a.starts_tag(Some(space)) && b.ends_tag(Some(space)) {
            return;
        }
        self.unreserve(space, reserved);
        self.buffer.apply_tag(space, &a, &b);
        *reserved = true;
    }

    /// Take a space tag off the text. It's applied to one run, so find that
    /// by its toggles.
    fn unreserve(&self, space: &gtk::TextTag, reserved: &mut bool) {
        if !std::mem::take(reserved) {
            return;
        }
        let mut a = self.buffer.start_iter();
        if !a.starts_tag(Some(space)) && !a.forward_to_tag_toggle(Some(space)) {
            return;
        }
        let mut b = a;
        if !b.forward_to_tag_toggle(Some(space)) {
            b = self.buffer.end_iter();
        }
        self.buffer.remove_tag(space, &a, &b);
    }

    /// Show or hide widget `wi`'s overlay to match its element's state.
    pub(super) fn sync_widget(&self, wi: usize) {
        let st = self.state.borrow();
        let Some(w) = st.model.widgets.get(wi) else {
            return;
        };
        let pools = self.overlays.borrow();
        let el = w.element();
        match pools.bound.get(wi).copied().flatten() {
            Some(Slot::Task(k)) => {
                // ED-03: the checkbox becomes the raw `[ ]` while active.
                // ED-06: in raw mode it shows beside the raw marker.
                let active = st.active.get(el).copied().unwrap_or(false);
                pools.tasks[k]
                    .button
                    .set_visible(pools.tasks[k].placed && (st.raw || !active));
            }
            // Images always show once placed; revealing only shows their
            // source line above them (ED-11), which the `collapse` room tag
            // handles.
            Some(Slot::Table(k)) => {
                // ED-12: the grid hides while the raw table shows; ED-06:
                // in raw mode only the raw text shows.
                let active = st.active.get(el).copied().unwrap_or(false);
                let shown = !(st.raw || active);
                let Widget::Table { last_line, .. } = w else {
                    return;
                };
                let (space, mut reserved) =
                    (pools.tables[k].space.clone(), pools.tables[k].reserved);
                drop(pools);
                self.reserve(&space, &mut reserved, shown.then_some(*last_line));
                let mut pools = self.overlays.borrow_mut();
                let slot = &mut pools.tables[k];
                slot.reserved = reserved;
                if !shown {
                    slot.placed = false;
                    slot.grid.set_visible(false);
                }
            }
            Some(Slot::Image(_)) | None => {}
        }
    }

    /// Re-sync the overlays of the widgets belonging to these elements.
    pub(super) fn sync_widgets_of(&self, elements: &[usize]) {
        let wis: Vec<usize> = {
            let st = self.state.borrow();
            st.model
                .widgets
                .iter()
                .enumerate()
                .filter(|(_, w)| elements.contains(&w.element()))
                .map(|(i, _)| i)
                .collect()
        };
        for wi in wis {
            self.sync_widget(wi);
        }
    }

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

    /// Move the overlays on (and near) the visible lines into place.
    pub(super) fn position_overlays(&self) {
        if self.view.width() <= 0 {
            return;
        }
        let (top, bottom) = self.view.visible_lines();
        let (top, bottom) = (top - POSITION_SLACK, bottom + POSITION_SLACK);
        let margin = self.view.column_margin();
        let column = self.view.width() - 2 * margin;
        let st = self.state.borrow();
        let mut pools = self.overlays.borrow_mut();
        for (wi, w) in st.model.widgets.iter().enumerate() {
            let Some(slot) = pools.bound.get(wi).copied().flatten() else {
                continue;
            };
            if let (Widget::Task { line, element, .. }, Slot::Task(k)) = (w, slot) {
                let active = st.active.get(*element).copied().unwrap_or(false);
                let slot = &mut pools.tasks[k];
                // Out of range, or showing its raw marker instead: not
                // placed, so not shown and not hit-testable. It's placed
                // again by the pass that follows the change.
                if *line < top || *line > bottom || !(st.raw || !active) {
                    slot.placed = false;
                    slot.button.set_visible(false);
                    continue;
                }
                slot.button.set_visible(true);
                let start = st.model.elements[*element].range.start;
                let rect = self.view.pos_rect(&self.view.iter_at(start));
                let (_, h, _, _) = slot.button.measure(gtk::Orientation::Vertical, -1);
                let (_, bw, _, _) = slot.button.measure(gtk::Orientation::Horizontal, -1);
                let x = rect.x() - TASK_INDENT + (TASK_INDENT - bw) / 2 - 4;
                let y = rect.y() + (rect.height() - h) / 2;
                if slot.at != Some((x, y)) {
                    self.view.move_overlay(&slot.button, x, y);
                    self.moved.set(self.moved.get() + 1);
                    slot.at = Some((x, y));
                }
                if !slot.placed {
                    self.moved.set(self.moved.get() + 1);
                }
                slot.placed = true;
            }
            if let (
                Widget::Table {
                    element, last_line, ..
                },
                Slot::Table(k),
            ) = (w, slot)
            {
                let shown = !(st.raw || st.active.get(*element).copied().unwrap_or(false));
                // Inside a quote or callout the grid sits within the box's
                // padding, like the text does.
                let boxed = {
                    let mut p = st.model.elements[*element].parent;
                    let mut found = false;
                    while let Some(j) = p {
                        let e = &st.model.elements[j];
                        found |= matches!(e.kind, ElementKind::Quote | ElementKind::Callout);
                        p = e.parent;
                    }
                    found
                };
                let inset = if boxed { BLOCK_INSET } else { 0 };
                let column = column - 2 * inset;
                let slot = &mut pools.tables[k];
                if *last_line < top || *last_line > bottom || !shown {
                    slot.placed = false;
                    slot.grid.set_visible(false);
                    continue;
                }
                if slot.width != column {
                    slot.width = column;
                    slot.grid.set_size_request(column, -1);
                    slot.height = 0;
                }
                if slot.height == 0 {
                    let (_, nat, _, _) = slot.grid.measure(gtk::Orientation::Vertical, column);
                    slot.height = nat;
                    slot.space.set_pixels_below_lines(nat + IMAGE_GAP);
                }
                let (y, h) = self
                    .view
                    .line_yrange(&self.view.iter_at(Pos::new(*last_line, 0)));
                let x = margin + inset;
                let y = y + h - (slot.height + IMAGE_GAP) + IMAGE_GAP / 2;
                if slot.at != Some((x, y)) {
                    self.view.move_overlay(&slot.grid, x, y);
                    self.moved.set(self.moved.get() + 1);
                    slot.at = Some((x, y));
                }
                slot.grid.set_visible(true);
                if !slot.placed {
                    self.moved.set(self.moved.get() + 1);
                }
                slot.placed = true;
            }
            if let (Widget::Image { line, size, .. }, Slot::Image(k)) = (w, slot) {
                let slot = &mut pools.images[k];
                if *line < top || *line > bottom {
                    slot.placed = false;
                    slot.frame.set_visible(false);
                    continue;
                }
                // The column may have changed width since binding.
                let natural = slot
                    .picture
                    .paintable()
                    .map(|p| (p.intrinsic_width(), p.intrinsic_height()));
                let want = if slot.fixed {
                    images::PLACEHOLDER
                } else {
                    images::display_size(natural, *size, column)
                };
                self.size_image(slot, *line, want);
                let (y, h) = self
                    .view
                    .line_yrange(&self.view.iter_at(Pos::new(*line, 0)));
                let x = margin;
                let y = y + h - (slot.size.1 + IMAGE_GAP) + IMAGE_GAP / 2;
                if slot.at != Some((x, y)) {
                    self.view.move_overlay(&slot.frame, x, y);
                    self.moved.set(self.moved.get() + 1);
                    slot.at = Some((x, y));
                }
                slot.frame.set_visible(true);
                if !slot.placed {
                    self.moved.set(self.moved.get() + 1);
                }
                slot.placed = true;
            }
        }
    }

    /// The model widget whose visible overlay covers (x, y), in the view's
    /// widget coordinates (§6.1 G5).
    pub(super) fn overlay_at(&self, x: f64, y: f64) -> Option<usize> {
        let pools = self.overlays.borrow();
        let point = graphene::Point::new(x as f32, y as f32);
        pools.bound.iter().position(|slot| {
            let Some(slot) = slot else { return false };
            let w = pools.widget(*slot);
            pools.placed(*slot)
                && w.is_visible()
                && w.compute_bounds(&self.view)
                    .is_some_and(|b| b.contains_point(&point))
        })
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

    /// For tests: the model widget index of the `n`th task.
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

    /// For tests: how many overlays are showing.
    pub(super) fn visible_overlays(&self) -> usize {
        let pools = self.overlays.borrow();
        pools.tasks.iter().filter(|t| t.button.is_visible()).count()
            + pools.images.iter().filter(|t| t.frame.is_visible()).count()
            + pools.tables.iter().filter(|t| t.grid.is_visible()).count()
    }

    /// For tests: each image frame's real allocated size, in model order.
    pub(super) fn image_allocations(&self) -> Vec<(i32, i32)> {
        let pools = self.overlays.borrow();
        pools
            .bound
            .iter()
            .filter_map(|s| match s {
                Some(Slot::Image(k)) => {
                    let f = &pools.images[*k].frame;
                    Some((f.width(), f.height()))
                }
                _ => None,
            })
            .collect()
    }

    /// For tests: is each image's frame inside its line's reserved space?
    /// (the frame's bottom is at or above the bottom of the line's rows).
    pub(super) fn image_fits(&self) -> Vec<bool> {
        let pools = self.overlays.borrow();
        let st = self.state.borrow();
        st.model
            .widgets
            .iter()
            .zip(&pools.bound)
            .filter_map(|(w, s)| match (w, s) {
                (Widget::Image { line, .. }, Some(Slot::Image(k))) => {
                    let f = &pools.images[*k].frame;
                    let (y, h) = self
                        .view
                        .line_yrange(&self.view.iter_at(Pos::new(*line, 0)));
                    let b = f.compute_bounds(&self.view)?;
                    let (_, wy) =
                        self.view
                            .buffer_to_window_coords(gtk::TextWindowType::Widget, 0, y + h);
                    Some(f.is_visible() && b.y() + b.height() <= wy as f32 + 1.0)
                }
                _ => None,
            })
            .collect()
    }

    /// For tests and the bench: the size and whether a picture is showing,
    /// for each image widget in model order.
    pub(super) fn image_states(&self) -> Vec<((i32, i32), bool)> {
        let pools = self.overlays.borrow();
        pools
            .bound
            .iter()
            .filter_map(|s| match s {
                Some(Slot::Image(k)) => {
                    let s = &pools.images[*k];
                    Some((s.size, s.picture.is_visible()))
                }
                _ => None,
            })
            .collect()
    }

    /// For tests: the centre of widget `wi`'s overlay, if it's showing.
    pub(super) fn overlay_centre(&self, wi: usize) -> Option<(f64, f64)> {
        let pools = self.overlays.borrow();
        let slot = pools.bound.get(wi).copied().flatten()?;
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
