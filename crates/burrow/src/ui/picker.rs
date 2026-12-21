//! What the modal pickers (the quick switcher, Move To…) share: how Up and
//! Down move the choice.

/// Where Up (`down` false) or Down moves the choice among `len` rows that
/// can be chosen, from the one at `at` (none chosen: the first). It stops at
/// the ends rather than wrap.
pub(crate) fn step(len: usize, at: Option<usize>, down: bool) -> Option<usize> {
    let last = len.checked_sub(1)?;
    Some(match at {
        None => 0,
        Some(i) if down => (i + 1).min(last),
        Some(i) => i.saturating_sub(1).min(last),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_moves_one_row_and_stops_at_the_ends() {
        assert_eq!(step(3, Some(0), true), Some(1));
        assert_eq!(step(3, Some(1), true), Some(2));
        assert_eq!(step(3, Some(2), true), Some(2));
        assert_eq!(step(3, Some(2), false), Some(1));
        assert_eq!(step(3, Some(0), false), Some(0));
    }

    #[test]
    fn with_nothing_chosen_either_key_takes_the_first() {
        assert_eq!(step(3, None, true), Some(0));
        assert_eq!(step(3, None, false), Some(0));
    }

    #[test]
    fn no_rows_means_no_choice() {
        assert_eq!(step(0, None, true), None);
        assert_eq!(step(0, Some(0), false), None);
    }
}
