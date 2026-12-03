//! The adaptive layout checks (WIN-04, boards G1 to G5; developer check, not
//! a user feature). `BURROW_LAYOUT_PROBE=1 burrow`, on the sample vault
//! `tools/xvfb/vaults/Notes` (its window opens 360 px wide on "Home server
//! setup"), drives window 1 through its sizes and pages with the window's
//! own messages and widgets, prints one PASS or FAIL line per check and a
//! total, and quits:
//!
//! ```sh
//! BURROW_XVFB_CONTAINER=burrow-xvfb-t1 BURROW_APP_ENV=BURROW_LAYOUT_PROBE=1 \
//!   tools/xvfb/app.sh layout "wait 40" tools/xvfb/vaults/Notes
//! grep LAYOUT shots/layout.log
//! ```
//!
//! What it reads is what the user sees: which pages and buttons are mapped,
//! the window's allocated width, the summary row's text, whether the sheet
//! or the popover is open.

use crate::app::sidebar::SidebarEvent;
use crate::app::vault::{Vault, WinId};
use crate::app::window::WinMsg;
use relm4::adw::prelude::*;
use relm4::gtk::glib;
use relm4::{adw, gtk};
use std::cell::RefCell;
use std::collections::VecDeque;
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
const SUMMARY: &str = "In progress · 2 tags · 14 Nov";

#[derive(Default)]
struct Report {
    pass: u32,
    fail: u32,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl FnOnce() -> String) {
        if ok {
            self.pass += 1;
            eprintln!("LAYOUT: PASS {name}");
        } else {
            self.fail += 1;
            eprintln!("LAYOUT: FAIL {name}: {}", detail());
        }
    }
}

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

    fn sidebar_shown_saved(&self) -> Option<bool> {
        self.vault.window_for_checks(WinId(1)).map(|(_, s)| s)
    }
}

/// `w` and everything under it, popovers included.
fn all(w: &gtk::Widget) -> Vec<gtk::Widget> {
    let mut out = vec![w.clone()];
    let mut child = w.first_child();
    while let Some(c) = child {
        out.extend(all(&c));
        child = c.next_sibling();
    }
    out
}

fn find<T: IsA<gtk::Widget>>(w: &gtk::Widget) -> Option<T> {
    all(w).into_iter().find_map(|w| w.downcast::<T>().ok())
}

type Step = Box<dyn FnOnce(&Ctx, &mut Report)>;

/// The steps, each run `PAUSE` after the one before (time for a resize or a
/// page change to be drawn).
const PAUSE: Duration = Duration::from_millis(500);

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
    // F9 switches pages, and the sidebar page fills the window (Ben's M3
    // feedback: never two thirds of it).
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
        c.send(WinMsg::Back);
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: Alt+Left with history stays on the note page",
            c.pages() == "note",
            || c.pages().into(),
        );
        // Now at the top of history: Alt+Left shows the sidebar page.
        c.send(WinMsg::Back);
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
        c.send(WinMsg::SearchFor("restic".into()));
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
        c.send(WinMsg::SearchToggled(false));
        c.send(WinMsg::ToggleSidebar);
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: closing the search, then F9: the note page",
            c.pages() == "note",
            || c.pages().into(),
        );
        c.send(WinMsg::ShowTag("homelab".into()));
    }));
    step(Box::new(|c, r| {
        r.check(
            "narrow: the tag filter shows the sidebar page",
            c.pages() == "sidebar",
            || c.pages().into(),
        );
        c.send(WinMsg::TagEvent(crate::app::tag_view::TagOut::Close));
        c.send(WinMsg::Sidebar(SidebarEvent::Open(PathBuf::from(NOTE))));
    }));
    // G1: below 500 sp, the summary row.
    step(Box::new(|c, r| {
        let s = c.summary_text();
        r.check(
            "compact: the summary row says G1's values",
            s == SUMMARY,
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
        let n = c.sheet_rows();
        r.check(
            "compact: the sheet lists the three linking notes",
            n == 3,
            || format!("{n} rows"),
        );
        c.close_backlinks();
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
    // Showing the sidebar never widens the window (Ben's M3 feedback).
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
    s
}

/// Run the checks on window 1, then quit.
pub fn run(vault: &Vault) {
    let vault = vault.clone();
    // Let the window open and the index build.
    glib::timeout_add_local_once(Duration::from_millis(2500), move || {
        let Some((win, _)) = vault.window_for_checks(WinId(1)) else {
            eprintln!("LAYOUT PROBE: no window");
            vault.close_all();
            return;
        };
        let ctx = Rc::new(Ctx { vault, win });
        let report = Rc::new(RefCell::new(Report::default()));
        let queue: Rc<RefCell<VecDeque<Step>>> = Rc::new(RefCell::new(steps().into()));
        next(ctx, report, queue);
    });
}

fn next(ctx: Rc<Ctx>, report: Rc<RefCell<Report>>, queue: Rc<RefCell<VecDeque<Step>>>) {
    let step = queue.borrow_mut().pop_front();
    match step {
        Some(f) => {
            f(&ctx, &mut report.borrow_mut());
            glib::timeout_add_local_once(PAUSE, move || next(ctx, report, queue));
        }
        None => {
            let r = report.borrow();
            eprintln!(
                "LAYOUT PROBE: {} PASS / {} FAIL -> {}",
                r.pass,
                r.fail,
                if r.fail == 0 { "PASS" } else { "FAIL" }
            );
            ctx.vault.close_all();
        }
    }
}
