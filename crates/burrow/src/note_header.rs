//! The note header (spec ED-24): the title field and, from milestone 5, the
//! properties block. It is an ordinary widget layered over the editor's
//! `ScrolledWindow` with a `GtkOverlay`, not a text-view overlay, so its
//! entries get focus, keys and clicks normally (overlays can't: §6.1 G5).
//!
//! - It follows the vertical adjustment, so it scrolls away with the text.
//! - The text view reserves room for it with its top margin, updated
//!   whenever the header's height changes.
//! - The text view stays the `ScrolledWindow`'s direct child, so large notes
//!   stay virtualised (PERF-03).

use relm4::gtk::{self, glib, prelude::*, subclass::prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Space above the title, and between the header and the first body line.
pub const HEADER_TOP: i32 = 40;
pub const HEADER_GAP: i32 = 16;

mod imp {
    use super::*;

    /// A vertical box whose Tab chain continues into the text view.
    #[derive(Default)]
    pub struct HeaderBox {
        pub next: RefCell<Option<gtk::Widget>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for HeaderBox {
        const NAME: &'static str = "BurrowHeaderBox";
        type Type = super::HeaderBox;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for HeaderBox {}
    impl BoxImpl for HeaderBox {}

    impl WidgetImpl for HeaderBox {
        fn focus(&self, direction: gtk::DirectionType) -> bool {
            if self.parent_focus(direction) {
                return true;
            }
            // GTK sorts Tab order by position, and the header overlaps the
            // top of the text view, so the body would come first. Tab off
            // the last header field goes to the body explicitly (ED-24).
            if direction == gtk::DirectionType::TabForward
                && let Some(next) = self.next.borrow().as_ref()
            {
                return next.grab_focus();
            }
            false
        }
    }
}

glib::wrapper! {
    pub struct HeaderBox(ObjectSubclass<imp::HeaderBox>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl HeaderBox {
    fn new() -> Self {
        glib::Object::builder()
            .property("orientation", gtk::Orientation::Vertical)
            .build()
    }
}

/// The overlay holding the scrolled editor and the header above it.
#[derive(Clone)]
pub struct NoteHeader {
    overlay: gtk::Overlay,
    header: HeaderBox,
    title: gtk::Entry,
}

impl NoteHeader {
    /// Wrap `scroller`, whose direct child must be `view`.
    pub fn new(scroller: &gtk::ScrolledWindow, view: &impl IsA<gtk::TextView>) -> Self {
        let view: gtk::TextView = view.clone().upcast();
        debug_assert!(scroller.child().as_ref() == Some(view.upcast_ref()));
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(scroller));
        // Keep the header from drawing over the header bar when scrolled.
        overlay.set_overflow(gtk::Overflow::Hidden);

        let header = HeaderBox::new();
        header.add_css_class("note-header");
        // Fill: the rectangle from `get-child-position` is exact, and any
        // other alignment would shrink the header to its natural width.
        header.set_valign(gtk::Align::Fill);
        header.set_halign(gtk::Align::Fill);
        *header.imp().next.borrow_mut() = Some(view.clone().upcast());

        let title = gtk::Entry::builder()
            .has_frame(false)
            .css_classes(["note-title"])
            .build();
        // §6.1 G13: focus leaving the title drops its selection (keeping the cursor),
        // or the unfocused GtkText draws it as a grey box. Shift+Tab into
        // the title selects all of it, so this is easy to hit (ED-24).
        let focus = gtk::EventControllerFocus::new();
        // Weak: the controller belongs to the title (M3 spike findings §6).
        let t = title.downgrade();
        focus.connect_leave(move |_| {
            let Some(t) = t.upgrade() else { return };
            let pos = t.position();
            t.select_region(pos, pos);
        });
        title.add_controller(focus);
        header.append(&title);
        header.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        overlay.add_overlay(&header);

        let reserved = Rc::new(Cell::new(-1));
        let adj = scroller.vadjustment();
        let (v, a, r) = (view.clone(), adj.clone(), reserved.clone());
        overlay.connect_get_child_position(move |_, child| {
            let x = v.left_margin();
            let width = (v.width() - x - v.right_margin()).max(1);
            let (_, height, _, _) = child.measure(gtk::Orientation::Vertical, width);
            let want = HEADER_TOP + height + HEADER_GAP;
            if r.get() != want {
                r.set(want);
                // Changing the margin re-lays out the view; never do that from
                // inside an allocation.
                let v = v.clone();
                glib::idle_add_local_once(move || v.set_top_margin(want));
            }
            let y = HEADER_TOP - a.value().round() as i32;
            Some(gtk::gdk::Rectangle::new(x, y, width, height))
        });
        // Weak: the adjustment belongs to the scroller inside the overlay,
        // so a strong capture is a cycle GTK never breaks, and every note
        // switched away from would stay alive (M3 spike findings §6).
        let o = overlay.downgrade();
        adj.connect_value_changed(move |_| {
            if let Some(o) = o.upgrade() {
                o.queue_allocate();
            }
        });
        Self {
            overlay,
            header,
            title,
        }
    }

    pub fn widget(&self) -> &gtk::Overlay {
        &self.overlay
    }

    pub fn title(&self) -> &gtk::Entry {
        &self.title
    }

    /// Add a row under the title (the properties block, from milestone 5).
    pub fn append_row(&self, row: &impl IsA<gtk::Widget>) {
        let sep = self.header.last_child();
        match sep {
            Some(sep) => {
                row.as_ref().insert_before(&self.header, Some(&sep));
            }
            None => self.header.append(row),
        }
    }
}
