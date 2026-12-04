//! The accessibility audit (ED-23; developer check, not a user feature).
//! `BURROW_A11Y_AUDIT=1 burrow`, on the sample vault `tools/xvfb/vaults/Notes`,
//! opens every screen in turn: the window wide and narrow, its popovers and
//! menus, the dialogs, the sidebar's pages, find, a banner and a toast (with
//! no vault: the welcome window). For each it prints `A11Y-SCREEN name` on
//! stderr and waits for a line on stdin; then it prints what the keyboard
//! can't reach, closes the screen and moves on. The AT-SPI side (names and
//! roles, and the editor's accessible text) is `tools/xvfb/a11y-audit.py`,
//! which runs Burrow, reads these lines and walks the tree over D-Bus while
//! the screen waits:
//!
//! ```sh
//! BURROW_XVFB_CONTAINER=burrow-xvfb-t4 tools/xvfb/a11y-audit.sh
//! ```
//!
//! The keyboard check is GTK's own Tab chain: `child_focus` from the
//! screen's root, forward and back, as Tab and Shift+Tab move it, then the
//! arrow keys from each stop. A control is reached when the focus lands on
//! it or in it, or in the list or text view it belongs to (their rows and
//! text are reached with the arrows). Widgets in the note's text are the
//! editor's overlays and popovers: the text keeps the focus, and each has a
//! keyboard equivalent instead (ED-23), listed as `OVERLAY`. A list that
//! never takes the focus, beside an entry that does and passes it the
//! arrows (the quick switcher), is listed as `ROUTED`.
//!
//! Lines on stderr:
//! - `A11Y-SCREEN name`: the screen is ready for the AT-SPI walk.
//! - `A11Y-KEYS screen UNREACHED description`: a control Tab never reaches.
//! - `A11Y-KEYS screen CLICK-ONLY description`: a widget with a click
//!   gesture that isn't a control and has no control around it.
//! - `A11Y-KEYS screen OVERLAY description`, `ROUTED description`.
//! - `A11Y-KEYS screen checked …`: what was checked.
//! - `A11Y-TEXT`, `A11Y-BUFFER`: the editor-text screen's buffer side.
//! - `A11Y-END`: every screen is done; the app quits.

use crate::app::vault::{Vault, WinId};
use crate::app::window::WinMsg;
use relm4::adw::prelude::*;
use relm4::gtk::glib;
use relm4::{adw, gtk};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

/// Whether the audit was asked for.
pub fn requested() -> bool {
    std::env::var_os("BURROW_A11Y_AUDIT").is_some()
}

const NOTE: &str = "Homelab/Home server setup.md";

/// What a screen's steps see.
pub struct Ctx {
    vault: Option<Vault>,
}

impl Ctx {
    fn vault(&self) -> &Vault {
        self.vault.as_ref().expect("a vault")
    }

    fn send(&self, msg: WinMsg) {
        self.vault().send(WinId(1), msg);
    }

    fn win(&self) -> Option<gtk::Window> {
        let v = self.vault.as_ref()?;
        v.window_for_checks(WinId(1)).map(|(w, _)| w.upcast())
    }

    fn act(&self, name: &str, target: Option<&glib::Variant>) {
        if let Some(w) = self.win() {
            let _ = w.activate_action(name, target);
        }
    }

    fn resize(&self, w: i32, h: i32) {
        if let Some(win) = self.win() {
            win.set_default_size(w, h);
        }
    }
}

/// `w` and everything under it, popovers included.
pub fn all(w: &gtk::Widget) -> Vec<gtk::Widget> {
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

/// The widget a screen is about: an open dialog, else the newest open
/// popover, else the window. Toplevels other than the note windows (the
/// welcome window) are their own roots.
fn screen_root(ctx: &Ctx) -> Option<gtk::Widget> {
    let Some(win) = ctx.win() else {
        return gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| w.is_mapped());
    };
    let widgets = all(win.upcast_ref());
    // The open backlinks sheet (G5) holds the focus while it is open.
    if let Some(sheet) = widgets
        .iter()
        .find_map(|w| w.downcast_ref::<adw::BottomSheet>())
        .filter(|s| s.is_open())
        .and_then(|s| s.sheet())
    {
        return Some(sheet);
    }
    if let Some(d) = widgets
        .iter()
        .rev()
        .find(|w| w.is::<adw::Dialog>() && w.is_mapped())
    {
        // A popover opened from the dialog is the screen.
        if let Some(p) = all(d)
            .into_iter()
            .rev()
            .find(|w| w.is::<gtk::Popover>() && w.is_mapped())
        {
            return Some(p);
        }
        return Some(d.clone());
    }
    if let Some(p) = widgets
        .iter()
        .rev()
        .find(|w| w.is::<gtk::Popover>() && w.is_mapped())
    {
        return Some(p.clone());
    }
    Some(win.upcast())
}

/// A control: something a user acts on.
fn is_control(w: &gtk::Widget) -> bool {
    w.is::<gtk::Button>()
        || w.is::<gtk::CheckButton>()
        || w.is::<gtk::Switch>()
        || w.is::<gtk::Text>()
        || w.is::<gtk::TextView>()
        || w.is::<gtk::Scale>()
        || w.is::<gtk::Calendar>()
        || w.is::<gtk::ListView>()
        || w.is::<gtk::GridView>()
        || w.is::<gtk::ColumnView>()
        || w
            .downcast_ref::<gtk::ListBoxRow>()
            .is_some_and(|r| r.is_activatable())
        || ["GtkModelButton", "AdwBackButton"].contains(&w.type_().name())
        // Burrow's own focusable widgets that act on a click (a chip).
        || (w.is_focusable() && has_click(w) && !internal_click(w))
}

/// Containers whose items the arrow keys move between, once Tab is in.
fn is_roving(w: &gtk::Widget) -> bool {
    w.is::<gtk::ListView>()
        || w.is::<gtk::GridView>()
        || w.is::<gtk::ColumnView>()
        || w.is::<gtk::ListBox>()
        || w.is::<gtk::FlowBox>()
        || w.is::<gtk::TextView>()
        // Burrow's own: a date picker's days (the arrow keys), a property's
        // chips (Left and Right from its entry).
        || w.has_css_class("date-grid")
        || w.has_css_class("property-chips")
}

fn has_click(w: &gtk::Widget) -> bool {
    let controllers = w.observe_controllers();
    (0..controllers.n_items()).any(|i| {
        controllers
            .item(i)
            .is_some_and(|c| c.is::<gtk::GestureClick>())
    })
}

/// GTK's and libadwaita's own widgets that carry a click gesture for their
/// own reasons (text selection, a list's rows, a window's frame).
fn internal_click(w: &gtk::Widget) -> bool {
    let t = w.type_().name();
    [
        "GtkText",
        "GtkTextView",
        "GtkSourceView",
        "GtkListItemWidget",
        "GtkListView",
        "GtkColumnView",
        "GtkGridView",
        "GtkListBox",
        "GtkLabel",
        "GtkWindowHandle",
        "GtkHeaderBar",
        "AdwHeaderBar",
        "GtkPopover",
        "GtkPopoverMenu",
        "GtkPopoverContent",
        "GtkScrolledWindow",
        "GtkScrollbar",
        "GtkRange",
        "GtkSpinButton",
        "GtkEntry",
        "GtkSearchEntry",
        "GtkPasswordEntry",
        "GtkCalendar",
        "GtkPaned",
        "AdwBottomSheet",
        "AdwSheetControls",
        "AdwNavigationView",
        "AdwSwipeTracker",
        "AdwDialog",
        "AdwFloatingSheet",
        "AdwToastWidget",
        "GtkTreeExpander",
        "GtkFlowBox",
        "GtkFlowBoxChild",
        "GtkWindow",
    ]
    .contains(&t)
        || w.is::<gtk::Window>()
        || w.is::<gtk::Range>()
}

/// What a widget is, for a report line: its type, CSS classes, label or
/// tooltip.
pub fn describe(w: &gtk::Widget) -> String {
    let mut s = w.type_().name().to_string();
    let classes = w.css_classes();
    if !classes.is_empty() {
        s.push_str(&format!(
            " .{}",
            classes
                .iter()
                .map(|c| c.as_str())
                .collect::<Vec<_>>()
                .join(".")
        ));
    }
    let label = w
        .downcast_ref::<gtk::Button>()
        .and_then(|b| b.label())
        .map(|l| l.to_string())
        .or_else(|| {
            all(w)
                .into_iter()
                .find_map(|c| c.downcast::<gtk::Label>().ok())
                .map(|l| l.text().to_string())
        })
        .filter(|l| !l.is_empty());
    if let Some(l) = label {
        s.push_str(&format!(" “{}”", l.chars().take(40).collect::<String>()));
    }
    if let Some(t) = w.tooltip_text() {
        s.push_str(&format!(" tooltip “{t}”"));
    }
    if let Some(a) = w
        .downcast_ref::<gtk::Actionable>()
        .and_then(|a| a.action_name())
    {
        s.push_str(&format!(" action {a}"));
    }
    s
}

/// The widgets Tab and Shift+Tab put the focus on, from `root`, starting
/// where the focus is now. The focus is put back afterwards.
fn tab_chain(root: &gtk::Widget) -> Vec<gtk::Widget> {
    let Some(top) = root.root() else {
        return Vec::new();
    };
    let start = top.focus();
    // Where the focus is now counts: a dialog's entry, focused as it opens,
    // may be its only stop.
    let mut seen: Vec<gtk::Widget> = start
        .iter()
        .filter(|f| *f == root || f.is_ancestor(root))
        .cloned()
        .collect();
    for dir in [
        gtk::DirectionType::TabForward,
        gtk::DirectionType::TabBackward,
    ] {
        if let Some(s) = &start {
            s.grab_focus();
        }
        for _ in 0..400 {
            if !root.child_focus(dir) {
                break;
            }
            let Some(f) = top.focus() else { break };
            if seen.contains(&f) {
                break;
            }
            seen.push(f);
        }
    }
    match &start {
        Some(s) => {
            s.grab_focus();
        }
        None => top.set_focus(None::<&gtk::Widget>),
    }
    seen
}

/// The widgets the arrow keys reach from the Tab stops (GTK's own focus
/// moves: a view switcher's buttons, a grid of buttons). Each stop is tried
/// in each direction, a few steps on.
fn arrow_reach(root: &gtk::Widget, chain: &[gtk::Widget]) -> Vec<gtk::Widget> {
    use gtk::DirectionType as D;
    let Some(top) = root.root() else {
        return Vec::new();
    };
    let start = top.focus();
    let mut out: Vec<gtk::Widget> = Vec::new();
    for f in chain.iter().take(80) {
        for dir in [D::Right, D::Down, D::Left, D::Up] {
            f.grab_focus();
            for _ in 0..4 {
                if !root.child_focus(dir) {
                    break;
                }
                match top.focus() {
                    Some(n) if !chain.contains(&n) && !out.contains(&n) => out.push(n),
                    Some(_) => {}
                    None => break,
                }
            }
        }
    }
    match &start {
        Some(s) => {
            s.grab_focus();
        }
        None => top.set_focus(None::<&gtk::Widget>),
    }
    out
}

/// Print what the keyboard can't reach on this screen.
fn keys_report(screen: &str, root: &gtk::Widget) {
    // A suggestion popover's entry is outside it, in the window.
    let focus_now = root.root().and_then(|r| r.focus());
    let chain = tab_chain(root);
    if std::env::var_os("BURROW_A11Y_DEBUG").is_some() {
        for f in &chain {
            eprintln!("DEBUG {screen} chain {}", describe(f));
        }
    }
    let arrows = arrow_reach(root, &chain);
    let reached = |w: &gtk::Widget| {
        chain.iter().any(|f| f == w || f.is_ancestor(w))
            || arrows.iter().any(|f| f == w || f.is_ancestor(w))
            || std::iter::successors(w.parent(), |p| p.parent())
                .take_while(|p| p != root)
                .any(|p| is_roving(&p) && chain.iter().any(|f| f == &p || f.is_ancestor(&p)))
    };
    let in_text = |w: &gtk::Widget| {
        std::iter::successors(w.parent(), |p| p.parent()).any(|p| p.is::<gtk::TextView>())
    };
    // A list that never takes the focus, beside an entry that keeps it and
    // passes it Up, Down and Enter (the quick switcher, a suggestion list).
    let routed = |w: &gtk::Widget| {
        std::iter::successors(w.parent(), |p| p.parent())
            .take_while(|p| p != root)
            .any(|p| p.is::<gtk::ListBox>() && !p.is_focusable())
            && (chain.iter().any(|f| f.is::<gtk::Text>())
                || focus_now.as_ref().is_some_and(|f| f.is::<gtk::Text>()))
    };
    let widgets: Vec<gtk::Widget> = all(root)
        .into_iter()
        .filter(|w| w.is_mapped() && w.is_sensitive())
        .collect();
    let mut controls = 0;
    for w in &widgets {
        if is_control(w) {
            // Inside another control (a button's inner parts): judged as that.
            let inside_control = std::iter::successors(w.parent(), |p| p.parent())
                .take_while(|p| p != root)
                .any(|p| is_control(&p) && !p.is::<gtk::TextView>());
            if inside_control && !w.is::<gtk::Text>() {
                continue;
            }
            controls += 1;
            if in_text(w) && !w.is::<gtk::TextView>() {
                eprintln!("A11Y-KEYS {screen} OVERLAY {}", describe(w));
            } else if !reached(w) && routed(w) {
                eprintln!("A11Y-KEYS {screen} ROUTED {}", describe(w));
            } else if !reached(w) {
                eprintln!("A11Y-KEYS {screen} UNREACHED {}", describe(w));
            }
        } else if has_click(w) && !internal_click(w) && w.can_target() {
            // A click on it acts on a control around it or in it (a row's
            // menu, a field that focuses its entry): that control is the
            // keyboard's way in.
            let in_control = std::iter::successors(Some(w.clone()), |p| p.parent())
                .take_while(|p| p != root)
                .any(|p| is_control(&p) || p.is::<gtk::ListBoxRow>())
                || chain.iter().any(|f| f.is_ancestor(w))
                // A field's text, whose entry beside it is the way in.
                || w
                    .parent()
                    .is_some_and(|p| chain.iter().any(|f| f.is_ancestor(&p)));
            if !in_control {
                eprintln!("A11Y-KEYS {screen} CLICK-ONLY {}", describe(w));
            }
        }
    }
    eprintln!(
        "A11Y-KEYS {screen} checked {controls} controls, Tab reaches {}, on {}",
        chain.len(),
        root.type_().name()
    );
}

/// One screen: how to open it and how to close it again.
pub struct Screen {
    pub name: &'static str,
    pub open: Box<dyn Fn(&Ctx)>,
    pub close: Box<dyn Fn(&Ctx)>,
}

fn screen(
    name: &'static str,
    open: impl Fn(&Ctx) + 'static,
    close: impl Fn(&Ctx) + 'static,
) -> Screen {
    Screen {
        name,
        open: Box::new(open),
        close: Box::new(close),
    }
}

fn nothing(_: &Ctx) {}

/// Close whatever popover or dialog is open over window 1.
fn close_over(ctx: &Ctx) {
    let Some(win) = ctx.win() else { return };
    for w in all(win.upcast_ref()).into_iter().rev() {
        if let Some(d) = w.downcast_ref::<adw::Dialog>()
            && w.is_mapped()
        {
            d.force_close();
        } else if let Some(p) = w.downcast_ref::<gtk::Popover>()
            && w.is_mapped()
        {
            p.popdown();
        }
    }
}

/// The first mapped menu button under window 1 that `pick` takes, popped up.
fn pop_menu_button(c: &Ctx, pick: impl Fn(&gtk::MenuButton) -> bool) {
    if let Some(win) = c.win()
        && let Some(b) = all(win.upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::MenuButton>().ok())
            .find(|b| b.is_mapped() && pick(b))
    {
        b.popup();
    }
}

/// Whether `w` is inside a widget with `class`.
fn under(w: &impl IsA<gtk::Widget>, class: &str) -> bool {
    std::iter::successors(w.parent(), |p| p.parent()).any(|p| p.has_css_class(class))
}

/// The note's text view (the one with the most text).
fn note_view(c: &Ctx) -> Option<gtk::TextView> {
    let win = c.win()?;
    all(win.upcast_ref())
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::TextView>().ok())
        .filter(|v| v.is_mapped())
        .max_by_key(|v| v.buffer().char_count())
}

/// Put the note's cursor just after the first `text`, focused.
fn cursor_after(c: &Ctx, text: &str) {
    let Some(v) = note_view(c) else { return };
    let b = v.buffer();
    let all_text = b.text(&b.start_iter(), &b.end_iter(), true);
    if let Some(i) = all_text.find(text) {
        let chars = all_text[..i + text.len()].chars().count();
        b.place_cursor(&b.iter_at_offset(i32::try_from(chars).unwrap_or(0)));
    }
    v.grab_focus();
}

/// The buffer's side of the editor-text check: its length with and without
/// the hidden text, and the cursor's offset in each.
fn text_facts(c: &Ctx) {
    let Some(v) = note_view(c) else { return };
    let b = v.buffer();
    let cursor = b.iter_at_mark(&b.get_insert());
    let all_text = b.text(&b.start_iter(), &b.end_iter(), true);
    let shown = b.text(&b.start_iter(), &b.end_iter(), false);
    let before = b.text(&b.start_iter(), &cursor, false);
    eprintln!(
        "A11Y-TEXT buffer {} chars, {} shown; cursor at {} ({} shown before it), line {}",
        all_text.chars().count(),
        shown.chars().count(),
        cursor.offset(),
        before.chars().count(),
        cursor.line()
    );
    // The whole buffer, hidden text included, for the walker to compare
    // AT-SPI's offsets with (hex: one line, any text).
    let hex: String = all_text.bytes().map(|b| format!("{b:02x}")).collect();
    eprintln!("A11Y-BUFFER {} {hex}", cursor.offset());
}

/// GTK's way out of a text view is Ctrl+Tab and Ctrl+Shift+Tab (Tab
/// indents or moves between table cells): the editor's keys must let them
/// through on a plain line, a list item and a table row.
fn leave_text_check(c: &Ctx) {
    use gtk::gdk::{Key, ModifierType as M};
    let Some(v) = note_view(c) else { return };
    for (place, at) in [
        ("a plain line", "Running on"),
        ("a list item", "Set up"),
        ("a table row", "| Jellyfin"),
    ] {
        cursor_after(c, at);
        for (keys, mods) in [
            ("Ctrl+Tab", M::CONTROL_MASK),
            ("Ctrl+Shift+Tab", M::CONTROL_MASK | M::SHIFT_MASK),
        ] {
            let key = if mods.contains(M::SHIFT_MASK) {
                Key::ISO_Left_Tab
            } else {
                Key::Tab
            };
            if press(v.upcast_ref(), key, mods) {
                eprintln!(
                    "A11Y-KEYS editor text UNREACHED the editor keeps {keys} on {place}: the focus can't leave the text"
                );
            }
        }
    }
    // The check reaches the editor's keys: plain Tab in a table is taken
    // (the next cell, ED-14), and moving between cells changes no text.
    cursor_after(c, "| Jellyfin");
    if !press(v.upcast_ref(), Key::Tab, M::empty()) {
        eprintln!(
            "A11Y-KEYS editor text UNREACHED the Ctrl+Tab check doesn't reach the editor's keys"
        );
    }
    eprintln!(
        "A11Y-KEYS editor text checked Ctrl+Tab and Ctrl+Shift+Tab pass through on 3 kinds of line"
    );
}

/// A key press, as GTK delivers it to `w`'s key controllers (there is no
/// window manager under Xvfb, so real keys don't arrive).
fn press(w: &gtk::Widget, key: gtk::gdk::Key, mods: gtk::gdk::ModifierType) -> bool {
    let controllers = w.observe_controllers();
    for i in 0..controllers.n_items() {
        // Burrow's own key controllers only: GTK's and GtkSourceView's
        // need a real event.
        if let Some(k) = controllers
            .item(i)
            .and_then(|c| c.downcast::<gtk::EventControllerKey>().ok())
            && k.name().as_deref() == Some("burrow-keys")
            && k.emit_by_name::<bool>(
                "key-pressed",
                &[&glib::translate::IntoGlib::into_glib(key), &0u32, &mods],
            )
        {
            return true;
        }
    }
    false
}

/// Type `text` into the note as keys would: each through the editor's key
/// handlers, inserted if none takes it (as the editor's own `type_text`).
fn type_keys(v: &gtk::TextView, text: &str) {
    let b = v.buffer();
    for ch in text.chars() {
        let key = {
            use glib::translate::FromGlib;
            // SAFETY: any keyval is a valid `Key`.
            unsafe { gtk::gdk::Key::from_glib(gtk::gdk::unicode_to_keyval(ch as u32)) }
        };
        if !press(v.upcast_ref(), key, gtk::gdk::ModifierType::empty()) {
            b.begin_user_action();
            b.insert_at_cursor(&ch.to_string());
            b.end_user_action();
        }
    }
}

/// Type `text` into the open dialog's entry.
fn type_in_dialog(c: &Ctx, text: &str) {
    let Some(win) = c.win() else { return };
    if let Some(d) = all(win.upcast_ref())
        .into_iter()
        .rev()
        .find(|w| w.is::<adw::Dialog>() && w.is_mapped())
        && let Some(e) = all(&d)
            .into_iter()
            .find_map(|w| w.dynamic_cast::<gtk::Editable>().ok())
    {
        e.set_text(text);
    }
}

fn preferences(_: &Ctx) {
    relm4::main_application().activate_action("preferences", None);
}

/// Show the Preferences dialog's page `n` (0: Editor, 1: Vault).
fn preferences_page(c: &Ctx, n: usize) {
    preferences(c);
    let Some(win) = c.win() else { return };
    if let Some(d) = find::<adw::PreferencesDialog>(win.upcast_ref()) {
        let pages: Vec<adw::PreferencesPage> = all(d.upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<adw::PreferencesPage>().ok())
            .collect();
        if let Some(p) = pages.get(n) {
            d.set_visible_page(p);
        }
    }
}

fn open_note(c: &Ctx) {
    c.send(WinMsg::Open(PathBuf::from(NOTE)));
}

fn screens() -> Vec<Screen> {
    use gtk::gdk::{Key, ModifierType as M};
    vec![
        // The window, wide (A1, A2).
        screen(
            "wide window",
            |c| {
                c.resize(1000, 700);
                open_note(c);
            },
            nothing,
        ),
        // What a screen reader gets of the note's text (ED-23): the walker
        // reads it over AT-SPI; this prints the buffer's side.
        screen(
            "editor text",
            |c| {
                cursor_after(c, "Install **Fedora");
                text_facts(c);
            },
            leave_text_check,
        ),
        // The same in raw mode (Ctrl+M, ED-06): nothing is hidden.
        screen(
            "editor text raw",
            |c| {
                c.send(WinMsg::SetRaw(true));
                let c2 = Ctx {
                    vault: c.vault.clone(),
                };
                glib::timeout_add_local_once(Duration::from_millis(300), move || {
                    cursor_after(&c2, "Install **Fedora");
                    text_facts(&c2);
                });
            },
            |c| c.send(WinMsg::SetRaw(false)),
        ),
        screen(
            "main menu",
            |c| pop_menu_button(c, |b| b.menu_model().is_some()),
            close_over,
        ),
        screen(
            "vault switcher",
            |c| {
                pop_menu_button(c, |b| {
                    under(b, "sidebar-pane")
                        || b.tooltip_text().is_some_and(|t| t.contains("Vault"))
                })
            },
            close_over,
        ),
        screen(
            "backlinks popover",
            |c| c.send(WinMsg::ShowBacklinks),
            close_over,
        ),
        screen(
            "property type menu",
            |c| pop_menu_button(c, |b| under(b, "property-row")),
            close_over,
        ),
        screen(
            "date picker",
            |c| {
                pop_menu_button(c, |b| {
                    b.has_css_class("property-date") || under(b, "property-date")
                })
            },
            close_over,
        ),
        screen(
            "add property",
            |c| pop_menu_button(c, |b| b.has_css_class("property-add-button")),
            close_over,
        ),
        screen(
            "note context menu",
            |c| {
                if let Some(win) = c.win()
                    && let Some(l) = find::<gtk::ListView>(win.upcast_ref())
                {
                    crate::app::context_menu::popup_menu(
                        l.upcast_ref(),
                        None,
                        &crate::app::context_menu::note_menu(std::path::Path::new(NOTE)),
                        |_| {},
                    );
                }
            },
            close_over,
        ),
        screen(
            "folder context menu",
            |c| {
                if let Some(win) = c.win()
                    && let Some(l) = find::<gtk::ListView>(win.upcast_ref())
                {
                    crate::app::context_menu::popup_menu(
                        l.upcast_ref(),
                        None,
                        &crate::app::context_menu::folder_menu(std::path::Path::new("Homelab")),
                        |_| {},
                    );
                }
            },
            close_over,
        ),
        screen(
            "vault context menu",
            |c| {
                if let Some(win) = c.win()
                    && let Some(l) = find::<gtk::ListView>(win.upcast_ref())
                {
                    crate::app::context_menu::popup_menu(
                        l.upcast_ref(),
                        None,
                        &crate::app::context_menu::root_menu(),
                        |_| {},
                    );
                }
            },
            close_over,
        ),
        screen(
            "rename folder",
            |c| c.send(WinMsg::RenameFolder(PathBuf::from("Homelab"))),
            close_over,
        ),
        screen(
            "new folder",
            |c| c.send(WinMsg::NewFolder(PathBuf::new())),
            close_over,
        ),
        screen(
            "insert menu",
            |c| {
                cursor_after(c, "## To do\n");
                c.send(WinMsg::Insert);
            },
            |c| {
                if let Some(v) = note_view(c) {
                    press(v.upcast_ref(), Key::Escape, M::empty());
                }
                close_over(c);
            },
        ),
        screen(
            "callout type picker",
            |c| {
                cursor_after(c, "> [!warning");
                if let Some(v) = note_view(c) {
                    press(v.upcast_ref(), Key::Return, M::CONTROL_MASK);
                }
            },
            |c| {
                if let Some(v) = note_view(c) {
                    press(v.upcast_ref(), Key::Escape, M::empty());
                }
                close_over(c);
            },
        ),
        screen(
            "link completion",
            |c| {
                cursor_after(c, "## To do\n");
                if let Some(v) = note_view(c) {
                    type_keys(&v, "[[Net");
                }
            },
            |c| {
                if let Some(v) = note_view(c) {
                    press(v.upcast_ref(), Key::Escape, M::empty());
                    // Undo the typed brackets.
                    let _ = v.activate_action("text.undo", None);
                }
                close_over(c);
            },
        ),
        screen(
            "rename note",
            |c| c.send(WinMsg::RenameNote),
            |c| {
                if let Some(v) = note_view(c) {
                    v.grab_focus();
                }
            },
        ),
        screen(
            "tag suggestions",
            |c| {
                if let Some(win) = c.win()
                    && let Some(e) = all(win.upcast_ref())
                        .into_iter()
                        .filter(|w| w.has_css_class("chip-entry") && w.is_mapped())
                        .find_map(|w| w.downcast::<gtk::Entry>().ok())
                {
                    e.grab_focus();
                    e.set_text("re");
                }
            },
            |c| {
                if let Some(win) = c.win()
                    && let Some(e) = all(win.upcast_ref())
                        .into_iter()
                        .filter(|w| w.has_css_class("chip-entry") && w.is_mapped())
                        .find_map(|w| w.downcast::<gtk::Entry>().ok())
                {
                    e.set_text("");
                }
                close_over(c);
                if let Some(v) = note_view(c) {
                    v.grab_focus();
                }
            },
        ),
        screen(
            "find",
            |c| c.send(WinMsg::FindFor("server".into())),
            |c| {
                if let Some(win) = c.win()
                    && let Some(e) = all(win.upcast_ref())
                        .into_iter()
                        .find(|w| w.has_css_class("find-bar"))
                        .and_then(|bar| find::<gtk::SearchEntry>(&bar))
                {
                    e.emit_by_name::<()>("stop-search", &[]);
                }
            },
        ),
        screen(
            "search",
            |c| c.send(WinMsg::SearchFor("server".into())),
            nothing,
        ),
        screen(
            "tag filter",
            |c| c.send(WinMsg::ShowTag("homelab".into())),
            |c| {
                c.send(WinMsg::Sidebar(crate::app::sidebar::SidebarEvent::Open(
                    PathBuf::from(NOTE),
                )));
            },
        ),
        screen("quick switcher", |c| c.send(WinMsg::QuickSwitcher), nothing),
        screen(
            "quick switcher results",
            |c| type_in_dialog(c, "ho"),
            close_over,
        ),
        screen(
            "keyboard shortcuts",
            |c| c.act("win.shortcuts", None),
            close_over,
        ),
        screen("preferences editor", |c| preferences_page(c, 0), close_over),
        screen("preferences vault", |c| preferences_page(c, 1), close_over),
        screen(
            "move to",
            |c| c.send(WinMsg::MoveTo(PathBuf::from("Homelab/NAS.md"))),
            close_over,
        ),
        screen(
            "trash folder",
            |c| c.send(WinMsg::Trash(PathBuf::from("Work"))),
            close_over,
        ),
        screen(
            "delete permanently",
            |c| {
                if let Some(win) = c.win() {
                    glib::spawn_future_local(async move {
                        crate::app::dialogs::delete_permanently(&win, "Shopping list").await;
                    });
                }
            },
            close_over,
        ),
        screen(
            "unsaved changes",
            |c| {
                if let Some(win) = c.win() {
                    glib::spawn_future_local(async move {
                        crate::app::dialogs::unsaved_changes(&win, "Shopping list").await;
                    });
                }
            },
            close_over,
        ),
        screen(
            "toast",
            |c| c.send(WinMsg::Trash(PathBuf::from("Gift ideas.md"))),
            nothing,
        ),
        screen(
            "deleted banner",
            |c| c.send(WinMsg::DeletedOnDisk(PathBuf::from(NOTE))),
            nothing,
        ),
        // Narrow (G1 to G5).
        screen(
            "narrow note page",
            |c| {
                c.resize(480, 640);
                c.send(WinMsg::Open(PathBuf::from("Homelab/NAS.md")));
            },
            nothing,
        ),
        screen(
            "narrow sidebar page",
            |c| c.send(WinMsg::ToggleSidebar),
            nothing,
        ),
        screen(
            "compact note page",
            |c| {
                c.resize(360, 640);
                open_note(c);
            },
            nothing,
        ),
        screen(
            "backlinks sheet",
            |c| c.send(WinMsg::ShowBacklinks),
            |c| {
                if let Some(win) = c.win()
                    && let Some(s) = find::<adw::BottomSheet>(win.upcast_ref())
                {
                    s.set_open(false);
                }
            },
        ),
        screen(
            "compact search",
            |c| c.send(WinMsg::SearchFor("server".into())),
            nothing,
        ),
        screen(
            "compact preferences",
            |c| preferences_page(c, 0),
            close_over,
        ),
    ]
}

/// The audit's run: each screen opened, settled, checked and closed.
struct Run {
    ctx: Ctx,
    queue: RefCell<VecDeque<Screen>>,
    lines: mpsc::Receiver<()>,
}

/// Run the audit on the vault's window 1 (or, with none, the welcome
/// window), then quit.
pub fn run(vault: Option<&Vault>) {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        while std::io::stdin().read_line(&mut line).is_ok_and(|n| n > 0) {
            line.clear();
            if tx.send(()).is_err() {
                break;
            }
        }
    });
    let queue = if vault.is_some() {
        screens()
    } else {
        vec![screen("welcome window", nothing, nothing)]
    };
    let run = Rc::new(Run {
        ctx: Ctx {
            vault: vault.cloned(),
        },
        queue: RefCell::new(queue.into()),
        lines: rx,
    });
    // Let the window open and the index build.
    glib::timeout_add_local_once(Duration::from_millis(2500), move || next(run));
}

const SETTLE: Duration = Duration::from_millis(700);

fn next(run: Rc<Run>) {
    let screen = run.queue.borrow_mut().pop_front();
    let Some(screen) = screen else {
        eprintln!("A11Y-END");
        match &run.ctx.vault {
            Some(v) => v.close_all(),
            None => {
                for w in gtk::Window::list_toplevels() {
                    if let Ok(w) = w.downcast::<gtk::Window>() {
                        w.destroy();
                    }
                }
            }
        }
        return;
    };
    (screen.open)(&run.ctx);
    glib::timeout_add_local_once(SETTLE, move || {
        let root = screen_root(&run.ctx);
        // The AT-SPI walk first: the Tab walk moves the focus, and a popover
        // that follows the editor's focus (the link completion) would close.
        eprintln!("A11Y-SCREEN {}", screen.name);
        // Wait for the walker's line, then close and go on.
        glib::timeout_add_local(Duration::from_millis(50), move || {
            match run.lines.try_recv() {
                Ok(()) => {}
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
            match &root {
                Some(root) if root.is_mapped() => keys_report(screen.name, root),
                _ => eprintln!("A11Y-KEYS {} UNREACHED no screen", screen.name),
            }
            (screen.close)(&run.ctx);
            let run = run.clone();
            glib::timeout_add_local_once(SETTLE, move || next(run));
            glib::ControlFlow::Break
        });
    });
}
