//! Dialogs that more than one place asks (spec §11).

use crate::i18n::{gettext, gettext_f};
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk;

/// What the user chose in the Unsaved Changes dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsavedChoice {
    /// Stay where you are.
    Cancel,
    /// Leave, and lose the changes that couldn't be saved.
    Discard,
    /// Save again, and ask again if that fails too.
    TryAgain,
}

fn choice_for(response: &str) -> UnsavedChoice {
    match response {
        "discard" => UnsavedChoice::Discard,
        "retry" => UnsavedChoice::TryAgain,
        // "cancel", and Escape (the close response).
        _ => UnsavedChoice::Cancel,
    }
}

/// FILE-04: leaving (closing a window, switching vault, quitting, or opening
/// another note) with a note that couldn't be saved asks first.
pub async fn unsaved_changes(parent: &impl IsA<gtk::Widget>, name: &str) -> UnsavedChoice {
    let dialog = adw::AlertDialog::builder()
        .heading(gettext("Unsaved Changes"))
        .body(gettext_f("“{name}” couldn't be saved.", &[("name", name)]))
        .close_response("cancel")
        .default_response("retry")
        .build();
    dialog.add_response("cancel", &gettext("Cancel"));
    dialog.add_response("discard", &gettext("Discard"));
    dialog.add_response("retry", &gettext("Try Again"));
    dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
    dialog.set_response_appearance("retry", adw::ResponseAppearance::Suggested);
    choice_for(dialog.choose_future(Some(parent)).await.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn responses_map_to_choices() {
        assert_eq!(choice_for("retry"), UnsavedChoice::TryAgain);
        assert_eq!(choice_for("discard"), UnsavedChoice::Discard);
        assert_eq!(choice_for("cancel"), UnsavedChoice::Cancel);
        // Escape or closing the dialog by other means is Cancel, never Discard.
        assert_eq!(choice_for(""), UnsavedChoice::Cancel);
    }
}
