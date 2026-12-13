//! Pasted and dropped images and files (spec ED-18, §20 "Decided while
//! planning milestone 7"): the editor's side. The rules (where, what name,
//! which link) are `burrow_core::attach`.
//!
//! - **Drop:** a capture-phase `GtkDropTarget` for file lists, ahead of
//!   GtkTextView's own text drop target, maps the drop point with
//!   `LiveView::pos_at` (§6.1 G2), never `get_iter_at_location`.
//! - **Paste:** Ctrl+V of file URIs acts as a drop at the cursor; image data
//!   with no text beside it is saved as `Pasted image YYYYMMDDHHMMSS.png`.
//!   Text pastes as text (`writing`: a URL over a selection makes a link).
//! - **Placement (§20):** images go on lines of their own (ED-11); links
//!   to other files are inline Markdown and go in at the point, like typed
//!   text. A dropped URI that isn't a local file goes in as text. Never
//!   inside a table (an image) or a code block (any link): after it.
//! - **Storing** runs off the main thread, all or nothing; then the links go
//!   in as one undo step where the drop or paste was (marks follow edits
//!   made meanwhile; after a load or reload, at the cursor instead). A
//!   failure is a toast, and nothing is inserted.

use super::{Inner, LiveEditor, to_pos};
use crate::i18n::{gettext, gettext_f};
use burrow_core::attach::{self, Job, Source, Stored};
use burrow_core::markdown::Pos;
use relm4::gtk::{self, gdk, gio, glib, prelude::*};
use std::cell::{Cell, RefCell};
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
    /// Bumped each time the text is replaced (a load, a reload, Reload on
    /// the conflict banner): a spot made before then is stale (§20).
    text_gen: Cell<u32>,
}

/// One thing to put in, in order.
enum Item {
    /// A file already in the vault: linked in place.
    InVault(PathBuf),
    /// The next stored file.
    Stored,
    /// A dropped URI that isn't a local file (a web link dragged from a
    /// browser): inserted as text, as GTK's text drop would have.
    Text(String),
}

/// What the worker stores: a job, or pasted image data, encoded there as
/// PNG (a 4K screenshot takes about 100 ms to encode).
enum Pending {
    Job(Job),
    Png {
        texture: gdk::Texture,
        dir: PathBuf,
        name: String,
    },
}

impl Pending {
    fn into_job(self) -> Job {
        match self {
            Pending::Job(j) => j,
            Pending::Png { texture, dir, name } => Job {
                source: Source::Bytes(texture.save_to_png_bytes().to_vec()),
                dir,
                name,
            },
        }
    }
}

/// Where the links go: the drop point, or the paste's selection (replaced).
pub(super) struct Spot {
    start: gtk::TextMark,
    end: gtk::TextMark,
    /// The insert menu's Image… (ED-13, §20): the links are a block, placed
    /// as the menu places every block (`edit::place_block`: in place of a
    /// blank line or on a new line after a line with text, blank lines
    /// around them), whatever their type. Drops and pastes leave it false.
    block: bool,
    /// The text's generation when the spot was made (`Attach::text_gen`).
    generation: u32,
}

/// The name a file is called in messages.
fn display_name(f: &gio::File) -> String {
    f.basename()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| f.uri().to_string())
}

/// Whether a file-list drop target with `formats` takes a drag offering
/// `offered` with `actions` (ED-18): GTK's own check, kept when `accept` is
/// overridden, so dragged text still reaches GtkTextView's string target.
/// `offered` gets the types its MIME types deserialize to, as a `GdkDrop`'s
/// formats already have (`text/uri-list` gives `GdkFileList`; `text/plain`
/// doesn't).
pub fn takes_drop(
    formats: &gdk::ContentFormats,
    offered: &gdk::ContentFormats,
    actions: gdk::DragAction,
) -> bool {
    formats.match_(&offered.clone().union_deserialize_types())
        && actions.contains(gdk::DragAction::COPY)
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
}

impl Inner {
    pub(super) fn weak(&self) -> Weak<Inner> {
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

    /// The text was replaced (a load or a reload, VLT-08): a paste, drop or
    /// Image… still finishing goes in at the cursor, deleting nothing (§20).
    pub(super) fn text_replaced(&self) {
        let g = &self.attach.text_gen;
        g.set(g.get().wrapping_add(1));
    }

    /// Marks from `s` to `e` that follow edits while the store runs.
    pub(super) fn spot(&self, s: &gtk::TextIter, e: &gtk::TextIter, block: bool) -> Spot {
        Spot {
            start: self.buffer.create_mark(None, s, true),
            end: self.buffer.create_mark(None, e, false),
            block,
            generation: self.attach.text_gen.get(),
        }
    }

    /// Where `spot` is now, and whether it is the place it was made for.
    /// After a load or reload (Ben, 2026-11-30, §20) the marks no longer
    /// mean anything (a `set_text` collapses them and the end mark follows
    /// the new text to its end, so the spot would cover the whole note):
    /// the place is the cursor, covering nothing, and the links are placed
    /// as a fresh drop or paste there would be.
    pub(super) fn spot_range(&self, spot: &Spot) -> (gtk::TextIter, gtk::TextIter, bool) {
        let b = &self.buffer;
        if spot.generation == self.attach.text_gen.get() {
            (b.iter_at_mark(&spot.start), b.iter_at_mark(&spot.end), true)
        } else {
            let i = b.iter_at_mark(&b.get_insert());
            (i, i, false)
        }
    }

    /// Marks at `at` that stay put while the store runs.
    fn spot_at(&self, at: Pos) -> Spot {
        let it = self.iter(at);
        self.spot(&it, &it, false)
    }

    /// The cursor, or with `selection` the selection a paste replaces.
    pub(super) fn cursor_spot(&self, selection: bool) -> Spot {
        let b = &self.buffer;
        let (s, e) = match b.selection_bounds() {
            Some((s, e)) if selection => (s, e),
            _ => {
                let i = b.iter_at_mark(&b.get_insert());
                (i, i)
            }
        };
        self.spot(&s, &e, false)
    }

    pub(super) fn drop_spot(&self, spot: &Spot) {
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
        // Overriding `accept` replaces GTK's format and action check: keep
        // it, or this target would take dragged text too and drop nothing.
        target.connect_accept(move |t, drop| {
            w.upgrade().is_some_and(|i| i.view.is_editable())
                && t.formats()
                    .is_some_and(|f| takes_drop(&f, &drop.formats(), drop.actions()))
        });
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
            // ED-17: then a URL over selected text makes a link.
            if let Some(i) = w.upgrade()
                && (i.paste_attachment() || i.paste_over_selection())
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
                // URI list): paste the text, so a URL over selected text
                // makes a link here too (ED-17).
                if files.is_empty() || files.iter().any(|f| f.path().is_none()) {
                    i.paste_text_at(cb, spot);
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
                        i.attach_notice(gettext("Couldn’t paste the image"));
                    }
                }
            });
            return true;
        }
        false
    }

    /// Pasted image data (ED-18): saved as PNG under
    /// `Pasted image YYYYMMDDHHMMSS.png`, encoded off the main thread.
    fn attach_texture(&self, texture: gdk::Texture, spot: Spot) {
        let Some(t) = self.attach_target() else {
            self.drop_spot(&spot);
            return;
        };
        let stamp = glib::DateTime::now_local()
            .and_then(|d| d.format("%Y%m%d%H%M%S"))
            .map(|s| s.to_string())
            .unwrap_or_default();
        let job = Pending::Png {
            texture,
            dir: t.folder,
            name: attach::pasted_image_name(&stamp),
        };
        self.store_and_link(vec![Item::Stored], vec![job], vec![String::new()], spot);
    }

    /// Attach `files` at `spot` (ED-18, §20): outside the vault, copied into
    /// the attachments folder under a Windows-safe name; inside, linked in
    /// place. A URI that isn't a local file goes in as text.
    pub(super) fn attach_files_at(&self, files: &[gio::File], spot: Spot) {
        if files.is_empty() || !self.view.is_editable() {
            self.drop_spot(&spot);
            return;
        }
        let Some(t) = self.attach_target() else {
            self.drop_spot(&spot);
            return;
        };
        let mut items = Vec::with_capacity(files.len());
        let (mut jobs, mut names) = (Vec::new(), Vec::new());
        for f in files {
            let Some(path) = f.path() else {
                items.push(Item::Text(f.uri().to_string()));
                continue;
            };
            let name = display_name(f);
            match attach::in_vault(&t.vault, &path) {
                // A name that isn't UTF-8 can't be written in a link that
                // finds it again.
                Some(inside) if inside.to_str().is_none() => {
                    self.drop_spot(&spot);
                    self.attach_notice(gettext_f("Couldn’t attach “{name}”", &[("name", &name)]));
                    return;
                }
                Some(inside) => items.push(Item::InVault(inside)),
                None => {
                    items.push(Item::Stored);
                    jobs.push(Pending::Job(Job {
                        source: Source::Copy(path),
                        dir: t.folder.clone(),
                        name: attach::safe_file_name(&name),
                    }));
                    names.push(name);
                }
            }
        }
        self.store_and_link(items, jobs, names, spot);
    }

    /// Store `jobs` off the main thread, then put `items` in. `names` are
    /// the jobs' names for messages (empty: a pasted image).
    fn store_and_link(&self, items: Vec<Item>, jobs: Vec<Pending>, names: Vec<String>, spot: Spot) {
        let w = self.weak();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let jobs: Vec<Job> = jobs.into_iter().map(Pending::into_job).collect();
                attach::store_all(&jobs)
            })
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
                    let name = names.get(n).cloned().unwrap_or_default();
                    eprintln!("burrow: can't attach {name:?}: {e}");
                    i.attach_notice(if name.is_empty() {
                        gettext("Couldn’t save the pasted image")
                    } else {
                        gettext_f("Couldn’t attach “{name}”", &[("name", &name)])
                    });
                }
            }
        });
    }

    /// The files are stored: put one link (or text) per item at `spot`.
    fn link_stored(&self, items: Vec<Item>, stored: Stored, spot: Spot) {
        let target = self.attach_target().filter(|_| self.view.is_editable());
        let Some(t) = target else {
            stored.discard();
            self.drop_spot(&spot);
            return;
        };
        let mut files = stored.files.iter();
        let mut image = false;
        let mut lines = Vec::with_capacity(items.len());
        for it in &items {
            let path = match it {
                Item::InVault(p) => Some(p),
                Item::Stored => files.next(),
                Item::Text(uri) => {
                    lines.push(uri.clone());
                    None
                }
            };
            if let Some(p) = path {
                image |= burrow_core::vault::is_image_path(p);
                lines.push(attach::link_text(&t.note, p));
            }
        }
        self.insert_links(&spot, &lines, !image);
        self.drop_spot(&spot);
    }

    /// Put `links` at `spot` (`attach::insertion`: at the point when
    /// `inline`, else on lines of their own; for the insert menu's block
    /// spot, `edit::place_block`), as one undo step, and the cursor after
    /// them. Never inside a table (an image) or a code block (any link):
    /// after it, as a block (Ben, 2026-11-30, §20).
    fn insert_links(&self, spot: &Spot, links: &[String], inline: bool) {
        let b = &self.buffer;
        // The model is the text's before the iterators are taken.
        self.reparse_if_stale();
        let (mut s, mut e, fresh) = self.spot_range(spot);
        // A delete after it leaves it where it is.
        let mut at = to_pos(&s);
        // ED-05: never into hidden front matter. When it ends the note with
        // no line break, its end is after the closing `---` (final review
        // M2): an inline link there would break the fence.
        let mut after_fence = false;
        if let Some(fm) = self.hidden_front_matter()
            && at <= fm.end
        {
            at = fm.end;
            after_fence = fm.end.col > 0;
        }
        let below = attach::block_end(&self.state.borrow().model, at.line, inline)
            .map(|l| b.create_mark(None, &self.iter(Pos::new(l, 0)), true));
        b.begin_user_action();
        if s != e {
            b.delete(&mut s, &mut e);
        }
        let cursor = if let Some(m) = below {
            let line = b.iter_at_mark(&m).line();
            b.delete_mark(&m);
            self.put_block(line, links)
        } else if spot.block && fresh {
            self.put_block(at.line, links)
        } else {
            let line = self.line_text(at.line);
            let prev = (at.line > 0).then(|| self.line_text(at.line - 1));
            // "\n": the insert handler converts it to the note's ending
            // (FILE-01).
            let (col, mut text) = attach::insertion(
                prev.as_deref(),
                &line,
                at.col.max(0) as usize,
                links,
                "\n",
                inline,
            );
            if after_fence && inline {
                text.insert(0, '\n');
            }
            let mut it = self.iter(Pos::new(at.line, col as i32));
            let after = b.create_mark(None, &it, false);
            b.insert(&mut it, &text);
            after
        };
        b.end_user_action();
        b.place_cursor(&b.iter_at_mark(&cursor));
        b.delete_mark(&cursor);
        self.view.scroll_mark_onscreen(&b.get_insert());
        self.view.grab_focus();
    }

    /// Put `links` as a block at `line`, as the insert menu places every
    /// block (`edit::place_block`: in place of a blank line, or on a new
    /// line after a line with text, blank lines around them). Returns a
    /// mark where the cursor goes: after the links, before the blank line
    /// after them.
    fn put_block(&self, line: i32, links: &[String]) -> gtk::TextMark {
        let b = &self.buffer;
        let prev = (line > 0).then(|| self.line_text(line - 1));
        let next = (line + 1 < b.line_count()).then(|| self.line_text(line + 1));
        let placed = burrow_core::edit::place_block(
            prev.as_deref(),
            &self.line_text(line),
            next.as_deref(),
            &links.join("\n"),
        );
        // A blank line is replaced: its spaces go first.
        let mut s = self.iter(Pos::new(line, placed.splice.range.start as i32));
        let mut e = self.iter(Pos::new(line, placed.splice.range.end as i32));
        if s != e {
            b.delete(&mut s, &mut e);
        }
        let text = placed.splice.text;
        let end = text.trim_end_matches('\n').len();
        let (links_part, rest) = text.split_at(end);
        // Marks, because the line-ending handler re-inserts converted text
        // (FILE-01): `end` follows the text in, `cursor` stays before what
        // goes in after it.
        let it = self.iter(Pos::new(line, placed.splice.range.start as i32));
        let end = b.create_mark(None, &it, false);
        b.insert(&mut b.iter_at_mark(&end), links_part);
        let cursor = b.create_mark(None, &b.iter_at_mark(&end), true);
        b.insert(&mut b.iter_at_mark(&end), rest);
        b.delete_mark(&end);
        cursor
    }
}

#[cfg(feature = "dev")]
impl LiveEditor {
    /// ED-18: attach `files` at the cursor, as a drop there would: files
    /// outside the vault are copied into the attachments folder, files
    /// inside it are linked in place, one link per line, as one undo step.
    /// The insert menu's Image… (ED-13) does the same in place of its
    /// `/query` (`attach_files_at`).
    pub fn attach_files(&self, files: &[gio::File]) {
        let spot = self.inner.cursor_spot(false);
        self.inner.attach_files_at(files, spot);
    }
}
