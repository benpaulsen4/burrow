//! Dialogs that more than one place asks (spec §11).

use crate::i18n::{gettext, gettext_f, ngettext_f};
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
        .body(gettext_f("“{name}” couldn’t be saved.", &[("name", name)]))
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

/// E4 (NOTE-07): trashing a folder that has files in it asks first.
/// `files` is every file at any depth, not only notes. True for Move to Trash.
pub async fn trash_folder(parent: &impl IsA<gtk::Widget>, name: &str, files: u64) -> bool {
    let dialog = adw::AlertDialog::builder()
        .heading(gettext_f("Move “{name}” to Trash?", &[("name", name)]))
        .body(folder_body(files))
        // E4 has the two buttons side by side.
        .prefer_wide_layout(true)
        .close_response("cancel")
        .default_response("cancel")
        .build();
    dialog.add_response("cancel", &gettext("Cancel"));
    dialog.add_response("trash", &gettext("Move to Trash"));
    dialog.set_response_appearance("trash", adw::ResponseAppearance::Destructive);
    dialog.choose_future(Some(parent)).await == "trash"
}

fn folder_body(files: u64) -> String {
    ngettext_f(
        "The folder and the {n} file in it will be moved to the trash. You can restore them from Files.",
        "The folder and the {n} files in it will be moved to the trash. You can restore them from Files.",
        u32::try_from(files).unwrap_or(u32::MAX),
        &[("n", &files.to_string())],
    )
}

/// NOTE-07: this location has no trash. Deleting asks, and Cancel (or
/// Escape) keeps the item. True for Delete.
pub async fn delete_permanently(parent: &impl IsA<gtk::Widget>, name: &str) -> bool {
    let dialog = adw::AlertDialog::builder()
        .heading(gettext_f("Delete “{name}” Permanently?", &[("name", name)]))
        .body(gettext("This location has no trash. It can’t be undone."))
        .close_response("cancel")
        .default_response("cancel")
        .build();
    dialog.add_response("cancel", &gettext("Cancel"));
    dialog.add_response("delete", &gettext("Delete"));
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.choose_future(Some(parent)).await == "delete"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_dialog_counts_files() {
        // The test locale is untranslated: the msgids come back.
        assert!(folder_body(1).contains("1 file in it"));
        assert!(folder_body(12).contains("12 files in it"));
    }

    #[test]
    fn responses_map_to_choices() {
        assert_eq!(choice_for("retry"), UnsavedChoice::TryAgain);
        assert_eq!(choice_for("discard"), UnsavedChoice::Discard);
        assert_eq!(choice_for("cancel"), UnsavedChoice::Cancel);
        // Escape or closing the dialog by other means is Cancel, never Discard.
        assert_eq!(choice_for(""), UnsavedChoice::Cancel);
    }
}
