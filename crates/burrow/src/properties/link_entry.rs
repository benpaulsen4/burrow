//! Wikilink autocomplete in a property value's entry (ED-16): typing `[[`
//! in a Text value or a List's chip entry opens the editor's own popover
//! (`editor/complete.rs`: the same rows, ranking, headings after `#`,
//! aliases, "Create note …" and hint footer), pointed at the entry. Focus
//! stays in the entry: its owner sends the keys here first. The keys, the
//! bracket rules and the choices are the editor's controller (`Links`),
//! over the entry's text: Tab completes in place, Enter writes the choice
//! and closes, Esc closes. `[[` gets its `]]`, `]` steps over only that
//! `]]` (§20), and Backspace between the two pairs removes both.
//!
//! What the cursor is in is worked out from the entry's text alone
//! (`complete::context`), as the editor does from its cursor's line.

use super::Host;
pub use crate::editor::complete::KeyOutcome;
use crate::editor::complete::{
    Context, LinkMark, LinkText, Links, Source, Stage, context, vault_entries,
};
use crate::ui::keys::Preedit;
use crate::ui::suggest::Entry;
use relm4::gtk::{self, gdk, prelude::*};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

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

/// Replacing bytes `range` of `text` with `insert` and putting the cursor
/// at byte `cursor` after it, as a character edit.
pub fn char_edit(text: &str, range: Range<usize>, insert: &str, cursor: usize) -> TextEdit {
    let mut new = text.to_string();
    new.replace_range(range.clone(), insert);
    TextEdit {
        from: chars_in(&text[..range.start]),
        to: chars_in(&text[..range.end]),
        text: insert.to_string(),
        cursor: chars_in(&new[..cursor.min(new.len())]),
    }
}

/// A mark in an entry's text, in characters: counted from the start
/// (left gravity) or from the end (right gravity). Edits are made at the
/// cursor, and `Links` drops its marks once the cursor leaves the link
/// they are for, so the count holds while the mark is kept.
#[derive(Clone, Copy, Debug)]
pub enum EntryMark {
    FromStart(usize),
    FromEnd(usize),
}

impl LinkMark for EntryMark {
    fn delete(self) {}
}

struct State {
    entry: gtk::Entry,
    links: Links<EntryMark>,
    host: Host,
    /// An input method is composing: its keys are its own. The entry's one
    /// tracker, shared with whatever else reads its keys.
    preedit: Preedit,
    /// `replace` is editing the text: `update` waits until it is done.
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
        self.links.dispose();
    }
}

/// The entry's text for the controller: one line, its whole text.
impl LinkText for State {
    type Mark = EntryMark;

    fn completes(&self) -> bool {
        (self.enabled)() && !self.preedit.composing()
    }

    fn editable(&self) -> bool {
        self.entry.is_editable()
    }

    fn cursor_line(&self) -> Option<(String, usize)> {
        if self.entry.selection_bounds().is_some() {
            return None;
        }
        let text = self.entry.text().to_string();
        let at = byte_at(&text, self.entry.position().max(0) as usize);
        Some((text, at))
    }

    fn list_link(&self) -> Option<Context> {
        self.link()
    }

    /// The delete and the insert each fire `changed` (and the cursor
    /// moves): the list isn't asked about the text in between, which would
    /// query the vault and pop the popover up and down mid-edit.
    fn replace(&self, range: Range<usize>, text: &str, cursor: usize) {
        let edit = char_edit(&self.entry.text(), range, text, cursor);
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

    fn set_cursor(&self, col: usize) {
        let text = self.entry.text();
        self.entry
            .set_position(chars_in(&text[..col.min(text.len())]) as i32);
    }

    fn mark(&self, col: usize, left: bool) -> EntryMark {
        let text = self.entry.text();
        let col = col.min(text.len());
        if left {
            EntryMark::FromStart(chars_in(&text[..col]))
        } else {
            EntryMark::FromEnd(chars_in(&text[col..]))
        }
    }

    fn mark_col(&self, mark: &EntryMark) -> Option<usize> {
        let text = self.entry.text();
        let n = chars_in(&text);
        let at = match *mark {
            EntryMark::FromStart(i) => i,
            EntryMark::FromEnd(i) => n.checked_sub(i)?,
        };
        (at <= n).then(|| byte_at(&text, at))
    }

    fn move_mark(&self, mark: &mut EntryMark, col: usize) {
        *mark = self.mark(col, matches!(mark, EntryMark::FromStart(_)));
    }

    fn code_at(&self, _col: usize) -> bool {
        false
    }

    /// The entry's start, under its text.
    fn anchor(&self) -> Option<gdk::Rectangle> {
        let b = self
            .entry
            .compute_bounds(&self.links.ui.popover.parent()?)?;
        Some(gdk::Rectangle::new(
            b.x() as i32,
            b.y() as i32,
            1,
            b.height() as i32,
        ))
    }

    fn with_source<R>(&self, f: impl FnOnce(&Source) -> R) -> Option<R> {
        self.host.lookup().map(|l| f(&l.links))
    }

    fn close(&self) {
        self.links.close();
    }
}

impl State {
    fn link(&self) -> Option<Context> {
        if !(self.enabled)() || self.preedit.composing() {
            return None;
        }
        let (text, at) = self.cursor_line()?;
        context(&text, at)
    }

    /// Re-read the link the cursor is in and show, move or hide the list.
    fn update(&self) {
        if self.applying.get() {
            return;
        }
        self.links.keep_closer(self);
        let Some(ctx) = self.link() else {
            self.links.forget_dismissed();
            self.links.hide();
            return;
        };
        if ctx.stage == Stage::Alias || self.links.dismissed_at(self, &ctx) {
            self.links.hide();
            return;
        }
        self.links.forget_dismissed();
        self.links.show(self, &ctx, || self.entries_for(&ctx));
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
}

/// The autocomplete of one entry. Cheap to clone.
#[derive(Clone)]
pub struct EntryLinks(Rc<State>);

impl EntryLinks {
    /// For `entry`, whose input method `preedit` tracks, with the popover
    /// parented to `parent` (an ancestor of the entry). `enabled` says
    /// whether links complete now; `on_click` runs after a click on a row
    /// wrote it.
    pub fn new(
        entry: &gtk::Entry,
        preedit: Preedit,
        parent: &impl IsA<gtk::Widget>,
        host: Host,
        enabled: impl Fn() -> bool + 'static,
        on_click: impl Fn() + 'static,
    ) -> Self {
        let links = Self(Rc::new(State {
            entry: entry.clone(),
            links: Links::new(parent),
            host,
            preedit,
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
        st.links.ui.list.connect_row_selected(move |_, row| {
            if let (Some(st), Some(row)) = (weak.upgrade(), row) {
                st.links.row_selected(row.index().max(0) as usize);
            }
        });
        let weak = Rc::downgrade(st);
        st.links.ui.list.connect_row_activated(move |_, row| {
            let Some(st) = weak.upgrade() else { return };
            st.entry.grab_focus_without_selecting();
            if st.links.row_activated(&*st, row.index().max(0) as usize) {
                (st.on_click)();
            }
        });
        // The entry says it has a list open.
        st.links.expand_on(&st.entry);
        // The list follows the cursor once it is open: leaving the link
        // closes it. The `]]` that `[[` added is only stepped over while
        // the cursor is in its link, or at it.
        let weak = Rc::downgrade(st);
        st.entry
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                let Some(st) = weak.upgrade() else { return };
                if st.applying.get() {
                    return;
                }
                if st.links.is_open() {
                    st.update();
                } else {
                    st.links.keep_closer(&*st);
                }
            });
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(st);
        focus.connect_leave(move |_| {
            if let Some(st) = weak.upgrade() {
                st.links.close();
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
        self.0.links.key(&*self.0, key, mods)
    }

    /// The cursor is inside a `[[…` the list is for: other suggestions keep
    /// out of the way.
    pub fn in_link(&self) -> bool {
        self.0.link().is_some_and(|c| c.stage != Stage::Alias)
    }

    /// The list, for the entry's accessible relations.
    pub fn list(&self) -> gtk::ListBox {
        self.0.links.ui.list.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::complete::splice_choice;

    fn applied(text: &str, e: &TextEdit) -> (String, usize) {
        let mut chars: Vec<char> = text.chars().collect();
        chars.splice(e.from..e.to, e.text.chars());
        (chars.into_iter().collect(), e.cursor)
    }

    fn fill_edit(text: &str, s: &crate::editor::complete::Fill) -> TextEdit {
        char_edit(text, s.splice.range.clone(), &s.splice.text, s.cursor)
    }

    #[test]
    fn a_choice_becomes_a_character_edit() {
        let text = "é [[Wee]]";
        let ctx = context(text, text.find("]]").unwrap()).unwrap();
        let s = splice_choice(&ctx, "Weekly review", None);
        let e = fill_edit(text, &s);
        assert_eq!(applied(text, &e), ("é [[Weekly review]]".into(), 19));
        // An open link gets its `]]`.
        let text = "[[Wee";
        let ctx = context(text, text.len()).unwrap();
        let e = fill_edit(text, &splice_choice(&ctx, "Weekly review", None));
        assert_eq!(applied(text, &e), ("[[Weekly review]]".into(), 17));
    }

    #[test]
    fn a_bracket_pair_becomes_a_character_edit() {
        // `[]]` after `é[`: byte column 3 is character 2.
        let e = char_edit("é[", 3..3, "[]]", 4);
        assert_eq!(applied("é[", &e), ("é[[]]".into(), 3));
        let e = char_edit("x [[]] y", 2..6, "", 2);
        assert_eq!(applied("x [[]] y", &e), ("x  y".into(), 2));
    }
}
