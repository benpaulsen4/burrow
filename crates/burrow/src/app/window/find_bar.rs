//! ED-21: the find bar above a note (Ctrl+F), in GNOME Text Editor's form:
//! a search entry, the count ("2 of 7"), and Previous and Next buttons.
//! Typing searches as you type (case-insensitive, literal text); Enter and
//! Shift+Enter, and Ctrl+G and Ctrl+Shift+G, go to the next and previous
//! match, wrapping around; Esc closes the bar and puts focus back in the
//! note with the current match selected. The finding is
//! `editor::find::Finder`'s; this is the bar, and the property rows a match
//! in hidden front matter belongs to (§20).

use crate::app::search_view::key_mods;
use crate::editor::find::{Count, Finder};
use crate::editor::{LiveEditor, WeakEditor};
use crate::i18n::{gettext, gettext_f, ngettext_f};
use crate::properties::{PropertiesBlock, WeakBlock};
use relm4::gtk::{self, gdk, glib, prelude::*};
use relm4::view;
use std::rc::Rc;

/// Space kept between a stepped-to property row and the view's edge, in px.
const ROW_MARGIN: f64 = 24.0;

struct Inner {
    bar: gtk::SearchBar,
    entry: gtk::SearchEntry,
    count: gtk::Label,
    finder: Finder,
    editor: WeakEditor,
    block: WeakBlock,
}

/// One note's find bar. Cheap to clone.
#[derive(Clone)]
pub struct FindBar(Rc<Inner>);

impl FindBar {
    /// The bar for `editor`'s note, whose front matter `block` shows.
    pub fn new(editor: &LiveEditor, block: &PropertiesBlock) -> FindBar {
        let placeholder = gettext("Find in note");
        let previous_tip = gettext_f(
            "Previous Match ({shortcut})",
            &[("shortcut", &shortcut_label("<Control><Shift>g"))],
        );
        let next_tip = gettext_f(
            "Next Match ({shortcut})",
            &[("shortcut", &shortcut_label("<Control>g"))],
        );
        view! {
            bar = gtk::SearchBar {
                set_show_close_button: true,
                add_css_class: "find-bar",

                #[wrap(Some)]
                set_child = &gtk::Box {
                    set_spacing: 6,

                    #[name = "entry"]
                    gtk::SearchEntry {
                        set_placeholder_text: Some(&placeholder),
                        // 28 characters wide, as the mockup draws it: its natural
                        // width. A narrow window (WIN-04, 360 px) squeezes it
                        // towards 6 rather than being held wider by the
                        // hidden bar. No hexpand: the search bar's centre
                        // box would stretch it across the bar.
                        set_width_chars: 6,
                        set_max_width_chars: 28,
                        update_property: &[gtk::accessible::Property::Label(&placeholder)],
                    },
                    #[name = "count"]
                    gtk::Label {
                        add_css_class: "dim-label",
                        add_css_class: "numeric",
                        set_width_chars: 9,
                        set_xalign: 0.0,
                    },
                    gtk::Box {
                        add_css_class: "linked",

                        #[name = "previous_button"]
                        gtk::Button {
                            set_icon_name: "go-up-symbolic",
                            set_tooltip_text: Some(&previous_tip),
                        },
                        #[name = "next_button"]
                        gtk::Button {
                            set_icon_name: "go-down-symbolic",
                            set_tooltip_text: Some(&next_tip),
                        },
                    },
                },
            }
        }
        let finder = Finder::new(editor);
        let me = FindBar(Rc::new(Inner {
            bar,
            entry,
            count,
            finder,
            editor: editor.downgrade(),
            block: block.downgrade(),
        }));
        let weak = Rc::downgrade(&me.0);
        let with = move |f: fn(&FindBar)| {
            let weak = weak.clone();
            move || {
                if let Some(i) = weak.upgrade() {
                    f(&FindBar(i));
                }
            }
        };
        let changed = with(|b| {
            let text = b.0.entry.text();
            // The same text again (Ctrl+F filled it in already) doesn't
            // jump back to the first match.
            if text.as_str() != b.0.finder.text() {
                b.0.finder.set_text(&text);
            }
        });
        me.0.entry.connect_search_changed(move |_| changed());
        let next = with(|b| b.step(true));
        me.0.entry.connect_activate(move |_| next());
        let next = with(|b| b.step(true));
        me.0.entry.connect_next_match(move |_| next());
        let previous = with(|b| b.step(false));
        me.0.entry.connect_previous_match(move |_| previous());
        let close = with(|b| b.close());
        me.0.entry.connect_stop_search(move |_| close());
        let next = with(|b| b.step(true));
        next_button.connect_clicked(move |_| next());
        let previous = with(|b| b.step(false));
        previous_button.connect_clicked(move |_| previous());
        // The close button.
        let close = with(|b| {
            if !b.0.bar.is_search_mode() && b.0.finder.is_active() {
                b.close();
            }
        });
        me.0.bar
            .connect_search_mode_enabled_notify(move |_| close());
        // Shift+Enter: the entry's own activate takes no modifiers.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let previous = with(|b| b.step(false));
        keys.connect_key_pressed(move |_, key, _, mods| {
            let enter = matches!(
                key,
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
            );
            if enter && key_mods(mods) == gdk::ModifierType::SHIFT_MASK {
                previous();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        me.0.entry.add_controller(keys);
        let weak = Rc::downgrade(&me.0);
        me.0.finder.connect_changed(move |moved| {
            if let Some(i) = weak.upgrade() {
                FindBar(i).show_matches(moved);
            }
        });
        me
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.0.bar.upcast_ref()
    }

    pub fn is_open(&self) -> bool {
        self.0.finder.is_active()
    }

    #[cfg(feature = "dev")]
    pub fn finder(&self) -> &Finder {
        &self.0.finder
    }

    pub fn entry(&self) -> &gtk::SearchEntry {
        &self.0.entry
    }

    /// The count as shown ("2 of 7"; the checks).
    #[cfg(feature = "dev")]
    pub fn count_text(&self) -> String {
        self.0.count.label().to_string()
    }

    /// Ctrl+F: open the bar, or with it open, focus its entry again. A
    /// selection on one line in the note is the text to find (§20, as
    /// GNOME Text Editor does); either way the entry's text is selected.
    pub fn open(&self) {
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let b = ed.buffer();
        let (start, end) = b.selection_bounds().unwrap_or_else(|| {
            let it = b.iter_at_mark(&b.get_insert());
            (it, it)
        });
        let picked = (start != end && start.line() == end.line())
            .then(|| b.text(&start, &end, true).to_string());
        let anchor = burrow_core::markdown::Pos::new(start.line(), start.line_index());
        let opening = !self.is_open();
        if opening {
            self.0.finder.start(anchor);
            self.0.bar.set_search_mode(true);
        }
        let entry_text = self.0.entry.text().to_lowercase();
        if let Some(text) = picked.filter(|t| t.to_lowercase() != entry_text) {
            if !opening {
                self.0.finder.start(anchor);
            }
            self.0.entry.set_text(&text);
            self.0.finder.set_text(&text);
        } else if opening {
            // The last text, found again from here.
            self.0.finder.set_text(&self.0.entry.text());
        }
        self.0.entry.grab_focus();
        self.0.entry.select_region(0, -1);
    }

    /// Esc, or the close button: the matches go, and focus goes back to the
    /// note, with the current match selected.
    pub fn close(&self) {
        self.0.finder.stop();
        self.0.bar.set_search_mode(false);
        if let Some(ed) = self.0.editor.upgrade() {
            ed.view().grab_focus();
        }
    }

    /// Next or previous match (Enter, Shift+Enter, Ctrl+G, Ctrl+Shift+G, the
    /// buttons).
    pub fn step(&self, forward: bool) {
        if self.is_open() {
            self.0.finder.step(forward);
        }
    }

    /// Show Markdown Syntax was switched: front-matter matches move between
    /// the rows and the text.
    pub fn refresh(&self) {
        if self.is_open() {
            self.0.finder.refresh();
        }
    }

    /// The count, and the rows' highlights; a row stepped onto scrolls
    /// into view.
    fn show_matches(&self, moved: bool) {
        let typed = !self.0.entry.text().is_empty();
        let count = count_label(self.0.finder.count(), typed);
        // ED-23: the count is the entry's description, so a screen reader
        // reads "2 of 7" or "No matches" with it.
        self.0
            .entry
            .update_property(&[gtk::accessible::Property::Description(&count)]);
        self.0.count.set_label(&count);
        let Some(block) = self.0.block.upgrade() else {
            return;
        };
        let spots = self.0.finder.spots();
        let mut keys: Vec<String> = spots.iter().filter_map(|s| s.row.clone()).collect();
        keys.dedup();
        block.set_matches(&keys);
        let current = self.0.finder.current().and_then(|s| s.row);
        block.set_current_match(current.as_deref());
        if moved
            && let Some(key) = current
            && let Some(ed) = self.0.editor.upgrade()
            && let Some(row) = block.row_widget(&key)
        {
            scroll_to_row(&ed, &row);
        }
    }
}

/// "2 of 7", "7 matches" (none is current yet: the note was edited), or
/// "No matches"; nothing before anything is typed.
fn count_label(count: Count, typed: bool) -> String {
    let total = count.total.to_string();
    match (count.current, count.total) {
        _ if !typed => String::new(),
        (_, 0) => gettext("No matches"),
        (Some(n), _) => gettext_f(
            // Translators: find in note's count: the current match and how
            // many there are in the note, e.g. "2 of 7".
            "{current} of {total}",
            &[("current", &n.to_string()), ("total", &total)],
        ),
        (None, n) => ngettext_f(
            // Translators: find in note's count when no match is current
            // (the note was edited), e.g. "7 matches".
            "{total} match",
            "{total} matches",
            n as u32,
            &[("total", &total)],
        ),
    }
}

/// A shortcut as GTK writes it for this locale ("Shift+Ctrl+G").
fn shortcut_label(accel: &str) -> String {
    gtk::accelerator_parse(accel)
        .map(|(key, mods)| gtk::accelerator_get_label(key, mods).to_string())
        .unwrap_or_default()
}

/// §20: a match in a front-matter value: scroll the properties row into
/// view, as little as it takes. The header scrolls with the text (ED-24),
/// so the row's place in the view's coordinates is where it shows.
fn scroll_to_row(ed: &LiveEditor, row: &gtk::Widget) {
    let view = ed.view();
    let (Some(adj), Some(bounds)) = (view.vadjustment(), row.compute_bounds(view)) else {
        return;
    };
    let (y, h) = (bounds.y() as f64, bounds.height() as f64);
    let page = view.height() as f64;
    let delta = if y < 0.0 {
        y - ROW_MARGIN
    } else if y + h > page {
        y + h - page + ROW_MARGIN
    } else {
        return;
    };
    adj.set_value((adj.value() + delta).max(0.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_reads_n_of_m() {
        let c = |current, total| Count { current, total };
        assert_eq!(count_label(c(Some(2), 7), true), "2 of 7");
        assert_eq!(count_label(c(None, 7), true), "7 matches");
        assert_eq!(count_label(c(None, 1), true), "1 match");
        assert_eq!(count_label(c(None, 0), true), "No matches");
        assert_eq!(count_label(c(None, 0), false), "");
    }
}
