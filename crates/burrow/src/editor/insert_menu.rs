//! The insert menu (spec ED-13, board B5): the editor's side. The items,
//! the filter and the blocks' text are `burrow_core::insert`.
//!
//! - **Opening:** `/` typed on a blank line (outside code, a table and the
//!   front matter; an unclosed fence's code runs on to the note's empty
//!   last line) opens it under the `/`, and what is typed after the `/`
//!   filters it. Ctrl+/ (over GtkTextView's `select-all`, §14) and the main
//!   menu's Insert… open it at the cursor, with nothing to filter: the
//!   block goes in place of a blank line, or on a new line after a line
//!   with text. In a code block, a table or the front matter they open
//!   nothing (an error bell): a block can't go there.
//! - **Keys:** the editor keeps the focus. While the menu shows, Up and
//!   Down (wrapping), Enter and Esc go to it from the editor's
//!   capture-phase key controller (`Inner::editor_key`), first among its
//!   keys. After a `/`, typing and Backspace edit the `/query` as text,
//!   and the menu follows it; it closes when the `/` goes, or the cursor
//!   leaves the `/query`. Opened from Ctrl+/ or Insert…, any other key
//!   closes it and goes on, as the Callout Type picker does.
//! - **Choosing** replaces the `/query` with the block, as one undo step
//!   (the table, callout and image helpers' own edits included). Esc, a
//!   click elsewhere, focus leaving and a load close it, changing nothing
//!   (FILE-03). With nothing matching it shows "No matches": Enter then
//!   closes it and makes a line break as usual.
//! - **Image…** opens a file chooser (images first, all files as a second
//!   filter, §20) and attaches the chosen files as ED-18 does (copied in
//!   from outside the vault, linked in place inside it). The links are a
//!   block like the menu's others (§20): they replace the `/query`, placed
//!   with ED-13's blank lines. Cancelled, the text stays as it was.

use super::attach::Spot;
use super::callout::kind_label;
use super::view::callout_icon;
use super::{Inner, LiveEditor, to_pos};
use crate::i18n::{gettext, gettext_f};
use crate::ui::suggest::highlight;
use burrow_core::callout::KINDS;
use burrow_core::insert::{self, Group, Item};
use burrow_core::markdown::Pos;
use relm4::gtk::{self, gdk, gio, glib, prelude::*};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::view;
use std::cell::{Cell, RefCell};

/// An open menu.
struct Session {
    /// Opened by a typed `/`: a mark just before it. Left gravity, so the
    /// `/` typed at it goes after it. `None`: opened by Ctrl+/ or Insert….
    slash: Option<gtk::TextMark>,
    /// The `/` hasn't reached the text yet (an input method can commit it
    /// after the key is handled).
    waiting: bool,
    /// What the rows were made for (`None`: not made yet).
    query: Option<String>,
}

pub(super) struct InsertMenu {
    popover: gtk::Popover,
    scroller: gtk::ScrolledWindow,
    list: gtk::ListBox,
    /// "Type to filter": only after a `/`.
    filter_hint: gtk::Box,
    session: RefCell<Option<Session>>,
    /// Every row the menu can show, made once: B5's ten items, with the
    /// four callout types after Callout. A query shows, hides and
    /// re-highlights them.
    rows: Vec<MenuRow>,
    /// "No matches", shown while nothing matches.
    none: gtk::ListBoxRow,
    /// The rows on show, as indices into `rows`, in order. Empty while "No
    /// matches" shows.
    shown: RefCell<Vec<usize>>,
    /// An idle update is queued.
    pending: Cell<bool>,
    /// Tests: what the next Image… gets instead of a file chooser.
    picks: RefCell<Option<Vec<gio::File>>>,
}

/// An item's label in the menu.
pub(super) fn item_label(item: Item) -> String {
    match item {
        // Translators: insert menu items (board B5).
        Item::Heading => gettext("Heading"),
        Item::BulletedList => gettext("Bulleted List"),
        Item::NumberedList => gettext("Numbered List"),
        Item::TaskList => gettext("Task List"),
        Item::Quote => gettext("Quote"),
        Item::Table => gettext("Table"),
        Item::Callout(None) => gettext("Callout"),
        // Translators: an insert menu item offered when a callout type's
        // name is typed after "/"; {type} is the type ("Warning Callout").
        Item::Callout(Some(k)) => gettext_f("{type} Callout", &[("type", &kind_label(k))]),
        Item::CodeBlock => gettext("Code Block"),
        Item::Divider => gettext("Divider"),
        Item::Image => gettext("Image…"),
    }
}

/// An item's icon (B5). Burrow's own where Adwaita has none.
fn item_icon(item: Item) -> &'static str {
    match item {
        Item::Heading => "burrow-insert-heading-symbolic",
        Item::BulletedList => "view-list-bullet-symbolic",
        Item::NumberedList => "view-list-ordered-symbolic",
        Item::TaskList => "checkbox-checked-symbolic",
        Item::Quote => "burrow-insert-quote-symbolic",
        Item::Table => "burrow-insert-table-symbolic",
        // B5's triangle for Callout; a type offered by the filter has the
        // editor's icon for it, in its colour (ED-07).
        Item::Callout(None) => "dialog-warning-symbolic",
        Item::Callout(Some(k)) => callout_icon(k),
        Item::CodeBlock => "burrow-insert-code-symbolic",
        Item::Divider => "burrow-insert-divider-symbolic",
        Item::Image => "image-x-generic-symbolic",
    }
}

fn group_name(group: Group) -> &'static str {
    match group {
        Group::Text => "text",
        Group::Blocks => "blocks",
    }
}

/// B5's menu: the rows (made per query) and the key hints.
#[expect(
    clippy::disallowed_methods,
    reason = "the popover's offset has x 0 and only drops it clear of the line (spec 6.1); popover_anchor owns the x"
)]
fn menu() -> (gtk::Popover, gtk::ScrolledWindow, gtk::ListBox, gtk::Box) {
    view! {
        popover = gtk::Popover {
            // The editor keeps the focus and the keys; the menu only shows
            // (ED-13, as the link popup, ED-16).
            set_autohide: false,
            set_focusable: false,
            set_position: gtk::PositionType::Bottom,
            set_halign: gtk::Align::Start,
            set_offset: (0, 4),
            add_css_class: "insert-menu",

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_width_request: 286,

                #[name = "scroller"]
                gtk::ScrolledWindow {
                    set_hscrollbar_policy: gtk::PolicyType::Never,
                    set_propagate_natural_height: true,
                    set_max_content_height: 440,

                    #[name = "list"]
                    gtk::ListBox {
                        set_selection_mode: gtk::SelectionMode::Browse,
                        set_focusable: false,
                        add_css_class: "navigation-sidebar",
                        update_property: &[gtk::accessible::Property::Label(&gettext("Insert"))],
                    },
                },

                gtk::Box {
                    add_css_class: "complete-hints",
                    set_spacing: 12,

                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: "↑↓",
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Choose"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Enter"),
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Insert"),
                            add_css_class: "dim-label",
                        },
                    },
                    #[name = "filter_hint"]
                    gtk::Box {
                        gtk::Label {
                            set_label: &gettext("Type to filter"),
                            add_css_class: "dim-label",
                        },
                    },
                },
            }
        }
    }
    // A group's caption heads its first row; a rule goes above the second
    // group's (B5).
    list.set_header_func(|row, before| {
        // Item rows are named by group; "No matches" has GTK's default
        // name, and no caption.
        let group = row.widget_name();
        let grouped = group == group_name(Group::Text) || group == group_name(Group::Blocks);
        let same = before.is_some_and(|b| b.widget_name() == group);
        if !grouped || same {
            row.set_header(None::<&gtk::Widget>);
            return;
        }
        let caption = if group == group_name(Group::Text) {
            // Translators: the insert menu's group captions (board B5): the
            // text blocks (heading, lists, quote), then the other blocks.
            gettext("Text")
        } else {
            gettext("Blocks")
        };
        view! {
            header = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                add_css_class: "insert-group",

                gtk::Separator {
                    set_visible: before.is_some(),
                },
                gtk::Label {
                    set_label: &caption,
                    set_xalign: 0.0,
                    add_css_class: "caption-heading",
                    add_css_class: "dim-label",
                },
            }
        }
        row.set_header(Some(&header));
    });
    (popover, scroller, list, filter_hint)
}

/// One of the menu's rows, and its label (re-highlighted per query).
struct MenuRow {
    item: Item,
    row: gtk::ListBoxRow,
    label: gtk::Label,
}

/// Every item the menu can show, in its order: the callout types the
/// filter offers come after Callout (`insert::filter`).
fn all_items() -> Vec<Item> {
    let mut items = Vec::with_capacity(insert::ITEMS.len() + KINDS.len());
    for item in insert::ITEMS {
        items.push(item);
        if item == Item::Callout(None) {
            items.extend(KINDS.iter().map(|k| Item::Callout(Some(*k))));
        }
    }
    items
}

/// An item's row: its icon, its label and its Markdown shortcut.
fn row(item: Item) -> MenuRow {
    let label = item_label(item);
    let shortcut = item.shortcut();
    view! {
        row = gtk::ListBoxRow {
            set_focusable: false,
            set_widget_name: group_name(item.group()),

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 12,

                #[name = "icon"]
                gtk::Image {
                    set_icon_name: Some(item_icon(item)),
                },
                #[name = "text"]
                gtk::Label {
                    set_label: &label,
                    set_xalign: 0.0,
                    set_hexpand: true,
                },
                gtk::Label {
                    set_label: shortcut,
                    set_visible: !shortcut.is_empty(),
                    add_css_class: "dim-label",
                    add_css_class: "shortcut",
                },
            },
        }
    }
    if let Item::Callout(Some(k)) = item {
        icon.add_css_class(&format!("callout-{}", k.name()));
    }
    row.update_property(&[gtk::accessible::Property::Label(&label)]);
    MenuRow {
        item,
        row,
        label: text,
    }
}

/// The row that says nothing matches what is typed: it can't be chosen.
fn no_matches() -> gtk::ListBoxRow {
    view! {
        row = gtk::ListBoxRow {
            set_focusable: false,
            set_activatable: false,
            set_selectable: false,
            set_visible: false,

            #[wrap(Some)]
            set_child = &gtk::Label {
                set_label: &gettext("No matches"),
                set_xalign: 0.0,
                add_css_class: "dim-label",
            },
        }
    }
    row
}

/// A key that only modifies others: it leaves the menu open.
fn is_modifier(key: gdk::Key) -> bool {
    use gdk::Key as K;
    matches!(
        key,
        K::Shift_L
            | K::Shift_R
            | K::Control_L
            | K::Control_R
            | K::Alt_L
            | K::Alt_R
            | K::Meta_L
            | K::Meta_R
            | K::Super_L
            | K::Super_R
            | K::ISO_Level3_Shift
            | K::Caps_Lock
            | K::Num_Lock
    )
}

impl InsertMenu {
    /// The menu is parented to `view`, as the link popup is.
    pub(super) fn new(view: &gtk::TextView) -> Self {
        let (popover, scroller, list, filter_hint) = menu();
        popover.set_parent(view);
        let rows: Vec<MenuRow> = all_items().into_iter().map(row).collect();
        for r in &rows {
            list.append(&r.row);
        }
        let none = no_matches();
        list.append(&none);
        Self {
            popover,
            scroller,
            list,
            filter_hint,
            session: RefCell::new(None),
            rows,
            none,
            shown: RefCell::default(),
            pending: Cell::new(false),
            picks: RefCell::new(None),
        }
    }

    /// Before the view goes: a popover left parented to it would warn.
    pub(super) fn dispose(&self) {
        self.close();
        self.popover.unparent();
    }

    pub(super) fn popover(&self) -> &gtk::Popover {
        &self.popover
    }

    pub(super) fn is_open(&self) -> bool {
        self.session.borrow().is_some()
    }

    /// Close without a choice: nothing changes.
    fn close(&self) {
        let s = self.session.borrow_mut().take();
        if let Some(m) = s.and_then(|s| s.slash)
            && !m.is_deleted()
            && let Some(b) = m.buffer()
        {
            b.delete_mark(&m);
        }
        self.popover.popdown();
    }

    /// Where `row` is among the rows on show.
    fn position(&self, row: &gtk::ListBoxRow) -> Option<usize> {
        let r = self.rows.iter().position(|r| &r.row == row)?;
        self.shown.borrow().iter().position(|s| *s == r)
    }

    /// The item of the row `at` on show.
    fn item(&self, at: usize) -> Option<Item> {
        self.shown.borrow().get(at).map(|r| self.rows[*r].item)
    }

    /// The selected row's place among the rows on show, if one can be
    /// chosen.
    fn selected(&self) -> Option<usize> {
        self.position(&self.list.selected_row()?)
    }

    /// Select the row `at` on show, and scroll the list to it.
    fn select(&self, at: usize) {
        let Some(r) = self.shown.borrow().get(at).copied() else {
            return;
        };
        let row = &self.rows[r].row;
        self.list.select_row(Some(row));
        // The focus stays in the editor, so the list doesn't scroll to the
        // row by itself.
        if let Some(b) = row.compute_bounds(&self.list) {
            let adj = self.scroller.vadjustment();
            // A group's caption above its first row shows with it.
            let top = if at == 0 { 0.0 } else { b.y() as f64 };
            adj.clamp_page(top, (b.y() + b.height()) as f64);
        }
    }

    /// Show the items matching `query`, the best one selected. The rows
    /// are made once; a query shows, hides and re-highlights them.
    fn fill(&self, query: &str) {
        let f = insert::filter(query, item_label, kind_label);
        let mut shown = Vec::with_capacity(f.hits.len());
        for (k, r) in self.rows.iter().enumerate() {
            let hit = f.hits.iter().find(|h| h.item == r.item);
            r.row.set_visible(hit.is_some());
            if let Some(h) = hit {
                let text = r.label.label();
                r.label
                    .set_attributes(Some(&highlight(&text, &h.positions)));
                shown.push(k);
            }
        }
        let none = shown.is_empty();
        if none && !self.none.is_visible() {
            self.popover.announce(
                &gettext("No matches"),
                gtk::AccessibleAnnouncementPriority::Medium,
            );
        }
        self.none.set_visible(none);
        *self.shown.borrow_mut() = shown;
        self.list.unselect_all();
        // Captions and the rule head the first row on show of each group.
        self.list.invalidate_headers();
        self.scroller.vadjustment().set_value(0.0);
        if let Some(best) = f.best {
            self.select(best);
        }
    }

    /// Move the selection by `by` rows, wrapping.
    fn step(&self, by: i32) {
        let n = self.shown.borrow().len() as i32;
        if n == 0 {
            return;
        }
        let at = self.selected().map_or(0, |a| a as i32);
        self.select((at + by).rem_euclid(n) as usize);
    }
}

impl Inner {
    /// Wire the menu to this editor: row clicks, the announcement of the
    /// selection, and following the text. Called once, after the editor is
    /// in its `Rc`, after the link popup and the picker are installed.
    pub(super) fn install_insert_menu(self: &std::rc::Rc<Self>) {
        let w = std::rc::Rc::downgrade(self);
        self.insert_menu.list.connect_row_activated(move |_, row| {
            if let Some(i) = w.upgrade()
                && let Some(at) = i.insert_menu.position(row)
            {
                i.choose_insert(at);
            }
        });
        // The focus stays in the editor, so the selection is announced.
        let w = std::rc::Rc::downgrade(self);
        self.insert_menu.list.connect_row_selected(move |_, row| {
            if let (Some(i), Some(row)) = (w.upgrade(), row) {
                let m = &i.insert_menu;
                if let Some(item) = m.position(row).and_then(|at| m.item(at)) {
                    i.insert_menu.popover.announce(
                        &item_label(item),
                        gtk::AccessibleAnnouncementPriority::Medium,
                    );
                }
            }
        });
        // Accessibility (ED-23): the view says which lists it controls (the
        // link popup's and the picker's set this first, so all three are
        // named here), and that one is open while the menu shows.
        self.view
            .update_relation(&[gtk::accessible::Relation::Controls(&[
                self.complete_list().upcast_ref(),
                self.callout_list().upcast_ref(),
                self.insert_menu.list.upcast_ref(),
            ])]);
        let w = self.view.downgrade();
        self.insert_menu.popover.connect_map(move |_| {
            if let Some(v) = w.upgrade() {
                v.update_state(&[gtk::accessible::State::Expanded(Some(true))]);
            }
        });
        let w = self.view.downgrade();
        self.insert_menu.popover.connect_unmap(move |_| {
            if let Some(v) = w.upgrade() {
                v.update_state(&[gtk::accessible::State::Expanded(Some(false))]);
            }
        });
        // The menu follows the `/query` as it is typed; opened from Ctrl+/
        // or Insert…, an edit or a cursor move closes it.
        let w = std::rc::Rc::downgrade(self);
        self.buffer.connect_changed(move |_| {
            if let Some(i) = w.upgrade() {
                i.insert_menu_moved();
            }
        });
        let w = std::rc::Rc::downgrade(self);
        self.buffer
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.insert_menu_moved();
                }
            });
    }

    fn insert_menu_moved(&self) {
        let m = &self.insert_menu;
        let slash = match m.session.borrow().as_ref() {
            None => return,
            Some(s) => s.slash.is_some(),
        };
        if slash {
            self.schedule_insert_menu();
        } else {
            m.close();
        }
    }

    /// Focus left the view, or the note is going: the menu closes,
    /// changing nothing.
    pub(super) fn close_insert_menu(&self) {
        self.insert_menu.close();
    }

    /// Update the menu once the edit that asked for it has settled: after
    /// the re-parse and GTK's line validation (§6.1 G9).
    fn schedule_insert_menu(&self) {
        if self.insert_menu.pending.replace(true) {
            return;
        }
        let w = self.me.borrow().clone();
        glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            if let Some(i) = w.upgrade() {
                i.insert_menu.pending.set(false);
                i.update_insert_menu();
            }
            glib::ControlFlow::Break
        });
    }

    /// The `/query` of the menu opened by a `/`: its line, the `/`'s
    /// column, and the query (the rest of the line). `None` when the `/`
    /// is gone, or the cursor isn't after it on its line.
    fn slash_query(&self, mark: &gtk::TextMark) -> Option<(i32, usize, String)> {
        let b = &self.buffer;
        let at = b.iter_at_mark(mark);
        let cur = b.iter_at_mark(&b.get_insert());
        if at.char() != '/' || b.has_selection() || cur.line() != at.line() || cur <= at {
            return None;
        }
        let line = self.line_text(at.line());
        let col = at.line_index() as usize;
        if !line.get(..col)?.trim().is_empty() {
            return None;
        }
        Some((at.line(), col, line.get(col + 1..)?.to_string()))
    }

    /// Re-read the `/query` and show, filter, move or close the menu.
    fn update_insert_menu(&self) {
        let m = &self.insert_menu;
        let (mark, waiting, made) = match m.session.borrow().as_ref() {
            None => return,
            Some(s) => (s.slash.clone(), s.waiting, s.query.clone()),
        };
        let query = match &mark {
            None => String::new(),
            Some(mark) => match self.slash_query(mark) {
                // A line that has become code (a fence typed above it)
                // or front matter takes no block, so the menu goes. Not a
                // table's: the `/` on the line after a table makes it a row,
                // and the block still goes in after the table (ED-13).
                Some((line, _, _)) if self.code_or_front(line) => {
                    m.close();
                    return;
                }
                Some((_, _, q)) => q,
                None => {
                    // Still waiting for its `/`, the cursor where it was.
                    let b = &self.buffer;
                    if waiting && b.iter_at_mark(mark) == b.iter_at_mark(&b.get_insert()) {
                        return;
                    }
                    m.close();
                    return;
                }
            },
        };
        if made.as_deref() != Some(query.as_str()) {
            m.fill(&query);
        }
        if let Some(s) = m.session.borrow_mut().as_mut() {
            s.waiting = false;
            s.query = Some(query);
        }
        self.place_insert_menu();
    }

    /// Point the menu at its `/`, or at the cursor (§6.1 G1: the cursor's
    /// own locations), and show it. It hides while that is out of view and
    /// shows again when it comes back (a scroll brings the next pass).
    pub(super) fn place_insert_menu(&self) {
        let m = &self.insert_menu;
        let b = &self.buffer;
        let (at, slash) = match m.session.borrow().as_ref() {
            Some(s) if s.query.is_some() => match &s.slash {
                Some(mark) => (to_pos(&b.iter_at_mark(mark)), true),
                None => (to_pos(&b.iter_at_mark(&b.get_insert())), false),
            },
            _ => return,
        };
        // §6.1 G9: until GTK has measured the line it counts 0 px; the
        // adjustment's `changed` signal brings the next pass.
        if self
            .view
            .line_yrange(&self.view.iter_at(Pos::new(at.line, 0)))
            .1
            <= 0
        {
            return;
        }
        let r = self.view.pos_rect(&self.iter(at));
        // The `/` itself, so the arrow points at its middle (B5).
        let w = if slash {
            let e = self
                .view
                .pos_rect(&self.iter(Pos::new(at.line, at.col + 1)));
            if e.y() == r.y() { e.x() - r.x() } else { 1 }
        } else {
            1
        };
        let (x, y) = self
            .view
            .buffer_to_window_coords(gtk::TextWindowType::Widget, r.x(), r.y());
        let p = &m.popover;
        if y + r.height() < 0 || y > self.view.height() {
            p.popdown();
            return;
        }
        crate::popover_anchor::point_span(p, x, y, w, r.height());
        if p.is_visible() {
            p.present();
        } else {
            p.popup();
        }
    }

    /// Start a menu: the other popovers close, one at a time.
    fn start_insert_menu(&self, slash: Option<gtk::TextMark>) {
        let m = &self.insert_menu;
        m.close();
        self.complete.close();
        self.close_callout_picker();
        self.hide_table_hint();
        m.filter_hint.set_visible(slash.is_some());
        *m.session.borrow_mut() = Some(Session {
            waiting: slash.is_some(),
            slash,
            query: None,
        });
    }

    /// Can a block go at `line`? Not in a code block, a table or the front
    /// matter (shown or hidden).
    fn takes_blocks(&self, line: i32) -> bool {
        !(self.code_or_front(line) || self.line_kind(line).table)
    }

    /// Is `line` in a code block or the front matter (shown or hidden)?
    fn code_or_front(&self, line: i32) -> bool {
        let k = self.line_kind(line);
        let front = self.state.borrow().front_range.is_some_and(|r| {
            r.start.line <= line && (line < r.end.line || r.end.col > 0 && line == r.end.line)
        });
        k.plain || front
    }

    /// A `/` is being typed (no modifier but Shift). On a blank line where a
    /// block can go, the menu opens under it once it is in the text; the
    /// key always goes on, so the `/` is typed as usual.
    fn slash_typed(&self) {
        let b = &self.buffer;
        if !self.view.is_editable() || self.complete.composing() || b.has_selection() {
            return;
        }
        let cur = b.iter_at_mark(&b.get_insert());
        if !self.line_text(cur.line()).trim().is_empty() || !self.takes_blocks(cur.line()) {
            return;
        }
        self.start_insert_menu(Some(b.create_mark(None, &cur, true)));
        self.schedule_insert_menu();
    }

    /// Ctrl+/ and Insert…: open the menu at the cursor. A blank line takes
    /// the block in its place; a line with text, on a new line after it.
    /// False, with an error bell, where no block can go or the note can't
    /// be edited.
    pub(super) fn open_insert_menu(&self) -> bool {
        let line = self.buffer.iter_at_mark(&self.buffer.get_insert()).line();
        if !self.view.is_editable() || !self.takes_blocks(line) {
            self.view.error_bell();
            return false;
        }
        self.start_insert_menu(None);
        if let Some(s) = self.insert_menu.session.borrow_mut().as_mut() {
            s.query = Some(String::new());
        }
        self.insert_menu.fill("");
        // Shown by the position pass, once the line is laid out.
        self.schedule_position();
        true
    }

    /// The editor's keys for the menu, first among its capture-phase keys
    /// (after the link popup's). True: taken.
    ///
    /// Closed, only `/` and Ctrl+/ cost anything: every other key is one
    /// look at the session and goes on.
    pub(super) fn insert_menu_key(
        &self,
        key: gdk::Key,
        code: u32,
        mods: gdk::ModifierType,
    ) -> bool {
        use gdk::ModifierType as M;
        let ctrl = mods == M::CONTROL_MASK || mods == M::CONTROL_MASK | M::SHIFT_MASK;
        let ctrl_slash = ctrl
            && matches!(
                self.latin_key(key, code),
                gdk::Key::slash | gdk::Key::KP_Divide
            );
        let m = &self.insert_menu;
        let slash = m.session.borrow().as_ref().map(|s| s.slash.is_some());
        let Some(slash) = slash else {
            if ctrl_slash {
                // §14: always taken, so GtkTextView's `select-all` never
                // runs; Ctrl+A still selects all.
                self.open_insert_menu();
                return true;
            }
            if key.to_unicode() == Some('/') && (mods - M::SHIFT_MASK).is_empty() {
                self.slash_typed();
            }
            return false;
        };
        if self.complete.composing() {
            return false;
        }
        if ctrl_slash {
            // Ctrl+/ closes a menu on screen; one not shown (still waiting
            // for its `/`, or scrolled away) gives way to a new one.
            if m.popover.is_visible() {
                m.close();
            } else {
                self.open_insert_menu();
            }
            return true;
        }
        use gdk::Key as K;
        if m.popover.is_visible() && mods.is_empty() {
            match key {
                K::Up | K::KP_Up => m.step(-1),
                K::Down | K::KP_Down => m.step(1),
                K::Return | K::KP_Enter | K::ISO_Enter => match m.selected() {
                    Some(at) => self.choose_insert(at),
                    // "No matches": Enter makes its line break.
                    None => {
                        m.close();
                        return false;
                    }
                },
                K::Escape => m.close(),
                _ => {
                    if !slash && !is_modifier(key) {
                        m.close();
                    }
                    return false;
                }
            }
            return true;
        }
        // Typing edits the `/query`, and the menu follows it. Opened from
        // Ctrl+/ or Insert… (or not on screen), any other key closes it and
        // goes on.
        if !slash && !is_modifier(key) {
            m.close();
        }
        false
    }

    /// Insert row `at`'s item in place of the `/query`, or at the cursor's
    /// line, as one undo step (ED-13).
    fn choose_insert(&self, at: usize) {
        let m = &self.insert_menu;
        let Some(item) = m.item(at) else {
            return;
        };
        let slash = m.session.borrow().as_ref().map(|s| s.slash.clone());
        let Some(slash) = slash else {
            return;
        };
        // Where the `/query` is: (line, the `/`'s column).
        let typed = match &slash {
            Some(mark) => match self.slash_query(mark) {
                Some((line, col, _)) => Some((line, col)),
                None => {
                    m.close();
                    return;
                }
            },
            None => None,
        };
        m.close();
        if !self.view.is_editable() {
            return;
        }
        let b = &self.buffer;
        if item == Item::Image {
            let line = b.iter_at_mark(&b.get_insert()).line();
            let (from, to) = match typed {
                Some((line, col)) => (Pos::new(line, col as i32), self.line_end(line)),
                None => (self.line_end(line), self.line_end(line)),
            };
            // ED-13: the menu's Image… is a block like the others (§20).
            let spot = self.spot(&self.iter(from), &self.iter(to), true);
            self.pick_images(spot);
            return;
        }
        // One undo step: the helpers' own steps nest in it.
        b.begin_user_action();
        if let Some((line, col)) = typed {
            let mut s = self.iter(Pos::new(line, col as i32));
            let mut e = self.iter(self.line_end(line));
            b.delete(&mut s, &mut e);
            b.place_cursor(&self.iter(Pos::new(line, col as i32)));
        }
        match item {
            Item::Table => self.editor().insert_table(),
            Item::Callout(kind) => self.editor().insert_callout(kind),
            _ => {
                if let Some(block) = item.block() {
                    self.insert_block(block);
                }
            }
        }
        b.end_user_action();
    }

    /// This editor, for the helpers its `LiveEditor` has.
    fn editor(&self) -> LiveEditor {
        LiveEditor {
            inner: self.me.borrow().upgrade().expect("the editor is alive"),
        }
    }

    /// The end of line `line`.
    fn line_end(&self, line: i32) -> Pos {
        Pos::new(line, self.line_text(line).len() as i32)
    }

    /// Put a simple block at the cursor's line (`insert::place`), the
    /// cursor where the block says, as one undo step.
    fn insert_block(&self, block: insert::Block) {
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        let prev = (line > 0).then(|| self.line_text(line - 1));
        let next = (line + 1 < b.line_count()).then(|| self.line_text(line + 1));
        let ins = insert::place(
            block,
            prev.as_deref(),
            &self.line_text(line),
            next.as_deref(),
        );
        b.begin_user_action();
        let mut s = self.iter(Pos::new(line, ins.splice.range.start as i32));
        let mut e = self.iter(Pos::new(line, ins.splice.range.end as i32));
        if s != e {
            b.delete(&mut s, &mut e);
        }
        // Its line breaks become the note's as it goes in (FILE-01); the
        // cursor goes by line and column, which that doesn't change.
        b.insert(&mut s, &ins.splice.text);
        b.place_cursor(&self.iter(Pos::new(line + ins.cursor.0 as i32, ins.cursor.1 as i32)));
        b.end_user_action();
        self.reparse_if_stale();
        self.view.scroll_mark_onscreen(&b.get_insert());
    }

    /// Image…: choose files and attach them at `spot` (ED-18), replacing
    /// the `/query` there, as a block (`Spot::block`, ED-13). The chooser
    /// offers images first and all files as a second filter: other files
    /// are attached as links (§20). Cancelled, nothing changes.
    fn pick_images(&self, spot: Spot) {
        let canned = self.insert_menu.picks.borrow_mut().take();
        if let Some(files) = canned {
            self.attach_files_at(&files, spot);
            return;
        }
        let images = gtk::FileFilter::new();
        images.set_name(Some(&gettext("Images")));
        images.add_mime_type("image/*");
        for ext in burrow_core::vault::IMAGE_EXTENSIONS {
            images.add_suffix(ext);
        }
        let all = gtk::FileFilter::new();
        all.set_name(Some(&gettext("All Files")));
        all.add_pattern("*");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&images);
        filters.append(&all);
        let dialog = gtk::FileDialog::builder()
            .title(gettext("Insert Image"))
            .accept_label(gettext("Insert"))
            .modal(true)
            .filters(&filters)
            .default_filter(&images)
            .build();
        let parent = self.view.root().and_downcast::<gtk::Window>();
        let w = self.weak();
        glib::spawn_future_local(async move {
            let chosen = dialog.open_multiple_future(parent.as_ref()).await;
            let Some(i) = w.upgrade() else {
                return;
            };
            let files: Vec<gio::File> = match chosen {
                Ok(list) => (0..list.n_items())
                    .filter_map(|n| list.item(n).and_downcast::<gio::File>())
                    .collect(),
                Err(_) => Vec::new(),
            };
            if files.is_empty() {
                i.drop_spot(&spot);
                i.view.grab_focus();
            } else {
                i.attach_files_at(&files, spot);
            }
        });
    }
}

impl LiveEditor {
    /// ED-13: Insert… in the main menu, and Ctrl+/: open the insert menu at
    /// the cursor, giving the editor the focus. False where no block can go
    /// (a code block, a table, the front matter) or the note can't be
    /// edited.
    pub fn open_insert_menu(&self) -> bool {
        self.inner.view.grab_focus();
        self.inner.open_insert_menu()
    }
}

#[cfg(feature = "dev")]
impl LiveEditor {
    /// The menu's rows (labels; "No matches" alone when nothing
    /// matches) and the selected one; `None` when it isn't open. Rows show
    /// once the menu has had its update (`flush_insert_menu`).
    pub fn insert_menu_rows(&self) -> Option<(Vec<String>, Option<usize>)> {
        let m = &self.inner.insert_menu;
        if !m.is_open() {
            return None;
        }
        let shown = m.shown.borrow();
        let rows = if shown.is_empty() && m.none.is_visible() {
            vec![gettext("No matches")]
        } else {
            shown.iter().map(|r| item_label(m.rows[*r].item)).collect()
        };
        Some((rows, m.selected()))
    }

    /// The menu is on screen.
    pub fn insert_menu_shown(&self) -> bool {
        self.inner.insert_menu.popover.is_visible()
    }

    /// Run the menu's queued update now.
    pub fn flush_insert_menu(&self) {
        let m = &self.inner.insert_menu;
        if m.pending.replace(false) {
            self.inner.update_insert_menu();
        }
    }

    /// Click the row `at` on show.
    pub fn click_insert_row(&self, at: usize) {
        let m = &self.inner.insert_menu;
        let r = m.shown.borrow().get(at).copied();
        if let Some(r) = r {
            m.rows[r].row.emit_activate();
        }
    }

    /// The next Image… attaches `files` instead of opening a
    /// file chooser.
    pub fn set_insert_picks(&self, files: Vec<gio::File>) {
        *self.inner.insert_menu.picks.borrow_mut() = Some(files);
    }
}
