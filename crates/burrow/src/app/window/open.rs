//! Which window opens what (WIN-01): a note picked here, a followed link
//! (ED-10), a backlink (LINK-03), the quick switcher (NAV-04), and a note an
//! unresolved link makes.

use super::*;

/// Where opening a note goes (WIN-01): a note is open in one window only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Route {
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
pub(super) fn route_for(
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

/// NOTE-02: where a new note goes: the sidebar's folder, or the root.
pub(super) fn new_note_folder(vault: &Vault, sidebar: &Sidebar) -> PathBuf {
    match vault.settings().new_notes_in {
        NewNotesIn::VaultRoot => PathBuf::new(),
        NewNotesIn::CurrentFolder => sidebar.selected_folder().unwrap_or_default(),
    }
}

impl NoteWindow {
    /// NAV-04: the quick switcher closed.
    pub(super) fn quick_closed(&mut self) {
        self.quick = None;
        // Focus goes back to the note (a choice that opened one focuses it
        // too).
        if self.page == Page::Note {
            self.focus = PendingFocus::Body;
        }
    }

    /// Open `rel` in this window, as a step in its history (NAV-07). False if
    /// it didn't open (already shown, blocked, or open in another window).
    pub(super) fn open(&mut self, rel: PathBuf) -> bool {
        self.open_at(rel, None)
    }

    /// `open`, then scroll to `heading` (LINK-01) once the note has loaded.
    /// A followed link takes the same path as a sidebar click (FILE-04: the
    /// note being left is saved first).
    pub(super) fn open_at(&mut self, rel: PathBuf, to: Option<Goto>) -> bool {
        let cur = self.shown_rel();
        if cur.as_ref() == Some(&rel) {
            // Picked again from the sidebar page: its page (WIN-04).
            self.show_note_page();
            return false;
        }
        let (again, goto) = (rel.clone(), to.clone());
        if !self.leave_ok(move || match goto {
            Some(Goto::Pos(at)) => WinMsg::OpenBacklink(backlinks::Open {
                path: again,
                at,
                new_window: false,
            }),
            Some(Goto::Heading(h)) => WinMsg::OpenAt(again, Some(h)),
            Some(to @ (Goto::Top | Goto::Front(_) | Goto::After(_))) => {
                WinMsg::Side(SideMsg::OpenResult(list_page::Open {
                    path: again,
                    to,
                    new_window: false,
                }))
            }
            None => WinMsg::OpenAt(again, None),
        }) {
            // The sidebar already moved its selection to the row clicked.
            self.sidebar.select(cur.as_deref());
            return false;
        }
        if self.show(rel) {
            self.history.visit(cur.as_deref());
            self.show_note_page();
            if let (Some(to), Some(p)) = (to, self.shown.borrow().as_ref()) {
                p.go_to(to);
            }
            return true;
        }
        false
    }

    /// ED-10: the user followed a link in the shown note.
    pub(super) fn follow(&mut self, f: Followed, root: &adw::ApplicationWindow) {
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
            Plan::Note { path, heading } => self.follow_note(path, heading, f.new_window),
            Plan::Create { folder, title } => {
                let (serial, new_window) = (self.serial, f.new_window);
                self.follow_create(folder, title, new_window, move || WinMsg::Follow(serial, f));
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
    pub(super) fn open_done(&self, name: &str) -> impl FnOnce(Result<(), glib::Error>) + 'static {
        let toasts = self.toasts.clone();
        let text = gettext_f("Couldn’t open “{name}”", &[("name", name)]);
        launch_done(format!("open {name}"), move || add_toast(&toasts, text))
    }

    /// A link to a note (ED-10, WIN-01, LINK-01).
    pub(super) fn follow_note(&mut self, path: PathBuf, heading: Option<String>, new_window: bool) {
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
                self.open_at(path, heading.map(Goto::Heading));
            }
        }
    }

    /// LINK-03: a backlink was chosen: the linking note opens here (or in a
    /// new window for Ctrl+click), scrolled to the link. As a followed link
    /// does (WIN-01): a note open in another window brings that one forward.
    pub(super) fn open_backlink(&mut self, o: backlinks::Open) {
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
                self.open_at(path, Some(Goto::Pos(at)));
            }
        }
    }

    /// WIN-01: where opening `path` goes, for a result, a link, a backlink
    /// or a rename: the caller sends its own follow-up.
    pub(super) fn route(&self, path: &Path, new_window: bool) -> Route {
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
    pub(super) fn follow_create(
        &mut self,
        folder: Option<PathBuf>,
        title: String,
        new_window: bool,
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
            if !self.leave_ok(redo) {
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
            self.open_at(rel, None);
        }
    }

    /// NAV-04: the quick switcher, over this window. Not over another
    /// dialog (Unsaved Changes, Move To…), and not twice.
    pub(super) fn quick_switcher(&mut self, root: &adw::ApplicationWindow) {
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
            &self.tx,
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
    pub(super) fn quick_choice(&mut self, choice: Choice) {
        match choice {
            Choice::Open { path, new_window } => {
                self.follow_note(path, None, new_window);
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
                    Plan::Note { path, .. } => self.follow_note(path, None, new_window),
                    Plan::Create { folder, title } => {
                        // After an Unsaved Changes question, the same choice
                        // again (not a followed link, which would need the
                        // index).
                        let again = Choice::Create { name, new_window };
                        self.follow_create(folder, title, new_window, move || {
                            WinMsg::QuickChoice(again)
                        });
                    }
                    _ => self.toast(gettext("Couldn’t create a note")),
                }
            }
        }
    }

    /// NOTE-02: where a new note goes: the sidebar's folder, or the root.
    pub(super) fn new_note_folder(&self) -> PathBuf {
        new_note_folder(&self.vault, &self.sidebar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
