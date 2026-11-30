//! ED-18 developer tools: the fidelity checks for pasted and dropped
//! attachments, and the hooks `tools/xvfb/app.sh` drives the real app with
//! (`BURROW_DEV_HOOKS=1`). Xvfb has no file manager to drag from and no
//! `wl-copy`, so the hooks fill the clipboard from inside the app and emit
//! the editor's own drop target's `drop` signal, as a real drop would.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use crate::editor::attach::{AttachTarget, takes_drop};
use crate::editor::view::LiveView;
use burrow_core::attach;
use burrow_core::markdown::Pos;
use relm4::adw;
use relm4::gtk::{self, gdk, gio, glib, graphene, prelude::*};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The editor's capture-phase file-list drop target (ED-18).
pub fn file_drop_target(view: &impl IsA<gtk::Widget>) -> Option<gtk::DropTarget> {
    let controllers = view.observe_controllers();
    (0..controllers.n_items())
        .filter_map(|i| controllers.item(i).and_downcast::<gtk::DropTarget>())
        .find(|d| {
            d.formats()
                .is_some_and(|f| f.contains_type(gdk::FileList::static_type()))
        })
}

/// Emit `drop` on the view's file drop target with `files` at (x, y), in
/// the view's widget coordinates.
pub fn emit_drop(view: &impl IsA<gtk::Widget>, files: &[PathBuf], x: f64, y: f64) -> bool {
    let files: Vec<gio::File> = files.iter().map(gio::File::for_path).collect();
    emit_drop_files(view, &files, x, y)
}

/// `emit_drop` for any `GFile`s (a web URI, as a browser drag offers).
fn emit_drop_files(view: &impl IsA<gtk::Widget>, files: &[gio::File], x: f64, y: f64) -> bool {
    let Some(target) = file_drop_target(view) else {
        return false;
    };
    let list = gdk::FileList::from_array(files);
    // The signal takes a boxed GValue holding the list.
    let value = glib::BoxedValue(list.to_value());
    target.emit_by_name::<bool>("drop", &[&value, &x, &y])
}

fn file_list(files: &[PathBuf]) -> gdk::FileList {
    let files: Vec<gio::File> = files.iter().map(gio::File::for_path).collect();
    gdk::FileList::from_array(&files)
}

/// A small PNG texture for the checks.
fn test_texture() -> gdk::Texture {
    let (w, h) = (48, 32);
    let pixels: Vec<u8> = (0..w * h)
        .flat_map(|i| [(i % 251) as u8, 120, 200, 255])
        .collect();
    gdk::MemoryTexture::new(
        w,
        h,
        gdk::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(pixels),
        (w * 4) as usize,
    )
    .upcast()
}

/// Pump the main loop until `done` or `ms` pass.
fn wait_for(ms: u64, done: impl Fn() -> bool) -> bool {
    for _ in 0..ms / 20 {
        if done() {
            return true;
        }
        pump(20);
    }
    done()
}

/// The files in `dir`, by name.
fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The first body line of `original` that starts with a letter (a plain
/// paragraph line), and the first empty one.
fn plain_and_empty_lines(ed: &LiveEditor, original: &str) -> (Option<i32>, Option<i32>) {
    let first = ed.first_body_pos().line as usize;
    let lines: Vec<&str> = original.split('\n').collect();
    let plain = (first..lines.len())
        .find(|&i| lines[i].len() > 8 && lines[i].starts_with(|c: char| c.is_ascii_alphabetic()))
        .map(|i| i as i32);
    let empty = (first..lines.len().saturating_sub(1))
        .find(|&i| lines[i].is_empty())
        .map(|i| i as i32);
    (plain, empty)
}

/// Whether the character at `p` is hidden.
fn hidden_at(view: &LiveView, p: Pos) -> bool {
    view.iter_at(p)
        .tags()
        .iter()
        .any(|t| t.is_invisible_set() && t.is_invisible())
}

/// The widget point just left of the character at `p`, mid-line.
fn point_before(view: &LiveView, p: Pos) -> (f64, f64) {
    let rect = view.pos_rect(&view.iter_at(p));
    let (x, y) = view.buffer_to_window_coords(
        gtk::TextWindowType::Widget,
        rect.x() - 1,
        rect.y() + rect.height() / 2,
    );
    (x as f64, y as f64)
}

/// The line of `original` at `line`.
fn line_of(text: &str, line: i32) -> String {
    text.split('\n')
        .nth(line as usize)
        .unwrap_or("")
        .to_string()
}

/// Undo until the text is `original` again (at most a few steps).
fn undo_to(ed: &LiveEditor, original: &str) -> usize {
    let b = ed.buffer();
    let mut n = 0;
    while ed.text() != original && b.can_undo() && n < 10 {
        b.undo();
        n += 1;
    }
    ed.reparse_now();
    n
}

/// ED-18 under Xvfb: a drop maps its point with Burrow's own hit-testing,
/// copies a file from outside and links one inside in place, one link per
/// line, as one undo step; a pasted image is saved as `Pasted image ….png`;
/// pasted file URIs act as a drop (a clash gets Obsidian's suffix); a
/// failure inserts nothing and says so; a CRLF note gets CRLF. Works in a
/// throwaway vault in the temporary folder. Leaves the editor holding
/// `original`, with no attach target.
pub fn fidelity(ed: &LiveEditor, original: &str, r: &mut Report) {
    let view = ed.view().clone();
    let target = file_drop_target(&view);
    r.check(
        "the editor takes file drops in the capture phase (ED-18, G2)",
        target
            .as_ref()
            .is_some_and(|t| t.propagation_phase() == gtk::PropagationPhase::Capture),
        || format!("{:?}", target.as_ref().map(|t| t.propagation_phase())),
    );
    // Finding 1 of the review: GTK's format check is kept in `accept`, so
    // dragged text still reaches GtkTextView's own string target.
    let copy_move = gdk::DragAction::COPY | gdk::DragAction::MOVE;
    let takes = |mimes: &[&str]| {
        target
            .as_ref()
            .and_then(|t| t.formats())
            .is_some_and(|f| takes_drop(&f, &gdk::ContentFormats::new(mimes), copy_move))
    };
    let (text, uris) = (
        takes(&["text/plain", "text/plain;charset=utf-8"]),
        takes(&["text/uri-list"]),
    );
    r.check(
        "the file drop target refuses dragged text and takes a URI list (ED-18)",
        !text && uris,
        || format!("text accepted {text}, uri-list accepted {uris}"),
    );
    let (Some(plain), Some(empty)) = plain_and_empty_lines(ed, original) else {
        r.skip("attachments", "no plain or empty body line");
        return;
    };
    let tmp = std::env::temp_dir().join(format!("burrow-attach-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let vault = tmp.join("vault");
    let outside = tmp.join("outside");
    std::fs::create_dir_all(vault.join("Notes")).unwrap();
    std::fs::create_dir_all(vault.join("docs")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let photo = outside.join("My photo #1.png");
    let png = test_texture().save_to_png_bytes();
    std::fs::write(&photo, &png).unwrap();
    let spec = vault.join("docs/Spec v2.pdf");
    std::fs::write(&spec, b"%PDF-1.4").unwrap();
    let note = vault.join("Notes/n.md");
    let folder = attach::folder_for(&vault, &note, "attachments", None);
    let t = AttachTarget {
        vault: vault.clone(),
        note: note.clone(),
        folder: folder.clone(),
    };
    ed.set_attach_target(Box::new(move || Some(t.clone())));
    let notices = Rc::new(RefCell::new(Vec::<String>::new()));
    let n = notices.clone();
    ed.connect_attach_notice(move |s| n.borrow_mut().push(s));
    ed.buffer().set_enable_undo(true);

    // A drop two characters into a plain line: Burrow's hit-test finds the
    // character, and the links go on new lines after the line.
    ed.view().scroll_to_pos(Pos::new(plain, 0), 0.3);
    pump(300);
    let at = view.iter_at(Pos::new(plain, 2));
    let rect = view.pos_rect(&at);
    let (wx, wy) = view.buffer_to_window_coords(
        gtk::TextWindowType::Widget,
        rect.x() + 1,
        rect.y() + rect.height() / 2,
    );
    let hit = view.pos_at(wx as f64, wy as f64);
    r.check(
        "a drop point maps to its character with Burrow's hit-test (ED-18, G2)",
        hit == Pos::new(plain, 2),
        || format!("({wx}, {wy}) mapped to {hit:?}, wanted line {plain} col 2"),
    );
    let dropped = emit_drop(&view, &[photo.clone(), spec.clone()], wx as f64, wy as f64);
    let changed = wait_for(3000, || ed.text() != original);
    let line_end = original
        .split('\n')
        .take(plain as usize + 1)
        .map(|l| l.len() + 1)
        .sum::<usize>()
        - 1;
    let want = format!(
        "{}\n![](<../attachments/My%20photo%20%231.png>)\n[Spec v2.pdf](<../docs/Spec%20v2.pdf>){}",
        &original[..line_end],
        &original[line_end..]
    );
    r.check(
        "a drop copies an outside file and links an inside one, one per line (ED-18)",
        dropped && changed && ed.text() == want,
        || {
            format!(
                "dropped {dropped}, changed {changed}, text {:?}",
                ed.text().get(line_end.saturating_sub(20)..line_end + 120)
            )
        },
    );
    let copied = std::fs::read(folder.join("My photo #1.png")).ok();
    r.check(
        "the dropped file is copied, never moved, and the inside one isn't copied",
        copied.as_deref() == Some(&png[..])
            && photo.exists()
            && names_in(&folder) == ["My photo #1.png"],
        || {
            format!(
                "attachments {:?}, source exists {}",
                names_in(&folder),
                photo.exists()
            )
        },
    );
    let undos = undo_to(ed, original);
    r.check(
        "one undo takes the dropped links back",
        undos == 1 && ed.text() == original,
        || format!("{undos} undos"),
    );

    // A file that isn't an image is an inline link: at the drop point.
    let dropped = emit_drop(&view, std::slice::from_ref(&spec), wx as f64, wy as f64);
    let changed = wait_for(3000, || ed.text() != original);
    let line = line_of(&ed.text(), plain);
    let src = line_of(original, plain);
    let want = format!(
        "{}[Spec v2.pdf](<../docs/Spec%20v2.pdf>){}",
        &src[..2],
        &src[2..]
    );
    r.check(
        "a file that isn't an image is linked at the drop point, inline (§20)",
        dropped && changed && line == want,
        || format!("line {line:?}"),
    );
    undo_to(ed, original);

    // A web URI dropped (a browser link): its text goes in, no toast.
    notices.borrow_mut().clear();
    let web = gio::File::for_uri("https://example.com/a%20b.png");
    emit_drop_files(&view, std::slice::from_ref(&web), wx as f64, wy as f64);
    let changed = wait_for(3000, || ed.text() != original);
    let line = line_of(&ed.text(), plain);
    let want = format!("{}https://example.com/a%20b.png{}", &src[..2], &src[2..]);
    r.check(
        "a dropped web URI goes in as text, with no toast (ED-18)",
        changed && line == want && notices.borrow().is_empty(),
        || format!("line {line:?}, notices {:?}", notices.borrow()),
    );
    let undos = undo_to(ed, original);
    r.check(
        "one undo takes the dropped URI back",
        undos == 1 && ed.text() == original,
        || format!("{undos} undos"),
    );

    // A pasted image, on an empty line: in place.
    let b = ed.buffer().clone();
    b.place_cursor(&view.iter_at(Pos::new(empty, 0)));
    view.clipboard().set_texture(&test_texture());
    view.emit_paste_clipboard();
    let changed = wait_for(3000, || ed.text() != original);
    let pasted: Vec<String> = names_in(&folder)
        .into_iter()
        .filter(|n| n.starts_with("Pasted image "))
        .collect();
    let name_ok = pasted.len() == 1 && {
        let stamp = &pasted[0]["Pasted image ".len()..pasted[0].len() - 4];
        stamp.len() == 14 && stamp.bytes().all(|c| c.is_ascii_digit())
    };
    let line = ed
        .text()
        .split('\n')
        .nth(empty as usize)
        .unwrap_or("")
        .to_string();
    let want = pasted
        .first()
        .map(|n| attach::link_text(&note, &folder.join(n)))
        .unwrap_or_default();
    r.check(
        "a pasted image is saved as “Pasted image YYYYMMDDHHMMSS.png” and linked in place (ED-18)",
        changed
            && name_ok
            && line == want
            && line.starts_with("![](<../attachments/Pasted%20image%20"),
        || format!("files {pasted:?}, line {line:?}"),
    );
    let undos = undo_to(ed, original);
    r.check(
        "one undo takes the pasted image's link back",
        undos == 1 && ed.text() == original,
        || format!("{undos} undos"),
    );

    // Pasted file URIs act as a drop at the cursor; the name is taken now.
    b.place_cursor(&view.iter_at(Pos::new(empty, 0)));
    let list = file_list(std::slice::from_ref(&photo));
    view.clipboard()
        .set_content(Some(&gdk::ContentProvider::for_value(&list.to_value())))
        .ok();
    view.emit_paste_clipboard();
    let changed = wait_for(3000, || ed.text() != original);
    let line = ed
        .text()
        .split('\n')
        .nth(empty as usize)
        .unwrap_or("")
        .to_string();
    r.check(
        "pasted file URIs are attached, and a taken name gets Obsidian's suffix (ED-18)",
        changed
            && line == "![](<../attachments/My%20photo%20%231%201.png>)"
            && folder.join("My photo #1 1.png").exists(),
        || format!("line {line:?}, attachments {:?}", names_in(&folder)),
    );
    undo_to(ed, original);

    // Plain text still pastes as text.
    b.place_cursor(&view.iter_at(Pos::new(empty, 0)));
    view.clipboard().set_text("plain words");
    view.emit_paste_clipboard();
    let changed = wait_for(2000, || ed.text() != original);
    let line = ed
        .text()
        .split('\n')
        .nth(empty as usize)
        .unwrap_or("")
        .to_string();
    r.check(
        "plain text pastes as text",
        changed && line == "plain words",
        || format!("line {line:?}"),
    );
    undo_to(ed, original);

    // A file that can't be read: a notice, nothing inserted, nothing left.
    let before = names_in(&folder);
    notices.borrow_mut().clear();
    let gone = outside.join("Gone.pdf");
    emit_drop(&view, &[photo.clone(), gone], wx as f64, wy as f64);
    let told = wait_for(3000, || !notices.borrow().is_empty());
    pump(200);
    r.check(
        "a failed attachment inserts nothing, leaves nothing and says so (ED-18)",
        told && ed.text() == original && names_in(&folder) == before,
        || {
            format!(
                "notices {:?}, attachments {:?}",
                notices.borrow(),
                names_in(&folder)
            )
        },
    );

    // FILE-01: a CRLF note's links are joined with CRLF.
    let crlf = LiveEditor::new(PathBuf::new());
    crlf.load("one\r\ntwo\r\n");
    crlf.set_newline("\r\n");
    let t = AttachTarget {
        vault: vault.clone(),
        note: vault.join("c.md"),
        folder: vault.join("attachments"),
    };
    crlf.set_attach_target(Box::new(move || Some(t.clone())));
    crlf.buffer()
        .place_cursor(&crlf.view().iter_at(Pos::new(0, 3)));
    crlf.attach_files(&[gio::File::for_path(&spec), gio::File::for_path(&spec)]);
    let changed = wait_for(3000, || crlf.text() != "one\r\ntwo\r\n");
    r.check(
        "links in a CRLF note use CRLF (FILE-01)",
        changed
            && crlf.text()
                == "one[Spec v2.pdf](<docs/Spec%20v2.pdf>)\r\n[Spec v2.pdf](<docs/Spec%20v2.pdf>)\r\ntwo\r\n",
        || format!("{:?}", crlf.text()),
    );

    ed.set_attach_target(Box::new(|| None));
    placement(&vault, &photo, &spec, r);
    let _ = std::fs::remove_dir_all(&tmp);
    pos_at_over_hidden_syntax(ed, original, empty, r);
}

/// Attach `files` at `cursor` in a fresh editor holding `note` (a note at
/// the top of `vault`), run `meanwhile` before the store finishes, and
/// return the text once the links are in (or after three seconds).
fn attached(
    vault: &Path,
    note: &str,
    cursor: Pos,
    files: &[&Path],
    meanwhile: impl FnOnce(&LiveEditor),
) -> String {
    let ed = LiveEditor::new(PathBuf::new());
    ed.load(note);
    let t = AttachTarget {
        vault: vault.to_path_buf(),
        note: vault.join("p.md"),
        folder: vault.join("attachments"),
    };
    ed.set_attach_target(Box::new(move || Some(t.clone())));
    ed.buffer().place_cursor(&ed.view().iter_at(cursor));
    let files: Vec<gio::File> = files.iter().map(gio::File::for_path).collect();
    ed.attach_files(&files);
    meanwhile(&ed);
    let before = ed.text();
    wait_for(3000, || ed.text() != before);
    pump(50);
    ed.text()
}

/// §20 (Ben, 2026-11-30; the final review's C2, I1 and M2): a reload while
/// the store runs puts the links at the cursor and deletes nothing; links
/// never go inside a table (an image) or a code block, but after it; an
/// inline link never lands on the closing `---` of front matter that ends
/// the note. `photo` is outside `vault` (copied), `spec` inside it.
fn placement(vault: &Path, photo: &Path, spec: &Path, r: &mut Report) {
    let pdf = "[Spec v2.pdf](<docs/Spec%20v2.pdf>)";
    // C2: the end mark followed the reloaded text to its end, and the
    // whole note was replaced with the link.
    let image = attached(vault, "one\ntwo\nthree\n", Pos::new(2, 2), &[photo], |ed| {
        ed.reload_keeping_position("alpha\nbeta\ngamma\n")
    });
    let file = attached(vault, "one\ntwo\n", Pos::new(1, 1), &[spec], |ed| {
        ed.reload_keeping_position("alpha\nbeta\n")
    });
    let replaced = attached(vault, "one\ntwo\n", Pos::new(1, 1), &[spec], |ed| {
        ed.replace_text("alpha\nbeta\n")
    });
    let _ = std::fs::remove_dir_all(vault.join("attachments"));
    r.check(
        "a drop that finishes after a reload or Reload goes in at the cursor, placed as a fresh drop, deleting nothing (§20)",
        image.starts_with("alpha\nbeta\ngamma\n![](<attachments/My%20photo%20%231")
            && image.ends_with(".png>)\n")
            && file == format!("alpha\nb{pdf}eta\n")
            && replaced == file,
        || format!("{image:?}, {file:?}, {replaced:?}"),
    );

    // I1: an image in a table goes after the table, with a blank line; a
    // file link stays in the cell.
    let table = "a\n\n| a | b |\n|---|---|\n| c | d |\n\nb\n";
    let in_table = attached(vault, table, Pos::new(4, 3), &[spec, photo], |_| {});
    let _ = std::fs::remove_dir_all(vault.join("attachments"));
    let cell = attached(vault, table, Pos::new(4, 3), &[spec], |_| {});
    // In a code block, any link goes after it.
    let code = "```\nlet x = 1;\n```\n";
    let in_code = attached(vault, code, Pos::new(1, 4), &[spec], |_| {});
    r.check(
        "an image dropped in a table goes after it, a file link stays in the cell, and any link in a code block goes after it, with blank lines (§20)",
        in_table
            == format!(
                "a\n\n| a | b |\n|---|---|\n| c | d |\n\n{pdf}\n![](<attachments/My%20photo%20%231.png>)\n\nb\n"
            )
            && cell == format!("a\n\n| a | b |\n|---|---|\n| c{pdf} | d |\n\nb\n")
            && in_code == format!("```\nlet x = 1;\n```\n\n{pdf}\n"),
        || format!("{in_table:?}, {cell:?}, {in_code:?}"),
    );

    // M2: front matter that ends the note, with no line break after it.
    let front = attached(vault, "---\na: 1\n---", Pos::new(2, 3), &[spec], |_| {});
    r.check(
        "a file link dropped after front matter that ends the note goes on a new line, not on the closing fence (§20)",
        front == format!("---\na: 1\n---\n{pdf}"),
        || format!("{front:?}"),
    );
    let _ = std::fs::remove_dir_all(vault.join("attachments"));
}

/// Finding 12 of the review: a point just left of the first visible
/// character after hidden syntax (a heading's `#`s, `==`) maps to a visible
/// place on that line, never into the hidden markers.
fn pos_at_over_hidden_syntax(ed: &LiveEditor, original: &str, away: i32, r: &mut Report) {
    let view = ed.view().clone();
    let first = ed.first_body_pos().line as usize;
    let lines: Vec<&str> = original.split('\n').collect();
    let heading = (first..lines.len()).find(|&i| lines[i].starts_with("## "));
    let highlight =
        (first..lines.len()).find(|&i| lines[i].contains("==") && !lines[i].starts_with('|'));
    let mut cases = Vec::new();
    if let Some(h) = heading {
        let col = lines[h].find(|c: char| c != '#' && c != ' ').unwrap_or(0);
        cases.push(("heading", h as i32, col));
    }
    if let Some(h) = highlight {
        cases.push(("highlight", h as i32, lines[h].find("==").unwrap_or(0) + 2));
    }
    if cases.is_empty() {
        r.skip("pos_at over hidden syntax", "no heading or highlight");
        return;
    }
    for (what, line, col) in cases {
        // The cursor elsewhere, so the markers are hidden.
        ed.place_cursor(Pos::new(away, 0));
        ed.reparse_now();
        view.scroll_to_pos(Pos::new(line, 0), 0.3);
        pump(300);
        let marker_hidden = hidden_at(&view, Pos::new(line, col as i32 - 1));
        let (x, y) = point_before(&view, Pos::new(line, col as i32));
        let hit = view.pos_at(x, y);
        let line_len = lines[line as usize].len() as i32;
        r.check(
            &format!("a point over a {what}'s hidden markers maps to a visible place (ED-18, G2)"),
            marker_hidden
                && hit.line == line
                && (hit.col == line_len || !hidden_at(&view, hit))
                && hit.col >= col as i32,
            || format!("markers hidden {marker_hidden}, ({x}, {y}) mapped to {hit:?}, first visible col {col}"),
        );
    }
}

/// The window's mapped `LiveView`, if a note shows.
fn live_view(root: &gtk::Widget) -> Option<LiveView> {
    if let Some(v) = root.downcast_ref::<LiveView>()
        && v.is_mapped()
    {
        return Some(v.clone());
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(v) = live_view(&c) {
            return Some(v);
        }
        child = c.next_sibling();
    }
    None
}

/// The paths listed one per line in `file`.
fn read_list(file: &str) -> Vec<PathBuf> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// What a hook does with its window and its parameter.
type Hook = Box<dyn Fn(&adw::ApplicationWindow, String)>;

/// `BURROW_DEV_HOOKS=1`: window actions for `tools/xvfb/app.sh`'s `act`.
/// - `dev-drop "X,Y,LIST"` drops the files listed in the file LIST (one
///   path per line) at window point (X, Y), through the editor's own drop
///   target.
/// - `dev-clip-image PATH` puts the image at PATH on the clipboard as image
///   data (a texture, as a screenshot tool does).
/// - `dev-clip-files LIST` puts the listed files on the clipboard as file
///   URIs (as Files' Copy does).
/// - `dev-paste ANY` pastes (`paste-clipboard`, Ctrl+V's signal); its
///   parameter is ignored.
pub fn install_hooks(window: &adw::ApplicationWindow) {
    if std::env::var_os("BURROW_DEV_HOOKS").is_none() {
        return;
    }
    let action = |name: &str, f: Hook| {
        let a = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        let w = window.downgrade();
        a.connect_activate(move |_, p| {
            let param = p.and_then(|p| p.get::<String>()).unwrap_or_default();
            if let Some(win) = w.upgrade() {
                f(&win, param);
            }
        });
        window.add_action(&a);
    };
    action(
        "dev-drop",
        Box::new(|win, p| {
            let mut parts = p.splitn(3, ',');
            let (Some(x), Some(y), Some(list)) = (parts.next(), parts.next(), parts.next()) else {
                eprintln!("dev-drop: want X,Y,LIST");
                return;
            };
            let (x, y) = (x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
            let Some(view) = live_view(win.upcast_ref()) else {
                eprintln!("dev-drop: no note shows");
                return;
            };
            let at = win
                .compute_point(&view, &graphene::Point::new(x, y))
                .unwrap_or(graphene::Point::new(x, y));
            let ok = emit_drop(&view, &read_list(list), at.x() as f64, at.y() as f64);
            eprintln!("dev-drop: at ({}, {}) in the view: {ok}", at.x(), at.y());
        }),
    );
    action(
        "dev-clip-image",
        Box::new(|win, path| match gdk::Texture::from_filename(&path) {
            Ok(t) => win.clipboard().set_texture(&t),
            Err(e) => eprintln!("dev-clip-image: {e}"),
        }),
    );
    action(
        "dev-clip-files",
        Box::new(|win, list| {
            let list = file_list(&read_list(&list));
            win.clipboard()
                .set_content(Some(&gdk::ContentProvider::for_value(&list.to_value())))
                .ok();
        }),
    );
    action(
        "dev-paste",
        Box::new(|win, _| {
            if let Some(view) = live_view(win.upcast_ref()) {
                view.emit_paste_clipboard();
            }
        }),
    );
}
