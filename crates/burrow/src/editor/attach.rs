//! Pasted and dropped images and files (spec ED-18, §20 "Decided while
//! planning milestone 7"): the editor's side. The rules (where, what name,
//! which link) are `burrow_core::attach`.
//!
//! - **Drop:** a capture-phase `GtkDropTarget` for file lists, ahead of
//!   GtkTextView's own text drop target, maps the drop point with
//!   `LiveView::pos_at` (§6.1 G2), never `get_iter_at_location`.
//! - **Paste:** Ctrl+V of file URIs acts as a drop at the cursor; image data
//!   with no text beside it is saved as `Pasted image YYYYMMDDHHMMSS.png`.
//!   Plain text pastes as before.
//! - **Storing** runs off the main thread, all or nothing; then the links go
//!   in as one undo step where the drop or paste was (marks follow edits
//!   made meanwhile). A failure is a toast, and nothing is inserted.

use super::{Inner, LiveEditor, to_pos};
use crate::i18n::{gettext, gettext_f};
use burrow_core::attach::{self, Job, Source, Stored};
use burrow_core::markdown::Pos;
use relm4::gtk::{self, gdk, gio, glib, prelude::*};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

/// Where a note's attachments go and what links are relative to (the pane
/// knows the vault; the developer modes make one up).
#[derive(Clone, Debug)]
pub struct AttachTarget {
    /// The vault's folder.
    pub vault: PathBuf,
    /// The note's file, absolute.
    pub note: PathBuf,
    /// The attachments folder for the note (`attach::folder_for`).
    pub folder: PathBuf,
}

/// Asked at each paste or drop, and again when the links go in (the note
/// may have moved meanwhile).
pub type TargetFn = Box<dyn Fn() -> Option<AttachTarget>>;
type NoticeFn = Rc<dyn Fn(String)>;

/// The editor's attachment hooks.
#[derive(Default)]
pub(super) struct Attach {
    target: RefCell<Option<TargetFn>>,
    notice: RefCell<Option<NoticeFn>>,
}

/// One thing to link: a file already in the vault, or one to store first.
enum Item {
    InVault(PathBuf),
    Store(Job),
}

/// Where the links go: the drop point, or the paste's selection (replaced).
struct Spot {
    start: gtk::TextMark,
    end: gtk::TextMark,
}

/// The name a file is called in messages.
fn display_name(f: &gio::File) -> String {
    f.basename()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| f.uri().to_string())
}

impl LiveEditor {
    /// ED-18: where attachments go, asked at each paste or drop. Without
    /// one, nothing is attached.
    pub fn set_attach_target(&self, f: TargetFn) {
        *self.inner.attach.target.borrow_mut() = Some(f);
    }

    /// ED-18: `f` shows a message (a toast) when an attachment fails.
    pub fn connect_attach_notice(&self, f: impl Fn(String) + 'static) {
        *self.inner.attach.notice.borrow_mut() = Some(Rc::new(f));
    }

    /// ED-18: attach `files` at the cursor, as a drop there would: files
    /// outside the vault are copied into the attachments folder, files
    /// inside it are linked in place, one link per line, as one undo step.
    /// The insert menu's Image… (ED-13) calls this with the chosen file.
    pub fn attach_files(&self, files: &[gio::File]) {
        let spot = self.inner.cursor_spot(false);
        self.inner.attach_files_at(files, spot);
    }
}

impl Inner {
    fn weak(&self) -> Weak<Inner> {
        self.me.borrow().clone()
    }

    fn attach_target(&self) -> Option<AttachTarget> {
        self.attach.target.borrow().as_ref().and_then(|f| f())
    }

    fn attach_notice(&self, text: String) {
        eprintln!("burrow: {text}");
        let f = self.attach.notice.borrow().clone();
        if let Some(f) = f {
            f(text);
        }
    }

    /// Marks at `at` that stay put while the store runs.
    fn spot_at(&self, at: Pos) -> Spot {
        let it = self.iter(at);
        Spot {
            start: self.buffer.create_mark(None, &it, true),
            end: self.buffer.create_mark(None, &it, false),
        }
    }

    /// The cursor, or with `selection` the selection a paste replaces.
    fn cursor_spot(&self, selection: bool) -> Spot {
        let b = &self.buffer;
        let (s, e) = match b.selection_bounds() {
            Some((s, e)) if selection => (s, e),
            _ => {
                let i = b.iter_at_mark(&b.get_insert());
                (i, i)
            }
        };
        Spot {
            start: b.create_mark(None, &s, true),
            end: b.create_mark(None, &e, false),
        }
    }

    fn drop_spot(&self, spot: &Spot) {
        self.buffer.delete_mark(&spot.start);
        self.buffer.delete_mark(&spot.end);
    }

    /// The capture-phase drop target for file lists (ED-18), and the paste
    /// handler. Called once from `LiveEditor::new`.
    pub(super) fn install_attach(self: &Rc<Self>) {
        // §6.1 G2: GtkTextView's own drop target takes strings (dragged
        // text) and maps the point with `gtk_text_layout_get_iter_at_pixel`,
        // safe only while G11 holds. This one comes first, in the capture
        // phase, so a file drop never reaches it, and maps the point itself.
        let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        target.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        target.connect_accept(move |_, _| w.upgrade().is_some_and(|i| i.view.is_editable()));
        let w = Rc::downgrade(self);
        target.connect_drop(move |_, value, x, y| {
            let (Some(i), Ok(list)) = (w.upgrade(), value.get::<gdk::FileList>()) else {
                return false;
            };
            let at = i.view.pos_at(x, y);
            let spot = i.spot_at(at);
            i.attach_files_at(&list.files(), spot);
            true
        });
        self.view.add_controller(target);

        let w = Rc::downgrade(self);
        self.view.connect_paste_clipboard(move |v| {
            if let Some(i) = w.upgrade()
                && i.paste_attachment()
            {
                v.stop_signal_emission_by_name("paste-clipboard");
            }
        });
    }

    /// Ctrl+V (ED-18): file URIs on the clipboard attach at the cursor;
    /// image data with no text beside it is saved as a pasted image. False
    /// leaves the paste to GTK (plain text, and anything else).
    fn paste_attachment(&self) -> bool {
        if !self.view.is_editable() {
            return false;
        }
        let cb = self.view.clipboard();
        let formats = cb.formats();
        let has_text = formats.contains_type(glib::Type::STRING)
            || formats.contain_mime_type("text/plain")
            || formats.contain_mime_type("text/plain;charset=utf-8");
        let can = formats.union_deserialize_types();
        let w = self.weak();
        if can.contains_type(gdk::FileList::static_type()) {
            let spot = self.cursor_spot(true);
            glib::spawn_future_local(async move {
                let value = cb
                    .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
                    .await;
                let Some(i) = w.upgrade() else { return };
                let files = value
                    .ok()
                    .and_then(|v| v.get::<gdk::FileList>().ok())
                    .map(|l| l.files())
                    .unwrap_or_default();
                // URIs that aren't local files (a web address copied as a
                // URI list): paste the text as GTK would have.
                if files.is_empty() || files.iter().any(|f| f.path().is_none()) {
                    i.drop_spot(&spot);
                    i.buffer.paste_clipboard(&cb, None, i.view.is_editable());
                    return;
                }
                i.attach_files_at(&files, spot);
            });
            return true;
        }
        if !has_text && can.contains_type(gdk::Texture::static_type()) {
            let spot = self.cursor_spot(true);
            glib::spawn_future_local(async move {
                let texture = cb.read_texture_future().await;
                let Some(i) = w.upgrade() else { return };
                match texture {
                    Ok(Some(t)) => i.attach_texture(t, spot),
                    _ => {
                        i.drop_spot(&spot);
                        i.attach_notice(gettext("Couldn't paste the image"));
                    }
                }
            });
            return true;
        }
        false
    }

    /// Pasted image data (ED-18): saved as PNG under
    /// `Pasted image YYYYMMDDHHMMSS.png`.
    fn attach_texture(&self, texture: gdk::Texture, spot: Spot) {
        let Some(t) = self.attach_target() else {
            self.drop_spot(&spot);
            return;
        };
        let stamp = glib::DateTime::now_local()
            .and_then(|d| d.format("%Y%m%d%H%M%S"))
            .map(|s| s.to_string())
            .unwrap_or_default();
        let name = attach::pasted_image_name(&stamp);
        let bytes = texture.save_to_png_bytes();
        let job = Job {
            source: Source::Bytes(bytes.to_vec()),
            dir: t.folder,
            name,
        };
        self.store_and_link(vec![Item::Store(job)], spot, vec![String::new()]);
    }

    /// Attach `files` at `spot` (ED-18, §20): outside the vault, copied into
    /// the attachments folder under a Windows-safe name; inside, linked in
    /// place.
    fn attach_files_at(&self, files: &[gio::File], spot: Spot) {
        if files.is_empty() || !self.view.is_editable() {
            self.drop_spot(&spot);
            return;
        }
        let Some(t) = self.attach_target() else {
            self.drop_spot(&spot);
            return;
        };
        let mut items = Vec::with_capacity(files.len());
        let mut names = Vec::with_capacity(files.len());
        for f in files {
            let name = display_name(f);
            let Some(path) = f.path() else {
                self.drop_spot(&spot);
                self.attach_notice(gettext_f("Couldn't attach “{name}”", &[("name", &name)]));
                return;
            };
            items.push(match attach::in_vault(&t.vault, &path) {
                Some(inside) => Item::InVault(inside),
                None => Item::Store(Job {
                    source: Source::Copy(path),
                    dir: t.folder.clone(),
                    name: attach::safe_file_name(&name),
                }),
            });
            names.push(name);
        }
        self.store_and_link(items, spot, names);
    }

    /// Store what needs storing off the main thread, then insert the links.
    /// `names` are the items' names for messages (empty: a pasted image).
    fn store_and_link(&self, items: Vec<Item>, spot: Spot, names: Vec<String>) {
        let (jobs, job_names): (Vec<Job>, Vec<String>) = items
            .iter()
            .zip(&names)
            .filter_map(|(it, n)| match it {
                Item::Store(j) => Some((j.clone(), n.clone())),
                Item::InVault(_) => None,
            })
            .unzip();
        let w = self.weak();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || attach::store_all(&jobs))
                .await
                .unwrap_or_else(|_| Err((0, std::io::Error::other("the copy stopped"))));
            let Some(i) = w.upgrade() else {
                // The note went meanwhile: nothing links to the files.
                if let Ok(stored) = result {
                    stored.discard();
                }
                return;
            };
            match result {
                Ok(stored) => i.link_stored(items, stored, spot),
                Err((n, e)) => {
                    i.drop_spot(&spot);
                    let name = job_names.get(n).cloned().unwrap_or_default();
                    eprintln!("burrow: can't attach {name:?}: {e}");
                    i.attach_notice(if name.is_empty() {
                        gettext("Couldn't save the pasted image")
                    } else {
                        gettext_f("Couldn't attach “{name}”", &[("name", &name)])
                    });
                }
            }
        });
    }

    /// The files are stored: put one link per item at `spot`.
    fn link_stored(&self, items: Vec<Item>, stored: Stored, spot: Spot) {
        let target = self.attach_target().filter(|_| self.view.is_editable());
        let Some(t) = target else {
            stored.discard();
            self.drop_spot(&spot);
            return;
        };
        let mut files = stored.files.iter();
        let links: Vec<String> = items
            .iter()
            .filter_map(|it| match it {
                Item::InVault(p) => Some(p),
                Item::Store(_) => files.next(),
            })
            .map(|p| attach::link_text(&t.note, p))
            .collect();
        self.insert_links(&spot, &links);
        self.drop_spot(&spot);
    }

    /// Put `links` at `spot`, on lines of their own (`attach::insertion`),
    /// as one undo step, and the cursor after them.
    fn insert_links(&self, spot: &Spot, links: &[String]) {
        let b = &self.buffer;
        b.begin_user_action();
        let (mut s, mut e) = (b.iter_at_mark(&spot.start), b.iter_at_mark(&spot.end));
        if s != e {
            b.delete(&mut s, &mut e);
        }
        let mut at = to_pos(&b.iter_at_mark(&spot.start));
        // ED-05: never into hidden front matter.
        if let Some(fm) = self.hidden_front_matter()
            && at < fm.end
        {
            at = fm.end;
        }
        let start = self.iter(Pos::new(at.line, 0));
        let mut end = start;
        if !end.ends_line() {
            end.forward_to_line_end();
        }
        let line = b.text(&start, &end, true);
        // "\n": the insert handler converts it to the note's ending (FILE-01).
        let (col, text) = attach::insertion(&line, at.col.max(0) as usize, links, "\n");
        let mut it = self.iter(Pos::new(at.line, col as i32));
        let after = b.create_mark(None, &it, false);
        b.insert(&mut it, &text);
        b.end_user_action();
        b.place_cursor(&b.iter_at_mark(&after));
        b.delete_mark(&after);
        self.view.scroll_mark_onscreen(&b.get_insert());
        self.view.grab_focus();
    }
}
