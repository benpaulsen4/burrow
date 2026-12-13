//! The developer window: one note in the editor, under a header bar.

use super::args::{DevArgs, Mode};
use crate::editor::LiveEditor;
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
        // Burrow's own icons, as `app::run` adds them, in every mode: the
        // bench and the checks measure what the app does.
        crate::add_source_icons(&WidgetExt::display(&root));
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
