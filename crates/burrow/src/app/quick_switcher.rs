//! The quick switcher (NAV-04, Ctrl+O, board C1): an `AdwDialog` with a
//! search entry over the vault's notes, fuzzy-matched on titles and aliases
//! as the link popup ranks them (`suggest::rank`), "Create note “…”" below
//! them, and a footer of key hints. An empty query lists the recently opened
//! notes, newest first, without the note open in this window (§20).
//!
//! The entry keeps the focus: a capture-phase key controller on the dialog
//! moves the selection (Up, Down) and acts on it (Enter, Shift+Enter,
//! Ctrl+Enter, Esc). It is a Relm4 component: the window holds its
//! `Controller` while it is open, sends it `Msg::Refresh` when the index
//! changes and does what it says (`Output`: `Chosen(Choice)`, `Closed`).

use super::suggest::{self, creatable, folder_of};
use crate::editor::complete::Suggestion;
use crate::i18n::{gettext, gettext_f};
use crate::ui::picker;
use crate::ui::suggest::{Entry, row_for};
use burrow_core::index::Index;
use burrow_core::title::{fold, of_path};
use relm4::adw::prelude::*;
use relm4::gtk::{gdk, glib, pango};
use relm4::prelude::*;
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::{adw, gtk, view};
use std::path::{Path, PathBuf};

/// How many notes the list shows: C1 shows four; eight fit a laptop screen
/// with room to spare and keep the list a glance.
pub const MAX_RESULTS: usize = 8;

/// A note the list offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    /// The title, or the alias that matched; `positions` (character
    /// indices) are highlighted.
    pub label: String,
    pub positions: Vec<usize>,
    /// The folder (the vault's name at the root); for an alias, "Title ·
    /// folder" (§20).
    pub detail: String,
}

/// What the list shows for a query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Results {
    pub hits: Vec<Hit>,
    /// The index is still being built (VLT-07): a spinner row stands in for
    /// the matches.
    pub waiting: bool,
    /// The name "Create note “…”" offers.
    pub create: Option<String>,
}

/// The rows for `query`. `ix` is `None` while the index builds; `recent` is
/// `Vault::recent()` (only read for an empty query); `notes` is
/// `Vault::notes()` (only read while the index builds); `here` is the note
/// open in this window; `vault` is the vault's name, the folder of a note
/// at its root.
pub fn results(
    ix: Option<&Index>,
    recent: &[PathBuf],
    notes: &[PathBuf],
    here: Option<&Path>,
    query: &str,
    vault: &str,
) -> Results {
    if query.trim().is_empty() {
        // §20: the recently opened notes, newest first, without this
        // window's. They need no index.
        let hits = recent
            .iter()
            .filter(|p| Some(p.as_path()) != here)
            .take(MAX_RESULTS)
            .map(|p| Hit {
                path: p.clone(),
                label: of_path(p),
                positions: Vec::new(),
                detail: folder_of(p, vault),
            })
            .collect();
        return Results {
            hits,
            waiting: false,
            create: None,
        };
    }
    let from = here.unwrap_or(Path::new(""));
    match ix {
        Some(ix) => Results {
            hits: suggest::rank(ix, query, vault, MAX_RESULTS, true)
                .into_iter()
                .map(|r| Hit {
                    path: r.path.to_path_buf(),
                    label: r.label,
                    positions: r.positions,
                    detail: r.detail,
                })
                .collect(),
            waiting: false,
            create: creatable(ix, from, query),
        },
        // VLT-07: nothing can be fuzzy-matched yet. A note the typed name
        // names exactly (by file name) is offered instead of Create, so
        // Create never makes a second note of a name that exists; any other
        // name can still be made.
        None => match create_target(query).and_then(|n| named_note(notes, n)) {
            Some(path) => {
                let label = of_path(path);
                Results {
                    hits: vec![Hit {
                        positions: (0..label.chars().count()).collect(),
                        label,
                        detail: folder_of(path, vault),
                        path: path.to_path_buf(),
                    }],
                    waiting: true,
                    create: None,
                }
            }
            None => Results {
                hits: Vec::new(),
                waiting: true,
                create: creatable(&Index::default(), from, query),
            },
        },
    }
}

/// The note `name` names without the index (VLT-07): a bare name by file
/// name, a path (`a/b`, `/a/b`, either with `.md`) by vault path, compared
/// the one way names are (`title::fold`: case and Unicode normalisation).
/// Aliases need the index, so they aren't matched here. Several matches: the
/// shallowest, then the first by path.
pub fn named_note<'a>(notes: &'a [PathBuf], name: &str) -> Option<&'a Path> {
    let name = name.trim().trim_start_matches('/');
    let name = fold(super::follow::strip_md(name));
    if name.is_empty() {
        return None;
    }
    let bare = !name.contains('/');
    notes
        .iter()
        .filter(|p| {
            let key = if bare {
                of_path(p)
            } else {
                p.with_extension("").to_string_lossy().into_owned()
            };
            fold(&key) == name
        })
        .min_by_key(|p| (p.components().count(), p.as_path()))
        .map(PathBuf::as_path)
}

/// What Ctrl+Enter makes (or opens, if a note has that name): the typed
/// name, when a link could name a note with it.
pub fn create_target(query: &str) -> Option<&str> {
    let name = query.trim();
    (!name.is_empty() && !name.contains(['[', ']', '|', '#', '^'])).then_some(name)
}

/// What the user chose; the window acts on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Open this note here (or present the window that has it), or in a new
    /// window.
    Open { path: PathBuf, new_window: bool },
    /// Create a note with this name where new notes go (NOTE-02), or open
    /// the note that has it already (while the index builds, by
    /// `named_note`).
    Create { name: String, new_window: bool },
}

/// What the dialog needs from the window.
pub struct Init {
    /// The rows for a query, from the vault (`results`).
    pub lookup: Box<dyn Fn(&str) -> Results>,
}

/// What the dialog tells the window.
#[derive(Debug)]
pub enum Output {
    /// The user chose; the dialog is closing.
    Chosen(Choice),
    /// The dialog closed, chosen or not.
    Closed,
}

/// One row of the list, by index.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    Note(PathBuf),
    Create(String),
    Waiting,
}

/// What a key does in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    /// Up and Down move through the rows that can be chosen.
    Step {
        down: bool,
    },
    /// Enter acts on the chosen row.
    Choose {
        new_window: bool,
    },
    /// Ctrl+Enter makes the typed name, whatever is chosen.
    CreateTyped {
        new_window: bool,
    },
    Close,
}

/// What `key` does, if the dialog takes it; any other key goes on to the
/// entry.
fn key_action(key: gdk::Key, mods: gdk::ModifierType) -> Option<KeyAction> {
    let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
    let new_window = mods.contains(gdk::ModifierType::SHIFT_MASK);
    match key {
        gdk::Key::Up | gdk::Key::KP_Up => Some(KeyAction::Step { down: false }),
        gdk::Key::Down | gdk::Key::KP_Down => Some(KeyAction::Step { down: true }),
        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter if ctrl => {
            Some(KeyAction::CreateTyped { new_window })
        }
        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => {
            Some(KeyAction::Choose { new_window })
        }
        gdk::Key::Escape => Some(KeyAction::Close),
        _ => None,
    }
}

/// The rows `r` makes: the spinner, then the notes, then Create.
fn lines_of(r: &Results) -> Vec<Line> {
    let waiting = r.waiting.then_some(Line::Waiting);
    let notes = r.hits.iter().map(|h| Line::Note(h.path.clone()));
    let create = r.create.iter().map(|n| Line::Create(n.clone()));
    waiting.into_iter().chain(notes).chain(create).collect()
}

/// The row chosen after the rows were made again: a note stays chosen while
/// it is listed; otherwise the first result is (so the index arriving moves
/// the choice off Create).
fn chosen_after(lines: &[Line], chosen: Option<&Line>) -> Option<usize> {
    chosen
        .filter(|l| matches!(l, Line::Note(_)))
        .and_then(|k| lines.iter().position(|l| l == k))
        .or_else(|| lines.iter().position(|l| *l != Line::Waiting))
}

/// The row Up or Down moves to from the row at index `at`, among the rows
/// that can be chosen.
fn step(lines: &[Line], at: Option<usize>, down: bool) -> Option<usize> {
    let can: Vec<usize> = (0..lines.len())
        .filter(|&i| lines[i] != Line::Waiting)
        .collect();
    let at = at.and_then(|r| can.iter().position(|&i| i == r));
    picker::step(can.len(), at, down).map(|i| can[i])
}

/// The open dialog. The window keeps its `Controller` while it is open and
/// sends `Msg::Refresh` when the index changes.
pub struct QuickSwitcher {
    lookup: Box<dyn Fn(&str) -> Results>,
    lines: Vec<Line>,
    /// The text the rows were made for: Enter acts on rows for what is
    /// typed now, not on ones a later key hasn't replaced yet.
    built_for: String,
    /// The next button press opens in a new window (Ctrl, or the middle
    /// button).
    new_window_click: bool,
}

#[derive(Debug)]
pub enum Msg {
    /// Make the rows again for what is typed (and after the index changed).
    Refresh,
    Key(KeyAction),
    /// A button went down on the list; `new_window` for Ctrl or the middle
    /// button.
    Pressed {
        new_window: bool,
    },
    /// It came up at `y` in the list: the row there opens.
    Released {
        y: f64,
    },
    Closed,
}

impl QuickSwitcher {
    /// Open the switcher over `parent`; `to_msg` turns what it says into
    /// the window's message.
    pub fn present<M: 'static>(
        parent: &impl IsA<gtk::Widget>,
        init: Init,
        sender: &relm4::Sender<M>,
        to_msg: impl Fn(Output) -> M + 'static,
    ) -> Controller<Self> {
        let ctl = Self::builder().launch(init).forward(sender, to_msg);
        ctl.widget().present(Some(parent));
        let search = ctl.widgets().search.clone();
        // Only here is the window known to take the focus.
        glib::idle_add_local_once(move || {
            search.grab_focus();
        });
        ctl
    }

    /// Make the rows again for what is typed.
    fn refresh(&mut self, w: &QuickSwitcherWidgets) {
        let text = w.search.text().to_string();
        let r = (self.lookup)(&text);
        self.built_for = text;
        let kept = selected(&self.lines, &w.list);
        w.list.remove_all();
        if r.waiting {
            w.list.append(&row_for(&Entry::Waiting));
        }
        for h in &r.hits {
            w.list.append(&row_for(&Entry::Item(Suggestion {
                label: h.label.clone(),
                positions: h.positions.clone(),
                detail: h.detail.clone(),
                insert: String::new(),
                alias: None,
            })));
        }
        if let Some(name) = &r.create {
            w.list.append(&create_row(name));
        }
        self.lines = lines_of(&r);
        // An empty list says so to a screen reader by having no rows; it
        // hides, so the footer meets the entry.
        w.scroller.set_visible(!self.lines.is_empty());
        select(w, chosen_after(&self.lines, kept.as_ref()));
    }

    /// Act on the chosen row.
    fn choose(&self, w: &QuickSwitcherWidgets, new_window: bool) -> Option<Choice> {
        match selected(&self.lines, &w.list)? {
            Line::Note(path) => Some(Choice::Open { path, new_window }),
            Line::Create(name) => Some(Choice::Create { name, new_window }),
            Line::Waiting => None,
        }
    }
}

/// The row that is chosen.
fn selected(lines: &[Line], list: &gtk::ListBox) -> Option<Line> {
    let i = list.selected_row()?.index();
    lines.get(usize::try_from(i).ok()?).cloned()
}

/// Choose the row at `at`.
fn select(w: &QuickSwitcherWidgets, at: Option<usize>) {
    let row = at.and_then(|i| w.list.row_at_index(i as i32));
    w.list.select_row(row.as_ref());
    // Focus stays in the entry, so a screen reader follows the choice
    // through the entry's active descendant (the combobox pattern).
    match &row {
        Some(r) => w
            .search
            .update_relation(&[gtk::accessible::Relation::ActiveDescendant(r.upcast_ref())]),
        None => w
            .search
            .reset_relation(gtk::AccessibleRelation::ActiveDescendant),
    }
    // Keep it in sight in a list that scrolls, without taking the
    // entry's focus. Laid out rows only: a fresh list starts at the top.
    if let Some(r) = row
        && let Some(b) = r.compute_bounds(&w.list)
    {
        let adj = w.scroller.vadjustment();
        let (top, bottom) = (f64::from(b.y()), f64::from(b.y() + b.height()));
        if top < adj.value() {
            adj.set_value(top);
        } else if bottom > adj.value() + adj.page_size() {
            adj.set_value(bottom - adj.page_size());
        }
    }
}

#[relm4::component(pub)]
impl Component for QuickSwitcher {
    type Init = Init;
    type Input = Msg;
    type Output = Output;
    type CommandOutput = ();

    view! {
        adw::Dialog {
            // Not shown (there is no header bar); a screen reader reads it.
            set_title: &gettext("Quick Switcher"),
            set_content_width: 560,
            set_follows_content_size: true,
            add_css_class: "quick-switcher",

            // The entry keeps the focus; these keys are the list's.
            add_controller = gtk::EventControllerKey {
                set_propagation_phase: gtk::PropagationPhase::Capture,
                connect_key_pressed[sender] => move |_, key, _, mods| match key_action(key, mods) {
                    Some(action) => {
                        sender.input(Msg::Key(action));
                        glib::Propagation::Stop
                    }
                    None => glib::Propagation::Proceed,
                },
            },
            // The window may have dropped the controller by then.
            connect_closed[sender] => move |_| {
                sender.input_sender().send(Msg::Closed).ok();
            },

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,

                #[name = "search"]
                gtk::SearchEntry {
                    set_hexpand: true,
                    set_placeholder_text: Some(&gettext("Go to a note")),
                    // The rows follow every key: ranking is in memory and
                    // quick (PERF-05), and Enter must act on what is typed
                    // (the default 150 ms delay would leave stale rows).
                    set_search_delay: 0,
                    update_property: &[gtk::accessible::Property::Label(&gettext("Note Name"))],
                    connect_search_changed => Msg::Refresh,
                },

                #[name = "scroller"]
                gtk::ScrolledWindow {
                    set_hscrollbar_policy: gtk::PolicyType::Never,
                    set_propagate_natural_height: true,
                    // Eight results and the Create row (C1's 56 px rows).
                    set_max_content_height: 520,

                    #[name = "list"]
                    gtk::ListBox {
                        add_css_class: "navigation-sidebar",
                        set_selection_mode: gtk::SelectionMode::Single,
                        set_activate_on_single_click: false,
                        set_focusable: false,
                        update_property: &[gtk::accessible::Property::Label(&gettext("Notes"))],
                        // The separator above "Create note" is the list's
                        // header for that row, as in the link popup (B3).
                        set_header_func: |row, _| {
                            let create = row.widget_name() == "create";
                            let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
                            row.set_header(create.then_some(&rule));
                        },

                        // A click opens the row; Ctrl+click and a middle
                        // click open it in a new window. The press says
                        // which; the list activates on the release.
                        add_controller = gtk::GestureClick {
                            set_button: 0,
                            set_propagation_phase: gtk::PropagationPhase::Capture,
                            connect_pressed[sender] => move |g, _, _, _| {
                                let ctrl = g
                                    .current_event_state()
                                    .contains(gdk::ModifierType::CONTROL_MASK);
                                let new_window = ctrl || g.current_button() == gdk::BUTTON_MIDDLE;
                                sender.input(Msg::Pressed { new_window });
                            },
                            connect_released[sender] => move |g, _, _, y| {
                                if g.current_button() != gdk::BUTTON_SECONDARY {
                                    sender.input(Msg::Released { y });
                                }
                            },
                        },
                    },
                },

                gtk::Separator {},

                // C1's footer: the keys, as B3's. They wrap onto a second
                // line in a narrow window (WIN-04) rather than widen the
                // dialog past it.
                adw::WrapBox {
                    add_css_class: "complete-hints",
                    set_child_spacing: 18,
                    set_line_spacing: 6,

                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: "↑↓",
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Choose"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Enter"),
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Open"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Shift+Enter"),
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Open in new window"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Esc"),
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Close"),
                            add_css_class: "dim-label",
                        },
                    },
                },
            },
        }
    }

    fn init(init: Init, root: Self::Root, sender: ComponentSender<Self>) -> ComponentParts<Self> {
        let mut model = QuickSwitcher {
            lookup: init.lookup,
            lines: Vec::new(),
            built_for: String::new(),
            new_window_click: false,
        };
        let widgets = view_output!();
        model.refresh(&widgets);
        root.set_focus(Some(&widgets.search));
        ComponentParts { model, widgets }
    }

    fn update_with_view(
        &mut self,
        widgets: &mut Self::Widgets,
        msg: Msg,
        sender: ComponentSender<Self>,
        root: &Self::Root,
    ) {
        let finish = |choice: Choice| {
            root.close();
            sender.output(Output::Chosen(choice)).ok();
        };
        match msg {
            Msg::Refresh => self.refresh(widgets),
            Msg::Key(action) => {
                // Belt and braces with the zero search delay: never act on
                // rows made for other text.
                if self.built_for != widgets.search.text().as_str() {
                    self.refresh(widgets);
                }
                match action {
                    KeyAction::Step { down } => {
                        let at = widgets
                            .list
                            .selected_row()
                            .and_then(|r| usize::try_from(r.index()).ok());
                        if let Some(i) = step(&self.lines, at, down) {
                            select(widgets, Some(i));
                        }
                    }
                    KeyAction::Choose { new_window } => {
                        if let Some(choice) = self.choose(widgets, new_window) {
                            finish(choice);
                        }
                    }
                    KeyAction::CreateTyped { new_window } => {
                        let text = widgets.search.text();
                        if let Some(name) = create_target(&text) {
                            finish(Choice::Create {
                                name: name.to_string(),
                                new_window,
                            });
                        }
                    }
                    KeyAction::Close => {
                        root.close();
                    }
                }
            }
            Msg::Pressed { new_window } => self.new_window_click = new_window,
            Msg::Released { y } => {
                let new_window = std::mem::take(&mut self.new_window_click);
                if let Some(row) = widgets.list.row_at_y(y as i32)
                    && row.is_selectable()
                {
                    widgets.list.select_row(Some(&row));
                    if let Some(choice) = self.choose(widgets, new_window) {
                        finish(choice);
                    }
                }
            }
            Msg::Closed => {
                sender.output(Output::Closed).ok();
            }
        }
    }
}

/// C1's "Create note “…”" row, with its key on the right.
fn create_row(name: &str) -> gtk::ListBoxRow {
    let label = gettext_f("Create note “{title}”", &[("title", name)]);
    view! {
        row = gtk::ListBoxRow {
            set_widget_name: "create",
            set_focusable: false,

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 10,

                gtk::Image {
                    set_icon_name: Some("list-add-symbolic"),
                },
                gtk::Label {
                    set_xalign: 0.0,
                    set_hexpand: true,
                    set_ellipsize: pango::EllipsizeMode::End,
                    set_label: &label,
                },
                gtk::Label {
                    set_label: &gettext("Ctrl+Enter"),
                    add_css_class: "caption",
                    add_css_class: "dim-label",
                },
            },
        }
    }
    row.update_property(&[gtk::accessible::Property::Label(&label)]);
    row
}

#[cfg(test)]
mod tests {
    #[test]
    fn named_note_strips_md_in_any_case() {
        let notes: Vec<PathBuf> = ["Plan.md"].map(PathBuf::from).into();
        assert_eq!(named_note(&notes, "Plan.Md"), Some(Path::new("Plan.md")));
        assert_eq!(named_note(&notes, "plan.mD"), Some(Path::new("Plan.md")));
    }

    use super::*;

    fn ix() -> Index {
        let mut ix = Index::default();
        for (p, t) in [
            ("Homelab/Home server setup.md", "x\n"),
            ("Home insurance renewal.md", "x\n"),
            ("Recipes/Homemade pasta.md", "x\n"),
            ("Homelab/Homelab budget.md", "x\n"),
            (
                "Projects/Garden plan.md",
                "---\naliases: [GP, Veg patch]\n---\n",
            ),
        ] {
            ix.update(Path::new(p), t);
        }
        ix
    }

    fn paths(r: &Results) -> Vec<&str> {
        r.hits.iter().map(|h| h.path.to_str().unwrap()).collect()
    }

    #[test]
    fn an_empty_query_lists_recent_notes_without_this_windows() {
        let recent: Vec<PathBuf> = ["b.md", "Sub/a.md", "c.md"].map(PathBuf::from).into();
        let r = results(
            Some(&ix()),
            &recent,
            &[],
            Some(Path::new("Sub/a.md")),
            "  ",
            "Notes",
        );
        assert_eq!(paths(&r), ["b.md", "c.md"]);
        assert_eq!(r.hits[0].label, "b");
        assert_eq!(r.hits[0].detail, "Notes");
        assert!(r.hits[0].positions.is_empty());
        assert_eq!(r.create, None);
        assert!(!r.waiting);
        // Recents need no index.
        let r = results(None, &recent, &[], None, "", "Notes");
        assert_eq!(paths(&r), ["b.md", "Sub/a.md", "c.md"]);
        assert_eq!(r.hits[1].detail, "Sub");
        assert!(!r.waiting);
    }

    #[test]
    fn recents_stop_at_the_list_size() {
        let recent: Vec<PathBuf> = (0..20).map(|i| PathBuf::from(format!("{i}.md"))).collect();
        assert_eq!(
            results(None, &recent, &[], None, "", "Notes").hits.len(),
            MAX_RESULTS
        );
    }

    #[test]
    fn a_query_matches_titles_with_their_folder_and_offers_create() {
        let r = results(Some(&ix()), &[], &[], None, "hom", "Notes");
        assert_eq!(r.hits.len(), 4);
        assert!(r.hits.iter().all(|h| h.label.starts_with("Hom")));
        let setup = r
            .hits
            .iter()
            .find(|h| h.label == "Home server setup")
            .unwrap();
        assert_eq!(setup.detail, "Homelab");
        assert_eq!(setup.positions, [0, 1, 2]);
        let renewal = r
            .hits
            .iter()
            .find(|h| h.label.starts_with("Home ins"))
            .unwrap();
        assert_eq!(renewal.detail, "Notes");
        assert_eq!(r.create.as_deref(), Some("hom"));
    }

    #[test]
    fn an_alias_shows_as_itself_under_its_note() {
        let r = results(Some(&ix()), &[], &[], None, "GP", "Notes");
        let h = &r.hits[0];
        assert_eq!(h.label, "GP");
        assert_eq!(h.detail, "Garden plan · Projects");
        assert_eq!(h.path, Path::new("Projects/Garden plan.md"));
        // One row per note, though its title matches too.
        assert_eq!(
            r.hits
                .iter()
                .filter(|h| h.path == Path::new("Projects/Garden plan.md"))
                .count(),
            1
        );
    }

    #[test]
    fn the_list_is_capped() {
        let mut ix = Index::default();
        for i in 0..30 {
            ix.update(Path::new(&format!("Note {i}.md")), "x\n");
        }
        let r = results(Some(&ix), &[], &[], None, "note", "Notes");
        assert_eq!(r.hits.len(), MAX_RESULTS);
    }

    #[test]
    fn create_is_offered_as_the_link_popup_offers_it() {
        let ix = ix();
        // An existing title or alias: no Create row (Ctrl+Enter opens it).
        assert_eq!(
            results(Some(&ix), &[], &[], None, "homelab budget", "Notes").create,
            None
        );
        assert_eq!(
            results(Some(&ix), &[], &[], None, "veg patch", "Notes").create,
            None
        );
        // A path makes its folders; a link's own characters can't.
        assert_eq!(
            results(Some(&ix), &[], &[], None, "Work/Plan", "Notes")
                .create
                .as_deref(),
            Some("Work/Plan")
        );
        assert_eq!(
            results(Some(&ix), &[], &[], None, "a#b", "Notes").create,
            None
        );
        assert_eq!(
            results(Some(&ix), &[], &[], None, "../x", "Notes").create,
            None
        );
    }

    #[test]
    fn while_the_index_builds_there_is_a_spinner_and_create() {
        let r = results(None, &[PathBuf::from("a.md")], &[], None, "hom", "Notes");
        assert!(r.waiting);
        assert!(r.hits.is_empty());
        assert_eq!(r.create.as_deref(), Some("hom"));
    }

    #[test]
    fn while_the_index_builds_a_name_that_exists_offers_its_note() {
        let notes: Vec<PathBuf> = [
            "Homelab/Home server setup.md",
            "Home.md",
            "Deep/Down/Home.md",
        ]
        .map(PathBuf::from)
        .into();
        // Any case, anywhere: the note shows instead of Create.
        let r = results(None, &[], &notes, None, "home SERVER setup", "Notes");
        assert!(r.waiting);
        assert_eq!(r.create, None);
        assert_eq!(paths(&r), ["Homelab/Home server setup.md"]);
        assert_eq!(r.hits[0].label, "Home server setup");
        assert_eq!(r.hits[0].detail, "Homelab");
        // A name that matches nothing is still made.
        let r = results(None, &[], &notes, None, "Home server", "Notes");
        assert!(r.hits.is_empty());
        assert_eq!(r.create.as_deref(), Some("Home server"));
    }

    #[test]
    fn named_note_matches_names_and_paths_ignoring_case() {
        let notes: Vec<PathBuf> = ["Deep/Down/Home.md", "Home.md", "Work/Plan.md"]
            .map(PathBuf::from)
            .into();
        // The shallowest of several.
        assert_eq!(named_note(&notes, " home "), Some(Path::new("Home.md")));
        assert_eq!(named_note(&notes, "home.md"), Some(Path::new("Home.md")));
        assert_eq!(
            named_note(&notes, "work/plan"),
            Some(Path::new("Work/Plan.md"))
        );
        assert_eq!(
            named_note(&notes, "/Deep/Down/Home"),
            Some(Path::new("Deep/Down/Home.md"))
        );
        // A path names its own folder only.
        assert_eq!(named_note(&notes, "Other/Plan"), None);
        assert_eq!(named_note(&notes, "Pla"), None);
        assert_eq!(named_note(&notes, ""), None);
    }

    #[test]
    fn named_note_matches_composed_and_decomposed_names() {
        // "Café" as one code point (NFC) and as "e" + combining acute (NFD):
        // the same name, so Create is never offered for a twin.
        let composed = "Caf\u{e9}";
        let decomposed = "Cafe\u{301}";
        let notes: Vec<PathBuf> = [format!("{composed}.md"), format!("Work/{composed}.md")]
            .map(PathBuf::from)
            .into();
        assert_eq!(
            named_note(&notes, decomposed),
            Some(Path::new(&format!("{composed}.md")))
        );
        assert_eq!(
            named_note(&notes, &format!("work/{decomposed}.MD")),
            Some(Path::new(&format!("Work/{composed}.md")))
        );
        let notes: Vec<PathBuf> = vec![PathBuf::from(format!("{decomposed}.md"))];
        assert_eq!(
            named_note(&notes, composed),
            Some(Path::new(&format!("{decomposed}.md")))
        );
    }

    #[test]
    fn ctrl_enter_takes_a_name_a_link_could_hold() {
        assert_eq!(create_target("  Plan "), Some("Plan"));
        assert_eq!(create_target("Work/Plan"), Some("Work/Plan"));
        assert_eq!(create_target(" "), None);
        assert_eq!(create_target("a|b"), None);
        assert_eq!(create_target("[[x"), None);
    }

    fn note(p: &str) -> Line {
        Line::Note(PathBuf::from(p))
    }

    #[test]
    fn the_rows_are_the_spinner_then_notes_then_create() {
        let r = Results {
            hits: ["a.md", "b.md"]
                .map(|p| Hit {
                    path: PathBuf::from(p),
                    label: String::new(),
                    positions: Vec::new(),
                    detail: String::new(),
                })
                .into(),
            waiting: true,
            create: Some("x".into()),
        };
        assert_eq!(
            lines_of(&r),
            [
                Line::Waiting,
                note("a.md"),
                note("b.md"),
                Line::Create("x".into())
            ]
        );
        assert!(lines_of(&Results::default()).is_empty());
    }

    #[test]
    fn a_listed_note_stays_chosen_and_otherwise_the_first_result_is() {
        let lines = [
            Line::Waiting,
            note("a.md"),
            note("b.md"),
            Line::Create("x".into()),
        ];
        assert_eq!(chosen_after(&lines, Some(&note("b.md"))), Some(2));
        // Gone from the list, or Create (which the index arriving moves the
        // choice off), or nothing chosen: the first row that can be.
        assert_eq!(chosen_after(&lines, Some(&note("c.md"))), Some(1));
        assert_eq!(
            chosen_after(&lines, Some(&Line::Create("x".into()))),
            Some(1)
        );
        assert_eq!(chosen_after(&lines, None), Some(1));
        assert_eq!(chosen_after(&[Line::Waiting], None), None);
        assert_eq!(chosen_after(&[], None), None);
    }

    #[test]
    fn up_and_down_skip_the_spinner_and_stop_at_the_ends() {
        let lines = [
            Line::Waiting,
            note("a.md"),
            note("b.md"),
            Line::Create("x".into()),
        ];
        // Nothing chosen: the first row that can be, either way.
        assert_eq!(step(&lines, None, true), Some(1));
        assert_eq!(step(&lines, None, false), Some(1));
        assert_eq!(step(&lines, Some(1), true), Some(2));
        assert_eq!(step(&lines, Some(2), true), Some(3));
        assert_eq!(step(&lines, Some(3), true), Some(3));
        assert_eq!(step(&lines, Some(3), false), Some(2));
        assert_eq!(step(&lines, Some(1), false), Some(1));
        // The spinner can't be chosen: from it, as from nothing.
        assert_eq!(step(&lines, Some(0), true), Some(1));
        assert_eq!(step(&[Line::Waiting], None, true), None);
        assert_eq!(step(&[], Some(0), false), None);
    }

    #[test]
    fn the_keys_the_dialog_takes() {
        let none = gdk::ModifierType::empty();
        let (shift, ctrl) = (
            gdk::ModifierType::SHIFT_MASK,
            gdk::ModifierType::CONTROL_MASK,
        );
        assert_eq!(
            key_action(gdk::Key::Up, none),
            Some(KeyAction::Step { down: false })
        );
        assert_eq!(
            key_action(gdk::Key::KP_Down, none),
            Some(KeyAction::Step { down: true })
        );
        assert_eq!(
            key_action(gdk::Key::Return, none),
            Some(KeyAction::Choose { new_window: false })
        );
        assert_eq!(
            key_action(gdk::Key::KP_Enter, shift),
            Some(KeyAction::Choose { new_window: true })
        );
        assert_eq!(
            key_action(gdk::Key::Return, ctrl),
            Some(KeyAction::CreateTyped { new_window: false })
        );
        assert_eq!(
            key_action(gdk::Key::ISO_Enter, ctrl | shift),
            Some(KeyAction::CreateTyped { new_window: true })
        );
        assert_eq!(key_action(gdk::Key::Escape, none), Some(KeyAction::Close));
        // Anything else is the entry's.
        assert_eq!(key_action(gdk::Key::a, none), None);
        assert_eq!(key_action(gdk::Key::Tab, none), None);
    }
}
