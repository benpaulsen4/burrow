//! What the search page and the tag filter share (NAV-05, NAV-06): a list of
//! rows over a stack of pages, opened by click or key.
//!
//! - **The list** is [`ListPage`]: the typed list, the rows it shows, and the
//!   selection, focus and "open row `pos`" questions every page asks of it.
//!   Each view keeps its own component, messages and row widgets.
//! - **Rows** are [`PageRow`]s: they say what they are across a re-run
//!   (`key`, `path`), where they open (`target`) and which one a fresh list
//!   selects (`first_choice`). [`keep_selection`] is the one rule for a re-run.
//! - **Opening.** A row's own gesture ([`setup_row`]) activates the page's
//!   `open` and `open-new` actions ([`install_actions`]); Enter and
//!   Shift+Enter in the list are [`enter_opens`]; Esc is [`closes`]. Each
//!   page's actions are in a group named by its prefix (`"search"`,
//!   `"tagfilter"`), so two pages in one window don't meet.
//! - **Pages.** [`Page`] is the stack's children both views have.

use crate::app::click::{OpenKind, open_kind};
use crate::app::window::pane::Goto;
use relm4::adw::prelude::*;
use relm4::gtk;
use relm4::gtk::{gdk, gio, glib};
use relm4::typed_view::list::{RelmListItem, TypedListView};
use std::path::{Path, PathBuf};

/// The window opens `path` at `to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub path: PathBuf,
    pub to: Goto,
    pub new_window: bool,
}

/// A key's modifiers that count: Caps Lock (and Num Lock) don't.
pub(crate) fn key_mods(mods: gdk::ModifierType) -> gdk::ModifierType {
    // GTK's default modifier mask (`accelerator_get_default_mod_mask`),
    // spelled out so it needs no initialised GTK.
    use gdk::ModifierType as M;
    mods & (M::SHIFT_MASK
        | M::CONTROL_MASK
        | M::ALT_MASK
        | M::SUPER_MASK
        | M::HYPER_MASK
        | M::META_MASK)
}

/// Whether `key` with `mods` held is Esc alone: the page closes.
pub fn closes(key: gdk::Key, mods: gdk::ModifierType) -> bool {
    key == gdk::Key::Escape && key_mods(mods).is_empty()
}

/// What Enter in the list does: `Some(new_window)` for Enter (here) and
/// Shift+Enter (a new window); anything else is not ours.
pub fn enter_opens(key: gdk::Key, mods: gdk::ModifierType) -> Option<bool> {
    let mods = key_mods(mods);
    let enter = matches!(
        key,
        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
    );
    (enter && (mods.is_empty() || mods == gdk::ModifierType::SHIFT_MASK))
        .then_some(!mods.is_empty())
}

/// Whether a press of `button` with `mods` held opens a new window (Ctrl+click,
/// a middle click): the row claims it, so the list doesn't toggle its
/// selection.
fn press_opens_new_window(button: u32, mods: gdk::ModifierType) -> bool {
    open_kind(button, mods) == Some(OpenKind::NewWindow)
}

/// Whether a release (the `n_press`th) of `button` with `mods` held opens
/// the row here: a plain, single, primary click.
fn release_opens_here(n_press: i32, button: u32, mods: gdk::ModifierType) -> bool {
    n_press == 1 && button == gdk::BUTTON_PRIMARY && mods.is_empty()
}

/// Which child of a page's stack shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// Nothing yet: no query (search), or a new tag's answer hasn't come
    /// (the filter).
    Blank,
    /// The vault's text isn't read yet (VLT-07).
    Indexing,
    /// The list.
    Rows,
    /// Nothing matched (C4's "No Results"; the filter's "No Notes").
    NoRows,
    /// The vault's text couldn't be read (C4's layout).
    Unavailable,
}

impl Page {
    pub fn name(self) -> &'static str {
        match self {
            Page::Blank => "blank",
            Page::Indexing => "indexing",
            Page::Rows => "rows",
            Page::NoRows => "none",
            Page::Unavailable => "unavailable",
        }
    }
}

/// A row of a list page.
pub trait PageRow: Sized {
    /// What the row is across a re-run of the query.
    type Key: PartialEq;

    fn key(&self) -> Self::Key;

    /// The note the row is of.
    fn path(&self) -> &Path;

    /// Where the note opens for this row.
    fn target(&self) -> Goto;

    /// The row selected in a fresh list; none if there are no rows.
    fn first_choice(rows: &[Self]) -> Option<usize>;
}

/// The row to select after a re-run of the same query, `was` being the one
/// selected: the one with the same key; else that note's first row; else the
/// first choice.
pub fn keep_selection<R: PageRow>(rows: &[R], was: Option<&R>) -> Option<usize> {
    let Some(was) = was else {
        return R::first_choice(rows);
    };
    let key = was.key();
    rows.iter()
        .position(|r| r.key() == key)
        .or_else(|| rows.iter().position(|r| r.path() == was.path()))
        .or_else(|| R::first_choice(rows))
}

/// What opening row `pos` of `rows` asks of the window.
pub fn open_at<R: PageRow>(rows: &[R], pos: u32, new_window: bool) -> Option<Open> {
    let row = rows.get(pos as usize)?;
    Some(Open {
        path: row.path().to_path_buf(),
        to: row.target(),
        new_window,
    })
}

/// The page's actions, `open` and `open-new`, each with a row position
/// (`u32`); activating one calls `on_open(pos, new_window)`.
fn actions(on_open: impl Fn(u32, bool) + Clone + 'static) -> gio::SimpleActionGroup {
    let group = gio::SimpleActionGroup::new();
    for (name, new_window) in [("open", false), ("open-new", true)] {
        let act = gio::SimpleAction::new(name, Some(glib::VariantTy::UINT32));
        let on_open = on_open.clone();
        act.connect_activate(move |_, p| {
            if let Some(pos) = p.and_then(|p| p.get::<u32>()) {
                on_open(pos, new_window);
            }
        });
        group.add_action(&act);
    }
    group
}

/// Insert the actions a row's gesture ([`setup_row`]) comes back through
/// into `root`, as the group `prefix`.
pub fn install_actions(
    root: &impl IsA<gtk::Widget>,
    prefix: &str,
    on_open: impl Fn(u32, bool) + Clone + 'static,
) {
    root.insert_action_group(prefix, Some(&actions(on_open)));
}

/// Make `root`, the row widget of `item`, open its row through the actions of
/// the group `prefix` ([`install_actions`]): the row isn't activatable (the
/// list's Enter is the page's key controller's, and a double click opens it
/// once); a plain click opens it, Ctrl+click and a middle click open it in a
/// new window, as backlinks and the tree do (WIN-01).
pub fn setup_row(item: &gtk::ListItem, root: &impl IsA<gtk::Widget>, prefix: &str) {
    item.set_activatable(false);
    // The row's position is read when the click lands: the list item is
    // reused for other rows.
    let activate = |g: &gtk::GestureClick, item: &glib::WeakRef<gtk::ListItem>, action: &str| {
        if let (Some(item), Some(w)) = (item.upgrade(), g.widget()) {
            w.activate_action(action, Some(&item.position().to_variant()))
                .ok();
        }
    };
    let click = gtk::GestureClick::new();
    click.set_button(0);
    let weak = item.downgrade();
    let open_new = format!("{prefix}.open-new");
    click.connect_pressed(move |g, _, _, _| {
        let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
        if !press_opens_new_window(g.current_button(), mods) {
            return;
        }
        g.set_state(gtk::EventSequenceState::Claimed);
        activate(g, &weak, &open_new);
    });
    let weak = item.downgrade();
    let open = format!("{prefix}.open");
    click.connect_released(move |g, n_press, _, _| {
        let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
        if release_opens_here(n_press, g.current_button(), mods) {
            activate(g, &weak, &open);
        }
    });
    root.add_controller(click);
}

/// The list of a page, and the rows it shows.
pub struct ListPage<I: RelmListItem, R> {
    pub list: TypedListView<I, gtk::SingleSelection>,
    /// What the list shows.
    pub rows: Vec<R>,
}

impl<I: RelmListItem, R> ListPage<I, R> {
    pub fn new() -> Self {
        let list = TypedListView::<I, gtk::SingleSelection>::new();
        // A fresh list selects its first row itself; the page chooses.
        list.selection_model.set_autoselect(false);
        list.selection_model.set_can_unselect(true);
        ListPage {
            list,
            rows: Vec::new(),
        }
    }

    pub fn selected(&self) -> Option<u32> {
        let s = self.list.selection_model.selected();
        (s != gtk::INVALID_LIST_POSITION).then_some(s)
    }

    /// The selected row.
    pub fn selected_row(&self) -> Option<&R> {
        self.rows.get(self.selected()? as usize)
    }

    /// Whether keyboard focus is in the list.
    pub fn list_focused(&self) -> bool {
        self.list
            .view
            .state_flags()
            .contains(gtk::StateFlags::FOCUS_WITHIN)
    }

    /// Put `rows` in the list, each shown by the item `make` builds, and
    /// select `select`.
    pub fn show_rows(&mut self, rows: Vec<R>, select: Option<usize>, make: impl Fn(&R) -> I) {
        self.list.clear();
        self.list.extend_from_iter(rows.iter().map(make));
        self.rows = rows;
        let at = select.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
        self.list.selection_model.set_selected(at);
    }
}

impl<I: RelmListItem, R: PageRow> ListPage<I, R> {
    /// What opening row `pos` asks of the window.
    pub fn open(&self, pos: u32, new_window: bool) -> Option<Open> {
        open_at(&self.rows, pos, new_window)
    }

    /// What opening the selected row asks of the window.
    pub fn open_selected(&self, new_window: bool) -> Option<Open> {
        self.open(self.selected()?, new_window)
    }
}

impl<I: RelmListItem, R> Default for ListPage<I, R> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use burrow_core::markdown::Pos;
    use gdk::ModifierType as M;

    /// A row of a made-up page: a note, a line of it, and which of a fresh
    /// list's rows it would rather select (to tell `first_choice`'s from a
    /// plain first).
    #[derive(Debug, PartialEq, Eq)]
    struct T(&'static str, i32);

    impl PageRow for T {
        type Key = (PathBuf, i32);

        fn key(&self) -> Self::Key {
            (PathBuf::from(self.0), self.1)
        }

        fn path(&self) -> &Path {
            Path::new(self.0)
        }

        fn target(&self) -> Goto {
            Goto::Pos(Pos::new(self.1, 0))
        }

        fn first_choice(rows: &[Self]) -> Option<usize> {
            // The second row, if there is one.
            (!rows.is_empty()).then(|| 1.min(rows.len() - 1))
        }
    }

    #[test]
    fn a_re_run_keeps_the_row_with_the_same_key() {
        let rows = [T("A", 0), T("A", 4), T("B", 0)];
        assert_eq!(keep_selection(&rows, Some(&T("B", 0))), Some(2));
        assert_eq!(keep_selection(&rows, Some(&T("A", 4))), Some(1));
    }

    #[test]
    fn a_row_that_went_falls_back_to_its_notes_first_row_then_the_first_choice() {
        let rows = [T("A", 0), T("B", 3), T("B", 5)];
        // The line went: its note's first row.
        assert_eq!(keep_selection(&rows, Some(&T("B", 4))), Some(1));
        // The note went: the page's first choice (not a plain first).
        assert_eq!(keep_selection(&rows, Some(&T("Gone", 0))), Some(1));
    }

    #[test]
    fn a_fresh_list_and_an_empty_one_take_the_first_choice() {
        let rows = [T("A", 0), T("B", 3)];
        assert_eq!(keep_selection(&rows, None), Some(1));
        assert_eq!(keep_selection::<T>(&[], None), None);
        assert_eq!(keep_selection(&[], Some(&T("A", 0))), None);
    }

    #[test]
    fn a_row_opens_its_note_where_it_targets() {
        let rows = [T("A", 0), T("B/C", 7)];
        assert_eq!(
            open_at(&rows, 1, true),
            Some(Open {
                path: PathBuf::from("B/C"),
                to: Goto::Pos(Pos::new(7, 0)),
                new_window: true,
            })
        );
        assert_eq!(open_at(&rows, 0, false).map(|o| o.new_window), Some(false));
        assert_eq!(open_at(&rows, 2, false), None);
        assert_eq!(open_at::<T>(&[], 0, false), None);
    }

    #[test]
    fn caps_lock_is_not_a_modifier() {
        let lock = M::LOCK_MASK;
        assert!(key_mods(lock).is_empty());
        assert_eq!(key_mods(lock | M::SHIFT_MASK), M::SHIFT_MASK);
    }

    #[test]
    fn esc_alone_closes_the_page() {
        assert!(closes(gdk::Key::Escape, M::empty()));
        assert!(closes(gdk::Key::Escape, M::LOCK_MASK));
        assert!(!closes(gdk::Key::Escape, M::SHIFT_MASK));
        assert!(!closes(gdk::Key::Escape, M::CONTROL_MASK));
        assert!(!closes(gdk::Key::Return, M::empty()));
    }

    #[test]
    fn enter_opens_here_and_shift_enter_in_a_new_window() {
        for key in [gdk::Key::Return, gdk::Key::KP_Enter, gdk::Key::ISO_Enter] {
            assert_eq!(enter_opens(key, M::empty()), Some(false));
            assert_eq!(enter_opens(key, M::LOCK_MASK), Some(false));
            assert_eq!(enter_opens(key, M::SHIFT_MASK), Some(true));
            assert_eq!(enter_opens(key, M::CONTROL_MASK), None);
            assert_eq!(enter_opens(key, M::SHIFT_MASK | M::ALT_MASK), None);
        }
        assert_eq!(enter_opens(gdk::Key::space, M::empty()), None);
        assert_eq!(enter_opens(gdk::Key::Down, M::empty()), None);
    }

    #[test]
    fn ctrl_click_and_a_middle_click_press_open_a_new_window() {
        assert!(press_opens_new_window(gdk::BUTTON_PRIMARY, M::CONTROL_MASK));
        assert!(press_opens_new_window(gdk::BUTTON_MIDDLE, M::empty()));
        assert!(!press_opens_new_window(gdk::BUTTON_PRIMARY, M::empty()));
        assert!(!press_opens_new_window(gdk::BUTTON_SECONDARY, M::empty()));
        assert!(!press_opens_new_window(gdk::BUTTON_MIDDLE, M::SHIFT_MASK));
    }

    #[test]
    fn only_a_plain_single_primary_click_releases_into_an_open() {
        assert!(release_opens_here(1, gdk::BUTTON_PRIMARY, M::empty()));
        // A double click opens once, on its first release.
        assert!(!release_opens_here(2, gdk::BUTTON_PRIMARY, M::empty()));
        assert!(!release_opens_here(1, gdk::BUTTON_PRIMARY, M::CONTROL_MASK));
        assert!(!release_opens_here(1, gdk::BUTTON_PRIMARY, M::SHIFT_MASK));
        assert!(!release_opens_here(1, gdk::BUTTON_MIDDLE, M::empty()));
    }

    #[test]
    fn the_actions_say_which_row_and_which_window() {
        use gio::prelude::*;
        use std::cell::RefCell;
        use std::rc::Rc;
        let got = Rc::new(RefCell::new(Vec::new()));
        let log = got.clone();
        let group = actions(move |pos, new_window| log.borrow_mut().push((pos, new_window)));
        group.activate_action("open", Some(&3u32.to_variant()));
        group.activate_action("open-new", Some(&9u32.to_variant()));
        assert_eq!(*got.borrow(), [(3, false), (9, true)]);
    }

    #[test]
    fn the_pages_have_their_stack_names() {
        let names = [
            Page::Blank,
            Page::Indexing,
            Page::Rows,
            Page::NoRows,
            Page::Unavailable,
        ]
        .map(Page::name);
        assert_eq!(names, ["blank", "indexing", "rows", "none", "unavailable"]);
    }
}
