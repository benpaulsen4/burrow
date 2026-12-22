//! Move To… (NAV-02, NOTE-06): an `AdwDialog` with a filter entry over a flat
//! list of every folder by path. "Vault root" comes first
//! and the item's current folder is dimmed. A folder can't go into itself or
//! below itself, so those aren't listed.
//!
//! A Relm4 component: the window holds its `Controller` while it is open and
//! does what it says (`Output`: `Chosen(folder)`, `Closed`).

use crate::i18n::{gettext, gettext_f};
use crate::ui::keys;
use relm4::adw::prelude::*;
use relm4::gtk::glib;
use relm4::prelude::*;
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::{adw, gtk, view};
use std::path::{Path, PathBuf};

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The folder, vault-relative; empty for the vault root.
    pub folder: PathBuf,
    /// The item is in it already: shown dimmed, can't be chosen.
    pub current: bool,
}

/// The folders `from` (a note or a folder) can go to: the root first, then
/// `folders` in the order given (tree order), without `from` itself and what
/// is under it.
pub fn targets(folders: &[PathBuf], from: &Path) -> Vec<Target> {
    let here = from.parent().unwrap_or(Path::new(""));
    std::iter::once(PathBuf::new())
        .chain(
            folders
                .iter()
                .filter(|f| !f.starts_with(from) && !f.as_os_str().is_empty())
                .cloned(),
        )
        .map(|folder| Target {
            current: folder == here,
            folder,
        })
        .collect()
}

/// What a folder shows as: its path, or "Vault root".
fn label_of(folder: &Path) -> String {
    if folder.as_os_str().is_empty() {
        gettext("Vault root")
    } else {
        folder.to_string_lossy().into_owned()
    }
}

/// Whether `label` is what the filter text `query` asks for: every word of
/// it, in any case, appears.
pub fn matches(query: &str, label: &str) -> bool {
    let label = label.to_lowercase();
    query
        .split_whitespace()
        .all(|w| label.contains(&w.to_lowercase()))
}

/// What the dialog needs.
pub struct Init {
    /// The item's name, for the title.
    pub name: String,
    /// The item's path.
    pub from: PathBuf,
    /// Every folder of the vault.
    pub folders: Vec<PathBuf>,
    /// Whether the item's name is taken in this folder already.
    pub taken: Box<dyn Fn(&Path) -> bool>,
}

/// What the dialog tells the window.
#[derive(Debug)]
pub enum Output {
    /// The folder chosen (empty for the root); the dialog is closing.
    Chosen(PathBuf),
    /// The dialog closed, chosen or not.
    Closed,
}

#[derive(Debug)]
pub enum Msg {
    /// The filter text changed.
    Filter(String),
    /// The choice changed: what it allows is shown.
    Selected,
    /// Down or Up in the filter.
    Step {
        down: bool,
    },
    /// Move, Enter in the filter, a double click on a line.
    Confirm,
    Cancel,
    Closed,
}

struct Line {
    row: gtk::ListBoxRow,
    target: Target,
    label: String,
}

pub struct MoveDialog {
    /// The list is dynamic: a row per folder.
    lines: Vec<Line>,
    taken: Box<dyn Fn(&Path) -> bool>,
}

impl MoveDialog {
    /// Open the dialog over `parent`; `to_msg` turns what it says into the
    /// window's message.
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

    /// The lines that can be chosen and show, in order.
    fn shown(&self) -> Vec<&Line> {
        self.lines
            .iter()
            .filter(|l| l.row.is_visible() && !l.target.current)
            .collect()
    }

    /// The first line that can be chosen and shows.
    fn select_first(&self, list: &gtk::ListBox) {
        list.select_row(self.shown().first().map(|l| &l.row));
    }

    /// The folder the choice is on.
    fn chosen(&self, list: &gtk::ListBox) -> Option<&Target> {
        let row = list.selected_row()?;
        self.lines.iter().find(|l| l.row == row).map(|l| &l.target)
    }
}

/// A folder's row: its icon and path, dimmed (and said to be the current
/// folder) when the item is in it already.
fn folder_row(target: &Target, label: &str) -> gtk::ListBoxRow {
    view! {
        row = gtk::ListBoxRow {
            set_selectable: !target.current,
            set_activatable: !target.current,
            // The row, not its label, takes the focus (ED-23).
            update_property: &[gtk::accessible::Property::Label(label)],
            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 8,
                set_margin_top: 6,
                set_margin_bottom: 6,

                gtk::Image { set_icon_name: Some("folder-symbolic") },
                gtk::Label {
                    set_label: label,
                    set_xalign: 0.0,
                    set_hexpand: true,
                    set_ellipsize: gtk::pango::EllipsizeMode::Middle,
                },
            },
        }
    }
    if target.current {
        row.add_css_class("dim-label");
        // Dimmed is not enough for everyone: say why it can't be chosen.
        let note = gettext("Current folder");
        row.set_tooltip_text(Some(&note));
        row.update_property(&[gtk::accessible::Property::Description(&note)]);
    }
    row
}

#[relm4::component(pub)]
impl Component for MoveDialog {
    type Init = Init;
    type Input = Msg;
    type Output = Output;
    type CommandOutput = ();

    view! {
        adw::Dialog {
            set_title: &title,
            set_content_width: 380,
            set_content_height: 480,
            // As `row-selected` below: nobody may be left to tell.
            connect_closed[sender] => move |_| {
                sender.input_sender().send(Msg::Closed).ok();
            },

            #[wrap(Some)]
            set_child = &adw::ToolbarView {
                add_top_bar = &adw::HeaderBar {
                    set_show_start_title_buttons: false,
                    set_show_end_title_buttons: false,

                    pack_start = &gtk::Button {
                        set_label: &gettext("Cancel"),
                        connect_clicked => Msg::Cancel,
                    },
                    #[name = "move_button"]
                    pack_end = &gtk::Button {
                        set_label: &gettext("Move"),
                        add_css_class: "suggested-action",
                        set_sensitive: false,
                        connect_clicked => Msg::Confirm,
                    },
                },
                add_top_bar = &gtk::Box {
                    set_margin_start: 12,
                    set_margin_end: 12,
                    set_margin_top: 6,
                    set_margin_bottom: 6,

                    #[name = "search"]
                    gtk::SearchEntry {
                        set_hexpand: true,
                        set_placeholder_text: Some(&gettext("Filter folders")),
                        // A placeholder isn't a name (ED-23).
                        update_property: &[gtk::accessible::Property::Label(&gettext("Filter folders"))],
                        connect_search_changed[sender] => move |s| {
                            sender.input(Msg::Filter(s.text().to_string()));
                        },
                        // Down and Up move through what shows, while the
                        // entry keeps focus.
                        connect_next_match => Msg::Step { down: true },
                        connect_previous_match => Msg::Step { down: false },
                        connect_activate => Msg::Confirm,
                    },
                },

                #[wrap(Some)]
                set_content = &gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,

                    gtk::ScrolledWindow {
                        set_vexpand: true,
                        set_hscrollbar_policy: gtk::PolicyType::Never,

                        #[name = "list"]
                        gtk::ListBox {
                            add_css_class: "navigation-sidebar",
                            set_selection_mode: gtk::SelectionMode::Single,
                            set_activate_on_single_click: false,
                            // The list loses its choice as the dialog is torn
                            // down, after the window dropped the controller:
                            // nobody is left to tell then.
                            connect_row_selected[sender] => move |_, _| {
                                sender.input_sender().send(Msg::Selected).ok();
                            },
                            connect_row_activated[sender] => move |_, _| sender.input(Msg::Confirm),
                        },
                    },
                    #[name = "taken_label"]
                    gtk::Label {
                        add_css_class: "error",
                        set_xalign: 0.0,
                        set_wrap: true,
                        set_margin_start: 12,
                        set_margin_end: 12,
                        set_margin_top: 6,
                        set_margin_bottom: 6,
                        set_visible: false,
                    },
                },
            },
        }
    }

    fn init(init: Init, root: Self::Root, sender: ComponentSender<Self>) -> ComponentParts<Self> {
        let title = gettext_f("Move “{name}”", &[("name", &init.name)]);
        let widgets = view_output!();
        let lines = targets(&init.folders, &init.from)
            .into_iter()
            .map(|target| {
                let label = label_of(&target.folder);
                let row = folder_row(&target, &label);
                widgets.list.append(&row);
                Line { row, target, label }
            })
            .collect();
        let model = MoveDialog {
            lines,
            taken: init.taken,
        };
        model.select_first(&widgets.list);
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
        match msg {
            Msg::Filter(q) => {
                for l in &self.lines {
                    l.row.set_visible(matches(&q, &l.label));
                }
                // Keep the choice while it still shows.
                if !widgets.list.selected_row().is_some_and(|r| r.is_visible()) {
                    self.select_first(&widgets.list);
                }
            }
            // What the selection allows: Move works unless the name is
            // taken there.
            Msg::Selected => {
                let chosen = self.chosen(&widgets.list).map(|t| t.folder.as_path());
                let taken = chosen.is_some_and(|f| (self.taken)(f));
                widgets
                    .move_button
                    .set_sensitive(chosen.is_some() && !taken);
                widgets.taken_label.set_visible(taken);
                if let Some(f) = chosen.filter(|_| taken) {
                    widgets.taken_label.set_label(&gettext_f(
                        "“{folder}” already has an item with this name",
                        &[("folder", &label_of(f))],
                    ));
                }
            }
            Msg::Step { down } => {
                let shown = self.shown();
                let at = widgets
                    .list
                    .selected_row()
                    .and_then(|r| shown.iter().position(|l| l.row == r));
                if let Some(i) = keys::step(at, if down { 1 } else { -1 }, shown.len()) {
                    widgets.list.select_row(Some(&shown[i].row));
                }
            }
            Msg::Confirm => {
                // Not the button's sensitivity: `Selected` updates it a
                // message after the choice changes.
                let Some(folder) = self.chosen(&widgets.list).map(|t| t.folder.clone()) else {
                    return;
                };
                if (self.taken)(&folder) {
                    return;
                }
                root.close();
                sender.output(Output::Chosen(folder)).ok();
            }
            Msg::Cancel => {
                root.close();
            }
            Msg::Closed => {
                sender.output(Output::Closed).ok();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(p: &[&str]) -> Vec<PathBuf> {
        p.iter().map(PathBuf::from).collect()
    }

    fn listed(t: &[Target]) -> Vec<(String, bool)> {
        t.iter()
            .map(|t| (t.folder.to_string_lossy().into_owned(), t.current))
            .collect()
    }

    #[test]
    fn the_root_comes_first_and_the_current_folder_is_marked() {
        let folders = paths(&["Homelab", "Journal", "Journal/2026"]);
        let t = targets(&folders, Path::new("Journal/Day 1.md"));
        assert_eq!(
            listed(&t),
            [
                ("".into(), false),
                ("Homelab".into(), false),
                ("Journal".into(), true),
                ("Journal/2026".into(), false),
            ]
        );
        // A note in the root: the root is its folder.
        let t = targets(&folders, Path::new("a.md"));
        assert_eq!(listed(&t)[0], ("".into(), true));
    }

    #[test]
    fn a_folder_can_not_go_into_itself_or_below() {
        let folders = paths(&["Journal", "Journal/2026", "Journal2", "Homelab"]);
        let t = targets(&folders, Path::new("Journal"));
        // "Journal2" is not under "Journal", so it stays.
        assert_eq!(
            listed(&t),
            [
                ("".into(), true),
                ("Journal2".into(), false),
                ("Homelab".into(), false)
            ]
        );
    }

    #[test]
    fn the_filter_wants_every_word_in_any_case() {
        assert!(matches("", "Journal/2026"));
        assert!(matches("jour 26", "Journal/2026"));
        assert!(matches("  JOURNAL ", "Journal/2026"));
        assert!(!matches("jour lab", "Journal/2026"));
        assert!(matches("root", "Vault root"));
    }
}
