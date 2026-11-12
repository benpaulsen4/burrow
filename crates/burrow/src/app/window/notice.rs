//! The banner above a note when its file changed or went on disk (VLT-08,
//! board E1): an error-tinted bar with the message and two buttons. An
//! `AdwBanner` has room for one button, so this is a revealer of its own,
//! drawn with the same tint (`style.css`).

use crate::i18n::gettext;
use relm4::gtk::{self, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

/// What the banner's buttons ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAction {
    /// Write the buffer over the file (both banners).
    KeepMine,
    /// Replace the buffer with the file (changed banner).
    Reload,
    /// Give up the note (deleted banner).
    CloseNote,
}

/// Which banner is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// The file changed while there were unsaved edits (E1).
    Changed,
    /// The file is gone.
    Deleted,
}

pub struct DiskNotice {
    revealer: gtk::Revealer,
    label: gtk::Label,
    keep: gtk::Button,
    second: gtk::Button,
    /// What `second` does now: the click handler reads it.
    second_action: Rc<Cell<NoticeAction>>,
    kind: Cell<Option<NoticeKind>>,
}

impl DiskNotice {
    pub fn new(on_action: impl Fn(NoticeAction) + 'static) -> Self {
        let on_action = Rc::new(on_action);
        let label = gtk::Label::builder()
            .wrap(true)
            // Else the label is only as wide as its longest word.
            .natural_wrap_mode(gtk::NaturalWrapMode::None)
            .css_classes(["notice-text"])
            .justify(gtk::Justification::Center)
            .build();
        let keep = gtk::Button::builder()
            .label(gettext("Keep Mine"))
            .css_classes(["flat"])
            .valign(gtk::Align::Center)
            .build();
        let second = gtk::Button::builder().valign(gtk::Align::Center).build();
        let second_action = Rc::new(Cell::new(NoticeAction::Reload));
        let f = on_action.clone();
        keep.connect_clicked(move |_| f(NoticeAction::KeepMine));
        let (f, a) = (on_action, second_action.clone());
        second.connect_clicked(move |_| f(a.get()));
        let row = gtk::Box::builder()
            .spacing(12)
            .halign(gtk::Align::Center)
            .build();
        row.append(&label);
        row.append(&keep);
        row.append(&second);
        let bar = gtk::Box::builder()
            .css_classes(["note-banner"])
            // Read out when it appears.
            .accessible_role(gtk::AccessibleRole::Alert)
            .build();
        bar.append(&row);
        let revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .child(&bar)
            .build();
        Self {
            revealer,
            label,
            keep,
            second,
            second_action,
            kind: Cell::new(None),
        }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.revealer.upcast_ref()
    }

    pub fn kind(&self) -> Option<NoticeKind> {
        self.kind.get()
    }

    /// E1: "This note was changed by another app while you were editing it."
    pub fn show_changed(&self) {
        self.label.set_label(&gettext(
            "This note was changed by another app while you were editing it.",
        ));
        self.keep.set_visible(true);
        self.second.set_label(&gettext("Reload"));
        self.second.remove_css_class("flat");
        self.second.add_css_class("destructive-action");
        self.second_action.set(NoticeAction::Reload);
        self.reveal(NoticeKind::Changed);
    }

    /// "This note was deleted by another app." `can_keep` is false for a note
    /// Burrow can't write (read-only): only Close Note is left.
    pub fn show_deleted(&self, can_keep: bool) {
        self.label
            .set_label(&gettext("This note was deleted by another app."));
        self.keep.set_visible(can_keep);
        self.second.set_label(&gettext("Close Note"));
        self.second.remove_css_class("destructive-action");
        self.second.add_css_class("flat");
        self.second_action.set(NoticeAction::CloseNote);
        self.reveal(NoticeKind::Deleted);
    }

    fn reveal(&self, kind: NoticeKind) {
        self.kind.set(Some(kind));
        self.revealer.set_reveal_child(true);
    }

    pub fn hide(&self) {
        self.kind.set(None);
        self.revealer.set_reveal_child(false);
    }
}
