//! The sidebar's events and, until Task 8's tree replaces it, a flat list of
//! the vault's notes so the window has something to click (NAV-01).

use crate::i18n::gettext;
use relm4::gtk;
use relm4::gtk::prelude::*;
use std::path::{Path, PathBuf};

/// What the sidebar asks its window to do. Task 8's tree sends the rest.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarEvent {
    Open(PathBuf),
    OpenInNewWindow(PathBuf),
    Rename(PathBuf),
    ExpandedChanged,
}

/// Stand-in sidebar: one row per note, by name. Task 8 replaces it with the
/// tree.
pub struct StubSidebar {
    scroller: gtk::ScrolledWindow,
    list: gtk::ListBox,
}

impl StubSidebar {
    pub fn new(notes: &[PathBuf], on_event: impl Fn(SidebarEvent) + 'static) -> Self {
        let list = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .build();
        for rel in notes {
            let name = rel
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let label = gtk::Label::builder()
                .label(name)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let row = gtk::ListBoxRow::builder().child(&label).build();
            // The row remembers its note in its widget name.
            row.set_widget_name(&rel.to_string_lossy());
            list.append(&row);
        }
        list.connect_row_activated(move |_, row| {
            on_event(SidebarEvent::Open(PathBuf::from(
                row.widget_name().as_str(),
            )));
        });
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        if notes.is_empty() {
            // E5's sidebar.
            page.append(
                &gtk::Label::builder()
                    .label(gettext("No notes yet"))
                    .css_classes(["dim-label"])
                    .margin_top(24)
                    .build(),
            );
        }
        page.append(&list);
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&page)
            .build();
        StubSidebar { scroller, list }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.scroller.upcast_ref()
    }

    /// Highlight `note`'s row, or none.
    pub fn select(&self, note: Option<&Path>) {
        let mut child = self.list.first_child();
        while let Some(row) = child {
            if let Some(row) = row.downcast_ref::<gtk::ListBoxRow>()
                && note.is_some_and(|n| row.widget_name().as_str() == n.to_string_lossy())
            {
                self.list.select_row(Some(row));
                return;
            }
            child = row.next_sibling();
        }
        self.list.unselect_all();
    }
}
