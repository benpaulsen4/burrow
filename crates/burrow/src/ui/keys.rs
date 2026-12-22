//! One vocabulary for the keys that move through a list and act on it:
//! every Enter key is Enter and the keypad's arrows are arrows (ED-16,
//! NAV-04). Up and Down wrap in every list (§20), and an input method's
//! composition owns the keys until it commits: `Preedit` says when.

use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// A key that moves through a list or acts on its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Nav {
    /// Return, the keypad's Enter or ISO_Enter.
    Enter,
    Up,
    Down,
}

impl Nav {
    /// The key pressed alone: no modifier held (Caps Lock and Num Lock
    /// don't count).
    pub(crate) fn of(key: gdk::Key, mods: gdk::ModifierType) -> Option<Nav> {
        if !key_mods(mods).is_empty() {
            return None;
        }
        Self::key(key)
    }

    /// The key, whatever modifiers are held: for a chord such as
    /// Ctrl+Enter, whose handler reads the modifiers itself.
    pub(crate) fn key(key: gdk::Key) -> Option<Nav> {
        use gdk::Key as K;
        match key {
            K::Return | K::KP_Enter | K::ISO_Enter => Some(Nav::Enter),
            K::Up | K::KP_Up => Some(Nav::Up),
            K::Down | K::KP_Down => Some(Nav::Down),
            _ => None,
        }
    }

    /// The rows Up (-1) or Down (1) moves by; Enter moves nothing.
    pub(crate) fn by(self) -> i32 {
        match self {
            Nav::Up => -1,
            Nav::Down => 1,
            Nav::Enter => 0,
        }
    }
}

/// A key's modifiers that count: Caps Lock (and Num Lock) don't.
pub(crate) fn key_mods(mods: gdk::ModifierType) -> gdk::ModifierType {
    // GTK's default modifier mask (`accelerator_get_default_mod_mask`),
    // spelled out so it needs no initialised GTK.
    use gdk::ModifierType as M;
    mods & (M::SHIFT_MASK
        | M::CONTROL_MASK
        | M::ALT_MASK
        | M::SUPER_MASK
        | M::HYPER_MASK
        | M::META_MASK)
}

/// Where Up or Down (`by` rows) moves the selection among `count` rows,
/// wrapping at both ends. With nothing selected, Down selects the first row
/// and Up the last. No rows: nothing.
pub(crate) fn step(current: Option<usize>, by: i32, count: usize) -> Option<usize> {
    let n = i64::try_from(count).ok().filter(|&n| n > 0)?;
    let from = match current {
        Some(i) => i as i64,
        // Just outside the list, on the side the key comes from.
        None if by > 0 => -1,
        None => n,
    };
    usize::try_from((from + i64::from(by)).rem_euclid(n)).ok()
}

/// Whether an input method is composing text (a preedit) in a widget. One
/// per widget: whatever reads that widget's keys asks the same one. Cheap
/// to clone.
#[derive(Clone, Default)]
pub(crate) struct Preedit(Rc<Cell<bool>>);

impl Preedit {
    /// Tracks `view`'s input method.
    pub(crate) fn text_view(view: &impl IsA<gtk::TextView>) -> Self {
        let p = Self::default();
        let cell = p.0.clone();
        view.as_ref()
            .connect_preedit_changed(move |_, text| cell.set(!text.is_empty()));
        p
    }

    /// Tracks `entry`'s input method, which its `GtkText` reports.
    pub(crate) fn entry(entry: &gtk::Entry) -> Self {
        let p = Self::default();
        if let Some(text) = entry.delegate().and_downcast::<gtk::Text>() {
            let cell = p.0.clone();
            text.connect_preedit_changed(move |_, text| cell.set(!text.is_empty()));
        }
        p
    }

    /// An input method is composing: its keys are its own.
    pub(crate) fn composing(&self) -> bool {
        self.0.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gdk::ModifierType as M;

    #[test]
    fn every_enter_key_is_enter() {
        for key in [gdk::Key::Return, gdk::Key::KP_Enter, gdk::Key::ISO_Enter] {
            assert_eq!(Nav::of(key, M::empty()), Some(Nav::Enter), "{key:?}");
            assert_eq!(Nav::key(key), Some(Nav::Enter), "{key:?}");
        }
    }

    #[test]
    fn the_keypad_arrows_are_arrows() {
        assert_eq!(Nav::of(gdk::Key::Up, M::empty()), Some(Nav::Up));
        assert_eq!(Nav::of(gdk::Key::KP_Up, M::empty()), Some(Nav::Up));
        assert_eq!(Nav::of(gdk::Key::Down, M::empty()), Some(Nav::Down));
        assert_eq!(Nav::of(gdk::Key::KP_Down, M::empty()), Some(Nav::Down));
    }

    #[test]
    fn a_held_modifier_makes_it_a_chord() {
        assert_eq!(Nav::of(gdk::Key::Return, M::CONTROL_MASK), None);
        assert_eq!(Nav::of(gdk::Key::Down, M::SHIFT_MASK), None);
        assert_eq!(Nav::key(gdk::Key::ISO_Enter), Some(Nav::Enter));
        // Caps Lock isn't a modifier.
        assert_eq!(Nav::of(gdk::Key::KP_Enter, M::LOCK_MASK), Some(Nav::Enter));
    }

    #[test]
    fn other_keys_are_not_nav() {
        for key in [gdk::Key::Tab, gdk::Key::Escape, gdk::Key::Left, gdk::Key::a] {
            assert_eq!(Nav::key(key), None, "{key:?}");
        }
    }

    #[test]
    fn the_selection_moves_one_row_and_wraps_both_ways() {
        assert_eq!(step(Some(0), 1, 3), Some(1));
        assert_eq!(step(Some(1), 1, 3), Some(2));
        assert_eq!(step(Some(2), 1, 3), Some(0));
        assert_eq!(step(Some(2), -1, 3), Some(1));
        assert_eq!(step(Some(0), -1, 3), Some(2));
        assert_eq!(step(Some(0), 1, 1), Some(0));
    }

    #[test]
    fn with_nothing_selected_down_takes_the_first_and_up_the_last() {
        assert_eq!(step(None, 1, 3), Some(0));
        assert_eq!(step(None, -1, 3), Some(2));
    }

    #[test]
    fn up_and_down_move_by_one_row() {
        assert_eq!(Nav::Up.by(), -1);
        assert_eq!(Nav::Down.by(), 1);
    }

    #[test]
    fn no_rows_means_no_selection() {
        assert_eq!(step(None, 1, 0), None);
        assert_eq!(step(Some(0), -1, 0), None);
    }
}
