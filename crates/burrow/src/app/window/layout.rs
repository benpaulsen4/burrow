//! WIN-04: the window's width classes, from its breakpoints, and the pages
//! and focus that follow them.

use super::*;

/// WIN-04: below this width the sidebar and the note are separate pages
/// (G1, G3).
pub(super) const NARROW_SP: f64 = 600.0;
/// WIN-04: below this width backlinks open in a bottom sheet (G5) and the
/// properties block folds to its summary row (G1).
pub(super) const COMPACT_SP: f64 = 500.0;

/// WIN-04: the breakpoint for widths under `sp`. As it applies or goes it
/// sets its half of `layout` (`set`) and sends `WinMsg::Layout`. With
/// `split`, it also collapses the split view as it applies, before the next
/// frame, and libadwaita restores it as it goes.
///
/// The 600 sp breakpoint is the window's; the 500 sp one is a breakpoint
/// bin's inside it. A window applies only one breakpoint at a time, and two
/// on the window would hand over at 500 sp, expanding the split view for a
/// moment, which moves the note page and loses the focus.
pub(super) fn breakpoint(
    sp: f64,
    set: fn(&LayoutCells, bool),
    split: Option<&adw::NavigationSplitView>,
    layout: &Rc<LayoutCells>,
    sender: &ComponentSender<NoteWindow>,
) -> adw::Breakpoint {
    let bp = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        sp,
        adw::LengthUnit::Sp,
    ));
    if let Some(split) = split {
        bp.add_setter(split, "collapsed", Some(&true.to_value()));
    }
    // The 500 sp bin's breakpoint drops the focus inside the bin (to the
    // bottom sheet's own handle) as it applies or goes. The focus is still
    // in place here: note it, and `layout_changed` gives it back.
    let keep_focus = split.is_none();
    for applied in [true, false] {
        let (l, s) = (layout.clone(), sender.input_sender().clone());
        let on = move |_: &adw::Breakpoint| {
            if keep_focus {
                l.note_focus();
            }
            set(&l, applied);
            s.send(WinMsg::Layout).ok();
        };
        if applied {
            bp.connect_apply(on);
        } else {
            bp.connect_unapply(on);
        }
    }
    bp
}

/// WIN-04: what the breakpoints say, set as they apply, so `view!` never
/// sees a stale value.
#[derive(Debug)]
pub struct LayoutCells {
    narrow: Cell<bool>,
    compact: Cell<bool>,
    /// The window whose breakpoints these are. Weak: the window owns them.
    window: glib::WeakRef<gtk::Window>,
    /// The focus as the 500 sp breakpoint applied or went, to give back.
    focus: RefCell<Option<glib::WeakRef<gtk::Widget>>>,
}

impl LayoutCells {
    pub(super) fn new(window: &impl IsA<gtk::Window>) -> Self {
        LayoutCells {
            narrow: Cell::new(false),
            compact: Cell::new(false),
            window: window.upcast_ref::<gtk::Window>().downgrade(),
            focus: RefCell::new(None),
        }
    }

    /// Note this window's focus, active or not: a window that isn't active
    /// crosses a breakpoint too (restored narrow, or resized by a tiling
    /// extension). The first one noted holds until `take_focus`.
    pub(super) fn note_focus(&self) {
        if self.focus.borrow().is_some() {
            return;
        }
        let focus = self
            .window
            .upgrade()
            .and_then(|w| gtk::prelude::GtkWindowExt::focus(&w));
        *self.focus.borrow_mut() = focus.map(|f| f.downgrade());
    }

    pub(super) fn take_focus(&self) -> Option<gtk::Widget> {
        self.focus.take().and_then(|w| w.upgrade())
    }

    pub(super) fn set_narrow(&self, on: bool) {
        self.narrow.set(on);
    }

    pub(super) fn set_compact(&self, on: bool) {
        self.compact.set(on);
    }

    /// The window's width class now.
    pub fn get(&self) -> Layout {
        if self.compact.get() {
            Layout::Compact
        } else if self.narrow.get() {
            Layout::Narrow
        } else {
            Layout::Wide
        }
    }
}

/// WIN-04: the window's width class, from its breakpoints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// 600 sp and wider: the sidebar beside the note (or hidden with F9).
    #[default]
    Wide,
    /// Below 600 sp: the sidebar and the note are separate pages (G1, G3).
    Narrow,
    /// Below 500 sp: pages, and the backlinks sheet (G5) and the properties
    /// summary row (G1).
    Compact,
}

impl Layout {
    pub(super) fn paged(self) -> bool {
        self != Layout::Wide
    }
}

impl NoteWindow {
    /// F9: a narrow window switches pages; a wide one shows or hides its
    /// sidebar (§20).
    pub(super) fn toggle_sidebar(&mut self, root: &adw::ApplicationWindow) {
        if self.narrow() {
            self.want_content = Some(!self.split.shows_content());
        } else {
            self.set_sidebar_shown(!self.sidebar_shown, root);
        }
    }

    /// Runs once the widgets have caught up with the model.
    pub(super) fn after_update(&mut self, root: &adw::ApplicationWindow) {
        // Only when it differs: set_title notifies even for the same text.
        if root.title().as_deref() != Some(self.title.as_str()) {
            root.set_title(Some(&self.title));
        }
        let focus = std::mem::replace(&mut self.focus, PendingFocus::None);
        // WIN-04: the focus the 500 sp breakpoint dropped goes back, if
        // nothing else wants it.
        if let Some(w) = self.refocus.take()
            && focus == PendingFocus::None
        {
            let s = self.tx.clone();
            give_back_focus(root, &w, move || {
                s.send(WinMsg::FocusFallback).ok();
            });
        }
        // WIN-04 (§20): a narrow window's note page may be off screen. Its
        // editor never takes the focus then: what was typed would go into a
        // note the user can't see, and be saved. The sidebar page keeps the
        // focus it has, or its list takes it.
        if focus != PendingFocus::None && self.narrow() && !self.split.shows_content() {
            self.focus_sidebar_page(root);
            return;
        }
        if let Some(p) = self.shown.borrow().as_ref() {
            match focus {
                PendingFocus::None => {}
                PendingFocus::Body => p.grab_focus(),
                PendingFocus::Title => {
                    p.header().title().grab_focus();
                    p.header().title().select_region(0, -1);
                }
            }
        }
    }

    /// WIN-04: the focus the 500 sp breakpoint dropped couldn't go back
    /// (its widget stayed off screen: the summary row as the window widened,
    /// a page that went). If nothing has taken it since, the shown page's
    /// own focus takes it: a narrow window's sidebar page as
    /// `focus_sidebar_page` says, else the note's body (only while the note
    /// page is on screen, §20), else the tree.
    pub(super) fn focus_fallback(&self, root: &adw::ApplicationWindow) {
        if self.closed || !focus_dropped(root) {
            return;
        }
        if self.narrow() && !self.split.shows_content() {
            self.focus_sidebar_page(root);
            return;
        }
        let note_shown = self.split.content().is_some_and(|p| p.is_mapped());
        match self.shown.borrow().as_ref() {
            Some(p) if note_shown => p.grab_focus(),
            _ => {
                self.sidebar.grab_focus();
            }
        }
    }

    /// WIN-04: the focus for a narrow window's sidebar page, which shows.
    /// A focused widget on it stays (the quick switcher gives the focus back
    /// where it was); else the tree, or the search or tag page's first stop.
    pub(super) fn focus_sidebar_page(&self, root: &adw::ApplicationWindow) {
        let page = self.split.sidebar();
        let kept = gtk::prelude::GtkWindowExt::focus(root)
            .is_some_and(|f| f.is_mapped() && page.as_ref().is_some_and(|p| f.is_ancestor(p)));
        if kept {
            return;
        }
        self.side.focus_page(&self.sidebar);
    }

    /// F9 in a wide window. The widgets follow `sidebar_shown`; a back
    /// button would open the sidebar full-width (that is the narrow layout,
    /// WIN-04), so the toggle stands in for it, and the content page shows
    /// again (`update_with_view`).
    pub(super) fn set_sidebar_shown(&mut self, shown: bool, root: &adw::ApplicationWindow) {
        self.sidebar_shown = shown;
        self.want_content = Some(true);
        self.vault
            .set_window_geometry(self.id, root.default_size(), shown);
    }

    /// WIN-04: a note was picked (the tree, the switcher, search, the tag
    /// filter, a link, history) or its title asked for: a narrow window
    /// shows the note page. A wide one has the note in view already.
    pub(super) fn show_note_page(&mut self) {
        self.want_content = Some(true);
    }

    /// A narrow window shows its note page now, before something on it takes
    /// the focus in this update (find in note). A note must be shown.
    pub(super) fn reveal_note_page(&mut self) {
        if self.narrow() && self.shown.borrow().is_some() && !self.split.shows_content() {
            self.split.set_show_content(true);
        }
    }

    /// The search or the tag filter opens: the sidebar shows. A narrow
    /// window shows its sidebar page and leaves the wide choice alone; a
    /// wide one shows its sidebar if F9 hid it.
    pub(super) fn reveal_sidebar(&mut self, root: &adw::ApplicationWindow) {
        if self.narrow() {
            self.want_content = Some(false);
        } else if !self.sidebar_shown {
            self.set_sidebar_shown(true, root);
        }
    }

    /// WIN-04: the window crossed a breakpoint (§20).
    /// - Crossing 600 sp: narrowing shows the note page if a note is open,
    ///   else the sidebar page; that is also what a window opened narrow
    ///   shows, as its breakpoint applies once it has a size. Widening goes
    ///   back to the wide choice: with the sidebar hidden, the note fills the
    ///   window again.
    /// - Crossing 500 sp: the backlinks and the properties block follow.
    pub(super) fn layout_changed(&mut self) {
        let (now, before) = (self.layout.get(), self.acted);
        // Given back in `after_update`, once the pages are settled.
        if let Some(lost) = self.layout.take_focus() {
            self.refocus = Some(lost);
        }
        if now == before {
            return;
        }
        self.acted = now;
        if now.paged() != before.paged() {
            self.want_content = Some(!now.paged() || self.shown.borrow().is_some());
        }
        let compact = now == Layout::Compact;
        if compact != (before == Layout::Compact) {
            if let Some(p) = self.shown.borrow().as_ref() {
                p.set_compact(compact, self.refocus.as_ref());
            }
            self.backlinks
                .sender()
                .send(backlinks::Msg::Compact(compact))
                .ok();
        }
    }

    /// The window is below 600 sp: separate pages.
    pub(super) fn narrow(&self) -> bool {
        self.layout.get().paged()
    }
}

/// How many frames `give_back_focus` waits for its widget to be on screen.
const REFOCUS_FRAMES: u32 = 10;

/// WIN-04: as the 500 sp breakpoint bin applies a breakpoint, it unmaps its
/// contents for a frame, and the focus falls to the bottom sheet's handle.
/// Once `w` is mapped again, it takes the focus back, unless something
/// else has taken it meanwhile. If `w` is still off screen after
/// `REFOCUS_FRAMES` frames (the summary row as the window widened, a page
/// that went, C1), `fallback` runs instead.
fn give_back_focus(root: &adw::ApplicationWindow, w: &gtk::Widget, fallback: impl Fn() + 'static) {
    let (weak, win) = (w.downgrade(), root.downgrade());
    let frames = Cell::new(0);
    root.add_tick_callback(move |_, _| {
        frames.set(frames.get() + 1);
        let Some(win) = win.upgrade() else {
            return glib::ControlFlow::Break;
        };
        match weak.upgrade() {
            Some(w) if w.is_mapped() => {
                if focus_dropped(&win) {
                    w.grab_focus();
                }
            }
            _ if frames.get() < REFOCUS_FRAMES => return glib::ControlFlow::Continue,
            _ => fallback(),
        }
        glib::ControlFlow::Break
    });
}

/// The window's focus was dropped: none, or the bottom sheet's handle (a
/// gizmo) where the breakpoint bin left it.
fn focus_dropped(win: &adw::ApplicationWindow) -> bool {
    gtk::prelude::GtkWindowExt::focus(win).is_none_or(|f| f.type_().name() == "AdwGizmo")
}
