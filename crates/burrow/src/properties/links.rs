//! A property value's text with its wikilinks as links (§20, LINK-01,
//! ED-07): styled resolved or unresolved in the editor's palette colours
//! (THEME-01), with R1's dashed underline under an unresolved one, and
//! clickable. A click is hit-tested against the label's own Pango layout.

use super::display::{Linked, ValueLink, linked};
use crate::editor::palette::{self, Palette};
use relm4::gtk::{self, gdk, glib, graphene, pango, prelude::*, subclass::prelude::*};
use std::cell::RefCell;

/// R1's dashed underline, as the editor draws it (`editor/view.rs`): 1 px
/// dashes, 3 px long with 2 px gaps, 2 px above the line's bottom.
const DASH: f32 = 3.0;
const DASH_GAP: f32 = 2.0;
const UNDERLINE_RISE: f32 = 2.0;

/// A press and release this far apart (px) is a drag, not a click.
const CLICK_SLOP: f64 = 6.0;

/// A press on a link that a release will follow: the link, the button,
/// whether Ctrl was held, and where.
type Press = (ValueLink, u32, bool, f64, f64);

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct LinkText {
        pub label: RefCell<Option<gtk::Label>>,
        /// The links shown, and whether each one's target is a note.
        pub links: RefCell<Vec<(ValueLink, bool)>>,
        pub pressed: RefCell<Option<Press>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LinkText {
        const NAME: &'static str = "BurrowLinkText";
        type Type = super::LinkText;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for LinkText {
        fn constructed(&self) {
            self.parent_constructed();
            // The row says what the value is; the label is only drawing.
            let label = gtk::Label::builder()
                .accessible_role(gtk::AccessibleRole::Presentation)
                .xalign(0.0)
                .build();
            label.set_parent(&*self.obj());
            *self.label.borrow_mut() = Some(label);
        }

        fn dispose(&self) {
            self.label.take();
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for LinkText {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.parent_snapshot(snapshot);
            let links = self.links.borrow();
            if links.iter().all(|(_, resolved)| *resolved) {
                return;
            }
            let Some(label) = self.label.borrow().clone() else {
                return;
            };
            let obj = self.obj();
            let (ox, oy) = label.layout_offsets();
            let Some(origin) =
                label.compute_point(&*obj, &graphene::Point::new(ox as f32, oy as f32))
            else {
                return;
            };
            let colour = palette::current().unresolved;
            let layout = label.layout();
            for (link, _) in links.iter().filter(|(_, resolved)| !*resolved) {
                for (x1, x2, bottom) in segments(&layout, &link.shown) {
                    let y = origin.y() + bottom - UNDERLINE_RISE;
                    let mut x = origin.x() + x1;
                    let end = origin.x() + x2;
                    while x < end {
                        let w = DASH.min(end - x);
                        snapshot.append_color(&colour, &graphene::Rect::new(x, y, w, 1.0));
                        x += DASH + DASH_GAP;
                    }
                }
            }
        }
    }
}

glib::wrapper! {
    /// A label whose wikilinks are links.
    pub struct LinkText(ObjectSubclass<imp::LinkText>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for LinkText {
    fn default() -> Self {
        Self::new()
    }
}

/// Where `range` (bytes of the layout's text) is drawn, one piece per
/// display line: from x, to x, and the line's bottom, in px from the
/// layout's origin.
fn segments(layout: &pango::Layout, range: &std::ops::Range<usize>) -> Vec<(f32, f32, f32)> {
    let scale = pango::SCALE as f32;
    let (start, end) = (range.start as i32, range.end as i32);
    let mut out = Vec::new();
    let mut it = layout.iter();
    loop {
        if let Some(line) = it.line_readonly() {
            let (a, b) = (line.start_index(), line.start_index() + line.length());
            if a < end && start < b {
                let (_, logical) = it.line_extents();
                let bottom = (logical.y() + logical.height()) as f32 / scale;
                for pair in line.x_ranges(start.max(a), end.min(b)).chunks(2) {
                    if let [x1, x2] = pair {
                        out.push((*x1 as f32 / scale, *x2 as f32 / scale, bottom));
                    }
                }
            }
        }
        if !it.next_line() {
            break;
        }
    }
    out
}

/// The links' colours: the accent as a text colour, and an unresolved link
/// dimmed (ED-07).
fn attributes(links: &[(ValueLink, bool)], p: &Palette) -> pango::AttrList {
    let list = pango::AttrList::new();
    let to16 = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    for (link, resolved) in links {
        let c = if *resolved {
            p.accent_text
        } else {
            p.unresolved
        };
        let (start, end) = (link.shown.start as u32, link.shown.end as u32);
        let mut fg =
            pango::AttrColor::new_foreground(to16(c.red()), to16(c.green()), to16(c.blue()));
        fg.set_start_index(start);
        fg.set_end_index(end);
        list.insert(fg);
        let mut alpha = pango::AttrInt::new_foreground_alpha(to16(c.alpha()));
        alpha.set_start_index(start);
        alpha.set_end_index(end);
        list.insert(alpha);
    }
    list
}

impl LinkText {
    pub fn new() -> Self {
        glib::Object::new()
    }

    pub fn label(&self) -> gtk::Label {
        self.imp()
            .label
            .borrow()
            .clone()
            .expect("built in constructed")
    }

    /// Show `value` with its wikilinks as links. `resolves` says whether a
    /// target names a note.
    pub fn set_value(&self, value: &str, resolves: &dyn Fn(&str) -> bool) {
        let Linked { text, links } = linked(value);
        let links = links
            .into_iter()
            .map(|l| {
                let ok = l.target.is_empty() || resolves(&l.target);
                (l, ok)
            })
            .collect();
        self.show(&text, links);
    }

    /// Show `text` as it is, without links.
    pub fn set_plain(&self, text: &str) {
        self.show(text, Vec::new());
    }

    fn show(&self, text: &str, links: Vec<(ValueLink, bool)>) {
        let label = self.label();
        let same = *self.imp().links.borrow() == links && label.label() == text;
        if !same {
            label.set_attributes(Some(&attributes(&links, &palette::current())));
            label.set_label(text);
            *self.imp().links.borrow_mut() = links;
        }
        self.queue_draw();
    }

    /// LINK-05, THEME-01: what links resolve against, or the palette,
    /// changed.
    pub fn restyle(&self, resolves: &dyn Fn(&str) -> bool) {
        let links: Vec<(ValueLink, bool)> = (self.imp().links.borrow().iter())
            .map(|(l, _)| (l.clone(), l.target.is_empty() || resolves(&l.target)))
            .collect();
        self.label()
            .set_attributes(Some(&attributes(&links, &palette::current())));
        *self.imp().links.borrow_mut() = links;
        self.queue_draw();
    }

    /// The first link shown, for following from the keyboard.
    pub fn first_link(&self) -> Option<ValueLink> {
        self.imp().links.borrow().first().map(|(l, _)| l.clone())
    }

    pub fn has_links(&self) -> bool {
        !self.imp().links.borrow().is_empty()
    }

    /// The byte of the label's text drawn at `x`, `y` (this widget's
    /// coordinates), if a character is drawn there.
    fn index_at(&self, x: f64, y: f64) -> Option<usize> {
        let label = self.label();
        let p = self.compute_point(&label, &graphene::Point::new(x as f32, y as f32))?;
        let (ox, oy) = label.layout_offsets();
        let scale = pango::SCALE as f32;
        let (inside, index, _) = label.layout().xy_to_index(
            ((p.x() - ox as f32) * scale) as i32,
            ((p.y() - oy as f32) * scale) as i32,
        );
        usize::try_from(index).ok().filter(|_| inside)
    }

    /// Whether `x`, `y` (this widget's coordinates) is on the text itself.
    pub fn text_at(&self, x: f64, y: f64) -> bool {
        self.index_at(x, y).is_some()
    }

    /// The link drawn at `x`, `y` (this widget's coordinates).
    pub fn link_at(&self, x: f64, y: f64) -> Option<ValueLink> {
        let imp = self.imp();
        if imp.links.borrow().is_empty() {
            return None;
        }
        let index = self.index_at(x, y)?;
        imp.links
            .borrow()
            .iter()
            .find(|(l, _)| l.shown.contains(&index))
            .map(|(l, _)| l.clone())
    }

    /// ED-10: a click on a link follows it. `follow` gets the link and
    /// whether it opens in a new window (Ctrl+click and middle click,
    /// WIN-01). A press beside a link goes on to the widgets underneath.
    pub fn connect_follow(&self, follow: impl Fn(&ValueLink, bool) + 'static) {
        let click = gtk::GestureClick::new();
        click.set_button(0);
        // Ahead of the field's own click, which starts editing.
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        click.connect_pressed(|g, _, x, y| {
            let Some(me) = g.widget().and_downcast::<LinkText>() else {
                return;
            };
            let button = g.current_button();
            let link = me.link_at(x, y);
            match link {
                Some(link) if button == gdk::BUTTON_PRIMARY || button == gdk::BUTTON_MIDDLE => {
                    g.set_state(gtk::EventSequenceState::Claimed);
                    let ctrl = g
                        .current_event_state()
                        .contains(gdk::ModifierType::CONTROL_MASK);
                    *me.imp().pressed.borrow_mut() = Some((link, button, ctrl, x, y));
                }
                _ => {
                    me.imp().pressed.take();
                }
            }
        });
        click.connect_released(move |g, _, x, y| {
            let Some(me) = g.widget().and_downcast::<LinkText>() else {
                return;
            };
            let Some((link, button, ctrl, px, py)) = me.imp().pressed.take() else {
                return;
            };
            let still = (x - px).hypot(y - py) <= CLICK_SLOP;
            if still && me.link_at(x, y).as_ref() == Some(&link) {
                follow(&link, ctrl || button == gdk::BUTTON_MIDDLE);
            }
        });
        click.connect_cancel(|g, _| {
            if let Some(me) = g.widget().and_downcast::<LinkText>() {
                me.imp().pressed.take();
            }
        });
        self.add_controller(click);
        // The pointer shows a link can be clicked.
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(|m, x, y| {
            if let Some(me) = m.widget().and_downcast::<LinkText>() {
                let over = me.link_at(x, y).is_some();
                me.set_cursor_from_name(over.then_some("pointer"));
            }
        });
        motion.connect_leave(|m| {
            if let Some(w) = m.widget() {
                w.set_cursor_from_name(None);
            }
        });
        self.add_controller(motion);
    }

    /// NAV-06 (§20): a click on the text itself (a tag chip's name) runs
    /// `on_click`, with any button that would follow a link: a tag has no
    /// new-window meaning. A press beside the text goes on to the widgets
    /// underneath (the chip, which takes focus).
    pub fn connect_text_click(&self, on_click: impl Fn() + 'static) {
        let click = gtk::GestureClick::new();
        click.set_button(0);
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let down: std::rc::Rc<std::cell::Cell<Option<(f64, f64)>>> = Default::default();
        let d = down.clone();
        click.connect_pressed(move |g, _, x, y| {
            let Some(me) = g.widget().and_downcast::<LinkText>() else {
                return;
            };
            let button = g.current_button();
            let ours = matches!(button, gdk::BUTTON_PRIMARY | gdk::BUTTON_MIDDLE);
            if ours && me.text_at(x, y) {
                g.set_state(gtk::EventSequenceState::Claimed);
                d.set(Some((x, y)));
            } else {
                d.set(None);
            }
        });
        let d = down.clone();
        click.connect_released(move |g, n_press, x, y| {
            let Some(me) = g.widget().and_downcast::<LinkText>() else {
                return;
            };
            let Some((px, py)) = d.take() else { return };
            // The second click of a double click opens nothing more.
            if n_press == 1 && (x - px).hypot(y - py) <= CLICK_SLOP && me.text_at(x, y) {
                on_click();
            }
        });
        click.connect_cancel(move |_, _| down.set(None));
        self.add_controller(click);
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(|m, x, y| {
            if let Some(me) = m.widget().and_downcast::<LinkText>() {
                me.set_cursor_from_name(me.text_at(x, y).then_some("pointer"));
            }
        });
        motion.connect_leave(|m| {
            if let Some(w) = m.widget() {
                w.set_cursor_from_name(None);
            }
        });
        self.add_controller(motion);
    }
}
