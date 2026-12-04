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

use crate::i18n::{gettext, gettext_f};
use burrow_core::title::is_forbidden_char;
use relm4::gtk::{self, glib, prelude::*, subclass::prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Space above the title, and between the header and the first body line.
pub const HEADER_TOP: i32 = 40;
pub const HEADER_GAP: i32 = 16;

/// How long the faint Add property row stays after the pointer and the
/// focus have left the header.
const ACTIVE_LINGER: std::time::Duration = std::time::Duration::from_millis(250);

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

/// What the title field asks for (NOTE-01).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TitleEvent {
    /// The field took focus: the window reads the folder's names once for
    /// the session.
    Entered,
    /// Characters were refused (NOTE-04): the window shows a toast too.
    Refused(String),
    /// The text changed: the window checks it against the folder's notes.
    Typing(String),
    /// Enter (`explicit`), or focus leaving the field.
    Commit { text: String, explicit: bool },
}

/// The width the header gets: the view's width less its margins, or `None`
/// while the view has none (an unallocated view is 0 wide, and measuring the
/// header at 1 px wraps it to a huge height).
fn header_width(view: i32, left: i32, right: i32) -> Option<i32> {
    let w = view - left - right;
    (w > 0).then_some(w)
}

/// `text` without the characters a title can't hold, and those characters
/// (each once, in the order they appear).
pub fn strip_forbidden(text: &str) -> (String, Vec<char>) {
    let mut refused = Vec::new();
    let clean = text
        .chars()
        .filter(|&c| {
            let bad = is_forbidden_char(c);
            if bad && !refused.contains(&c) {
                refused.push(c);
            }
            !bad
        })
        .collect();
    (clean, refused)
}

/// The message for refused characters (NOTE-04): the tooltip and the toast.
fn refused_message(refused: &[char]) -> String {
    let names: Vec<String> = refused
        .iter()
        .map(|c| {
            if c.is_control() {
                gettext("line break")
            } else {
                c.to_string()
            }
        })
        .collect();
    gettext_f(
        "“{char}” can't be used in a note title",
        &[("char", &names.join(" "))],
    )
}

type TitleHandler = Rc<dyn Fn(TitleEvent)>;

/// The title field's own state.
#[derive(Default)]
struct TitleState {
    /// The stem the file has now: Esc and a refused commit go back to it.
    shown: RefCell<String>,
    /// The text is being set by the program, not typed.
    programmatic: Cell<bool>,
    /// The field has focus, so the user may be mid-edit.
    editing: Cell<bool>,
    /// A refused paste is being inserted without its bad characters: the
    /// tooltip that explains it stays.
    keep_tooltip: Cell<bool>,
    /// The field is in its error state, with the tooltip.
    error: Cell<bool>,
    on_event: RefCell<Option<TitleHandler>>,
}

impl TitleState {
    fn emit(&self, ev: TitleEvent) {
        let f = self.on_event.borrow().clone();
        if let Some(f) = f {
            f(ev);
        }
    }
}

/// Put the field back to the stem the file has, without a `Typing` event.
fn revert(title: &gtk::Entry, st: &TitleState) {
    st.programmatic.set(true);
    title.set_text(&st.shown.borrow());
    st.programmatic.set(false);
    title.set_tooltip_text(None);
    if st.error.get() {
        title.remove_css_class("error");
        st.error.set(false);
        mark_invalid(title, None);
    }
}

/// The error state for assistive technology: invalid, with the reason as
/// its description (NOTE-04). `None` clears both.
fn mark_invalid(title: &gtk::Entry, reason: Option<&str>) {
    let state = if reason.is_some() {
        gtk::AccessibleInvalidState::True
    } else {
        gtk::AccessibleInvalidState::False
    };
    title.update_state(&[gtk::accessible::State::Invalid(state)]);
    title.update_property(&[gtk::accessible::Property::Description(reason.unwrap_or(""))]);
}

/// The overlay holding the scrolled editor and the header above it.
#[derive(Clone)]
pub struct NoteHeader {
    overlay: gtk::Overlay,
    header: HeaderBox,
    title: gtk::Entry,
    state: Rc<TitleState>,
    view: gtk::TextView,
    adjustment: gtk::Adjustment,
    /// The top margin the view has, or is about to get.
    reserved: Rc<Cell<i32>>,
    /// Told when the pointer or focus enters or leaves the header.
    on_active: ActiveHandler,
    /// What kind of front matter the note had when the pane was last told
    /// (`sync_top_margin_for`); `None` until the first time, at the load.
    front_kind: Rc<Cell<Option<FrontKind>>>,
}

/// The kinds of front matter that change the header's shape: a block,
/// front matter shown as text (not valid, PROP-06), or none.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FrontKind {
    Block,
    Text,
    None,
}

/// Where "the header is active" goes.
type ActiveHandler = Rc<RefCell<Option<Rc<dyn Fn(bool)>>>>;

/// How much room the text leaves above it for a header `height` tall.
fn reserved_height(height: i32) -> i32 {
    HEADER_TOP + height + HEADER_GAP
}

/// The text column's left edge: the view's own left margin, except that
/// Burrow's view moves that margin in for the empty last line when it's code
/// (B1), so it's asked for its column instead.
fn column_left(view: &gtk::TextView) -> i32 {
    match view.downcast_ref::<crate::editor::view::LiveView>() {
        Some(v) => v.column_margin(),
        None => view.left_margin(),
    }
}

/// Give `view` the top margin `header` needs now (see `set_margin_keeping_view`).
fn sync_margin(
    view: &gtk::TextView,
    adj: &gtk::Adjustment,
    header: &impl IsA<gtk::Widget>,
    reserved: &Cell<i32>,
    keep_header: bool,
) {
    let Some(width) = header_width(view.width(), column_left(view), view.right_margin()) else {
        return;
    };
    let (_, height, _, _) = header.measure(gtk::Orientation::Vertical, width);
    let want = reserved_height(height);
    let was = view.top_margin();
    reserved.set(want);
    if was == want {
        return;
    }
    set_margin_keeping_view(view, adj, was, want, keep_header);
}

/// Give `view` the top margin `want` (it has `was`). A scrolled view keeps
/// its text where it is. With `keep_header` and the header in view (the
/// view scrolled less than the margin, or at the top), the scroll position
/// stays instead, so the title doesn't move.
///
/// §6.1 G20: a top margin change makes GtkTextView measure every line
/// again, and while it does it keeps the line it last saw at the top in
/// place. With text at the top that is what is wanted. With the header
/// there it isn't: a hidden line has no height, so with hidden front matter
/// the line GTK keeps is the first body line, even at the very top, and
/// when the front matter shows (Show Markdown Syntax hides the block, so
/// the margin shrinks as it shows) the view moves down by its height. A note
/// longer than the window scrolls; on a shorter one the adjustment can't
/// follow, so the text draws out of step with the scroll position, under
/// the header. So the position is put back once GTK has measured the lines,
/// and the view resynced from the adjustment.
fn set_margin_keeping_view(
    view: &gtk::TextView,
    adj: &gtk::Adjustment,
    was: i32,
    want: i32,
    keep_header: bool,
) {
    let value = adj.value();
    view.set_top_margin(want);
    if !(keep_header && value < f64::from(was)) {
        if value > 0.0 {
            put_value(adj, value + f64::from(want - was));
        }
        return;
    }
    // Scrolled into the block, the view shows the text's start at most.
    let target = value.min(f64::from(want));
    put_value(adj, target);
    // §6.1 G9: GTK measures the lines from idles that outrank this one.
    // Only while the view is still in a window: a note switched away from
    // in between leaves the adjustment behind with the freed view's handler
    // on it, and resyncing it then aborts in GTK (`quantize_value`; found by
    // the accessibility audit, ED-23).
    let (adj, view) = (adj.downgrade(), view.downgrade());
    glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
        if let (Some(adj), Some(view)) = (adj.upgrade(), view.upgrade())
            && view.root().is_some()
        {
            put_value(&adj, target);
        }
        glib::ControlFlow::Break
    });
}

/// How fast a touchpad flick over the header slows down: GtkScrolledWindow's
/// friction, so it coasts as the text does.
const FLICK_FRICTION: f64 = 4.0;

/// ED-24: the header is the overlay's child, beside the scrolled window, not
/// in it, so a wheel or touchpad scroll over it (the title, the properties
/// block) never reached the scrolled window, and nothing moved. Nothing in
/// the header scrolls itself (no spin button, no scrolled list), so it
/// scrolls the note's adjustment the way GtkScrolledWindow would: a wheel
/// click by `page_size^(2/3)`, touchpad deltas in pixels, and a flick
/// coasting to a stop. It runs in the bubble phase, after any widget under
/// the pointer, and leaves alone scrolls from a popover (its own surface).
fn scroll_over_header(header: &HeaderBox, adj: &gtk::Adjustment) {
    use gtk::EventControllerScrollFlags as F;
    let scroll = gtk::EventControllerScroll::new(F::VERTICAL | F::KINETIC);
    let flick: Rc<RefCell<Option<gtk::TickCallbackId>>> = Rc::default();
    let stop = {
        let flick = flick.clone();
        move || {
            if let Some(id) = flick.borrow_mut().take() {
                id.remove();
            }
        }
    };
    let s = stop.clone();
    scroll.connect_scroll_begin(move |_| s());
    // Weak: the adjustment belongs to the scroller, which outlives nothing
    // here (M3 spike findings §6).
    let (a, h) = (adj.downgrade(), header.downgrade());
    let s = stop.clone();
    scroll.connect_scroll(move |c, _, dy| {
        let (Some(a), Some(h)) = (a.upgrade(), h.upgrade()) else {
            return glib::Propagation::Proceed;
        };
        let own = h.native().map(|n| n.surface());
        if c.current_event().map(|e| e.surface()) != own {
            return glib::Propagation::Proceed;
        }
        s();
        let step = if c.unit() == gtk::gdk::ScrollUnit::Wheel {
            a.page_size().powf(2.0 / 3.0)
        } else {
            1.0
        };
        scroll_to(&a, a.value() + dy * step);
        glib::Propagation::Stop
    });
    let (a, h) = (adj.downgrade(), header.downgrade());
    scroll.connect_decelerate(move |c, _, vy| {
        let (Some(adj), Some(h)) = (a.upgrade(), h.upgrade()) else {
            return;
        };
        stop();
        let v = if c.unit() == gtk::gdk::ScrollUnit::Wheel {
            vy * adj.page_size().powf(2.0 / 3.0)
        } else {
            vy
        };
        let (from, start) = (adj.value(), Cell::new(None::<i64>));
        let (a, done) = (adj.downgrade(), flick.clone());
        let id = h.add_tick_callback(move |_, clock| {
            let Some(a) = a.upgrade() else {
                done.borrow_mut().take();
                return glib::ControlFlow::Break;
            };
            let now = clock.frame_time();
            let t = (now - *start.get().get_or_insert(now)) as f64 / 1e6;
            let decay = (-FLICK_FRICTION * t).exp();
            let to = from + v / FLICK_FRICTION * (1.0 - decay);
            let moved = scroll_to(&a, to);
            if moved && (v * decay).abs() > 1.0 {
                glib::ControlFlow::Continue
            } else {
                // Ended: there is nothing left for `stop` to remove.
                done.borrow_mut().take();
                glib::ControlFlow::Break
            }
        });
        *flick.borrow_mut() = Some(id);
    });
    header.add_controller(scroll);
}

/// Scroll to `value`, within the adjustment's range. Returns false at an end.
fn scroll_to(adj: &gtk::Adjustment, value: f64) -> bool {
    let max = (adj.upper() - adj.page_size()).max(adj.lower());
    let v = value.clamp(adj.lower(), max);
    adj.set_value(v);
    v == value
}

/// Scroll to `value`, and resync the view even if the adjustment has it
/// already (§6.1 G20).
fn put_value(adj: &gtk::Adjustment, value: f64) {
    // The view sets the real upper bound at its next allocation.
    adj.set_upper(adj.upper().max(value + adj.page_size()));
    if (adj.value() - value).abs() < 0.5 {
        // An unchanged value notifies nobody, and the view stays out of step.
        adj.emit_by_name::<()>("value-changed", &[]);
    } else {
        adj.set_value(value);
    }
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
        // ED-23: the entry has no visible label; a screen reader names it.
        title.update_property(&[gtk::accessible::Property::Label(&gettext("Note Title"))]);
        let state = Rc::new(TitleState::default());
        // §6.1 G13: focus leaving the title drops its selection (keeping the cursor),
        // or the unfocused GtkText draws it as a grey box. Shift+Tab into
        // the title selects all of it, so this is easy to hit (ED-24).
        let focus = gtk::EventControllerFocus::new();
        // Weak: the controller belongs to the title (M3 spike findings §6).
        let t = title.downgrade();
        let st = state.clone();
        focus.connect_enter(move |_| {
            st.editing.set(true);
            st.emit(TitleEvent::Entered);
        });
        let st = state.clone();
        focus.connect_leave(move |_| {
            st.editing.set(false);
            let Some(t) = t.upgrade() else { return };
            let pos = t.position();
            t.select_region(pos, pos);
            if !st.error.get() {
                t.set_tooltip_text(None);
            }
            // NOTE-01: focus leaving commits.
            let text = t.text().to_string();
            if text != *st.shown.borrow() {
                st.emit(TitleEvent::Commit {
                    text,
                    explicit: false,
                });
            }
        });
        title.add_controller(focus);

        // NOTE-04: forbidden characters are refused as you type. GtkEntry
        // delegates to a GtkText, which is where the signal runs.
        if let Some(delegate) = title.delegate() {
            let (t, st) = (title.downgrade(), state.clone());
            delegate.connect_insert_text(move |ed, text, pos| {
                if st.programmatic.get() {
                    return;
                }
                let (clean, refused) = strip_forbidden(text);
                if refused.is_empty() {
                    return;
                }
                ed.stop_signal_emission_by_name("insert-text");
                if !clean.is_empty() {
                    // The `changed` this causes isn't the user moving on.
                    st.keep_tooltip.set(true);
                    ed.insert_text(&clean, pos);
                }
                let msg = refused_message(&refused);
                // The toast is for keyboard and screen-reader users, so it
                // shows even where the tooltip can't (error state).
                st.emit(TitleEvent::Refused(msg.clone()));
                let Some(t) = t.upgrade() else { return };
                if st.error.get() {
                    return;
                }
                t.set_tooltip_text(Some(&msg));
                t.trigger_tooltip_query();
            });
        }
        let st = state.clone();
        title.connect_changed(move |t| {
            if st.programmatic.get() {
                return;
            }
            // A refusal's tooltip stays until the next edit.
            if !st.keep_tooltip.take() && !st.error.get() {
                t.set_tooltip_text(None);
            }
            st.emit(TitleEvent::Typing(t.text().to_string()));
        });
        // Enter commits.
        let st = state.clone();
        title.connect_activate(move |t| {
            st.emit(TitleEvent::Commit {
                text: t.text().to_string(),
                explicit: true,
            });
        });
        // Esc reverts and hands the focus to the body.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (st, t, body) = (state.clone(), title.downgrade(), view.downgrade());
        keys.connect_key_pressed(move |_, key, _, mods| {
            if key != gtk::gdk::Key::Escape
                || mods.intersects(gtk::accelerator_get_default_mod_mask())
            {
                return glib::Propagation::Proceed;
            }
            if let Some(t) = t.upgrade() {
                revert(&t, &st);
            }
            if let Some(b) = body.upgrade() {
                b.grab_focus();
            }
            glib::Propagation::Stop
        });
        title.add_controller(keys);
        header.append(&title);
        header.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        overlay.add_overlay(&header);

        let reserved = Rc::new(Cell::new(-1));
        let adj = scroller.vadjustment();
        scroll_over_header(&header, &adj);
        let (v, a, r) = (view.clone(), adj.clone(), reserved.clone());
        overlay.connect_get_child_position(move |_, child| {
            let x = column_left(&v);
            let avail = header_width(v.width(), x, v.right_margin());
            let width = avail.unwrap_or(1);
            // Before the view has a width the header can't be measured at
            // one: measure it unconstrained, and don't reserve room yet.
            let (_, height, _, _) = child.measure(gtk::Orientation::Vertical, avail.unwrap_or(-1));
            let want = reserved_height(height);
            if avail.is_some() && r.get() != want {
                r.set(want);
                // Changing the margin re-lays out the view; never do that from
                // inside an allocation. §6.1 G17: the note's text loads in the
                // first frame's `after-paint`, right after this allocation, and
                // GTK then validates its lines from idles that outrank the
                // default idle priority (for seconds on a huge note). At
                // `HIGH_IDLE` the margin lands before those and before the
                // next frame, so the text never paints under the header.
                let v = v.clone();
                glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
                    v.set_top_margin(want);
                    glib::ControlFlow::Break
                });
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
        // PROP-01: a note with no properties shows its faint Add property row
        // while the pointer or the focus is anywhere in the header. It
        // shows at once and goes after a moment: showing it changes the
        // header's size, which makes GTK re-check what the pointer is over,
        // and the row would flicker. The row takes room (Ben, §20), so the
        // margin follows at once: the frame that shows the row never paints
        // it over the text, and the top of the view stays (§6.1 G20).
        let on_active: ActiveHandler = Rc::default();
        let (cb, was) = (on_active.clone(), Cell::new(false));
        let pending: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
        // Weak: the header lives in the overlay that holds the view.
        let (wv, wa, r) = (view.downgrade(), adj.downgrade(), reserved.clone());
        let resync: Rc<dyn Fn(&HeaderBox)> = Rc::new(move |h| {
            if let (Some(v), Some(a)) = (wv.upgrade(), wa.upgrade()) {
                sync_margin(&v, &a, h, &r, true);
            }
        });
        header.connect_state_flags_changed(move |h, _| {
            let flags = h.state_flags();
            let now = flags.intersects(gtk::StateFlags::PRELIGHT | gtk::StateFlags::FOCUS_WITHIN);
            if was.replace(now) == now {
                return;
            }
            if let Some(id) = pending.take() {
                id.remove();
            }
            if now {
                let f = cb.borrow().clone();
                if let Some(f) = f {
                    f(true);
                    resync(h);
                }
                return;
            }
            let (cb, slot, resync) = (cb.clone(), pending.clone(), resync.clone());
            let h = h.downgrade();
            let id = glib::timeout_add_local_once(ACTIVE_LINGER, move || {
                slot.take();
                let f = cb.borrow().clone();
                if let (Some(f), Some(h)) = (f, h.upgrade()) {
                    f(false);
                    resync(&h);
                }
            });
            *pending.borrow_mut() = Some(id);
        });
        Self {
            overlay,
            header,
            title,
            state,
            view,
            adjustment: adj,
            reserved,
            on_active,
            front_kind: Rc::default(),
        }
    }

    /// The header's height changed outside an allocation (the properties
    /// block): reserve its room now, so the frame that shows the new height
    /// never paints text under the header (ED-24). A scrolled view keeps its
    /// text where it is. Before the view has a width, the allocation does this.
    pub fn sync_top_margin(&self) {
        self.sync_margin(false);
    }

    /// `sync_top_margin` after Show Markdown Syntax was switched (ED-06),
    /// which shows or hides the front matter's lines as the block hides or
    /// shows: what is at the top of the view stays there, the header (at
    /// the top of the note, the top) or the text's first line (§6.1 G20).
    pub fn sync_top_margin_after_raw_switch(&self) {
        self.sync_margin(true);
    }

    /// `sync_top_margin` after the editor said what the front matter is now
    /// (PROP-01, PROP-06). When its kind changed since the load (a block
    /// that turned invalid, by an undo say, or the reverse), the front
    /// matter's lines showed or hid as the block went or came: that is the
    /// Show Markdown Syntax case, and the top of the view stays (§6.1 G20).
    /// The first time (the load) and edits to a block's rows sync plainly.
    pub fn sync_top_margin_for(&self, parsed: &burrow_core::frontmatter::Parsed) {
        use burrow_core::frontmatter::Parsed;
        let kind = match parsed {
            Parsed::Block(_) => FrontKind::Block,
            Parsed::Invalid { .. } => FrontKind::Text,
            Parsed::None => FrontKind::None,
        };
        let was = self.front_kind.replace(Some(kind));
        self.sync_margin(was.is_some_and(|w| w != kind));
    }

    fn sync_margin(&self, keep_header: bool) {
        sync_margin(
            &self.view,
            &self.adjustment,
            &self.header,
            &self.reserved,
            keep_header,
        );
    }

    /// Where "the header is hovered or has focus" goes (one handler).
    pub fn connect_active(&self, f: impl Fn(bool) + 'static) {
        *self.on_active.borrow_mut() = Some(Rc::new(f));
    }

    /// Where `TitleEvent`s go (one handler).
    pub fn connect_title(&self, f: impl Fn(TitleEvent) + 'static) {
        *self.state.on_event.borrow_mut() = Some(Rc::new(f));
    }

    /// Show `stem` as the note's title (NOTE-01); `auto` while it follows
    /// the first line, in the faint colour (NOTE-03, board A3). A field the
    /// user is typing in keeps their text, but its revert target moves.
    pub fn set_title(&self, stem: &str, auto: bool) {
        *self.state.shown.borrow_mut() = stem.to_string();
        if auto {
            self.title.add_css_class("dim-label");
        } else {
            self.title.remove_css_class("dim-label");
        }
        if self.state.editing.get() && self.title.text() != stem {
            return;
        }
        self.state.programmatic.set(true);
        self.title.set_text(stem);
        self.state.programmatic.set(false);
        self.set_error(None);
        self.title.set_tooltip_text(None);
    }

    /// NOTE-04: the error state with its tooltip, or back to normal.
    pub fn set_error(&self, message: Option<&str>) {
        match message {
            Some(m) => {
                self.title.add_css_class("error");
                self.title.set_tooltip_text(Some(m));
                self.state.error.set(true);
                mark_invalid(&self.title, Some(m));
            }
            None if self.state.error.get() => {
                self.title.remove_css_class("error");
                self.title.set_tooltip_text(None);
                self.state.error.set(false);
                mark_invalid(&self.title, None);
            }
            None => {}
        }
    }

    /// Put the field back to the note's title.
    pub fn revert(&self) {
        revert(&self.title, &self.state);
    }

    /// How far the body's first line starts below the header's bottom edge,
    /// in pixels (negative: the text paints under the header). For the
    /// developer trace (`BURROW_TRACE_OPEN=1`) and its checks.
    pub fn text_clearance(overlay: &gtk::Overlay) -> Option<i32> {
        let view = overlay
            .child()?
            .downcast::<gtk::ScrolledWindow>()
            .ok()?
            .child()?
            .downcast::<gtk::TextView>()
            .ok()?;
        let mut header = overlay.first_child();
        while let Some(h) = &header {
            if h.has_css_class("note-header") {
                break;
            }
            header = h.next_sibling();
        }
        let bottom = header?.compute_bounds(overlay)?.bottom_right().y();
        let (line_y, _) = view.line_yrange(&view.buffer().start_iter());
        let (_, y) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, line_y);
        let top = view
            .compute_point(overlay, &gtk::graphene::Point::new(0.0, y as f32))?
            .y();
        Some((top - bottom).round() as i32)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_header_width_before_the_view_has_one() {
        assert_eq!(header_width(0, 0, 0), None);
        assert_eq!(header_width(0, 48, 48), None);
        assert_eq!(header_width(96, 48, 48), None);
        assert_eq!(header_width(500, 48, 48), Some(404));
    }

    #[test]
    fn forbidden_characters_are_stripped_and_named_once() {
        let (clean, refused) = strip_forbidden("a/b:c/d");
        assert_eq!(clean, "abcd");
        assert_eq!(refused, ['/', ':']);
        let (clean, refused) = strip_forbidden("Plain title");
        assert_eq!(clean, "Plain title");
        assert!(refused.is_empty());
        // Line breaks (a paste) go too.
        assert_eq!(strip_forbidden("one\ntwo"), ("onetwo".into(), vec!['\n']));
    }
}
