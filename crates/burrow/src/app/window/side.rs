//! The sidebar's side panel (NAV-01, NAV-05, NAV-06): the tree, or the
//! search page or the tag filter in its place, and what they ask for.
//!
//! [`SideView`] is a Relm4 component: the stack of the three pages, and the
//! search and tag views it owns. [`Side`] is its handle, which the window
//! calls: showing a note, the index changing and the window closing all
//! need answers from the panel at once, in order, as the tree's `Sidebar`
//! does. The pages' own events come to the window as `WinMsg::Side`, and
//! `update` handles them.

use super::pane::Goto;
use super::{PendingFocus, Route, WinCtx, WinMsg};
use crate::app::list_page::Open;
use crate::app::search_service::Found;
use crate::app::search_view::{SearchMsg, SearchOut, SearchView};
use crate::app::sidebar::Sidebar;
use crate::app::tag_view::{self, TagMsg, TagOut, TagView};
use crate::app::vault::{Vault, WinId};
use burrow_core::search::Query;
use burrow_core::tags::tag_key;
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk;
use relm4::prelude::*;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

/// What the side panel is asked to do.
#[derive(Debug)]
pub enum SideMsg {
    /// NAV-05, NAV-06: the answer to this window's `Vault::search` or
    /// `Vault::tagged` (only the newest it asked of each kind arrives).
    Found(Found),
    /// NAV-05: Ctrl+Shift+F (`win.search`): the search page, its entry
    /// focused.
    Search,
    /// NAV-05: the header's search toggle was pressed (on or off).
    SearchToggled(bool),
    /// What the search page asks for.
    SearchEvent(SearchOut),
    /// Open the search with this text (the leak probe).
    #[cfg_attr(
        not(feature = "dev"),
        expect(dead_code, reason = "only the developer harness sends it")
    )]
    SearchFor(String),
    /// NAV-05: a search result was chosen: open the note there.
    OpenResult(Open),
    /// NAV-05: another window chose a result in note `path`, which this
    /// window shows (or opened it here, in a new window): if it still
    /// shows it, go there and show `query`'s matches until the note is
    /// edited or replaced, or `from`'s search (that window, at that search
    /// generation) closes or changes.
    Reveal {
        path: PathBuf,
        to: Goto,
        query: Option<String>,
        from: (WinId, u64),
    },
    /// NAV-05: window `from`'s search closed or changed: matches it put
    /// here at a generation before `before` go.
    ForgetReveal { from: WinId, before: u64 },
    /// NAV-06, ED-10: a tag (no `#`) was clicked in the shown note's text
    /// or its properties, or Alt+Entered: the tag filter for it.
    ShowTag(String),
    /// What the tag filter page asks for.
    TagEvent(TagOut),
}

/// What the side panel shows under the sidebar's header. The tree stays in
/// the stack, so its state survives each swap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SidePage {
    /// The tree and its Tags section.
    Tree,
    /// The search page, in place of both.
    Search,
    /// The tag filter, in place of both.
    Tag,
}

impl SidePage {
    fn name(self) -> &'static str {
        match self {
            SidePage::Tree => "tree",
            SidePage::Search => "search",
            SidePage::Tag => "tag",
        }
    }
}

#[derive(Debug)]
struct State {
    page: SidePage,
    /// The last question generation this window used, for searches and
    /// tag lookups alike (`next_generation`), so `Found::Indexing` names one
    /// question.
    generation: u64,
    /// The generation of the newest search asked, and its query (empty: no
    /// search). Answers for any other generation are dropped.
    search_gen: u64,
    query: String,
    /// The newest tag lookup's generation, and its tag as shown (empty: no
    /// filter). Answers for any other generation are dropped.
    tag_gen: u64,
    tag_name: String,
    /// NAV-01: the tag list the Tags section shows (`Vault::tags`).
    tags_shown: Option<Rc<Vec<(String, usize)>>>,
    /// NAV-05: the windows this window's search put matches in (a result
    /// opened there): told to forget them when the search closes or its
    /// query changes.
    revealed: BTreeSet<WinId>,
    /// The window (and its search generation) whose search put the shown
    /// note's matches here, if another's did.
    revealed_by: Option<(WinId, u64)>,
}

impl State {
    /// A new question generation, for a search or a tag lookup (they share
    /// it): `Found::Indexing { generation }` names one question.
    fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }
}

/// The side panel's handle. Cloning shares it.
#[derive(Clone)]
pub(super) struct Side {
    state: Rc<RefCell<State>>,
    /// `SideView`'s root.
    stack: gtk::Stack,
    search: relm4::Sender<SearchMsg>,
    tags: relm4::Sender<TagMsg>,
    search_page: gtk::Widget,
    tag_page: gtk::Widget,
}

impl Side {
    pub(super) fn page(&self) -> SidePage {
        self.state.borrow().page
    }

    /// The page to show. The stack follows once the update is done
    /// (`show_page`), so closing one page on the way to another never
    /// shows the tree in between.
    fn set_page(&self, page: SidePage) {
        self.state.borrow_mut().page = page;
    }

    /// The stack shows the page the update settled on: one switch per
    /// update, as `view!`'s `#[watch]` made it (`NoteWindow::update_with_view`).
    pub(super) fn show_page(&self) {
        let name = self.page().name();
        if self.stack.visible_child_name().as_deref() != Some(name) {
            self.stack.set_visible_child_name(name);
        }
    }

    /// NAV-05: while the search is open, the note shown shows its matches,
    /// whichever way it was opened. Matches another window put in the old
    /// note went with it.
    pub(super) fn new_note_shown(&self) -> Option<Query> {
        let mut st = self.state.borrow_mut();
        st.revealed_by = None;
        (st.page == SidePage::Search && !st.query.is_empty()).then(|| Query::parse(&st.query))
    }

    /// WIN-04: the first focus stop of the search or tag page, as the
    /// sidebar page shows; the tree's on the tree.
    pub(super) fn focus_page(&self, tree: &Sidebar) {
        match self.page() {
            SidePage::Tree => {
                tree.grab_focus();
            }
            SidePage::Search => {
                self.search_page.child_focus(gtk::DirectionType::TabForward);
            }
            SidePage::Tag => {
                self.tag_page.child_focus(gtk::DirectionType::TabForward);
            }
        }
    }

    /// NAV-05 "until the search closes": every window this search put
    /// matches in forgets those from before the current generation.
    fn forget_reveals(&self, vault: &Vault, me: WinId) {
        let (revealed, before) = {
            let mut st = self.state.borrow_mut();
            (std::mem::take(&mut st.revealed), st.search_gen)
        };
        for id in revealed {
            vault.send(id, WinMsg::Side(SideMsg::ForgetReveal { from: me, before }));
        }
    }

    /// NAV-05 live updates: the open search asks again (the page keeps its
    /// selection). The note's matches stay as they are: an edit cleared
    /// them, and only a new query or an opened result brings them back.
    fn rerun_search(&self, vault: &Vault, me: WinId) {
        let ask = {
            let mut st = self.state.borrow_mut();
            (st.page == SidePage::Search && !st.query.is_empty()).then(|| {
                st.search_gen = st.next_generation();
                (st.search_gen, st.query.clone())
            })
        };
        if let Some((generation, query)) = ask {
            vault.search(me, generation, &query);
        }
    }

    /// NAV-06 live updates: the open filter asks again (the page keeps its
    /// selection, and its rows until the answer).
    fn rerun_tag(&self, vault: &Vault, me: WinId) {
        let ask = {
            let mut st = self.state.borrow_mut();
            (st.page == SidePage::Tag && !st.tag_name.is_empty()).then(|| {
                st.tag_gen = st.next_generation();
                (st.tag_gen, st.tag_name.clone())
            })
        };
        if let Some((generation, tag)) = ask {
            vault.tagged(me, generation, &tag);
        }
    }

    /// NAV-01: the Tags section lists the index's tags; while the index
    /// builds (or if it failed) there is none, and the section hides.
    /// `changed`: the notes an index change touched (`None`: any). The
    /// vault makes the list again only if their tags changed (`Vault::tags`),
    /// and an unchanged list leaves the section alone.
    pub(super) fn refresh_tags(&self, vault: &Vault, tree: &Sidebar, changed: Option<&[PathBuf]>) {
        let tags = vault.tags(changed);
        let same = match (&tags, &self.state.borrow().tags_shown) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let entries = tags.as_deref().cloned().unwrap_or_default();
        tree.set_tags(tag_view::entries(entries));
        self.state.borrow_mut().tags_shown = tags;
    }

    /// An answer from the search service: the newest search's goes to the
    /// page; anything else is stale (or the tag lookup's).
    fn found(&self, found: Found) {
        let (page, query) = {
            let st = self.state.borrow();
            if !answer_is_current(&found, st.page, st.search_gen, st.tag_gen) {
                return;
            }
            (st.page, st.query.clone())
        };
        let msg = match found {
            Found::Search { query, results, .. } => {
                self.search.send(SearchMsg::Found { query, results }).ok();
                return;
            }
            Found::Tagged { tag, notes, .. } => TagMsg::Found { tag, notes },
            Found::Indexing { .. } if page == SidePage::Search => {
                self.search.send(SearchMsg::Indexing(query)).ok();
                return;
            }
            Found::Indexing { .. } => TagMsg::Indexing,
            Found::Unavailable { .. } if page == SidePage::Search => {
                self.search.send(SearchMsg::Unavailable(query)).ok();
                return;
            }
            Found::Unavailable { .. } => TagMsg::Unavailable,
        };
        self.tags.send(msg).ok();
    }
}

/// The side panel's component: the stack of pages, and the search and tag
/// views.
pub(super) struct SideView {
    side: Side,
    _search: Controller<SearchView>,
    _tags: Controller<TagView>,
}

impl SideView {
    pub(super) fn side(&self) -> &Side {
        &self.side
    }
}

pub(super) struct SideInit {
    /// The tree (`SidebarView`'s root), the first page.
    pub tree: gtk::Widget,
    /// The window, which the pages' events go to.
    pub tx: relm4::Sender<WinMsg>,
}

#[relm4::component(pub(super))]
impl SimpleComponent for SideView {
    type Init = SideInit;
    type Input = ();
    type Output = ();

    view! {
        gtk::Stack {
            add_named[Some(SidePage::Tree.name())] = &init.tree.clone() {},
            add_named[Some(SidePage::Search.name())] = &search.widget().clone() {},
            add_named[Some(SidePage::Tag.name())] = &tags.widget().clone() {},
            set_visible_child_name: SidePage::Tree.name(),
        }
    }

    fn init(
        init: SideInit,
        root: Self::Root,
        _sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let search = SearchView::builder()
            .launch(())
            .forward(&init.tx, |o| WinMsg::Side(SideMsg::SearchEvent(o)));
        let tags = TagView::builder()
            .launch(())
            .forward(&init.tx, |o| WinMsg::Side(SideMsg::TagEvent(o)));
        let widgets = view_output!();
        let side = Side {
            state: Rc::new(RefCell::new(State {
                page: SidePage::Tree,
                generation: 0,
                search_gen: 0,
                query: String::new(),
                tag_gen: 0,
                tag_name: String::new(),
                tags_shown: None,
                revealed: BTreeSet::new(),
                revealed_by: None,
            })),
            stack: root.clone(),
            search: search.sender().clone(),
            tags: tags.sender().clone(),
            search_page: search.widget().clone().upcast(),
            tag_page: tags.widget().clone().upcast(),
        };
        let model = SideView {
            side,
            _search: search,
            _tags: tags,
        };
        ComponentParts { model, widgets }
    }
}

pub(super) fn update(msg: SideMsg, ctx: &mut impl WinCtx, root: &adw::ApplicationWindow) {
    let side = ctx.side().clone();
    match msg {
        SideMsg::Found(found) => side.found(found),
        // NAV-05: not behind a dialog (the quick switcher, Move To…,
        // Unsaved Changes), as Find (the toggle goes back off: it follows
        // the page).
        SideMsg::Search | SideMsg::SearchToggled(true) | SideMsg::SearchFor(_)
            if ctx.behind_dialog(root) => {}
        SideMsg::Search | SideMsg::SearchToggled(true) => open_search(&side, ctx, root),
        SideMsg::SearchToggled(false) | SideMsg::SearchEvent(SearchOut::Close) => {
            close_search(&side, ctx);
        }
        SideMsg::SearchEvent(SearchOut::Query(q)) => ask_search(&side, q, ctx),
        SideMsg::SearchEvent(SearchOut::Open(o))
        | SideMsg::OpenResult(o)
        | SideMsg::TagEvent(TagOut::Open(o)) => open_result(&side, o, ctx),
        SideMsg::SearchFor(text) => {
            open_search(&side, ctx, root);
            side.search.send(SearchMsg::SetText(text)).ok();
        }
        SideMsg::Reveal {
            path,
            to,
            query,
            from,
        } => {
            // Only for the note it was meant for: an `Open` queued before
            // it may have replaced it.
            if let Some(p) = ctx.shown().borrow().as_ref().filter(|p| p.rel() == path) {
                if let Some(q) = query {
                    p.set_search(Some(&Query::parse(&q)));
                    side.state.borrow_mut().revealed_by = Some(from);
                }
                p.go_to(to);
            }
        }
        SideMsg::ForgetReveal { from, before } => {
            let own = {
                let mut st = side.state.borrow_mut();
                if !reveal_forgotten(st.revealed_by, from, before) {
                    return;
                }
                st.revealed_by = None;
                // This window's own search, if it has one, shows again.
                let own = Query::parse(&st.query);
                (st.page == SidePage::Search && !own.is_empty()).then_some(own)
            };
            if let Some(p) = ctx.shown().borrow().as_ref() {
                p.set_search(own.as_ref());
            }
        }
        SideMsg::ShowTag(tag) => show_tag(&side, tag, ctx, root),
        SideMsg::TagEvent(TagOut::Close) => close_tag(&side, ctx),
    }
}

/// VLT-07, NAV-05, NAV-06: what the notes say changed (`changed`: the
/// paths the index took; `None`: the index is built): the open search and
/// tag filter ask again, and the Tags section follows.
pub(super) fn index_changed(ctx: &impl WinCtx, changed: Option<&[PathBuf]>) {
    let side = ctx.side();
    side.rerun_search(ctx.vault(), ctx.id());
    side.rerun_tag(ctx.vault(), ctx.id());
    side.refresh_tags(ctx.vault(), ctx.sidebar(), changed);
}

/// NAV-05: this window's search closes with it, so the matches it put in
/// other windows go: a generation past every one they were put at.
pub(super) fn window_closed(ctx: &impl WinCtx) {
    let side = ctx.side();
    {
        let mut st = side.state.borrow_mut();
        st.search_gen = st.next_generation();
    }
    side.forget_reveals(ctx.vault(), ctx.id());
}

/// NAV-05: Ctrl+Shift+F or the toggle: the search page in place of the
/// tree (the sidebar shows if it was hidden), its entry focused. Again
/// while it is open: the entry takes focus, its text selected.
fn open_search(side: &Side, ctx: &mut impl WinCtx, root: &adw::ApplicationWindow) {
    ctx.reveal_sidebar(root);
    // The search takes the tag filter's place: the filter closes.
    if side.page() == SidePage::Tag {
        close_tag(side, ctx);
        ctx.set_focus(PendingFocus::None);
    }
    side.set_page(SidePage::Search);
    side.search.send(SearchMsg::Focus).ok();
}

/// NAV-05 Closing: the toggle again, or Esc: the search clears, the tree is
/// back, the matches go from the note, and the note takes focus.
fn close_search(side: &Side, ctx: &mut impl WinCtx) {
    if side.page() != SidePage::Search {
        return;
    }
    side.set_page(SidePage::Tree);
    side.search.send(SearchMsg::Clear).ok();
    {
        let mut st = side.state.borrow_mut();
        // A late answer is for a search that is gone.
        st.search_gen = st.next_generation();
        st.query.clear();
    }
    side.forget_reveals(ctx.vault(), ctx.id());
    if let Some(p) = ctx.shown().borrow().as_ref() {
        p.set_search(None);
    }
    if ctx.note_on_page() {
        ctx.set_focus(PendingFocus::Body);
    }
}

/// The search page asks for `q` (empty: no search): a new generation, and
/// the note's matches follow the query at once (they are found in the
/// pane's own text, `Pane::set_search`).
fn ask_search(side: &Side, q: String, ctx: &mut impl WinCtx) {
    {
        let mut st = side.state.borrow_mut();
        st.search_gen = st.next_generation();
    }
    // Another query: the matches the old one put in other windows go.
    side.forget_reveals(ctx.vault(), ctx.id());
    let query = Query::parse(&q);
    let generation = {
        let mut st = side.state.borrow_mut();
        st.query = q.clone();
        st.search_gen
    };
    if let Some(p) = ctx.shown().borrow().as_ref() {
        p.set_search((!query.is_empty()).then_some(&query));
    }
    if !query.is_empty() {
        ctx.vault().search(ctx.id(), generation, &q);
    }
}

/// NAV-06: the tag filter for `tag` (no `#`) in place of the tree, or of
/// the search, which closes (Back and Esc return to the tree, as NAV-06
/// says). The sidebar shows if it was hidden, and the filter takes keyboard
/// focus, so Enter opens its first note and Esc closes it.
fn show_tag(side: &Side, tag: String, ctx: &mut impl WinCtx, root: &adw::ApplicationWindow) {
    let Some(tag) = bare_tag(&tag) else { return };
    ctx.reveal_sidebar(root);
    if side.page() == SidePage::Search {
        close_search(side, ctx);
    }
    // The pill shows the tag as the vault first wrote it (LINK-04), matched
    // as the index matches tags (`tag_key`).
    let known = ctx.vault().tags(Some(&[]));
    let shown = as_written(known.as_deref().map_or(&[][..], |v| &v[..]), tag);
    side.set_page(SidePage::Tag);
    ctx.set_focus(PendingFocus::None);
    let generation = {
        let mut st = side.state.borrow_mut();
        st.tag_name = shown.clone();
        st.tag_gen = st.next_generation();
        st.tag_gen
    };
    side.tags
        .send(TagMsg::Show {
            tag: shown.clone(),
            focus: true,
        })
        .ok();
    ctx.vault().tagged(ctx.id(), generation, &shown);
}

/// A tag as clicked or typed, without its `#` or a trailing `/`; `None`
/// if nothing is left.
fn bare_tag(tag: &str) -> Option<String> {
    let tag = tag.trim_start_matches('#').trim_end_matches('/');
    (!tag.is_empty()).then(|| tag.to_string())
}

/// LINK-04: `tag` as the vault first wrote it (`known`, the index's tags),
/// matched as the index matches tags; as given if the vault has none.
fn as_written(known: &[(String, usize)], tag: String) -> String {
    let wanted = tag_key(&tag);
    known
        .iter()
        .find(|(name, _)| tag_key(name) == wanted)
        .map(|(name, _)| name.clone())
        .unwrap_or(tag)
}

/// NAV-06 Closing: Back or Esc: the tree is back, and the note takes focus.
fn close_tag(side: &Side, ctx: &mut impl WinCtx) {
    if side.page() != SidePage::Tag {
        return;
    }
    side.set_page(SidePage::Tree);
    {
        let mut st = side.state.borrow_mut();
        // A late answer is for a filter that is gone.
        st.tag_gen = st.next_generation();
        st.tag_name.clear();
    }
    if ctx.note_on_page() {
        ctx.set_focus(PendingFocus::Body);
    }
}

/// NAV-05: a result was chosen. The note opens here (saving the one shown
/// first), or the window that has it comes forward (WIN-01), or a new
/// window opens it; it scrolls to the match, and every match of the query
/// in it is highlighted. Keyboard focus stays on the search page, so the
/// next result is a key away.
fn open_result(side: &Side, o: Open, ctx: &mut impl WinCtx) {
    let Open {
        path,
        to,
        new_window,
    } = o;
    let (query, from) = {
        let st = side.state.borrow();
        let query = (!st.query.is_empty()).then(|| st.query.clone());
        (query, (ctx.id(), st.search_gen))
    };
    let target = path.clone();
    let reveal = |vault: &Vault, id: WinId| {
        vault.send(
            id,
            WinMsg::Side(SideMsg::Reveal {
                path: target.clone(),
                to: to.clone(),
                query: query.clone(),
                from,
            }),
        );
    };
    let revealed = |id: WinId| {
        side.state
            .borrow_mut()
            .revealed
            .extend(query.is_some().then_some(id));
    };
    match ctx.route(&path, new_window) {
        Route::NewWindow => {
            let id = ctx.vault().new_window(Some(path));
            reveal(ctx.vault(), id);
            revealed(id);
        }
        Route::Here => {
            // Shown here: the matches again (an edit may have cleared them).
            ctx.show_note_page();
            if let Some(p) = ctx.shown().borrow().as_ref() {
                if let Some(q) = &query {
                    p.set_search(Some(&Query::parse(q)));
                }
                p.go_to(to);
            }
        }
        Route::Owner(owner) => {
            ctx.vault().present(owner);
            reveal(ctx.vault(), owner);
            revealed(owner);
        }
        Route::Open => {
            if ctx.open_at(path, Some(to)) {
                // `show` gave the note its matches; focus stays in the list.
                ctx.set_focus(PendingFocus::None);
            }
        }
    }
}

/// Whether the sidebar still wants `found`: it is the newest question of
/// the page now showing (the one place a stale answer is dropped; a search
/// that closed, or a newer query, moved the generation on).
fn answer_is_current(found: &Found, page: SidePage, search_gen: u64, tag_gen: u64) -> bool {
    match found {
        Found::Search { generation, .. } => page == SidePage::Search && *generation == search_gen,
        Found::Tagged { generation, .. } => page == SidePage::Tag && *generation == tag_gen,
        Found::Indexing { generation } | Found::Unavailable { generation } => match page {
            SidePage::Search => *generation == search_gen,
            SidePage::Tag => *generation == tag_gen,
            SidePage::Tree => false,
        },
    }
}

/// NAV-05: whether matches another window put here (`by`: that window and
/// its search generation then) go when window `from` says its searches
/// before generation `before` are over.
fn reveal_forgotten(by: Option<(WinId, u64)>, from: WinId, before: u64) -> bool {
    by.is_some_and(|(win, generation)| win == from && generation < before)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_answer_is_never_shown() {
        use SidePage::{Search, Tag, Tree};
        let search = |generation| Found::Search {
            generation,
            query: "apple".into(),
            results: Default::default(),
        };
        let tagged = |generation| Found::Tagged {
            generation,
            tag: "t".into(),
            notes: Vec::new().into(),
        };
        let indexing = |generation| Found::Indexing { generation };
        let unavailable = |generation| Found::Unavailable { generation };
        // The window asked again (generation 2) before the first answer
        // reached it.
        assert!(!answer_is_current(&search(1), Search, 2, 0));
        assert!(answer_is_current(&search(2), Search, 2, 0));
        assert!(!answer_is_current(&indexing(1), Search, 2, 0));
        assert!(answer_is_current(&indexing(2), Search, 2, 0));
        // A search that closed (generation moved on, side back to the tree).
        assert!(!answer_is_current(&search(2), Tree, 3, 0));
        assert!(!answer_is_current(&indexing(2), Tree, 2, 2));
        // A tag's answer, and a search's, never cross.
        assert!(answer_is_current(&tagged(5), Tag, 2, 5));
        assert!(!answer_is_current(&tagged(4), Tag, 2, 5));
        assert!(!answer_is_current(&tagged(5), Search, 5, 5));
        assert!(!answer_is_current(&search(2), Tag, 2, 2));
        assert!(answer_is_current(&indexing(5), Tag, 2, 5));
        // "Unavailable" is a question's answer like any other.
        assert!(answer_is_current(&unavailable(2), Search, 2, 0));
        assert!(!answer_is_current(&unavailable(1), Search, 2, 0));
        assert!(answer_is_current(&unavailable(5), Tag, 2, 5));
        assert!(!answer_is_current(&unavailable(2), Tag, 2, 5));
        assert!(!answer_is_current(&unavailable(2), Tree, 2, 2));
    }

    #[test]
    fn revealed_matches_go_with_the_search_that_put_them() {
        let (a, b) = (WinId(1), WinId(2));
        // Put by window 1's search at generation 3; window 1 moved on to 4.
        assert!(reveal_forgotten(Some((a, 3)), a, 4));
        // A later search of window 1 put them: they stay.
        assert!(!reveal_forgotten(Some((a, 4)), a, 4));
        // Another window's search, or none: they stay.
        assert!(!reveal_forgotten(Some((b, 3)), a, 4));
        assert!(!reveal_forgotten(None, a, 4));
        // Window 1 closed at generation 4: closing takes the next one, so
        // even what its current search put goes.
        assert!(reveal_forgotten(Some((a, 4)), a, 5));
    }

    // NAV-06: a tag clicked as `#tag` or `tag/` filters on `tag`; nothing
    // left, no filter.
    #[test]
    fn a_tag_is_filtered_on_without_its_hash_or_slash() {
        assert_eq!(bare_tag("#homelab").as_deref(), Some("homelab"));
        assert_eq!(bare_tag("work/projects/").as_deref(), Some("work/projects"));
        assert_eq!(bare_tag("##a").as_deref(), Some("a"));
        assert_eq!(bare_tag("#"), None);
        assert_eq!(bare_tag("/"), None);
        assert_eq!(bare_tag(""), None);
    }

    // LINK-04: the pill shows a tag as the vault first wrote it.
    #[test]
    fn the_filter_shows_a_tag_as_the_vault_wrote_it() {
        let known = vec![("HomeLab".to_owned(), 3), ("work".to_owned(), 1)];
        assert_eq!(as_written(&known, "homelab".into()), "HomeLab");
        assert_eq!(as_written(&known, "WORK".into()), "work");
        // A tag the index doesn't have (yet): as given.
        assert_eq!(as_written(&known, "Garden".into()), "Garden");
        assert_eq!(as_written(&[], "Garden".into()), "Garden");
    }
}
