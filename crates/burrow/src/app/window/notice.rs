//! The banner above a note when its file changed or went on disk (VLT-08,
//! board E1): an error-tinted bar with the message and two buttons. An
//! `AdwBanner` has room for one button, so this is a revealer of its own,
//! drawn with the same tint (`style.css`).

use crate::i18n::gettext;
use relm4::gtk::{self, prelude::*};
use relm4::prelude::*;
use std::cell::Cell;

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

/// The banner's model: what it says, and whether it is up.
pub struct NoticeModel {
    /// The banner last shown. It stays set while the banner slides away, so
    /// the text doesn't change under the animation.
    kind: Option<NoticeKind>,
    /// Whether the Keep Mine button is offered.
    can_keep: bool,
    revealed: bool,
}

#[derive(Debug)]
pub enum NoticeMsg {
    Show(NoticeKind, bool),
    Hide,
    KeepMine,
    Second,
}

#[relm4::component(pub)]
impl SimpleComponent for NoticeModel {
    type Init = ();
    type Input = NoticeMsg;
    type Output = NoticeAction;

    view! {
        gtk::Revealer {
            set_transition_type: gtk::RevealerTransitionType::SlideDown,
            #[watch]
            set_reveal_child: model.revealed,

            gtk::Box::builder()
                // Read out when it appears.
                .accessible_role(gtk::AccessibleRole::Alert)
                .build() {
                add_css_class: "note-banner",

                gtk::Box {
                    set_spacing: 12,
                    set_halign: gtk::Align::Center,

                    gtk::Label {
                        set_wrap: true,
                        // Else the label is only as wide as its longest word.
                        set_natural_wrap_mode: gtk::NaturalWrapMode::None,
                        add_css_class: "notice-text",
                        set_justify: gtk::Justification::Center,
                        #[watch]
                        set_label: &model.text(),
                    },
                    gtk::Button {
                        set_label: &gettext("Keep Mine"),
                        // As before: this replaces the class list, so no
                        // `text-button` (it has less padding).
                        set_css_classes: &["flat"],
                        set_valign: gtk::Align::Center,
                        #[watch]
                        set_visible: model.can_keep,
                        connect_clicked => NoticeMsg::KeepMine,
                    },
                    gtk::Button {
                        set_valign: gtk::Align::Center,
                        #[watch]
                        set_label: &model.second_label(),
                        // Reload is destructive; Close Note is flat.
                        #[watch]
                        set_css_classes: model.second_classes(),
                        connect_clicked => NoticeMsg::Second,
                    },
                },
            },
        }
    }

    fn init(_: (), root: Self::Root, sender: ComponentSender<Self>) -> ComponentParts<Self> {
        let model = NoticeModel {
            kind: None,
            can_keep: true,
            revealed: false,
        };
        let widgets = view_output!();
        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: NoticeMsg, sender: ComponentSender<Self>) {
        match msg {
            NoticeMsg::Show(kind, can_keep) => {
                self.kind = Some(kind);
                self.can_keep = can_keep;
                self.revealed = true;
            }
            NoticeMsg::Hide => self.revealed = false,
            NoticeMsg::KeepMine => {
                sender.output(NoticeAction::KeepMine).ok();
            }
            NoticeMsg::Second => {
                let action = match self.kind {
                    Some(NoticeKind::Deleted) => NoticeAction::CloseNote,
                    _ => NoticeAction::Reload,
                };
                sender.output(action).ok();
            }
        }
    }
}

impl NoticeModel {
    fn text(&self) -> String {
        match self.kind {
            // E1.
            Some(NoticeKind::Changed) => {
                gettext("This note was changed by another app while you were editing it.")
            }
            Some(NoticeKind::Deleted) => gettext("This note was deleted by another app."),
            None => String::new(),
        }
    }

    fn second_label(&self) -> String {
        match self.kind {
            Some(NoticeKind::Changed) => gettext("Reload"),
            Some(NoticeKind::Deleted) => gettext("Close Note"),
            None => String::new(),
        }
    }

    /// All the button's classes: `set_css_classes` replaces GTK's own
    /// `text-button` too, so it is named here.
    fn second_classes(&self) -> &'static [&'static str] {
        match self.kind {
            Some(NoticeKind::Changed) => &["text-button", "destructive-action"],
            Some(NoticeKind::Deleted) => &["text-button", "flat"],
            None => &["text-button"],
        }
    }
}

/// The banner as the pane uses it: the same calls as before, applied to the
/// component by message. `kind` mirrors the state at once, because the pane
/// reads it straight after a call and the component only updates on the next
/// main-loop turn.
pub struct DiskNotice {
    controller: Controller<NoticeModel>,
    kind: Cell<Option<NoticeKind>>,
}

impl DiskNotice {
    pub fn new(on_action: impl Fn(NoticeAction) + 'static) -> Self {
        let controller = NoticeModel::builder()
            .launch(())
            .connect_receiver(move |_, a| on_action(a));
        Self {
            controller,
            kind: Cell::new(None),
        }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.controller.widget().upcast_ref()
    }

    pub fn kind(&self) -> Option<NoticeKind> {
        self.kind.get()
    }

    /// E1: "This note was changed by another app while you were editing it."
    pub fn show_changed(&self) {
        self.show(NoticeKind::Changed, true);
    }

    /// "This note was deleted by another app." `can_keep` is false for a note
    /// Burrow can't write (read-only): only Close Note is left.
    pub fn show_deleted(&self, can_keep: bool) {
        self.show(NoticeKind::Deleted, can_keep);
    }

    fn show(&self, kind: NoticeKind, can_keep: bool) {
        self.kind.set(Some(kind));
        self.controller
            .sender()
            .send(NoticeMsg::Show(kind, can_keep))
            .ok();
    }

    pub fn hide(&self) {
        self.kind.set(None);
        self.controller.sender().send(NoticeMsg::Hide).ok();
    }
}
