//! Move To… (NAV-02, NOTE-06): an `AdwDialog` with a filter entry over a flat
//! list of every folder by path (Ben, 2026-11-15). "Vault root" comes first
//! and the item's current folder is dimmed. A folder can't go into itself or
//! below itself, so those aren't listed.

use crate::i18n::{gettext, gettext_f};
use relm4::adw::prelude::*;
use relm4::gtk::glib;
use relm4::{adw, gtk, view};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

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

/// The line a target shows: its path, or "Vault root".
fn label_of(t: &Target) -> String {
    if t.folder.as_os_str().is_empty() {
        gettext("Vault root")
    } else {
        t.folder.to_string_lossy().into_owned()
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
    /// The folder chosen (empty for the root).
    pub on_move: Box<dyn Fn(PathBuf)>,
}

struct Line {
    row: gtk::ListBoxRow,
    target: Target,
    label: String,
}

/// Open the dialog over `parent`.
pub fn present(parent: &impl IsA<gtk::Widget>, init: Init) {
    let title = gettext_f("Move “{name}”", &[("name", &init.name)]);
    view! {
        dialog = adw::Dialog {
            set_title: &title,
            set_content_width: 380,
            set_content_height: 480,

            #[wrap(Some)]
            set_child = &adw::ToolbarView {
                add_top_bar = &adw::HeaderBar {
                    set_show_start_title_buttons: false,
                    set_show_end_title_buttons: false,

                    #[name = "cancel"]
                    pack_start = &gtk::Button {
                        set_label: &gettext("Cancel"),
                    },
                    #[name = "move_button"]
                    pack_end = &gtk::Button {
                        set_label: &gettext("Move"),
                        add_css_class: "suggested-action",
                        set_sensitive: false,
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

    // The list is dynamic: a row per folder.
    let lines: Rc<Vec<Line>> = Rc::new(
        targets(&init.folders, &init.from)
            .into_iter()
            .map(|target| {
                let label = label_of(&target);
                view! {
                    row = gtk::ListBoxRow {
                        set_selectable: !target.current,
                        set_activatable: !target.current,
                        // The row, not its label, takes the focus (ED-23).
                        update_property: &[gtk::accessible::Property::Label(&label)],
                        #[wrap(Some)]
                        set_child = &gtk::Box {
                            set_spacing: 8,
                            set_margin_top: 6,
                            set_margin_bottom: 6,

                            gtk::Image { set_icon_name: Some("folder-symbolic") },
                            gtk::Label {
                                set_label: &label,
                                set_xalign: 0.0,
                                set_hexpand: true,
                                set_ellipsize: gtk::pango::EllipsizeMode::Middle,
                            },
                        },
                    }
                }
                if target.current {
                    row.add_css_class("dim-label");
                    // Dimmed is not enough for everyone: say why it can't be
                    // chosen.
                    let note = gettext("Current folder");
                    row.set_tooltip_text(Some(&note));
                    row.update_property(&[gtk::accessible::Property::Description(&note)]);
                }
                list.append(&row);
                Line { row, target, label }
            })
            .collect(),
    );

    let init = Rc::new(init);
    let current: Rc<RefCell<Option<PathBuf>>> = Rc::default();

    // What the selection allows: Move works unless the name is taken there.
    let refresh = {
        let (move_button, taken_label, init) =
            (move_button.clone(), taken_label.clone(), init.clone());
        let current = current.clone();
        move || {
            let chosen = current.borrow().clone();
            let taken = chosen.as_deref().is_some_and(|f| (init.taken)(f));
            move_button.set_sensitive(chosen.is_some() && !taken);
            taken_label.set_visible(taken);
            if taken {
                let folder = chosen.map(|f| {
                    if f.as_os_str().is_empty() {
                        gettext("Vault root")
                    } else {
                        f.to_string_lossy().into_owned()
                    }
                });
                taken_label.set_label(&gettext_f(
                    "“{folder}” already has an item with this name",
                    &[("folder", &folder.unwrap_or_default())],
                ));
            }
        }
    };
    let refresh = Rc::new(refresh);
    {
        let (lines, current, refresh) = (lines.clone(), current.clone(), refresh.clone());
        list.connect_row_selected(move |_, row| {
            *current.borrow_mut() = row.and_then(|r| {
                lines
                    .iter()
                    .find(|l| l.row == *r)
                    .map(|l| l.target.folder.clone())
            });
            refresh();
        });
    }

    // The first line that can be chosen and shows.
    let select_first = {
        let (lines, list) = (lines.clone(), list.clone());
        move || {
            let first = lines
                .iter()
                .find(|l| l.row.is_visible() && !l.target.current)
                .map(|l| l.row.clone());
            list.select_row(first.as_ref());
        }
    };
    let select_first = Rc::new(select_first);
    {
        let (lines, list, first) = (lines.clone(), list.clone(), select_first.clone());
        search.connect_search_changed(move |s| {
            let q = s.text();
            for l in lines.iter() {
                l.row.set_visible(matches(&q, &l.label));
            }
            // Keep the choice while it still shows.
            if !list.selected_row().is_some_and(|r| r.is_visible()) {
                first();
            }
        });
    }
    // Down and Up move through what shows, while the entry keeps focus.
    let step = {
        let (lines, list) = (lines.clone(), list.clone());
        Rc::new(move |down: bool| {
            let shown: Vec<&Line> = lines
                .iter()
                .filter(|l| l.row.is_visible() && !l.target.current)
                .collect();
            let at = list
                .selected_row()
                .and_then(|r| shown.iter().position(|l| l.row == r));
            let next = match (at, down) {
                (None, _) => shown.first(),
                (Some(i), true) => shown.get(i + 1).or(shown.get(i)),
                (Some(i), false) => shown.get(i.saturating_sub(1)),
            };
            if let Some(l) = next {
                list.select_row(Some(&l.row));
            }
        })
    };
    let s = step.clone();
    search.connect_next_match(move |_| s(true));
    search.connect_previous_match(move |_| step(false));

    // Move, Enter in the filter, a double click on a line.
    let confirm = {
        let (dialog, current, init, move_button) = (
            dialog.downgrade(),
            current.clone(),
            init.clone(),
            move_button.clone(),
        );
        Rc::new(move || {
            if !move_button.is_sensitive() {
                return;
            }
            let Some(folder) = current.borrow().clone() else {
                return;
            };
            if let Some(d) = dialog.upgrade() {
                d.close();
            }
            (init.on_move)(folder);
        })
    };
    let c = confirm.clone();
    move_button.connect_clicked(move |_| c());
    let c = confirm.clone();
    search.connect_activate(move |_| c());
    let c = confirm.clone();
    list.connect_row_activated(move |_, _| c());
    let d = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });

    select_first();
    dialog.set_focus(Some(&search));
    dialog.present(Some(parent));
    // Only here is the window known to take the focus.
    glib::idle_add_local_once(move || {
        search.grab_focus();
    });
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
