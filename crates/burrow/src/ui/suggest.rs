//! Suggestion rows: the entries of a link, switcher or property
//! suggestion list, and the row and match highlight each one shows
//! (ED-16, board B3).

use crate::editor::palette;
use crate::i18n::{gettext, gettext_f};
use burrow_core::fuzzy::highlight_ranges;
use burrow_core::links::complete::Suggestion;
use relm4::adw;
// `view!` by its own name: xgettext skips a macro called by its path
// (`relm4::view!`), and the strings in it would miss the catalog (§15).
use relm4::gtk::{self, pango, prelude::*};
use relm4::view;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// The index isn't ready (VLT-07).
    Waiting,
    Item(Suggestion),
    Create(String),
}

impl Entry {
    /// What a screen reader says for the row.
    pub(crate) fn spoken(&self) -> String {
        match self {
            Entry::Waiting => gettext("Indexing the vault…"),
            Entry::Item(s) if s.detail.is_empty() => s.label.clone(),
            Entry::Item(s) => format!("{}, {}", s.label, s.detail),
            Entry::Create(t) => create_label(t),
        }
    }
}

fn create_label(title: &str) -> String {
    gettext_f("Create note “{title}”", &[("title", title)])
}

/// A result row: the label with its matched characters in the accent colour
/// and bold, and the dim second line.
pub(crate) fn row_for(entry: &Entry) -> gtk::ListBoxRow {
    let row = match entry {
        Entry::Item(s) => {
            view! {
                row = gtk::ListBoxRow {
                    #[wrap(Some)]
                    set_child = &gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 2,

                        gtk::Label {
                            set_xalign: 0.0,
                            set_ellipsize: pango::EllipsizeMode::End,
                            set_label: &s.label,
                            set_attributes: Some(&highlight(&s.label, &s.positions)),
                        },
                        gtk::Label {
                            set_xalign: 0.0,
                            set_ellipsize: pango::EllipsizeMode::End,
                            set_label: &s.detail,
                            set_visible: !s.detail.is_empty(),
                            add_css_class: "caption",
                            add_css_class: "dim-label",
                        },
                    },
                }
            }
            row
        }
        Entry::Create(title) => {
            view! {
                row = gtk::ListBoxRow {
                    set_widget_name: "create",

                    #[wrap(Some)]
                    set_child = &gtk::Box {
                        set_spacing: 10,

                        gtk::Image {
                            set_icon_name: Some("list-add-symbolic"),
                        },
                        gtk::Label {
                            set_xalign: 0.0,
                            set_ellipsize: pango::EllipsizeMode::End,
                            set_label: &create_label(title),
                        },
                    },
                }
            }
            row
        }
        Entry::Waiting => {
            view! {
                row = gtk::ListBoxRow {
                    set_activatable: false,
                    set_selectable: false,

                    #[wrap(Some)]
                    set_child = &gtk::Box {
                        set_spacing: 10,

                        adw::Spinner {},
                        gtk::Label {
                            set_xalign: 0.0,
                            set_label: &gettext("Indexing the vault…"),
                            add_css_class: "dim-label",
                        },
                    },
                }
            }
            row
        }
    };
    row.set_focusable(false);
    row.update_property(&[gtk::accessible::Property::Label(&entry.spoken())]);
    row
}

/// Bold accent-coloured Pango attributes over the characters at `positions`
/// (and the combining marks after them).
pub(crate) fn highlight(text: &str, positions: &[usize]) -> pango::AttrList {
    let list = pango::AttrList::new();
    let accent = palette::current().accent_text;
    let to16 = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    for (start, end) in highlight_ranges(text, positions) {
        let (start, end) = (start as u32, end as u32);
        let mut colour = pango::AttrColor::new_foreground(
            to16(accent.red()),
            to16(accent.green()),
            to16(accent.blue()),
        );
        colour.set_start_index(start);
        colour.set_end_index(end);
        let mut weight = pango::AttrInt::new_weight(pango::Weight::Bold);
        weight.set_start_index(start);
        weight.set_end_index(end);
        list.insert(colour);
        list.insert(weight);
    }
    list
}
