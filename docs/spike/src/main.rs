//! THROWAWAY spike: can GtkSourceView do Burrow's live markdown preview?
//!
//! Usage: burrow-spike [--bench] [--raw] [--cursor LINE:COL] FILE

mod live;
mod probe;
mod parse;
mod view;

use live::LiveEditor;
use parse::Pos;
use relm4::adw::prelude::*;
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::path::PathBuf;
use std::time::Instant;

const CSS: &str = r#"
textview.burrow { font-family: "Adwaita Sans", "Inter", "Cantarell", sans-serif; font-size: 12pt; }
.md-table { border: 1px solid alpha(@view_fg_color, 0.15); border-radius: 10px; background: @view_bg_color; }
.md-table label { padding: 7px 14px; }
.md-table label.head { font-weight: 700; background: alpha(@view_fg_color, 0.05); }
.md-table label.cell { border-top: 1px solid alpha(@view_fg_color, 0.08); }
.md-image { border-radius: 10px; }
"#;

struct Args {
    file: PathBuf,
    bench: bool,
    raw: bool,
    cursor: Option<Pos>,
    probe: bool,
    scroll: Option<i32>,
    nav: bool,
}

fn parse_args() -> Args {
    let mut args = Args { file: PathBuf::from("samples/home-server.md"), bench: false, raw: false, cursor: None, probe: false, scroll: None, nav: false };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--bench" => args.bench = true,
            "--raw" => args.raw = true,
            "--probe" => args.probe = true,
            "--nav" => args.nav = true,
            "--scroll" => args.scroll = Some(it.next().expect("--scroll LINE").parse().unwrap()),
            "--cursor" => {
                let v = it.next().expect("--cursor LINE:COL");
                let (l, c) = v.split_once(':').expect("LINE:COL");
                args.cursor = Some(Pos::new(l.parse().unwrap(), c.parse().unwrap()));
            }
            f => args.file = PathBuf::from(f),
        }
    }
    args
}

struct App {
    stats: String,
    editor: LiveEditor,
}

#[derive(Debug)]
enum Msg {
    Stats(String),
    Raw(bool),
}

#[relm4::component]
impl SimpleComponent for App {
    type Init = Args;
    type Input = Msg;
    type Output = ();

    view! {
        adw::ApplicationWindow {
            set_default_size: (900, 1000),
            set_title: Some("Burrow spike"),

            #[name = "toolbar"]
            adw::ToolbarView {
                add_top_bar = &adw::HeaderBar {
                    #[wrap(Some)]
                    set_title_widget = &adw::WindowTitle {
                        set_title: "Burrow spike",
                        #[watch]
                        set_subtitle: &model.stats,
                    },
                    pack_end = &gtk::ToggleButton {
                        set_label: "Raw",
                        set_active: model_raw,
                        connect_toggled[sender] => move |b| sender.input(Msg::Raw(b.is_active())),
                    },
                },
            },
        }
    }

    fn init(args: Args, root: Self::Root, sender: ComponentSender<Self>) -> ComponentParts<Self> {
        relm4::set_global_css(CSS);
        let base_dir = args.file.parent().map(PathBuf::from).unwrap_or_default();
        let text = std::fs::read_to_string(&args.file).expect("read note");
        let editor = LiveEditor::new(base_dir);
        let model_raw = args.raw;
        let model = App { stats: String::new(), editor: editor.clone() };
        let widgets = view_output!();

        let s = sender.clone();
        editor.connect_stats(move |m| s.input(Msg::Stats(m)));
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(editor.view())
            .build();
        widgets.toolbar.set_content(Some(&scroller));
        editor.load(&text);
        if args.raw {
            editor.set_raw(true);
        }
        if let Some(c) = args.cursor {
            editor.place_cursor(c);
        }
        editor.view().grab_focus();
        if let Some(line) = args.scroll {
            let v = editor.view().clone();
            relm4::gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                let mut it = v.iter_at(Pos::new(line, 0));
                v.scroll_to_iter(&mut it, 0.0, true, 0.0, 0.0);
            });
        }
        if std::env::var_os("SPIKE_TRACE").is_some() {
            let v = editor.view().clone();
            relm4::gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
                let mut c = v.first_child();
                while let Some(w) = c {
                    let b = w.compute_bounds(&v);
                    eprintln!("child {} visible={} bounds={:?}", w.type_().name(), w.is_visible(), b.map(|r| (r.x(), r.y(), r.width(), r.height())));
                    let mut g = w.first_child();
                    while let Some(x) = g {
                        let b = x.compute_bounds(&v);
                        eprintln!("  grandchild {} visible={} bounds={:?}", x.type_().name(), x.is_visible(), b.map(|r| (r.x(), r.y(), r.width(), r.height())));
                        g = x.next_sibling();
                    }
                    c = w.next_sibling();
                }
            });
        }

        if args.probe {
            let tv = gtk::TextView::new();
            let sw = gtk::ScrolledWindow::builder().child(&tv).build();
            widgets.toolbar.set_content(Some(&sw));
            relm4::gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
                probe::run(&tv);
                relm4::main_application().quit();
            });
        }
        if args.nav {
            let ed = editor.clone();
            relm4::gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
                nav(&ed);
                relm4::main_application().quit();
            });
        }
        if args.bench {
            let ed = editor.clone();
            relm4::gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(800), move || {
                bench(&ed);
                relm4::main_application().quit();
            });
        }
        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: Msg, _sender: ComponentSender<Self>) {
        match msg {
            Msg::Stats(s) => self.stats = s,
            Msg::Raw(r) => self.editor.set_raw(r),
        }
    }
}

fn median(mut v: Vec<u128>) -> f64 {
    v.sort();
    v[v.len() / 2] as f64 / 1000.0
}

fn p95(mut v: Vec<u128>) -> f64 {
    v.sort();
    v[(v.len() * 95 / 100).min(v.len() - 1)] as f64 / 1000.0
}

fn bench(ed: &LiveEditor) {
    let buf = ed.buffer().clone();
    let original = ed.text();
    let lines = buf.line_count();
    println!("== file: {} lines, {} bytes", lines, original.len());

    let (mut p, mut s) = (vec![], vec![]);
    for _ in 0..10 {
        let t = ed.reparse_now();
        p.push(t.parse_us);
        s.push(t.tag_us);
    }
    println!("full reparse: parse median {:.2} ms, style median {:.2} ms", median(p), median(s));

    // Typing: one character at 30 places, each followed by the same reparse the idle handler runs.
    let (mut p, mut s, mut total) = (vec![], vec![], vec![]);
    for i in 0..30 {
        let line = (i * 7919) % lines;
        let mut it = buf.iter_at_line(line).unwrap();
        buf.begin_user_action();
        buf.insert(&mut it, "a");
        buf.end_user_action();
        let t = ed.reparse_now();
        p.push(t.parse_us);
        s.push(t.tag_us);
        total.push(t.parse_us + t.tag_us);
    }
    println!(
        "keystroke: parse median {:.2} ms, style median {:.2} ms, total median {:.2} ms, total p95 {:.2} ms",
        median(p),
        median(s),
        median(total.clone()),
        p95(total)
    );
    // Same keystrokes, but re-tagging only the ~40 lines around the edit.
    let (mut p, mut s) = (vec![], vec![]);
    for i in 0..30 {
        let line = (i * 7919 + 13) % lines;
        let mut it = buf.iter_at_line(line).unwrap();
        buf.begin_user_action();
        buf.insert(&mut it, "b");
        buf.end_user_action();
        let (pu, su) = ed.incremental_keystroke(line);
        p.push(pu);
        s.push(su);
    }
    println!("keystroke (incremental restyle, 41 lines): parse median {:.2} ms, style median {:.2} ms, style p95 {:.2} ms", median(p), median(s.clone()), p95(s));
    let mut pos = vec![];
    for _ in 0..20 { pos.push(ed.time_position_overlays()); }
    println!("cursor/frame: position all overlays median {:.2} ms", median(pos));
    for _ in 0..60 {
        buf.undo();
    }
    ed.reparse_now();
    println!("undo x30 restores file exactly: {}", ed.text() == original);

    // Cursor sweep: reveal/hide across every line.
    let mut times = vec![];
    let mut revealed_max = 0;
    for line in 0..lines.min(3000) {
        let t0 = Instant::now();
        ed.place_cursor(Pos::new(line, 2));
        times.push(t0.elapsed().as_micros());
        revealed_max = revealed_max.max(ed.active_count());
    }
    println!(
        "cursor move: median {:.3} ms, p95 {:.3} ms, max revealed at once {}",
        median(times.clone()),
        p95(times),
        revealed_max
    );
    println!("text unchanged after sweep: {}", ed.text() == original);

    if ed.task_count() > 0 {
        let before = ed.text();
        ed.toggle_nth_task(0);
        ed.reparse_now();
        let after = ed.text();
        let diff = before.chars().zip(after.chars()).filter(|(a, b)| a != b).count();
        println!(
            "checkbox toggle changes exactly one char: {} (len equal: {})",
            diff == 1,
            before.len() == after.len()
        );
        buf.undo();
        ed.reparse_now();
        println!("undo restores after toggle: {}", ed.text() == before);
    }
}

fn nav(ed: &LiveEditor) {
    let v = ed.view().clone();
    let walk = |label: &str, start: Pos, count: i32, steps: usize| {
        ed.place_cursor(start);
        let mut path = vec![];
        for _ in 0..steps {
            v.emit_move_cursor(gtk::MovementStep::DisplayLines, count, false);
            let b = ed.buffer();
            let it = b.iter_at_mark(&b.get_insert());
            path.push(format!("{}:{}", it.line(), it.line_index()));
        }
        println!("nav {label}: start {}:{} -> {}", start.line, start.col, path.join(" "));
    };
    walk("down into table", Pos::new(19, 3), 1, 8);
    walk("up into table", Pos::new(27, 3), -1, 8);
    walk("down into code block", Pos::new(31, 3), 1, 5);
    walk("up into front matter", Pos::new(7, 3), -1, 4);
    let walk_chars = |label: &str, start: Pos, count: i32, steps: usize| {
        ed.place_cursor(start);
        let mut path = vec![];
        for _ in 0..steps {
            v.emit_move_cursor(gtk::MovementStep::VisualPositions, count, false);
            let b = ed.buffer();
            let it = b.iter_at_mark(&b.get_insert());
            path.push(format!("{}:{}", it.line(), it.line_index()));
        }
        println!("nav {label}: start {}:{} -> {}", start.line, start.col, path.join(" "));
    };
    walk_chars("right into **bold**", Pos::new(14, 12), 1, 6);
    walk_chars("left out of [[NAS]]", Pos::new(7, 77), -1, 10);

    // Copy: select a whole rendered line and see what lands on the clipboard.
    let b = ed.buffer().clone();
    let raw: String = {
        let s = b.iter_at_line(7).unwrap();
        let mut e = s;
        e.forward_to_line_end();
        b.text(&s, &e, true).to_string()
    };
    let s = b.iter_at_line(7).unwrap();
    let mut e = s;
    e.forward_to_line_end();
    b.select_range(&s, &e);
    b.copy_clipboard(&v.clipboard());
    let clip = v.clipboard();
    let ctx = gtk::glib::MainContext::default();
    let got = ctx.block_on(async move { clip.read_text_future().await.ok().flatten().map(|g| g.to_string()) });
    println!("nav copy line 7 equals raw markdown: {}", got.as_deref() == Some(raw.as_str()));
    if got.as_deref() != Some(raw.as_str()) {
        println!("nav copy got: {:?}", got);
    }
}

fn main() {
    let args = parse_args();
    let app = RelmApp::new("tech.benpaulsen.BurrowSpike").with_args(Vec::new());
    app.run::<App>(args);
}
