//! Wikilink autocomplete in a property value's entry (ED-16, Ben's ruling
//! 2026-11-23): typing `[[` in a Text value or a List's chip entry opens the
//! editor's own popover (`editor/complete.rs`: the same rows, ranking,
//! headings after `#`, aliases, "Create note …" and hint footer), pointed
//! at the entry. Focus stays in the entry: its owner sends the keys here
//! first. Tab completes in place, Enter writes the choice and closes, Esc
//! closes, as in the editor. `[[` gets its `]]`, `]` steps over it, and
//! Backspace between the two pairs removes both.
//!
//! What the cursor is in is worked out from the entry's text alone
//! (`complete::context`), as the editor does from its cursor's line.

use super::Host;
use crate::editor::complete::{
    Context, Entry, LinkPopover, Splice, Stage, chosen_text, context, splice_choice, splice_hash,
    splice_pipe, splice_tab, vault_entries,
};
use relm4::gtk::{self, gdk, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What a key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    /// Not the autocomplete's: the entry's owner handles it.
    Pass,
    /// Handled here.
    Took,
    /// Enter wrote a choice into the entry, and the popover closed.
    Chose,
}

/// A change to an entry's text, in characters: replace `from..to` with
/// `text`, then put the cursor at `cursor`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub from: usize,
    pub to: usize,
    pub text: String,
    pub cursor: usize,
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}

fn chars_in(text: &str) -> usize {
    text.chars().count()
}

/// The second `[` of `[[`, typed at character `cursor`: `[]]` goes in with
/// the cursor inside the link, as the editor does.
pub fn open_brackets(text: &str, cursor: usize) -> Option<TextEdit> {
    let at = byte_at(text, cursor);
    let (before, after) = text.split_at(at);
    if !before.ends_with('[') || before.ends_with("[[") || after.starts_with("]]") {
        return None;
    }
    Some(TextEdit {
        from: cursor,
        to: cursor,
        text: "[]]".into(),
        cursor: cursor + 1,
    })
}

/// `]` typed at the `]]` that ends the link the cursor is in (or between
/// its two brackets): the cursor steps over one. The new cursor.
pub fn step_over(text: &str, cursor: usize) -> Option<usize> {
    let at = byte_at(text, cursor);
    if !text[at..].starts_with(']') {
        return None;
    }
    let closes_here = |b: usize| context(text, b).is_some_and(|c| c.close == Some(b));
    let first = closes_here(at);
    let second = at > 0 && text[..at].ends_with(']') && closes_here(at - 1);
    (first || second).then_some(cursor + 1)
}

/// Backspace just after `[[` and before `]]`: both pairs go.
pub fn backspace_pair(text: &str, cursor: usize) -> Option<TextEdit> {
    let at = byte_at(text, cursor);
    let (before, after) = text.split_at(at);
    (before.ends_with("[[") && after.starts_with("]]")).then(|| TextEdit {
        from: cursor - 2,
        to: cursor + 2,
        text: String::new(),
        cursor: cursor - 2,
    })
}

/// A splice on the entry's text (byte columns) as a character edit.
pub fn splice_edit(text: &str, s: &Splice) -> TextEdit {
    let new = format!("{}{}{}", &text[..s.from], s.text, &text[s.to..]);
    TextEdit {
        from: chars_in(&text[..s.from]),
        to: chars_in(&text[..s.to]),
        text: s.text.clone(),
        cursor: chars_in(&new[..s.cursor.min(new.len())]),
    }
}

struct State {
    entry: gtk::Entry,
    ui: LinkPopover,
    host: Host,
    entries: RefCell<Vec<Entry>>,
    selected: Cell<usize>,
    /// What the rows were made for.
    key: RefCell<Option<(Stage, String)>>,
    /// Just after the `[[` of the link Esc closed the list in: it stays
    /// closed there until the cursor is in another link or none.
    dismissed: Cell<Option<usize>>,
    /// An input method is composing: its keys are its own.
    preedit: Cell<bool>,
    /// `apply` is editing the text: `update` waits until it is done.
    applying: Cell<bool>,
    /// Whether the entry completes links now (a Text field in Number mode
    /// doesn't).
    enabled: Box<dyn Fn() -> bool>,
    /// A click chose a row (Enter reports `KeyOutcome::Chose` instead).
    on_click: Box<dyn Fn()>,
}

impl Drop for State {
    fn drop(&mut self) {
        // A popover can't outlive the widget it is parented to.
        if self.ui.popover.parent().is_some() {
            self.ui.popover.unparent();
        }
    }
}

impl State {
    /// The entry's text and the cursor's byte column, if nothing is
    /// selected.
    fn text_and_cursor(&self) -> Option<(String, usize)> {
        if self.entry.selection_bounds().is_some() {
            return None;
        }
        let text = self.entry.text().to_string();
        let at = byte_at(&text, self.entry.position().max(0) as usize);
        Some((text, at))
    }

    fn link(&self) -> Option<Context> {
        if !(self.enabled)() || self.preedit.get() {
            return None;
        }
        let (text, at) = self.text_and_cursor()?;
        context(&text, at)
    }

    fn is_open(&self) -> bool {
        self.ui.popover.is_visible()
    }

    fn hide(&self) {
        if self.ui.popover.is_visible() {
            self.ui.popover.popdown();
        }
        self.entries.borrow_mut().clear();
        self.key.take();
    }

    /// Re-read the link the cursor is in and show, move or hide the list.
    fn update(&self) {
        if self.applying.get() {
            return;
        }
        let Some(ctx) = self.link() else {
            self.dismissed.set(None);
            self.hide();
            return;
        };
        if ctx.stage == Stage::Alias || self.dismissed.get() == Some(ctx.start) {
            self.hide();
            return;
        }
        self.dismissed.set(None);
        let key = (ctx.stage, ctx.query.clone());
        if self.key.borrow().as_ref() != Some(&key) {
            let entries = self.entries_for(&ctx);
            if entries.is_empty() {
                // Nothing to show, but typing on may bring some.
                self.hide();
                return;
            }
            let first = self.ui.fill(&entries);
            *self.entries.borrow_mut() = entries;
            *self.key.borrow_mut() = Some(key);
            self.selected.set(first);
            self.ui.select(first);
        } else if self.entries.borrow().is_empty() {
            return;
        }
        self.ui.set_stage(ctx.stage);
        self.point();
    }

    fn entries_for(&self, ctx: &Context) -> Vec<Entry> {
        // `[[#` in a value names this note's headings, which the block
        // doesn't hold: no rows.
        if ctx.stage == Stage::Heading && ctx.target.trim().is_empty() {
            return Vec::new();
        }
        match self.host.lookup() {
            Some(l) => vault_entries(&l.links, ctx),
            None => Vec::new(),
        }
    }

    /// Point the popover at the entry's start, under its text.
    fn point(&self) {
        let p = &self.ui.popover;
        let Some(parent) = p.parent() else { return };
        if let Some(b) = self.entry.compute_bounds(&parent) {
            p.set_pointing_to(Some(&gdk::Rectangle::new(
                b.x() as i32,
                b.y() as i32,
                1,
                b.height() as i32,
            )));
        }
        if p.is_visible() {
            p.present();
        } else {
            p.popup();
        }
    }

    /// Make `edit`, then show the list for where it leaves the cursor. The
    /// delete and the insert each fire `changed` (and the cursor moves):
    /// the list isn't asked about the text in between, which would query
    /// the vault and pop the popover up and down mid-edit.
    fn apply(&self, edit: &TextEdit) {
        self.applying.set(true);
        if edit.from < edit.to {
            self.entry.delete_text(edit.from as i32, edit.to as i32);
        }
        if !edit.text.is_empty() {
            let mut pos = edit.from as i32;
            self.entry.insert_text(&edit.text, &mut pos);
        }
        self.entry.set_position(edit.cursor as i32);
        self.applying.set(false);
        self.update();
    }

    fn apply_splice(&self, s: &Splice) {
        let text = self.entry.text().to_string();
        self.apply(&splice_edit(&text, s));
    }

    fn selected_entry(&self) -> Option<Entry> {
        self.entries.borrow().get(self.selected.get()).cloned()
    }

    fn waiting(&self) -> bool {
        matches!(self.selected_entry(), Some(Entry::Waiting))
    }

    /// Write the selected row and close. False if nothing was written.
    fn choose(&self) -> bool {
        let (Some(entry), Some(ctx)) = (self.selected_entry(), self.link()) else {
            self.hide();
            return false;
        };
        let chosen = self
            .host
            .lookup()
            .and_then(|l| chosen_text(&l.links, entry));
        self.hide();
        let Some((insert, alias)) = chosen else {
            return false;
        };
        self.apply_splice(&splice_choice(&ctx, &insert, alias.as_deref()));
        // The cursor is after the link now: the list stays closed.
        self.hide();
        true
    }

    /// Tab: fill the selected result in and stay in the link.
    fn tab(&self) {
        let Some(Entry::Item(s)) = self.selected_entry() else {
            return;
        };
        if let Some(ctx) = self.link() {
            self.apply_splice(&splice_tab(&ctx, &s.insert, s.alias.as_deref()));
        }
    }

    fn selected_target(&self) -> Option<String> {
        match self.selected_entry()? {
            Entry::Item(s) => Some(s.insert),
            _ => None,
        }
    }

    /// `|` over a target: complete it and move on to the alias.
    fn pipe(&self) -> bool {
        let (Some(ctx), Some(target)) = (self.link(), self.selected_target()) else {
            return false;
        };
        let Some((_, at)) = self.text_and_cursor() else {
            return false;
        };
        let Some(s) = splice_pipe(&ctx, &target, at) else {
            return false;
        };
        self.apply_splice(&s);
        self.hide();
        true
    }

    /// `#` over a target that doesn't name a note yet: complete it first.
    fn hash(&self) -> bool {
        let Some(ctx) = self.link() else { return false };
        if ctx.stage != Stage::Target || ctx.query.trim().is_empty() {
            return false;
        }
        let names_a_note = self
            .host
            .lookup()
            .is_some_and(|l| (l.links.resolves)(ctx.query.trim()));
        if names_a_note {
            return false;
        }
        let Some(target) = self.selected_target() else {
            return false;
        };
        match splice_hash(&ctx, &target) {
            Some(s) => {
                self.apply_splice(&s);
                true
            }
            None => false,
        }
    }

    fn key(&self, key: gdk::Key, mods: gdk::ModifierType) -> KeyOutcome {
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        if !(self.enabled)() || self.preedit.get() {
            return KeyOutcome::Pass;
        }
        if self.is_open() && mods.is_empty() {
            match key {
                gdk::Key::Escape => {
                    self.dismissed.set(self.link().map(|c| c.start));
                    self.hide();
                    return KeyOutcome::Took;
                }
                gdk::Key::Up | gdk::Key::KP_Up | gdk::Key::Down | gdk::Key::KP_Down => {
                    let by = if matches!(key, gdk::Key::Up | gdk::Key::KP_Up) {
                        -1
                    } else {
                        1
                    };
                    let n = self.entries.borrow().len();
                    if n > 0 && !self.waiting() {
                        let to = (self.selected.get() as i32 + by).rem_euclid(n as i32);
                        self.ui.select(to as usize);
                    }
                    return KeyOutcome::Took;
                }
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter | gdk::Key::Tab => {
                    // While the vault is indexing there is nothing to
                    // choose: close, and the key does what it always does.
                    if self.waiting() {
                        self.hide();
                        return KeyOutcome::Pass;
                    }
                    if key == gdk::Key::Tab {
                        self.tab();
                        return KeyOutcome::Took;
                    }
                    return if self.choose() {
                        KeyOutcome::Chose
                    } else {
                        KeyOutcome::Took
                    };
                }
                _ => {}
            }
        }
        // Shift makes `|` and `#` on most layouts; nothing else may be held.
        if !(mods - gdk::ModifierType::SHIFT_MASK).is_empty() {
            return KeyOutcome::Pass;
        }
        let Some((text, _)) = self.text_and_cursor() else {
            return KeyOutcome::Pass;
        };
        let cursor = self.entry.position().max(0) as usize;
        let took = match (key, key.to_unicode()) {
            (gdk::Key::BackSpace, _) if mods.is_empty() => match backspace_pair(&text, cursor) {
                Some(edit) => {
                    self.apply(&edit);
                    true
                }
                None => false,
            },
            (_, Some('[')) => match open_brackets(&text, cursor) {
                Some(edit) => {
                    self.dismissed.set(None);
                    self.apply(&edit);
                    true
                }
                None => false,
            },
            (_, Some(']')) => match step_over(&text, cursor) {
                Some(to) => {
                    self.entry.set_position(to as i32);
                    true
                }
                None => false,
            },
            (_, Some('|')) if self.is_open() => self.pipe(),
            (_, Some('#')) if self.is_open() => self.hash(),
            _ => false,
        };
        if took {
            KeyOutcome::Took
        } else {
            KeyOutcome::Pass
        }
    }
}

/// The autocomplete of one entry. Cheap to clone.
#[derive(Clone)]
pub struct EntryLinks(Rc<State>);

impl EntryLinks {
    /// For `entry`, with the popover parented to `parent` (an ancestor of
    /// the entry). `enabled` says whether links complete now; `on_click`
    /// runs after a click on a row wrote it.
    pub fn new(
        entry: &gtk::Entry,
        parent: &impl IsA<gtk::Widget>,
        host: Host,
        enabled: impl Fn() -> bool + 'static,
        on_click: impl Fn() + 'static,
    ) -> Self {
        let ui = LinkPopover::new();
        ui.popover.set_parent(parent);
        let links = Self(Rc::new(State {
            entry: entry.clone(),
            ui,
            host,
            entries: RefCell::default(),
            selected: Cell::new(0),
            key: RefCell::default(),
            dismissed: Cell::new(None),
            preedit: Cell::new(false),
            applying: Cell::new(false),
            enabled: Box::new(enabled),
            on_click: Box::new(on_click),
        }));
        links.connect();
        links
    }

    fn connect(&self) {
        let st = &self.0;
        let weak = Rc::downgrade(st);
        st.ui.list.connect_row_selected(move |_, row| {
            let (Some(st), Some(row)) = (weak.upgrade(), row) else {
                return;
            };
            let n = row.index().max(0) as usize;
            st.selected.set(n);
            // Focus stays in the entry, so the choice is announced (ED-16).
            let spoken = st.entries.borrow().get(n).map(Entry::spoken);
            if let Some(s) = spoken {
                st.ui
                    .popover
                    .announce(&s, gtk::AccessibleAnnouncementPriority::Medium);
            }
        });
        let weak = Rc::downgrade(st);
        st.ui.list.connect_row_activated(move |_, row| {
            let Some(st) = weak.upgrade() else { return };
            st.selected.set(row.index().max(0) as usize);
            st.entry.grab_focus_without_selecting();
            if st.choose() {
                (st.on_click)();
            }
        });
        // The entry says it has a list open.
        for (signal, open) in [("map", true), ("unmap", false)] {
            let entry = st.entry.downgrade();
            st.ui.popover.connect_local(signal, false, move |_| {
                if let Some(e) = entry.upgrade() {
                    e.update_state(&[gtk::accessible::State::Expanded(Some(open))]);
                }
                None
            });
        }
        // The list follows the cursor once it is open: leaving the link
        // closes it.
        let weak = Rc::downgrade(st);
        st.entry
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                if let Some(st) = weak.upgrade()
                    && st.is_open()
                {
                    st.update();
                }
            });
        if let Some(text) = st.entry.delegate().and_downcast::<gtk::Text>() {
            let weak = Rc::downgrade(st);
            text.connect_preedit_changed(move |_, preedit| {
                if let Some(st) = weak.upgrade() {
                    st.preedit.set(!preedit.is_empty());
                }
            });
        }
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(st);
        focus.connect_leave(move |_| {
            if let Some(st) = weak.upgrade() {
                st.hide();
            }
        });
        st.entry.add_controller(focus);
    }

    /// The user changed the entry's text: open, move or close the list.
    pub fn edited(&self) {
        self.0.update();
    }

    /// A key on the entry, before the entry and its owner see it.
    pub fn key(&self, key: gdk::Key, mods: gdk::ModifierType) -> KeyOutcome {
        self.0.key(key, mods)
    }

    /// The cursor is inside a `[[…` the list is for: other suggestions keep
    /// out of the way.
    pub fn in_link(&self) -> bool {
        self.0.link().is_some_and(|c| c.stage != Stage::Alias)
    }

    /// The list, for the entry's accessible relations.
    pub fn list(&self) -> gtk::ListBox {
        self.0.ui.list.clone()
    }

    /// For tests: the rows on show (as a screen reader reads them) and the
    /// selected one; `None` when the popover is closed.
    #[allow(dead_code)]
    pub fn rows(&self) -> Option<(Vec<String>, usize)> {
        let st = &self.0;
        st.is_open().then(|| {
            (
                st.entries.borrow().iter().map(Entry::spoken).collect(),
                st.selected.get(),
            )
        })
    }

    /// For tests: the popover, to screenshot.
    #[allow(dead_code)]
    pub fn popover(&self) -> gtk::Popover {
        self.0.ui.popover.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(text: &str, e: &TextEdit) -> (String, usize) {
        let mut chars: Vec<char> = text.chars().collect();
        chars.splice(e.from..e.to, e.text.chars());
        (chars.into_iter().collect(), e.cursor)
    }

    #[test]
    fn the_second_bracket_closes_the_link() {
        let e = open_brackets("See [", 5).unwrap();
        assert_eq!(applied("See [", &e), ("See [[]]".into(), 6));
        // Not after `[[`, nor before a `]]` already there, nor after one `[`
        // that isn't just before the cursor.
        assert_eq!(open_brackets("[[", 2), None);
        assert_eq!(open_brackets("[]]", 1), None);
        assert_eq!(open_brackets("a", 1), None);
        // Characters, not bytes.
        let e = open_brackets("é[", 2).unwrap();
        assert_eq!(applied("é[", &e), ("é[[]]".into(), 3));
    }

    #[test]
    fn a_bracket_steps_over_the_closer() {
        assert_eq!(step_over("[[a]]", 3), Some(4));
        assert_eq!(step_over("[[a]]", 4), Some(5));
        assert_eq!(step_over("[[a]] x", 5), None);
        assert_eq!(step_over("a]", 1), None);
    }

    #[test]
    fn backspace_in_empty_brackets_removes_both_pairs() {
        let e = backspace_pair("x [[]] y", 4).unwrap();
        assert_eq!(applied("x [[]] y", &e), ("x  y".into(), 2));
        assert_eq!(backspace_pair("[[a]]", 3), None);
    }

    #[test]
    fn a_choice_becomes_a_character_edit() {
        let text = "é [[Wee]]";
        let ctx = context(text, text.find("]]").unwrap()).unwrap();
        let s = splice_choice(&ctx, "Weekly review", None);
        let e = splice_edit(text, &s);
        assert_eq!(applied(text, &e), ("é [[Weekly review]]".into(), 19));
        // An open link gets its `]]`.
        let text = "[[Wee";
        let ctx = context(text, text.len()).unwrap();
        let e = splice_edit(text, &splice_choice(&ctx, "Weekly review", None));
        assert_eq!(applied(text, &e), ("[[Weekly review]]".into(), 17));
    }
}
