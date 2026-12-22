//! Links in the editor (spec ED-07, ED-10, ED-11, LINK-01): which wikilinks
//! don't resolve, what a click or Alt+Enter on a link or a tag asks for,
//! and where `#Heading` is.
//!
//! The editor stays testable without the app: it asks a resolver callback
//! whether a wikilink resolves and where an image is, and reports a followed
//! link through a handler. The window pane supplies all three from the
//! vault's index (`app/window/pane.rs`).
//!
//! Clicks are hit-tested against the links' and tags' own display rectangles
//! (`LiveView::pill_segments`, which uses cursor locations; a tag's pill
//! padding counts as the tag), never with `get_iter_at_location` (§6.1 G1,
//! G2).

use super::images::{self, Located};
use super::view::{pill_pad_x, pill_pad_y};
use super::{Inner, LiveEditor, to_pos};
use burrow_core::markdown::{
    Cursor, ImageSource, LineSpan, LinkKind, LinkRef, PillKind, Pos, Range, TagRef, merge_spans,
};
use relm4::gtk::{self, gdk, prelude::*};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// Whether a wikilink's target is a note (ED-07: unresolved ones are dimmed
/// with a dashed underline).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Resolved,
    Unresolved,
}

/// Is this wikilink resolved? Asked for wikilinks only, and once per target
/// until `LiveEditor::links_changed`. Before the vault's index is built the
/// answer is always `Resolved` (VLT-07).
pub type LinkResolver = Box<dyn Fn(&LinkRef) -> LinkState>;

/// Where an image source points; `None` means "don't know yet" (the index
/// isn't built), and the editor looks in the note's folder.
pub type ImageResolver = Box<dyn Fn(&ImageSource) -> Option<Located>>;

/// A link the user followed (ED-10): by click, middle-click, Ctrl+click,
/// Alt+Enter or Ctrl+Alt+Enter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Follow {
    pub link: LinkRef,
    /// Ctrl+click, middle-click and Ctrl+Alt+Enter (WIN-01).
    pub new_window: bool,
}

pub type FollowHandler = Rc<dyn Fn(Follow)>;

/// ED-10, NAV-06: a tag was clicked, or Alt+Entered: its name, without the
/// `#` (`TagRef::name`). The tag filter opens in this window; a tag has no
/// new-window meaning.
pub type TagHandler = Rc<dyn Fn(String)>;

/// What a press went down on.
#[derive(Clone, Debug)]
enum Target {
    Link(LinkRef),
    Tag(TagRef),
}

/// A press on a link or tag that a release will follow.
pub(super) struct Press {
    target: Target,
    button: u32,
    new_window: bool,
}

/// A press and release this far apart (px, on the surface) is a drag, not a
/// click.
const CLICK_SLOP: f64 = 6.0;

/// The caches below hold what was asked since the last `links_changed`;
/// typing in a link asks for a new target on every key, so they are cleared
/// at this many entries.
const CACHE_CAP: usize = 4096;

/// How links and images resolve, and what clicking one does.
#[derive(Default)]
pub(super) struct LinkHooks {
    /// ED-07: asks whether a wikilink resolves (the app supplies it).
    pub(super) resolver: RefCell<Option<LinkResolver>>,
    /// ED-11: asks where an image is.
    pub(super) image_resolver: RefCell<Option<ImageResolver>>,
    /// What the resolver said, by wikilink target: the state the restyle
    /// applies, kept until `links_changed` (LINK-05).
    pub(super) states: RefCell<HashMap<String, LinkState>>,
    /// Where each image source was found, kept the same way.
    pub(super) image_located: RefCell<HashMap<burrow_core::markdown::ImageSource, images::Located>>,
    /// ED-10: called when a link is followed.
    pub(super) on_follow: RefCell<Option<FollowHandler>>,
    /// NAV-06: where a clicked tag goes (`LiveEditor::connect_tag`).
    pub(super) on_tag: RefCell<Option<TagHandler>>,
    /// A press on a link that its release will follow (ED-10).
    pub(super) press: RefCell<Option<Press>>,
    /// Where the last button went down, on the surface, to tell a click
    /// from a drag.
    pub(super) press_at: Cell<Option<(f64, f64)>>,
}

impl Inner {
    /// The applied state of a wikilink's target: the resolver's answer,
    /// kept until `links_changed` so that every restyle agrees with the
    /// last one.
    fn link_state(&self, l: &LinkRef) -> LinkState {
        if let Some(s) = self.links.states.borrow().get(&l.target) {
            return *s;
        }
        let state = match self.links.resolver.borrow().as_ref() {
            Some(f) => f(l),
            None => LinkState::Resolved,
        };
        let mut cache = self.links.states.borrow_mut();
        if cache.len() >= CACHE_CAP {
            cache.clear();
        }
        cache.insert(l.target.clone(), state);
        state
    }

    /// Does `l` get the unresolved style? Only wikilinks can (ED-07).
    pub(super) fn is_unresolved(&self, l: &LinkRef) -> bool {
        l.kind == LinkKind::Wiki && self.link_state(l) == LinkState::Unresolved
    }

    /// The single-line unresolved wikilinks, for the dashed underline.
    pub(super) fn refresh_unresolved(&self) {
        // Nothing to draw without a resolver. (The cache can't tell more: a
        // line still queued for its restyle hasn't asked it yet.)
        if self.links.resolver.borrow().is_none() {
            self.view.set_unresolved(Vec::new());
            return;
        }
        let st = self.state.borrow();
        let ranges = st
            .index
            .all_links()
            .map(|i| &st.model.links[i])
            .filter(|l| l.range.start.line == l.range.end.line && self.is_unresolved(l))
            .map(|l| l.range)
            .collect();
        drop(st);
        self.view.set_unresolved(ranges);
    }

    /// Where an image is (ED-11): the resolver's answer, else the note's
    /// folder. Remembered until `links_changed`.
    pub(super) fn locate_image(&self, source: &ImageSource) -> Located {
        if let Some(l) = self.links.image_located.borrow().get(source) {
            return l.clone();
        }
        let found = self
            .links
            .image_resolver
            .borrow()
            .as_ref()
            .and_then(|f| f(source))
            .unwrap_or_else(|| images::locate(&self.base_dir.borrow(), source));
        let mut cache = self.links.image_located.borrow_mut();
        if cache.len() >= CACHE_CAP {
            cache.clear();
        }
        cache.insert(source.clone(), found.clone());
        found
    }

    /// What links resolve against changed (LINK-05, VLT-07): ask again.
    /// Only the lines whose wikilinks changed state are restyled.
    pub(super) fn links_changed(&self) {
        let old = self.links.states.take();
        self.links.image_located.take();
        // ED-11: pictures are decoded again, so one changed on disk shows.
        self.images
            .generation
            .set(self.images.generation.get().wrapping_add(1));
        let spans: Vec<LineSpan> = {
            let st = self.state.borrow();
            st.index
                .all_links()
                .map(|i| &st.model.links[i])
                .filter(|l| l.kind == LinkKind::Wiki)
                // A target the cache no longer had is restyled to be safe.
                .filter(|l| old.get(&l.target) != Some(&self.link_state(l)))
                .map(|l| LineSpan {
                    first: l.range.start.line,
                    last: l.range.end.line,
                })
                .collect()
        };
        if !spans.is_empty() {
            let spans = merge_spans(spans);
            // While a re-parse is pending the model's lines are stale: the
            // queue moves with the pending edit.
            let stale = {
                let mut st = self.state.borrow_mut();
                if st.scheduled {
                    st.queue.extend(spans.iter().copied());
                }
                st.scheduled
            };
            if !stale {
                self.restyle_spans(&spans);
            }
        }
        self.refresh_unresolved();
        self.refresh_images();
        // A popover that is up lists what the vault holds now (ED-16).
        if self.complete.is_active() {
            self.complete.forget_rows();
            self.schedule_completion();
        }
    }

    /// Images re-resolve: their space and overlays are made again, as when a
    /// picture finishes decoding.
    fn refresh_images(&self) {
        let wis: Vec<usize> = {
            let st = self.state.borrow();
            st.model
                .widgets
                .iter()
                .enumerate()
                .filter(|(_, w)| matches!(w, burrow_core::markdown::Widget::Image { .. }))
                .map(|(wi, _)| wi)
                .collect()
        };
        if wis.is_empty() {
            return;
        }
        for wi in wis {
            self.refresh_space(wi);
        }
        // The new space changes line heights GTK hasn't measured yet
        // (§6.1 G9): position once it has.
        self.unbind_overlays(false);
        self.schedule_position();
    }

    /// The link whose text is drawn at (x, y), in the view's widget
    /// coordinates. Links that wrap over lines can only be followed from the
    /// keyboard.
    pub(super) fn link_at(&self, x: f64, y: f64) -> Option<LinkRef> {
        // The model is stale until the HIGH_IDLE re-parse of an edit.
        self.reparse_if_stale();
        let (bx, by) =
            self.view
                .window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let (first, last) = self.view.visible_lines();
        let st = self.state.borrow();
        for i in st.index.links(&st.model, first, last) {
            let l = &st.model.links[i];
            if l.range.start.line != l.range.end.line {
                continue;
            }
            for (a, x2, ..) in self.view.pill_segments(l.range) {
                if by >= a.y() && by < a.y() + a.height() && bx >= a.x() && bx < x2 {
                    return Some(l.clone());
                }
            }
        }
        None
    }

    /// The pill tag drawn at (x, y), in the view's widget coordinates: its
    /// text or the pill's padding around it (ED-07's pill, as `draw_decos`
    /// draws it from the same segments).
    pub(super) fn tag_at(&self, x: f64, y: f64) -> Option<TagRef> {
        self.reparse_if_stale();
        let (bx, by) =
            self.view
                .window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let (bx, by) = (bx as f32, by as f32);
        let (padx, pady) = (pill_pad_x(PillKind::Tag), pill_pad_y(PillKind::Tag));
        let (first, last) = self.view.visible_lines();
        let st = self.state.borrow();
        for i in st.index.tags(&st.model, first, last) {
            let t = &st.model.tags[i];
            for (a, x2, starts, ends) in self.view.pill_segments(t.range) {
                let x1 = a.x() as f32 - if starts { padx } else { 0.0 };
                let x2 = x2 as f32 + if ends { padx } else { 0.0 };
                let (top, bottom) = (a.y() as f32 + pady, (a.y() + a.height()) as f32 - pady);
                if by >= top && by < bottom && bx >= x1 && bx < x2 {
                    return Some(t.clone());
                }
            }
        }
        None
    }

    /// ED-03: a link or tag is active when the caret touches it or the
    /// selection overlaps it.
    fn is_active(&self, r: Range) -> bool {
        match self.cursor() {
            Cursor::Caret(c) => r.touches(c),
            Cursor::Selection(a, b) => r.overlaps(a, b),
        }
    }

    /// A pointer press at (x, y) (§6.1 G5: the view's capture-phase click
    /// gesture calls this for every button). Notes a link a release will
    /// follow; returns true if the press is to be claimed, so GTK doesn't
    /// also use it (a middle click pastes, a Ctrl+click toggles selection).
    ///
    /// ED-10: a plain click on a link that isn't active follows it; a click
    /// on an active one just places the cursor. ED-06: in Show Markdown
    /// Syntax mode a plain click always places the cursor. Ctrl+click and
    /// middle-click open in a new window (WIN-01) wherever the cursor is.
    ///
    /// A tag is the same, except that it opens the tag filter (NAV-06) in
    /// this window, so Ctrl+click and a middle click open the filter too,
    /// active or not, rather than paste or toggle the selection.
    pub(super) fn link_pressed(
        &self,
        button: u32,
        mods: gdk::ModifierType,
        x: f64,
        y: f64,
    ) -> bool {
        *self.links.press.borrow_mut() = None;
        if !matches!(button, 1 | 2) || mods.contains(gdk::ModifierType::SHIFT_MASK) {
            return false;
        }
        let target = match self.link_at(x, y) {
            Some(link) => Target::Link(link),
            None => match self.tag_at(x, y) {
                Some(tag) => Target::Tag(tag),
                None => return false,
            },
        };
        let range = match &target {
            Target::Link(l) => l.range,
            Target::Tag(t) => t.range,
        };
        let new_window = button == 2 || mods.contains(gdk::ModifierType::CONTROL_MASK);
        if !new_window && (self.state.borrow().raw || self.is_active(range)) {
            return false;
        }
        *self.links.press.borrow_mut() = Some(Press {
            target,
            button,
            new_window,
        });
        new_window
    }

    /// The button came up at `at` on the surface (`down` is where it went
    /// down): follow the link it went down on, if it stayed there.
    pub(super) fn link_released(
        &self,
        button: u32,
        down: Option<(f64, f64)>,
        at: Option<(f64, f64)>,
    ) {
        let Some(press) = self.links.press.borrow_mut().take() else {
            return;
        };
        if press.button != button {
            return;
        }
        if let (Some(d), Some(u)) = (down, at)
            && (d.0 - u.0).hypot(d.1 - u.1) > CLICK_SLOP
        {
            return;
        }
        match press.target {
            Target::Link(link) => self.follow(link, press.new_window),
            Target::Tag(tag) => self.show_tag(tag.name),
        };
    }

    /// Report `link` as followed. False if nobody listens.
    fn follow(&self, link: LinkRef, new_window: bool) -> bool {
        let handler = self.links.on_follow.borrow().clone();
        match handler {
            Some(f) => {
                f(Follow { link, new_window });
                true
            }
            None => false,
        }
    }

    /// NAV-06: report `name` as a tag to filter by. False if nobody listens.
    fn show_tag(&self, name: String) -> bool {
        let handler = self.links.on_tag.borrow().clone();
        match handler {
            Some(f) => {
                f(name);
                true
            }
            None => false,
        }
    }

    /// ED-10: Alt+Enter (and Ctrl+Alt+Enter, `new_window`) follows the link
    /// under the cursor, or opens the filter for the tag there (both keys:
    /// a tag has no new-window meaning). False when the cursor is in
    /// neither, and the key goes on.
    pub(super) fn follow_at_cursor(&self, new_window: bool) -> bool {
        self.reparse_if_stale();
        let at = to_pos(&self.buffer.iter_at_mark(&self.buffer.get_insert()));
        let link = {
            let st = self.state.borrow();
            st.index
                .links(&st.model, at.line, at.line)
                .map(|i| &st.model.links[i])
                .filter(|l| l.range.contains_inclusive(at))
                // The innermost, if links nest.
                .min_by_key(|l| {
                    (
                        l.range.end.line - l.range.start.line,
                        l.range.end.col - l.range.start.col,
                    )
                })
                .cloned()
        };
        if let Some(l) = link {
            return self.follow(l, new_window);
        }
        let tag = {
            let st = self.state.borrow();
            st.index
                .tags(&st.model, at.line, at.line)
                .map(|i| &st.model.tags[i])
                .find(|t| t.range.contains_inclusive(at))
                .map(|t| t.name.clone())
        };
        tag.is_some_and(|name| self.show_tag(name))
    }

    /// LINK-01: put the cursor on the heading `wanted` names and scroll to
    /// it. False if the note has no such heading.
    pub(super) fn go_to_heading(&self, wanted: &str) -> bool {
        self.reparse_if_stale();
        let headings = {
            let st = self.state.borrow();
            burrow_core::index::headings(&self.text(), &st.model)
        };
        let texts: Vec<String> = headings.iter().map(|h| h.text.clone()).collect();
        let Some(i) = burrow_core::links::find_heading(&texts, wanted) else {
            return false;
        };
        let line = headings[i].line;
        // The cursor goes to the end of the heading's line, which reveals
        // its `#`s; `iter` clamps the column (§6.1 G3).
        self.buffer
            .place_cursor(&self.iter(Pos::new(line, i32::MAX)));
        // §6.1 G10: scroll_to_mark waits for the lines to be measured, which
        // matters right after a load.
        self.view.scroll_to_pos(Pos::new(line, 0), 0.1);
        true
    }

    /// LINK-03: put the cursor at `at` (a backlink's link) and scroll it
    /// into view, a little below the top. `iter` clamps a position the text
    /// no longer has (§6.1 G3), which is a note changed since the index.
    pub(super) fn go_to_pos(&self, at: Pos) {
        self.buffer.place_cursor(&self.iter(at));
        // §6.1 G10, as `go_to_heading`.
        self.view.scroll_to_pos(at, 0.3);
    }
}

impl LiveEditor {
    /// ED-07: tell the editor which wikilinks resolve. Restyles at once, so
    /// install it after the text is loaded or before; either works.
    pub fn set_link_resolver(&self, f: LinkResolver) {
        *self.inner.links.resolver.borrow_mut() = Some(f);
        self.inner.links_changed();
    }

    /// ED-11: tell the editor where images are.
    pub fn set_image_resolver(&self, f: ImageResolver) {
        *self.inner.links.image_resolver.borrow_mut() = Some(f);
        self.inner.links_changed();
    }

    /// LINK-05: what links resolve against changed (a note came, went or
    /// moved, or the index just became ready). Restyles the wikilinks whose
    /// state changed, and re-resolves the images.
    pub fn links_changed(&self) {
        self.inner.links_changed();
    }

    /// ED-10: called when the user follows a link.
    pub fn connect_follow(&self, f: impl Fn(Follow) + 'static) {
        *self.inner.links.on_follow.borrow_mut() = Some(Rc::new(f));
    }

    /// ED-10, NAV-06: called with a tag's name (no `#`) when the user clicks
    /// it or presses Alt+Enter in it.
    pub fn connect_tag(&self, f: impl Fn(String) + 'static) {
        *self.inner.links.on_tag.borrow_mut() = Some(Rc::new(f));
    }

    /// LINK-01: scroll to the heading `wanted` and put the cursor on it.
    pub fn go_to_heading(&self, wanted: &str) -> bool {
        self.inner.go_to_heading(wanted)
    }

    /// LINK-03: put the cursor at `at` and scroll to it.
    pub fn go_to_pos(&self, at: Pos) {
        self.inner.go_to_pos(at)
    }
}

#[cfg(feature = "dev")]
impl LiveEditor {
    /// The link drawn at (x, y) in widget coordinates.
    pub fn link_at(&self, x: f64, y: f64) -> Option<LinkRef> {
        self.inner.link_at(x, y)
    }

    /// A press at (x, y), as the click gesture sees it. Returns
    /// whether the press was claimed.
    pub fn press_at(&self, button: u32, mods: gdk::ModifierType, x: f64, y: f64) -> bool {
        self.inner.link_pressed(button, mods, x, y)
    }

    /// The release that follows `press_at`.
    pub fn release(&self, button: u32) {
        self.inner.link_released(button, None, None);
    }

    /// ED-10: Alt+Enter (`new_window`: Ctrl+Alt+Enter). True if the cursor
    /// was in a link.
    pub fn follow_at_cursor(&self, new_window: bool) -> bool {
        self.inner.follow_at_cursor(new_window)
    }

    /// Each visible single-line link, with the centre of its
    /// first display piece in widget coordinates.
    pub fn link_centres(&self) -> Vec<(LinkRef, (f64, f64))> {
        let inner = &self.inner;
        inner.reparse_if_stale();
        let (first, last) = inner.view.visible_lines();
        let st = inner.state.borrow();
        st.index
            .links(&st.model, first, last)
            .map(|i| &st.model.links[i])
            .filter(|l| l.range.start.line == l.range.end.line)
            .filter_map(|l| {
                let (a, x2, ..) = inner.view.pill_segments(l.range).into_iter().next()?;
                let (x, y) = inner.view.buffer_to_window_coords(
                    gtk::TextWindowType::Widget,
                    (a.x() + x2) / 2,
                    a.y() + a.height() / 2,
                );
                Some((l.clone(), (x as f64, y as f64)))
            })
            .collect()
    }

    /// The pill tag drawn at (x, y) in widget coordinates.
    pub fn tag_at(&self, x: f64, y: f64) -> Option<TagRef> {
        self.inner.tag_at(x, y)
    }

    /// Each visible pill tag, with its first display piece in
    /// widget coordinates: (left, right, centre y), the pill's padding
    /// left out.
    pub fn tag_pieces(&self) -> Vec<(TagRef, (f64, f64, f64))> {
        let inner = &self.inner;
        inner.reparse_if_stale();
        let (first, last) = inner.view.visible_lines();
        let st = inner.state.borrow();
        st.index
            .tags(&st.model, first, last)
            .map(|i| &st.model.tags[i])
            .filter_map(|t| {
                let (a, x2, ..) = inner.view.pill_segments(t.range).into_iter().next()?;
                let y = a.y() + a.height() / 2;
                let (left, y) =
                    inner
                        .view
                        .buffer_to_window_coords(gtk::TextWindowType::Widget, a.x(), y);
                let (right, _) =
                    inner
                        .view
                        .buffer_to_window_coords(gtk::TextWindowType::Widget, x2, 0);
                Some((t.clone(), (left as f64, right as f64, y as f64)))
            })
            .collect()
    }

    /// Which wikilinks (by target) have the unresolved style.
    pub fn unresolved_targets(&self) -> Vec<String> {
        let st = self.inner.state.borrow();
        st.index
            .all_links()
            .map(|i| &st.model.links[i])
            .filter(|l| self.inner.is_unresolved(l))
            .map(|l| l.target.clone())
            .collect()
    }
}
