//! Copy and cut take the raw Markdown (ruling 17).
//!
//! GTK's own handlers copy only the visible text, which would drop hidden
//! markers and front matter.

use super::Inner;
use relm4::gtk::prelude::*;
use std::rc::Rc;

impl Inner {
    /// Ruling 17: copy and cut take the raw Markdown.
    pub(super) fn install_clipboard(self: &Rc<Self>) {
        // Ruling 17: copy and cut take the raw Markdown. GTK's own handlers
        // (which run last) copy only the visible text, which would drop
        // hidden markers and front matter.
        let w = Rc::downgrade(self);
        self.view.connect_copy_clipboard(move |v| {
            if let Some(i) = w.upgrade()
                && i.copy_raw()
            {
                v.stop_signal_emission_by_name("copy-clipboard");
            }
        });
        let w = Rc::downgrade(self);
        self.view.connect_cut_clipboard(move |v| {
            if let Some(i) = w.upgrade()
                && i.cut_raw()
            {
                v.stop_signal_emission_by_name("cut-clipboard");
            }
        });
    }

    /// Ruling 17: put the selection's raw text on the clipboard. Returns
    /// false, leaving it to GTK, when nothing is selected.
    fn copy_raw(&self) -> bool {
        let Some((s, e)) = self.buffer.selection_bounds() else {
            return false;
        };
        self.view
            .clipboard()
            .set_text(&self.buffer.text(&s, &e, true));
        true
    }

    /// Ruling 17: copy the raw selection, then delete it as one undo step.
    /// The deletion goes through the front-matter guard (ED-05), which
    /// allows a selection over all of the front matter.
    fn cut_raw(&self) -> bool {
        if !self.copy_raw() {
            return false;
        }
        let b = &self.buffer;
        b.begin_user_action();
        b.delete_selection(true, self.view.is_editable());
        b.end_user_action();
        self.view.scroll_mark_onscreen(&b.get_insert());
        true
    }
}
