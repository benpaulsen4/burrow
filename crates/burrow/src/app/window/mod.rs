//! A note window (WIN-01, WIN-02, WIN-03, WIN-05): the sidebar, the header
//! bar with its folder breadcrumb and the main menu, and one note, or the
//! empty state.
//!
//! The note is a `pane::Pane`: it loads after its first frame, autosaves
//! (FILE-02) and is saved before the window or the note goes (FILE-04).

pub mod backlinks;
pub mod breadcrumb;
pub mod find_bar;
pub mod notice;
pub mod pane;

use super::context_menu::{self, WinGroup};
use super::dialogs;
use super::folder_popover;
use super::follow::{self, Plan};
use super::launch::launch_done;
use super::move_dialog::{self, MoveDialog};
use super::paths::{ident, tilde};
use super::quick_switcher::{self, Choice, QuickSwitcher};
use super::search_service::Found;
use super::search_view::{self, SearchMsg, SearchOut, SearchView};
use super::sidebar::{Sidebar, SidebarEvent, SidebarInit, SidebarView, can_drop};
use super::suggest;
use super::switcher::{Switcher, SwitcherInit};
use super::tag_view::{self, TagMsg, TagOut, TagView};
use super::vault::{
    FolderError, MIN_WINDOW, MoveError, MoveOutcome, RenameFailure, TrashError, UndoError, Vault,
    WinId, failure_text, missed_text, restored_size, skipped_text, undo_failure_text, updated_text,
};
use super::vault_index::Status;
use crate::editor::links::Follow as Followed;
use crate::i18n::{gettext, gettext_f};
use crate::note_header::TitleEvent;
use burrow_core::history::{History, Step};
use burrow_core::index::Index;
use burrow_core::markdown::Pos;
use burrow_core::search::Query;
use burrow_core::tags::tag_key;
use burrow_core::title::{self, of_path};
use burrow_core::trash::count_files;
use burrow_core::vault::state::{NewNotesIn, WindowState};
use burrow_core::vault::watch::remap;
use notice::{NoticeAction, NoticeKind};
use pane::{DiskOutcome, Goto, Pane, PaneHooks, PaneSlot, SaveOutcome};
use relm4::adw::prelude::*;
use relm4::gtk::{gio, glib};
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

/// NAV-01: the sidebar is 272 px wide.
const SIDEBAR_WIDTH: f64 = 272.0;

/// WIN-04: below this width the sidebar and the note are separate pages
/// (G1, G3).
const NARROW_SP: f64 = 600.0;
/// WIN-04: below this width backlinks open in a bottom sheet (G5) and the
/// properties block folds to its summary row (G1).
const COMPACT_SP: f64 = 500.0;

/// WIN-04: the breakpoint for widths under `sp`. As it applies or goes it
/// sets its half of `layout` (`set`) and sends `WinMsg::Layout`. With
/// `split`, it also collapses the split view as it applies, before the next
/// frame, and libadwaita restores it as it goes.
///
/// The 600 sp breakpoint is the window's; the 500 sp one is a breakpoint
/// bin's inside it. A window applies only one breakpoint at a time, and two
/// on the window would hand over at 500 sp, expanding the split view for a
/// moment, which moves the note page and loses the focus.
fn breakpoint(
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
    fn new(window: &impl IsA<gtk::Window>) -> Self {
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
    fn note_focus(&self) {
        if self.focus.borrow().is_some() {
            return;
        }
        let focus = self
            .window
            .upgrade()
            .and_then(|w| gtk::prelude::GtkWindowExt::focus(&w));
        *self.focus.borrow_mut() = focus.map(|f| f.downgrade());
    }

    fn take_focus(&self) -> Option<gtk::Widget> {
        self.focus.take().and_then(|w| w.upgrade())
    }

    fn set_narrow(&self, on: bool) {
        self.narrow.set(on);
    }

    fn set_compact(&self, on: bool) {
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

pub struct WinInit {
    pub vault: Vault,
    pub id: WinId,
    /// The vault also holds this, to save the note without a message.
    pub slot: PaneSlot,
    pub note: Option<PathBuf>,
    pub state: WindowState,
}

/// What a window can be asked to do.
#[derive(Debug)]
pub enum WinMsg {
    /// Show this note here.
    #[cfg_attr(
        not(feature = "dev"),
        expect(dead_code, reason = "only the developer harness sends it")
    )]
    Open(PathBuf),
    /// Show this note here, scrolled to a heading (ED-10, LINK-01).
    OpenAt(PathBuf, Option<String>),
    /// The pane with this serial followed a link (ED-10); a message from a
    /// pane that has since been replaced is ignored.
    Follow(u32, Followed),
    /// LINK-01: scroll the shown note to this heading.
    GoToHeading(String),
    /// LINK-03: a backlink was chosen: open the note scrolled to the link.
    OpenBacklink(backlinks::Open),
    /// LINK-03: scroll the shown note to this position.
    GoTo(Pos),
    /// Ctrl+Shift+B: open the backlinks popover, if there are any.
    ShowBacklinks,
    OpenInNewWindow(PathBuf),
    /// NOTE-02: New Note (Ctrl+N, the buttons).
    NewNote,
    /// NAV-04: Ctrl+O, the quick switcher.
    QuickSwitcher,
    /// The quick switcher's choice.
    QuickChoice(Choice),
    /// The quick switcher closed.
    QuickClosed,
    /// The vault renamed or moved a note or a folder (`Vault::path_renamed`):
    /// this window's note and history follow.
    PathRenamed {
        from: PathBuf,
        to: PathBuf,
    },
    /// Several renames at once (VLT-08), applied simultaneously.
    PathsRenamed(Vec<(PathBuf, PathBuf)>),
    /// The vault deleted an empty note: it leaves this window's history.
    PathRemoved(PathBuf),
    /// The title field of the pane with this serial (a message from a pane
    /// that has since been replaced is ignored).
    Title(u32, TitleEvent),
    /// VLT-08: the file of this note changed on disk (and isn't what Burrow
    /// wrote), or is gone. Ignored if the window shows another note by now.
    ChangedOnDisk(PathBuf),
    DeletedOnDisk(PathBuf),
    /// `ChangedOnDisk` again, for a pane that hadn't loaded yet (the count
    /// of tries so far).
    DiskRetry(PathBuf, u32),
    /// A button of the pane with this serial's disk banner (VLT-08).
    Notice(u32, NoticeAction),
    Sidebar(SidebarEvent),
    /// NAV-07: Alt+Left and Alt+Right.
    Back,
    Forward,
    /// F9.
    ToggleSidebar,
    /// Ctrl+M (ED-06), for this window only.
    SetRaw(bool),
    /// PROP-03: the vault's stored property types changed.
    PropertyTypesChanged,
    /// Rename Note… and F2: the title field takes focus.
    RenameNote,
    /// `win.rename-folder`, and F2 on a folder row (NAV-03): the folder's
    /// rename popover, over its row.
    RenameFolder(PathBuf),
    /// `win.move-to`: the Move To… dialog for a note or folder.
    MoveTo(PathBuf),
    /// The Move To… dialog closed.
    MoveToClosed,
    /// `win.new-folder`: the New Folder popover, over a placeholder row in
    /// this folder (empty: the vault root).
    NewFolder(PathBuf),
    /// Move `from` (a note or folder) into the folder `into` (empty: the
    /// vault root): Move To… and a drop on the tree (NOTE-06).
    MoveInto {
        from: PathBuf,
        into: PathBuf,
    },
    /// A folder rename's or a move's worker is done. `into` is the folder
    /// the item went into, to open it in this window's tree.
    MoveDone {
        what: String,
        rename: bool,
        into: Option<PathBuf>,
        result: Box<Result<MoveOutcome, MoveError>>,
    },
    /// A title rename's worker is done (NOTE-04). Boxed: `RenameFailure`
    /// and the outcome are large.
    TitleMoved {
        from: PathBuf,
        explicit: bool,
        result: Box<Result<(PathBuf, MoveOutcome), RenameFailure>>,
    },
    /// A leave or close was refused because a move is renaming this window's
    /// note and its edits can't be saved yet.
    MoveHeld,
    /// A move has been running for half a second: "Updating links…".
    MoveSlow,
    /// NOTE-07: Move to Trash (`win.trash`, Delete in the tree): a folder
    /// with files asks first (E4).
    Trash(PathBuf),
    /// E4 was confirmed. The ident is the item's (device, inode) when the
    /// question was asked: the answer applies to that item only.
    TrashConfirmed(PathBuf, Option<(u64, u64)>),
    /// A folder's files were counted on a worker: the count (or why it
    /// couldn't be read) and the folder's ident when the count began.
    FolderCounted(PathBuf, Option<(u64, u64)>, Result<u64, String>),
    /// "Delete Permanently?" was confirmed (no trash here); same ident.
    DeleteConfirmed(PathBuf, Option<(u64, u64)>),
    /// Another window trashed (or deleted) this note or folder: if this
    /// window shows a note in it, it moves on.
    Trashed(PathBuf),
    /// E3's Undo took the item back: this window shows `reopen` again if it
    /// still shows `expect`, the note it moved on to.
    TrashUndone {
        reopen: Option<PathBuf>,
        expect: Option<PathBuf>,
    },
    /// Say something, from the vault.
    Toast(String),
    /// `win.new-note-in` (D2, D5): a new note in this folder (empty: the
    /// vault root).
    NewNoteIn(PathBuf),
    /// `win.rename-item` (D1, D2): rename a note (its title field) or a
    /// folder (its popover).
    RenameItem(PathBuf),
    /// `win.show-in-files` (D1, D2, D5): the item in the file manager.
    ShowInFiles(PathBuf),
    /// `win.copy-link` (NAV-02): the note's link on the clipboard (LINK-06).
    /// An empty path means the note shown in this window.
    CopyLink(PathBuf),
    /// FILE-02: the autosave timer ran out.
    Autosave,
    /// The note was edited: the autosave timer restarts.
    Edited,
    /// FILE-04: the failed-save toast's Retry.
    RetrySave,
    /// close-request, Ctrl+W, or the vault closing every window.
    Close,
    /// The vault's tree changed (renamed, moved, notes or folders appeared
    /// or went): the sidebar re-opens its folders and finds the open note
    /// again, and the empty state says whether the vault has notes.
    TreeChanged,
    /// VLT-07: the vault's index is built (or the worker failed; ask
    /// `Vault::index_status`). Links in the open note were treated as
    /// resolved until now. Links restyle, and the backlinks fill.
    IndexReady,
    /// LINK-05: what links resolve against changed. Sent once per burst of
    /// changes; the open note's links are restyled.
    CatalogChanged,
    /// LINK-03: the index took changes to these paths (debounced 150 ms):
    /// the backlinks may differ.
    IndexChanged(std::sync::Arc<[PathBuf]>),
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
    OpenResult(search_view::Open),
    /// NAV-05: another window chose a result in note `path`, which this
    /// window shows (or opened it here, in a new window): if it still
    /// shows it, go there and show `query`'s
    /// matches until the note is edited or replaced, or `from`'s search
    /// (that window, at that search generation) closes or changes.
    Reveal {
        path: PathBuf,
        to: Goto,
        query: Option<String>,
        from: (WinId, u64),
    },
    /// NAV-05: window `from`'s search closed or changed: matches it put
    /// here at a generation before `before` go.
    ForgetReveal {
        from: WinId,
        before: u64,
    },
    /// NAV-06, ED-10: a tag (no `#`) was clicked in the shown note's text
    /// or its properties, or Alt+Entered: the tag filter for it.
    ShowTag(String),
    /// What the tag filter page asks for.
    TagEvent(TagOut),
    /// ED-21: Ctrl+F (`win.find`): the find bar, its entry focused.
    Find,
    /// Open the find bar with this text (the leak probe).
    #[cfg_attr(
        not(feature = "dev"),
        expect(dead_code, reason = "only the developer harness sends it")
    )]
    FindFor(String),
    /// ED-21: Ctrl+G (`win.find-next`, true) and Ctrl+Shift+G
    /// (`win.find-previous`): the next or previous match.
    FindStep(bool),
    /// ED-13: Insert… (`win.insert`): the insert menu at the cursor.
    Insert,
    /// WIN-04: a breakpoint applied or went: the window's `layout` says
    /// which now.
    Layout,
    /// WIN-04: the focus the 500 sp breakpoint dropped couldn't go back:
    /// the shown page's own focus takes it (`focus_fallback`).
    FocusFallback,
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
    fn paged(self) -> bool {
        self != Layout::Wide
    }
}

/// What the sidebar shows under its header (NAV-01, NAV-05, NAV-06). The
/// tree stays in the stack, so its state survives each swap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    /// The tree and its Tags section.
    Tree,
    /// The search page, in place of both.
    Search,
    /// The tag filter, in place of both.
    Tag,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Side::Tree => "tree",
            Side::Search => "search",
            Side::Tag => "tag",
        }
    }
}

/// NAV-05: whether matches another window put here (`by`: that window and
/// its search generation then) go when window `from` says its searches
/// before generation `before` are over.
fn reveal_forgotten(by: Option<(WinId, u64)>, from: WinId, before: u64) -> bool {
    by.is_some_and(|(win, generation)| win == from && generation < before)
}

pub struct NoteWindow {
    id: WinId,
    vault: Vault,
    shown: PaneSlot,
    /// The toast overlay is declared in `view!`; the model holds it to add
    /// toasts from anywhere in `update`.
    toasts: adw::ToastOverlay,
    /// The slot in the content stack that a note's pane goes into. The pane
    /// (a fresh editor, header and scroller per note) is built by hand; the
    /// slot is declared in `view!`.
    pane_bin: adw::Bin,
    /// Which page of the content stack shows.
    page: Page,
    /// E5's description, with the vault's path in it.
    empty_text: String,
    switcher: Controller<Switcher>,
    /// WIN-02: the breadcrumb's segments.
    breadcrumb: Vec<String>,
    /// The note's name (or "Burrow"): the page and window title.
    title: String,
    /// Set when a note was just shown: it takes focus once the window has
    /// updated its widgets (the stack must show the pane first).
    focus: PendingFocus,
    /// The split view (`view!`), held to read and set which page shows.
    split: adw::NavigationSplitView,
    /// The page the split view shows once the widgets have caught up: the
    /// note (`true`) or the sidebar. Only a collapsed split view has pages.
    want_content: Option<bool>,
    /// WIN-04: the window's width class. Set by the breakpoints as they
    /// apply (`Layout` follows), so `view!` never sees a stale value.
    layout: Rc<LayoutCells>,
    /// The width class `Layout` last acted on.
    acted: Layout,
    /// The focus the 500 sp breakpoint dropped, to give back (`after_update`).
    refocus: Option<gtk::Widget>,
    /// FILE-04: the persistent "Couldn't save" toast while it is showing.
    save_toast: Rc<RefCell<Option<adw::Toast>>>,
    /// FILE-02: the pending autosave timeout. The timeout clears this itself
    /// when it runs, so a stale id is never removed.
    autosave: Rc<Cell<Option<glib::SourceId>>>,
    /// The sidebar tree's handle (`SidebarView::sidebar`).
    sidebar: Sidebar,
    /// NAV-01: the sidebar tree, whose events come in as `WinMsg::Sidebar`.
    sidebar_view: Controller<SidebarView>,
    rename: gio::SimpleAction,
    /// ED-13: `win.insert`, Insert…: on while the note shown is one Burrow
    /// edits (the live editor, not read-only).
    insert: gio::SimpleAction,
    /// ED-21: `win.find`, `win.find-next` and `win.find-previous`: on while
    /// a note that can be searched shows (§20).
    find: [gio::SimpleAction; 3],
    /// F9's choice for a wide window (saved as `sidebar-shown`). A narrow
    /// window has pages instead, and leaves it alone (§20).
    sidebar_shown: bool,
    raw: gio::SimpleAction,
    history: History,
    closed: bool,
    /// A folder's files are being counted for a Move to Trash; another
    /// request waits for the answer.
    counting: bool,
    /// Counts the panes this window has made, to tell their messages apart.
    serial: u32,
    /// The other notes' names in the shown note's folder, read when the
    /// title field takes focus and used while it is typed in.
    siblings: Option<(PathBuf, Vec<String>)>,
    /// The "can't be used" toast while it is up: a new one replaces it.
    char_toast: Option<adw::Toast>,
    /// "Updating links…" while a slow move runs.
    progress_toast: Option<adw::Toast>,
    /// LINK-03: the header's backlinks button and its popover.
    backlinks: Controller<backlinks::Backlinks>,
    /// NAV-04: the quick switcher while it is open, to refresh when the
    /// index changes.
    quick: Option<Controller<QuickSwitcher>>,
    /// NAV-02: the Move To… dialog while it is open.
    move_to_dialog: Option<Controller<MoveDialog>>,
    /// NAV-05: the sidebar's search page.
    search: Controller<SearchView>,
    /// NAV-06: the sidebar's tag filter page.
    tags: Controller<TagView>,
    /// Which page of the sidebar shows.
    side: Side,
    /// The newest tag lookup's generation, and its tag as shown (empty: no
    /// filter). Answers for any other generation are dropped.
    tag_gen: u64,
    tag_name: String,
    /// NAV-01: the tag list the Tags section shows (`Vault::tags`).
    tags_shown: Option<Rc<Vec<(String, usize)>>>,
    /// The last question generation this window used, for searches and tag
    /// lookups alike (`next_generation`), so `Found::Indexing` names one
    /// question.
    generation: u64,
    /// The generation of the newest search asked, and its query (empty: no
    /// search). Answers for any other generation are dropped.
    search_gen: u64,
    search_query: String,
    /// NAV-05: the windows this window's search put matches in (a result
    /// opened there): told to forget them when the search closes or its
    /// query changes.
    revealed: std::collections::BTreeSet<WinId>,
    /// The window (and its search generation) whose search put the shown
    /// note's matches here, if another's did.
    revealed_by: Option<(WinId, u64)>,
}

/// Focus to give once the widgets have caught up with the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingFocus {
    None,
    /// The note's editor body (a note was just shown).
    Body,
    /// The title field, selected (F2, Rename Note…).
    Title,
}

/// The pages of the content stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// A note's pane.
    Note,
    /// E5, an empty vault.
    NoNotes,
    /// A vault with notes, none open here.
    NoneOpen,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Page::Note => "note",
            Page::NoNotes => "no-notes",
            Page::NoneOpen => "none-open",
        }
    }
}

/// If the move is still running after half a second, say so.
fn watch_slow(tx: relm4::Sender<WinMsg>) {
    glib::timeout_add_local_once(Duration::from_millis(500), move || {
        tx.send(WinMsg::MoveSlow).ok();
    });
}

/// What a note or folder is called in a toast or a title: a note's stem, a
/// folder's name.
fn item_name(rel: &Path) -> String {
    if burrow_core::vault::is_note_path(rel) {
        of_path(rel)
    } else {
        rel.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// Why New Folder failed, for under the popover's entry.
fn folder_error_text(e: &FolderError) -> String {
    match e {
        FolderError::Busy => failure_text(&MoveError::Busy, "", false),
        FolderError::Taken => gettext("This name is already taken"),
        FolderError::Invalid => gettext("This name can’t be used"),
        FolderError::Io(e) => {
            eprintln!("burrow: can't create the folder: {e}");
            gettext("Couldn’t create the folder")
        }
    }
}

/// Where opening a note goes (WIN-01): a note is open in one window only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    /// It is the note shown here.
    Here,
    /// Another window has it: that one comes forward.
    Owner(WinId),
    /// A new window opens it (or comes forward, if one has it).
    NewWindow,
    /// No window has it: it opens here.
    Open,
}

/// The rule behind `NoteWindow::route`, over what it reads: the note shown
/// here, the window that has `path` and this window's id (`me`). A note this
/// window has is never "another window's".
fn route_for(
    shown: Option<&Path>,
    owner: Option<WinId>,
    me: WinId,
    path: &Path,
    new_window: bool,
) -> Route {
    if new_window {
        Route::NewWindow
    } else if shown == Some(path) {
        Route::Here
    } else if let Some(owner) = owner.filter(|o| *o != me) {
        Route::Owner(owner)
    } else {
        Route::Open
    }
}

/// What showing a history entry comes to: a note that is gone isn't tried,
/// nor is one another window has; `show` runs for the rest.
fn step_for(visible: bool, open_elsewhere: bool, show: impl FnOnce() -> bool) -> Step {
    if !visible {
        Step::Gone
    } else if open_elsewhere || !show() {
        Step::Skip
    } else {
        Step::Shown
    }
}

/// A plain toast on `toasts`.
pub(super) fn add_toast(toasts: &adw::ToastOverlay, title: String) {
    toasts.add_toast(adw::Toast::builder().title(title).use_markup(false).build());
}

/// The toast overlay of a note window, for what has no `NoteWindow` in hand
/// (the application's Show in Files). `None` for any other window.
pub(super) fn toast_overlay(window: &gtk::Window) -> Option<adw::ToastOverlay> {
    window
        .downcast_ref::<adw::ApplicationWindow>()?
        .content()?
        .downcast()
        .ok()
}

/// Whether a failed move says the vault may be partly changed.
fn may_have_changed_vault(e: &MoveError) -> bool {
    matches!(
        e,
        MoveError::Links {
            unrestored: true,
            ..
        } | MoveError::PartlyMoved { .. }
    )
}

/// The toast for a refused or failed title rename, if it needs one: a title
/// that is invalid or taken only reverts the field.
fn rename_failure_text(e: &RenameFailure, rel: &Path) -> Option<String> {
    let name = of_path(rel);
    match e {
        RenameFailure::Title(_) | RenameFailure::Move(MoveError::Taken) => None,
        RenameFailure::Move(m) => {
            if let MoveError::Rename(io) = m {
                eprintln!("burrow: can't rename {}: {io}", rel.display());
            }
            Some(match m {
                // The note changed under the rename, not a move gone wrong:
                // `failure_text`'s words for these are about moves.
                MoveError::Invalid | MoveError::Changed => {
                    gettext_f("Couldn’t rename “{name}”", &[("name", &name)])
                }
                m => failure_text(m, &name, true),
            })
        }
    }
}

/// WIN-02: the breadcrumb's segments: the vault's name, then the note's
/// folders ("Notes", "Projects", "2026"); just the vault's name for a root
/// note.
fn breadcrumb_for(rel: Option<&Path>, vault_name: &str) -> Vec<String> {
    let mut crumbs = vec![vault_name.to_owned()];
    if let Some(dir) = rel.and_then(Path::parent) {
        crumbs.extend(dir.iter().map(|c| c.to_string_lossy().into_owned()));
    }
    crumbs
}

/// E5's description: the vault's path in monospace, so the sentence is
/// markup. Markup in a translation is a risk, so only the path (escaped)
/// carries any.
fn empty_description(root: &Path) -> String {
    let path = tilde(root);
    gettext_f(
        "Notes are plain Markdown files in {path}.",
        &[(
            "path",
            &format!("<tt>{}</tt>", glib::markup_escape_text(&path)),
        )],
    )
}

relm4::new_action_group!(AppGroup, "app");
relm4::new_stateless_action!(NewWindowAction, WinGroup, "new-window");
relm4::new_stateless_action!(ShowSyntaxAction, WinGroup, "show-syntax");
relm4::new_stateless_action!(InsertAction, WinGroup, "insert");
relm4::new_stateless_action!(RenameNoteAction, WinGroup, "rename-note");
relm4::new_stateless_action!(PreferencesAction, AppGroup, "preferences");
relm4::new_stateless_action!(ShortcutsAction, WinGroup, "shortcuts");
relm4::new_stateless_action!(AboutAction, AppGroup, "about");

/// WIN-03, board D4.
fn main_menu() -> gio::Menu {
    relm4::menu! {
        menu: {
            section! {
                &gettext("New Window") => NewWindowAction,
                &gettext("Show Markdown Syntax") => ShowSyntaxAction,
            },
            section! {
                &gettext("Insert…") => InsertAction,
                &gettext("Rename Note…") => RenameNoteAction,
            },
            section! {
                &gettext("Preferences") => PreferencesAction,
                &gettext("Keyboard Shortcuts") => ShortcutsAction,
                &gettext("About Burrow") => AboutAction,
            }
        }
    }
    // ED-13: Ctrl+/ is the editor's own key (it overrides GtkTextView's
    // `select-all` there, §14), so it is shown, not an accelerator: in an
    // entry it still selects all.
    context_menu::with_accels(
        menu,
        &[("win.insert", "<Control>slash"), ("win.rename-note", "F2")],
    )
}

#[relm4::component(pub)]
impl Component for NoteWindow {
    type Init = WinInit;
    type Input = WinMsg;
    type Output = ();
    type CommandOutput = ();

    view! {
        adw::ApplicationWindow {
            set_default_size: (width, height),
            // WIN-04: 360 × 360. A window with breakpoints doesn't take its
            // minimum from its content.
            set_width_request: MIN_WINDOW,
            set_height_request: MIN_WINDOW,
            // Kept current by `after_update`, which skips unchanged titles.
            set_title: Some(&model.title),

            // WIN-04 (G1, G3): below 600 sp the sidebar and the note are
            // separate pages (`breakpoint`).
            add_breakpoint: breakpoint(
                NARROW_SP,
                LayoutCells::set_narrow,
                Some(split),
                &model.layout,
                &sender,
            ),

            #[local_ref]
            toasts -> adw::ToastOverlay {
                // WIN-04 (G1, G5): below 500 sp, also the backlinks sheet and
                // the properties summary row (`breakpoint`). A breakpoint bin
                // wants a size request: less than the window's 360 × 360,
                // which includes its frame.
                #[wrap(Some)]
                set_child = &adw::BreakpointBin {
                    set_width_request: 300,
                    set_height_request: 300,
                    add_breakpoint: breakpoint(
                        COMPACT_SP,
                        LayoutCells::set_compact,
                        None,
                        &model.layout,
                        &sender,
                    ),

                    // LINK-03, G5: the backlinks sheet, over the whole window.
                    // The backlinks component fills and opens it.
                    #[wrap(Some)]
                    #[local_ref]
                    set_child = sheet -> adw::BottomSheet {
                        #[wrap(Some)]
                        #[local_ref]
                        set_content = split -> adw::NavigationSplitView {
                            set_min_sidebar_width: SIDEBAR_WIDTH,
                            set_max_sidebar_width: SIDEBAR_WIDTH,
                            set_show_content: true,
                            // F9. NavigationSplitView can't hide its sidebar while it
                            // is expanded; collapsing it and showing the content page
                            // does (`update_with_view` shows the page). Narrow, it is
                            // collapsed into pages (WIN-04).
                            #[watch]
                            set_collapsed: model.layout.get().paged() || !model.sidebar_shown,

                            // The sidebar page (A1): the toggle, the vault switcher
                            // (D3) and New Note, then the tree. The search toggle sits
                            // in the header of the note page.
                            #[wrap(Some)]
                            set_sidebar = &adw::NavigationPage {
                                set_title: &vault_name,
                                set_tag: Some("sidebar"),

                                #[wrap(Some)]
                                set_child = &adw::ToolbarView {
                                    add_top_bar = &adw::HeaderBar {
                                        // These don't take focus on a click: focus
                                        // leaving the tree puts its highlight back on
                                        // the open note, and New Note reads it
                                        // (NOTE-02), as Ctrl+N does.
                                        // A narrow window has pages, and F9 (or the
                                        // note's back arrow) moves between them (G3).
                                        pack_start = &gtk::Button {
                                            set_icon_name: "sidebar-show-symbolic",
                                            set_tooltip_text: Some(&gettext("Hide Sidebar")),
                                            set_action_name: Some("win.toggle-sidebar"),
                                            set_focus_on_click: false,
                                            #[watch]
                                            set_visible: !model.layout.get().paged(),
                                        },
                                        pack_end = &gtk::Button {
                                            set_icon_name: "document-edit-symbolic",
                                            set_tooltip_text: Some(&gettext("New Note")),
                                            set_action_name: Some("win.new-note"),
                                            set_focus_on_click: false,
                                        },
                                        // NAV-05: between the vault switcher and New
                                        // Note (C1 to C4), on while the search shows.
                                        pack_end = &gtk::ToggleButton {
                                            set_icon_name: "system-search-symbolic",
                                            set_tooltip_text: Some(&gettext("Search")),
                                            update_property: &[gtk::accessible::Property::Label(&gettext("Search"))],
                                            set_focus_on_click: false,
                                            #[watch]
                                            #[block_signal(search_toggled)]
                                            set_active: model.side == Side::Search,
                                            connect_toggled[sender] => move |b| {
                                                sender.input_sender().send(WinMsg::SearchToggled(b.is_active())).ok();
                                            } @search_toggled,
                                        },
                                        set_title_widget: Some(model.switcher.widget()),
                                    },
                                    // The tree and its Tags section, or the search
                                    // page (NAV-05) or the tag filter (NAV-06) in
                                    // their place; the tree keeps its state meanwhile.
                                    #[wrap(Some)]
                                    set_content = &gtk::Stack {
                                        add_named[Some(Side::Tree.name())] = &model.sidebar_view.widget().clone() {},
                                        add_named[Some(Side::Search.name())] = &model.search.widget().clone() {},
                                        add_named[Some(Side::Tag.name())] = &model.tags.widget().clone() {},
                                        #[watch]
                                        set_visible_child_name: model.side.name(),
                                    },
                                },
                            },

                            // The note page (WIN-02): the breadcrumb at the start,
                            // the menu at the end.
                            #[wrap(Some)]
                            set_content = &adw::NavigationPage {
                                // AdwNavigationPage wants a title; the note's
                                // replaces this.
                                #[watch]
                                set_title: &model.title,
                                set_tag: Some("content"),

                                #[wrap(Some)]
                                set_child = &adw::ToolbarView {
                                    add_css_class: "view",

                                    // A1 and E5 draw the note page's header on the
                                    // page's own white.
                                    add_top_bar = &adw::HeaderBar {
                                        add_css_class: "flat",
                                        // WIN-04: the back arrow to the sidebar page
                                        // only in a narrow window; F9's collapsed
                                        // wide window has the Show Sidebar button.
                                        #[watch]
                                        set_show_back_button: model.layout.get().paged(),
                                        pack_start = &gtk::Button {
                                            set_icon_name: "sidebar-show-symbolic",
                                            set_tooltip_text: Some(&gettext("Show Sidebar")),
                                            set_action_name: Some("win.toggle-sidebar"),
                                            #[watch]
                                            set_visible: !model.layout.get().paged() && !model.sidebar_shown,
                                        },
                                        // Board A1's inset from the sidebar's edge;
                                        // after the sidebar toggle, the bar's own
                                        // spacing. Trims whole leading folders when
                                        // narrow, so the note's own folder stays.
                                        pack_start = &breadcrumb::Breadcrumb {
                                            add_css_class: "dim-label",
                                            set_valign: gtk::Align::Center,
                                            #[watch]
                                            set_visible: !model.layout.get().paged(),
                                            #[watch]
                                            set_margin_start: if model.sidebar_shown { 12 } else { 0 },
                                            #[watch]
                                            set_segments: &model.breadcrumb,
                                        },
                                        // G1: a narrow note page has the breadcrumb
                                        // in the middle, after the back arrow.
                                        #[watch]
                                        set_show_title: model.layout.get().paged(),
                                        #[wrap(Some)]
                                        set_title_widget = &breadcrumb::Breadcrumb {
                                            add_css_class: "dim-label",
                                            set_valign: gtk::Align::Center,
                                            #[watch]
                                            set_segments: &model.breadcrumb,
                                        },
                                        pack_end = &gtk::MenuButton {
                                            set_icon_name: "open-menu-symbolic",
                                            set_menu_model: Some(&main_menu()),
                                            set_tooltip_text: Some(&gettext("Main Menu")),
                                            set_primary: true,
                                        },
                                        // WIN-02: before the menu, to its left.
                                        pack_end = model.backlinks.widget(),
                                    },

                                    #[wrap(Some)]
                                    set_content = &gtk::Stack {
                                        set_hhomogeneous: false,
                                        set_vhomogeneous: false,

                                        add_named[Some(Page::Note.name())] = &model.pane_bin.clone() {},

                                        // WIN-05, board E5: the empty state of an
                                        // empty vault.
                                        add_named[Some(Page::NoNotes.name())] = &adw::StatusPage {
                                            set_icon_name: Some("text-x-generic-symbolic"),
                                            add_css_class: "compact",
                                            set_title: &gettext("No Notes Yet"),
                                            set_description: Some(&model.empty_text),

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 18,

                                                gtk::Button {
                                                    set_label: &gettext("New Note"),
                                                    set_action_name: Some("win.new-note"),
                                                    // As the header's New Note.
                                                    set_focus_on_click: false,
                                                    add_css_class: "pill",
                                                    add_css_class: "suggested-action",
                                                    set_halign: gtk::Align::Center,
                                                    set_width_request: 220,
                                                },
                                                gtk::Box {
                                                    set_spacing: 6,
                                                    set_halign: gtk::Align::Center,
                                                    add_css_class: "dim-label",

                                                    gtk::Label { set_label: &gettext("or press") },
                                                    gtk::Label {
                                                        set_label: &gettext("Ctrl"),
                                                        add_css_class: "keycap",
                                                    },
                                                    gtk::Label { set_label: "+" },
                                                    gtk::Label {
                                                        set_label: "N",
                                                        add_css_class: "keycap",
                                                    },
                                                },
                                            },
                                        },

                                        // A vault with notes, in a window with none
                                        // open: no Ctrl+N hint.
                                        add_named[Some(Page::NoneOpen.name())] = &adw::StatusPage {
                                            set_icon_name: Some("text-x-generic-symbolic"),
                                            add_css_class: "compact",
                                            set_title: &gettext("No Note Open"),
                                            set_description: Some(&gettext(
                                                "Choose a note in the sidebar, or create a new one.",
                                            )),

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 18,

                                                gtk::Button {
                                                    set_label: &gettext("New Note"),
                                                    set_action_name: Some("win.new-note"),
                                                    // As the header's New Note.
                                                    set_focus_on_click: false,
                                                    add_css_class: "pill",
                                                    add_css_class: "suggested-action",
                                                    set_halign: gtk::Align::Center,
                                                    set_width_request: 220,
                                                },
                                            },
                                        },

                                        // After the pages: naming one before it is
                                        // added warns (`Child name not found`).
                                        #[watch]
                                        set_visible_child_name: model.page.name(),
                                    },
                                },
                            },
                        },
                    },
                },
            },
        }
    }

    fn init(
        init: WinInit,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let (width, height) = restored_size(&init.state);
        let vault_name = init.vault.name();
        let sidebar_view = SidebarView::builder()
            .launch(SidebarInit {
                store: init.vault.tree(),
                expanded: init.vault.expanded(),
            })
            .forward(sender.input_sender(), WinMsg::Sidebar);
        let sidebar = sidebar_view.model().sidebar().clone();
        init.vault.register_sidebar(init.id, sidebar.clone());
        let switcher = Switcher::builder()
            .launch(SwitcherInit {
                name: vault_name.clone(),
                current: init.vault.root(),
                recent: crate::settings::recent_vaults(&init.vault.app_settings()),
            })
            .detach();

        // Window actions. Their accelerators are set once, app-wide
        // (`app::run`).
        let action = |name: &str, msg: fn() -> WinMsg| {
            let act = gio::SimpleAction::new(name, None);
            let s = sender.clone();
            act.connect_activate(move |_, _| {
                s.input_sender().send(msg()).ok();
            });
            root.add_action(&act);
            act
        };
        action("toggle-sidebar", || WinMsg::ToggleSidebar);
        action("back", || WinMsg::Back);
        action("forward", || WinMsg::Forward);
        action("new-note", || WinMsg::NewNote);
        // Ctrl+O (NAV-04, §14): an application accelerator; GtkTextView
        // has no Ctrl+O binding (§6.1 G16).
        action("quick-switcher", || WinMsg::QuickSwitcher);
        // Ctrl+Shift+F (NAV-05, §14): an application accelerator; no widget
        // in the window binds the key (§6.1 G16).
        action("search", || WinMsg::Search);
        action("retry-save", || WinMsg::RetrySave);
        // Ctrl+? (§14): the Keyboard Shortcuts dialog, over this window.
        let shortcuts = gio::SimpleAction::new("shortcuts", None);
        // Weak: the window owns the action, so a strong capture would keep
        // every closed window alive.
        let w = root.downgrade();
        shortcuts.connect_activate(move |_, _| {
            if let Some(w) = w.upgrade() {
                crate::app::shortcuts::present(&w);
            }
        });
        root.add_action(&shortcuts);
        // On while a note shows.
        let rename = action("rename-note", || WinMsg::RenameNote);
        rename.set_enabled(false);
        // ED-13: on while a note Burrow edits shows (`show_note`).
        let insert = action("insert", || WinMsg::Insert);
        insert.set_enabled(false);
        // Ctrl+F (ED-21, §14): an application accelerator; no widget in the
        // window binds it (docs/editor-notes.md, binding audit). Ctrl+G and
        // Ctrl+Shift+G are also every GtkSearchEntry's own next and previous
        // match (Move To…'s folder list steps with them), so they are a
        // bubble-phase window shortcut, as F2 is: a focused search entry
        // handles them first, where an application accelerator would run
        // before it (§6.1 G16).
        let find = [
            action("find", || WinMsg::Find),
            action("find-next", || WinMsg::FindStep(true)),
            action("find-previous", || WinMsg::FindStep(false)),
        ];
        for a in &find {
            a.set_enabled(false);
        }
        // F2 is window-wide, and also the tree's own key (NAV-03), so it is
        // a bubble-phase shortcut: the focused tree sees it first and
        // handles it, where an application accelerator would run before it
        // (§6.1 G16).
        let f2 = gtk::ShortcutController::new();
        f2.set_propagation_phase(gtk::PropagationPhase::Bubble);
        f2.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("F2"),
            Some(gtk::NamedAction::new("win.rename-note")),
        ));
        root.add_controller(f2);
        let steps = gtk::ShortcutController::new();
        steps.set_propagation_phase(gtk::PropagationPhase::Bubble);
        for (keys, action) in [
            ("<Control>g", "win.find-next"),
            ("<Control><Shift>g", "win.find-previous"),
        ] {
            steps.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(keys),
                Some(gtk::NamedAction::new(action)),
            ));
        }
        root.add_controller(steps);
        // The row actions the sidebar's context menus call (NAV-02: D1, D2,
        // D5; `context_menu`). Their names and parameter are fixed: a string,
        // the item's vault-relative path (empty for the vault root or, for
        // `copy-link`, the open note).
        let item_action = |name: &str, msg: fn(PathBuf) -> WinMsg| {
            let act = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
            let s = sender.clone();
            act.connect_activate(move |_, param| {
                let rel = param.and_then(|p| p.get::<String>()).unwrap_or_default();
                s.input_sender().send(msg(PathBuf::from(rel))).ok();
            });
            root.add_action(&act);
        };
        item_action("rename-folder", WinMsg::RenameFolder);
        item_action("move-to", WinMsg::MoveTo);
        item_action("new-folder", WinMsg::NewFolder);
        item_action("copy-link", WinMsg::CopyLink);
        item_action("open-in-new-window", WinMsg::OpenInNewWindow);
        item_action("rename-item", WinMsg::RenameItem);
        item_action("show-in-files", WinMsg::ShowInFiles);
        item_action("trash", WinMsg::Trash);
        item_action("new-note-in", WinMsg::NewNoteIn);
        // Alt+Left and Alt+Right (NAV-07) are also GtkSourceView's
        // `move-words`: the focused view would take them. A capture-phase
        // window shortcut sees them first (not an app accelerator, which
        // §6.1 G16 keeps for keys the widgets don't want) and the editor
        // never moves the cursor (docs/editor-notes.md, binding audit).
        let nav = gtk::ShortcutController::new();
        nav.set_propagation_phase(gtk::PropagationPhase::Capture);
        for (keys, action) in [
            ("<Alt>Left|<Alt>KP_Left", "win.back"),
            ("<Alt>Right|<Alt>KP_Right", "win.forward"),
        ] {
            nav.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(keys),
                Some(gtk::NamedAction::new(action)),
            ));
        }
        root.add_controller(nav);
        // Ctrl+Shift+B (LINK-03): an application accelerator, like the other
        // window actions: no widget in the window uses the key (§6.1 G16).
        action("backlinks", || WinMsg::ShowBacklinks);
        // ED-18: the Xvfb runs' paste and drop hooks (BURROW_DEV_HOOKS=1).
        crate::hooks::install_window_hooks(&root);
        let new_window = gio::SimpleAction::new("new-window", None);
        let v = init.vault.clone();
        new_window.connect_activate(move |_, _| {
            v.new_window_on_recent();
        });
        root.add_action(&new_window);
        // Ctrl+M is per window; the setting only says what a window starts
        // with.
        let raw = gio::SimpleAction::new_stateful(
            "show-syntax",
            None,
            &init
                .vault
                .app_settings()
                .boolean("show-markdown-syntax")
                .to_variant(),
        );
        let s = sender.clone();
        raw.connect_activate(move |a, _| {
            let on = !a.state().and_then(|v| v.get::<bool>()).unwrap_or(false);
            a.set_state(&on.to_variant());
            s.input_sender().send(WinMsg::SetRaw(on)).ok();
        });
        root.add_action(&raw);
        let s = sender.clone();
        let (v, id) = (init.vault.clone(), init.id);
        root.connect_close_request(move |_| {
            // FILE-04: save first, and ask if that fails. The window closes
            // from `Close` once that is settled.
            let (s, v) = (s.clone(), v.clone());
            glib::spawn_future_local(async move {
                // `false` is Cancel, or another confirmation is already open.
                if v.confirm_leave(Some(&[id])).await {
                    s.input_sender().send(WinMsg::Close).ok();
                }
            });
            glib::Propagation::Stop
        });

        let sheet = adw::BottomSheet::new();
        let split = adw::NavigationSplitView::new();
        let backlinks = backlinks::Backlinks::builder()
            .launch((init.vault.clone(), sheet.clone()))
            .forward(sender.input_sender(), WinMsg::OpenBacklink);
        let search = SearchView::builder()
            .launch(())
            .forward(sender.input_sender(), WinMsg::SearchEvent);
        let tags = TagView::builder()
            .launch(())
            .forward(sender.input_sender(), WinMsg::TagEvent);
        let toasts = adw::ToastOverlay::new();
        // `view!` places these by reference (`local_ref`).
        let (sheet, split) = (&sheet, &split);
        let mut model = NoteWindow {
            id: init.id,
            empty_text: empty_description(&init.vault.root()),
            vault: init.vault,
            shown: init.slot,
            toasts: toasts.clone(),
            pane_bin: adw::Bin::new(),
            page: Page::NoneOpen,
            switcher,
            breadcrumb: Vec::new(),
            title: gettext("Burrow"),
            focus: PendingFocus::None,
            split: split.clone(),
            want_content: None,
            layout: Rc::new(LayoutCells::new(&root)),
            acted: Layout::Wide,
            refocus: None,
            save_toast: Rc::default(),
            autosave: Rc::default(),
            sidebar,
            sidebar_view,
            rename,
            insert,
            find,
            sidebar_shown: init.state.sidebar_shown,
            raw,
            history: History::default(),
            closed: false,
            counting: false,
            serial: 0,
            siblings: None,
            char_toast: None,
            progress_toast: None,
            backlinks,
            quick: None,
            move_to_dialog: None,
            search,
            tags,
            side: Side::Tree,
            tag_gen: 0,
            tag_name: String::new(),
            tags_shown: None,
            generation: 0,
            search_gen: 0,
            search_query: String::new(),
            revealed: Default::default(),
            revealed_by: None,
        };
        let mut widgets = view_output!();
        // NAV-01: the Tags section, if the index is there already.
        model.refresh_tags(None);
        match init.note {
            Some(rel) if model.show(rel.clone(), &sender) => {}
            _ => model.show_empty(),
        }
        // The first show happened after the widgets were built: apply it.
        model.update_view(&mut widgets, sender.clone());
        split.set_show_content(true);
        model.after_update(&root, &sender);
        ComponentParts { model, widgets }
    }

    fn update_with_view(
        &mut self,
        widgets: &mut Self::Widgets,
        msg: WinMsg,
        sender: ComponentSender<Self>,
        root: &Self::Root,
    ) {
        self.update(msg, sender.clone(), root);
        if self.closed {
            // The window is gone (`Close`): nothing to update.
            return;
        }
        self.update_view(widgets, sender.clone());
        // After `set_collapsed`: only a collapsed split view has pages.
        if let Some(content) = self.want_content.take() {
            self.split.set_show_content(content);
        }
        self.after_update(root, &sender);
    }

    fn update(&mut self, msg: WinMsg, sender: ComponentSender<Self>, root: &Self::Root) {
        if self.closed {
            return;
        }
        match msg {
            WinMsg::Open(rel) | WinMsg::Sidebar(SidebarEvent::Open(rel)) => {
                self.open(rel, &sender);
            }
            WinMsg::Sidebar(SidebarEvent::Tag(tag)) | WinMsg::ShowTag(tag) => {
                self.show_tag(tag, root);
            }
            WinMsg::TagEvent(TagOut::Open(o)) => self.open_result(o, &sender),
            WinMsg::TagEvent(TagOut::Close) => self.close_tag(),
            // F2 on a note in the tree: open it (unless it is open), then
            // the title.
            WinMsg::Sidebar(SidebarEvent::Rename(rel)) => self.rename_note_row(rel, &sender),
            WinMsg::RenameItem(rel) => {
                if self.sidebar.folder_item(&rel).is_some() {
                    self.rename_folder(rel, &sender);
                } else {
                    self.rename_note_row(rel, &sender);
                }
            }
            WinMsg::Trash(rel) | WinMsg::Sidebar(SidebarEvent::Trash(rel)) => {
                self.trash_request(rel, &sender);
            }
            WinMsg::FolderCounted(rel, asked, counted) => {
                self.counting = false;
                self.folder_counted(rel, asked, counted, &sender);
            }
            WinMsg::TrashConfirmed(rel, asked) => {
                if self.still_the_item(&rel, asked) {
                    self.trash_now(rel, &sender);
                }
            }
            WinMsg::DeleteConfirmed(rel, asked) => {
                if self.still_the_item(&rel, asked) {
                    self.delete_now(rel, &sender);
                }
            }
            WinMsg::Trashed(gone) => self.leave_trashed(&gone, &sender),
            WinMsg::TrashUndone { reopen, expect } => {
                if let Some(note) = reopen
                    && self.shown_rel() == expect
                    && self.vault.visible(&note)
                {
                    self.open(note, &sender);
                }
            }
            WinMsg::Toast(text) => self.toast(text),
            WinMsg::NewNoteIn(folder) => self.new_note(&sender, Some(folder)),
            WinMsg::ShowInFiles(rel) => self.show_in_files(rel, root),
            WinMsg::RenameNote => self.focus_title(),
            // ED-21: not behind a dialog (the quick switcher, Move To…,
            // Unsaved Changes), as `quick_switcher`.
            WinMsg::Find | WinMsg::FindFor(_) | WinMsg::FindStep(_) if self.behind_dialog(root) => {
            }
            // Ctrl+F is about the note: a narrow window shows its page
            // first (§20), so the find bar opens where it can be seen.
            WinMsg::Find => {
                self.reveal_note_page();
                if let Some(p) = self.shown.borrow().as_ref() {
                    p.find();
                }
            }
            WinMsg::FindFor(text) => {
                self.reveal_note_page();
                if let Some(p) = self.shown.borrow().as_ref() {
                    p.find_for(&text);
                }
            }
            WinMsg::FindStep(forward) => {
                if let Some(p) = self.shown.borrow().as_ref() {
                    p.find_step(forward);
                }
            }
            // ED-13: not behind a dialog, as find.
            WinMsg::Insert if self.behind_dialog(root) => {}
            WinMsg::Insert => {
                if let Some(p) = self.shown.borrow().as_ref() {
                    p.open_insert_menu();
                }
            }
            WinMsg::Sidebar(SidebarEvent::RenameFolder(rel)) => {
                sender.input_sender().send(WinMsg::RenameFolder(rel)).ok();
            }
            WinMsg::RenameFolder(rel) => self.rename_folder(rel, &sender),
            WinMsg::NewFolder(parent) => self.new_folder(parent),
            WinMsg::MoveTo(rel) => self.move_to(rel, root, &sender),
            WinMsg::MoveToClosed => self.move_to_dialog = None,
            WinMsg::MoveInto { from, into }
            | WinMsg::Sidebar(SidebarEvent::MoveInto { from, into }) => {
                self.start_move(from, into, &sender);
            }
            WinMsg::MoveDone {
                what,
                rename,
                into,
                result,
            } => self.move_done(what, rename, into, *result),
            WinMsg::CopyLink(rel) => self.copy_link(rel, root),
            WinMsg::Sidebar(SidebarEvent::ExpandedChanged) => {
                self.vault.set_expanded(self.sidebar.expanded());
            }
            WinMsg::TreeChanged => {
                self.sidebar.reapply_expanded();
                self.sidebar.select(self.shown_rel().as_deref());
                // WIN-05: "No Notes Yet" is only true while the vault is empty.
                if self.shown.borrow().is_none() {
                    self.show_empty();
                }
            }
            // VLT-07, LINK-05: links resolve against something else now.
            WinMsg::IndexReady | WinMsg::CatalogChanged => {
                let ready = matches!(msg, WinMsg::IndexReady);
                // NAV-05: the search runs again on the finished index (a
                // rescan's refill names no paths).
                if ready {
                    self.rerun_search();
                    self.rerun_tag();
                    self.refresh_tags(None);
                }
                if let Some(p) = self.shown.borrow().as_ref() {
                    p.links_changed();
                }
                // NAV-04: the switcher's rows match against the index.
                if let Some(q) = &self.quick {
                    q.sender().send(quick_switcher::Msg::Refresh).ok();
                }
                // The spinner goes, and the count appears (VLT-07).
                if ready {
                    self.backlinks.sender().send(backlinks::Msg::Refresh).ok();
                }
            }
            WinMsg::PropertyTypesChanged => {
                if let Some(p) = self.shown.borrow().as_ref() {
                    p.property_types_changed();
                }
            }
            WinMsg::IndexChanged(paths) => {
                self.backlinks
                    .sender()
                    .send(backlinks::Msg::Changed(paths.clone()))
                    .ok();
                // NAV-05, NAV-06: what the notes say changed: ask again.
                self.rerun_search();
                self.rerun_tag();
                self.refresh_tags(Some(&paths));
            }
            WinMsg::Found(found) => self.found(found),
            // NAV-05: not behind a dialog either, as Find (the toggle goes
            // back off: it follows `side`).
            WinMsg::Search | WinMsg::SearchToggled(true) | WinMsg::SearchFor(_)
                if self.behind_dialog(root) => {}
            WinMsg::Search => self.open_search(root),
            WinMsg::SearchToggled(true) => self.open_search(root),
            WinMsg::SearchToggled(false) => self.close_search(),
            WinMsg::SearchEvent(SearchOut::Query(q)) => self.ask_search(q),
            WinMsg::SearchEvent(SearchOut::Open(o)) | WinMsg::OpenResult(o) => {
                self.open_result(o, &sender);
            }
            WinMsg::SearchEvent(SearchOut::Close) => self.close_search(),
            WinMsg::SearchFor(text) => {
                self.open_search(root);
                self.search.sender().send(SearchMsg::SetText(text)).ok();
            }
            WinMsg::Reveal {
                path,
                to,
                query,
                from,
            } => {
                // Only for the note it was meant for: an `Open` queued
                // before it may have replaced it.
                if let Some(p) = self.shown.borrow().as_ref().filter(|p| p.rel() == path) {
                    if let Some(q) = query {
                        p.set_search(Some(&Query::parse(&q)));
                        self.revealed_by = Some(from);
                    }
                    p.go_to(to);
                }
            }
            WinMsg::ForgetReveal { from, before } => {
                if reveal_forgotten(self.revealed_by, from, before) {
                    self.revealed_by = None;
                    // This window's own search, if it has one, shows again.
                    let own = Query::parse(&self.search_query);
                    let own = (self.side == Side::Search && !own.is_empty()).then_some(&own);
                    if let Some(p) = self.shown.borrow().as_ref() {
                        p.set_search(own);
                    }
                }
            }
            WinMsg::ShowBacklinks => {
                self.backlinks.sender().send(backlinks::Msg::Popup).ok();
            }
            WinMsg::OpenAt(rel, heading) => {
                self.open_at(rel, heading.map(Goto::Heading), &sender);
            }
            WinMsg::OpenBacklink(o) => self.open_backlink(o, &sender),
            WinMsg::GoToHeading(heading) => {
                if let Some(p) = self.shown.borrow().as_ref() {
                    p.go_to(Goto::Heading(heading));
                }
            }
            WinMsg::GoTo(at) => {
                if let Some(p) = self.shown.borrow().as_ref() {
                    p.go_to(Goto::Pos(at));
                }
            }
            WinMsg::Follow(serial, f) if serial == self.serial => self.follow(f, &sender, root),
            WinMsg::Follow(..) => {}
            WinMsg::OpenInNewWindow(rel) | WinMsg::Sidebar(SidebarEvent::OpenInNewWindow(rel)) => {
                self.vault.new_window(Some(rel));
            }
            WinMsg::SetRaw(on) => {
                if let Some(p) = self.shown.borrow().as_ref() {
                    p.set_raw(on);
                }
            }
            WinMsg::PathRenamed { from, to } => self.apply_renamed(&[(from, to)]),
            WinMsg::PathsRenamed(pairs) => self.apply_renamed(&pairs),
            WinMsg::PathRemoved(gone) => {
                self.history.remove(&gone);
            }
            WinMsg::NewNote => self.new_note(&sender, None),
            WinMsg::QuickSwitcher => self.quick_switcher(root, &sender),
            WinMsg::QuickChoice(choice) => self.quick_choice(choice, &sender),
            WinMsg::QuickClosed => {
                self.quick = None;
                // Focus goes back to the note (a choice that opened one
                // focuses it too).
                if self.page == Page::Note {
                    self.focus = PendingFocus::Body;
                }
            }
            WinMsg::Title(serial, ev) if serial == self.serial => self.title_event(ev, &sender),
            WinMsg::TitleMoved {
                from,
                explicit,
                result,
            } => self.title_moved(from, explicit, *result),
            WinMsg::MoveSlow => self.move_is_slow(),
            WinMsg::MoveHeld => self.toast_busy(),
            WinMsg::Title(..) => {}
            WinMsg::Back => self.step_history(true, &sender),
            WinMsg::Forward => self.step_history(false, &sender),
            // F9: a narrow window switches pages; a wide one shows or hides
            // its sidebar (§20).
            WinMsg::ToggleSidebar if self.narrow() => {
                self.want_content = Some(!self.split.shows_content());
            }
            WinMsg::ToggleSidebar => self.set_sidebar_shown(!self.sidebar_shown, root),
            WinMsg::Layout => self.layout_changed(),
            WinMsg::FocusFallback => self.focus_fallback(root),
            WinMsg::Edited => self.restart_autosave(&sender),
            WinMsg::Autosave => self.save_shown(Pane::autosave),
            WinMsg::RetrySave => {
                // The toast is being dismissed by its own button: drop it
                // here, so a second failure always shows a fresh one.
                let toast = self.save_toast.borrow_mut().take();
                if let Some(t) = toast {
                    t.dismiss();
                }
                self.save_current();
            }
            WinMsg::Close => {
                // Everything was settled before this message (the close
                // request and `Vault::confirm_leave` ask about failed
                // saves), so this save is the last, quiet one.
                if let Some(id) = self.autosave.take() {
                    id.remove();
                }
                let unsaved = self.shown.borrow_mut().as_mut().is_some_and(|p| {
                    p.save(&self.vault);
                    p.needs_decision()
                });
                // A move that began after the close was settled: the window
                // stays until it is done (§20), and closes when asked again.
                if self.move_holds_shown() {
                    self.toast_busy();
                    return;
                }
                if !unsaved {
                    // NOTE-03: the title follows the last edit.
                    self.retitle();
                }
                if unsaved {
                    // The final save failed (after the question, or with none
                    // asked): never close silently. Ask again; the window
                    // closes when that is settled.
                    let (vault, id) = (self.vault.clone(), self.id);
                    let s = sender.input_sender().clone();
                    glib::spawn_future_local(async move {
                        // `false` is Cancel, or another confirmation is open.
                        if vault.confirm_leave(Some(&[id])).await {
                            s.send(WinMsg::Close).ok();
                        }
                    });
                    return;
                }
                self.closed = true;
                // NAV-05: this window's search closes with it, so the
                // matches it put in other windows go: a generation past
                // every one they were put at.
                self.search_gen = self.next_generation();
                self.forget_reveals();
                // NOTE-03: an empty note doesn't outlive its window.
                let blank = self.blank_current();
                *self.shown.borrow_mut() = None;
                if let Some(rel) = blank {
                    self.vault.delete_empty_note(&rel);
                }
                self.vault
                    .set_window_geometry(self.id, root.default_size(), self.sidebar_shown);
                root.destroy();
                self.vault.window_closed(self.id);
            }
            WinMsg::ChangedOnDisk(rel) => self.disk_changed(rel, 0, &sender),
            WinMsg::DiskRetry(rel, tries) => self.disk_changed(rel, tries, &sender),
            WinMsg::DeletedOnDisk(rel) => self.disk_deleted(rel),
            WinMsg::Notice(serial, action) if serial == self.serial => {
                self.notice_action(action, &sender);
            }
            WinMsg::Notice(..) => {}
        }
    }
}

impl NoteWindow {
    fn shown_rel(&self) -> Option<PathBuf> {
        self.shown.borrow().as_ref().map(|p| p.rel())
    }

    /// Open `rel` in this window, as a step in its history (NAV-07). False if
    /// it didn't open (already shown, blocked, or open in another window).
    fn open(&mut self, rel: PathBuf, sender: &ComponentSender<Self>) -> bool {
        self.open_at(rel, None, sender)
    }

    /// `open`, then scroll to `heading` (LINK-01) once the note has loaded.
    /// A followed link takes the same path as a sidebar click (FILE-04: the
    /// note being left is saved first).
    fn open_at(&mut self, rel: PathBuf, to: Option<Goto>, sender: &ComponentSender<Self>) -> bool {
        let cur = self.shown_rel();
        if cur.as_ref() == Some(&rel) {
            // Picked again from the sidebar page: its page (WIN-04).
            self.show_note_page();
            return false;
        }
        let (again, goto) = (rel.clone(), to.clone());
        if !self.leave_ok(sender, move || match goto {
            Some(Goto::Pos(at)) => WinMsg::OpenBacklink(backlinks::Open {
                path: again,
                at,
                new_window: false,
            }),
            Some(Goto::Heading(h)) => WinMsg::OpenAt(again, Some(h)),
            Some(to @ (Goto::Top | Goto::Front(_) | Goto::After(_))) => {
                WinMsg::OpenResult(search_view::Open {
                    path: again,
                    to,
                    new_window: false,
                })
            }
            None => WinMsg::OpenAt(again, None),
        }) {
            // The sidebar already moved its selection to the row clicked.
            self.sidebar.select(cur.as_deref());
            return false;
        }
        if self.show(rel, sender) {
            self.history.visit(cur.as_deref());
            self.show_note_page();
            if let (Some(to), Some(p)) = (to, self.shown.borrow().as_ref()) {
                p.go_to(to);
            }
            return true;
        }
        false
    }

    /// A new question generation, for a search or a tag lookup
    /// (they share it): `Found::Indexing { generation }` names one question.
    fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    /// NAV-05: Ctrl+Shift+F or the toggle: the search page in place of the
    /// tree (the sidebar shows if it was hidden), its entry focused. Again
    /// while it is open: the entry takes focus, its text selected.
    fn open_search(&mut self, root: &adw::ApplicationWindow) {
        self.reveal_sidebar(root);
        // The search takes the tag filter's place: the filter closes.
        if self.side == Side::Tag {
            self.close_tag();
            self.focus = PendingFocus::None;
        }
        self.side = Side::Search;
        self.search.sender().send(SearchMsg::Focus).ok();
    }

    /// NAV-05 Closing: the toggle again, or Esc: the search clears, the
    /// tree is back, the matches go from the note, and the note takes focus.
    fn close_search(&mut self) {
        if self.side != Side::Search {
            return;
        }
        self.side = Side::Tree;
        self.search.sender().send(SearchMsg::Clear).ok();
        // A late answer is for a search that is gone.
        self.search_gen = self.next_generation();
        self.search_query.clear();
        self.forget_reveals();
        if let Some(p) = self.shown.borrow().as_ref() {
            p.set_search(None);
        }
        if self.page == Page::Note {
            self.focus = PendingFocus::Body;
        }
    }

    /// The search page asks for `q` (empty: no search): a new generation,
    /// and the note's matches follow the query at once (they are found in
    /// the pane's own text, `Pane::set_search`).
    fn ask_search(&mut self, q: String) {
        self.search_gen = self.next_generation();
        // Another query: the matches the old one put in other windows go.
        self.forget_reveals();
        self.search_query = q;
        let query = Query::parse(&self.search_query);
        if let Some(p) = self.shown.borrow().as_ref() {
            p.set_search((!query.is_empty()).then_some(&query));
        }
        if !query.is_empty() {
            self.vault
                .search(self.id, self.search_gen, &self.search_query);
        }
    }

    /// NAV-05 "until the search closes": every window this search put
    /// matches in forgets those from before the current generation.
    fn forget_reveals(&mut self) {
        for id in std::mem::take(&mut self.revealed) {
            self.vault.send(
                id,
                WinMsg::ForgetReveal {
                    from: self.id,
                    before: self.search_gen,
                },
            );
        }
    }

    /// NAV-05 live updates: the open search asks again (the page keeps its
    /// selection). The note's matches stay as they are: an edit cleared
    /// them, and only a new query or an opened result brings them back.
    fn rerun_search(&mut self) {
        if self.side == Side::Search && !self.search_query.is_empty() {
            self.search_gen = self.next_generation();
            self.vault
                .search(self.id, self.search_gen, &self.search_query);
        }
    }

    /// An answer from the search service: the newest search's goes to the
    /// page; anything else is stale (or the tag lookup's).
    fn found(&mut self, found: Found) {
        if !answer_is_current(&found, self.side, self.search_gen, self.tag_gen) {
            return;
        }
        match found {
            Found::Search { query, results, .. } => {
                self.search
                    .sender()
                    .send(SearchMsg::Found { query, results })
                    .ok();
            }
            Found::Indexing { .. } if self.side == Side::Search => {
                self.search
                    .sender()
                    .send(SearchMsg::Indexing(self.search_query.clone()))
                    .ok();
            }
            Found::Tagged { tag, notes, .. } => {
                self.tags.sender().send(TagMsg::Found { tag, notes }).ok();
            }
            Found::Indexing { .. } => {
                self.tags.sender().send(TagMsg::Indexing).ok();
            }
            Found::Unavailable { .. } if self.side == Side::Search => {
                self.search
                    .sender()
                    .send(SearchMsg::Unavailable(self.search_query.clone()))
                    .ok();
            }
            Found::Unavailable { .. } => {
                self.tags.sender().send(TagMsg::Unavailable).ok();
            }
        }
    }

    /// NAV-01: the Tags section lists the index's tags; while the index
    /// builds (or if it failed) there is none, and the section hides.
    /// `changed`: the notes an index change touched (`None`: any). The vault
    /// makes the list again only if their tags changed (`Vault::tags`), and
    /// an unchanged list leaves the section alone.
    fn refresh_tags(&mut self, changed: Option<&[PathBuf]>) {
        let tags = self.vault.tags(changed);
        let same = match (&tags, &self.tags_shown) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let entries = tags.as_deref().cloned().unwrap_or_default();
        self.sidebar.set_tags(tag_view::entries(entries));
        self.tags_shown = tags;
    }

    /// NAV-06: the tag filter for `tag` (no `#`) in place of the tree, or of
    /// the search, which closes (Back and Esc return to the tree, as NAV-06
    /// says). The sidebar shows if it was hidden, and the filter takes
    /// keyboard focus, so Enter opens its first note and Esc closes it.
    fn show_tag(&mut self, tag: String, root: &adw::ApplicationWindow) {
        let tag = tag
            .trim_start_matches('#')
            .trim_end_matches('/')
            .to_string();
        if tag.is_empty() {
            return;
        }
        self.reveal_sidebar(root);
        if self.side == Side::Search {
            self.close_search();
        }
        // The pill shows the tag as the vault first wrote it (LINK-04),
        // matched as the index matches tags (`tag_key`).
        let wanted = tag_key(&tag);
        let shown = self
            .vault
            .tags(Some(&[]))
            .and_then(|all| {
                all.iter()
                    .find(|(name, _)| tag_key(name) == wanted)
                    .map(|(name, _)| name.clone())
            })
            .unwrap_or(tag);
        self.side = Side::Tag;
        self.focus = PendingFocus::None;
        self.tag_name = shown.clone();
        self.tag_gen = self.next_generation();
        self.tags
            .sender()
            .send(TagMsg::Show {
                tag: shown,
                focus: true,
            })
            .ok();
        self.vault.tagged(self.id, self.tag_gen, &self.tag_name);
    }

    /// NAV-06 Closing: Back or Esc: the tree is back, and the note takes
    /// focus.
    fn close_tag(&mut self) {
        if self.side != Side::Tag {
            return;
        }
        self.side = Side::Tree;
        // A late answer is for a filter that is gone.
        self.tag_gen = self.next_generation();
        self.tag_name.clear();
        if self.page == Page::Note {
            self.focus = PendingFocus::Body;
        }
    }

    /// NAV-06 live updates: the open filter asks again (the page keeps its
    /// selection, and its rows until the answer).
    fn rerun_tag(&mut self) {
        if self.side == Side::Tag && !self.tag_name.is_empty() {
            self.tag_gen = self.next_generation();
            self.vault.tagged(self.id, self.tag_gen, &self.tag_name);
        }
    }

    /// NAV-05: a result was chosen. The note opens here (saving the one
    /// shown first), or the window that has it comes forward (WIN-01), or a
    /// new window opens it; it scrolls to the match, and every match of the
    /// query in it is highlighted. Keyboard focus stays on the search page,
    /// so the next result is a key away.
    fn open_result(&mut self, o: search_view::Open, sender: &ComponentSender<Self>) {
        let search_view::Open {
            path,
            to,
            new_window,
        } = o;
        let query = (!self.search_query.is_empty()).then(|| self.search_query.clone());
        let from = (self.id, self.search_gen);
        let target = path.clone();
        let reveal = |vault: &Vault, id: WinId| {
            vault.send(
                id,
                WinMsg::Reveal {
                    path: target.clone(),
                    to: to.clone(),
                    query: query.clone(),
                    from,
                },
            );
        };
        match self.route(&path, new_window) {
            Route::NewWindow => {
                let id = self.vault.new_window(Some(path));
                reveal(&self.vault, id);
                self.revealed.extend(query.is_some().then_some(id));
            }
            Route::Here => {
                // Shown here: the matches again (an edit may have cleared
                // them).
                self.show_note_page();
                if let Some(p) = self.shown.borrow().as_ref() {
                    if let Some(q) = &query {
                        p.set_search(Some(&Query::parse(q)));
                    }
                    p.go_to(to);
                }
            }
            Route::Owner(owner) => {
                self.vault.present(owner);
                reveal(&self.vault, owner);
                self.revealed.extend(query.is_some().then_some(owner));
            }
            Route::Open => {
                if self.open_at(path, Some(to), sender) {
                    // `show` gave the note its matches; focus stays in the
                    // list.
                    self.focus = PendingFocus::None;
                }
            }
        }
    }

    fn toast(&self, title: String) {
        add_toast(&self.toasts, title);
    }

    /// "Still updating links": what every mutating operation says while a
    /// move runs (§20).
    fn toast_busy(&self) {
        self.toast(failure_text(&MoveError::Busy, "", false));
    }

    /// Whether the quick switcher or a dialog (Unsaved Changes, Move To…) is
    /// up over this window: what the window's own shortcuts leave alone.
    fn behind_dialog(&self, root: &adw::ApplicationWindow) -> bool {
        self.quick.is_some() || root.visible_dialog().is_some()
    }

    /// ED-10: the user followed a link in the shown note.
    fn follow(
        &mut self,
        f: Followed,
        sender: &ComponentSender<Self>,
        root: &adw::ApplicationWindow,
    ) {
        let Some(from) = self.shown_rel() else { return };
        let plan = match self.vault.with_index(|ix| follow::plan(ix, &from, &f.link)) {
            Some(plan) => plan,
            // VLT-07: the index isn't there, so nothing is resolved: only a
            // web link can be followed (acting on "unresolved" would make
            // notes that exist).
            None => match follow::plan(&Index::default(), &from, &f.link) {
                plan @ Plan::Web(_) => plan,
                _ => {
                    self.toast(match self.vault.index_status() {
                        Status::Failed => gettext("Links can’t be followed in this vault"),
                        _ => gettext("Still indexing this vault. Try again in a moment."),
                    });
                    return;
                }
            },
        };
        match plan {
            Plan::Web(url) => {
                let done = self.open_done(&url);
                gtk::UriLauncher::new(&url).launch(Some(root), gio::Cancellable::NONE, done);
            }
            Plan::File(rel) => {
                let file = gio::File::for_path(self.vault.root().join(&rel));
                let name = rel
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                let done = self.open_done(&name);
                gtk::FileLauncher::new(Some(&file)).launch(
                    Some(root),
                    gio::Cancellable::NONE,
                    done,
                );
            }
            Plan::Missing(url) => {
                self.toast(gettext_f("Couldn’t find “{name}”", &[("name", &url)]));
            }
            Plan::Note { path, heading } => self.follow_note(path, heading, f.new_window, sender),
            Plan::Create { folder, title } => {
                let (serial, new_window) = (self.serial, f.new_window);
                self.follow_create(folder, title, new_window, sender, move || {
                    WinMsg::Follow(serial, f)
                });
            }
            Plan::Outside(target) => {
                self.toast(gettext_f(
                    "“{name}” is outside this vault",
                    &[("name", &target)],
                ));
            }
        }
    }

    /// The callback for handing a URL or file to the default app (ED-10):
    /// a failure is a toast.
    fn open_done(&self, name: &str) -> impl FnOnce(Result<(), glib::Error>) + 'static {
        let toasts = self.toasts.clone();
        let text = gettext_f("Couldn’t open “{name}”", &[("name", name)]);
        launch_done(format!("open {name}"), move || add_toast(&toasts, text))
    }

    /// A link to a note (ED-10, WIN-01, LINK-01).
    fn follow_note(
        &mut self,
        path: PathBuf,
        heading: Option<String>,
        new_window: bool,
        sender: &ComponentSender<Self>,
    ) {
        let go = |vault: &Vault, id: WinId, heading: Option<String>| {
            if let Some(h) = heading {
                vault.send(id, WinMsg::GoToHeading(h));
            }
        };
        match self.route(&path, new_window) {
            Route::NewWindow => {
                // `new_window` presents the window that has the note already.
                let id = self.vault.new_window(Some(path));
                go(&self.vault, id, heading);
            }
            Route::Here => go(&self.vault, self.id, heading),
            Route::Owner(owner) => {
                // WIN-01: a note is open in one window only: that one comes
                // forward.
                self.vault.present(owner);
                go(&self.vault, owner, heading);
            }
            Route::Open => {
                self.open_at(path, heading.map(Goto::Heading), sender);
            }
        }
    }

    /// LINK-03: a backlink was chosen: the linking note opens here (or in a
    /// new window for Ctrl+click), scrolled to the link. As a followed link
    /// does (WIN-01): a note open in another window brings that one forward.
    fn open_backlink(&mut self, o: backlinks::Open, sender: &ComponentSender<Self>) {
        let backlinks::Open {
            path,
            at,
            new_window,
        } = o;
        let go = |vault: &Vault, id: WinId| vault.send(id, WinMsg::GoTo(at));
        match self.route(&path, new_window) {
            Route::NewWindow => {
                let id = self.vault.new_window(Some(path));
                go(&self.vault, id);
            }
            Route::Here => go(&self.vault, self.id),
            Route::Owner(owner) => {
                self.vault.present(owner);
                go(&self.vault, owner);
            }
            Route::Open => {
                self.open_at(path, Some(Goto::Pos(at)), sender);
            }
        }
    }

    /// WIN-01: where opening `path` goes, for a result, a link, a backlink
    /// or a rename: the caller sends its own follow-up.
    fn route(&self, path: &Path, new_window: bool) -> Route {
        route_for(
            self.shown_rel().as_deref(),
            self.vault.owner_of(path),
            self.id,
            path,
            new_window,
        )
    }

    /// An unresolved wikilink makes its note, fixed, and opens it (ED-10,
    /// NOTE-03): at the vault path the link names, folders and all, or for a
    /// bare name where new notes go (NOTE-02). `redo` is sent to try again
    /// once an Unsaved Changes question is settled.
    fn follow_create(
        &mut self,
        folder: Option<PathBuf>,
        title: String,
        new_window: bool,
        sender: &ComponentSender<Self>,
        redo: impl FnOnce() -> WinMsg,
    ) {
        if !follow::can_name_a_note(&title)
            || folder
                .as_deref()
                .is_some_and(|d| !follow::can_name_folders(d))
        {
            self.toast(gettext("Couldn’t create a note"));
            return;
        }
        // §20: no note is made while a move runs.
        if self.vault.move_running() {
            self.toast_busy();
            return;
        }
        if !new_window {
            // FILE-04: the note being left is saved first, and if it can't
            // be, the question comes before anything is made.
            if !self.leave_ok(sender, redo) {
                return;
            }
        }
        let folder = folder.unwrap_or_else(|| self.new_note_folder());
        let rel = match self.vault.new_named_note(&folder, &title) {
            Ok(rel) => rel,
            // The index was behind the disk: the note is there, so open it.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                folder.join(title::file_name(&title))
            }
            Err(e) if e.kind() == std::io::ErrorKind::ResourceBusy => {
                self.toast_busy();
                return;
            }
            Err(e) => {
                eprintln!("burrow: can't create {title}: {e}");
                self.toast(gettext("Couldn’t create a note"));
                return;
            }
        };
        if new_window {
            self.vault.new_window(Some(rel));
        } else {
            self.open_at(rel, None, sender);
        }
    }

    /// NAV-04: the quick switcher, over this window. Not over another
    /// dialog (Unsaved Changes, Move To…), and not twice.
    fn quick_switcher(&mut self, root: &adw::ApplicationWindow, sender: &ComponentSender<Self>) {
        if self.behind_dialog(root) {
            return;
        }
        let (weak, here) = (self.vault.downgrade(), self.shown_rel());
        self.quick = Some(QuickSwitcher::present(
            root,
            quick_switcher::Init {
                lookup: Box::new(move |query| {
                    let Some(vault) = weak.upgrade() else {
                        return quick_switcher::Results::default();
                    };
                    // Recents are stat'ed for an empty query only; the note
                    // list is read only while the index builds.
                    let recent = if query.trim().is_empty() {
                        vault.recent()
                    } else {
                        Vec::new()
                    };
                    let (name, here) = (vault.name(), here.as_deref());
                    vault
                        .with_index(|ix| {
                            quick_switcher::results(Some(ix), &recent, &[], here, query, &name)
                        })
                        .unwrap_or_else(|| {
                            let notes = vault.notes();
                            quick_switcher::results(None, &recent, &notes, here, query, &name)
                        })
                }),
            },
            sender.input_sender(),
            |out| match out {
                quick_switcher::Output::Chosen(c) => WinMsg::QuickChoice(c),
                quick_switcher::Output::Closed => WinMsg::QuickClosed,
            },
        ));
    }

    /// NAV-04: open the chosen note as a followed link does (WIN-01: the
    /// window that has it comes forward), or make the typed one as an
    /// unresolved link does (NOTE-02's folder, fixed title); a name that
    /// turns out to exist opens.
    fn quick_choice(&mut self, choice: Choice, sender: &ComponentSender<Self>) {
        match choice {
            Choice::Open { path, new_window } => {
                self.follow_note(path, None, new_window, sender);
            }
            Choice::Create { name, new_window } => {
                let from = self.shown_rel().unwrap_or_default();
                let link = suggest::wiki_link(&name);
                // VLT-07: before the index is built, a note whose file name
                // (or vault path) is the typed name opens, wherever it is,
                // so no second note of that name is made; aliases need the
                // index. Otherwise the name is made.
                let plan = self
                    .vault
                    .with_index(|ix| follow::plan(ix, &from, &link))
                    .unwrap_or_else(|| {
                        let notes = self.vault.notes();
                        match quick_switcher::named_note(&notes, &name) {
                            Some(path) if self.vault.visible(path) => Plan::Note {
                                path: path.to_path_buf(),
                                heading: None,
                            },
                            _ => follow::plan(&Index::default(), &from, &link),
                        }
                    });
                match plan {
                    Plan::Note { path, .. } => self.follow_note(path, None, new_window, sender),
                    Plan::Create { folder, title } => {
                        // After an Unsaved Changes question, the same choice
                        // again (not a followed link, which would need the
                        // index).
                        let again = Choice::Create { name, new_window };
                        self.follow_create(folder, title, new_window, sender, move || {
                            WinMsg::QuickChoice(again)
                        });
                    }
                    _ => self.toast(gettext("Couldn’t create a note")),
                }
            }
        }
    }

    /// NOTE-02: where a new note goes: the sidebar's folder, or the root.
    fn new_note_folder(&self) -> PathBuf {
        new_note_folder(&self.vault, &self.sidebar)
    }

    /// NAV-07: Back (`back`) or Forward to the nearest note that can show.
    /// Notes that are gone are dropped from the history; notes another
    /// window has are skipped and stay in it, without bringing that window
    /// forward (§20). The note that shows is popped only once it does.
    fn step_history(&mut self, back: bool, sender: &ComponentSender<Self>) {
        // Not behind an open Unsaved Changes dialog, and not for nothing:
        // with no note to go to, the note isn't saved or asked about.
        let reachable =
            |rel: &Path| self.vault.visible(rel) && !self.vault.open_elsewhere(self.id, rel);
        if self.vault.is_confirming() {
            return;
        }
        if !self.history.target(back, reachable) {
            // WIN-04: Alt+Left at the top of history, on a narrow window's
            // note page, goes back to the sidebar page (§20).
            if back && self.narrow() && self.split.shows_content() {
                self.want_content = Some(false);
            }
            return;
        }
        let redo = if back { WinMsg::Back } else { WinMsg::Forward };
        if !self.leave_ok(sender, || redo) {
            return;
        }
        let cur = self.shown_rel();
        let mut history = std::mem::take(&mut self.history);
        let try_show = |rel: &Path| self.try_show_step(rel, sender);
        if back {
            history.back(cur.as_deref(), try_show);
        } else {
            history.forward(cur.as_deref(), try_show);
        }
        self.history = history;
        self.show_note_page();
    }

    /// FILE-02: opening another note saves this one first. True when the
    /// pane can be replaced: it's saved, clean, or absent. False when it has
    /// changes that couldn't be written (a failed save, FILE-04): the
    /// Unsaved Changes dialog is then up, and `redo()` is sent when the user
    /// has settled it with Discard or a successful Try Again.
    fn leave_ok(&mut self, sender: &ComponentSender<Self>, redo: impl FnOnce() -> WinMsg) -> bool {
        self.save_current();
        // A running move affects this note (it is renaming it, or rewriting
        // its links in the buffer): it can't be left until the move is done,
        // saved or not, or the move's edits to it would be lost (§20).
        if self.move_holds_shown() {
            self.toast_busy();
            return false;
        }
        let stuck = self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(Pane::needs_decision);
        if !stuck {
            return true;
        }
        let (vault, id, msg) = (self.vault.clone(), self.id, redo());
        let s = sender.input_sender().clone();
        glib::spawn_future_local(async move {
            // `false` is Cancel, or another confirmation is already open.
            if vault.confirm_leave(Some(&[id])).await {
                s.send(msg).ok();
            }
        });
        false
    }

    /// FILE-02: save the shown note now, and show or clear the failed-save
    /// toast (FILE-04).
    fn save_current(&mut self) {
        self.save_shown(Pane::save);
    }

    /// Save the shown note with `save`, and settle the failed-save toast.
    fn save_shown(&mut self, save: fn(&mut Pane, &Vault) -> SaveOutcome) {
        // The timer is spent or no longer needed.
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        let outcome = self
            .shown
            .borrow_mut()
            .as_mut()
            .map(|p| (p.name(), save(p, &self.vault)));
        match outcome {
            Some((name, SaveOutcome::Failed)) => self.show_save_failed(&name),
            Some((_, SaveOutcome::Saved | SaveOutcome::Clean)) => self.clear_save_toast(),
            // Held by a move: silent; the autosave is re-armed when it ends.
            // The pane has put up its disk banner (VLT-08).
            _ => {}
        }
        self.retitle();
    }

    /// Dismiss the failed-save toast, if it is up.
    fn clear_save_toast(&self) {
        // Taken first: `dismiss` runs the toast's own handler, which borrows
        // the slot too.
        let toast = self.save_toast.borrow_mut().take();
        if let Some(t) = toast {
            t.dismiss();
        }
    }

    /// VLT-08: the shown note's file changed. With no unsaved edits the
    /// pane reloads silently; with edits it puts up the conflict banner.
    fn disk_changed(&mut self, rel: PathBuf, tries: u32, sender: &ComponentSender<Self>) {
        if self.shown_rel().as_ref() != Some(&rel) {
            return;
        }
        let outcome = self.shown.borrow_mut().as_mut().map(Pane::disk_changed);
        // At most 50 tries (5 s): a pane that never loads isn't chased for ever.
        if outcome == Some(DiskOutcome::NotReady) && tries < 50 {
            let s = sender.input_sender().clone();
            glib::timeout_add_local_once(Duration::from_millis(100), move || {
                s.send(WinMsg::DiskRetry(rel, tries + 1)).ok();
            });
        }
    }

    /// VLT-08: the shown note's file is gone.
    fn disk_deleted(&mut self, rel: PathBuf) {
        if self.shown_rel().as_ref() != Some(&rel) {
            return;
        }
        if let Some(p) = self.shown.borrow_mut().as_mut()
            && p.notice_kind() != Some(NoticeKind::Deleted)
        {
            p.disk_deleted();
        }
    }

    /// VLT-08: a button of the disk banner.
    fn notice_action(&mut self, action: NoticeAction, sender: &ComponentSender<Self>) {
        match action {
            NoticeAction::KeepMine => self.keep_mine(),
            NoticeAction::Reload => {
                // The buffer is replaced as one undo step (E1).
                let ok = self
                    .shown
                    .borrow_mut()
                    .as_mut()
                    .is_some_and(Pane::reload_undoable);
                if ok {
                    self.focus = PendingFocus::Body;
                }
            }
            NoticeAction::CloseNote => self.close_note(sender),
        }
    }

    /// Keep Mine (both banners): the buffer goes to disk now, over whatever
    /// is there or re-creating the file.
    fn keep_mine(&mut self) {
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        let outcome = self
            .shown
            .borrow_mut()
            .as_mut()
            .map(|p| (p.name(), p.rel(), p.save_forced(&self.vault)));
        match outcome {
            Some((_, rel, SaveOutcome::Saved)) => {
                self.clear_save_toast();
                // A deleted note left the recent list.
                self.vault.note_viewed(&rel);
                self.retitle();
                if self.shown.borrow().is_some() {
                    self.focus = PendingFocus::Body;
                }
            }
            Some((name, _, SaveOutcome::Failed)) => self.show_save_failed(&name),
            _ => {}
        }
    }

    /// Close Note on the deleted banner: the most recent note that isn't open
    /// elsewhere, or the empty state. The buffer's text is given up.
    fn close_note(&mut self, sender: &ComponentSender<Self>) {
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        self.clear_save_toast();
        self.show_next_or_empty(sender);
    }

    /// NOTE-03: the note was written, so an auto-titled note's name follows
    /// its first line. Silent: no toast, no links to rewrite. Never touches
    /// a fixed note, and does nothing unless a save wrote the file.
    fn retitle(&mut self) {
        // §20: no rename while a move runs. The text stays pending, so the
        // autosave that follows the move (`release_move`) retitles.
        if self.vault.move_running() {
            return;
        }
        // From the text the save wrote, never the buffer: a later save that
        // failed leaves text on screen that isn't on disk.
        let (rel, text) = {
            let mut shown = self.shown.borrow_mut();
            let Some(p) = shown.as_mut() else { return };
            let Some(text) = p.take_retitle() else { return };
            (p.rel(), text)
        };
        if !self.vault.is_auto_titled(&rel) {
            return;
        }
        let Ok(siblings) = self.vault.siblings(&rel) else {
            return;
        };
        let want = title::auto_title(&text, &siblings);
        if want == of_path(&rel) {
            return;
        }
        match self.vault.rename_note(&rel, &want) {
            Ok(to) => self.apply_renamed(&[(rel, to)]),
            Err(e) => eprintln!("burrow: can't retitle {}: {e:?}", rel.display()),
        }
    }

    /// Whether a running move affects the shown note: it holds its saves,
    /// and the pane can't be left or closed meanwhile (§20).
    fn move_holds_shown(&self) -> bool {
        self.shown_rel().is_some_and(|r| self.vault.save_held(&r))
    }

    /// The shown note when it is an auto-titled one with nothing in it
    /// (NOTE-03): the one to delete when it goes.
    fn blank_current(&self) -> Option<PathBuf> {
        let shown = self.shown.borrow();
        let p = shown.as_ref()?;
        (p.is_blank() && self.vault.is_auto_titled(&p.rel())).then(|| p.rel())
    }

    /// `from` is now `to` (the vault has moved everything else): this
    /// window's note and history follow. Safe to run twice.
    fn apply_renamed(&mut self, renames: &[(PathBuf, PathBuf)]) {
        self.history.rename(renames);
        self.siblings = None;
        if let Some(cur) = self.shown_rel()
            && let new = remap(&cur, renames)
            && new != cur
        {
            if let Some(p) = self.shown.borrow_mut().as_mut() {
                p.set_rel(&self.vault, &new);
                // An autosave that raced the outside rename raised the
                // Deleted banner: the file is at `new`, so judge it again.
                if p.notice_kind() == Some(NoticeKind::Deleted)
                    && self.vault.root().join(&new).is_file()
                {
                    p.disk_changed();
                }
            }
            self.show_names(Some(&new));
            self.sidebar.set_open(&new);
        }
    }

    /// NOTE-02: a new note here, in `folder` (the context menus, D2 and D5)
    /// or, with none, in the sidebar's folder.
    fn new_note(&mut self, sender: &ComponentSender<Self>, folder: Option<PathBuf>) {
        // §20: not while a move runs.
        if self.vault.move_running() {
            self.toast_busy();
            return;
        }
        let again = folder.clone();
        if !self.leave_ok(sender, move || match again {
            Some(f) => WinMsg::NewNoteIn(f),
            None => WinMsg::NewNote,
        }) {
            return;
        }
        let folder = folder.unwrap_or_else(|| self.new_note_folder());
        let cur = self.shown_rel();
        match self.vault.new_note(&folder) {
            Ok(rel) => {
                if self.show(rel.clone(), sender) {
                    self.history.visit(cur.as_deref());
                    self.show_note_page();
                } else {
                    self.vault.delete_empty_note(&rel);
                }
            }
            Err(e) => {
                eprintln!("burrow: can't create a note in {}: {e}", folder.display());
                self.toasts.add_toast(
                    adw::Toast::builder()
                        .title(gettext("Couldn’t create a note"))
                        .use_markup(false)
                        .build(),
                );
            }
        }
    }

    /// NOTE-01, NOTE-04: what the title field asks for.
    fn title_event(&mut self, ev: TitleEvent, sender: &ComponentSender<Self>) {
        let Some(rel) = self.shown_rel() else { return };
        let header = match self.shown.borrow().as_ref() {
            Some(p) => p.header().clone(),
            None => return,
        };
        let taken = gettext("A note with this name already exists");
        match ev {
            TitleEvent::Entered => {
                self.siblings = self.vault.siblings(&rel).ok().map(|s| (rel, s));
            }
            TitleEvent::Refused(msg) => {
                // Replaces the last one, so holding a key doesn't stack them.
                if let Some(t) = self.char_toast.take() {
                    t.dismiss();
                }
                let t = adw::Toast::builder().title(msg).use_markup(false).build();
                self.toasts.add_toast(t.clone());
                self.char_toast = Some(t);
            }
            TitleEvent::Typing(text) => {
                if !matches!(&self.siblings, Some((r, _)) if *r == rel) {
                    self.siblings = self.vault.siblings(&rel).ok().map(|s| (rel.clone(), s));
                }
                let names = self.siblings.as_ref().map_or(&[][..], |(_, s)| &s[..]);
                match title::check_rename(&text, names) {
                    Err(title::RenameError::Taken) => header.set_error(Some(&taken)),
                    _ => header.set_error(None),
                }
            }
            TitleEvent::Commit { text, explicit } => {
                // Surrounding space isn't part of a title.
                let text = text.trim().to_string();
                let body = |w: &Self| {
                    if let Some(p) = w.shown.borrow().as_ref() {
                        p.grab_focus();
                    }
                };
                if text == of_path(&rel) {
                    // Enter on the title as it is keeps it for good.
                    if explicit {
                        self.vault.fix_title(&rel);
                        if let Some(p) = self.shown.borrow().as_ref() {
                            header.set_title(&p.name(), false);
                        }
                        body(self);
                    }
                    return;
                }
                // NOTE-04, NOTE-05: a title the user commits rewrites the
                // links to the note (an auto-title rename never does). The
                // work runs on a worker: `TitleMoved` finishes it.
                let tx = sender.input_sender().clone();
                let from = rel.clone();
                let started = self
                    .vault
                    .rename_note_rewriting(&rel, &text, move |result| {
                        tx.send(WinMsg::TitleMoved {
                            from,
                            explicit,
                            result: Box::new(result),
                        })
                        .ok();
                    });
                match started {
                    Ok(()) => self.watch_for_slow_move(sender),
                    // Enter on a taken name stays in the field to be fixed;
                    // leaving it reverts.
                    Err(e) if explicit && e.is_taken() => header.set_error(Some(&taken)),
                    // Enter while the vault is busy keeps what was typed and
                    // says why, so it can be tried again.
                    Err(e @ RenameFailure::Move(MoveError::Indexing | MoveError::Busy))
                        if explicit =>
                    {
                        if let Some(msg) = rename_failure_text(&e, &rel) {
                            header.set_error(Some(&msg));
                        }
                    }
                    Err(e) => {
                        header.revert();
                        self.toast_rename_failure(&e, &rel);
                        if explicit {
                            body(self);
                        }
                    }
                }
            }
        }
    }

    /// If the move is still running after half a second, say so.
    pub(super) fn watch_for_slow_move(&self, sender: &ComponentSender<Self>) {
        watch_slow(sender.input_sender().clone());
    }

    /// NAV-03, NAV-02: the rename popover over a folder's row. The rename is
    /// a move (`Vault::move_item`), so links to what is in the folder follow.
    fn rename_folder(&mut self, rel: PathBuf, sender: &ComponentSender<Self>) {
        let Some(item) = self.sidebar.folder_item(&rel) else {
            return;
        };
        if self.vault.move_running() {
            self.toast_busy();
            return;
        }
        let old = item.name();
        let parent = rel.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut siblings = self.vault.entry_names(&parent).unwrap_or_default();
        // The folder's own name isn't a clash (a case-only rename is legal).
        if let Some(at) = siblings.iter().position(|n| *n == old) {
            siblings.remove(at);
        }
        let (vault, tx) = (self.vault.downgrade(), sender.input_sender().clone());
        let (row, name) = (item.clone(), old.clone());
        let side = self.sidebar.clone();
        let popover = folder_popover::build(folder_popover::Init {
            text: old.clone(),
            button: gettext("Rename"),
            siblings,
            commit: Box::new(move |new| {
                if new == name {
                    return Ok(());
                }
                let Some(vault) = vault.upgrade() else {
                    return Err(gettext("Couldn’t rename the folder"));
                };
                // Where the folder is now: another window may have moved it.
                let from = row.rel();
                let to = from.with_file_name(new);
                let (done, what) = (tx.clone(), name.clone());
                vault
                    .move_item(&from, &to, move |result| {
                        done.send(WinMsg::MoveDone {
                            what,
                            rename: true,
                            into: None,
                            result: Box::new(result),
                        })
                        .ok();
                    })
                    .map_err(|e| failure_text(&e, &name, true))?;
                watch_slow(tx.clone());
                Ok(())
            }),
            closed: Box::new(move || side.popover_closed()),
        });
        self.sidebar.popup_over(&item, &popover, || {});
    }

    /// NAV-02: the New Folder popover, over a stand-in row for the folder in
    /// `parent`.
    fn new_folder(&mut self, parent: PathBuf) {
        if self.vault.move_running() {
            self.toast_busy();
            return;
        }
        let Some(placeholder) = self.sidebar.begin_new_folder(&parent) else {
            return;
        };
        let placeholder = Rc::new(placeholder);
        let item = self.sidebar.placeholder_item(&placeholder);
        let siblings = self.vault.entry_names(&parent).unwrap_or_default();
        let (vault, side, ph) = (
            self.vault.downgrade(),
            self.sidebar.clone(),
            placeholder.clone(),
        );
        let popover = folder_popover::build(folder_popover::Init {
            text: String::new(),
            button: gettext("Create"),
            siblings,
            commit: Box::new(move |name| {
                let Some(vault) = vault.upgrade() else {
                    return Err(gettext("Couldn’t create the folder"));
                };
                match vault.create_folder(&ph.parent(), name) {
                    Ok(rel) => {
                        // Where the next New Note goes (NOTE-02).
                        side.select_row(&rel);
                        Ok(())
                    }
                    Err(e) => Err(folder_error_text(&e)),
                }
            }),
            closed: {
                let (side, ph) = (self.sidebar.clone(), placeholder.clone());
                Box::new(move || {
                    side.end_new_folder(&ph);
                    side.popover_closed();
                })
            },
        });
        let (side, ph) = (self.sidebar.clone(), placeholder);
        self.sidebar
            .popup_over(&item, &popover, move || side.end_new_folder(&ph));
    }

    /// NAV-02, NOTE-06: the Move To… dialog for a note or folder.
    fn move_to(
        &mut self,
        rel: PathBuf,
        root: &adw::ApplicationWindow,
        sender: &ComponentSender<Self>,
    ) {
        if rel.as_os_str().is_empty()
            || std::fs::symlink_metadata(self.vault.root().join(&rel)).is_err()
        {
            return;
        }
        // As rename and New Folder: not while a move runs.
        if self.vault.move_running() {
            self.toast_busy();
            return;
        }
        let file = rel
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (vault, from) = (self.vault.downgrade(), rel.clone());
        self.move_to_dialog = Some(MoveDialog::present(
            root,
            move_dialog::Init {
                name: item_name(&rel),
                from: rel,
                folders: self.vault.tree().folders(),
                taken: Box::new(move |folder| {
                    vault
                        .upgrade()
                        .and_then(|v| v.entry_names(folder).ok())
                        .is_some_and(|names| burrow_core::title::is_taken(&file, names))
                }),
            },
            sender.input_sender(),
            move |out| match out {
                move_dialog::Output::Chosen(into) => WinMsg::MoveInto {
                    from: from.clone(),
                    into,
                },
                move_dialog::Output::Closed => WinMsg::MoveToClosed,
            },
        ));
    }

    /// NOTE-06: move `from` into the folder `into` (Move To…, a drop). The
    /// worker's result comes back as `MoveDone`.
    fn start_move(&mut self, from: PathBuf, into: PathBuf, sender: &ComponentSender<Self>) {
        let Some(file) = from.file_name() else { return };
        if !can_drop(&from, &into) {
            return;
        }
        let to = into.join(file);
        let what = item_name(&from);
        let (tx, w, dir) = (sender.input_sender().clone(), what.clone(), into.clone());
        let started = self.vault.move_item(&from, &to, move |result| {
            tx.send(WinMsg::MoveDone {
                what: w,
                rename: false,
                into: Some(dir),
                result: Box::new(result),
            })
            .ok();
        });
        match started {
            Ok(()) => self.watch_for_slow_move(sender),
            Err(e) => self.move_failed(&e, &what, false),
        }
    }

    /// A folder rename or a move is done: E2's toast, or why not.
    fn move_done(
        &mut self,
        what: String,
        rename: bool,
        into: Option<PathBuf>,
        result: Result<MoveOutcome, MoveError>,
    ) {
        self.end_progress();
        match result {
            Ok(outcome) => {
                // Show where it went, in this window's tree.
                if let Some(dir) = into {
                    self.sidebar.expand_to(&dir);
                }
                self.report_move(outcome);
            }
            Err(e) => self.move_failed(&e, &what, rename),
        }
    }

    /// The toast for a refused or failed move. The ones that say the vault
    /// may be partly changed stay up longer.
    fn move_failed(&self, e: &MoveError, what: &str, rename: bool) {
        if let MoveError::Rename(io) = e {
            eprintln!("burrow: can't move {what}: {io}");
        }
        self.toast_failure(failure_text(e, what, rename), may_have_changed_vault(e));
    }

    /// A failure toast; `long` for the ones that say the vault may be partly
    /// changed, which stay up longer.
    fn toast_failure(&self, msg: String, long: bool) {
        self.toasts.add_toast(
            adw::Toast::builder()
                .title(msg)
                .timeout(if long { 10 } else { 5 })
                .use_markup(false)
                .build(),
        );
    }

    fn move_is_slow(&mut self) {
        if self.vault.move_running() && self.progress_toast.is_none() {
            let t = adw::Toast::builder()
                .title(gettext("Updating links…"))
                // Until the result replaces it.
                .timeout(0)
                .use_markup(false)
                .build();
            self.toasts.add_toast(t.clone());
            self.progress_toast = Some(t);
        }
    }

    pub(super) fn end_progress(&mut self) {
        if let Some(t) = self.progress_toast.take() {
            t.dismiss();
        }
    }

    /// The worker is done with a title rename (NOTE-04).
    fn title_moved(
        &mut self,
        from: PathBuf,
        explicit: bool,
        result: Result<(PathBuf, MoveOutcome), RenameFailure>,
    ) {
        self.end_progress();
        let header = self.shown.borrow().as_ref().map(|p| p.header().clone());
        match result {
            Ok((to, outcome)) => {
                self.vault.fix_title(&to);
                self.apply_renamed(&[(from, to)]);
                self.report_move(outcome);
            }
            Err(e) => {
                if let Some(h) = &header {
                    h.revert();
                }
                self.toast_rename_failure(&e, &from);
            }
        }
        // Through `after_update`, which never focuses a note page that is
        // off screen (WIN-04): the user may have gone back meanwhile.
        if explicit && self.shown.borrow().is_some() {
            self.focus = PendingFocus::Body;
        }
    }

    /// The toast for a refused or failed title rename, if it needs one.
    fn toast_rename_failure(&self, e: &RenameFailure, rel: &Path) {
        if let Some(msg) = rename_failure_text(e, rel) {
            let long = matches!(e, RenameFailure::Move(m) if may_have_changed_vault(m));
            self.toast_failure(msg, long);
        }
    }

    /// E2 (NOTE-05): "Updated links in N notes" with Undo, after a rename or
    /// move that rewrote links. Nothing shows for N = 0.
    pub(super) fn report_move(&self, outcome: MoveOutcome) {
        // Never silent: an open note the move couldn't rewrite is said.
        if let Some(msg) = missed_text(outcome.missed) {
            self.toast(msg);
        }
        let Some(undo) = outcome.undo else { return };
        let toast = adw::Toast::builder()
            .title(updated_text(outcome.updated))
            .button_label(gettext("Undo"))
            // Longer than a plain toast: Undo takes back many files.
            .timeout(10)
            .use_markup(false)
            .build();
        let (vault, toasts) = (self.vault.downgrade(), self.toasts.downgrade());
        // The button can only be pressed once.
        let undo = RefCell::new(Some(undo));
        toast.connect_button_clicked(move |_| {
            let Some(undo) = undo.take() else { return };
            let Some(vault) = vault.upgrade() else { return };
            let say = {
                let toasts = toasts.clone();
                move |msg: String| {
                    if let Some(t) = toasts.upgrade() {
                        t.add_toast(adw::Toast::builder().title(msg).use_markup(false).build());
                    }
                }
            };
            let again = say.clone();
            let started = vault.undo_move(&undo, move |result| match result {
                Ok(o) => {
                    if let Some(msg) = skipped_text(o.skipped) {
                        again(msg);
                    }
                }
                Err(e) => {
                    eprintln!("burrow: can't undo the move: {e:?}");
                    again(undo_failure_text(&e));
                }
            });
            if let Err(e) = started {
                eprintln!("burrow: can't undo the move: {e:?}");
                say(undo_failure_text(&e));
            }
        });
        self.toasts.add_toast(toast);
    }

    /// F2 on a note row, and Rename… in its menu (D1): open the note (unless
    /// it is open) and focus its title.
    fn rename_note_row(&mut self, rel: PathBuf, sender: &ComponentSender<Self>) {
        match self.route(&rel, false) {
            Route::Here => self.focus_title(),
            Route::Owner(owner) => {
                // Another window has it: bring it forward, title first.
                self.vault.present(owner);
                self.vault.send(owner, WinMsg::RenameNote);
                self.sidebar.select(self.shown_rel().as_deref());
            }
            Route::Open | Route::NewWindow => {
                if self.open(rel, sender) {
                    self.focus_title();
                }
            }
        }
    }

    /// NOTE-07: Move to Trash on a note or a folder. A folder with files in
    /// it asks first (E4).
    fn trash_request(&mut self, rel: PathBuf, sender: &ComponentSender<Self>) {
        let abs = self.vault.root().join(&rel);
        if std::fs::symlink_metadata(&abs).is_ok_and(|m| m.is_dir()) {
            // Counting reads the whole folder: a worker does it, and the
            // answer comes back as `FolderCounted`. Until then, asking
            // again does nothing.
            if self.counting {
                return;
            }
            self.counting = true;
            let asked = ident(&abs);
            let sender = sender.input_sender().clone();
            glib::spawn_future_local(async move {
                let counted = gio::spawn_blocking(move || {
                    count_files(&abs).map_err(|e| format!("{}: {e}", abs.display()))
                })
                .await
                .unwrap_or_else(|_| Err("the count panicked".into()));
                sender.send(WinMsg::FolderCounted(rel, asked, counted)).ok();
            });
            return;
        }
        self.trash_now(rel, sender);
    }

    /// A folder's count came back: nothing in it trashes at once, files ask
    /// first (E4), and a folder that can't be read is left alone.
    fn folder_counted(
        &mut self,
        rel: PathBuf,
        asked: Option<(u64, u64)>,
        counted: Result<u64, String>,
        sender: &ComponentSender<Self>,
    ) {
        let name = item_name(&rel);
        match counted {
            // Only the folder that was counted: if it was renamed or
            // replaced meanwhile, what is at the path now is counted afresh
            // (and nothing happens if nothing is).
            Ok(0) if asked.is_some() && ident(&self.vault.root().join(&rel)) == asked => {
                self.trash_now(rel, sender)
            }
            Ok(0) => self.trash_request(rel, sender),
            Ok(files) => {
                let (s, parent) = (sender.input_sender().clone(), self.sidebar.widget().clone());
                glib::spawn_future_local(async move {
                    if dialogs::trash_folder(&parent, &name, files).await {
                        s.send(WinMsg::TrashConfirmed(rel, asked)).ok();
                    }
                });
            }
            Err(e) => {
                // Not asked, not trashed: nothing is done to what can't be
                // read.
                eprintln!("burrow: can't read {e}");
                self.toast(gettext_f(
                    "Couldn’t move “{name}” to the trash",
                    &[("name", &name)],
                ));
            }
        }
    }

    /// NOTE-07: hide `rel`, move this window off it, and offer Undo (E3). The
    /// vault trashes it six seconds later.
    fn trash_now(&mut self, rel: PathBuf, sender: &ComponentSender<Self>) {
        let name = item_name(&rel);
        let before = self.shown_rel().filter(|n| n.starts_with(&rel));
        match self.vault.trash_item(self.id, &rel) {
            Ok(id) => {
                self.leave_trashed(&rel, sender);
                // The next note shows, but nothing in the tree is selected:
                // a second Delete (or key repeat) must not trash it too.
                self.sidebar.clear_selection();
                let expect = self.shown_rel();
                self.trash_toast(id, name, before, expect, sender);
            }
            Err(TrashError::NoTrash) => self.ask_delete_permanently(rel, name, sender),
            Err(TrashError::Busy) => self.toast_busy(),
            Err(TrashError::Missing) => {}
        }
    }

    /// The answer to E4 or "Delete Permanently?" is for the item that was
    /// asked about. If something else is at the path now (replaced, renamed
    /// and another taking the name), nothing is done.
    fn still_the_item(&self, rel: &Path, asked: Option<(u64, u64)>) -> bool {
        if asked.is_some() && ident(&self.vault.root().join(rel)) == asked {
            return true;
        }
        self.toast(gettext_f(
            "“{name}” changed while you were deciding. Nothing was done.",
            &[("name", &item_name(rel))],
        ));
        false
    }

    /// NOTE-07: this location has no trash. Burrow asks; it never deletes
    /// for good without the answer.
    fn ask_delete_permanently(&self, rel: PathBuf, name: String, sender: &ComponentSender<Self>) {
        let (s, parent) = (sender.input_sender().clone(), self.sidebar.widget().clone());
        let asked = ident(&self.vault.root().join(&rel));
        glib::spawn_future_local(async move {
            if dialogs::delete_permanently(&parent, &name).await {
                s.send(WinMsg::DeleteConfirmed(rel, asked)).ok();
            }
        });
    }

    /// The user agreed to delete `rel` for good.
    fn delete_now(&mut self, rel: PathBuf, sender: &ComponentSender<Self>) {
        match self.vault.delete_permanently(self.id, &rel) {
            Ok(()) => {
                self.leave_trashed(&rel, sender);
                self.sidebar.clear_selection();
            }
            Err(TrashError::Busy) => self.toast_busy(),
            Err(TrashError::Missing | TrashError::NoTrash) => {}
        }
    }

    /// E3: "“Name” moved to trash", Undo, at high priority so a new deletion
    /// replaces the one before (whose trash the vault has just committed).
    fn trash_toast(
        &self,
        id: u64,
        name: String,
        before: Option<PathBuf>,
        expect: Option<PathBuf>,
        sender: &ComponentSender<Self>,
    ) {
        let toast = adw::Toast::builder()
            .title(gettext_f("“{name}” moved to trash", &[("name", &name)]))
            .button_label(gettext("Undo"))
            .priority(adw::ToastPriority::High)
            // The trash happens as it goes.
            .timeout(burrow_core::trash::TrashQueue::DELAY.as_secs() as u32)
            .use_markup(false)
            .build();
        let (vault, tx) = (self.vault.downgrade(), sender.input_sender().clone());
        toast.connect_button_clicked(move |_| {
            let Some(vault) = vault.upgrade() else { return };
            let (before, expect, name, tx) =
                (before.clone(), expect.clone(), name.clone(), tx.clone());
            // During a move the Undo waits for it (and the trash with it).
            vault.request_undo(id, move |result| {
                let said = match result {
                    Ok(_) => {
                        tx.send(WinMsg::TrashUndone {
                            reopen: before,
                            expect,
                        })
                        .ok();
                        return;
                    }
                    Err(UndoError::Busy) => failure_text(&MoveError::Busy, "", false),
                    Err(UndoError::Committing) => gettext_f(
                        "“{name}” is already on its way to the trash",
                        &[("name", &name)],
                    ),
                    Err(UndoError::Committed) => gettext_f(
                        "“{name}” is already in the trash. You can restore it from Files.",
                        &[("name", &name)],
                    ),
                };
                tx.send(WinMsg::Toast(said)).ok();
            });
        });
        self.toasts.add_toast(toast);
    }

    /// NOTE-07: `gone` (a note or a folder) was trashed: a window showing a
    /// note in it moves on to the most recently viewed other note (this
    /// window's history, then the vault's recent list), or the empty state.
    /// Edits in the deleted note are given up silently: the user chose to
    /// delete it.
    fn leave_trashed(&mut self, gone: &Path, sender: &ComponentSender<Self>) {
        let Some(cur) = self.shown_rel() else { return };
        if !cur.starts_with(gone) {
            return;
        }
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        self.clear_save_toast();
        // A discarded pane never saves, and isn't "blank" either, so showing
        // the next note can't delete the file out from under the trash.
        if let Some(p) = self.shown.borrow_mut().as_mut() {
            p.discard();
        }
        let mut history = std::mem::take(&mut self.history);
        let shown = history.back(None, |rel| self.try_show_step(rel, sender));
        self.history = history;
        if !shown {
            self.show_next_or_empty(sender);
        }
    }

    /// One entry of the history, for `History::back` and `forward`: gone
    /// from the vault, or another window has it (it is skipped, not asked
    /// for), or shown here.
    fn try_show_step(&mut self, rel: &Path, sender: &ComponentSender<Self>) -> Step {
        let (visible, elsewhere) = (
            self.vault.visible(rel),
            self.vault.open_elsewhere(self.id, rel),
        );
        step_for(visible, elsewhere, || self.show(rel.to_path_buf(), sender))
    }

    /// The note went (closed, trashed): the most recent one that isn't open
    /// elsewhere, or the empty state.
    fn show_next_or_empty(&mut self, sender: &ComponentSender<Self>) {
        if let Some(next) = self.vault.recent_unopened()
            && self.show(next, sender)
        {
            return;
        }
        self.show_empty();
        // WIN-04: with no note left, a narrow window shows its sidebar page,
        // where another is chosen (§20).
        if self.narrow() {
            self.want_content = Some(false);
        }
    }

    /// NAV-02: Show in Files. A note or folder is shown in its folder, the
    /// vault root (empty path) is opened itself, over the file manager's
    /// `ShowItems` (through the portal).
    fn show_in_files(&self, rel: PathBuf, root: &adw::ApplicationWindow) {
        let file = gio::File::for_path(self.vault.root().join(&rel));
        let launcher = gtk::FileLauncher::new(Some(&file));
        let toasts = self.toasts.clone();
        let done = launch_done("show the item in Files".into(), move || {
            add_toast(&toasts, gettext("Couldn’t open Files"));
        });
        if rel.as_os_str().is_empty() {
            launcher.launch(Some(root), gio::Cancellable::NONE, done);
        } else {
            launcher.open_containing_folder(Some(root), gio::Cancellable::NONE, done);
        }
    }

    /// NAV-02: put the note's link on the clipboard, written as LINK-06
    /// says, from the vault root. Until the index is built the vault path
    /// (always unambiguous) stands in for the shortest name.
    fn copy_link(&self, rel: PathBuf, root: &adw::ApplicationWindow) {
        let rel = if rel.as_os_str().is_empty() {
            match self.shown_rel() {
                Some(r) => r,
                None => return,
            }
        } else {
            rel
        };
        let text = self.vault.link_text(&rel);
        root.clipboard().set_text(&text);
    }

    /// FILE-04: a persistent toast with Retry. One at a time.
    fn show_save_failed(&self, name: &str) {
        if self.save_toast.borrow().is_some() {
            return;
        }
        let toast = adw::Toast::builder()
            .title(gettext_f("Couldn’t save “{name}”", &[("name", name)]))
            .use_markup(false)
            .button_label(gettext("Retry"))
            .action_name("win.retry-save")
            .timeout(0)
            .build();
        let slot = self.save_toast.clone();
        toast.connect_dismissed(move |_| {
            slot.borrow_mut().take();
        });
        self.toasts.add_toast(toast.clone());
        *self.save_toast.borrow_mut() = Some(toast);
    }

    /// FILE-02: one second after the last edit.
    fn restart_autosave(&mut self, sender: &ComponentSender<Self>) {
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        let (slot, s) = (self.autosave.clone(), sender.input_sender().clone());
        let id = glib::timeout_add_local_once(Duration::from_secs(1), move || {
            // Gone from the slot before the message is handled, so no later
            // restart removes a source that has already run.
            slot.take();
            s.send(WinMsg::Autosave).ok();
        });
        self.autosave.set(Some(id));
    }

    /// The open that followed a Discard didn't happen: the pane stays, so it
    /// goes back to what is on disk instead of holding text that was given up
    /// (the next keystroke would save it).
    fn keep_current(&self) {
        if let Some(p) = self.shown.borrow_mut().as_mut()
            && p.is_discarded()
        {
            p.reload_from_disk();
        }
    }

    /// What a pane calls back on: this window's messages, tagged with the
    /// pane's `serial` where a stale pane's must be ignored.
    fn pane_hooks(&self, sender: &ComponentSender<Self>, serial: u32) -> PaneHooks {
        let tx = sender.input_sender();
        let edited = tx.clone();
        // NOTE-02: a note made from the link autocomplete goes where a new
        // note does. The vault is held weakly: it owns this window.
        let (weak, sidebar) = (self.vault.downgrade(), self.sidebar.clone());
        // ED-13: Insert… follows whether the note can be edited.
        let insert = self.insert.downgrade();
        PaneHooks {
            on_edit: Rc::new(move || {
                edited.send(WinMsg::Edited).ok();
            }),
            on_title: say(tx, move |ev| WinMsg::Title(serial, ev)),
            on_notice: say(tx, move |a| WinMsg::Notice(serial, a)),
            on_toast: say(tx, WinMsg::Toast),
            on_follow: say(tx, move |f| WinMsg::Follow(serial, f)),
            // NAV-06: a tag clicked in the note's text or properties.
            on_tag: say(tx, WinMsg::ShowTag),
            note_folder: Rc::new(move || {
                weak.upgrade()
                    .map(|v| new_note_folder(&v, &sidebar))
                    .unwrap_or_default()
            }),
            on_can_insert: Rc::new(move |on| {
                if let Some(a) = insert.upgrade() {
                    a.set_enabled(on);
                }
            }),
        }
    }

    /// Show `rel` in a fresh pane (the caller saved the old one). False if
    /// another window has the note (WIN-01), or the file can't be read: the
    /// window then stays as it was.
    fn show(&mut self, rel: PathBuf, sender: &ComponentSender<Self>) -> bool {
        let before = self.shown_rel();
        if let Err(owner) = self.vault.claim(self.id, &rel) {
            self.vault.present(owner);
            self.sidebar.select(before.as_deref());
            self.keep_current();
            return false;
        }
        let on = self
            .raw
            .state()
            .and_then(|v| v.get::<bool>())
            .unwrap_or(false);
        let serial = self.serial.wrapping_add(1);
        let pane = match Pane::open(&self.vault, &rel, on, self.pane_hooks(sender, serial)) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("burrow: can't read {}: {e}", rel.display());
                // The claim was taken for a note that never showed: give
                // the window back the one it still has.
                match &before {
                    Some(b) => {
                        self.vault.claim(self.id, b).ok();
                    }
                    None => self.vault.release(self.id),
                }
                self.sidebar.select(before.as_deref());
                self.keep_current();
                self.toasts.add_toast(
                    adw::Toast::builder()
                        .title(gettext_f(
                            "Couldn’t open “{name}”",
                            &[("name", &of_path(&rel))],
                        ))
                        .use_markup(false)
                        .build(),
                );
                return false;
            }
        };
        // NAV-05: matches another window put in the old note went with it.
        self.revealed_by = None;
        // NAV-05: while the search is open, the note shown shows its
        // matches, whichever way it was opened.
        if self.side == Side::Search && !self.search_query.is_empty() {
            pane.set_search(Some(&Query::parse(&self.search_query)));
        }
        // WIN-04: below 500 sp the properties fold to their summary row.
        pane.set_compact(self.acted == Layout::Compact, None);
        // NOTE-03: the note being left, if it is empty, goes once the new
        // one shows (a failed open leaves it in place).
        let blank = self.blank_current();
        self.serial = serial;
        self.pane_bin.set_child(Some(pane.widget()));
        self.page = Page::Note;
        self.vault.note_viewed(&rel);
        self.show_names(Some(&rel));
        self.sidebar.select(Some(&rel));
        self.rename.set_enabled(true);
        // ED-13: Insert… follows whether the note can be edited.
        self.insert.set_enabled(pane.can_insert());
        let can_find = pane.can_find();
        for a in &self.find {
            a.set_enabled(can_find);
        }
        // Focus waits for the stack to show the pane (`after_update`).
        self.focus = PendingFocus::Body;
        // The previous note's pane drops here, with its editor.
        *self.shown.borrow_mut() = Some(pane);
        if let Some(old) = blank {
            self.vault.delete_empty_note(&old);
        }
        true
    }

    /// F2 and Rename Note…: the note's title field takes focus with its text
    /// selected.
    fn focus_title(&mut self) {
        // Applied in `after_update`: the stack may not show the pane yet.
        self.focus = PendingFocus::Title;
        self.show_note_page();
    }

    /// WIN-05: no note, so the empty state.
    fn show_empty(&mut self) {
        self.vault.release(self.id);
        *self.shown.borrow_mut() = None;
        self.pane_bin.set_child(None::<&gtk::Widget>);
        // WIN-05: "No Notes Yet" in an empty vault; else "No Note Open".
        self.page = if self.vault.has_notes() {
            Page::NoneOpen
        } else {
            Page::NoNotes
        };
        self.show_names(None);
        self.sidebar.select(None);
        self.rename.set_enabled(false);
        self.insert.set_enabled(false);
        for a in &self.find {
            a.set_enabled(false);
        }
    }

    /// The breadcrumb (WIN-02), the page title and the window title: the
    /// window's `view!` shows them.
    fn show_names(&mut self, rel: Option<&Path>) {
        self.breadcrumb = breadcrumb_for(rel, &self.vault.name());
        // LINK-03: the backlinks are the shown note's.
        self.backlinks
            .sender()
            .send(backlinks::Msg::Note(rel.map(Path::to_path_buf)))
            .ok();
        self.title = rel.map(of_path).unwrap_or_else(|| gettext("Burrow"));
    }

    /// Runs once the widgets have caught up with the model.
    fn after_update(&mut self, root: &adw::ApplicationWindow, sender: &ComponentSender<Self>) {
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
            let s = sender.input_sender().clone();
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
    fn focus_fallback(&self, root: &adw::ApplicationWindow) {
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
    fn focus_sidebar_page(&self, root: &adw::ApplicationWindow) {
        let page = self.split.sidebar();
        let kept = gtk::prelude::GtkWindowExt::focus(root)
            .is_some_and(|f| f.is_mapped() && page.as_ref().is_some_and(|p| f.is_ancestor(p)));
        if kept {
            return;
        }
        match self.side {
            Side::Tree => {
                self.sidebar.grab_focus();
            }
            Side::Search => {
                self.search
                    .widget()
                    .child_focus(gtk::DirectionType::TabForward);
            }
            Side::Tag => {
                self.tags
                    .widget()
                    .child_focus(gtk::DirectionType::TabForward);
            }
        }
    }

    /// F9 in a wide window. The widgets follow `sidebar_shown`; a back
    /// button would open the sidebar full-width (that is the narrow layout,
    /// WIN-04), so the toggle stands in for it, and the content page shows
    /// again (`update_with_view`).
    fn set_sidebar_shown(&mut self, shown: bool, root: &adw::ApplicationWindow) {
        self.sidebar_shown = shown;
        self.want_content = Some(true);
        self.vault
            .set_window_geometry(self.id, root.default_size(), shown);
    }

    /// WIN-04: a note was picked (the tree, the switcher, search, the tag
    /// filter, a link, history) or its title asked for: a narrow window
    /// shows the note page. A wide one has the note in view already.
    fn show_note_page(&mut self) {
        self.want_content = Some(true);
    }

    /// A narrow window shows its note page now, before something on it takes
    /// the focus in this update (find in note). A note must be shown.
    fn reveal_note_page(&mut self) {
        if self.narrow() && self.shown.borrow().is_some() && !self.split.shows_content() {
            self.split.set_show_content(true);
        }
    }

    /// The search or the tag filter opens: the sidebar shows. A narrow
    /// window shows its sidebar page and leaves the wide choice alone; a
    /// wide one shows its sidebar if F9 hid it.
    fn reveal_sidebar(&mut self, root: &adw::ApplicationWindow) {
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
    fn layout_changed(&mut self) {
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
    fn narrow(&self) -> bool {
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

/// NOTE-02: where a new note goes: the sidebar's folder, or the root.
fn new_note_folder(vault: &Vault, sidebar: &Sidebar) -> PathBuf {
    match vault.settings().new_notes_in {
        NewNotesIn::VaultRoot => PathBuf::new(),
        NewNotesIn::CurrentFolder => sidebar.selected_folder().unwrap_or_default(),
    }
}

/// Whether the sidebar still wants `found`: it is the newest question of
/// the page now showing (the one place a stale answer is dropped; a search
/// that closed, or a newer query, moved the generation on).
fn answer_is_current(found: &Found, side: Side, search_gen: u64, tag_gen: u64) -> bool {
    match found {
        Found::Search { generation, .. } => side == Side::Search && *generation == search_gen,
        Found::Tagged { generation, .. } => side == Side::Tag && *generation == tag_gen,
        Found::Indexing { generation } | Found::Unavailable { generation } => match side {
            Side::Search => *generation == search_gen,
            Side::Tag => *generation == tag_gen,
            Side::Tree => false,
        },
    }
}

/// A callback that sends the window the message `msg` makes of what it is
/// given.
fn say<T: 'static>(
    tx: &relm4::Sender<WinMsg>,
    msg: impl Fn(T) -> WinMsg + 'static,
) -> Rc<dyn Fn(T)> {
    let tx = tx.clone();
    Rc::new(move |v| {
        tx.send(msg(v)).ok();
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_menu_is_d4() {
        use crate::app::context_menu::pin::{flat, plain};
        assert_eq!(
            flat(&main_menu()),
            vec![
                vec![
                    plain("New Window", "win.new-window", None),
                    plain("Show Markdown Syntax", "win.show-syntax", None),
                ],
                vec![
                    plain("Insert…", "win.insert", Some("<Control>slash")),
                    plain("Rename Note…", "win.rename-note", Some("F2")),
                ],
                vec![
                    plain("Preferences", "app.preferences", None),
                    plain("Keyboard Shortcuts", "win.shortcuts", None),
                    plain("About Burrow", "app.about", None),
                ],
            ]
        );
    }

    #[test]
    fn a_stale_answer_is_never_shown() {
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
        assert!(!answer_is_current(&search(1), Side::Search, 2, 0));
        assert!(answer_is_current(&search(2), Side::Search, 2, 0));
        assert!(!answer_is_current(&indexing(1), Side::Search, 2, 0));
        assert!(answer_is_current(&indexing(2), Side::Search, 2, 0));
        // A search that closed (generation moved on, side back to the tree).
        assert!(!answer_is_current(&search(2), Side::Tree, 3, 0));
        assert!(!answer_is_current(&indexing(2), Side::Tree, 2, 2));
        // A tag's answer, and a search's, never cross.
        assert!(answer_is_current(&tagged(5), Side::Tag, 2, 5));
        assert!(!answer_is_current(&tagged(4), Side::Tag, 2, 5));
        assert!(!answer_is_current(&tagged(5), Side::Search, 5, 5));
        assert!(!answer_is_current(&search(2), Side::Tag, 2, 2));
        assert!(answer_is_current(&indexing(5), Side::Tag, 2, 5));
        // "Unavailable" is a question's answer like any other.
        assert!(answer_is_current(&unavailable(2), Side::Search, 2, 0));
        assert!(!answer_is_current(&unavailable(1), Side::Search, 2, 0));
        assert!(answer_is_current(&unavailable(5), Side::Tag, 2, 5));
        assert!(!answer_is_current(&unavailable(2), Side::Tag, 2, 5));
        assert!(!answer_is_current(&unavailable(2), Side::Tree, 2, 2));
    }

    // The words a refused or failed title rename says, one per case: what the
    // separate `RenameFailure` mirror said before it was folded into
    // `MoveError`'s path (NOTE-04).
    #[test]
    fn a_failed_title_rename_says_what_it_said_before() {
        let say = |e: RenameFailure| rename_failure_text(&e, Path::new("Plan.md"));
        let io = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        // Only the field reverts: no toast.
        assert_eq!(say(RenameFailure::Title(title::RenameError::Taken)), None);
        assert_eq!(say(MoveError::Taken.into()), None);
        assert_eq!(
            say(title::RenameError::Invalid(title::TitleError::Empty).into()),
            None
        );
        let rename = Some("Couldn’t rename “Plan”".to_owned());
        assert_eq!(say(io().into()), rename);
        // A move refused as Invalid or Changed is the note changing under
        // the rename: the same words, not the move's.
        assert_eq!(say(MoveError::Invalid.into()), rename);
        assert_eq!(say(MoveError::Changed.into()), rename);
        assert_eq!(
            say(MoveError::Indexing.into()).as_deref(),
            Some("Burrow is still reading the vault. Try again in a moment.")
        );
        assert_eq!(
            say(MoveError::Busy.into()).as_deref(),
            Some("Still updating links. Try again in a moment.")
        );
        assert_eq!(
            say(MoveError::NoIndex.into()).as_deref(),
            Some("Couldn’t read the vault’s links, so “Plan” wasn’t renamed")
        );
        // These name the note they say, which isn't always the renamed one.
        let partly = MoveError::PartlyMoved { name: "B".into() };
        assert_eq!(
            say(partly.into()).as_deref(),
            Some("Couldn’t move “B”. The vault may be partly changed.")
        );
        let links = |unrestored| MoveError::Links {
            name: "B".into(),
            unrestored,
        };
        assert_eq!(
            say(links(false).into()).as_deref(),
            Some("Couldn’t update links in “B”")
        );
        assert_eq!(
            say(links(true).into()).as_deref(),
            Some("Couldn’t update links in “B”. The vault may be partly changed.")
        );
    }

    #[test]
    fn a_failure_that_may_have_changed_the_vault_stays_up_longer() {
        assert!(may_have_changed_vault(&MoveError::PartlyMoved {
            name: "B".into()
        }));
        let links = |unrestored| MoveError::Links {
            name: "B".into(),
            unrestored,
        };
        assert!(may_have_changed_vault(&links(true)));
        assert!(!may_have_changed_vault(&links(false)));
        assert!(!may_have_changed_vault(&MoveError::Busy));
    }

    // WIN-01: one rule for results, links, backlinks and renames; each row
    // is a case the four copies were checked against.
    #[test]
    fn opening_a_note_goes_where_the_one_rule_says() {
        let (me, other) = (WinId(1), WinId(2));
        let (a, b) = (Path::new("a.md"), Path::new("b.md"));
        let route = |shown, owner, new_window| route_for(shown, owner, me, a, new_window);
        // The note shown here: stay.
        assert_eq!(route(Some(a), Some(me), false), Route::Here);
        // Another window has it: that one comes forward.
        assert_eq!(route(Some(b), Some(other), false), Route::Owner(other));
        assert_eq!(route(None, Some(other), false), Route::Owner(other));
        // Nobody has it: it opens here, from a note or from none.
        assert_eq!(route(Some(b), None, false), Route::Open);
        assert_eq!(route(None, None, false), Route::Open);
        // A new window is asked for first, whatever the rest says (the vault
        // presents the window that has the note already).
        assert_eq!(route(Some(a), Some(me), true), Route::NewWindow);
        assert_eq!(route(Some(b), Some(other), true), Route::NewWindow);
        assert_eq!(route(Some(b), None, true), Route::NewWindow);
        // Of the four callers only the rename one used to leave out this
        // window's own claim from "another window has it"; here all do. The
        // vault keeps a window's claim and its shown note the same, so the
        // case below is not reached.
        assert_eq!(route(Some(b), Some(me), false), Route::Open);
    }

    // NAV-07: what stepping through the history does with each entry.
    #[test]
    fn a_history_entry_is_gone_skipped_or_shown() {
        let tried = Cell::new(false);
        let step = |visible, elsewhere, shows| {
            tried.set(false);
            let step = step_for(visible, elsewhere, || {
                tried.set(true);
                shows
            });
            (step, tried.get())
        };
        // Gone from the vault: dropped, and never opened.
        assert_eq!(step(false, false, true), (Step::Gone, false));
        assert_eq!(step(false, true, true), (Step::Gone, false));
        // Another window has it: kept, and never opened.
        assert_eq!(step(true, true, true), (Step::Skip, false));
        // It can't be read: kept, after trying.
        assert_eq!(step(true, false, false), (Step::Skip, true));
        assert_eq!(step(true, false, true), (Step::Shown, true));
    }

    #[test]
    fn breadcrumb_is_the_folder_path_from_the_vault() {
        let crumbs = |rel: Option<&str>| breadcrumb_for(rel.map(Path::new), "Notes").join(" / ");
        assert_eq!(crumbs(Some("a.md")), "Notes");
        assert_eq!(crumbs(Some("Homelab/NAS.md")), "Notes / Homelab");
        assert_eq!(
            crumbs(Some("Projects/2026/x.md")),
            "Notes / Projects / 2026"
        );
        assert_eq!(crumbs(None), "Notes");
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
}
