//! The quick switcher (NAV-04, Ctrl+O, board C1): an `AdwDialog` with a
//! search entry over the vault's notes, fuzzy-matched on titles and aliases
//! as the link popup ranks them (`suggest::rank`), "Create note “…”" below
//! them, and a footer of key hints. An empty query lists the recently opened
//! notes, newest first, without the note open in this window (§20).
//!
//! The entry keeps the focus: a capture-phase key controller on the dialog
//! moves the selection (Up, Down) and acts on it (Enter, Shift+Enter,
//! Ctrl+Enter, Esc). The window does what was chosen (`Choice`).

use super::suggest::{self, creatable, folder_of};
use crate::editor::complete::Suggestion;
use crate::i18n::{gettext, gettext_f};
use crate::ui::suggest::{Entry, row_for};
use burrow_core::index::Index;
use burrow_core::title::{fold, of_path};
use relm4::adw::prelude::*;
use relm4::gtk::{gdk, glib, pango};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::{adw, gtk, view};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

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
    pub on_choice: Box<dyn Fn(Choice)>,
    /// The dialog closed, chosen or not.
    pub on_closed: Box<dyn Fn()>,
}

/// One row of the list, by index.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    Note(PathBuf),
    Create(String),
    Waiting,
}

/// The open dialog. The window keeps it while it is open (the dialog's own
/// handlers hold it weakly) and calls `refresh` when the index changes.
pub struct QuickSwitcher {
    init: Init,
    dialog: adw::Dialog,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    scroller: gtk::ScrolledWindow,
    lines: RefCell<Vec<Line>>,
    /// The text the rows were made for: Enter acts on rows for what is
    /// typed now, not on ones a later key hasn't replaced yet.
    built_for: RefCell<String>,
    /// The next button press opens in a new window (Ctrl, or the middle
    /// button).
    new_window_click: Cell<bool>,
}

/// Open the switcher over `parent`.
pub fn present(parent: &impl IsA<gtk::Widget>, init: Init) -> Rc<QuickSwitcher> {
    view! {
        dialog = adw::Dialog {
            // Not shown (there is no header bar); a screen reader reads it.
            set_title: &gettext("Quick Switcher"),
            set_content_width: 560,
            set_follows_content_size: true,
            add_css_class: "quick-switcher",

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
    // The separator above "Create note" is the list's header for that row,
    // as in the link popup (B3).
    list.set_header_func(|row, _| {
        let create = row.widget_name() == "create";
        let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
        row.set_header(create.then_some(&rule));
    });

    let qs = Rc::new(QuickSwitcher {
        init,
        dialog: dialog.clone(),
        search: search.clone(),
        list: list.clone(),
        scroller: scroller.clone(),
        lines: RefCell::default(),
        built_for: RefCell::default(),
        new_window_click: Cell::new(false),
    });

    let w = Rc::downgrade(&qs);
    search.connect_search_changed(move |_| {
        if let Some(q) = w.upgrade() {
            q.refresh();
        }
    });
    // A click opens the row; Ctrl+click and a middle click open it in a new
    // window. The press says which; the list activates on the release.
    let click = gtk::GestureClick::new();
    click.set_button(0);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    let w = Rc::downgrade(&qs);
    click.connect_pressed(move |g, _, _, _| {
        if let Some(q) = w.upgrade() {
            let ctrl = g
                .current_event_state()
                .contains(gdk::ModifierType::CONTROL_MASK);
            q.new_window_click
                .set(ctrl || g.current_button() == gdk::BUTTON_MIDDLE);
        }
    });
    let w = Rc::downgrade(&qs);
    click.connect_released(move |g, _, _, y| {
        let Some(q) = w.upgrade() else { return };
        if g.current_button() == gdk::BUTTON_SECONDARY {
            return;
        }
        if let Some(row) = q.list.row_at_y(y as i32)
            && row.is_selectable()
        {
            q.list.select_row(Some(&row));
            q.choose(q.new_window_click.take());
        }
    });
    list.add_controller(click);

    // The entry keeps the focus; these keys are the list's.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let w = Rc::downgrade(&qs);
    keys.connect_key_pressed(move |_, key, _, mods| {
        let Some(q) = w.upgrade() else {
            return glib::Propagation::Proceed;
        };
        q.key(key, mods)
    });
    dialog.add_controller(keys);

    let w = Rc::downgrade(&qs);
    dialog.connect_closed(move |_| {
        if let Some(q) = w.upgrade() {
            (q.init.on_closed)();
        }
    });

    qs.refresh();
    dialog.set_focus(Some(&search));
    dialog.present(Some(parent));
    // Only here is the window known to take the focus.
    glib::idle_add_local_once(move || {
        search.grab_focus();
    });
    qs
}

impl QuickSwitcher {
    /// Make the rows again for what is typed (and after the index changed).
    pub fn refresh(&self) {
        let text = self.search.text().to_string();
        let r = (self.init.lookup)(&text);
        *self.built_for.borrow_mut() = text;
        // A note stays chosen while it is listed; otherwise the first
        // result is (so the index arriving moves the choice off Create).
        let kept = self.selected().filter(|l| matches!(l, Line::Note(_)));
        let mut lines = Vec::new();
        self.list.remove_all();
        if r.waiting {
            self.list.append(&row_for(&Entry::Waiting));
            lines.push(Line::Waiting);
        }
        for h in r.hits {
            let row = row_for(&Entry::Item(Suggestion {
                label: h.label,
                positions: h.positions,
                detail: h.detail,
                insert: String::new(),
                alias: None,
            }));
            self.list.append(&row);
            lines.push(Line::Note(h.path));
        }
        if let Some(name) = r.create {
            self.list.append(&create_row(&name));
            lines.push(Line::Create(name));
        }
        // An empty list says so to a screen reader by having no rows; it
        // hides, so the footer meets the entry.
        self.scroller.set_visible(!lines.is_empty());
        let at = kept
            .and_then(|k| lines.iter().position(|l| *l == k))
            .or_else(|| lines.iter().position(|l| *l != Line::Waiting));
        *self.lines.borrow_mut() = lines;
        self.select(at);
    }

    fn selected(&self) -> Option<Line> {
        let i = self.list.selected_row()?.index();
        self.lines.borrow().get(usize::try_from(i).ok()?).cloned()
    }

    fn select(&self, at: Option<usize>) {
        let row = at.and_then(|i| self.list.row_at_index(i as i32));
        self.list.select_row(row.as_ref());
        // Focus stays in the entry, so a screen reader follows the choice
        // through the entry's active descendant (the combobox pattern).
        match &row {
            Some(r) => self
                .search
                .update_relation(&[gtk::accessible::Relation::ActiveDescendant(r.upcast_ref())]),
            None => self
                .search
                .reset_relation(gtk::AccessibleRelation::ActiveDescendant),
        }
        // Keep it in sight in a list that scrolls, without taking the
        // entry's focus. Laid out rows only: a fresh list starts at the top.
        if let Some(r) = row
            && let Some(b) = r.compute_bounds(&self.list)
        {
            let adj = self.scroller.vadjustment();
            let (top, bottom) = (f64::from(b.y()), f64::from(b.y() + b.height()));
            if top < adj.value() {
                adj.set_value(top);
            } else if bottom > adj.value() + adj.page_size() {
                adj.set_value(bottom - adj.page_size());
            }
        }
    }

    /// Up and Down move through the rows that can be chosen.
    fn step(&self, down: bool) {
        let lines = self.lines.borrow();
        let can: Vec<usize> = (0..lines.len())
            .filter(|&i| lines[i] != Line::Waiting)
            .collect();
        drop(lines);
        let at = self
            .list
            .selected_row()
            .and_then(|r| can.iter().position(|&i| i as i32 == r.index()));
        let next = match (at, down) {
            (None, _) => can.first(),
            (Some(i), true) => can.get(i + 1).or(can.get(i)),
            (Some(i), false) => can.get(i.saturating_sub(1)),
        };
        if let Some(&i) = next {
            self.select(Some(i));
        }
    }

    fn key(&self, key: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
        // Belt and braces with the zero search delay: never act on rows
        // made for other text.
        if *self.built_for.borrow() != self.search.text().as_str() {
            self.refresh();
        }
        match key {
            gdk::Key::Up | gdk::Key::KP_Up => self.step(false),
            gdk::Key::Down | gdk::Key::KP_Down => self.step(true),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter if ctrl => {
                // Ctrl+Enter makes the typed name, whatever is selected.
                let text = self.search.text();
                if let Some(name) = create_target(&text) {
                    self.finish(Choice::Create {
                        name: name.to_string(),
                        new_window: shift,
                    });
                }
            }
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => self.choose(shift),
            gdk::Key::Escape => {
                self.dialog.close();
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    /// Act on the selected row.
    fn choose(&self, new_window: bool) {
        let choice = match self.selected() {
            Some(Line::Note(path)) => Choice::Open { path, new_window },
            Some(Line::Create(name)) => Choice::Create { name, new_window },
            Some(Line::Waiting) | None => return,
        };
        self.finish(choice);
    }

    fn finish(&self, choice: Choice) {
        self.dialog.close();
        (self.init.on_choice)(choice);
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
}
