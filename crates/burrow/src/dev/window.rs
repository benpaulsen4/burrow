//! The developer window: one note in the editor, under a header bar.

use super::args::{DevArgs, Mode};
use crate::editor::LiveEditor;
use crate::editor::view::LiveView;
use crate::note_header::NoteHeader;
use burrow_core::markdown::Pos;
use relm4::adw::prelude::*;
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::path::PathBuf;
use std::time::Duration;

pub struct DevWindow;

#[relm4::component(pub)]
impl SimpleComponent for DevWindow {
    type Init = DevArgs;
    type Input = ();
    type Output = ();

    view! {
        adw::ApplicationWindow {
            set_default_size: (900, 1000),
            set_title: Some("Burrow"),

            #[name = "toolbar"]
            adw::ToolbarView {
                add_top_bar = &adw::HeaderBar {},
            },
        }
    }

    fn init(
        args: DevArgs,
        root: Self::Root,
        _sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let widgets = view_output!();
        // Burrow's own icons (the insert menu's, ED-13), as `app::run` adds
        // them; only for `--dev-open`, whose screenshots show them. Measured
        // under Xvfb: with the source tree in the icon theme's search path,
        // the release bench's keystroke p95 went from about 11.5 ms to
        // about 19 ms (the theme re-checks its folders as icons are looked
        // up), so the timed and checked modes leave it out.
        if args.mode == Mode::Open {
            gtk::IconTheme::for_display(&WidgetExt::display(&root))
                .add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/icons"));
        }
        if let Some(dark) = args.dark {
            adw::StyleManager::default().set_color_scheme(if dark {
                adw::ColorScheme::ForceDark
            } else {
                adw::ColorScheme::ForceLight
            });
        }
        let text = std::fs::read_to_string(&args.file).unwrap_or_else(|e| {
            eprintln!("burrow: can't read {}: {e}", args.file.display());
            std::process::exit(2)
        });

        let base_dir = args.file.parent().map(PathBuf::from).unwrap_or_default();
        let editor = LiveEditor::new(base_dir);
        // ED-22: on, as in the app, with settings that never reach dconf.
        editor.enable_spell_check(&crate::settings::in_memory());
        editor.load(&text);
        if args.raw {
            editor.set_raw(true);
        }
        let view = editor.view().clone();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&view)
            .build();
        let header = NoteHeader::new(&scroller, &view);
        let stem = args.file.file_stem().unwrap_or_default().to_string_lossy();
        header.title().set_text(&stem);
        if args.header_spike {
            header.append_row(&spike_properties_row());
        }
        widgets.toolbar.set_content(Some(header.widget()));
        if let Some((line, col)) = args.cursor {
            editor.place_cursor(Pos::new(line, col));
        }
        view.grab_focus();
        add_shortcuts(&root, &editor);

        if args.insert_table {
            // ED-14: once the window is laid out, so the hint bar has a
            // place to point at, and after `drive.sh` has sized it (it
            // starts its actions 1.5 s after the window shows).
            let e = editor.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(2500), move || {
                e.insert_table();
            });
        }
        if args.insert_callout {
            // ED-15: as `--insert-table`, once the window is laid out and
            // sized, so the picker has a place to point at.
            let e = editor.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(2500), move || {
                e.insert_callout(None);
            });
        }
        if let Some(line) = args.scroll {
            let v = view.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(300), move || {
                v.scroll_to_pos(Pos::new(line, 0), 0.0);
            });
        }
        run_mode(&args, &editor, &header, &text);
        if args.mode == Mode::Open && args.header_spike && args.probe {
            let (v, h) = (view.clone(), header.clone());
            gtk::glib::timeout_add_local_once(Duration::from_millis(800), move || {
                header_spike_probe(&v, &h);
            });
        }
        ComponentParts {
            model: DevWindow,
            widgets,
        }
    }
}

/// The headless modes run once the window has been laid out, print their
/// results, and quit.
fn run_mode(args: &DevArgs, editor: &LiveEditor, header: &NoteHeader, text: &str) {
    let (ed, header, text, mode) = (editor.clone(), header.clone(), text.to_string(), args.mode);
    // The reference note has every element: a check with nothing to look
    // at must fail there, not skip.
    let strict = args.file.file_name().is_some_and(|n| n == "r1.md");
    if mode == Mode::Open {
        return;
    }
    gtk::glib::timeout_add_local_once(Duration::from_millis(800), move || {
        let code = match mode {
            Mode::Fidelity => {
                if super::fidelity::run(&ed, &header, &text, strict).ok() {
                    0
                } else {
                    1
                }
            }
            Mode::Nav => {
                if super::nav::run(&ed) {
                    0
                } else {
                    1
                }
            }
            Mode::Bench => {
                if super::bench::run(&ed, &text) {
                    0
                } else {
                    1
                }
            }
            Mode::Bindings => {
                super::bindings::run(&ed);
                0
            }
            Mode::Open => 0,
        };
        std::process::exit(code);
    });
}

/// Window shortcuts the developer window needs (spec §14): Ctrl+M toggles
/// Show Markdown Syntax (ED-06). Milestone 3's window takes these over.
fn add_shortcuts(window: &adw::ApplicationWindow, editor: &LiveEditor) {
    let ed = editor.clone();
    let toggle = gtk::CallbackAction::new(move |_, _| {
        ed.set_raw(!ed.raw());
        gtk::glib::Propagation::Stop
    });
    let shortcuts = gtk::ShortcutController::new();
    shortcuts.set_scope(gtk::ShortcutScope::Global);
    shortcuts.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("<Control>m"),
        Some(toggle),
    ));
    window.add_controller(shortcuts);
}

/// A stand-in for one properties row (ED-24 spike): a key, and a value
/// button that opens a popover.
fn spike_properties_row() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("spike-row");
    let key = gtk::Label::new(Some("Due"));
    key.add_css_class("key");
    key.set_width_chars(14);
    key.set_xalign(0.0);
    let popover = gtk::Popover::builder().child(&gtk::Calendar::new()).build();
    let value = gtk::MenuButton::builder()
        .label("14 Nov 2026")
        .popover(&popover)
        .css_classes(["flat"])
        .build();
    row.append(&key);
    row.append(&value);
    row
}

/// Prints what the ED-24 spike must show, for the Xvfb run to check:
/// focus order, typing into the title, and the popover opening.
fn header_spike_probe(view: &LiveView, header: &NoteHeader) {
    let window = view.root().and_downcast::<gtk::Window>().expect("window");
    let focused = |w: &gtk::Window| {
        gtk::prelude::GtkWindowExt::focus(w)
            .map(|f| {
                let mut name = f.type_().name().to_string();
                if f.is_ancestor(header.title()) || &f == header.title().upcast_ref::<gtk::Widget>()
                {
                    name = "title".into();
                } else if f.ancestor(gtk::MenuButton::static_type()).is_some() {
                    name = "property".into();
                } else if &f == view.upcast_ref::<gtk::Widget>() {
                    name = "body".into();
                }
                name
            })
            .unwrap_or_else(|| "none".into())
    };
    header.title().grab_focus();
    let mut order = vec![focused(&window)];
    for _ in 0..2 {
        window.child_focus(gtk::DirectionType::TabForward);
        order.push(focused(&window));
    }
    println!("spike tab order: {}", order.join(" -> "));

    header.title().grab_focus();
    let mut at = header.title().text().chars().count() as i32;
    header.title().insert_text(" typed", &mut at);
    println!("spike title text: {}", header.title().text());

    let mut child = header.widget().first_child();
    let mut button = None;
    while let Some(c) = child {
        if let Some(b) = find_menu_button(&c) {
            button = Some(b);
            break;
        }
        child = c.next_sibling();
    }
    if let Some(b) = button {
        b.popup();
        let shown = b.popover().is_some_and(|p| p.is_visible());
        println!("spike popover shown: {shown}");
    }
    println!("spike view top margin: {}", view.top_margin());

    // Scroll in steps; after each frame, the header's top must sit exactly
    // HEADER_TOP above where the text view's top margin starts.
    let adj = view.vadjustment().expect("vadjustment");
    let ctx = gtk::glib::MainContext::default();
    let mut drift = Vec::new();
    for value in [0.0, 37.0, 120.0, 400.0, 0.0] {
        adj.set_value(value);
        for _ in 0..3 {
            while ctx.pending() {
                ctx.iteration(false);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let start = view.buffer().start_iter();
        let (line_y, _) = view.line_yrange(&start);
        let (_, text_top) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, line_y);
        let header_top = header
            .title()
            .compute_bounds(header.widget())
            .map(|b| b.y() as i32)
            .unwrap_or(i32::MIN);
        let expect = text_top - view.top_margin() + crate::note_header::HEADER_TOP;
        drift.push(header_top - expect);
    }
    println!("spike scroll drift px: {drift:?}");
}

fn find_menu_button(w: &gtk::Widget) -> Option<gtk::MenuButton> {
    if let Some(b) = w.downcast_ref::<gtk::MenuButton>() {
        return Some(b.clone());
    }
    let mut c = w.first_child();
    while let Some(x) = c {
        if let Some(b) = find_menu_button(&x) {
            return Some(b);
        }
        c = x.next_sibling();
    }
    None
}
