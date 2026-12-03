//! The backlinks button and its popover (LINK-03, WIN-02, VLT-07; boards B4
//! and A1).
//!
//! The button sits on the right of the note's header, before the main menu:
//! a link icon and the number of notes that link to the shown note, only
//! while that is above 0, or a spinner while the vault's index builds. The
//! popover lists the linking notes by name (natural order), each with its
//! folder and the line that links, the link highlighted. A note that links
//! more than once is listed once, with a snippet per link under its name.
//!
//! Below 500 sp (WIN-04, board G5) the same list opens in the window's
//! bottom sheet instead: the window tells this component (`Msg::Compact`),
//! and the list moves from the popover to the sheet. The button stays a
//! menu button; with no popover it opens the sheet, and shows checked while
//! the sheet is open, as G5 draws it.
//!
//! The window tells this component which note is shown (`Msg::Note`) and
//! when the index changed (`Msg::Refresh`, from `WinMsg::IndexReady` and
//! `WinMsg::IndexChanged`); it reads the vault's index itself. Opening a
//! backlink goes back to the window as `Output::Open`.

use crate::app::vault::Vault;
use crate::app::vault_index::Status;
use crate::editor::palette;
use crate::i18n::{gettext, gettext_f, ngettext_f};
use burrow_core::index::Backlink;
use burrow_core::markdown::Pos;
use burrow_core::vault::natural_cmp;
use relm4::adw;
use relm4::factory::{DynamicIndex, FactoryComponent, FactorySender, FactoryVecDeque};
use relm4::gtk;
use relm4::gtk::glib;
use relm4::gtk::{gdk, pango, prelude::*};
use relm4::prelude::*;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A snippet is cut to about this many characters around its link.
const SNIPPET_CHARS: usize = 140;

/// One snippet of the popover: a link in a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The linking note.
    pub from: PathBuf,
    /// Its name (no `.md`); the name and folder show on a note's first entry.
    pub name: String,
    /// Its folder, empty at the vault's root.
    pub folder: String,
    /// The first entry of a note carries the name and folder.
    pub first: bool,
    /// Where the link starts, for opening the note scrolled to it.
    pub at: Pos,
    /// The line, tidied and cut (`snippet`).
    pub text: String,
    /// The link, in `text` (byte offsets).
    pub link: Range<usize>,
}

/// The popover's entries for these backlinks, and how many notes they come
/// from: by name with `natural_cmp`, then by folder, then in document order.
pub fn entries(links: Vec<Backlink>) -> (Vec<Entry>, usize) {
    let mut links = links;
    let name_of = |p: &Path| {
        p.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    links.sort_by(|a, b| {
        natural_cmp(&name_of(&a.from), &name_of(&b.from))
            .then_with(|| a.from.cmp(&b.from))
            .then_with(|| {
                (a.range.start.line, a.range.start.col)
                    .cmp(&(b.range.start.line, b.range.start.col))
            })
    });
    let mut notes = 0;
    let mut out: Vec<Entry> = Vec::with_capacity(links.len());
    for b in links {
        let first = out.last().is_none_or(|e| e.from != b.from);
        notes += usize::from(first);
        let (text, link) = snippet(&b.snippet, b.snippet_range.clone());
        out.push(Entry {
            name: name_of(&b.from),
            folder: b
                .from
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            from: b.from,
            first,
            at: b.range.start,
            text,
            link,
        });
    }
    (out, notes)
}

/// Whether changes to `touched` can change the backlinks of `note`, whose
/// list is `current`: what links resolve against changed (`generation`), a
/// listed note changed, moved or went (a folder counts for what is under it),
/// or another note now links here (`links_here`, which resolves that note's
/// links only). Anything else, a note's text edited elsewhere, leaves the
/// list as it is: the common autosave costs nothing.
pub fn affects(
    generation_changed: bool,
    touched: &[PathBuf],
    current: &[Entry],
    note: &Path,
    links_here: impl Fn(&Path) -> bool,
) -> bool {
    generation_changed
        || touched
            .iter()
            .any(|t| current.iter().any(|e| e.from.starts_with(t)))
        || touched.iter().any(|t| t != note && links_here(t))
}

/// The snippet as the popover shows it (B4): a wikilink without its
/// brackets (an alias instead of the target), a Markdown link as its text,
/// and a long line cut to the part around the link, with `…` where it was
/// cut. `range` is the link in `text` (byte offsets); the result's is in the
/// returned text.
pub fn snippet(text: &str, range: Range<usize>) -> (String, Range<usize>) {
    let (text, range) = unwrap_link(text, range);
    clip(&text, range, SNIPPET_CHARS)
}

/// `[[Note|alias]]` shows as `alias`, `[[Note]]` as `Note`, `[text](url)`
/// and `![alt](url)` as the text. Anything else is left alone.
fn unwrap_link(text: &str, range: Range<usize>) -> (String, Range<usize>) {
    let same = || (text.to_string(), range.clone());
    let Some(link) = text.get(range.clone()) else {
        return same();
    };
    let body = link.strip_prefix('!').unwrap_or(link);
    let shown = if let Some(inner) = body.strip_prefix("[[").and_then(|b| b.strip_suffix("]]")) {
        inner.rsplit('|').next().unwrap_or(inner)
    } else if let Some(inner) = body.strip_prefix('[').and_then(|b| b.strip_suffix(')'))
        && let Some(close) = inner.rfind("](")
    {
        &inner[..close]
    } else {
        return same();
    };
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..range.start]);
    out.push_str(shown);
    out.push_str(&text[range.end..]);
    (out, range.start..range.start + shown.len())
}

/// `text` cut to about `max` characters around `range`, with `…` at a cut.
fn clip(text: &str, range: Range<usize>, max: usize) -> (String, Range<usize>) {
    let chars: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let total = chars.len();
    if total <= max || !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end) {
        return (text.to_string(), range);
    }
    let at = |byte: usize| chars.partition_point(|c| *c < byte);
    let (s, e) = (at(range.start), at(range.end).min(total));
    // The link first, then a third of what is left before it, the rest after.
    let link = (e - s).min(max);
    let spare = max - link;
    let mut from = s.saturating_sub(spare / 3);
    let mut to = (from + max).min(total);
    from = from.min(to.saturating_sub(max));
    to = to.max(s + link);
    let byte = |c: usize| chars.get(c).copied().unwrap_or(text.len());
    let (lo, hi) = (byte(from), byte(to));
    let mut out = String::new();
    if from > 0 {
        out.push('…');
    }
    let shift = out.len();
    out.push_str(&text[lo..hi]);
    if to < total {
        out.push('…');
    }
    let start = shift + range.start.saturating_sub(lo);
    let end = (shift + range.end.min(hi) - lo).max(start);
    (out, start..end)
}

/// The chip's padding: a narrow no-break space either side of the link,
/// inside its tint (B4's `mark` has 2 px each side; Pango can't pad a
/// background).
const CHIP_PAD: char = '\u{202f}';

/// The snippet as a row shows it: `text` with the link padded inside its
/// chip, and the chip's range in the result (byte offsets). A range that
/// isn't in the text is shown as it is, with no chip.
pub fn chipped(text: &str, link: &Range<usize>) -> (String, Option<Range<usize>>) {
    let (out, chips) = chipped_all(text, std::slice::from_ref(link));
    (out, chips.into_iter().next())
}

/// `chipped` for several ranges (a search snippet's matches, NAV-05):
/// ascending, not overlapping. Each range that is in the text gets its
/// padding; one that isn't (empty, past the end, inside a character, or
/// before the previous one's end) is left out, and its text shows plain.
pub(crate) fn chipped_all(text: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len() + ranges.len() * 2 * CHIP_PAD.len_utf8());
    let mut chips = Vec::with_capacity(ranges.len());
    let mut done = 0;
    for r in ranges {
        let ok = r.start < r.end
            && r.start >= done
            && r.end <= text.len()
            && text.is_char_boundary(r.start)
            && text.is_char_boundary(r.end);
        if !ok {
            continue;
        }
        out.push_str(&text[done..r.start]);
        let start = out.len();
        out.push(CHIP_PAD);
        out.push_str(&text[r.clone()]);
        out.push(CHIP_PAD);
        chips.push(start..out.len());
        done = r.end;
    }
    out.push_str(&text[done..]);
    (out, chips)
}

/// A colour as Pango's 16-bit channels.
fn to16(v: f32) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}

/// Pango attributes for a snippet (B4, C2): the whole line in the dim text
/// colour when `dim`, and each chip with `bg` under the same text
/// (THEME-01: the palette's colours, which follow the style and accent).
pub(crate) fn snippet_attrs(
    len: usize,
    chips: &[Range<usize>],
    bg: gdk::RGBA,
    dim: bool,
) -> pango::AttrList {
    let list = pango::AttrList::new();
    if dim {
        let p = palette::current();
        let mut fg = pango::AttrColor::new_foreground(
            to16(p.dim.red()),
            to16(p.dim.green()),
            to16(p.dim.blue()),
        );
        fg.set_start_index(0);
        fg.set_end_index(len as u32);
        list.insert(fg);
    }
    for chip in chips {
        let (start, end) = (chip.start as u32, chip.end as u32);
        let mut tint =
            pango::AttrColor::new_background(to16(bg.red()), to16(bg.green()), to16(bg.blue()));
        let mut alpha = pango::AttrInt::new_background_alpha(to16(bg.alpha()));
        tint.set_start_index(start);
        tint.set_end_index(end);
        alpha.set_start_index(start);
        alpha.set_end_index(end);
        list.insert(tint);
        list.insert(alpha);
    }
    list
}

/// What a row says to a screen reader: the note, then the line.
fn spoken(e: &Entry) -> String {
    gettext_f(
        "{name}: {snippet}",
        &[("name", &e.name), ("snippet", &e.text)],
    )
}

pub struct Row {
    entry: Entry,
    /// The snippet as shown (`chipped`) and its attributes.
    shown: String,
    attrs: pango::AttrList,
}

#[derive(Debug)]
pub enum RowOut {
    /// Ctrl+click: open in a new window.
    NewWindow(DynamicIndex),
}

#[relm4::factory(pub)]
impl FactoryComponent for Row {
    type Init = Entry;
    type Input = ();
    type Output = RowOut;
    type CommandOutput = ();
    type ParentWidget = gtk::ListBox;

    view! {
        #[root]
        gtk::ListBoxRow {
            add_css_class: "backlink-row",
            update_property: &[gtk::accessible::Property::Label(&spoken(&self.entry))],

            // Plain clicks and Enter activate the row (`Msg::Activate`); a
            // Ctrl+click is claimed here, before the list sees it.
            add_controller = gtk::GestureClick {
                set_button: gdk::BUTTON_PRIMARY,
                connect_pressed[sender, index] => move |g, _, _, _| {
                    if g.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) {
                        g.set_state(gtk::EventSequenceState::Claimed);
                        sender.output(RowOut::NewWindow(index.clone())).ok();
                    }
                },
            },

            gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_spacing: 2,

                gtk::Label {
                    set_visible: self.entry.first,
                    set_label: &self.entry.name,
                    set_xalign: 0.0,
                    set_ellipsize: pango::EllipsizeMode::End,
                    add_css_class: "heading",
                },
                gtk::Label {
                    set_label: &self.shown,
                    set_attributes: Some(&self.attrs),
                    set_xalign: 0.0,
                    set_wrap: true,
                    set_wrap_mode: pango::WrapMode::WordChar,
                    set_max_width_chars: 10,
                    add_css_class: "backlink-snippet",
                },
                gtk::Label {
                    set_visible: self.entry.first && !self.entry.folder.is_empty(),
                    set_label: &self.entry.folder,
                    set_xalign: 0.0,
                    set_ellipsize: pango::EllipsizeMode::Start,
                    add_css_class: "caption",
                    add_css_class: "dim-label",
                },
            },
        }
    }

    fn init_model(entry: Entry, _: &DynamicIndex, _: FactorySender<Self>) -> Self {
        let (shown, chip) = chipped(&entry.text, &entry.link);
        let chips: Vec<Range<usize>> = chip.into_iter().collect();
        let attrs = snippet_attrs(shown.len(), &chips, palette::current().mark_bg, true);
        Row {
            entry,
            shown,
            attrs,
        }
    }
}

pub struct Backlinks {
    vault: Vault,
    /// The shown note, if one is.
    note: Option<PathBuf>,
    rows: FactoryVecDeque<Row>,
    /// What the rows show.
    list: Vec<Entry>,
    /// The catalog generation at the last reload.
    generation: u64,
    /// Paths changed while the popover was open.
    pending: Vec<PathBuf>,
    /// The style manager's handlers (the highlight's colours follow it).
    style_ids: Vec<glib::SignalHandlerId>,
    /// How many notes link to the shown one.
    count: usize,
    building: bool,
    /// The popover is open: a change waits for it to close, so the list
    /// doesn't move under the pointer or the keyboard focus.
    open: bool,
    stale: bool,
    button: gtk::MenuButton,
    /// The window's bottom sheet (G5), which this component fills and opens.
    sheet: adw::BottomSheet,
    /// The popover and the list in it (`view!`), kept while the list is in
    /// the sheet.
    popover: Option<gtk::Popover>,
    panel: Option<gtk::Box>,
    /// Below 500 sp: the list is in the sheet.
    compact: bool,
    /// Where the focus was when the sheet opened, to give it back when it
    /// closes (a popover does this itself).
    focus_before: Option<glib::WeakRef<gtk::Widget>>,
}

#[derive(Debug)]
pub enum Msg {
    /// The window shows this note (or none).
    Note(Option<PathBuf>),
    /// The index is ready: read the backlinks again.
    Refresh,
    /// The index took changes to these paths: read them again if they can
    /// matter (`affects`).
    Changed(Arc<[PathBuf]>),
    /// The dark style or the accent changed: draw the rows again.
    Restyle,
    /// Shift+Enter: the focused row opens in a new window.
    NewWindowFocused,
    /// Ctrl+Shift+B.
    Popup,
    /// A row was activated (Enter, or a plain click).
    Activate(i32),
    NewWindow(DynamicIndex),
    Opened(bool),
    /// WIN-04: the window is below 500 sp: the sheet, not the popover.
    Compact(bool),
}

/// The window opens `path` scrolled to `at`.
#[derive(Debug)]
pub struct Open {
    pub path: PathBuf,
    pub at: Pos,
    pub new_window: bool,
}

impl Backlinks {
    fn visible(&self) -> bool {
        self.note.is_some() && (self.building || self.count > 0)
    }

    fn label(&self) -> String {
        if self.building {
            gettext("Indexing backlinks")
        } else {
            self.counted()
        }
    }

    /// The notes that link here, as the popover's header says it.
    fn counted(&self) -> String {
        ngettext_f(
            "Linked from {n} note",
            "Linked from {n} notes",
            self.count as u32,
            &[("n", &self.count.to_string())],
        )
    }

    /// Read the backlinks again. The rows are rebuilt only if the list
    /// differs, or `redraw` (the colours changed).
    fn reload(&mut self, redraw: bool) {
        if crate::app::vault::trace_index() {
            eprintln!("burrow: backlinks: reading {:?}", self.note);
        }
        self.stale = false;
        self.pending.clear();
        self.generation = self.vault.catalog_generation();
        let Some(note) = self.note.clone() else {
            self.building = false;
            self.count = 0;
            self.list.clear();
            self.rows.guard().clear();
            return;
        };
        self.building = self.vault.index_status() == Status::Building;
        // NOTE-07: a note waiting for the trash is out of the index, so no
        // result names it; hiding it sends `IndexChanged`, which gets us here.
        let links = self
            .vault
            .with_index(|ix| ix.backlinks(&note))
            .unwrap_or_default();
        let (list, count) = entries(links);
        self.count = count;
        if list == self.list && !redraw {
            return;
        }
        let mut rows = self.rows.guard();
        rows.clear();
        for e in &list {
            rows.push_back(e.clone());
        }
        drop(rows);
        self.list = list;
    }

    /// `paths` changed in the index.
    fn changed(&mut self, paths: &[PathBuf]) {
        let Some(note) = self.note.clone() else {
            return;
        };
        let generation = self.generation != self.vault.catalog_generation();
        let hit = self.vault.with_index(|ix| {
            affects(generation, paths, &self.list, &note, |t| {
                ix.link_targets(t).contains(&note)
            })
        });
        if hit == Some(true) {
            self.reload(false);
        }
    }
}

#[relm4::component(pub)]
impl SimpleComponent for Backlinks {
    /// The vault, and the window's bottom sheet (G5).
    type Init = (Vault, adw::BottomSheet);
    type Input = Msg;
    type Output = Open;

    view! {
        #[root]
        gtk::MenuButton {
            #[watch]
            set_visible: model.visible(),
            set_tooltip_text: Some(&gettext("Backlinks")),
            // Focus stays in the note while the popover opens and closes by
            // click, as the sidebar's header buttons do.
            set_focus_on_click: false,
            #[watch]
            update_property: &[gtk::accessible::Property::Label(&model.label())],

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 4,

                adw::Spinner {
                    #[watch]
                    set_visible: model.building,
                },
                gtk::Image {
                    set_icon_name: Some("burrow-link-symbolic"),
                    #[watch]
                    set_visible: !model.building,
                },
                gtk::Label {
                    #[watch]
                    set_visible: !model.building,
                    #[watch]
                    set_label: &model.count.to_string(),
                    add_css_class: "numeric",
                },
            },

            #[wrap(Some)]
            #[name = "popover"]
            set_popover = &gtk::Popover {
                add_css_class: "backlinks",
                connect_visible_notify[sender] => move |p| {
                    sender.input_sender().send(Msg::Opened(p.is_visible())).ok();
                },

                #[name = "panel"]
                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    // B4: the popover is 330 px wide.
                    set_width_request: 330,
                    add_css_class: "backlinks-panel",

                    gtk::Label {
                        #[watch]
                        set_label: &ngettext_f(
                            "Linked from {n} note",
                            "Linked from {n} notes",
                            model.count as u32,
                            &[("n", &model.count.to_string())],
                        ),
                        set_xalign: 0.0,
                        add_css_class: "caption-heading",
                        add_css_class: "dim-label",
                    },
                    gtk::ScrolledWindow {
                        set_hscrollbar_policy: gtk::PolicyType::Never,
                        set_propagate_natural_height: true,
                        set_max_content_height: 420,

                        #[local_ref]
                        list -> gtk::ListBox {
                            // B4: no row is highlighted until the pointer
                            // or the keyboard focus is on it, so nothing is
                            // selected; activation doesn't need a selection.
                            set_selection_mode: gtk::SelectionMode::None,
                            set_activate_on_single_click: true,
                            add_css_class: "navigation-sidebar",
                            connect_row_activated[sender] => move |_, row| {
                                sender.input_sender().send(Msg::Activate(row.index())).ok();
                            },
                            // Shift+Enter is Ctrl+click's key (the tree's
                            // too): the capture phase keeps the list's own
                            // Enter from opening the note here.
                            add_controller = gtk::EventControllerKey {
                                set_propagation_phase: gtk::PropagationPhase::Capture,
                                connect_key_pressed[sender] => move |_, key, _, mods| {
                                    let enter = matches!(
                                        key,
                                        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                                    );
                                    if enter && mods.contains(gdk::ModifierType::SHIFT_MASK) {
                                        sender.input_sender().send(Msg::NewWindowFocused).ok();
                                        return glib::Propagation::Stop;
                                    }
                                    glib::Propagation::Proceed
                                },
                            },
                        },
                    },
                },
            },
        }
    }

    fn init(
        (vault, sheet): Self::Init,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let rows = FactoryVecDeque::<Row>::builder()
            .launch(gtk::ListBox::default())
            .forward(sender.input_sender(), |RowOut::NewWindow(i)| {
                Msg::NewWindow(i)
            });
        let list = rows.widget().clone();
        let model = Backlinks {
            vault,
            note: None,
            rows,
            list: Vec::new(),
            generation: 0,
            pending: Vec::new(),
            style_ids: Vec::new(),
            count: 0,
            building: false,
            open: false,
            stale: false,
            button: root.clone(),
            sheet: sheet.clone(),
            popover: None,
            panel: None,
            compact: false,
            focus_before: None,
        };
        let mut model = model;
        // THEME-01: the highlight's colours are read when a row is made.
        let sm = adw::StyleManager::default();
        for prop in ["dark", "accent-color"] {
            let s = sender.input_sender().clone();
            model
                .style_ids
                .push(sm.connect_notify_local(Some(prop), move |_, _| {
                    s.send(Msg::Restyle).ok();
                }));
        }
        let widgets = view_output!();
        model.popover = Some(widgets.popover.clone());
        model.panel = Some(widgets.panel.clone());
        // G5: with no popover (below 500 sp), the button opens the sheet. A
        // menu button calls this whenever it opens; with the popover in
        // place there is nothing to do.
        // Both weak: the button and the sheet would otherwise hold each
        // other, and the window's whole widget tree with them.
        let s = sheet.downgrade();
        root.set_create_popup_func(move |b| {
            if b.popover().is_none()
                && b.is_active()
                && let Some(s) = s.upgrade()
            {
                s.set_open(true);
            }
        });
        let (b, s) = (root.downgrade(), sender.input_sender().clone());
        sheet.connect_open_notify(move |sheet| {
            let open = sheet.is_open();
            if !open && let Some(b) = b.upgrade() {
                b.set_active(false);
            }
            s.send(Msg::Opened(open)).ok();
        });
        ComponentParts { model, widgets }
    }

    fn shutdown(&mut self, _: &mut Self::Widgets, _: relm4::Sender<Self::Output>) {
        let sm = adw::StyleManager::default();
        for id in self.style_ids.drain(..) {
            sm.disconnect(id);
        }
    }

    fn update(&mut self, msg: Msg, sender: ComponentSender<Self>) {
        match msg {
            Msg::Note(note) => {
                self.note = note;
                // A new note: the open popover would show the old one's.
                self.close();
                self.reload(false);
            }
            Msg::Refresh if self.open => self.stale = true,
            Msg::Refresh => self.reload(false),
            Msg::Changed(paths) if self.open => self.pending.extend(paths.iter().cloned()),
            Msg::Changed(paths) => self.changed(&paths),
            Msg::Restyle if self.open => self.stale = true,
            Msg::Restyle => self.reload(true),
            Msg::NewWindowFocused => {
                let focused = self
                    .rows
                    .widget()
                    .focus_child()
                    .and_then(|w| w.downcast::<gtk::ListBoxRow>().ok());
                if let Some(row) = focused {
                    self.open_row(row.index().max(0) as usize, true, &sender);
                }
            }
            // Nothing to show while the count is 0.
            Msg::Popup if self.visible() && self.count > 0 => self.button.popup(),
            Msg::Popup => {}
            Msg::Opened(open) => {
                self.open = open;
                if self.compact {
                    self.sheet_focus(open);
                }
                if !open && self.stale {
                    self.reload(true);
                } else if !open && !self.pending.is_empty() {
                    let paths = std::mem::take(&mut self.pending);
                    self.changed(&paths);
                }
            }
            Msg::Compact(compact) => self.set_compact(compact),
            Msg::Activate(i) => self.open_row(i as usize, false, &sender),
            Msg::NewWindow(index) => self.open_row(index.current_index(), true, &sender),
        }
    }
}

impl Backlinks {
    fn open_row(&mut self, i: usize, new_window: bool, sender: &ComponentSender<Self>) {
        let Some(row) = self.rows.get(i) else { return };
        let open = Open {
            path: row.entry.from.clone(),
            at: row.entry.at,
            new_window,
        };
        self.close();
        sender.output(open).ok();
    }

    /// G5, ED-23: the sheet takes the keyboard focus as it opens (its first
    /// row), and gives it back where it was when it closes, if that is still
    /// on screen (a row that opened another note has moved it on).
    fn sheet_focus(&mut self, open: bool) {
        let window = self
            .button
            .root()
            .and_then(|r| r.downcast::<gtk::Window>().ok());
        if open {
            self.focus_before = window
                .as_ref()
                .and_then(GtkWindowExt::focus)
                .map(|f| f.downgrade());
            self.rows
                .widget()
                .child_focus(gtk::DirectionType::TabForward);
        } else if let Some(f) = self.focus_before.take().and_then(|w| w.upgrade())
            && f.is_mapped()
        {
            f.grab_focus();
        }
    }

    /// Close the popover or the sheet, whichever is open.
    fn close(&self) {
        self.button.popdown();
        if self.sheet.is_open() {
            self.sheet.set_open(false);
        }
    }

    /// WIN-04, G5: move the list between the popover and the sheet. Whatever
    /// was open closes first.
    fn set_compact(&mut self, compact: bool) {
        if self.compact == compact {
            return;
        }
        self.compact = compact;
        self.close();
        let (Some(popover), Some(panel)) = (self.popover.clone(), self.panel.clone()) else {
            return;
        };
        if compact {
            self.button.set_popover(None::<&gtk::Popover>);
            popover.set_child(None::<&gtk::Widget>);
            // The sheet is the window's width.
            panel.set_width_request(-1);
            panel.add_css_class("backlinks-sheet");
            self.sheet.set_sheet(Some(&panel));
        } else {
            self.sheet.set_sheet(None::<&gtk::Widget>);
            panel.set_width_request(330);
            panel.remove_css_class("backlinks-sheet");
            popover.set_child(Some(&panel));
            self.button.set_popover(Some(&popover));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use burrow_core::markdown::Range as MdRange;

    fn link(from: &str, line: i32, col: i32, snippet: &str, link: Range<usize>) -> Backlink {
        Backlink {
            from: PathBuf::from(from),
            line,
            range: MdRange::new(Pos::new(line, col), Pos::new(line, col + 1)),
            snippet: snippet.to_string(),
            snippet_range: link,
        }
    }

    fn names(e: &[Entry]) -> Vec<(&str, bool)> {
        e.iter().map(|e| (e.name.as_str(), e.first)).collect()
    }

    #[test]
    fn notes_are_listed_by_natural_name_with_a_note_s_links_together() {
        let (list, notes) = entries(vec![
            link("Journal/2026-W44 review.md", 3, 0, "x", 0..1),
            link("Homelab/Note 10.md", 1, 0, "x", 0..1),
            link("Homelab/Note 2.md", 5, 9, "x", 0..1),
            link("Homelab/Note 2.md", 2, 4, "x", 0..1),
            link("Homelab/NAS.md", 1, 0, "x", 0..1),
        ]);
        assert_eq!(notes, 4);
        assert_eq!(
            names(&list),
            [
                ("2026-W44 review", true),
                ("NAS", true),
                ("Note 2", true),
                ("Note 2", false),
                ("Note 10", true),
            ]
        );
        // Document order within a note.
        assert_eq!(list[2].at, Pos::new(2, 4));
        assert_eq!(list[3].at, Pos::new(5, 9));
        assert_eq!(list[0].folder, "Journal");
    }

    #[test]
    fn two_notes_with_one_name_are_two_notes() {
        let (list, notes) = entries(vec![
            link("b/Plan.md", 1, 0, "x", 0..1),
            link("a/Plan.md", 1, 0, "x", 0..1),
            link("a/Plan.md", 2, 0, "x", 0..1),
        ]);
        assert_eq!(notes, 2);
        assert_eq!(list[0].folder, "a");
        assert_eq!(
            names(&list),
            [("Plan", true), ("Plan", false), ("Plan", true)]
        );
    }

    #[test]
    fn a_root_note_has_no_folder_and_none_means_none() {
        let (list, notes) = entries(vec![link("Top.md", 0, 0, "x", 0..1)]);
        assert_eq!((notes, list[0].folder.as_str()), (1, ""));
        assert_eq!(entries(Vec::new()), (Vec::new(), 0));
    }

    #[test]
    fn a_wikilink_shows_without_its_brackets() {
        let t = "Nightly restic target for [[Home server setup]].";
        let (s, r) = snippet(t, 26..47);
        assert_eq!(s, "Nightly restic target for Home server setup.");
        assert_eq!(&s[r], "Home server setup");
        let (s, r) = snippet("see [[Home server setup|the server]] now", 4..36);
        assert_eq!(&s[r.clone()], "the server");
        assert_eq!(s, "see the server now");
        let (s, r) = snippet("![[Pic.png]]", 0..12);
        assert_eq!((s.as_str(), r), ("Pic.png", 0..7));
    }

    #[test]
    fn a_markdown_link_shows_its_text() {
        let (s, r) = snippet("Read [the plan](Plan.md) soon", 5..24);
        assert_eq!(s, "Read the plan soon");
        assert_eq!(&s[r], "the plan");
        // Not a link shape: untouched.
        let (s, r) = snippet("a b c", 2..3);
        assert_eq!((s.as_str(), r), ("a b c", 2..3));
    }

    #[test]
    fn a_long_line_is_cut_around_the_link() {
        let line = format!(
            "{} [[Target]] {}",
            "before ".repeat(40),
            "after ".repeat(40)
        );
        let start = line.find("[[").unwrap();
        let (s, r) = snippet(&line, start..start + 10);
        assert_eq!(&s[r], "Target");
        assert!(s.starts_with('…') && s.ends_with('…'), "{s}");
        assert!(
            s.chars().count() <= SNIPPET_CHARS + 2,
            "{}",
            s.chars().count()
        );
    }

    #[test]
    fn a_link_near_either_end_keeps_the_room() {
        let line = format!("[[Target]] {}", "tail ".repeat(60));
        let (s, r) = snippet(&line, 0..10);
        assert!(!s.starts_with('…') && s.ends_with('…'));
        assert_eq!(&s[r], "Target");
        assert!(s.chars().count() > SNIPPET_CHARS - 5);
        let line = format!("{}[[Target]]", "head ".repeat(60));
        let start = line.find("[[").unwrap();
        let (s, r) = snippet(&line, start..start + 10);
        assert!(s.starts_with('…') && !s.ends_with('…'));
        assert_eq!(&s[r], "Target");
    }

    #[test]
    fn cutting_keeps_multibyte_characters_whole() {
        let line = format!("{} [[Ünï]] {}", "é".repeat(150), "ü".repeat(150));
        let start = line.find("[[").unwrap();
        let (s, r) = snippet(&line, start..start + "[[Ünï]]".len());
        assert_eq!(&s[r], "Ünï");
    }

    #[test]
    fn a_range_outside_the_line_is_left_alone() {
        let (s, r) = snippet("short", 9..12);
        assert_eq!((s.as_str(), r), ("short", 9..12));
    }

    #[test]
    fn only_changes_that_can_matter_reload_the_backlinks() {
        let (list, _) = entries(vec![link("Homelab/NAS.md", 1, 0, "x", 0..1)]);
        let note = Path::new("Homelab/Server.md");
        let p = |s: &str| vec![PathBuf::from(s)];
        let none = |_: &Path| false;
        // An unrelated note's text: nothing.
        assert!(!affects(false, &p("Other.md"), &list, note, none));
        // The catalog changed.
        assert!(affects(true, &p("Other.md"), &list, note, none));
        // A listed note changed, moved or went, or its folder did.
        assert!(affects(false, &p("Homelab/NAS.md"), &list, note, none));
        assert!(affects(false, &p("Homelab"), &list, note, none));
        // Another note now links here.
        assert!(affects(false, &p("Other.md"), &list, note, |t| t
            == Path::new("Other.md")));
        // The shown note's own edits are never about itself.
        assert!(!affects(
            false,
            &p("Homelab/Server.md"),
            &list,
            note,
            |_| true
        ));
        assert!(!affects(false, &[], &list, note, |_| true));
    }

    #[test]
    fn the_link_chip_is_padded_inside_its_tint() {
        let (s, chip) = chipped("Did the Weekly review.", &(8..21));
        let chip = chip.unwrap();
        assert_eq!(&s[chip.clone()], "\u{202f}Weekly review\u{202f}");
        assert_eq!(&s[..chip.start], "Did the ");
        assert_eq!(&s[chip.end..], ".");
        // No link, or one that isn't in the text: no chip, the text as is.
        assert_eq!(chipped("short", &(9..12)), ("short".to_string(), None));
        assert_eq!(chipped("short", &(2..2)), ("short".to_string(), None));
        assert_eq!(chipped("Ünï", &(1..2)), ("Ünï".to_string(), None));
    }

    #[test]
    fn every_match_gets_its_own_chip() {
        let (s, chips) = chipped_all("restic and Restic", &[0..6, 11..17]);
        let shown: Vec<&str> = chips.iter().map(|c| &s[c.clone()]).collect();
        assert_eq!(shown, ["\u{202f}restic\u{202f}", "\u{202f}Restic\u{202f}"]);
        assert_eq!(&s[chips[0].end..chips[1].start], " and ");
        // A range that isn't in the text, or goes backwards, is left out.
        let (s, chips) = chipped_all("abc", &[1..2, 0..1, 2..9]);
        assert_eq!((s.as_str(), chips.len()), ("a\u{202f}b\u{202f}c", 1));
        assert_eq!(chipped_all("abc", &[]), ("abc".to_string(), Vec::new()));
    }

    #[test]
    fn row_speech_names_the_note_then_the_line() {
        let (list, _) = entries(vec![link(
            "a/NAS.md",
            0,
            0,
            "Backups go to [[NAS]].",
            14..21,
        )]);
        assert_eq!(spoken(&list[0]), "NAS: Backups go to NAS.");
    }
}
