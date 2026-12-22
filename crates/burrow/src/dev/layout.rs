//! The adaptive layout checks (WIN-04, boards G1 to G5; developer check, not
//! a user feature). `BURROW_LAYOUT_PROBE=1 burrow`, on the sample vault
//! `tools/xvfb/vaults/Notes` (its window opens 360 px wide on "Home server
//! setup"), drives window 1 through its sizes and pages with the window's
//! own messages and widgets, prints one PASS or FAIL line per check and a
//! total, and quits:
//!
//! ```sh
//! BURROW_XVFB_CONTAINER=burrow-xvfb-t1 BURROW_APP_ENV=BURROW_LAYOUT_PROBE=1 \
//!   tools/xvfb/app.sh layout "wait 60" tools/xvfb/vaults/Notes
//! grep LAYOUT shots/layout.log
//! ```
//!
//! What it reads is what the user sees: which pages and buttons are mapped,
//! the window's allocated width, the summary row's text, whether the sheet
//! or the popover is open.

use super::harness::{Report, StepQueue, Stream, all, find};
use crate::app::list_page;
use crate::app::quick_switcher::Choice;
use crate::app::search_view::SearchOut;
use crate::app::sidebar::SidebarEvent;
use crate::app::tag_view::TagOut;
use crate::app::vault::{Vault, WinId};
use crate::app::window::pane::Goto;
use crate::app::window::{HistoryMsg, SideMsg, TrashMsg, WinMsg};
use relm4::adw::prelude::*;
use relm4::gtk::glib;
use relm4::{adw, gtk};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// Whether the checks were asked for.
pub fn requested() -> bool {
    std::env::var_os("BURROW_LAYOUT_PROBE").is_some()
}

const NOTE: &str = "Homelab/Home server setup.md";
const OTHER: &str = "Homelab/NAS.md";
const WIDE: &str = "Work/Wide table.md";
/// G1's summary for the sample note, whose date is 2026-11-14.
const SUMMARY: &str = "In progress · 2 tags · Due 14 Nov";

/// The summary the row shows now: G1's in 2026; in any other year the date
/// names its year (§20).
fn summary_now() -> String {
    let year = glib::DateTime::now_local().map_or(2026, |d| d.year());
    if year == 2026 {
        SUMMARY.to_string()
    } else {
        format!("{SUMMARY} 2026")
    }
}
/// What the focus checks type, which must never reach the note's file.
const TYPED: &str = "ZQZ";

/// What a step sees.
struct Ctx {
    vault: Vault,
    win: adw::ApplicationWindow,
}

impl Ctx {
    fn send(&self, msg: WinMsg) {
        self.vault.send(WinId(1), msg);
    }

    /// The window's width as the screen has it (`width()` is inside its
    /// frame).
    fn outer(&self) -> i32 {
        self.win.surface().map_or(0, |s| s.width())
    }

    fn resize(&self, w: i32, h: i32) {
        self.win.set_default_size(w, h);
    }

    fn split(&self) -> adw::NavigationSplitView {
        find::<adw::NavigationSplitView>(self.win.upcast_ref()).expect("the split view")
    }

    fn note_page(&self) -> adw::NavigationPage {
        self.split().content().expect("the note page")
    }

    fn sidebar_page(&self) -> adw::NavigationPage {
        self.split().sidebar().expect("the sidebar page")
    }

    /// Which page shows: "note", "sidebar" or "both".
    fn pages(&self) -> &'static str {
        match (
            self.note_page().is_mapped(),
            self.sidebar_page().is_mapped(),
        ) {
            (true, true) => "both",
            (true, false) => "note",
            (false, true) => "sidebar",
            (false, false) => "none",
        }
    }

    /// The note header's back arrow is on screen.
    fn back_arrow(&self) -> bool {
        all(self.note_page().upcast_ref()).iter().any(|w| {
            w.downcast_ref::<gtk::Button>()
                .is_some_and(|b| b.action_name().as_deref() == Some("navigation.pop"))
                && w.is_mapped()
        })
    }

    /// A mapped button for `win.toggle-sidebar` under `page`.
    fn toggle_on(&self, page: &adw::NavigationPage) -> bool {
        all(page.upcast_ref()).iter().any(|w| {
            w.downcast_ref::<gtk::Button>().is_some_and(|b| {
                b.action_name().as_deref() == Some("win.toggle-sidebar") && w.is_mapped()
            })
        })
    }

    fn mapped_with_class(&self, class: &str) -> Vec<gtk::Widget> {
        all(self.win.upcast_ref())
            .into_iter()
            .filter(|w| w.has_css_class(class) && w.is_mapped())
            .collect()
    }

    fn summary(&self) -> Option<gtk::Button> {
        self.mapped_with_class("property-summary")
            .into_iter()
            .find_map(|w| w.downcast::<gtk::Button>().ok())
    }

    fn summary_text(&self) -> String {
        self.summary()
            .map(|b| all(b.upcast_ref()))
            .and_then(|ws| ws.into_iter().find_map(|w| w.downcast::<gtk::Label>().ok()))
            .map(|l| l.label().to_string())
            .unwrap_or_default()
    }

    fn rows_shown(&self) -> bool {
        !self.mapped_with_class("property-list").is_empty()
    }

    fn sheet(&self) -> Option<adw::BottomSheet> {
        find::<adw::BottomSheet>(self.win.upcast_ref())
    }

    fn sheet_open(&self) -> bool {
        self.sheet().is_some_and(|s| s.is_open())
    }

    fn popover_open(&self) -> bool {
        all(self.win.upcast_ref()).iter().any(|w| {
            w.downcast_ref::<gtk::Popover>().is_some()
                && w.has_css_class("backlinks")
                && w.is_visible()
        })
    }

    fn close_backlinks(&self) {
        if let Some(s) = self.sheet() {
            s.set_open(false);
        }
        for w in all(self.win.upcast_ref()) {
            if let Some(p) = w.downcast_ref::<gtk::Popover>()
                && w.has_css_class("backlinks")
            {
                p.popdown();
            }
        }
    }

    /// The rows in the open sheet.
    fn sheet_rows(&self) -> usize {
        self.sheet()
            .and_then(|s| s.sheet())
            .map(|w| {
                all(&w)
                    .iter()
                    .filter(|w| w.has_css_class("backlink-row") && w.is_mapped())
                    .count()
            })
            .unwrap_or(0)
    }

    fn focus(&self) -> Option<gtk::Widget> {
        gtk::prelude::GtkWindowExt::focus(&self.win)
    }

    /// The focus is in the note page (its editor, title or properties).
    fn focus_in_note(&self) -> bool {
        self.focus()
            .is_some_and(|f| f.is_ancestor(&self.note_page()))
    }

    /// The focus is on the sidebar page, on a widget on screen.
    fn focus_in_sidebar(&self) -> bool {
        self.focus()
            .is_some_and(|f| f.is_mapped() && f.is_ancestor(&self.sidebar_page()))
    }

    /// The focus is in the open sheet.
    fn focus_in_sheet(&self) -> bool {
        let sheet = self.sheet().and_then(|s| s.sheet());
        self.focus()
            .is_some_and(|f| sheet.as_ref().is_some_and(|s| f.is_ancestor(s)))
    }

    /// Type `text` as a key press would: into the focused text view or
    /// entry, whichever it is.
    fn type_text(&self, text: &str) {
        let Some(f) = self.focus() else { return };
        if let Some(v) = f.downcast_ref::<gtk::TextView>() {
            v.buffer().insert_interactive_at_cursor(text, true);
        } else if let Some(e) = f.dynamic_cast_ref::<gtk::Editable>() {
            let mut at = e.position();
            e.insert_text(text, &mut at);
        }
    }

    /// Whether any note in the vault, on disk, holds `text`.
    fn vault_has(&self, text: &str) -> bool {
        fn walk(dir: &std::path::Path, text: &str) -> bool {
            std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| {
                    let p = e.path();
                    if p.is_dir() {
                        walk(&p, text)
                    } else {
                        p.extension().is_some_and(|x| x == "md")
                            && std::fs::read_to_string(&p).is_ok_and(|t| t.contains(text))
                    }
                })
        }
        walk(&self.vault.root(), text)
    }

    /// The focus is in the properties block (a value's editor).
    fn focus_in_properties(&self) -> bool {
        self.focus().is_some_and(|f| {
            std::iter::successors(Some(f), |w| w.parent())
                .any(|w| w.has_css_class("properties-block"))
        })
    }

    /// Put the focus on the sidebar page's tree, as a click in it would.
    fn sidebar_focus_for_checks(&self) {
        if let Some(l) = find::<gtk::ListView>(self.sidebar_page().upcast_ref()) {
            l.grab_focus();
        }
    }

    /// The sample note as it is on disk.
    fn note_on_disk(&self) -> String {
        std::fs::read_to_string(self.vault.root().join(NOTE)).unwrap_or_default()
    }

    /// The find bar's entry, if the note page has one.
    fn find_entry(&self) -> Option<gtk::SearchEntry> {
        all(self.note_page().upcast_ref())
            .into_iter()
            .find(|w| w.has_css_class("find-bar"))
            .and_then(|bar| find::<gtk::SearchEntry>(&bar))
    }

    fn sidebar_shown_saved(&self) -> Option<bool> {
        self.vault.window_for_checks(WinId(1)).map(|(_, s)| s)
    }
}

/// The dialogs of type `T` presented over `win`.
fn dialogs<T: IsA<gtk::Widget>>(win: &adw::ApplicationWindow) -> usize {
    all(win.upcast_ref()).iter().filter(|w| w.is::<T>()).count()
}

/// Close every dialog over `win`.
fn close_dialogs(win: &adw::ApplicationWindow) {
    while let Some(d) = win.visible_dialog() {
        if !d.close() {
            d.force_close();
        }
    }
}

/// The second window the two-window checks open, held weakly.
#[derive(Default)]
struct Two {
    id: Option<WinId>,
    win: Option<glib::WeakRef<adw::ApplicationWindow>>,
    sheet: Option<glib::WeakRef<adw::BottomSheet>>,
    /// Where its focus moved as window 1's breakpoint applied.
    focus: Option<glib::WeakRef<gtk::Widget>>,
}

impl Two {
    fn window(&self) -> Option<adw::ApplicationWindow> {
        self.win.as_ref().and_then(|w| w.upgrade())
    }
}

type Step = Box<dyn FnOnce(&Ctx, &mut Report)>;
/// Something a step does to the window.
type Act = fn(&Ctx);

/// The steps, each run `PAUSE` after the one before (time for a resize or a
/// page change to be drawn).
const PAUSE_MS: u64 = 500;

fn steps() -> Vec<Step> {
    let mut s: Vec<Step> = Vec::new();
    let mut step = |f: Step| s.push(f);

    // The window opened 360 px wide on a note: the note page (ruling).
    step(Box::new(|c, r| {
        r.check(
            "minimum size is 360 × 360",
            c.win.width_request() == 360 && c.win.height_request() == 360,
            || format!("{} × {}", c.win.width_request(), c.win.height_request()),
        );
        r.check("opened narrow at 360 px", c.outer() == 360, || {
            format!("{} px", c.outer())
        });
        r.check(
            "opened narrow on a note: the note page",
            c.pages() == "note",
            || c.pages().into(),
        );
        r.check("narrow: the back arrow shows", c.back_arrow(), String::new);
        r.check(
            "narrow: no sidebar toggle on the note page",
            !c.toggle_on(&c.note_page()),
            String::new,
        );
        c.send(WinMsg::ToggleSidebar);
    }));
    // F9 switches pages, and the sidebar page fills the window (never two
    // thirds of it).
    step(Box::new(|c, r| {
        r.check(
            "narrow F9: the sidebar page",
            c.pages() == "sidebar",
            || c.pages().into(),
        );
        let w = c.sidebar_page().width();
        r.check(
            "narrow: the sidebar page fills the window",
            w == c.win.width(),
            || format!("{w} of {}", c.win.width()),
        );
        r.check(
            "narrow: no sidebar toggle on the sidebar page",
            !c.toggle_on(&c.sidebar_page()),
            String::new,
        );
        r.check(
            "narrow F9 leaves the wide choice",
            c.sidebar_shown_saved() == Some(true),
            || format!("{:?}", c.sidebar_shown_saved()),
        );
        // Picking the note that is open shows its page.
        c.send(WinMsg::Sidebar(SidebarEvent::Open(PathBuf::from(NOTE))));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: picking the open note shows the note page",
            c.pages() == "note",
            || c.pages().into(),
        );
        // The back arrow shows the sidebar page.
        let back = all(c.note_page().upcast_ref()).into_iter().find_map(|w| {
            w.downcast::<gtk::Button>()
                .ok()
                .filter(|b| b.action_name().as_deref() == Some("navigation.pop"))
        });
        if let Some(b) = back {
            b.emit_clicked();
        }
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: the back arrow shows the sidebar page",
            c.pages() == "sidebar",
            || c.pages().into(),
        );
        c.send(WinMsg::Sidebar(SidebarEvent::Open(PathBuf::from(OTHER))));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: picking a note shows the note page",
            c.pages() == "note",
            || c.pages().into(),
        );
        // Alt+Left with history: the previous note, on the note page.
        c.send(WinMsg::History(HistoryMsg::Back));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: Alt+Left with history stays on the note page",
            c.pages() == "note",
            || c.pages().into(),
        );
        // Now at the top of history: Alt+Left shows the sidebar page.
        c.send(WinMsg::History(HistoryMsg::Back));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: Alt+Left at the top of history shows the sidebar page",
            c.pages() == "sidebar",
            || c.pages().into(),
        );
        c.send(WinMsg::ToggleSidebar);
    }));
    // G4: the search, and the tag filter, show on the sidebar page.
    step(Box::new(|c, r| {
        r.check(
            "narrow F9 again: the note page",
            c.pages() == "note",
            || c.pages().into(),
        );
        c.send(WinMsg::Side(SideMsg::SearchFor("restic".into())));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: search shows the sidebar page",
            c.pages() == "sidebar",
            || c.pages().into(),
        );
        r.check(
            "narrow: search leaves the wide choice",
            c.sidebar_shown_saved() == Some(true),
            || format!("{:?}", c.sidebar_shown_saved()),
        );
        c.send(WinMsg::Side(SideMsg::SearchToggled(false)));
        c.send(WinMsg::ToggleSidebar);
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: closing the search, then F9: the note page",
            c.pages() == "note",
            || c.pages().into(),
        );
        c.send(WinMsg::Side(SideMsg::ShowTag("homelab".into())));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: the tag filter shows the sidebar page",
            c.pages() == "sidebar",
            || c.pages().into(),
        );
        c.send(WinMsg::Side(SideMsg::TagEvent(
            crate::app::tag_view::TagOut::Close,
        )));
        c.send(WinMsg::Sidebar(SidebarEvent::Open(PathBuf::from(NOTE))));
    }));
    // NAV-05, NAV-06: the search takes the tag filter's place, and the
    // filter the search's, in one switch of the side panel's stack: never
    // through the tree, whose rows would take the focus (and be announced)
    // on the way.
    let side_pages: Rc<RefCell<Vec<String>>> = Rc::default();
    let seen = side_pages.clone();
    step(Box::new(move |c, _| {
        let stack = all(c.sidebar_page().upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Stack>().ok())
            .find(|s| s.child_by_name("tag").is_some())
            .expect("the side panel's stack");
        stack.connect_visible_child_name_notify(move |s| {
            let name = s.visible_child_name().unwrap_or_default();
            seen.borrow_mut().push(name.into());
        });
        c.send(WinMsg::Side(SideMsg::ShowTag("homelab".into())));
    }));
    let seen = side_pages.clone();
    step(Box::new(move |c, _| {
        seen.borrow_mut().clear();
        c.send(WinMsg::Side(SideMsg::Search));
    }));
    let seen = side_pages.clone();
    step(Box::new(move |c, r| {
        let pages = seen.take();
        r.check(
            "the search replaces the tag filter without the tree",
            pages == ["search"],
            || format!("{pages:?}"),
        );
        c.send(WinMsg::Side(SideMsg::ShowTag("homelab".into())));
    }));
    let seen = side_pages;
    step(Box::new(move |c, r| {
        let pages = seen.take();
        r.check(
            "the tag filter replaces the search without the tree",
            pages == ["tag"],
            || format!("{pages:?}"),
        );
        c.send(WinMsg::Side(SideMsg::TagEvent(TagOut::Close)));
        c.send(WinMsg::Sidebar(SidebarEvent::Open(PathBuf::from(NOTE))));
    }));
    // C1 (§20): Esc from the search, the tag filter or the quick switcher
    // on a narrow window's sidebar page stays there, focus on that page;
    // typing never reaches the hidden note.
    let esc_cases: [(&str, Act, Act); 3] = [
        (
            "search",
            |c| c.send(WinMsg::Side(SideMsg::SearchFor("restic".into()))),
            |c| c.send(WinMsg::Side(SideMsg::SearchEvent(SearchOut::Close))),
        ),
        (
            "the tag filter",
            |c| c.send(WinMsg::Side(SideMsg::ShowTag("homelab".into()))),
            |c| c.send(WinMsg::Side(SideMsg::TagEvent(TagOut::Close))),
        ),
        (
            "the quick switcher",
            |c| {
                c.send(WinMsg::ToggleSidebar);
            },
            |c| {
                if let Some(d) = c.win.visible_dialog() {
                    d.close();
                }
            },
        ),
    ];
    for (what, open, close) in esc_cases {
        step(Box::new(move |c, _| open(c)));
        if what == "the quick switcher" {
            step(Box::new(|c, _| c.send(WinMsg::QuickSwitcher)));
            // Its footer of key hints wraps rather than widen it past a
            // narrow window (WIN-04).
            step(Box::new(|c, r| {
                let child = c.win.visible_dialog().and_then(|d| d.child());
                let min = child.map(|w| w.measure(gtk::Orientation::Horizontal, -1).0);
                r.check(
                    "narrow: the quick switcher fits the window",
                    min.is_some_and(|m| m <= c.win.width()),
                    || format!("needs {min:?} px, the window is {} px", c.win.width()),
                );
            }));
        }
        step(Box::new(move |c, _| close(c)));
        step(Box::new(move |c, r| {
            r.check(
                &format!("narrow: Esc from {what} stays on the sidebar page"),
                c.pages() == "sidebar",
                || c.pages().into(),
            );
            r.check(
                &format!("narrow: after Esc from {what}, the focus is on the sidebar page"),
                c.focus_in_sidebar() && !c.focus_in_note(),
                || format!("{:?}", c.focus().map(|f| f.type_().name())),
            );
            c.type_text(TYPED);
        }));
        // The autosave runs a second after an edit.
        step(Box::new(|_, _| {}));
        step(Box::new(|_, _| {}));
        step(Box::new(|_, _| {}));
        step(Box::new(move |c, r| {
            r.check(
                &format!("narrow: typing after Esc from {what} doesn't reach the note"),
                !c.note_on_disk().contains(TYPED),
                || "the note on disk has the typed text".into(),
            );
            c.send(WinMsg::ToggleSidebar);
        }));
        step(Box::new(|c, _| {
            // Back on the note page for the next case.
            if c.pages() != "note" {
                c.send(WinMsg::ToggleSidebar);
            }
        }));
    }
    // N1 (§20): Ctrl+F on the sidebar page shows the note page, the find
    // bar's entry focused.
    step(Box::new(|c, _| c.send(WinMsg::ToggleSidebar)));
    step(Box::new(|c, _| c.send(WinMsg::Find)));
    step(Box::new(|c, r| {
        let in_entry = c.find_entry().is_some_and(|e| {
            c.focus()
                .is_some_and(|f| f.is_ancestor(&e) || f == e.upcast_ref::<gtk::Widget>().clone())
        });
        r.check(
            "narrow: Ctrl+F on the sidebar page shows the note page, find focused",
            c.pages() == "note" && in_entry,
            || format!("{} {in_entry}", c.pages()),
        );
        if let Some(bar) = c
            .find_entry()
            .and_then(|e| e.ancestor(gtk::SearchBar::static_type()))
            .and_then(|b| b.downcast::<gtk::SearchBar>().ok())
        {
            bar.set_search_mode(false);
        }
        // Trash, then the next note, from the sidebar page: the next note
        // shows on the hidden page, and never takes the focus.
        c.send(WinMsg::Open(PathBuf::from("Gift ideas.md")));
    }));
    step(Box::new(|c, _| c.send(WinMsg::ToggleSidebar)));
    step(Box::new(|c, _| {
        c.sidebar_focus_for_checks();
        c.send(WinMsg::Trash(TrashMsg::Request(PathBuf::from(
            "Gift ideas.md",
        ))));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: trash, then the next note, stays on the sidebar page",
            c.pages() == "sidebar",
            || c.pages().into(),
        );
        r.check(
            "narrow: trash, then the next note: the focus stays on the sidebar page",
            c.focus_in_sidebar() && !c.focus_in_note(),
            || format!("{:?}", c.focus().map(|f| f.type_().name())),
        );
        c.type_text(TYPED);
    }));
    step(Box::new(|_, _| {}));
    step(Box::new(|_, _| {}));
    step(Box::new(|_, _| {}));
    step(Box::new(|c, r| {
        r.check(
            "narrow: typing after a trash doesn't reach any note",
            !c.vault_has(TYPED),
            || "a note on disk has the typed text".into(),
        );
        c.send(WinMsg::ToggleSidebar);
    }));
    // Picks from the switcher and from a search result show the note page,
    // its body focused.
    step(Box::new(|c, _| {
        c.send(WinMsg::ToggleSidebar);
        c.send(WinMsg::QuickChoice(Choice::Open {
            path: PathBuf::from(OTHER),
            new_window: false,
        }));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: a quick switcher pick shows the note page, focused",
            c.pages() == "note" && c.focus_in_note(),
            || format!("{} {}", c.pages(), c.focus_in_note()),
        );
        c.send(WinMsg::Side(SideMsg::SearchFor("restic".into())));
    }));
    step(Box::new(|c, _| {
        c.send(WinMsg::Side(SideMsg::SearchEvent(SearchOut::Open(
            list_page::Open {
                path: PathBuf::from(NOTE),
                to: Goto::Top,
                new_window: false,
            },
        ))));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: a search result shows the note page",
            c.pages() == "note",
            || c.pages().into(),
        );
        c.send(WinMsg::Side(SideMsg::SearchEvent(SearchOut::Close)));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: closing the search from the note page focuses the note",
            c.pages() == "note" && c.focus_in_note(),
            || format!("{} {}", c.pages(), c.focus_in_note()),
        );
    }));
    // G1: below 500 sp, the summary row.
    step(Box::new(|c, r| {
        let s = c.summary_text();
        r.check(
            "compact: the summary row says G1's values",
            s == summary_now(),
            || format!("{s:?}"),
        );
        r.check("compact: the rows are folded", !c.rows_shown(), String::new);
        if let Some(b) = c.summary() {
            b.emit_clicked();
        }
    }));
    step(Box::new(|c, r| {
        r.check(
            "compact: tapping the summary opens the block",
            c.rows_shown() && c.summary().is_none(),
            || format!("rows {}, summary {}", c.rows_shown(), c.summary().is_some()),
        );
        // Another note and back: folded again.
        c.send(WinMsg::Open(PathBuf::from(OTHER)));
        c.send(WinMsg::Open(PathBuf::from(NOTE)));
    }));
    step(Box::new(|c, r| {
        r.check(
            "compact: another note folds the block again",
            c.summary().is_some() && !c.rows_shown(),
            || format!("rows {}, summary {}", c.rows_shown(), c.summary().is_some()),
        );
        // G5: the backlinks in a bottom sheet.
        c.send(WinMsg::ShowBacklinks);
    }));
    step(Box::new(|c, r| {
        r.check(
            "compact: backlinks open a bottom sheet",
            c.sheet_open() && !c.popover_open(),
            || format!("sheet {}, popover {}", c.sheet_open(), c.popover_open()),
        );
        r.check(
            "compact: Ctrl+Shift+B puts the focus in the sheet",
            c.focus_in_sheet(),
            || format!("{:?}", c.focus().map(|f| f.type_().name())),
        );
        let n = c.sheet_rows();
        r.check(
            "compact: the sheet lists the three linking notes",
            n == 3,
            || format!("{n} rows"),
        );
        c.close_backlinks();
    }));
    step(Box::new(|c, r| {
        r.check(
            "compact: closing the sheet gives the focus back to the note",
            c.focus_in_note(),
            || format!("{:?}", c.focus().map(|f| f.type_().name())),
        );
        if let Some(b) = c.summary() {
            b.emit_clicked();
        }
        c.resize(560, 640);
    }));
    // Between 500 and 600 sp: separate pages, the full block, the popover.
    step(Box::new(|c, r| {
        r.check(
            "560 px: still separate pages",
            c.pages() == "note" && c.back_arrow(),
            || c.pages().into(),
        );
        r.check(
            "560 px: the full block",
            c.rows_shown() && c.summary().is_none(),
            || format!("rows {}, summary {}", c.rows_shown(), c.summary().is_some()),
        );
        c.send(WinMsg::ShowBacklinks);
    }));
    step(Box::new(|c, r| {
        r.check(
            "560 px: backlinks open the popover",
            c.popover_open() && !c.sheet_open(),
            || format!("sheet {}, popover {}", c.sheet_open(), c.popover_open()),
        );
        c.close_backlinks();
        c.resize(480, 640);
    }));
    step(Box::new(|c, r| {
        r.check(
            "back under 500 sp: the block is folded again",
            c.summary().is_some() && !c.rows_shown(),
            || format!("rows {}, summary {}", c.rows_shown(), c.summary().is_some()),
        );
        c.resize(560, 640);
    }));
    // Crossing 500 sp keeps the focus where it was (the breakpoint bin
    // drops it; the window gives it back).
    step(Box::new(|c, _| {
        if let Some(v) = find::<crate::editor::view::LiveView>(c.note_page().upcast_ref()) {
            v.grab_focus();
        }
        c.resize(480, 640);
    }));
    step(Box::new(|c, r| {
        let body = c
            .focus()
            .is_some_and(|f| f.is::<crate::editor::view::LiveView>());
        r.check("crossing 500 sp keeps the note body focused", body, || {
            format!("{:?}", c.focus().map(|f| f.type_().name()))
        });
        c.resize(560, 640);
    }));
    // A value being edited isn't folded away by narrowing (§20).
    step(Box::new(|c, _| {
        let entry = c
            .mapped_with_class("property-list")
            .first()
            .and_then(find::<gtk::Text>);
        if let Some(e) = entry {
            e.grab_focus();
        }
    }));
    step(Box::new(|c, r| {
        r.check(
            "560 px: a property value has the focus",
            c.focus_in_properties(),
            || format!("{:?}", c.focus().map(|f| f.type_().name())),
        );
        c.resize(480, 640);
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrowing while a value is edited keeps the block open",
            c.rows_shown() && c.summary().is_none() && c.focus_in_properties(),
            || {
                format!(
                    "rows {}, summary {}, focus {}",
                    c.rows_shown(),
                    c.summary().is_some(),
                    c.focus_in_properties()
                )
            },
        );
        c.resize(1000, 700);
    }));
    // Wide: both panes, no back arrow, the sidebar's own toggle.
    step(Box::new(|c, r| {
        r.check(
            "1000 px: sidebar and note side by side",
            c.pages() == "both",
            || c.pages().into(),
        );
        r.check("1000 px: no back arrow", !c.back_arrow(), String::new);
        r.check(
            "1000 px: the sidebar's Hide Sidebar button",
            c.toggle_on(&c.sidebar_page()),
            String::new,
        );
        let w = c.sidebar_page().width();
        r.check("1000 px: the sidebar is 272 px", w == 272, || {
            format!("{w}")
        });
        c.send(WinMsg::ShowBacklinks);
    }));
    step(Box::new(|c, r| {
        r.check(
            "1000 px: the backlinks popover opens",
            c.popover_open() && !c.sheet_open(),
            || format!("sheet {}, popover {}", c.sheet_open(), c.popover_open()),
        );
        c.close_backlinks();
        c.send(WinMsg::Find);
    }));
    // The find bar's entry keeps its natural width when wide (28 characters,
    // about 312 px), the count and arrows beside it.
    step(Box::new(|c, r| {
        let w = c.find_entry().map_or(0, |e| e.width());
        r.check(
            "1000 px: the find bar's entry is its natural width",
            (280..=340).contains(&w),
            || format!("{w} px"),
        );
        if let Some(bar) = c
            .find_entry()
            .and_then(|e| e.ancestor(gtk::SearchBar::static_type()))
            .and_then(|b| b.downcast::<gtk::SearchBar>().ok())
        {
            bar.set_search_mode(false);
        }
        // F9 while wide hides the sidebar.
        c.send(WinMsg::ToggleSidebar);
    }));
    step(Box::new(|c, r| {
        r.check("wide F9: the note alone", c.pages() == "note", || {
            c.pages().into()
        });
        r.check("wide F9: no back arrow", !c.back_arrow(), String::new);
        r.check(
            "wide F9: Show Sidebar in the note header",
            c.toggle_on(&c.note_page()),
            String::new,
        );
        r.check(
            "wide F9: the choice is saved",
            c.sidebar_shown_saved() == Some(false),
            || format!("{:?}", c.sidebar_shown_saved()),
        );
        c.resize(480, 640);
    }));
    step(Box::new(|c, r| {
        r.check(
            "hidden, then narrow: the note page",
            c.pages() == "note" && c.back_arrow(),
            || c.pages().into(),
        );
        r.check(
            "hidden, then narrow: no Show Sidebar button",
            !c.toggle_on(&c.note_page()),
            String::new,
        );
        c.send(WinMsg::ToggleSidebar);
    }));
    step(Box::new(|c, r| {
        r.check(
            "hidden, narrow F9: the sidebar page",
            c.pages() == "sidebar",
            || c.pages().into(),
        );
        c.resize(1000, 700);
    }));
    step(Box::new(|c, r| {
        r.check(
            "hidden stays hidden after widening",
            c.pages() == "note",
            || c.pages().into(),
        );
        r.check(
            "hidden: still saved hidden",
            c.sidebar_shown_saved() == Some(false),
            || format!("{:?}", c.sidebar_shown_saved()),
        );
        c.send(WinMsg::ToggleSidebar);
        c.resize(700, 640);
    }));
    // Showing the sidebar never widens the window.
    step(Box::new(|c, r| {
        r.check("700 px: side by side", c.pages() == "both", || {
            c.pages().into()
        });
        r.check(
            "700 px: showing the sidebar keeps the width",
            c.outer() == 700,
            || format!("{} px", c.outer()),
        );
        c.resize(1000, 700);
        c.send(WinMsg::Open(PathBuf::from(WIDE)));
    }));
    // §6.1 G12: the window shrinks back after a wide note.
    step(Box::new(|c, _| c.resize(360, 640)));
    step(Box::new(|c, r| {
        r.check(
            "after a wide note, the window shrinks to 360 px",
            c.outer() == 360,
            || format!("{} px", c.outer()),
        );
        let w = c.note_page().width();
        r.check(
            "360 px: the note page fills the window",
            w == c.win.width(),
            || format!("{w} of {}", c.win.width()),
        );
    }));
    // Two windows. Window 2 is narrow and has
    // the sheet, Keyboard Shortcuts and Preferences used before it closes;
    // its widgets must still go (the sheet and the backlinks button hold
    // each other only weakly; every closure on a window holds it weakly).
    let two: Rc<RefCell<Two>> = Rc::default();
    let t = two.clone();
    step(Box::new(move |c, _| {
        // Preferences over window 1 (Ctrl+, there).
        c.win.present();
        c.send(WinMsg::Open(PathBuf::from(NOTE)));
        c.resize(560, 640);
        relm4::main_application().activate_action("preferences", None);
        let id = c.vault.new_window(Some(PathBuf::from(OTHER)));
        let mut t = t.borrow_mut();
        t.id = Some(id);
        if let Some((w, _)) = c.vault.window_for_checks(id) {
            t.sheet = find::<adw::BottomSheet>(w.upcast_ref()).map(|s| s.downgrade());
            t.win = Some(w.downgrade());
            w.set_default_size(480, 640);
            w.present();
        }
    }));
    let t = two.clone();
    step(Box::new(move |c, r| {
        let Some(w2) = t.borrow().window() else {
            r.check("a second window opens", false, String::new);
            return;
        };
        r.check(
            "two windows: the second is active",
            w2.is_active() && !c.win.is_active(),
            || format!("first {}, second {}", c.win.is_active(), w2.is_active()),
        );
        // Ctrl+, in window 2 while Preferences is open over window 1.
        relm4::main_application().activate_action("preferences", None);
    }));
    let t = two.clone();
    step(Box::new(move |c, r| {
        let prefs = c
            .win
            .visible_dialog()
            .is_some_and(|d| d.is::<adw::PreferencesDialog>());
        r.check(
            "Ctrl+, in another window brings Preferences forward",
            prefs && c.win.is_active() && dialogs::<adw::PreferencesDialog>(&c.win) == 1,
            || {
                format!(
                    "over window 1 {prefs}, window 1 active {}, {} dialogs",
                    c.win.is_active(),
                    dialogs::<adw::PreferencesDialog>(&c.win)
                )
            },
        );
        if let Some(d) = c.win.visible_dialog() {
            d.close();
        }
        // Window 1 crosses 500 sp, its body focused, while window 2 is
        // the active one.
        if let Some(v) = find::<crate::editor::view::LiveView>(c.note_page().upcast_ref()) {
            v.grab_focus();
        }
        let w2 = t.borrow().window();
        if let Some(w2) = w2 {
            if let Some(v) = find::<crate::editor::view::LiveView>(w2.upcast_ref()) {
                v.grab_focus();
            }
            w2.present();
        }
    }));
    let t = two.clone();
    step(Box::new(move |c, r| {
        let Some(w2) = t.borrow().window() else {
            return;
        };
        r.check(
            "window 1 is inactive as it crosses 500 sp",
            !c.win.is_active() && w2.is_active(),
            || format!("first {}, second {}", c.win.is_active(), w2.is_active()),
        );
        // As window 1's breakpoint applies, window 2's focus moves (to its
        // back arrow). Window 1 must never pull it back to the widget that
        // had it then (the old code noted the active window's focus, and
        // gave that back).
        // The window's own bin and the 500 sp one inside it: either will do.
        let fired = Rc::new(Cell::new(false));
        for bin in all(c.win.upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<adw::BreakpointBin>().ok())
        {
            let (weak, two, fired) = (w2.downgrade(), t.clone(), fired.clone());
            bin.connect_current_breakpoint_notify(move |_| {
                let Some(w2) = weak.upgrade() else { return };
                if fired.replace(true) {
                    return;
                }
                let back = all(w2.upcast_ref()).into_iter().find(|w| {
                    w.downcast_ref::<gtk::Button>()
                        .is_some_and(|b| b.action_name().as_deref() == Some("navigation.pop"))
                        && w.is_mapped()
                });
                if let Some(b) = back {
                    b.grab_focus();
                    two.borrow_mut().focus = Some(b.downgrade());
                }
            });
        }
        c.resize(480, 640);
    }));
    let t = two.clone();
    step(Box::new(move |c, r| {
        let body = c
            .focus()
            .is_some_and(|f| f.is::<crate::editor::view::LiveView>());
        r.check(
            "an inactive window crossing 500 sp keeps its own body focused",
            body,
            || format!("{:?}", c.focus().map(|f| f.type_().name())),
        );
        let now = t
            .borrow()
            .window()
            .and_then(|w| gtk::prelude::GtkWindowExt::focus(&w));
        let moved_to = t.borrow().focus.as_ref().and_then(|f| f.upgrade());
        r.check(
            "an inactive window crossing 500 sp leaves the other window's focus",
            moved_to.is_some() && now == moved_to,
            || {
                format!(
                    "moved to {:?}, now {:?}",
                    moved_to.as_ref().map(|f| f.type_().name()),
                    now.as_ref().map(|f| f.type_().name())
                )
            },
        );
        // Wide, the tree focused, a note open; then narrow (§20): libadwaita
        // shows the note page and moves the focus to what last had it there,
        // the body (focused above); Burrow leaves it.
        c.resize(1000, 700);
    }));
    step(Box::new(|c, _| {
        c.sidebar_focus_for_checks();
        c.win.present();
    }));
    step(Box::new(|c, r| {
        r.check(
            "1000 px: the tree has the focus",
            c.focus_in_sidebar(),
            || format!("{:?}", c.focus().map(|f| f.type_().name())),
        );
        c.resize(480, 640);
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrowing from the tree with a note open: the note page's last focus, the body",
            c.pages() == "note"
                && c.focus()
                    .is_some_and(|f| f.is::<crate::editor::view::LiveView>()),
            || format!("{} {:?}", c.pages(), c.focus().map(|f| f.type_().name())),
        );
        // The summary row has the focus, and goes as the window widens
        // past 500 sp: the note page's own focus, the body, takes it.
        if let Some(b) = c.summary() {
            b.grab_focus();
        }
    }));
    step(Box::new(|c, r| {
        let on_row = c
            .focus()
            .is_some_and(|f| f.has_css_class("property-summary"));
        r.check("480 px: the summary row has the focus", on_row, || {
            format!("{:?}", c.focus().map(|f| f.type_().name()))
        });
        c.resize(560, 640);
    }));
    step(Box::new(|c, r| {
        let body = c
            .focus()
            .is_some_and(|f| f.is::<crate::editor::view::LiveView>());
        r.check(
            "widening past 500 sp from the summary row: the body takes the focus",
            body,
            || format!("{:?}", c.focus().map(|f| f.type_().name())),
        );
    }));
    let t = two.clone();
    step(Box::new(move |c, _| {
        // Window 2, compact, opens and closes its sheet.
        if let Some(id) = t.borrow().id {
            c.vault.send(id, WinMsg::ShowBacklinks);
        }
    }));
    let t = two.clone();
    step(Box::new(move |_, r| {
        let Some(w2) = t.borrow().window() else {
            return;
        };
        let open = find::<adw::BottomSheet>(w2.upcast_ref()).is_some_and(|s| s.is_open());
        r.check(
            "window 2 (compact): backlinks open the sheet",
            open,
            String::new,
        );
        if let Some(s) = find::<adw::BottomSheet>(w2.upcast_ref()) {
            s.set_open(false);
        }
        // Ctrl+? twice over window 2.
        for _ in 0..2 {
            WidgetExt::activate_action(&w2, "win.shortcuts", None).ok();
        }
    }));
    let t = two.clone();
    step(Box::new(move |_, r| {
        let Some(w2) = t.borrow().window() else {
            return;
        };
        let n = dialogs::<adw::ShortcutsDialog>(&w2);
        r.check(
            "Ctrl+? twice: one Keyboard Shortcuts dialog",
            n == 1,
            || format!("{n} dialogs"),
        );
        close_dialogs(&w2);
        // Preferences over window 2 too (Ctrl+, there), then it closes with
        // the dialog on it.
        w2.present();
    }));
    let t = two.clone();
    step(Box::new(move |_, r| {
        let Some(w2) = t.borrow().window() else {
            return;
        };
        r.check("window 2 is active for Ctrl+,", w2.is_active(), String::new);
        relm4::main_application().activate_action("preferences", None);
    }));
    let t = two.clone();
    step(Box::new(move |c, r| {
        let Some(w2) = t.borrow().window() else {
            return;
        };
        r.check(
            "Ctrl+, in window 2: Preferences over window 2",
            w2.visible_dialog()
                .is_some_and(|d| d.is::<adw::PreferencesDialog>()),
            || format!("{:?}", w2.visible_dialog().map(|d| d.type_().name())),
        );
        close_dialogs(&w2);
        if let Some(id) = t.borrow().id {
            c.vault.send(id, WinMsg::Close);
        }
    }));
    step(Box::new(|_, _| {}));
    step(Box::new(|_, _| {}));
    step(Box::new(move |_, r| {
        let t = two.borrow();
        let tracked = t.sheet.is_some() && t.win.is_some();
        let sheet = t.sheet.as_ref().and_then(|w| w.upgrade()).is_some();
        let win = t.window().is_some();
        r.check(
            "a closed window's widgets are freed",
            tracked && !sheet && !win,
            || format!("tracked {tracked}, sheet alive {sheet}, window alive {win}"),
        );
    }));
    // The pickers (NAV-04, NAV-02): last, as they make and move notes.
    for f in super::pickers::steps() {
        step(Box::new(move |c, r| f(&c.vault, &c.win, r)));
    }
    s
}

/// Run the checks on window 1, then quit.
pub fn run(vault: &Vault) {
    let vault = vault.clone();
    // Let the window open and the index build.
    glib::timeout_add_local_once(Duration::from_millis(2500), move || {
        let Some((win, _)) = vault.window_for_checks(WinId(1)) else {
            Report::new(false)
                .with_prefix("LAYOUT: ", Stream::Stderr)
                .check("a window opened for the probe", false, || {
                    "no window 1".into()
                });
            vault.close_all();
            std::process::exit(1);
        };
        let ctx = Rc::new(Ctx { vault, win });
        let report = Rc::new(RefCell::new(
            Report::new(false).with_prefix("LAYOUT: ", Stream::Stderr),
        ));
        let queue = StepQueue::default();
        for (n, f) in steps().into_iter().enumerate() {
            let (ctx, report) = (ctx.clone(), report.clone());
            let pause = if n == 0 { 0 } else { PAUSE_MS };
            queue.push(pause, Box::new(move || f(&ctx, &mut report.borrow_mut())));
        }
        // Let the last step settle before the report.
        queue.push(PAUSE_MS, Box::new(|| {}));
        queue.run(move || {
            let r = report.borrow();
            eprintln!(
                "LAYOUT PROBE: {} PASS / {} FAIL -> {}",
                r.passed(),
                r.failed(),
                if r.ok() { "PASS" } else { "FAIL" }
            );
            let code = i32::from(!r.ok());
            ctx.vault.close_all();
            if code != 0 {
                std::process::exit(code);
            }
        });
    });
}
