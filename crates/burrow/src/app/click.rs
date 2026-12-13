//! Which way a row click opens a note, shared by the sidebar tree, search
//! results and the tag filter (WIN-01).

use gtk::gdk;
use relm4::gtk;

/// Where a click opens its note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpenKind {
    Here,
    NewWindow,
}

/// What a press of `button` with `mods` held (the default modifier mask
/// already applied) does: a plain click opens here, Ctrl+click and a middle
/// click open in a new window, anything else is not ours.
pub(crate) fn open_kind(button: u32, mods: gdk::ModifierType) -> Option<OpenKind> {
    match button {
        gdk::BUTTON_PRIMARY if mods.is_empty() => Some(OpenKind::Here),
        gdk::BUTTON_PRIMARY if mods == gdk::ModifierType::CONTROL_MASK => Some(OpenKind::NewWindow),
        gdk::BUTTON_MIDDLE if mods.is_empty() => Some(OpenKind::NewWindow),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::gdk::ModifierType as M;

    #[test]
    fn middle_click_and_ctrl_click_open_a_new_window() {
        assert_eq!(open_kind(1, M::empty()), Some(OpenKind::Here));
        assert_eq!(open_kind(1, M::CONTROL_MASK), Some(OpenKind::NewWindow));
        assert_eq!(open_kind(2, M::empty()), Some(OpenKind::NewWindow));
        assert_eq!(open_kind(3, M::empty()), None);
    }
}
