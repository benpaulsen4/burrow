//! Tags in the sidebar (NAV-01, NAV-06, boards A1 and C3).
//!
//! - **The Tags section** (A1) sits under the tree, in the tree's own list
//!   (`sidebar.rs` flattens the two), so it scrolls with the tree: a "Tags"
//!   heading, then one row per tag with its note count. This module makes
//!   the rows' widgets ([`tag_row`], [`bind_tag_row`]) and the heading
//!   ([`tags_heading`]); [`TagEntry`] is what a row shows.
//! - **The tag filter** (C3) replaces the tree: a back button, the tag as a
//!   pill and "N notes", then one row per note using the tag (its title, the
//!   line the tag is on, the pill). [`TagView`] is that page. The window
//!   asks `Vault::tagged` and hands the answer back (`TagMsg::Found`), or
//!   says the notes couldn't be read (`TagMsg::Unavailable`: the page shows
//!   search's "Search Unavailable").
//! - **Keys.** Enter opens the selected note, Shift+Enter (or Ctrl+click, or
//!   a middle click) in a new window. Esc anywhere on the page, and the back
//!   button, close the filter (`TagOut::Close`).

use crate::app::click::{OpenKind, open_kind};
use crate::app::search_view::{Open, key_mods};
use crate::app::window::pane::Goto;
use crate::i18n::{gettext, gettext_f, ngettext_f};
use burrow_core::markdown::Pos;
use burrow_core::tags::TagLine;
use burrow_core::title::of_path;
use relm4::adw::prelude::*;
use relm4::gtk::{gdk, gio, glib, pango};
use relm4::prelude::*;
use relm4::typed_view::list::{RelmListItem, TypedListView};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::{adw, gtk, view};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One row of the Tags section: a tag and how many notes carry it
/// (`Index::tags()`: `a/b` is its own row and counts under `a` too, §20).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagEntry {
    pub name: String,
    pub count: usize,
}

/// The Tags section's rows, from `Index::tags()` (already in name order).
pub fn entries(tags: Vec<(String, usize)>) -> Vec<TagEntry> {
    tags.into_iter()
        .map(|(name, count)| TagEntry { name, count })
        .collect()
}

fn count32(n: usize) -> u32 {
    n.min(u32::MAX as usize) as u32
}

/// What a tag row says to a screen reader: "Tag homelab, 3 notes".
pub fn spoken(entry: &TagEntry) -> String {
    ngettext_f(
        "Tag {name}, {n} note",
        "Tag {name}, {n} notes",
        count32(entry.count),
        &[("name", &entry.name), ("n", &entry.count.to_string())],
    )
}

/// C3's count: "5 notes".
pub fn count_text(n: usize) -> String {
    ngettext_f(
        "{n} note",
        "{n} notes",
        count32(n),
        &[("n", &n.to_string())],
    )
}

/// The Tags section's heading (A1): a dim caption over the rows.
pub fn tags_heading() -> gtk::Label {
    view! {
        label = gtk::Label {
            set_label: &gettext("Tags"),
            set_xalign: 0.0,
            add_css_class: "caption-heading",
            add_css_class: "dim-label",
            add_css_class: "tags-heading",
        }
    }
    label
}

/// A Tags section row's widget (A1): `#`, the name, and the count, dim and
/// at the end. `bind_tag_row` fills it.
pub fn tag_row() -> gtk::Box {
    view! {
        row = gtk::Box {
            set_spacing: 10,
            add_css_class: "tag-row",

            gtk::Label {
                set_label: "#",
                add_css_class: "tag-hash",
            },
            gtk::Label {
                set_xalign: 0.0,
                set_hexpand: true,
                set_ellipsize: pango::EllipsizeMode::End,
            },
            gtk::Label {
                set_xalign: 1.0,
                add_css_class: "dim-label",
                add_css_class: "numeric",
                add_css_class: "tag-count",
            },
        }
    }
    row
}

/// Show `entry` in a row made by `tag_row`.
pub fn bind_tag_row(row: &gtk::Box, entry: &TagEntry) {
    let name = row.first_child().and_then(|h| h.next_sibling());
    let count = name.as_ref().and_then(|n| n.next_sibling());
    if let Some(l) = name.and_downcast::<gtk::Label>() {
        l.set_label(&entry.name);
    }
    if let Some(l) = count.and_downcast::<gtk::Label>() {
        l.set_label(&entry.count.to_string());
    }
}

/// One note of the tag filter (C3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRow {
    pub path: PathBuf,
    pub title: String,
    /// The line of the note's first body use, as the filter shows it (no
    /// tag of the filter, markers dropped); empty for none (a front-matter
    /// tag, or a line that is only the tag), and the row has no snippet.
    pub snippet: String,
    /// Where the note opens: its first body use, else the top.
    pub to: Goto,
}

/// The filter's rows, one per note in the answer's (path) order. A note's
/// first body use gives its snippet and where it opens; a note with only a
/// front-matter use (or none placed) opens at the top, with no snippet.
pub fn rows(notes: &[(PathBuf, String, Vec<TagLine>)]) -> Vec<NoteRow> {
    notes
        .iter()
        .map(|(path, title, lines)| {
            let body = lines.iter().find(|l| !l.in_front_matter);
            let title = if title.is_empty() {
                of_path(path)
            } else {
                title.clone()
            };
            let snippet = body.map_or_else(String::new, |l| l.snippet.text.clone());
            let to = body.map_or(Goto::Top, |l| {
                Goto::Pos(Pos::new(l.line, l.range.start as i32))
            });
            NoteRow {
                path: path.clone(),
                title,
                snippet,
                to,
            }
        })
        .collect()
}

/// The row to select after the filter's notes changed: the same note's,
/// else the first.
pub fn keep_selection(rows: &[NoteRow], was: Option<&Path>) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    was.and_then(|p| rows.iter().position(|r| r.path == p))
        .or(Some(0))
}

/// What a row says to a screen reader: the title, then the line.
fn row_spoken(row: &NoteRow) -> String {
    if row.snippet.is_empty() {
        row.title.clone()
    } else {
        gettext_f(
            "{title}, {line}",
            &[("title", &row.title), ("line", &row.snippet)],
        )
    }
}

/// One row of the filter's list (the typed list's item): the note, and the
/// pill it shows ("#todo").
pub struct FilterRow(NoteRow, String);

pub struct FilterRowWidgets {
    item: glib::WeakRef<gtk::ListItem>,
    title: gtk::Label,
    snippet: gtk::Label,
    pill: gtk::Label,
}

impl RelmListItem for FilterRow {
    type Root = gtk::Box;
    type Widgets = FilterRowWidgets;

    fn setup(item: &gtk::ListItem) -> (gtk::Box, FilterRowWidgets) {
        // The row's own gesture opens it (below), as in the search's list.
        item.set_activatable(false);
        view! {
            root = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                add_css_class: "tag-note",

                #[name = "title"]
                gtk::Label {
                    set_xalign: 0.0,
                    set_ellipsize: pango::EllipsizeMode::End,
                    add_css_class: "heading",
                },
                #[name = "snippet"]
                gtk::Label {
                    set_xalign: 0.0,
                    set_wrap: true,
                    set_wrap_mode: pango::WrapMode::WordChar,
                    set_max_width_chars: 10,
                    add_css_class: "dim-label",
                    add_css_class: "tag-snippet",
                },
                #[name = "pill"]
                gtk::Label {
                    set_halign: gtk::Align::Start,
                    set_ellipsize: pango::EllipsizeMode::End,
                    add_css_class: "tag-pill",
                },
            }
        }
        // A plain click opens the note; Ctrl+click and a middle click open
        // it in a new window (WIN-01), claimed at the press so the list
        // doesn't toggle its selection.
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let weak = item.downgrade();
        click.connect_pressed(move |g, _, _, _| {
            let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
            if open_kind(g.current_button(), mods) != Some(OpenKind::NewWindow) {
                return;
            }
            g.set_state(gtk::EventSequenceState::Claimed);
            if let (Some(item), Some(w)) = (weak.upgrade(), g.widget()) {
                w.activate_action("tagfilter.open-new", Some(&item.position().to_variant()))
                    .ok();
            }
        });
        let weak = item.downgrade();
        click.connect_released(move |g, n_press, _, _| {
            let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
            if n_press != 1 || g.current_button() != gdk::BUTTON_PRIMARY || !mods.is_empty() {
                return;
            }
            if let (Some(item), Some(w)) = (weak.upgrade(), g.widget()) {
                w.activate_action("tagfilter.open", Some(&item.position().to_variant()))
                    .ok();
            }
        });
        root.add_controller(click);
        let widgets = FilterRowWidgets {
            item: item.downgrade(),
            title,
            snippet,
            pill,
        };
        (root, widgets)
    }

    fn bind(&mut self, w: &mut FilterRowWidgets, _: &mut gtk::Box) {
        let row = &self.0;
        w.title.set_label(&row.title);
        w.snippet.set_label(&row.snippet);
        w.snippet.set_visible(!row.snippet.is_empty());
        w.pill.set_label(&self.1);
        if let Some(item) = w.item.upgrade() {
            item.set_accessible_label(&row_spoken(row));
        }
    }
}

/// Which page of the filter shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// A new tag's answer hasn't come yet: nothing shows.
    Waiting,
    /// The index isn't built yet (VLT-07).
    Indexing,
    Notes,
    /// No note uses the tag (it went, or isn't saved yet).
    NoNotes,
    /// The vault's text couldn't be read.
    Unavailable,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Page::Waiting => "waiting",
            Page::Indexing => "indexing",
            Page::Notes => "notes",
            Page::NoNotes => "none",
            Page::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug)]
pub enum TagMsg {
    /// Show the filter for `tag` (as shown: no `#`). `focus`: the page
    /// takes keyboard focus, and its first row once the notes are in.
    Show { tag: String, focus: bool },
    /// The notes using `tag`.
    Found {
        tag: String,
        notes: Arc<[(PathBuf, String, Vec<TagLine>)]>,
    },
    /// The index isn't built yet; the answer follows.
    Indexing,
    /// The vault's text couldn't be read: the notes can't be told.
    Unavailable,
    /// Open row `pos` (a click), in a new window or not.
    OpenRow(u32, bool),
    /// Enter or Shift+Enter in the list: the selected row.
    OpenSelected(bool),
    /// The dark style changed (the pill's tint, §6.1 G21).
    Restyle,
}

#[derive(Debug)]
pub enum TagOut {
    Open(Open),
    /// Back, or Esc: close the filter.
    Close,
}

pub struct TagView {
    list: TypedListView<FilterRow, gtk::SingleSelection>,
    back: gtk::Button,
    /// The tag as shown (no `#`), and its pill's text.
    tag: String,
    pill: String,
    count: String,
    no_notes: String,
    rows: Vec<NoteRow>,
    page: Page,
    /// The list takes focus when the notes come in.
    want_focus: bool,
    dark: bool,
    style_id: Option<glib::SignalHandlerId>,
}

impl TagView {
    fn selected(&self) -> Option<u32> {
        let s = self.list.selection_model.selected();
        (s != gtk::INVALID_LIST_POSITION).then_some(s)
    }

    fn list_focused(&self) -> bool {
        (self.list.view.state_flags()).contains(gtk::StateFlags::FOCUS_WITHIN)
    }

    fn show_rows(&mut self, rows: Vec<NoteRow>, select: Option<usize>) {
        self.list.clear();
        let pill = self.pill.clone();
        self.list
            .extend_from_iter(rows.iter().cloned().map(|r| FilterRow(r, pill.clone())));
        self.rows = rows;
        let at = select.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
        self.list.selection_model.set_selected(at);
    }

    fn found(&mut self, tag: String, notes: &[(PathBuf, String, Vec<TagLine>)]) {
        if tag != self.tag {
            return;
        }
        let rows = rows(notes);
        self.count = count_text(rows.len());
        let again = self.page == Page::Notes;
        if again && rows == self.rows {
            return;
        }
        let was = if again {
            self.selected()
                .and_then(|i| self.rows.get(i as usize))
                .map(|r| r.path.clone())
        } else {
            None
        };
        let select = keep_selection(&rows, was.as_deref());
        self.page = if rows.is_empty() {
            Page::NoNotes
        } else {
            Page::Notes
        };
        let focus = self.list_focused() || std::mem::take(&mut self.want_focus);
        self.show_rows(rows, select);
        if let Some(i) = select {
            let flags = if focus {
                // `scroll_to`'s FOCUS moves focus within the list only: the
                // list takes it first.
                self.list.view.grab_focus();
                gtk::ListScrollFlags::FOCUS
            } else {
                gtk::ListScrollFlags::NONE
            };
            self.list.view.scroll_to(i as u32, flags, None);
        } else if focus {
            self.back.grab_focus();
        }
    }

    fn open(&self, pos: u32, new_window: bool, sender: &ComponentSender<Self>) {
        let Some(row) = self.rows.get(pos as usize) else {
            return;
        };
        sender
            .output(TagOut::Open(Open {
                path: row.path.clone(),
                to: row.to.clone(),
                new_window,
            }))
            .ok();
    }
}

#[relm4::component(pub)]
impl Component for TagView {
    type Init = ();
    type Input = TagMsg;
    type Output = TagOut;
    type CommandOutput = ();

    view! {
        #[root]
        gtk::Box {
            set_orientation: gtk::Orientation::Vertical,
            add_css_class: "tag-filter",
            #[watch]
            set_class_active: ("tag-filter-dark", model.dark),

            // Esc anywhere on the page closes the filter (NAV-06).
            add_controller = gtk::EventControllerKey {
                set_propagation_phase: gtk::PropagationPhase::Capture,
                connect_key_pressed[sender] => move |_, key, _, mods| {
                    let mods = key_mods(mods);
                    if key == gdk::Key::Escape && mods.is_empty() {
                        sender.output(TagOut::Close).ok();
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                },
            },

            // C3: back, the tag's pill, and the count at the end.
            gtk::Box {
                set_spacing: 6,
                add_css_class: "tag-filter-header",

                #[local_ref]
                back -> gtk::Button {
                    set_icon_name: "go-previous-symbolic",
                    set_tooltip_text: Some(&gettext("Back")),
                    update_property: &[gtk::accessible::Property::Label(&gettext("Back"))],
                    add_css_class: "flat",
                    set_valign: gtk::Align::Center,
                    connect_clicked[sender] => move |_| {
                        sender.output(TagOut::Close).ok();
                    },
                },
                gtk::Label {
                    #[watch]
                    set_label: &model.pill,
                    set_valign: gtk::Align::Center,
                    set_ellipsize: pango::EllipsizeMode::End,
                    add_css_class: "tag-pill",
                },
                gtk::Label {
                    #[watch]
                    set_label: &model.count,
                    #[watch]
                    set_visible: model.page == Page::Notes,
                    set_hexpand: true,
                    set_xalign: 1.0,
                    add_css_class: "dim-label",
                    add_css_class: "tag-filter-count",
                },
            },

            gtk::Stack {
                set_vexpand: true,
                set_hhomogeneous: false,
                set_vhomogeneous: false,

                add_named[Some(Page::Waiting.name())] = &gtk::Box {},

                // VLT-07: the index is still being built.
                add_named[Some(Page::Indexing.name())] = &gtk::Box {
                    set_spacing: 10,
                    set_valign: gtk::Align::Start,
                    add_css_class: "search-indexing",

                    adw::Spinner {},
                    gtk::Label {
                        set_xalign: 0.0,
                        set_label: &gettext("Indexing the vault…"),
                        add_css_class: "dim-label",
                    },
                },

                add_named[Some(Page::Notes.name())] = &gtk::ScrolledWindow {
                    set_vexpand: true,
                    set_hscrollbar_policy: gtk::PolicyType::Never,

                    #[local_ref]
                    list_view -> gtk::ListView {
                        add_css_class: "navigation-sidebar",
                        add_css_class: "tag-notes",
                        #[watch]
                        update_property: &[gtk::accessible::Property::Label(&gettext_f(
                            "Notes tagged {tag}",
                            &[("tag", &model.pill)],
                        ))],
                        // Enter and Shift+Enter open the selected note (the
                        // rows open through their own gesture).
                        add_controller = gtk::EventControllerKey {
                            set_propagation_phase: gtk::PropagationPhase::Capture,
                            connect_key_pressed[sender] => move |_, key, _, mods| {
                                let mods = key_mods(mods);
                                let enter = matches!(
                                    key,
                                    gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                                );
                                if enter && (mods.is_empty() || mods == gdk::ModifierType::SHIFT_MASK) {
                                    sender.input_sender().send(TagMsg::OpenSelected(!mods.is_empty())).ok();
                                    return glib::Propagation::Stop;
                                }
                                glib::Propagation::Proceed
                            },
                        },
                    },
                },

                // The tag isn't on any note (any more, or not saved yet).
                add_named[Some(Page::NoNotes.name())] = &adw::StatusPage {
                    set_icon_name: Some("burrow-prop-tags-symbolic"),
                    set_title: &gettext("No Notes"),
                    #[watch]
                    set_description: Some(&model.no_notes),
                    add_css_class: "compact",
                    set_valign: gtk::Align::Start,
                },

                // The notes couldn't be read (as search's page).
                add_named[Some(Page::Unavailable.name())] = &adw::StatusPage {
                    set_icon_name: Some("dialog-warning-symbolic"),
                    set_title: &gettext("Search Unavailable"),
                    set_description: Some(&gettext("Burrow couldn’t read the notes for search.")),
                    add_css_class: "compact",
                    set_valign: gtk::Align::Start,
                },

                #[watch]
                set_visible_child_name: model.page.name(),
            },
        }
    }

    fn init(_: (), root: Self::Root, sender: ComponentSender<Self>) -> ComponentParts<Self> {
        let list = TypedListView::<FilterRow, gtk::SingleSelection>::new();
        list.selection_model.set_autoselect(false);
        list.selection_model.set_can_unselect(true);
        let list_view = list.view.clone();
        let back = gtk::Button::new();
        let sm = adw::StyleManager::default();
        let mut model = TagView {
            list,
            back: back.clone(),
            tag: String::new(),
            pill: String::new(),
            count: String::new(),
            no_notes: String::new(),
            rows: Vec::new(),
            page: Page::Waiting,
            want_focus: false,
            dark: sm.is_dark(),
            style_id: None,
        };
        // The rows' clicks (`FilterRow::setup`) come back through these.
        let actions = gio::SimpleActionGroup::new();
        for (name, new_window) in [("open", false), ("open-new", true)] {
            let act = gio::SimpleAction::new(name, Some(glib::VariantTy::UINT32));
            let s = sender.input_sender().clone();
            act.connect_activate(move |_, p| {
                if let Some(pos) = p.and_then(|p| p.get::<u32>()) {
                    s.send(TagMsg::OpenRow(pos, new_window)).ok();
                }
            });
            actions.add_action(&act);
        }
        root.insert_action_group("tagfilter", Some(&actions));
        let s = sender.input_sender().clone();
        model.style_id = Some(sm.connect_dark_notify(move |_| {
            s.send(TagMsg::Restyle).ok();
        }));
        let widgets = view_output!();
        ComponentParts { model, widgets }
    }

    fn shutdown(&mut self, _: &mut Self::Widgets, _: relm4::Sender<Self::Output>) {
        if let Some(id) = self.style_id.take() {
            adw::StyleManager::default().disconnect(id);
        }
    }

    fn update(&mut self, msg: TagMsg, sender: ComponentSender<Self>, _: &Self::Root) {
        match msg {
            TagMsg::Show { tag, focus } => {
                let same = tag == self.tag && self.page == Page::Notes;
                self.pill = format!("#{tag}");
                self.no_notes = gettext_f("No notes are tagged “{tag}”.", &[("tag", &self.pill)]);
                if !same {
                    self.tag = tag;
                    self.count.clear();
                    self.show_rows(Vec::new(), None);
                    // "Indexing" only when the window says so: the worker
                    // may just be busy with something else.
                    self.page = Page::Waiting;
                }
                self.want_focus = focus;
                if focus {
                    if same && let Some(i) = self.selected() {
                        self.list.view.grab_focus();
                        self.list
                            .view
                            .scroll_to(i, gtk::ListScrollFlags::FOCUS, None);
                        self.want_focus = false;
                    } else {
                        self.back.grab_focus();
                    }
                }
            }
            TagMsg::Found { tag, notes } => self.found(tag, &notes),
            TagMsg::Indexing => {
                // A re-run while notes show keeps them until the answer.
                if self.page != Page::Notes {
                    self.page = Page::Indexing;
                }
            }
            TagMsg::Unavailable => {
                let focus = self.list_focused() || std::mem::take(&mut self.want_focus);
                self.count.clear();
                self.show_rows(Vec::new(), None);
                self.page = Page::Unavailable;
                if focus {
                    self.back.grab_focus();
                }
            }
            TagMsg::OpenRow(pos, new_window) => self.open(pos, new_window, &sender),
            TagMsg::OpenSelected(new_window) => {
                if let Some(pos) = self.selected() {
                    self.open(pos, new_window, &sender);
                }
            }
            TagMsg::Restyle => self.dark = adw::StyleManager::default().is_dark(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use burrow_core::snippet::Snippet;

    fn line(line: i32, start: usize, snippet: &str, front: bool) -> TagLine {
        TagLine {
            line,
            range: start..start + 5,
            snippet: Snippet {
                text: snippet.to_string(),
                marks: Vec::new(),
            },
            in_front_matter: front,
        }
    }

    #[test]
    fn the_tags_section_lists_the_index_tags_with_their_counts() {
        let e = entries(vec![("homelab".into(), 3), ("todo".into(), 1)]);
        assert_eq!(
            e,
            [
                TagEntry {
                    name: "homelab".into(),
                    count: 3
                },
                TagEntry {
                    name: "todo".into(),
                    count: 1
                },
            ]
        );
        assert_eq!(spoken(&e[0]), "Tag homelab, 3 notes");
        assert_eq!(spoken(&e[1]), "Tag todo, 1 note");
    }

    #[test]
    fn the_count_has_its_plural() {
        assert_eq!(count_text(1), "1 note");
        assert_eq!(count_text(5), "5 notes");
        assert_eq!(count_text(0), "0 notes");
    }

    #[test]
    fn a_note_shows_its_first_body_use_and_opens_there() {
        let notes = vec![
            (
                PathBuf::from("Homelab/Home server.md"),
                "Home server setup".to_string(),
                vec![
                    line(2, 0, "", true),
                    line(9, 26, "Configure restic backups", false),
                    line(12, 0, "Later", false),
                ],
            ),
            (
                PathBuf::from("Gift ideas.md"),
                String::new(),
                vec![line(1, 3, "", true)],
            ),
            (PathBuf::from("Bare.md"), "Bare".to_string(), Vec::new()),
            (
                PathBuf::from("Only.md"),
                "Only".to_string(),
                vec![line(4, 0, "", false)],
            ),
        ];
        let r = rows(&notes);
        assert_eq!(r[0].title, "Home server setup");
        // The body use, not the front matter's, as the core shows it.
        assert_eq!(r[0].snippet, "Configure restic backups");
        assert_eq!(r[0].to, Goto::Pos(Pos::new(9, 26)));
        // Front matter only: no snippet, the top; an empty title is the
        // file's name.
        assert_eq!(r[1].title, "Gift ideas");
        assert_eq!(r[1].snippet, "");
        assert_eq!(r[1].to, Goto::Top);
        // No use placed: the top.
        assert_eq!(r[2].to, Goto::Top);
        // A line that is only the tag: no snippet, but it opens there.
        assert_eq!(r[3].snippet, "");
        assert_eq!(r[3].to, Goto::Pos(Pos::new(4, 0)));
        assert_eq!(
            row_spoken(&r[0]),
            "Home server setup, Configure restic backups"
        );
        assert_eq!(row_spoken(&r[1]), "Gift ideas");
    }

    #[test]
    fn a_new_answer_keeps_the_selected_note() {
        let row = |p: &str| NoteRow {
            path: PathBuf::from(p),
            title: p.into(),
            snippet: String::new(),
            to: Goto::Top,
        };
        let r = vec![row("A.md"), row("B.md"), row("C.md")];
        assert_eq!(keep_selection(&r, Some(Path::new("B.md"))), Some(1));
        assert_eq!(keep_selection(&r, Some(Path::new("Gone.md"))), Some(0));
        assert_eq!(keep_selection(&r, None), Some(0));
        assert_eq!(keep_selection(&[], None), None);
    }
}
