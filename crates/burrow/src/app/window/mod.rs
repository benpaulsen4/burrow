//! A note window (WIN-01, WIN-02, WIN-03, WIN-05): the sidebar, the header
//! bar with its folder breadcrumb and the main menu, and one note, or the
//! empty state.
//!
//! The note is a `pane::Pane`: it loads after its first frame, autosaves
//! (FILE-02) and is saved before the window or the note goes (FILE-04).

mod actions;
pub mod backlinks;
pub mod breadcrumb;
mod ctx;
pub mod find_bar;
mod history;
mod layout;
mod moves;
pub mod notice;
mod open;
pub mod pane;
mod saving;
mod side;
mod trash;

use super::context_menu::{self, WinGroup};
use super::follow::{self, Plan};
use super::launch::launch_done;
use super::list_page;
use super::paths::tilde;
use super::quick_switcher::{self, Choice, QuickSwitcher};
use super::sidebar::{Sidebar, SidebarEvent, SidebarInit, SidebarView};
use super::suggest;
use super::switcher::{Switcher, SwitcherInit};
use super::vault::{MIN_WINDOW, MoveError, Vault, WinId, failure_text, restored_size};
use super::vault_index::Status;
use crate::editor::links::Follow as Followed;
use crate::i18n::{gettext, gettext_f};
use burrow_core::history::History;
use burrow_core::index::Index;
use burrow_core::markdown::Pos;
use burrow_core::title::{self, of_path};
use burrow_core::vault::state::{NewNotesIn, WindowState};
use burrow_core::vault::watch::remap;
use ctx::WinCtx;
pub use history::HistoryMsg;
use layout::{COMPACT_SP, Layout, LayoutCells, NARROW_SP, breakpoint};
use moves::MoveFlow;
pub use moves::MoveMsg;
use notice::{NoticeAction, NoticeKind};
use open::{Route, new_note_folder};
use pane::{DiskOutcome, Goto, Pane, PaneHooks, PaneSlot, SaveOutcome};
use relm4::adw::prelude::*;
use relm4::gtk::{gio, glib};
use relm4::prelude::*;
use relm4::{adw, gtk};
pub use side::SideMsg;
use side::{Side, SideInit, SidePage, SideView};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use trash::TrashFlow;
pub use trash::TrashMsg;

/// NAV-01: the sidebar is 272 px wide.
const SIDEBAR_WIDTH: f64 = 272.0;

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
    /// NAV-07: Back and Forward (`history`).
    History(HistoryMsg),
    /// F9.
    ToggleSidebar,
    /// Ctrl+M (ED-06), for this window only.
    SetRaw(bool),
    /// PROP-03: the vault's stored property types changed.
    PropertyTypesChanged,
    /// Rename Note… and F2: the title field takes focus.
    RenameNote,
    /// Moves and renames: the title field, folders, Move To… (`moves`).
    Move(MoveMsg),
    /// NOTE-07: Move to Trash, and its questions and Undo (`trash`).
    Trash(TrashMsg),
    /// Say something, from the vault.
    Toast(String),
    /// `win.new-note-in` (D2, D5): a new note in this folder (empty: the
    /// vault root).
    NewNoteIn(PathBuf),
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
    /// NAV-05, NAV-06: the search page and the tag filter (`side`).
    Side(SideMsg),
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

pub struct NoteWindow {
    id: WinId,
    /// This window's own input, for workers, timers and dialogs to answer.
    tx: relm4::Sender<WinMsg>,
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
    /// Held to keep it running; the side panel places its widget.
    _sidebar_view: Controller<SidebarView>,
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
    /// NOTE-07: Move to Trash.
    trash: TrashFlow,
    /// Counts the panes this window has made, to tell their messages apart.
    serial: u32,
    /// The other notes' names in the shown note's folder, read when the
    /// title field takes focus and used while it is typed in.
    siblings: Option<(PathBuf, Vec<String>)>,
    /// LINK-03: the header's backlinks button and its popover.
    backlinks: Controller<backlinks::Backlinks>,
    /// NAV-04: the quick switcher while it is open, to refresh when the
    /// index changes.
    quick: Option<Controller<QuickSwitcher>>,
    /// Moves and renames.
    moves: MoveFlow,
    /// NAV-05, NAV-06: the side panel's handle (`SideView::side`): the
    /// tree, or the search page or the tag filter in its place.
    side: Side,
    side_view: Controller<SideView>,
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
    // Outside `menu!`, so xgettext finds the strings (it doesn't read
    // macro bodies).
    let new_window = gettext("New Window");
    let show_markdown_syntax = gettext("Show Markdown Syntax");
    let insert = gettext("Insert…");
    let rename_note = gettext("Rename Note…");
    let preferences = gettext("Preferences");
    let keyboard_shortcuts = gettext("Keyboard Shortcuts");
    let about_burrow = gettext("About Burrow");
    relm4::menu! {
        menu: {
            section! {
                &new_window => NewWindowAction,
                &show_markdown_syntax => ShowSyntaxAction,
            },
            section! {
                &insert => InsertAction,
                &rename_note => RenameNoteAction,
            },
            section! {
                &preferences => PreferencesAction,
                &keyboard_shortcuts => ShortcutsAction,
                &about_burrow => AboutAction,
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
                                            set_active: model.side.page() == SidePage::Search,
                                            connect_toggled[sender] => move |b| {
                                                sender.input_sender().send(WinMsg::Side(SideMsg::SearchToggled(b.is_active()))).ok();
                                            } @search_toggled,
                                        },
                                        set_title_widget: Some(model.switcher.widget()),
                                    },
                                    // The tree and its Tags section, or the search
                                    // page (NAV-05) or the tag filter (NAV-06) in
                                    // their place; the tree keeps its state meanwhile.
                                    set_content: Some(model.side_view.widget()),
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

        let actions::Actions {
            rename,
            insert,
            find,
            raw,
        } = actions::install(&root, &sender, &init.vault, init.id);

        let sheet = adw::BottomSheet::new();
        let split = adw::NavigationSplitView::new();
        let backlinks = backlinks::Backlinks::builder()
            .launch((init.vault.clone(), sheet.clone()))
            .forward(sender.input_sender(), WinMsg::OpenBacklink);
        let side_view = SideView::builder()
            .launch(SideInit {
                tree: sidebar_view.widget().clone().upcast(),
                tx: sender.input_sender().clone(),
            })
            .detach();
        let side = side_view.model().side().clone();
        let toasts = adw::ToastOverlay::new();
        // `view!` places these by reference (`local_ref`).
        let (sheet, split) = (&sheet, &split);
        let mut model = NoteWindow {
            id: init.id,
            tx: sender.input_sender().clone(),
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
            _sidebar_view: sidebar_view,
            rename,
            insert,
            find,
            sidebar_shown: init.state.sidebar_shown,
            raw,
            history: History::default(),
            closed: false,
            trash: TrashFlow::default(),
            serial: 0,
            siblings: None,
            backlinks,
            quick: None,
            moves: MoveFlow::default(),
            side,
            side_view,
        };
        let mut widgets = view_output!();
        // NAV-01: the Tags section, if the index is there already.
        model.side.refresh_tags(&model.vault, &model.sidebar, None);
        match init.note {
            Some(rel) if model.show(rel.clone()) => {}
            _ => model.show_empty(),
        }
        // The first show happened after the widgets were built: apply it.
        model.update_view(&mut widgets, sender.clone());
        split.set_show_content(true);
        model.after_update(&root);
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
        self.side.show_page();
        // After `set_collapsed`: only a collapsed split view has pages.
        if let Some(content) = self.want_content.take() {
            self.split.set_show_content(content);
        }
        self.after_update(root);
    }

    fn update(&mut self, msg: WinMsg, _sender: ComponentSender<Self>, root: &Self::Root) {
        if self.closed {
            return;
        }
        match msg {
            WinMsg::Open(rel) => {
                self.open(rel);
            }
            WinMsg::OpenInNewWindow(rel) => {
                self.vault.new_window(Some(rel));
            }
            WinMsg::Sidebar(ev) => self.sidebar_event(ev, root),
            WinMsg::Side(msg) => side::update(msg, self, root),
            WinMsg::Trash(msg) => self.trash_update(msg),
            WinMsg::Toast(text) => self.toast(text),
            WinMsg::NewNoteIn(folder) => self.new_note(Some(folder)),
            WinMsg::ShowInFiles(rel) => self.show_in_files(rel, root),
            WinMsg::RenameNote => self.focus_title(),
            msg @ (WinMsg::Find
            | WinMsg::FindFor(_)
            | WinMsg::FindStep(_)
            | WinMsg::Insert
            | WinMsg::GoToHeading(_)
            | WinMsg::GoTo(_)
            | WinMsg::SetRaw(_)
            | WinMsg::PropertyTypesChanged) => self.pane_command(msg, root),
            WinMsg::Move(msg) => self.move_update(msg, root),
            WinMsg::CopyLink(rel) => self.copy_link(rel, root),
            WinMsg::TreeChanged => self.tree_changed(),
            msg @ (WinMsg::IndexReady | WinMsg::CatalogChanged | WinMsg::IndexChanged(_)) => {
                self.index_changed(msg);
            }
            WinMsg::ShowBacklinks => {
                self.backlinks.sender().send(backlinks::Msg::Popup).ok();
            }
            WinMsg::OpenAt(rel, heading) => {
                self.open_at(rel, heading.map(Goto::Heading));
            }
            WinMsg::OpenBacklink(o) => self.open_backlink(o),
            WinMsg::Follow(serial, f) if serial == self.serial => self.follow(f, root),
            WinMsg::Follow(..) => {}
            WinMsg::NewNote => self.new_note(None),
            WinMsg::QuickSwitcher => self.quick_switcher(root),
            WinMsg::QuickChoice(choice) => self.quick_choice(choice),
            WinMsg::QuickClosed => self.quick_closed(),
            WinMsg::History(msg) => history::update(msg, self),
            WinMsg::ToggleSidebar => self.toggle_sidebar(root),
            WinMsg::Layout => self.layout_changed(),
            WinMsg::FocusFallback => self.focus_fallback(root),
            WinMsg::Edited => self.restart_autosave(),
            WinMsg::Autosave => self.save_shown(Pane::autosave),
            WinMsg::RetrySave => self.retry_save(),
            WinMsg::Close => self.close(root),
            WinMsg::ChangedOnDisk(rel) => self.disk_changed(rel, 0),
            WinMsg::DiskRetry(rel, tries) => self.disk_changed(rel, tries),
            WinMsg::DeletedOnDisk(rel) => self.disk_deleted(rel),
            WinMsg::Notice(serial, action) if serial == self.serial => {
                self.notice_action(action);
            }
            WinMsg::Notice(..) => {}
        }
    }
}

impl NoteWindow {
    /// What the shown note's pane is asked to do: find (ED-21), Insert…
    /// (ED-13), a heading or a position to go to (LINK-01, LINK-03), Ctrl+M
    /// (ED-06), and the vault's property types (PROP-03).
    fn pane_command(&mut self, msg: WinMsg, root: &adw::ApplicationWindow) {
        // ED-21, ED-13: not behind a dialog (the quick switcher, Move To…,
        // Unsaved Changes), as `quick_switcher`.
        if matches!(
            msg,
            WinMsg::Find | WinMsg::FindFor(_) | WinMsg::FindStep(_) | WinMsg::Insert
        ) && self.behind_dialog(root)
        {
            return;
        }
        // Ctrl+F is about the note: a narrow window shows its page first
        // (§20), so the find bar opens where it can be seen.
        if matches!(msg, WinMsg::Find | WinMsg::FindFor(_)) {
            self.reveal_note_page();
        }
        let shown = self.shown.borrow();
        let Some(p) = shown.as_ref() else { return };
        match msg {
            WinMsg::Find => p.find(),
            WinMsg::FindFor(text) => p.find_for(&text),
            WinMsg::FindStep(forward) => p.find_step(forward),
            WinMsg::Insert => p.open_insert_menu(),
            WinMsg::GoToHeading(heading) => p.go_to(Goto::Heading(heading)),
            WinMsg::GoTo(at) => p.go_to(Goto::Pos(at)),
            WinMsg::SetRaw(on) => p.set_raw(on),
            WinMsg::PropertyTypesChanged => p.property_types_changed(),
            _ => {}
        }
    }

    /// The vault's tree changed: the sidebar re-opens its folders and finds
    /// the open note again.
    fn tree_changed(&mut self) {
        self.sidebar.reapply_expanded();
        self.sidebar.select(self.shown_rel().as_deref());
        // WIN-05: "No Notes Yet" is only true while the vault is empty.
        if self.shown.borrow().is_none() {
            self.show_empty();
        }
    }

    /// VLT-07, LINK-05, LINK-03: the index is built, what links resolve
    /// against changed, or the index took changes to some paths.
    fn index_changed(&mut self, msg: WinMsg) {
        if let WinMsg::IndexChanged(paths) = msg {
            self.backlinks
                .sender()
                .send(backlinks::Msg::Changed(paths.clone()))
                .ok();
            // NAV-05, NAV-06: what the notes say changed: ask again.
            side::index_changed(self, Some(&paths));
            return;
        }
        let ready = matches!(msg, WinMsg::IndexReady);
        // NAV-05: the search runs again on the finished index (a rescan's
        // refill names no paths).
        if ready {
            side::index_changed(self, None);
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

    /// The sidebar tree's events.
    fn sidebar_event(&mut self, ev: SidebarEvent, root: &adw::ApplicationWindow) {
        match ev {
            SidebarEvent::Open(rel) => {
                self.open(rel);
            }
            SidebarEvent::OpenInNewWindow(rel) => {
                self.vault.new_window(Some(rel));
            }
            SidebarEvent::Tag(tag) => side::update(SideMsg::ShowTag(tag), self, root),
            SidebarEvent::Rename(rel) => self.move_update(MoveMsg::RenameRow(rel), root),
            SidebarEvent::RenameFolder(rel) => {
                self.tx.send(WinMsg::Move(MoveMsg::RenameFolder(rel))).ok();
            }
            SidebarEvent::MoveInto { from, into } => {
                self.move_update(MoveMsg::Into { from, into }, root);
            }
            SidebarEvent::ExpandedChanged => self.vault.set_expanded(self.sidebar.expanded()),
            SidebarEvent::Trash(rel) => self.trash_update(TrashMsg::Request(rel)),
        }
    }
}

impl NoteWindow {
    fn shown_rel(&self) -> Option<PathBuf> {
        self.shown.borrow().as_ref().map(|p| p.rel())
    }

    fn toast(&self, title: String) {
        add_toast(&self.toasts, title);
    }

    /// Moves and renames run with this window as their context.
    fn move_update(&mut self, msg: MoveMsg, root: &adw::ApplicationWindow) {
        let mut flow = std::mem::take(&mut self.moves);
        flow.update(msg, self, root);
        self.moves = flow;
    }

    /// NOTE-07: the trash runs with this window as its context.
    fn trash_update(&mut self, msg: TrashMsg) {
        let mut flow = std::mem::take(&mut self.trash);
        flow.update(msg, self);
        self.trash = flow;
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
    fn new_note(&mut self, folder: Option<PathBuf>) {
        // §20: not while a move runs.
        if self.vault.move_running() {
            self.toast_busy();
            return;
        }
        let again = folder.clone();
        if !self.leave_ok(move || match again {
            Some(f) => WinMsg::NewNoteIn(f),
            None => WinMsg::NewNote,
        }) {
            return;
        }
        let folder = folder.unwrap_or_else(|| self.new_note_folder());
        let cur = self.shown_rel();
        match self.vault.new_note(&folder) {
            Ok(rel) => {
                if self.show(rel.clone()) {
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

    /// What a pane calls back on: this window's messages, tagged with the
    /// pane's `serial` where a stale pane's must be ignored.
    fn pane_hooks(&self, serial: u32) -> PaneHooks {
        let tx = &self.tx;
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
            on_title: say(tx, move |ev| WinMsg::Move(MoveMsg::Title(serial, ev))),
            on_notice: say(tx, move |a| WinMsg::Notice(serial, a)),
            on_toast: say(tx, WinMsg::Toast),
            on_follow: say(tx, move |f| WinMsg::Follow(serial, f)),
            // NAV-06: a tag clicked in the note's text or properties.
            on_tag: say(tx, |t| WinMsg::Side(SideMsg::ShowTag(t))),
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
    fn show(&mut self, rel: PathBuf) -> bool {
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
        let pane = match Pane::open(&self.vault, &rel, on, self.pane_hooks(serial)) {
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
        // NAV-05: the open search's matches, whichever way it was opened.
        if let Some(q) = self.side.new_note_shown() {
            pane.set_search(Some(&q));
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
}
