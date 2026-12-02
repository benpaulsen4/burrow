//! Writing helpers (spec ED-17, §20 "Decided while planning milestone 7"):
//! the editor's side. The rules are `burrow_core::edit`.
//!
//! - **Keys** come from the editor's capture-phase key controller, after
//!   the link popup (ED-16) has had them, so they reach Burrow before
//!   GtkTextView's and GtkSourceView's own handling (§14's binding audit):
//!   Enter continues a list or quote, Tab and Shift+Tab indent and outdent
//!   list items, and Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K, Ctrl+Shift+X (over
//!   GtkSourceView's `change-number`) and Ctrl+Shift+H format. A key a
//!   helper doesn't use goes on to GTK unchanged: Shift+Enter is a plain
//!   line break, Ctrl+Shift+Tab still moves to the note header (§20), Tab
//!   off a list inserts a tab, except on a code line, where Tab and
//!   Shift+Tab indent and outdent by four spaces (§20, 2026-12-01).
//!   Tables' keys go to `table_key` first (ED-14, `tables.rs`). An empty nested item's Enter outdents it (§20).
//! - **Paste:** a URL pasted over text selected on one line makes
//!   `[text](url)`; other text goes in as it is (its line breaks become the
//!   note's, FILE-01).
//! - Every helper's edit is one undo step, and only touches the text it is
//!   about (FILE-03).

use super::attach::Spot;
use super::{Inner, LiveEditor, to_pos};
use burrow_core::edit::{self, LineSplice, Marker, Splice};
use burrow_core::markdown::{ElementKind, Pos, Style};
use relm4::gtk::{self, gdk, glib, prelude::*};

/// How many lines around the cursor Tab and Shift+Tab look at to find the
/// item above and the sub-items below (a list longer than this still
/// indents; only the search is bounded).
const LIST_WINDOW: i32 = 400;

/// What the parser says about a line (ED-17: the text alone can't tell a
/// list item from a `- - -` rule or a line in a code block).
#[derive(Default)]
pub(super) struct LineKind {
    /// In a code block or the front matter: Enter and Tab are plain.
    pub(super) plain: bool,
    /// On a fenced block's code line (not a fence): that block's opening
    /// fence line. Tab and Shift+Tab indent by spaces there (B3).
    pub(super) code: Option<i32>,
    /// In a table (ED-14).
    pub(super) table: bool,
    /// In a quote or callout.
    quote: bool,
    /// The columns where list items' markers start (bullets, numbers and
    /// tasks).
    markers: Vec<i32>,
}

impl Inner {
    /// The text of line `line`, without its line break.
    pub(super) fn line_text(&self, line: i32) -> String {
        let start = self.iter(Pos::new(line, 0));
        if start.line() != line {
            return String::new();
        }
        let mut end = start;
        if !end.ends_line() {
            end.forward_to_line_end();
        }
        self.buffer.text(&start, &end, true).to_string()
    }

    /// What the model says about `line`. Re-parses first if an edit is
    /// waiting for one, so the model is the text's (docs/editor-notes.md).
    pub(super) fn line_kind(&self, line: i32) -> LineKind {
        self.reparse_if_stale();
        let st = self.state.borrow();
        let m = &st.model;
        let mut k = LineKind::default();
        if let Some(fm) = m.front_matter {
            k.plain |= fm.start.line <= line
                && (line < fm.end.line || (line == fm.end.line && fm.end.col > 0));
        }
        for si in st.index.styles(m, line, line) {
            let (style, r) = &m.styles[si];
            match style {
                Style::CodeBlock => k.plain = true,
                Style::Quote | Style::Callout(_) => k.quote = true,
                Style::ListMarker if r.start.line == line => k.markers.push(r.start.col),
                _ => {}
            }
        }
        for ei in st.index.elements(m, line, line) {
            let el = &m.elements[ei];
            if el.range.start.line > line || el.range.end.line < line {
                continue;
            }
            match el.kind {
                k2 if k2.is_code_block() => {
                    k.plain = true;
                    // A fenced block's line that isn't one of its fences.
                    if !el.markers.is_empty() && el.markers.iter().all(|f| f.start.line != line) {
                        k.code = Some(el.range.start.line);
                    }
                }
                ElementKind::Table => k.table = true,
                // A task item's marker is its element's start (no
                // `ListMarker` style).
                ElementKind::Task if el.range.start.line == line => {
                    k.markers.push(el.range.start.col)
                }
                _ => {}
            }
        }
        k
    }

    /// ED-17's keys, from the editor's capture-phase key controller (`code`
    /// is the event's hardware keycode, 0 if unknown). True: the key was
    /// taken.
    pub(super) fn writing_key(&self, key: gdk::Key, code: u32, mods: gdk::ModifierType) -> bool {
        use gdk::Key;
        use gdk::ModifierType as M;
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        // An input method's composition owns its keys until it commits.
        if !self.view.is_editable() || self.complete.composing() {
            return false;
        }
        // Tables (ED-14) take their keys first, ahead of the lists.
        if let Some(taken) = self.table_key(key, mods) {
            return taken;
        }
        let latin = self.latin_key(key, code);
        let format = if mods == M::CONTROL_MASK {
            match latin.to_lower() {
                Key::b => Some(Marker::Bold),
                Key::i => Some(Marker::Italic),
                Key::e => Some(Marker::Code),
                Key::k => Some(Marker::Link),
                _ => None,
            }
        } else if mods == M::CONTROL_MASK | M::SHIFT_MASK {
            match latin.to_lower() {
                Key::x => Some(Marker::Strike),
                Key::h => Some(Marker::Highlight),
                _ => None,
            }
        } else {
            None
        };
        if let Some(m) = format {
            self.format(m);
            // Taken even when nothing changes (a selection over several
            // lines): Ctrl+Shift+X would otherwise reach GtkSourceView's
            // `change-number`, which edits the text.
            return true;
        }
        let enter = matches!(key, Key::Return | Key::KP_Enter | Key::ISO_Enter) && mods.is_empty();
        let tab = matches!(key, Key::Tab | Key::KP_Tab | Key::ISO_Left_Tab)
            && (mods.is_empty() || mods == M::SHIFT_MASK);
        let back = key == Key::ISO_Left_Tab || mods == M::SHIFT_MASK;
        // A callout's header: Enter and Tab go to the body (ED-15, §20).
        if (enter || (tab && !back)) && self.callout_header_next() {
            return true;
        }
        if enter {
            self.continue_block()
        } else if tab {
            self.indent_code(back) || self.indent_items(back)
        } else {
            false
        }
    }

    /// Enter (ED-17, §20): continue the list item or quote on the cursor's
    /// line, or end it when it's empty. False: a plain line break.
    fn continue_block(&self) -> bool {
        let b = &self.buffer;
        if b.has_selection() {
            return false;
        }
        let cur = b.iter_at_mark(&b.get_insert());
        let line = cur.line();
        let text = self.line_text(line);
        let col = cur.line_index() as usize;
        // The text alone first: a plain line costs nothing more.
        let Some(e) = edit::on_enter(&text, col) else {
            return false;
        };
        let kind = self.line_kind(line);
        if kind.plain || kind.table {
            return false;
        }
        let p = edit::prefix(&text);
        let ours = match p.item {
            Some(it) => kind.markers.contains(&(it.marker as i32)),
            None => kind.quote,
        };
        if !ours {
            return false;
        }
        // Ben, 2026-11-29: an empty nested item outdents one level, and an
        // empty `>` line in a nested quote drops one `>`. The item's case
        // needs the lines above, for its parent.
        let nested_empty = match p.item {
            Some(it) => text[it.content..].trim().is_empty() && it.marker > p.quote,
            None => p.depth > 1 && text[p.quote..].trim().is_empty(),
        };
        // A new ordered item renumbers the items after it (Ben, 2026-12-01):
        // those need the lines below.
        let ordered_new = e.text.contains('\n')
            && matches!(
                p.item,
                Some(edit::Item {
                    kind: edit::ItemKind::Ordered { .. },
                    ..
                })
            );
        if !nested_empty && !ordered_new {
            self.splice_line(line, &e);
            return true;
        }
        let (lo, owned) = self.lines_around(line, line);
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        match edit::on_enter_in(&lines, (line - lo) as usize, col) {
            Some(splices) => {
                // One undo step; the cursor goes after the new line's
                // marker, as `splice_line` puts it, last to first.
                self.buffer.begin_user_action();
                for sp in splices.iter().rev() {
                    if lo + sp.line as i32 == line && sp.text.contains('\n') {
                        let e = Splice {
                            range: sp.range.clone(),
                            text: sp.text.clone(),
                        };
                        self.splice_line(line, &e);
                    } else {
                        self.splice_lines(lo, std::slice::from_ref(sp));
                    }
                }
                self.buffer.end_user_action();
                true
            }
            None => false,
        }
    }

    /// The lines `first - LIST_WINDOW ..= last + LIST_WINDOW` (clamped to
    /// the note), and the first one's number.
    fn lines_around(&self, first: i32, last: i32) -> (i32, Vec<String>) {
        let lo = (first - LIST_WINDOW).max(0);
        let hi = (last + LIST_WINDOW).min(self.buffer.line_count() - 1);
        (lo, (lo..=hi).map(|l| self.line_text(l)).collect())
    }

    /// Table keys (ED-14, §14), called first for every key. `Some(taken)`:
    /// the key is Tab, Shift+Tab, Enter, Ctrl+Shift+Enter or Esc on a table
    /// line (`tables.rs` does it; other modifiers go on to GTK), and the
    /// list keys don't see it; `None`: not a table key. A line without a
    /// `|` isn't taken as a table's, so other lines don't re-parse here.
    fn table_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> Option<bool> {
        use gdk::Key;
        if !matches!(
            key,
            Key::Tab
                | Key::KP_Tab
                | Key::ISO_Left_Tab
                | Key::Return
                | Key::KP_Enter
                | Key::ISO_Enter
                | Key::Escape
        ) {
            return None;
        }
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        if !self.line_text(line).contains('|') {
            return None;
        }
        let span = self.table_at_cursor()?;
        Some(self.table_command(key, mods, span))
    }

    /// The key a formatting shortcut means: on a layout whose letters
    /// aren't Latin (Cyrillic, Greek…), the key in the same place on the
    /// first layout, as GTK's own accelerators fall back to (ED-17).
    pub(super) fn latin_key(&self, key: gdk::Key, code: u32) -> gdk::Key {
        if code == 0 || key.to_unicode().is_none_or(|c| c.is_ascii()) {
            return key;
        }
        self.view
            .display()
            .translate_key(code, gdk::ModifierType::empty(), 0)
            .map_or(key, |(k, ..)| k)
    }

    /// Replace `e.range` of `line` with `e.text` as one undo step, the
    /// cursor after it.
    fn splice_line(&self, line: i32, e: &Splice) {
        let b = &self.buffer;
        b.begin_user_action();
        let mut s = self.iter(Pos::new(line, e.range.start as i32));
        let mut end = self.iter(Pos::new(line, e.range.end as i32));
        if s != end {
            b.delete(&mut s, &mut end);
        }
        // A mark, because the line-ending handler re-inserts converted
        // text (FILE-01).
        let after = b.create_mark(None, &s, false);
        b.insert(&mut s, &e.text);
        b.place_cursor(&b.iter_at_mark(&after));
        b.delete_mark(&after);
        b.end_user_action();
        self.view.scroll_mark_onscreen(&b.get_insert());
    }

    /// Tab and Shift+Tab (ED-17, §20 "Decided at milestone 2's
    /// checklist"): indent or outdent the list items on the cursor's or the
    /// selection's lines. False: not a list item, so GTK's own Tab (a tab
    /// character) or Shift+Tab (unindent) runs.
    fn indent_items(&self, back: bool) -> bool {
        let b = &self.buffer;
        let (s, e) = b.selection_bounds().unwrap_or_else(|| {
            let i = b.iter_at_mark(&b.get_insert());
            (i, i)
        });
        let first = s.line();
        // A selection that ends at the start of a line (a triple click)
        // doesn't take that line.
        let last = if e.line() > first && e.line_index() == 0 {
            e.line() - 1
        } else {
            e.line()
        };
        let kind = self.line_kind(first);
        if kind.plain || kind.table {
            return false;
        }
        let text = self.line_text(first);
        match edit::prefix(&text).item {
            Some(it) if kind.markers.contains(&(it.marker as i32)) => {}
            _ => return false,
        }
        let (lo, owned) = self.lines_around(first, last);
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        let (f, l) = ((first - lo) as usize, (last - lo) as usize);
        let splices = if back {
            edit::outdent(&lines, f, l)
        } else {
            edit::indent(&lines, f, l)
        };
        let Some(splices) = splices else {
            return false;
        };
        self.splice_lines(lo, &splices);
        true
    }

    /// Tab and Shift+Tab on code lines (Ben, 2026-12-01: B3): Tab puts
    /// four spaces at the cursor (over a selection on one line), or before
    /// each selected line; Shift+Tab takes up to four leading spaces (or a
    /// tab) off the cursor's or each selected line. False: not code.
    fn indent_code(&self, back: bool) -> bool {
        use burrow_core::code_keys;
        let b = &self.buffer;
        let (s, e) = b.selection_bounds().unwrap_or_else(|| {
            let i = b.iter_at_mark(&b.get_insert());
            (i, i)
        });
        let first = s.line();
        let last = if e.line() > first && e.line_index() == 0 {
            e.line() - 1
        } else {
            e.line()
        };
        let Some(fence) = self.line_kind(first).code else {
            return false;
        };
        // Both ends in the same block, so only its code lines move: never
        // a fence, or prose between two blocks (review I1, Minor 1).
        if last != first && self.line_kind(last).code != Some(fence) {
            return false;
        }
        let fence_text = self.line_text(fence);
        // A block in a list item or quote: its prefix stays (review I1).
        let prefix = |text: &str| code_keys::prefix_len(&fence_text, text);
        if !back && s.line() == e.line() {
            // At the cursor, or over a selection on one line, but never
            // inside the container's prefix.
            let p = prefix(&self.line_text(first));
            let (a, z) = (s.line_index() as usize, e.line_index() as usize);
            self.splice_line(
                first,
                &edit::Splice {
                    range: a.max(p)..z.max(p),
                    text: code_keys::CODE_INDENT.into(),
                },
            );
            return true;
        }
        // Several lines (a selection running onto the next line's start
        // indents its one line, as editors do), or Shift+Tab.
        let owned: Vec<String> = (first..=last).map(|l| self.line_text(l)).collect();
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        let prefixes: Vec<usize> = lines.iter().map(|l| prefix(l)).collect();
        let splices = if back {
            code_keys::outdent(&lines, &prefixes)
        } else {
            code_keys::indent(&lines, &prefixes)
        };
        self.splice_lines(first, &splices);
        // Taken even when nothing changes: GTK's Shift+Tab would act on
        // its own.
        true
    }

    /// Apply `splices` (lines counted from `base`) as one undo step. The
    /// cursor and selection move with the text they are in.
    pub(super) fn splice_lines(&self, base: i32, splices: &[LineSplice]) {
        if splices.is_empty() {
            return;
        }
        let b = &self.buffer;
        b.begin_user_action();
        for sp in splices.iter().rev() {
            let line = base + sp.line as i32;
            let mut s = self.iter(Pos::new(line, sp.range.start as i32));
            let mut e = self.iter(Pos::new(line, sp.range.end as i32));
            if s != e {
                b.delete(&mut s, &mut e);
            }
            if !sp.text.is_empty() {
                b.insert(&mut s, &sp.text);
            }
        }
        b.end_user_action();
    }

    /// A formatting key (ED-17, §20): wrap the selection, or insert the
    /// markers at the cursor, or take them off again, as one undo step. A
    /// selection over several lines is left alone.
    fn format(&self, marker: Marker) {
        let b = &self.buffer;
        let (s, mut e) = b.selection_bounds().unwrap_or_else(|| {
            let i = b.iter_at_mark(&b.get_insert());
            (i, i)
        });
        // A triple-click selection ends at the next line's start.
        if e.line() == s.line() + 1 && e.line_index() == 0 {
            e = s;
            if !e.ends_line() {
                e.forward_to_line_end();
            }
        }
        if s.line() != e.line() {
            return;
        }
        let line = s.line();
        let text = self.line_text(line);
        let sel = s.line_index() as usize..e.line_index() as usize;
        let w = edit::wrap(&text, sel, marker);
        b.begin_user_action();
        for sp in w.splices.iter().rev() {
            let mut a = self.iter(Pos::new(line, sp.range.start as i32));
            let mut z = self.iter(Pos::new(line, sp.range.end as i32));
            if a != z {
                b.delete(&mut a, &mut z);
            }
            if !sp.text.is_empty() {
                b.insert(&mut a, &sp.text);
            }
        }
        b.select_range(
            &self.iter(Pos::new(line, w.selection.end as i32)),
            &self.iter(Pos::new(line, w.selection.start as i32)),
        );
        b.end_user_action();
        self.view.scroll_mark_onscreen(&b.get_insert());
    }

    /// Ctrl+V over text selected on one line (ED-17): read the clipboard's
    /// text, and make a link if it is a URL. False: GTK's paste (no
    /// selection, a selection over several lines, or no text offered).
    pub(super) fn paste_over_selection(&self) -> bool {
        if !self.view.is_editable() {
            return false;
        }
        let b = &self.buffer;
        let Some((s, e)) = b.selection_bounds() else {
            return false;
        };
        if s.line() != e.line() {
            return false;
        }
        let cb = self.view.clipboard();
        let formats = cb.formats();
        let text = formats.contains_type(glib::Type::STRING)
            || formats.contain_mime_type("text/plain")
            || formats.contain_mime_type("text/plain;charset=utf-8");
        if !text {
            return false;
        }
        let spot = self.cursor_spot(true);
        self.paste_text_at(cb, spot);
        true
    }

    /// Paste the clipboard's text at `spot` (replacing what it covers), as
    /// GTK would, except that a URL over selected text makes
    /// `[text](url)` (ED-17). Outside code and front matter only: there a
    /// link is text.
    pub(super) fn paste_text_at(&self, cb: gdk::Clipboard, spot: Spot) {
        let w = self.weak();
        glib::spawn_future_local(async move {
            let text = cb.read_text_future().await;
            let Some(i) = w.upgrade() else { return };
            if let Ok(Some(text)) = text
                && i.view.is_editable()
            {
                i.put_pasted(&spot, &text);
            }
            i.drop_spot(&spot);
        });
    }

    /// After a load or reload (§20) the spot is the cursor, covering
    /// nothing: the text goes in there, deleting nothing.
    fn put_pasted(&self, spot: &Spot, text: &str) {
        let b = &self.buffer;
        // The model is the text's before the iterators are taken.
        self.reparse_if_stale();
        let (mut s, mut e, _) = self.spot_range(spot);
        let selected = b.text(&s, &e, true);
        // Code and front matter (YAML, §20) take a URL as plain text.
        let at = to_pos(&s);
        let link = (s.line() == e.line() && !self.in_code(at) && !self.line_kind(at.line).plain)
            .then(|| edit::paste_link(&selected, text))
            .flatten();
        b.begin_user_action();
        if s != e {
            b.delete(&mut s, &mut e);
        }
        let after = b.create_mark(None, &s, false);
        b.insert(&mut s, link.as_deref().unwrap_or(text));
        b.place_cursor(&b.iter_at_mark(&after));
        b.delete_mark(&after);
        b.end_user_action();
        self.view.scroll_mark_onscreen(&b.get_insert());
    }
}

impl LiveEditor {
    /// For tests: what the editor's key controller does with a writing key
    /// (ED-17). True: the key was taken.
    pub fn writing_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        self.inner.writing_key(key, 0, mods)
    }

    /// For tests: as `writing_key`, with the event's hardware keycode.
    pub fn writing_key_code(&self, key: gdk::Key, code: u32, mods: gdk::ModifierType) -> bool {
        self.inner.writing_key(key, code, mods)
    }
}
