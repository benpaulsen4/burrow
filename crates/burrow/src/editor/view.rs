//! `LiveView`: the GtkSourceView subclass the editor draws into (spec ED-01).
//!
//! - Positions convert through [`LiveView::iter_at`], which clamps, because
//!   GTK aborts on a byte index past the end of a line (§6.1 G3).
//! - Screen positions come from `cursor_locations` (§6.1 G1), never from
//!   `iter_location` or `iter_at_location` (G2).
//! - Rounded backgrounds, bullets, rules and code-language labels are drawn
//!   in `snapshot_layer`, which never chains up to GtkSourceView's (G2).
//! - The text column is centred, with a maximum width (ED-09).

use super::palette::Palette;
use burrow_core::markdown::{BlockKind, CalloutKind, Deco, PillKind, Pos, Range};
use relm4::gtk::{self, gdk, glib, graphene, gsk, pango, prelude::*, subclass::prelude::*};
use sourceview5::subclass::prelude::*;
use std::cell::{Cell, RefCell};

/// Horizontal padding inside quote, callout and code boxes (ED-08: 16 px).
pub const BLOCK_INSET: i32 = 16;
/// Corner radius of boxes (ED-08: 10 px).
pub const RADIUS: f32 = 10.0;
/// Below this width the minimum margin is the narrow one (ED-09).
pub const NARROW_WIDTH: i32 = 600;

/// The Line Width preference (spec ED-09, §12).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineWidth {
    Narrow,
    #[default]
    Medium,
    Wide,
    Full,
}

impl LineWidth {
    pub fn max(self) -> Option<i32> {
        match self {
            Self::Narrow => Some(640),
            Self::Medium => Some(760),
            Self::Wide => Some(960),
            Self::Full => None,
        }
    }
}

/// The margin on each side at narrow sizes (ED-09).
const NARROW_MARGIN: i32 = 18;

/// The left and right margin for a view `width` wide: the text column is
/// centred and at most `line_width` wide, with at least 18 px of margin at
/// narrow sizes and 56 px on the desktop (ED-09).
pub fn column_margin(width: i32, line_width: LineWidth) -> i32 {
    let min = if width < NARROW_WIDTH {
        NARROW_MARGIN
    } else {
        56
    };
    match line_width.max() {
        Some(max) => ((width - max) / 2).max(min),
        None => min,
    }
}

/// `col` (a byte offset) clamped to `0..=line.len()` and snapped down to a
/// UTF-8 character boundary, so GTK never sees an index inside a character
/// (§6.1 G3).
fn clamp_col(line: &str, col: i32) -> i32 {
    let mut c = (col.max(0) as usize).min(line.len());
    while !line.is_char_boundary(c) {
        c -= 1;
    }
    c as i32
}

type MarginCallback = Box<dyn Fn(i32)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct LiveView {
        pub decos: RefCell<Vec<Deco>>,
        /// Per block's first line: the pixels of space carried onto it from
        /// the line before (§6.1 G11), which the box starts below.
        pub block_skips: RefCell<std::collections::HashMap<i32, i32>>,
        pub icons: RefCell<Vec<(Pos, CalloutKind)>>,
        /// Single-line unresolved wikilinks, which get a dashed underline
        /// (ED-07).
        pub unresolved: RefCell<Vec<Range>>,
        /// Search matches (NAV-05), each on one line, drawn under the text.
        pub matches: RefCell<Vec<Range>>,
        /// Find in note's current match (ED-21), drawn stronger than the
        /// rest.
        pub current: RefCell<Vec<Range>>,
        /// libspelling's misspelling tag (ED-22): the view draws its wavy
        /// underline, so the tag itself has no style.
        pub spell_tag: RefCell<Option<gtk::TextTag>>,
        /// Bumped by anything that can move or change a drawn misspelling:
        /// a tag applied or removed, an edit, a palette change.
        pub spell_gen: Cell<u64>,
        /// The misspellings' render node, kept while nothing in its key
        /// changed, so a blink or a repaint re-appends it (PERF-01).
        pub spell_node: RefCell<Option<(SpellKey, Option<gsk::RenderNode>)>>,
        pub palette: RefCell<Option<Palette>>,
        pub line_width: Cell<LineWidth>,
        pub margin: Cell<i32>,
        /// The empty last line is code (an unclosed fence runs into it): it
        /// can't carry a tag (§6.1 G14), so the view's own left margin, which
        /// only that line uses, takes the code's inset.
        pub tail_inset: Cell<bool>,
        pub on_margin: RefCell<Option<MarginCallback>>,
        pub width: Cell<i32>,
        pub on_width: RefCell<Option<MarginCallback>>,
        /// The view's font (description and scale) at the last allocation,
        /// to tell when a font setting or the system font changed it.
        /// Compared, not formatted, on every allocation (PERF-01).
        pub font_key: RefCell<Option<super::FontKey>>,
        pub on_font: RefCell<Option<Box<dyn Fn()>>>,
        /// Callout icons by kind and scale: looked up once, not per draw.
        pub icon_cache: RefCell<Vec<(CalloutKind, i32, i32, gtk::IconPaintable)>>,
        /// The handler on the display's icon theme (it outlives the view)
        /// that empties the cache when the theme changes: connected on the
        /// first look-up, disconnected in `dispose` (spike findings §6).
        pub theme_handler: RefCell<Option<(glib::WeakRef<gtk::IconTheme>, glib::SignalHandlerId)>>,
    }

    /// What the drawn misspellings depend on: the change counter, the
    /// visible rectangle, the view's width and the text's total height
    /// (GTK measuring lines above the view moves the ones in it).
    pub type SpellKey = (u64, [i32; 5], u64);

    #[glib::object_subclass]
    impl ObjectSubclass for LiveView {
        const NAME: &'static str = "BurrowLiveView";
        type Type = super::LiveView;
        type ParentType = sourceview5::View;
    }

    impl ObjectImpl for LiveView {
        fn dispose(&self) {
            if let Some((theme, id)) = self.theme_handler.take()
                && let Some(theme) = theme.upgrade()
            {
                theme.disconnect(id);
            }
        }
    }

    impl WidgetImpl for LiveView {
        /// (§6.1 G12) GtkTextView reports `left_margin + right_margin` plus the widest
        /// overlay child's minimum as its minimum width. `size_allocate`
        /// below sets the margins to centre the column, and tables and images
        /// are sized to the column with `set_size_request`, so the minimum
        /// followed the last allocation up and the window could never shrink
        /// again (ED-09). Wrapped text needs no width, and the overlays are
        /// resized to the column on every allocation, so the minimum is just
        /// the narrow-mode margins.
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let (min, nat, min_base, nat_base) = self.parent_measure(orientation, for_size);
            if orientation != gtk::Orientation::Horizontal {
                return (min, nat, min_base, nat_base);
            }
            let min = 2 * NARROW_MARGIN;
            (min, nat.max(min), min_base, nat_base)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.obj().check_font();
            self.obj().apply_margin(width);
            self.parent_size_allocate(width, height, baseline);
            if width != self.width.replace(width)
                && let Some(f) = self.on_width.borrow().as_ref()
            {
                f(width);
            }
        }
    }

    impl ViewImpl for LiveView {}

    impl TextViewImpl for LiveView {
        fn snapshot_layer(&self, layer: gtk::TextViewLayer, snapshot: gtk::Snapshot) {
            // Deliberately NOT chaining up: GtkSourceView's snapshot_layer
            // calls gtk_text_view_get_iter_at_location, which aborts the
            // process on lines with invisible text (§6.1 G2). We lose only
            // its current-line highlight and background pattern.
            match layer {
                gtk::TextViewLayer::BelowText => self.obj().draw_decos(&snapshot),
                gtk::TextViewLayer::AboveText => self.obj().draw_misspellings(&snapshot),
                _ => {}
            }
        }
    }
}

/// What `check_font` compares: the font, the scale factor and the DPI.
pub type FontKey = (Option<pango::FontDescription>, i32, i32);

glib::wrapper! {
    pub struct LiveView(ObjectSubclass<imp::LiveView>)
        @extends sourceview5::View, gtk::TextView, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Scrollable;
}

impl LiveView {
    pub fn new(buffer: &sourceview5::Buffer) -> Self {
        let view: Self = glib::Object::builder().property("buffer", buffer).build();
        view.set_wrap_mode(gtk::WrapMode::WordChar);
        view.set_bottom_margin(120);
        // R1 lines are one height, wrapped or not: the body line height alone sets it.
        view.set_pixels_inside_wrap(0);
        view.add_css_class("burrow-editor");
        // §6.1 G2: GtkSourceView adds a drop target for colours
        // (`gtk_source_view_rgba_drop`) that maps the drop point with
        // `gtk_text_view_get_iter_at_location`, which aborts over hidden
        // text. Burrow has no use for a dropped colour: remove it.
        for c in rgba_drop_targets(&view) {
            view.remove_controller(&c);
        }
        view
    }

    pub fn set_decos(&self, decos: Vec<Deco>, skips: std::collections::HashMap<i32, i32>) {
        *self.imp().decos.borrow_mut() = decos;
        *self.imp().block_skips.borrow_mut() = skips;
        self.queue_draw();
    }

    /// Callout icons, each drawn before the title text at its position.
    pub fn set_callout_icons(&self, icons: Vec<(Pos, CalloutKind)>) {
        *self.imp().icons.borrow_mut() = icons;
        self.queue_draw();
    }

    /// The wikilinks that don't resolve, each drawn with a dashed underline
    /// (GTK has no dashed text underline, so it is drawn here, ED-07).
    pub fn set_unresolved(&self, ranges: Vec<Range>) {
        if *self.imp().unresolved.borrow() != ranges {
            *self.imp().unresolved.borrow_mut() = ranges;
            self.queue_draw();
        }
    }

    /// NAV-05: the search's matches in this note, drawn as C2's yellow
    /// under the text. Each range is on one line (a multi-line one is
    /// skipped). Drawn here, not with a tag or GtkSourceView's search
    /// highlighting: the editor has no style scheme, and a tag's background
    /// can't round its corners or reach past hidden text (§6.1 G1, G2).
    pub fn set_matches(&self, ranges: Vec<Range>) {
        if *self.imp().matches.borrow() != ranges {
            *self.imp().matches.borrow_mut() = ranges;
            self.queue_draw();
        }
    }

    /// The matches drawn now.
    pub fn matches(&self) -> Vec<Range> {
        self.imp().matches.borrow().clone()
    }

    /// ED-21: find in note's current match (its pieces, several when it
    /// spans formatting marks), drawn in a stronger tint than the other
    /// matches (THEME-01); empty draws none.
    pub fn set_current_match(&self, pieces: Vec<Range>) {
        if *self.imp().current.borrow() != pieces {
            *self.imp().current.borrow_mut() = pieces;
            self.queue_draw();
        }
    }

    /// The current match's pieces drawn now.
    pub fn current_match(&self) -> Vec<Range> {
        self.imp().current.borrow().clone()
    }

    /// The drawn width of each match, in px, summed over its display-line
    /// pieces (the fidelity checks: a match beside hidden syntax still has
    /// its box).
    pub fn match_widths(&self) -> Vec<i32> {
        (self.imp().matches.borrow().iter())
            .map(|r| {
                (self.pill_segments(*r).iter())
                    .map(|(a, x2, ..)| x2 - a.x())
                    .sum()
            })
            .collect()
    }

    /// ED-22: draw a wavy underline under the text `tag` covers. libspelling
    /// styles its tag with an underline, and any underline makes GTK treat a
    /// tag as changing line sizes: each of its results re-measured the lines
    /// it touched, so the first check of a long note kept GTK's validation
    /// idle busy for ~90 ms (PERF-01). The tag carries no style; it is
    /// drawn here, for the visible lines only, and a change to it redraws.
    pub fn set_spell_tag(&self, tag: Option<gtk::TextTag>) {
        *self.imp().spell_tag.borrow_mut() = tag;
        self.spell_changed();
    }

    /// Something that can move or change a drawn misspelling happened (a
    /// tag applied or removed, an edit): draw them afresh next time.
    pub fn spell_changed(&self) {
        let imp = self.imp();
        imp.spell_gen.set(imp.spell_gen.get().wrapping_add(1));
    }

    /// The misspelled runs drawn on the visible lines.
    pub fn misspellings_shown(&self) -> Vec<Range> {
        let Some(tag) = self.imp().spell_tag.borrow().clone() else {
            return Vec::new();
        };
        let (first, last) = self.visible_lines();
        let mut it = self.iter_at(Pos::new(first, 0));
        let end = self.iter_at(Pos::new(last + 1, 0));
        let mut out = Vec::new();
        if !it.has_tag(&tag) {
            it.forward_to_tag_toggle(Some(&tag));
        }
        while it < end {
            let mut stop = it;
            stop.forward_to_tag_toggle(Some(&tag));
            out.push(Range::new(
                Pos::new(it.line(), it.line_index()),
                Pos::new(stop.line(), stop.line_index()),
            ));
            it = stop;
            if !it.forward_to_tag_toggle(Some(&tag)) {
                break;
            }
        }
        out
    }

    /// The misspellings on the visible lines, as one stroke: one path for
    /// every wave, kept as a render node until its key changes. The wave
    /// grows with the text (a heading's, or a zoomed font's): its sizes are
    /// for a body line's cursor height and scale with each segment's.
    fn draw_misspellings(&self, snapshot: &gtk::Snapshot) {
        let imp = self.imp();
        let vr = self.visible_rect();
        let upper = self.vadjustment().map_or(0.0, |a| a.upper());
        let key = (
            imp.spell_gen.get(),
            [vr.x(), vr.y(), vr.width(), vr.height(), self.width()],
            upper.to_bits(),
        );
        if let Some((k, node)) = imp.spell_node.borrow().as_ref()
            && *k == key
        {
            if let Some(node) = node {
                snapshot.append_node(node);
            }
            return;
        }
        let node = self.misspelling_node();
        if let Some(node) = &node {
            snapshot.append_node(node);
        }
        *imp.spell_node.borrow_mut() = Some((key, node));
    }

    fn misspelling_node(&self) -> Option<gsk::RenderNode> {
        let palette = self.imp().palette.borrow();
        let pal = palette.as_ref()?;
        let path = gsk::PathBuilder::new();
        let mut width: Option<f32> = None;
        for range in self.misspellings_shown() {
            if range.start.line != range.end.line {
                continue;
            }
            for (a, x2, ..) in self.pill_segments(range) {
                let (x1, x2) = (a.x() as f32, x2 as f32);
                if x2 - x1 < 1.0 {
                    continue;
                }
                let k = (a.height() as f32 / WAVE_LINE_HEIGHT).max(1.0);
                width = Some(width.map_or(k, |w| w.min(k)));
                let (period, height) = (WAVE_PERIOD * k, WAVE_HEIGHT * k);
                let y = (a.y() + a.height()) as f32 - WAVE_RISE * k;
                path.move_to(x1, y);
                let mut x = x1;
                let mut up = true;
                while x < x2 {
                    let step = (period / 2.0).min(x2 - x);
                    let dy = if up { -height } else { height };
                    path.quad_to(x + step / 2.0, y + dy, x + step, y);
                    x += step;
                    up = !up;
                }
            }
        }
        let width = width?;
        let snap = gtk::Snapshot::new();
        snap.append_stroke(&path.to_path(), &gsk::Stroke::new(width), &pal.misspelled);
        snap.to_node()
    }

    pub fn set_palette(&self, palette: Palette) {
        *self.imp().palette.borrow_mut() = Some(palette);
        self.spell_changed();
        self.queue_draw();
    }

    pub fn set_line_width(&self, w: LineWidth) {
        self.imp().line_width.set(w);
        // From the width the view has now, not a sentinel for the next
        // allocation to notice (before the first allocation there is no
        // width, and that allocation applies it).
        let width = self.width();
        if width > 0 {
            self.apply_margin(width);
        } else {
            self.imp().margin.set(-1);
        }
        self.queue_allocate();
    }

    /// The column margin for a view `width` wide, set on the view and
    /// reported when it changed (also from inside an allocation, so tags
    /// carrying margins can follow).
    fn apply_margin(&self, width: i32) {
        let m = column_margin(width, self.imp().line_width.get());
        if m != self.imp().margin.get() {
            self.imp().margin.set(m);
            self.set_left_margin(self.tail_margin(m));
            self.set_right_margin(m);
            if let Some(f) = self.imp().on_margin.borrow().as_ref() {
                f(m);
            }
        }
    }

    /// The view's own left margin for column margin `m`. Every line but the
    /// empty last one has the body tag, whose margin is the column's, so
    /// this is the empty last line's (§6.1 G14).
    fn tail_margin(&self, m: i32) -> i32 {
        if self.imp().tail_inset.get() {
            m + BLOCK_INSET
        } else {
            m
        }
    }

    /// Whether the empty last line is a code line: it then starts
    /// at the code's inset, like the code above it.
    pub fn set_tail_inset(&self, on: bool) {
        if self.imp().tail_inset.replace(on) != on && self.imp().margin.get() >= 0 {
            self.set_left_margin(self.tail_margin(self.imp().margin.get()));
        }
    }

    /// The current column margin (0 before the first allocation).
    pub fn column_margin(&self) -> i32 {
        self.imp().margin.get().max(0)
    }

    /// Called with the new margin whenever the column margin changes, from
    /// inside allocation (so tags carrying margins can follow).
    pub fn connect_margin_changed(&self, f: impl Fn(i32) + 'static) {
        *self.imp().on_margin.borrow_mut() = Some(Box::new(f));
    }

    /// Called (from inside an allocation) when the view's font changed
    /// since the last one: the editor font preference, the system font, the
    /// display scale or the text scale (GNOME's Large Text, `gtk-xft-dpi`)
    /// (§12, THEME-03). The first allocation sets the baseline and doesn't
    /// call it.
    pub fn connect_font_changed(&self, f: impl Fn() + 'static) {
        *self.imp().on_font.borrow_mut() = Some(Box::new(f));
    }

    /// A key for the font the view lays its text out in now: its
    /// description, the display scale and the font resolution (the text
    /// scale changes the resolution, not the description).
    fn font_key(&self) -> FontKey {
        let dpi = gtk::Settings::default().map_or(0, |s| s.gtk_xft_dpi());
        (
            self.pango_context().font_description(),
            self.scale_factor(),
            dpi,
        )
    }

    /// GTK applies a CSS font change at the next layout, which allocates
    /// the view again (the text's height changes): that is where a new font
    /// is seen. GTK has no signal for it (gtk4-rs has no `css_changed`).
    fn check_font(&self) {
        let key = self.font_key();
        if self.imp().font_key.borrow().as_ref() == Some(&key) {
            return;
        }
        let old = self.imp().font_key.replace(Some(key));
        if old.is_some()
            && let Some(f) = self.imp().on_font.borrow().as_ref()
        {
            f();
        }
    }

    /// Called after an allocation that changed the view's width (the text
    /// re-wraps, so overlays must be re-positioned).
    pub fn connect_width_changed(&self, f: impl Fn(i32) + 'static) {
        *self.imp().on_width.borrow_mut() = Some(Box::new(f));
    }

    /// The iterator at `p`, clamped to the buffer: a line past the end gives
    /// the end; a column past the line's end gives the line's end (§6.1 G3:
    /// GTK aborts the process instead of returning None).
    pub fn iter_at(&self, p: Pos) -> gtk::TextIter {
        let buf = self.buffer();
        if p.line < 0 {
            return buf.start_iter();
        }
        let Some(mut it) = buf.iter_at_line(p.line) else {
            return buf.end_iter();
        };
        if p.col <= 0 {
            return it;
        }
        it.set_line_index(clamp_col(line_str(&it).as_str(), p.col));
        it
    }

    /// Where `it` is drawn, in buffer coordinates. Uses the cursor-location
    /// path because `iter_location` ignores invisible text and returns x
    /// positions shifted by the hidden bytes earlier on the line (§6.1 G1).
    pub fn pos_rect(&self, it: &gtk::TextIter) -> gdk::Rectangle {
        self.cursor_locations(Some(it)).0
    }

    /// The position a pointer at (x, y), in the view's widget coordinates,
    /// points at (ED-18's drop position), found with Burrow's own
    /// hit-testing (§6.1 G1, G2): `line_at_y` takes no x position, display
    /// lines are stepped with `forward_display_line`, and each character's
    /// place comes from `cursor_locations`. GTK's `get_iter_at_location` is
    /// never called. The display line of the buffer line nearest in y is
    /// found first, so a long wrapped paragraph costs one walk of one display
    /// line; of its places (each visible character's start, and its end) the
    /// nearest in x wins. Places inside hidden text don't count, so a drop
    /// never lands in hidden syntax.
    pub fn pos_at(&self, x: f64, y: f64) -> Pos {
        let (bx, by) =
            self.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let row = self.display_row_at(by, Hit::Nearest);
        let line = row.line();
        self.hit_on_row(row, bx, Hit::Nearest)
            .map_or(Pos::new(line, 0), |it| Pos::new(line, it.line_index()))
    }

    /// The display-line pieces of a single-line `range`: the start rect of
    /// each piece, its right edge, and whether it holds the range's start or
    /// end. A pill's ends can differ in y without a wrap, because the pill's
    /// font is smaller than the text beside it, so a piece ends when the
    /// range's end starts at or below the piece's bottom. The display-line
    /// end comes from `forward_display_line_end`, which doesn't hit-test
    /// (§6.1 G2).
    pub(super) fn pill_segments(&self, range: Range) -> Vec<(gdk::Rectangle, i32, bool, bool)> {
        let end = self.iter_at(range.end);
        let end_rect = self.pos_rect(&end);
        let mut cur = self.iter_at(range.start);
        let mut out = Vec::new();
        // A guard against a layout that doesn't advance.
        for n in 0..64 {
            let a = self.pos_rect(&cur);
            if end_rect.y() < a.y() + a.height() {
                out.push((a, end_rect.x(), n == 0, true));
                break;
            }
            let mut line_end = cur;
            self.forward_display_line_end(&mut line_end);
            if line_end <= cur {
                break;
            }
            out.push((a, self.pos_rect(&line_end).x(), n == 0, false));
            cur = line_end;
            if !cur.forward_char() || cur >= end {
                break;
            }
        }
        out
    }

    /// The character under (x, y), in buffer coordinates, for a right-click
    /// (ED-22): on the display line holding y, the last shown character
    /// whose box starts at or left of x, or else the line's first shown
    /// character (a click left of the text, or in a heading's or a box's
    /// padding). Hit-tested against cursor locations on the line that
    /// `line_at_y` finds, stepping by display lines (§6.1 G1, G2: never
    /// `get_iter_at_location`, which aborts over hidden text). A hidden
    /// character is never returned; `None` when the line shows none.
    pub fn iter_at_point(&self, x: i32, y: i32) -> Option<gtk::TextIter> {
        let row = self.display_row_at(y, Hit::LeftOf);
        self.hit_on_row(row, x, Hit::LeftOf)
    }

    /// The start of the display line at buffer y `y`, on the buffer line
    /// `line_at_y` finds (it takes no x position, §6.1 G2), stepping by
    /// display lines. `Hit::Nearest` takes the row whose start's cursor
    /// rect is nearest in y, stopping once rows get further away, so a long
    /// wrapped paragraph costs one walk; `Hit::LeftOf` the last row that
    /// starts at or above y.
    fn display_row_at(&self, y: i32, hit: Hit) -> gtk::TextIter {
        let (mut start, _) = self.line_at_y(y);
        start.set_line_offset(0);
        let line = start.line();
        let rows = std::iter::successors(Some(start), |it| {
            let mut next = *it;
            (self.forward_display_line(&mut next) && next.line() == line && next > *it)
                .then_some(next)
        })
        .skip(1);
        let mut row = start;
        match hit {
            Hit::Nearest => {
                let dy = |it: &gtk::TextIter| {
                    let r = self.pos_rect(it);
                    if y < r.y() {
                        r.y() - y
                    } else {
                        (y - (r.y() + r.height())).max(0)
                    }
                };
                let mut best = dy(&start);
                for it in rows {
                    let d = dy(&it);
                    if d < best {
                        (best, row) = (d, it);
                    }
                    if d > best {
                        break; // past the pointer: rows only get further away
                    }
                }
            }
            Hit::LeftOf => {
                if let Some(it) = rows.take_while(|it| self.pos_rect(it).y() <= y).last() {
                    row = it;
                }
            }
        }
        row
    }

    /// The place on display line `row` that buffer x `x` hits, compared by
    /// cursor locations (§6.1 G1). Places are each shown character's start
    /// and, for `Hit::Nearest`, the row's end even when hidden: that policy
    /// takes the place nearest in x, `Hit::LeftOf` the last shown character
    /// starting at or left of x, else the row's first. A hidden character
    /// is never a place, so a hit never lands in hidden syntax.
    fn hit_on_row(&self, row: gtk::TextIter, x: i32, hit: Hit) -> Option<gtk::TextIter> {
        let line = row.line();
        let mut end = row;
        if !end.ends_line() {
            self.forward_display_line_end(&mut end);
        }
        // A drop also stops at the line's end and never leaves the line.
        let nearest = hit == Hit::Nearest;
        let (mut best, mut first): (Option<(i32, gtk::TextIter)>, _) = (None, None);
        let mut it = row;
        loop {
            let at_end = it >= end || (nearest && it.ends_line());
            if !is_hidden(&it) || (at_end && nearest) {
                let px = self.pos_rect(&it).x();
                match hit {
                    Hit::Nearest => {
                        let d = (x - px).abs();
                        if best.is_none_or(|(k, _)| d < k) {
                            best = Some((d, it));
                        }
                    }
                    Hit::LeftOf => {
                        first = first.or(Some(it));
                        if px <= x {
                            best = Some((0, it));
                        }
                    }
                }
            }
            if at_end || !it.forward_char() || (nearest && it.line() != line) {
                break;
            }
        }
        best.map(|(_, it)| it).or(first)
    }

    /// The first and last buffer lines that are at least partly visible.
    /// `line_at_y` takes no x position, so it's safe on lines with hidden
    /// text (§6.1 G2).
    pub fn visible_lines(&self) -> (i32, i32) {
        let r = self.visible_rect();
        let (top, _) = self.line_at_y(r.y());
        let (bottom, _) = self.line_at_y(r.y() + r.height());
        (top.line(), bottom.line())
    }

    /// The intrinsic widths of one callout icon fetched at two sizes (a
    /// check that the cache keys on size).
    pub fn callout_icon_sizes(&self, a: i32, b: i32) -> (i32, i32) {
        let kind = CalloutKind::Note;
        let a = self.callout_paintable(kind, a).intrinsic_width();
        let b = self.callout_paintable(kind, b).intrinsic_width();
        (a, b)
    }

    /// The icon for a callout kind, from the cache or the icon theme.
    fn callout_paintable(&self, kind: CalloutKind, size: i32) -> gtk::IconPaintable {
        let scale = self.scale_factor();
        let theme = gtk::IconTheme::for_display(&self.display());
        // The cache follows the icon theme (its `changed` signal empties
        // it), the scale and the size. Nothing is read from the theme per
        // draw.
        if self.imp().theme_handler.borrow().is_none() {
            let w = self.downgrade();
            let id = theme.connect_changed(move |_| {
                if let Some(v) = w.upgrade() {
                    // Re-entrancy-safe: should GTK ever emit `changed` from
                    // inside a look-up, the cache isn't borrowed there
                    // (the look-up below runs without it), and a busy
                    // cache is left to the redraw this queues.
                    if let Ok(mut c) = v.imp().icon_cache.try_borrow_mut() {
                        c.clear();
                    }
                    v.queue_draw();
                }
            });
            *self.imp().theme_handler.borrow_mut() = Some((theme.downgrade(), id));
        }
        let cached = self
            .imp()
            .icon_cache
            .borrow()
            .iter()
            .find(|(k, sc, sz, _)| *k == kind && *sc == scale && *sz == size)
            .map(|(.., p)| p.clone());
        if let Some(p) = cached {
            return p;
        }
        // No borrow held while GTK looks the icon up (its signals may run).
        let p = theme.lookup_icon(
            callout_icon(kind),
            &[],
            size,
            scale,
            gtk::TextDirection::None,
            gtk::IconLookupFlags::empty(),
        );
        self.imp()
            .icon_cache
            .borrow_mut()
            .push((kind, scale, size, p.clone()));
        p
    }

    /// Scroll so `p` is at `yalign` (0 top, 0.5 middle) of the view. §6.1
    /// G10: `scroll_to_iter` doesn't wait for line heights and lands short
    /// on a long note; `scroll_to_mark` scrolls once they're measured. The
    /// scroll is deferred, so it goes through one reused mark.
    pub fn scroll_to_pos(&self, p: Pos, yalign: f64) {
        let b = self.buffer();
        let it = self.iter_at(p);
        let mark = match b.mark("burrow-scroll") {
            Some(m) => {
                b.move_mark(&m, &it);
                m
            }
            None => b.create_mark(Some("burrow-scroll"), &it, true),
        };
        self.scroll_to_mark(&mark, 0.0, true, 0.0, yalign);
    }

    /// Scroll as little as brings `p` into view, a margin from the edges
    /// (ED-21's stepping). §6.1 G10, as `scroll_to_pos`.
    pub fn scroll_into_view(&self, p: Pos) {
        let b = self.buffer();
        let it = self.iter_at(p);
        let mark = match b.mark("burrow-scroll") {
            Some(m) => {
                b.move_mark(&m, &it);
                m
            }
            None => b.create_mark(Some("burrow-scroll"), &it, true),
        };
        self.scroll_to_mark(&mark, 0.15, false, 0.0, 0.0);
    }

    fn line_top(&self, line: i32) -> (i32, i32) {
        self.line_yrange(&self.iter_at(Pos::new(line, 0)))
    }

    /// A block's box, as its top and bottom y. It starts below the space
    /// carried onto its first line, and ends with its bottom padding: space
    /// above the line after it (§6.1 G11), unless that line is the buffer's
    /// empty last line, which can't carry it. Then the padding is either
    /// below the block's last line already, or dropped because that line
    /// holds hidden text (a quote); either way the box stops at the last
    /// line's bottom (§6.1 G14).
    pub fn block_span(&self, first: i32, last: i32) -> (i32, i32) {
        let skip = self.imp().block_skips.borrow().get(&first).copied();
        let y1 = self.line_top(first).0 + skip.unwrap_or(0);
        let (y2, h2) = self.line_top(last);
        let b = self.buffer();
        let ends_before_bare_end = last + 2 == b.line_count() && b.end_iter().line_offset() == 0;
        let pad = if ends_before_bare_end {
            0
        } else {
            super::tags::BLOCK_SPACE
        };
        (y1, y2 + h2 + pad)
    }

    fn draw_decos(&self, snapshot: &gtk::Snapshot) {
        let palette = self.imp().palette.borrow();
        let Some(pal) = palette.as_ref() else {
            return;
        };
        let (first, last) = self.visible_lines();
        let margin = self.column_margin();
        let width = self.width();
        for d in self.imp().decos.borrow().iter() {
            let (a, b) = match d {
                Deco::Block { first, last, .. } => (*first, *last),
                Deco::Pill { range, .. } => (range.start.line, range.end.line),
                Deco::Bullet { at, .. } => (at.line, at.line),
                Deco::Rule { line } | Deco::CodeLang { line, .. } => (*line, *line),
            };
            if b < first || a > last {
                continue;
            }
            match d {
                Deco::Block { kind, first, last } => {
                    let (y1, y2) = self.block_span(*first, *last);
                    // Flush with the text column (ED-08, board R1).
                    let x = margin as f32;
                    let w = (width - 2 * margin) as f32;
                    let color = match kind {
                        BlockKind::Quote => pal.quote_bg,
                        BlockKind::Callout(k) => pal.callout(*k).bg,
                        BlockKind::Code => pal.code_bg,
                    };
                    let rect = graphene::Rect::new(x, y1 as f32, w, (y2 - y1) as f32);
                    rounded(snapshot, rect, RADIUS, &color);
                }
                Deco::Pill { kind, range } => {
                    if range.start.line != range.end.line {
                        continue;
                    }
                    let (padx, pady) = (pill_pad_x(*kind), pill_pad_y(*kind));
                    let (color, radius) = match kind {
                        PillKind::Tag => (pal.tag_bg, None),
                        PillKind::Code => (pal.pill_bg, Some(5.0)),
                        PillKind::Highlight => (pal.highlight_bg, Some(4.0)),
                    };
                    // One rect per display line, so a pill that soft wrap
                    // splits keeps its background on both lines (ED-07).
                    for (a, x2, first, last) in self.pill_segments(*range) {
                        let h = a.height() as f32 - 2.0 * pady;
                        let x1 = a.x() as f32 - if first { padx } else { 0.0 };
                        let x2 = x2 as f32 + if last { padx } else { 0.0 };
                        let rect = graphene::Rect::new(x1, a.y() as f32 + pady, x2 - x1, h);
                        rounded(snapshot, rect, radius.unwrap_or(h / 2.0), &color);
                    }
                }
                Deco::Bullet { at, depth } => {
                    // The `-` is drawn transparent, not hidden, so the bullet
                    // takes its place without moving the text (ED-07).
                    let a = self.pos_rect(&self.iter_at(*at));
                    let b = self.pos_rect(&self.iter_at(Pos::new(at.line, at.col + 1)));
                    let glyph = if *depth == 0 { "•" } else { "◦" };
                    let layout = self.create_pango_layout(Some(glyph));
                    let (gw, gh) = layout.pixel_size();
                    let x = a.x() + (b.x() - a.x() - gw) / 2;
                    let y = a.y() + (a.height() - gh) / 2;
                    snapshot.save();
                    snapshot.translate(&graphene::Point::new(x as f32, y as f32));
                    snapshot.append_layout(&layout, &pal.dim);
                    snapshot.restore();
                }
                Deco::Rule { line } => {
                    let (y, h) = self.line_top(*line);
                    let rect = graphene::Rect::new(
                        margin as f32,
                        (y + h / 2) as f32,
                        (width - 2 * margin) as f32,
                        1.0,
                    );
                    snapshot.append_color(&pal.border, &rect);
                }
                Deco::CodeLang { line, fence, lang } => {
                    // A block's skip is keyed by its opening fence.
                    let skip = self.imp().block_skips.borrow().get(fence).copied();
                    let y = self.line_top(*line).0 + skip.unwrap_or(0);
                    let layout = self.create_pango_layout(Some(lang));
                    let mut font = pango::FontDescription::new();
                    font.set_size(9 * pango::SCALE);
                    layout.set_font_description(Some(&font));
                    let (lw, _) = layout.pixel_size();
                    let x = width - margin - 12 - lw;
                    snapshot.save();
                    snapshot.translate(&graphene::Point::new(x as f32, (y + 8) as f32));
                    snapshot.append_layout(&layout, &pal.dim);
                    snapshot.restore();
                }
            }
        }
        for range in self.imp().unresolved.borrow().iter() {
            if range.start.line < first || range.start.line > last {
                continue;
            }
            // One dashed line per display line, so a wrapped link keeps its
            // underline on both lines.
            for (a, x2, ..) in self.pill_segments(*range) {
                let bottom = (a.y() + a.height()) as f32;
                draw_dashes(snapshot, a.x() as f32, x2 as f32, bottom, &pal.unresolved);
            }
        }
        // After the pills, so a match inside one shows on top of its tint.
        let current = self.imp().current.borrow();
        for range in self.imp().matches.borrow().iter() {
            if range.start.line != range.end.line
                || range.start.line < first
                || range.start.line > last
            {
                continue;
            }
            for (a, x2, starts, ends) in self.pill_segments(*range) {
                let x1 = a.x() as f32 - if starts { MATCH_PAD } else { 0.0 };
                let x2 = x2 as f32 + if ends { MATCH_PAD } else { 0.0 };
                // Hidden text has no width: nothing to draw.
                if x2 - x1 <= 2.0 * MATCH_PAD && starts && ends {
                    continue;
                }
                let rect = graphene::Rect::new(x1, a.y() as f32, x2 - x1, a.height() as f32);
                let color = if current.contains(range) {
                    &pal.hit_current_bg
                } else {
                    &pal.hit_bg
                };
                rounded(snapshot, rect, MATCH_RADIUS, color);
            }
        }
        for (at, kind) in self.imp().icons.borrow().iter() {
            if at.line < first || at.line > last {
                continue;
            }
            let r = self.callout_icon_rect(*at);
            let size = CALLOUT_ICON;
            let icon = self.callout_paintable(*kind, size);
            snapshot.save();
            snapshot.translate(&graphene::Point::new(r.x() as f32, r.y() as f32));
            icon.snapshot_symbolic(snapshot, size as f64, size as f64, &[pal.callout(*kind).fg]);
            snapshot.restore();
        }
    }

    /// Where the icon of the callout whose title starts at `at` is drawn,
    /// in buffer coordinates: at the box's inset, centred on the title's
    /// line, from the cursor's own locations (§6.1 G1).
    pub fn callout_icon_rect(&self, at: Pos) -> gdk::Rectangle {
        let r = self.pos_rect(&self.iter_at(at));
        let x = self.column_margin() + BLOCK_INSET;
        let y = r.y() + (r.height() - CALLOUT_ICON) / 2;
        gdk::Rectangle::new(x, y, CALLOUT_ICON, CALLOUT_ICON)
    }

    /// An icon is drawn for the callout whose title starts at `at`.
    pub fn callout_icon_drawn(&self, at: Pos) -> bool {
        self.imp().icons.borrow().iter().any(|(p, _)| *p == at)
    }

    /// ED-15: the callout icon under a pointer at (x, y) in the view's
    /// widget coordinates, as the title position it was drawn for. Burrow's
    /// own hit-test over the drawn icons (§6.1 G1, G2): no GTK position
    /// look-up, so it is safe on the hidden `> [!type]` before the title.
    pub fn callout_icon_at(&self, x: f64, y: f64) -> Option<Pos> {
        let (bx, by) =
            self.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let (first, last) = self.visible_lines();
        self.imp()
            .icons
            .borrow()
            .iter()
            .filter(|(at, _)| (first..=last).contains(&at.line))
            .map(|(at, _)| *at)
            .find(|at| {
                let r = self.callout_icon_rect(*at);
                let p = CALLOUT_ICON_SLOP;
                bx >= r.x() - p
                    && bx < r.x() + r.width() + p
                    && by >= r.y() - p
                    && by < r.y() + r.height() + p
            })
    }
}

/// A callout icon's size, in px (R1).
const CALLOUT_ICON: i32 = 16;
/// How far round a callout icon a click still hits it (ED-15), in px: less
/// than the gap to the title, so a click on the title's first letter is
/// the text's.
const CALLOUT_ICON_SLOP: i32 = 3;

/// How a point picks a place in the text (`LiveView::display_row_at`,
/// `LiveView::hit_on_row`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    /// A drop (ED-18): the nearest row and place, line ends included.
    Nearest,
    /// A right-click (ED-22): the character the pointer is on or right of.
    LeftOf,
}

/// The text of `it`'s line, hidden text included, without its line break.
pub(super) fn line_str(it: &gtk::TextIter) -> glib::GString {
    let mut start = *it;
    start.set_line_offset(0);
    let mut end = start;
    if !end.ends_line() {
        end.forward_to_line_end();
    }
    it.buffer().text(&start, &end, true)
}

/// Whether the character at `it` is hidden (an invisible tag is on it).
pub fn is_hidden(it: &gtk::TextIter) -> bool {
    it.tags().iter().any(|t| t.is_invisible())
}

/// GtkSourceView's colour drop targets on `w` (§6.1 G2): none on a
/// `LiveView` once `new` has run (the fidelity checks).
pub fn rgba_drop_targets(w: &impl IsA<gtk::Widget>) -> Vec<gtk::DropTarget> {
    let controllers = w.observe_controllers();
    (0..controllers.n_items())
        .filter_map(|i| controllers.item(i).and_downcast::<gtk::DropTarget>())
        .filter(|d| {
            d.formats()
                .is_some_and(|f| f.contains_type(gdk::RGBA::static_type()))
        })
        .collect()
}

/// A misspelling's wavy underline (ED-22), for a line whose cursor is
/// `WAVE_LINE_HEIGHT` px tall (the body text): one wave per `WAVE_PERIOD`
/// px, `WAVE_HEIGHT` px above and below a line `WAVE_RISE` px above the
/// line's bottom, 1 px wide. Taller text scales all four.
const WAVE_LINE_HEIGHT: f32 = 20.0;
const WAVE_PERIOD: f32 = 4.0;
const WAVE_HEIGHT: f32 = 1.0;
const WAVE_RISE: f32 = 2.0;

/// Dashed underline of an unresolved wikilink (R1: 1 px dashes).
const DASH: f32 = 3.0;
const DASH_GAP: f32 = 2.0;
/// How far above a line's bottom the dashes sit, in px.
const UNDERLINE_RISE: f32 = 2.0;

/// The dashed underline from `x1` to `x2` under a line whose bottom is at
/// `bottom`: the editor's, and the property values' links.
pub fn draw_dashes(snapshot: &gtk::Snapshot, x1: f32, x2: f32, bottom: f32, colour: &gdk::RGBA) {
    let y = bottom - UNDERLINE_RISE;
    let mut x = x1;
    while x < x2 {
        let w = DASH.min(x2 - x);
        snapshot.append_color(colour, &graphene::Rect::new(x, y, w, 1.0));
        x += DASH + DASH_GAP;
    }
}

/// A search match's box: C2's `.hit` has 1 px of padding and 3 px corners.
const MATCH_PAD: f32 = 1.0;
const MATCH_RADIUS: f32 = 3.0;

/// Gap between two pills, or between a pill and the text beside it, in px.
/// R1 shows about 4 px between its tag pills.
pub const PILL_GAP: f32 = 4.0;
/// Width of a space in the body font, in px, which the pill gap builds on.
pub const SPACE_WIDTH: f32 = 5.0;

/// How far a pill's box extends left and right of its text, in px. Taken
/// from board R1: about 8 px for tags, 5 for inline code, 3 for a highlight.
/// The room comes from letter spacing on the neighbouring spaces (ED-07).
pub fn pill_pad_x(kind: PillKind) -> f32 {
    match kind {
        PillKind::Tag => 8.0,
        PillKind::Code => 5.0,
        PillKind::Highlight => 3.0,
    }
}

/// Vertical padding of a pill's box against its line rect, in px. A negative
/// value makes the box taller than the line rect on each side: the pill's
/// own font is smaller than the line's, and R1's pills are tall.
pub fn pill_pad_y(kind: PillKind) -> f32 {
    match kind {
        PillKind::Tag => -2.0,
        PillKind::Code => -0.5,
        PillKind::Highlight => -1.5,
    }
}

/// The symbolic icon for a callout kind (ED-07).
pub fn callout_icon(kind: CalloutKind) -> &'static str {
    match kind {
        // Adwaita's dialog-information is a bulb; help-about is the circled
        // "i" the mockups show for notes.
        CalloutKind::Note => "help-about-symbolic",
        // The "objects" emoji icon is a bulb, as in the mockups.
        CalloutKind::Tip => "emoji-objects-symbolic",
        CalloutKind::Warning => "dialog-warning-symbolic",
        CalloutKind::Danger => "dialog-error-symbolic",
    }
}

fn rounded(snapshot: &gtk::Snapshot, rect: graphene::Rect, radius: f32, color: &gdk::RGBA) {
    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(rect, radius));
    snapshot.append_color(color, &rect);
    snapshot.pop();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_col_snaps_to_char_boundaries() {
        assert_eq!(clamp_col("aé b", 2), 1); // inside the two-byte é
        assert_eq!(clamp_col("aé b", 3), 3);
        assert_eq!(clamp_col("abc", 10), 3);
        assert_eq!(clamp_col("abc", -4), 0);
        assert_eq!(clamp_col("", 5), 0);
        assert_eq!(clamp_col("", 0), 0);
    }

    #[test]
    fn column_is_centred_up_to_the_line_width() {
        assert_eq!(column_margin(1000, LineWidth::Medium), 120);
        assert_eq!(column_margin(1000, LineWidth::Narrow), 180);
        assert_eq!(column_margin(1200, LineWidth::Wide), 120);
    }

    #[test]
    fn margins_never_shrink_below_the_minimum() {
        assert_eq!(column_margin(800, LineWidth::Medium), 56);
        assert_eq!(column_margin(400, LineWidth::Medium), 18);
        assert_eq!(column_margin(1000, LineWidth::Full), 56);
        assert_eq!(column_margin(599, LineWidth::Full), 18);
    }
}
