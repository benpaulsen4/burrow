//! THROWAWAY spike code. A GtkSourceView subclass that paints rounded
//! backgrounds (callouts, code blocks, tag and code pills) under the text.

use crate::parse::{BlockKind, Deco, PillKind, Pos};
use relm4::gtk;
use relm4::gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
use sourceview5::subclass::prelude::*;
use std::cell::RefCell;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct LiveView {
        pub decos: RefCell<Vec<Deco>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LiveView {
        const NAME: &'static str = "BurrowSpikeLiveView";
        type Type = super::LiveView;
        type ParentType = sourceview5::View;
    }

    impl ObjectImpl for LiveView {}
    impl WidgetImpl for LiveView {}
    impl ViewImpl for LiveView {}

    impl TextViewImpl for LiveView {
        fn snapshot_layer(&self, layer: gtk::TextViewLayer, snapshot: gtk::Snapshot) {
            if layer == gtk::TextViewLayer::BelowText {
                let view = self.obj();
                for d in self.decos.borrow().iter() {
                    if let Some((rect, radius, color)) = view.deco_rect(d) {
                        let rr = gsk::RoundedRect::from_rect(rect, radius);
                        snapshot.push_rounded_clip(&rr);
                        snapshot.append_color(&color, &rect);
                        snapshot.pop();
                    }
                }
            }
            // Deliberately NOT chaining up: GtkSourceView's snapshot_layer calls
            // gtk_text_view_get_iter_at_location, which aborts the process on
            // lines containing invisible text (see FINDINGS.md). We use none of
            // its layer extras (current-line highlight, background pattern).
            let _ = layer;
        }
    }
}

glib::wrapper! {
    pub struct LiveView(ObjectSubclass<imp::LiveView>)
        @extends sourceview5::View, gtk::TextView, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Scrollable;
}

pub const MARGIN: i32 = 48;
pub const BLOCK_INSET: i32 = 16;

fn rgba(hex: &str) -> gdk::RGBA {
    gdk::RGBA::parse(hex).unwrap()
}

impl LiveView {
    pub fn new(buffer: &sourceview5::Buffer) -> Self {
        glib::Object::builder().property("buffer", buffer).build()
    }

    pub fn set_decos(&self, decos: Vec<Deco>) {
        *self.imp().decos.borrow_mut() = decos;
        self.queue_draw();
    }

    pub fn iter_at(&self, p: Pos) -> gtk::TextIter {
        // GTK aborts the process (not just returns None) on a byte index past
        // the end of a line, so clamp here.
        let buf = self.buffer();
        let Some(mut it) = buf.iter_at_line(p.line) else {
            return buf.end_iter();
        };
        let n = it.bytes_in_line();
        if std::env::var_os("SPIKE_TRACE").is_some() && p.col > 80 { eprintln!("iter_at {p:?} bytes_in_line={n}"); }
        if p.col >= n {
            if !it.forward_line() {
                return buf.end_iter();
            }
        } else if p.col > 0 {
            it.set_line_index(p.col);
        }
        it
    }

    /// Where a buffer position is drawn. Uses the cursor-location path because
    /// `iter_location` ignores invisible text (GTK 4.24) and returns positions
    /// shifted by the number of hidden bytes earlier on the line.
    pub fn pos_rect(&self, it: &gtk::TextIter) -> gdk::Rectangle {
        self.cursor_locations(Some(it)).0
    }

    fn deco_rect(&self, d: &Deco) -> Option<(graphene::Rect, f32, gdk::RGBA)> {
        match d {
            Deco::Block { kind, first, last } => {
                let (y1, _) = self.line_yrange(&self.iter_at(Pos::new(*first, 0)));
                let (y2, h2) = self.line_yrange(&self.iter_at(Pos::new(*last, 0)));
                let x = (MARGIN - BLOCK_INSET) as f32;
                let w = (self.width() - 2 * (MARGIN - BLOCK_INSET)) as f32;
                let color = match kind {
                    BlockKind::Callout => rgba("#fdf3d8"),
                    BlockKind::Code => rgba("#f0f0f2"),
                };
                Some((graphene::Rect::new(x, y1 as f32, w, (y2 + h2 - y1) as f32), 10.0, color))
            }
            Deco::Pill { kind, range } => {
                if range.start.line != range.end.line {
                    return None;
                }
                let a = self.pos_rect(&self.iter_at(range.start));
                let b = self.pos_rect(&self.iter_at(range.end));
                let (padx, pady) = (4.0, 1.0);
                if std::env::var_os("SPIKE_TRACE").is_some() { let (ia, ib) = (self.iter_at(range.start), self.iter_at(range.end)); eprintln!("pill iters a=({},{} vis={}) b=({},{})", ia.line(), ia.line_index(), ia.char().escape_debug(), ib.line(), ib.line_index()); eprintln!("pill {range:?} a=({},{},{}x{}) b=({},{})", a.x(), a.y(), a.width(), a.height(), b.x(), b.y()); }
                let x = a.x() as f32 - padx;
                let w = (b.x() - a.x()) as f32 + 2.0 * padx;
                let y = a.y() as f32 + pady;
                let h = a.height() as f32 - 2.0 * pady;
                let (color, radius) = match kind {
                    PillKind::Tag => (rgba("rgba(53,132,228,0.14)"), h / 2.0),
                    PillKind::Code => (rgba("rgba(0,0,6,0.07)"), 5.0),
                };
                Some((graphene::Rect::new(x, y, w, h), radius, color))
            }
        }
    }
}
