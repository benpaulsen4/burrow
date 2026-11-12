//! A note window (WIN-01, WIN-02, WIN-03, WIN-05): the sidebar, the header
//! bar with its folder breadcrumb and the main menu, and one note, or the
//! empty state.
//!
//! Until Task 9 the note is the developer editor: it loads the file and
//! never saves.

use super::sidebar::{Sidebar, SidebarEvent};
use super::switcher::switcher_button;
use super::vault::{Vault, WinId, restored_size};
use crate::editor::LiveEditor;
use crate::i18n::{gettext, gettext_f};
use crate::note_header::NoteHeader;
use burrow_core::vault::state::WindowState;
use relm4::adw::prelude::*;
use relm4::gtk::{gio, glib};
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::path::{Path, PathBuf};

/// NAV-01: the sidebar is 272 px wide.
const SIDEBAR_WIDTH: f64 = 272.0;

pub struct WinInit {
    pub vault: Vault,
    pub id: WinId,
    pub note: Option<PathBuf>,
    pub state: WindowState,
}

/// What a window can be asked to do. Variants marked with a task are sent
/// from code that task adds.
#[allow(dead_code)] // the later tasks construct the rest
#[derive(Debug)]
pub enum WinMsg {
    /// Show this note here.
    Open(PathBuf),
    OpenInNewWindow(PathBuf),
    /// Task 10: New Note (Ctrl+N).
    NewNote,
    /// The vault saw this window's note renamed or moved (Task 11).
    Renamed(PathBuf),
    /// Task 11: the note changed on disk, or was deleted.
    ChangedOnDisk,
    DeletedOnDisk,
    Sidebar(SidebarEvent),
    /// NAV-07: Alt+Left and Alt+Right.
    Back,
    Forward,
    /// F9.
    ToggleSidebar,
    /// Ctrl+M (ED-06), for this window only.
    SetRaw(bool),
    /// Rename Note… and F2: the title field takes focus (Task 10 renames).
    RenameNote,
    /// Task 9: the autosave timer.
    Autosave,
    /// close-request, Ctrl+W, or the vault closing every window.
    Close,
    /// The vault's tree changed (renamed, moved, a folder appeared): the
    /// sidebar re-opens its folders and finds the open note again.
    TreeChanged,
}

/// The note on show: a fresh editor and header per note (M2: reloading a
/// shown editor is slow). Task 9 replaces this with `pane::Pane`.
struct Shown {
    rel: PathBuf,
    // Held so the view and buffer live as long as the note is shown.
    _editor: LiveEditor,
    _header: NoteHeader,
}

pub struct NoteWindow {
    id: WinId,
    vault: Vault,
    shown: Option<Shown>,
    sidebar: Sidebar,
    rename: gio::SimpleAction,
    split: adw::NavigationSplitView,
    content_page: adw::NavigationPage,
    content_toolbar: adw::ToolbarView,
    content_header: adw::HeaderBar,
    breadcrumb: gtk::Label,
    sidebar_button: gtk::Button,
    sidebar_shown: bool,
    raw: gio::SimpleAction,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    closed: bool,
}

/// The note's name: its file name without `.md`.
fn stem(rel: &Path) -> String {
    rel.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// WIN-02: the name of the note's folder, or the vault's for a root note.
fn breadcrumb_for(rel: Option<&Path>, vault_name: &str) -> String {
    rel.and_then(Path::parent)
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| vault_name.to_owned())
}

/// A path for display, with the home folder as `~`.
pub(crate) fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// A key cap in the "or press Ctrl + N" hint (E5).
fn keycap(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .css_classes(["keycap"])
        .build()
}

/// WIN-05, board E5: the empty state of an empty vault. A vault with notes,
/// in a window with none open, gets "No Note Open" and no Ctrl+N hint (Ben,
/// 2026-11-12).
fn empty_page(root: &Path, vault_has_notes: bool) -> adw::StatusPage {
    let path = tilde(root, &glib::home_dir());
    // The path is set in monospace, so the sentence is markup. Markup in a
    // translation is a risk, so only the path (escaped) carries any.
    let description = gettext_f(
        "Notes are plain Markdown files in {path}.",
        &[(
            "path",
            &format!("<tt>{}</tt>", glib::markup_escape_text(&path)),
        )],
    );
    let new_note = gtk::Button::builder()
        .label(gettext("New Note"))
        .action_name("win.new-note")
        .css_classes(["pill", "suggested-action"])
        .halign(gtk::Align::Center)
        .width_request(220)
        .build();
    let hint = gtk::Box::builder()
        .spacing(6)
        .halign(gtk::Align::Center)
        .css_classes(["dim-label"])
        .build();
    hint.append(&gtk::Label::new(Some(&gettext("or press"))));
    hint.append(&keycap(&gettext("Ctrl")));
    hint.append(&gtk::Label::new(Some("+")));
    hint.append(&keycap("N"));
    let below = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .build();
    below.append(&new_note);
    if !vault_has_notes {
        below.append(&hint);
    }
    let page = adw::StatusPage::builder()
        .icon_name("text-x-generic-symbolic")
        .css_classes(["compact"])
        .title(if vault_has_notes {
            gettext("No Note Open")
        } else {
            gettext("No Notes Yet")
        })
        .child(&below)
        .build();
    page.set_description(Some(&if vault_has_notes {
        gettext("Choose a note in the sidebar, or create a new one.")
    } else {
        description
    }));
    page
}

/// WIN-03, board D4. Only what milestone 3 builds.
fn main_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    let windows = gio::Menu::new();
    windows.append(Some(&gettext("New Window")), Some("win.new-window"));
    windows.append(
        Some(&gettext("Show Markdown Syntax")),
        Some("win.show-syntax"),
    );
    menu.append_section(None, &windows);
    let note = gio::Menu::new();
    let rename = gio::MenuItem::new(Some(&gettext("Rename Note…")), Some("win.rename-note"));
    rename.set_attribute_value("accel", Some(&"F2".to_variant()));
    note.append_item(&rename);
    menu.append_section(None, &note);
    let app = gio::Menu::new();
    app.append(Some(&gettext("About Burrow")), Some("app.about"));
    menu.append_section(None, &app);
    menu
}

impl Component for NoteWindow {
    type Init = WinInit;
    type Input = WinMsg;
    type Output = ();
    type CommandOutput = ();
    type Root = adw::ApplicationWindow;
    type Widgets = ();

    fn init_root() -> Self::Root {
        adw::ApplicationWindow::builder()
            .title(gettext("Burrow"))
            .build()
    }

    fn init(
        init: WinInit,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let (width, height) = restored_size(&init.state);
        root.set_default_size(width, height);
        let vault_name = init.vault.name();

        // The sidebar page (A1): the toggle, the vault switcher (D3) and New
        // Note, then the tree. The search toggle is M6's.
        let s = sender.clone();
        let sidebar = Sidebar::new(&init.vault.tree(), &init.vault.expanded(), move |ev| {
            s.input_sender().send(WinMsg::Sidebar(ev)).ok();
        });
        let toggle = gtk::Button::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text(gettext("Hide Sidebar"))
            .action_name("win.toggle-sidebar")
            .build();
        let new_note = gtk::Button::builder()
            .icon_name("document-edit-symbolic")
            .tooltip_text(gettext("New Note"))
            .action_name("win.new-note")
            .build();
        let side_header = adw::HeaderBar::new();
        side_header.pack_start(&toggle);
        side_header.pack_end(&new_note);
        side_header.set_title_widget(Some(&switcher_button(
            &vault_name,
            &init.vault.root(),
            &crate::settings::recent_vaults(&init.vault.app_settings()),
        )));
        let side_toolbar = adw::ToolbarView::new();
        side_toolbar.add_top_bar(&side_header);
        side_toolbar.set_content(Some(sidebar.widget()));
        let side_page = adw::NavigationPage::builder()
            .title(&vault_name)
            .tag("sidebar")
            .child(&side_toolbar)
            .build();

        // The note page (WIN-02): the breadcrumb at the start, the menu at
        // the end.
        let breadcrumb = gtk::Label::builder()
            .css_classes(["dim-label"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let sidebar_button = gtk::Button::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text(gettext("Show Sidebar"))
            .action_name("win.toggle-sidebar")
            .visible(false)
            .build();
        // A1 and E5 draw the note page's header on the page's own white.
        let content_header = adw::HeaderBar::builder()
            .show_title(false)
            .css_classes(["flat"])
            .build();
        content_header.pack_start(&sidebar_button);
        content_header.pack_start(&breadcrumb);
        content_header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .menu_model(&main_menu())
                .tooltip_text(gettext("Main Menu"))
                .primary(true)
                .build(),
        );
        let content_toolbar = adw::ToolbarView::new();
        content_toolbar.add_css_class("view");
        content_toolbar.add_top_bar(&content_header);
        // AdwNavigationPage wants a title; the note's replaces this.
        let content_page = adw::NavigationPage::builder()
            .title(gettext("Burrow"))
            .tag("content")
            .child(&content_toolbar)
            .build();
        let split = adw::NavigationSplitView::builder()
            .sidebar(&side_page)
            .content(&content_page)
            .min_sidebar_width(SIDEBAR_WIDTH)
            .max_sidebar_width(SIDEBAR_WIDTH)
            .show_content(true)
            .build();
        root.set_content(Some(&split));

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
        // On while a note shows.
        let rename = action("rename-note", || WinMsg::RenameNote);
        rename.set_enabled(false);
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
        let new_window = gio::SimpleAction::new("new-window", None);
        let v = init.vault.clone();
        new_window.connect_activate(move |_, _| {
            v.new_window_on_recent();
        });
        root.add_action(&new_window);
        // Ctrl+M is per window; the setting only says what a window starts
        // with (Ben, 2026-11-11).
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
        root.connect_close_request(move |_| {
            s.input_sender().send(WinMsg::Close).ok();
            glib::Propagation::Stop
        });

        let mut model = NoteWindow {
            id: init.id,
            vault: init.vault,
            shown: None,
            sidebar,
            rename,
            split,
            content_page,
            content_toolbar,
            content_header,
            breadcrumb,
            sidebar_button,
            sidebar_shown: true,
            raw,
            back: Vec::new(),
            forward: Vec::new(),
            closed: false,
        };
        if !init.state.sidebar_shown {
            model.set_sidebar_shown(false);
        }
        match init.note {
            Some(rel) if model.show(rel.clone()) => {}
            _ => model.show_empty(),
        }
        ComponentParts { model, widgets: () }
    }

    fn update(&mut self, msg: WinMsg, _sender: ComponentSender<Self>, root: &Self::Root) {
        if self.closed {
            return;
        }
        match msg {
            WinMsg::Open(rel) | WinMsg::Sidebar(SidebarEvent::Open(rel)) => self.open(rel),
            // F2 on a note in the tree: open it (unless it is open), then
            // the title.
            WinMsg::Sidebar(SidebarEvent::Rename(rel)) => {
                self.open(rel);
                self.focus_title();
            }
            WinMsg::RenameNote => self.focus_title(),
            WinMsg::Sidebar(SidebarEvent::ExpandedChanged) => {
                self.vault.set_expanded(self.sidebar.expanded());
            }
            WinMsg::TreeChanged => {
                self.sidebar.reapply_expanded();
                self.sidebar
                    .select(self.shown.as_ref().map(|s| s.rel.as_path()));
            }
            WinMsg::OpenInNewWindow(rel) | WinMsg::Sidebar(SidebarEvent::OpenInNewWindow(rel)) => {
                self.vault.new_window(Some(rel));
            }
            WinMsg::SetRaw(on) => {
                if let Some(s) = &self.shown {
                    s._editor.set_raw(on);
                }
            }
            WinMsg::Renamed(new) => {
                if let Some(s) = &mut self.shown {
                    s.rel = new.clone();
                    s._header.title().set_text(&stem(&new));
                    self.show_names(Some(&new));
                    // The vault's claim table follows the note.
                    self.vault.claim(self.id, &new).ok();
                }
            }
            WinMsg::Back => {
                // Pop only once the note shows: if another window has it,
                // the entry stays.
                if let Some(prev) = self.back.last().cloned() {
                    let cur = self.shown.as_ref().map(|s| s.rel.clone());
                    if self.show(prev) {
                        self.back.pop();
                        self.forward.extend(cur);
                    }
                }
            }
            WinMsg::Forward => {
                if let Some(next) = self.forward.last().cloned() {
                    let cur = self.shown.as_ref().map(|s| s.rel.clone());
                    if self.show(next) {
                        self.forward.pop();
                        self.back.extend(cur);
                    }
                }
            }
            WinMsg::ToggleSidebar => self.set_sidebar_shown(!self.sidebar_shown),
            WinMsg::Close => {
                // Task 9 saves the note here (FILE-02), and a failed save
                // keeps the window open (FILE-04).
                self.closed = true;
                self.vault
                    .set_window_geometry(self.id, root.default_size(), self.sidebar_shown);
                root.destroy();
                self.vault.window_closed(self.id);
            }
            // Handled by the tasks that send them.
            WinMsg::NewNote | WinMsg::ChangedOnDisk | WinMsg::DeletedOnDisk | WinMsg::Autosave => {}
        }
    }
}

impl NoteWindow {
    /// Open `rel` in this window, as a step in its history (NAV-07).
    fn open(&mut self, rel: PathBuf) {
        if self.shown.as_ref().is_some_and(|s| s.rel == rel) {
            return;
        }
        let cur = self.shown.as_ref().map(|s| s.rel.clone());
        if self.show(rel) {
            self.back.extend(cur);
            self.forward.clear();
        }
    }

    /// Show `rel` in a fresh editor. False if another window has the note
    /// (WIN-01): that window comes to the front and this one stays as it was.
    fn show(&mut self, rel: PathBuf) -> bool {
        if let Err(owner) = self.vault.claim(self.id, &rel) {
            self.vault.present(owner);
            self.sidebar
                .select(self.shown.as_ref().map(|s| s.rel.as_path()));
            return false;
        }
        // Dev editor: load-only. Invalid UTF-8 is Task 9's (read-only).
        let full = self.vault.root().join(&rel);
        let text = match std::fs::read(&full) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) => {
                eprintln!("burrow: can't read {}: {e}", full.display());
                String::new()
            }
        };
        let editor = LiveEditor::new(full.parent().map(PathBuf::from).unwrap_or_default());
        editor.load(&text);
        let on = self
            .raw
            .state()
            .and_then(|v| v.get::<bool>())
            .unwrap_or(false);
        if on {
            editor.set_raw(true);
        }
        let view = editor.view().clone();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&view)
            .build();
        let header = NoteHeader::new(&scroller, &view);
        header.title().set_text(&stem(&rel));
        self.content_toolbar.set_content(Some(header.widget()));
        self.vault.note_viewed(&rel);
        self.show_names(Some(&rel));
        self.sidebar.select(Some(&rel));
        self.rename.set_enabled(true);
        view.grab_focus();
        // The previous note's editor drops here.
        self.shown = Some(Shown {
            rel,
            _editor: editor,
            _header: header,
        });
        true
    }

    /// F2 and Rename Note…: the note's title field takes focus with its text
    /// selected.
    fn focus_title(&self) {
        if let Some(s) = &self.shown {
            s._header.title().grab_focus();
            s._header.title().select_region(0, -1);
        }
    }

    /// WIN-05: no note, so the empty state.
    fn show_empty(&mut self) {
        self.vault.release(self.id);
        self.shown = None;
        self.content_toolbar.set_content(Some(&empty_page(
            &self.vault.root(),
            self.vault.has_notes(),
        )));
        self.show_names(None);
        self.sidebar.select(None);
        self.rename.set_enabled(false);
    }

    /// The breadcrumb (WIN-02), the page title and the window title.
    fn show_names(&self, rel: Option<&Path>) {
        self.breadcrumb
            .set_label(&breadcrumb_for(rel, &self.vault.name()));
        let title = rel.map(stem).unwrap_or_else(|| gettext("Burrow"));
        self.content_page.set_title(&title);
        if let Some(w) = self.split.root().and_downcast::<gtk::Window>() {
            w.set_title(Some(&title));
        }
    }

    /// F9. NavigationSplitView can't hide its sidebar while it is expanded;
    /// collapsing it and showing the content page does. A back button would
    /// open the sidebar full-width (the narrow layout, WIN-04), so the toggle
    /// stands in for it.
    fn set_sidebar_shown(&mut self, shown: bool) {
        self.sidebar_shown = shown;
        self.split.set_collapsed(!shown);
        self.split.set_show_content(true);
        self.content_header.set_show_back_button(shown);
        self.sidebar_button.set_visible(!shown);
        if let Some(w) = self.split.root().and_downcast::<gtk::Window>() {
            self.vault
                .set_window_geometry(self.id, w.default_size(), shown);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breadcrumb_is_the_folder_or_the_vault() {
        assert_eq!(breadcrumb_for(Some(Path::new("a.md")), "Notes"), "Notes");
        assert_eq!(
            breadcrumb_for(Some(Path::new("Homelab/NAS.md")), "Notes"),
            "Homelab"
        );
        assert_eq!(
            breadcrumb_for(Some(Path::new("Work/2026/q1.md")), "Notes"),
            "2026"
        );
        assert_eq!(breadcrumb_for(None, "Notes"), "Notes");
    }

    #[test]
    fn stems_drop_the_extension() {
        assert_eq!(
            stem(Path::new("Homelab/Home server setup.md")),
            "Home server setup"
        );
        assert_eq!(stem(Path::new("v1.2 plan.MD")), "v1.2 plan");
    }

    #[test]
    fn home_becomes_a_tilde() {
        let home = Path::new("/home/ben");
        assert_eq!(
            tilde(Path::new("/home/ben/Documents/Notes"), home),
            "~/Documents/Notes"
        );
        assert_eq!(tilde(Path::new("/home/ben"), home), "~");
        assert_eq!(tilde(Path::new("/home/bennett/x"), home), "/home/bennett/x");
        assert_eq!(tilde(Path::new("/srv/notes"), home), "/srv/notes");
    }
}
