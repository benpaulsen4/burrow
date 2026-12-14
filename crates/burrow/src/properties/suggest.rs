//! Suggestions for a list's chip entry (PROP-02, §20): values the vault
//! already uses for the key, ranked with the fuzzy matcher the link
//! autocomplete uses (ED-16), and shown in a popover of the same family
//! (board B3). Focus stays in the entry: it sends the keys here.

use super::chips::same_item;
use crate::editor::complete::highlight;
use crate::i18n::gettext;
use burrow_core::fuzzy::fuzzy_match;
use relm4::gtk::{self, pango, prelude::*};
use relm4::view;
use std::cell::RefCell;

/// How many suggestions the list shows.
pub const MAX_SUGGESTIONS: usize = 6;

/// One suggested value. `positions` (character indices) are highlighted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub value: String,
    pub positions: Vec<usize>,
}

/// The best of `candidates` (value and how many notes use it) for `query`,
/// leaving out what the list holds already (`taken`). With nothing typed
/// the most used come first; otherwise the best match, then the most used.
/// A tag's `#` isn't part of what is matched.
pub fn rank(
    candidates: &[(String, usize)],
    query: &str,
    tags: bool,
    taken: &[String],
    limit: usize,
) -> Vec<Suggestion> {
    let query = query.trim();
    let query = if tags {
        query.trim_start_matches('#')
    } else {
        query
    };
    let mut found: Vec<(i32, usize, usize, Suggestion)> = candidates
        .iter()
        .enumerate()
        .filter(|(_, (value, _))| !value.is_empty())
        .filter(|(_, (value, _))| !taken.iter().any(|t| same_item(tags, t, value)))
        .filter_map(|(order, (value, count))| {
            let m = fuzzy_match(query, value)?;
            let s = Suggestion {
                value: value.clone(),
                positions: m.positions,
            };
            Some((m.score, *count, order, s))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    found.into_iter().take(limit).map(|f| f.3).collect()
}

/// Where Up or Down (`by`) moves the selection among `count` rows. Nothing
/// is selected at first (§20): Down selects the top row, and Up from the top
/// row selects nothing again.
pub fn stepped(current: Option<usize>, by: i32, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let to = match current {
        None if by > 0 => by as i64 - 1,
        None => return None,
        Some(i) => i as i64 + by as i64,
    };
    (to >= 0).then(|| (to as usize).min(count - 1))
}

/// How a suggestion is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// Enter: only a row the user arrowed to; otherwise the typed text.
    Enter,
    /// Tab: the row the user arrowed to, else the top one.
    Tab,
}

/// The row a key takes, if any (§20).
pub fn chosen(how: Take, selected: Option<usize>, count: usize) -> Option<usize> {
    match how {
        Take::Enter => selected,
        Take::Tab => selected.or((count > 0).then_some(0)),
    }
    .filter(|&i| i < count)
}

/// The popover under a chip entry. It never takes focus.
pub struct SuggestList {
    pub popover: gtk::Popover,
    list: gtk::ListBox,
    shown: RefCell<Vec<Suggestion>>,
}

impl SuggestList {
    #[expect(
        clippy::disallowed_methods,
        reason = "arrowless popover, so no arrow to clear and its own x offset; pointed with point_plain (spec 6.1)"
    )]
    pub fn new() -> Self {
        view! {
            popover = gtk::Popover {
                // The entry keeps the focus and the keys (ED-16's model).
                set_autohide: false,
                set_has_arrow: false,
                set_focusable: false,
                set_position: gtk::PositionType::Bottom,
                set_halign: gtk::Align::Start,
                set_offset: (-10, 4),
                add_css_class: "wikilink-complete",
                add_css_class: "chip-suggest",

                #[wrap(Some)]
                #[name = "list"]
                set_child = &gtk::ListBox {
                    // Single, not Browse: nothing is selected until the user
                    // arrows (§20), and Browse can't select nothing.
                    set_selection_mode: gtk::SelectionMode::Single,
                    set_focusable: false,
                    set_width_request: 220,
                    add_css_class: "navigation-sidebar",
                    update_property: &[gtk::accessible::Property::Label(&gettext("Suggestions"))],
                },
            }
        }
        Self {
            popover,
            list,
            shown: RefCell::default(),
        }
    }

    pub fn list(&self) -> &gtk::ListBox {
        &self.list
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_visible()
    }

    /// Show `items` with the first selected, or close when there are none.
    pub fn show(&self, items: Vec<Suggestion>) {
        if items.is_empty() {
            self.close();
            return;
        }
        if *self.shown.borrow() != items {
            self.list.remove_all();
            for s in &items {
                self.list.append(&row_for(s));
            }
            *self.shown.borrow_mut() = items;
            self.list.unselect_all();
            // A popover that is open keeps the height it had, so a shorter
            // list would sit in a tall empty box (§6.1 G19).
            if self.popover.is_visible() {
                self.popover.queue_resize();
                self.popover.present();
            }
        }
        if !self.popover.is_visible() {
            self.popover.popup();
        }
    }

    pub fn close(&self) {
        if self.popover.is_visible() {
            self.popover.popdown();
        }
        self.shown.borrow_mut().clear();
        self.list.remove_all();
    }

    fn selected_index(&self) -> Option<usize> {
        usize::try_from(self.list.selected_row()?.index()).ok()
    }

    /// Move the selection by `by` rows (`stepped`).
    pub fn step(&self, by: i32) {
        let count = self.shown.borrow().len();
        match stepped(self.selected_index(), by, count) {
            Some(to) => self
                .list
                .select_row(self.list.row_at_index(to as i32).as_ref()),
            None => self.list.unselect_all(),
        }
    }

    /// The value `how` takes (`chosen`).
    pub fn take(&self, how: Take) -> Option<String> {
        let shown = self.shown.borrow();
        let at = chosen(how, self.selected_index(), shown.len())?;
        shown.get(at).map(|s| s.value.clone())
    }

    /// The value at row `index`.
    pub fn value_at(&self, index: i32) -> Option<String> {
        let at = usize::try_from(index).ok()?;
        self.shown.borrow().get(at).map(|s| s.value.clone())
    }
}

/// A row: the value with its matched characters in the accent colour and
/// bold, as B3 shows them.
fn row_for(s: &Suggestion) -> gtk::ListBoxRow {
    view! {
        row = gtk::ListBoxRow {
            set_focusable: false,
            update_property: &[gtk::accessible::Property::Label(&s.value)],

            #[wrap(Some)]
            set_child = &gtk::Label {
                set_xalign: 0.0,
                set_ellipsize: pango::EllipsizeMode::End,
                set_max_width_chars: 40,
                set_label: &s.value,
                set_attributes: Some(&highlight(&s.value, &s.positions)),
            },
        }
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(list: &[Suggestion]) -> Vec<&str> {
        list.iter().map(|s| s.value.as_str()).collect()
    }

    fn c(pairs: &[(&str, usize)]) -> Vec<(String, usize)> {
        pairs.iter().map(|(v, n)| (v.to_string(), *n)).collect()
    }

    #[test]
    fn with_nothing_typed_the_most_used_come_first() {
        let cands = c(&[("alpha", 1), ("beta", 5), ("gamma", 3), ("delta", 5)]);
        let got = rank(&cands, "", false, &[], 10);
        assert_eq!(values(&got), ["beta", "delta", "gamma", "alpha"]);
        assert!(got.iter().all(|s| s.positions.is_empty()));
    }

    #[test]
    fn typed_text_ranks_by_match_then_use() {
        let cands = c(&[("Network notes", 1), ("Home server", 9), ("Netflix", 4)]);
        let got = rank(&cands, "net", false, &[], 10);
        assert_eq!(values(&got)[..2], ["Netflix", "Network notes"]);
        assert_eq!(got[0].positions, vec![0, 1, 2]);
        assert_eq!(
            values(&rank(&cands, "zzz", false, &[], 10)),
            [] as [&str; 0]
        );
    }

    #[test]
    fn values_in_the_list_are_left_out() {
        let cands = c(&[("homelab", 3), ("linux", 2), ("travel", 1)]);
        let taken = vec!["linux".to_string()];
        assert_eq!(
            values(&rank(&cands, "", false, &taken, 10)),
            ["homelab", "travel"]
        );
        // Tags compare without `#` and without case.
        let taken = vec!["#HomeLab".to_string()];
        assert_eq!(
            values(&rank(&cands, "", true, &taken, 10)),
            ["linux", "travel"]
        );
        // Other keys compare exactly.
        assert_eq!(rank(&cands, "", false, &taken, 10).len(), 3);
    }

    #[test]
    fn a_typed_hash_is_not_matched_for_tags() {
        let cands = c(&[("homelab", 3), ("hash", 1)]);
        assert_eq!(values(&rank(&cands, "#home", true, &[], 10)), ["homelab"]);
    }

    #[test]
    fn nothing_is_selected_until_the_user_arrows() {
        assert_eq!(stepped(None, 1, 3), Some(0));
        assert_eq!(stepped(None, -1, 3), None);
        assert_eq!(stepped(Some(0), 1, 3), Some(1));
        assert_eq!(stepped(Some(2), 1, 3), Some(2));
        assert_eq!(stepped(Some(0), -1, 3), None);
        assert_eq!(stepped(Some(1), -1, 3), Some(0));
        assert_eq!(stepped(None, 1, 0), None);
    }

    #[test]
    fn enter_takes_only_a_chosen_row_and_tab_the_top_one() {
        assert_eq!(chosen(Take::Enter, None, 3), None);
        assert_eq!(chosen(Take::Enter, Some(1), 3), Some(1));
        assert_eq!(chosen(Take::Tab, None, 3), Some(0));
        assert_eq!(chosen(Take::Tab, Some(2), 3), Some(2));
        assert_eq!(chosen(Take::Tab, None, 0), None);
    }

    #[test]
    fn the_list_is_capped() {
        let cands: Vec<(String, usize)> = (0..20).map(|i| (format!("v{i}"), i)).collect();
        let got = rank(&cands, "", false, &[], MAX_SUGGESTIONS);
        assert_eq!(got.len(), MAX_SUGGESTIONS);
        assert_eq!(got[0].value, "v19");
    }
}
