//! The folder breadcrumb in the note's header bar (WIN-02): the vault name and
//! the note's folders, joined with " / ". When the path doesn't fit, it drops
//! whole leading segments (the vault name first) and shows "… / " in front of
//! the ones that fit, so it reads "… / 2026". If even the last folder doesn't
//! fit, that folder is ellipsized at its end. The tooltip and the accessible
//! label hold the full path.
//!
//! It draws one Pango layout itself rather than holding a label: the text it
//! shows depends on its allocated width, and changing a label's text from an
//! allocation would queue another resize.

use relm4::gtk::{self, glib, pango, prelude::*, subclass::prelude::*};
use std::cell::RefCell;

const SEP: &str = " / ";
const DROPPED: &str = "… / ";

/// What fits in the breadcrumb's width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The segments from this index on fit; 0 is the whole path. Above 0,
    /// "… / " goes in front.
    From(usize),
    /// Not even the last segment fits: it alone, ellipsized at the end.
    Squeezed,
}

/// The width of the path shown from segment `start` on: `segments` are each
/// segment's width, `sep` the width of " / " and `dropped` the width of
/// "… / ".
pub fn path_width(segments: &[i32], sep: i32, dropped: i32, start: usize) -> i32 {
    let shown = &segments[start.min(segments.len())..];
    let lead = if start > 0 { dropped } else { 0 };
    lead + shown.iter().sum::<i32>() + sep * (shown.len() as i32 - 1).max(0)
}

/// Choose what to show in `avail` (widths as for `path_width`): as many
/// trailing segments as fit.
pub fn fit(segments: &[i32], sep: i32, dropped: i32, avail: i32) -> Fit {
    (0..segments.len())
        .find(|&start| path_width(segments, sep, dropped, start) <= avail)
        .map_or(Fit::Squeezed, Fit::From)
}

/// The text for `fit` over `segments`.
fn text_for(segments: &[String], fit: Fit) -> String {
    let n = segments.len();
    let start = match fit {
        Fit::From(s) => s,
        Fit::Squeezed => n.saturating_sub(1),
    };
    let tail = segments[start.min(n)..].join(SEP);
    if start > 0 {
        format!("{DROPPED}{tail}")
    } else {
        tail
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Breadcrumb {
        pub segments: RefCell<Vec<String>>,
        pub layout: RefCell<Option<pango::Layout>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Breadcrumb {
        const NAME: &'static str = "BurrowBreadcrumb";
        type Type = super::Breadcrumb;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_accessible_role(gtk::AccessibleRole::Label);
        }
    }

    impl ObjectImpl for Breadcrumb {}

    impl Breadcrumb {
        /// `text`'s width in Pango units: unrounded, so the pieces add up to
        /// the whole (rounded pixel widths overshot by a pixel or two).
        fn width_of(&self, text: &str) -> i32 {
            let layout = self.obj().create_pango_layout(Some(text));
            layout.size().0
        }

        /// Each segment's width, and the separators'.
        fn widths(&self) -> (Vec<i32>, i32, i32) {
            let segments = self.segments.borrow();
            let widths = segments.iter().map(|s| self.width_of(s)).collect();
            (widths, self.width_of(SEP), self.width_of(DROPPED))
        }
    }

    /// Pango units to whole pixels, rounding up.
    fn px(units: i32) -> i32 {
        (units + pango::SCALE - 1) / pango::SCALE
    }

    impl WidgetImpl for Breadcrumb {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Horizontal {
                // As small as an ellipsis, so the window still shrinks
                // (WIN-04); naturally the whole path, by the same sum that
                // `fit` uses, so the natural width always fits it.
                let (widths, sep, dropped) = self.widths();
                let natural = px(path_width(&widths, sep, dropped, 0));
                (px(self.width_of("…")).min(natural), natural, -1, -1)
            } else {
                let layout = self.obj().create_pango_layout(Some("Ag"));
                let h = layout.pixel_size().1;
                let baseline = layout.baseline() / pango::SCALE;
                (h, h, baseline, baseline)
            }
        }

        fn size_allocate(&self, width: i32, _height: i32, _baseline: i32) {
            let (widths, sep, dropped) = self.widths();
            let fit = fit(&widths, sep, dropped, width * pango::SCALE);
            let segments = self.segments.borrow();
            let layout = self
                .obj()
                .create_pango_layout(Some(&text_for(&segments, fit)));
            if fit == Fit::Squeezed {
                layout.set_width(width.max(0) * pango::SCALE);
                layout.set_ellipsize(pango::EllipsizeMode::End);
            }
            *self.layout.borrow_mut() = Some(layout);
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            if let Some(layout) = self.layout.borrow().as_ref() {
                let obj = self.obj();
                // Right to left, the text hugs the start edge, on the right.
                if obj.direction() == gtk::TextDirection::Rtl {
                    let x = obj.width() - layout.pixel_size().0;
                    snapshot.translate(&gtk::graphene::Point::new(x as f32, 0.0));
                }
                snapshot.append_layout(layout, &obj.color());
            }
        }
    }
}

glib::wrapper! {
    pub struct Breadcrumb(ObjectSubclass<imp::Breadcrumb>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Breadcrumb {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Breadcrumb {
    /// Show `segments` (the vault name, then the note's folders).
    pub fn set_segments(&self, segments: &[String]) {
        if *self.imp().segments.borrow() == segments {
            return;
        }
        *self.imp().segments.borrow_mut() = segments.to_vec();
        let full = segments.join(SEP);
        self.set_tooltip_text(Some(&full));
        self.update_property(&[gtk::accessible::Property::Label(&full)]);
        self.queue_resize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Segments 50, 60, 40 wide; " / " is 10 and "… / " 20.
    const SEGS: [i32; 3] = [50, 60, 40];

    #[test]
    fn the_whole_path_when_it_fits() {
        // 50 + 10 + 60 + 10 + 40
        assert_eq!(fit(&SEGS, 10, 20, 170), Fit::From(0));
        assert_eq!(fit(&SEGS, 10, 20, 500), Fit::From(0));
    }

    #[test]
    fn whole_leading_segments_go_first() {
        // "… / " + 60 + " / " + 40 = 130
        assert_eq!(fit(&SEGS, 10, 20, 169), Fit::From(1));
        assert_eq!(fit(&SEGS, 10, 20, 130), Fit::From(1));
        // "… / " + 40 = 60
        assert_eq!(fit(&SEGS, 10, 20, 129), Fit::From(2));
        assert_eq!(fit(&SEGS, 10, 20, 60), Fit::From(2));
    }

    #[test]
    fn the_last_segment_squeezes_when_nothing_fits() {
        assert_eq!(fit(&SEGS, 10, 20, 59), Fit::Squeezed);
        assert_eq!(fit(&SEGS, 10, 20, 0), Fit::Squeezed);
        // A root note's vault name alone.
        assert_eq!(fit(&[50], 10, 20, 50), Fit::From(0));
        assert_eq!(fit(&[50], 10, 20, 49), Fit::Squeezed);
    }

    #[test]
    fn path_width_counts_separators_and_the_mark() {
        assert_eq!(path_width(&SEGS, 10, 20, 0), 170);
        assert_eq!(path_width(&SEGS, 10, 20, 2), 60);
        assert_eq!(path_width(&[], 10, 20, 0), 0);
    }

    #[test]
    fn text_marks_what_was_dropped() {
        let s: Vec<String> = ["Notes", "Projects", "2026"].map(String::from).into();
        assert_eq!(text_for(&s, Fit::From(0)), "Notes / Projects / 2026");
        assert_eq!(text_for(&s, Fit::From(1)), "… / Projects / 2026");
        assert_eq!(text_for(&s, Fit::From(2)), "… / 2026");
        assert_eq!(text_for(&s, Fit::Squeezed), "… / 2026");
        let root = vec!["Notes".to_string()];
        assert_eq!(text_for(&root, Fit::Squeezed), "Notes");
        assert_eq!(text_for(&[], Fit::Squeezed), "");
    }
}
