//! The window's actions and shortcuts (§14): what its menus, buttons and
//! keys call, as `WinMsg`s.

use super::*;

/// The actions the window turns on and off as notes show.
pub(super) struct Actions {
    /// `win.rename-note`: on while a note shows.
    pub rename: gio::SimpleAction,
    /// ED-13: `win.insert`, on while a note Burrow edits shows.
    pub insert: gio::SimpleAction,
    /// ED-21: `win.find`, `win.find-next` and `win.find-previous`.
    pub find: [gio::SimpleAction; 3],
    /// ED-06: `win.show-syntax`, Ctrl+M, for this window only.
    pub raw: gio::SimpleAction,
}

/// Adds the window's actions and shortcuts to `root`.
pub(super) fn install(
    root: &adw::ApplicationWindow,
    sender: &ComponentSender<NoteWindow>,
    vault: &Vault,
    id: WinId,
) -> Actions {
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
    action("back", || WinMsg::History(HistoryMsg::Back));
    action("forward", || WinMsg::History(HistoryMsg::Forward));
    action("new-note", || WinMsg::NewNote);
    // Ctrl+O (NAV-04, §14): an application accelerator; GtkTextView
    // has no Ctrl+O binding (§6.1 G16).
    action("quick-switcher", || WinMsg::QuickSwitcher);
    // Ctrl+Shift+F (NAV-05, §14): an application accelerator; no widget
    // in the window binds the key (§6.1 G16).
    action("search", || WinMsg::Side(SideMsg::Search));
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
    item_action("rename-folder", |rel| {
        WinMsg::Move(MoveMsg::RenameFolder(rel))
    });
    item_action("move-to", |rel| WinMsg::Move(MoveMsg::MoveTo(rel)));
    item_action("new-folder", |rel| WinMsg::Move(MoveMsg::NewFolder(rel)));
    item_action("copy-link", WinMsg::CopyLink);
    item_action("open-in-new-window", WinMsg::OpenInNewWindow);
    item_action("rename-item", |rel| WinMsg::Move(MoveMsg::RenameItem(rel)));
    item_action("show-in-files", WinMsg::ShowInFiles);
    item_action("trash", |rel| WinMsg::Trash(TrashMsg::Request(rel)));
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
    crate::hooks::install_window_hooks(root);
    let new_window = gio::SimpleAction::new("new-window", None);
    let v = vault.clone();
    new_window.connect_activate(move |_, _| {
        v.new_window_on_recent();
    });
    root.add_action(&new_window);
    // Ctrl+M is per window; the setting only says what a window starts
    // with.
    let raw = gio::SimpleAction::new_stateful(
        "show-syntax",
        None,
        &vault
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
    let (v, id) = (vault.clone(), id);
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
    Actions {
        rename,
        insert,
        find,
        raw,
    }
}
