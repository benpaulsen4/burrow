//! One note in a window (FILE-01 to FILE-04, VLT-01): its document state, a
//! fresh editor, the title header and the banner above them. A window makes a
//! new `Pane` for every note it shows and drops the old one, which gives a
//! clean undo history (ED-17) and frees everything (spike findings §6).
//!
//! The note's text is loaded after the pane's first frame has painted
//! (§6.1 G17): a fresh `GtkTextView` that already holds a long text takes
//! about 200 ms to lay out for 1 MB, and an empty one that is then filled
//! takes a few. Until the load, the pane is "not loaded": it holds no text
//! of the note's, so it never saves.

use super::find_bar::FindBar;
use super::notice::{DiskNotice, NoticeAction, NoticeKind};
use crate::app::vault::{Vault, WeakVault};
use crate::app::{follow, suggest};
#[cfg(feature = "dev")]
use crate::dev::leak_probe as probe;
use crate::editor::LiveEditor;
use crate::editor::attach::AttachTarget;
use crate::editor::complete::Source;
use crate::editor::images::Located;
use crate::editor::links::{Follow, LinkState};
use crate::editor::view;
use crate::i18n::gettext;
use crate::note_header::{NoteHeader, TitleEvent};
use crate::properties::{self, Lookup, PropEdit, PropertiesBlock, Refusal, TypeUndo};
use burrow_core::doc::{DiskStep, NoteDoc, Opened, ReadOnly, SaveStep, open_note};
use burrow_core::frontmatter::edit::EditError;
use burrow_core::frontmatter::types::TypesError;
use burrow_core::frontmatter::{self, PropType};
use burrow_core::fs::{ContentHash, LineEnding, content_hash, write_note};
use burrow_core::links::ImageTarget;
use burrow_core::markdown::{Pos, Range};
use burrow_core::search::{self, Query};
use burrow_core::title::{is_empty_note, of_path};
use relm4::adw;
use relm4::gtk::{self, gdk, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

/// What a save did (FILE-02).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    /// Written to disk.
    Saved,
    /// Nothing to write: unchanged, read-only, or not loaded yet (FILE-03).
    Clean,
    /// A move is renaming this note's file (or one it lives under), so the
    /// save was held back. The edits are NOT on disk: this counts as unsaved
    /// everywhere (`needs_decision`), never as `Clean`.
    Held,
    /// The write failed; the note stays dirty (FILE-04).
    Failed,
    /// The file changed on disk: not written, and the conflict banner (E1)
    /// is up.
    Conflict,
    /// The file is gone from disk: not written, and the deleted banner is up.
    Deleted,
}

/// What the pane made of "the file changed" (VLT-08).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskOutcome {
    /// The note hasn't loaded yet: ask again shortly.
    NotReady,
    /// The file is what the pane last saved or read.
    Ignored,
    /// No edits: the buffer shows the new text, silently.
    Reloaded,
    /// Unsaved edits: the conflict banner is up.
    Conflict,
    /// The file is gone: the deleted banner is up.
    Gone,
    /// The file couldn't be read; nothing changed.
    Failed,
}

/// How `reload_with` puts the text in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reload {
    /// A fresh load: cursor at the start, no history (a discard).
    Fresh,
    /// A silent reload: cursor and scroll stay, no history.
    Keeping,
    /// Reload on the conflict banner: cursor and scroll stay, one undo step.
    Undoable,
}

/// The banner for a note Burrow won't edit (FILE-01, VLT-01), or none.
fn show_read_only(banner: &adw::Banner, read_only: Option<ReadOnly>) {
    banner.remove_css_class("error");
    match read_only {
        Some(ReadOnly::NotUtf8) => {
            banner.set_title(&gettext(
                "This note isn’t valid UTF-8 text, so Burrow won’t edit it.",
            ));
            banner.add_css_class("error");
            banner.set_revealed(true);
        }
        Some(ReadOnly::TooLarge) => {
            banner.set_title(&gettext("This note is too large to edit in Burrow."));
            banner.set_revealed(true);
        }
        None => banner.set_revealed(false),
    }
}

/// The pane a window shows, shared with the vault so it can save every
/// window before a quit or a vault switch (FILE-04) without going through
/// the window's message queue.
pub type PaneSlot = Rc<RefCell<Option<Pane>>>;

/// The note's text area: the live editor, or for a note over 10 MB (VLT-01)
/// a plain, read-only text view.
enum Body {
    Live(LiveEditor),
    Plain(gtk::TextView),
}

/// The frame-clock and map handlers that start the deferred load. They are
/// disconnected when the pane drops, so a pane replaced before its first
/// frame leaves nothing behind.
#[derive(Default)]
struct LoadHooks {
    map: Option<(glib::WeakRef<gtk::Widget>, glib::SignalHandlerId)>,
    clock: Option<(glib::WeakRef<gdk::FrameClock>, glib::SignalHandlerId)>,
}

impl LoadHooks {
    fn disconnect(&mut self) {
        if let Some((w, id)) = self.map.take()
            && let Some(w) = w.upgrade()
        {
            w.disconnect(id);
        }
        if let Some((c, id)) = self.clock.take()
            && let Some(c) = c.upgrade()
        {
            c.disconnect(id);
        }
    }
}

/// Where a followed link, a backlink or a search result leads inside a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goto {
    /// LINK-01: a `#Heading`.
    Heading(String),
    /// LINK-03: the line and column of a link; NAV-05: of a match.
    Pos(Pos),
    /// NAV-05: the top of the note (a result that matched only its title).
    Top,
    /// NAV-05: a match in a front-matter value (§20): the top, where the
    /// properties block shows its row, or the match itself when the block
    /// is hidden (Show Markdown Syntax).
    Front(Pos),
    /// NAV-05: "{n} more in this note": the first match on a line after
    /// this one (the result's last listed line).
    After(i32),
}

/// One search match in the note: its line, its bytes in the line, and the
/// property key when it is in a front-matter value (`search::matches_in`).
pub type Hit = (i32, std::ops::Range<usize>, Option<String>);

/// NAV-05: the search whose matches this pane shows, and the matches it
/// found in the text it has. Edits and reloads clear the matches.
#[derive(Default)]
pub struct SearchHits {
    query: Option<Query>,
    hits: Vec<Hit>,
}

impl SearchHits {
    /// The matches of `query`, not found yet (the fidelity checks).
    #[cfg(feature = "dev")]
    pub(crate) fn new(query: Query) -> Self {
        SearchHits {
            query: Some(query),
            hits: Vec::new(),
        }
    }

    /// Find the query's matches in `e`'s text, and show them: in the text,
    /// and as highlighted rows in `block` (§20). With the block showing
    /// (`raw` off), a front-matter match is the row's, not drawn in the
    /// (hidden) text.
    pub(crate) fn apply(&mut self, e: &LiveEditor, block: &PropertiesBlock) {
        self.hits = match &self.query {
            Some(q) => search::match_pieces(e.match_groups(q)),
            None => Vec::new(),
        };
        self.show(e, block);
    }

    /// Show the matches found (again: Show Markdown Syntax was switched).
    pub(crate) fn show(&self, e: &LiveEditor, block: &PropertiesBlock) {
        let raw = e.raw();
        let ranges = (self.hits.iter())
            .filter(|(.., key)| raw || key.is_none())
            .map(|(line, r, _)| {
                Range::new(
                    Pos::new(*line, r.start as i32),
                    Pos::new(*line, r.end as i32),
                )
            })
            .collect();
        e.set_matches(ranges);
        let mut keys: Vec<String> = self.hits.iter().filter_map(|(.., k)| k.clone()).collect();
        keys.dedup();
        block.set_matches(&keys);
    }

    /// NAV-05: an edit clears the search's matches: the editor clears its
    /// own, and this handler the block's rows, once `loaded` (the load's
    /// own text isn't an edit). Weak: the buffer holds the handler, and the
    /// block lives in the header.
    pub(crate) fn clear_on_change(
        hits: &Rc<RefCell<SearchHits>>,
        buffer: &sourceview5::Buffer,
        block: &PropertiesBlock,
        loaded: &Rc<Cell<bool>>,
    ) {
        let (hits, block, l) = (hits.clone(), block.downgrade(), loaded.clone());
        buffer.connect_changed(move |_| {
            if l.get()
                && let Some(block) = block.upgrade()
                && let Ok(mut hits) = hits.try_borrow_mut()
            {
                hits.forget(&block);
            }
        });
    }

    /// ED-21: the find bar opened, and its matches replace the search's in
    /// this note. They don't come back when it closes.
    pub(crate) fn give_way(&mut self, e: &LiveEditor, block: &PropertiesBlock) {
        self.query = None;
        self.hits.clear();
        e.set_matches(Vec::new());
        block.set_matches(&[]);
    }

    /// The text changed: the matches no longer fit it. The editor clears
    /// its own.
    pub(crate) fn forget(&mut self, block: &PropertiesBlock) {
        if !self.hits.is_empty() {
            self.hits.clear();
            block.set_matches(&[]);
        }
    }
}

impl Goto {
    fn go(&self, e: &LiveEditor, hits: &[Hit]) {
        match self {
            Goto::Heading(h) => {
                e.go_to_heading(h);
            }
            Goto::Pos(p) => e.go_to_pos(*p),
            Goto::Front(p) if e.raw() => e.go_to_pos(*p),
            Goto::Top | Goto::Front(_) => go_to_top(e),
            Goto::After(line) => e.go_to_pos(first_after(hits, *line)),
        }
    }
}

/// Go to `to` in `e`. "{n} more in this note" goes by the search's
/// matches; with the find bar open the pane holds none (ED-21, its matches
/// show instead), so they are found here.
fn go_by_search(e: &LiveEditor, search: &RefCell<SearchHits>, to: &Goto) {
    let (query, none) = {
        let s = search.borrow();
        (s.query.clone(), s.hits.is_empty())
    };
    match (to, query) {
        (Goto::After(_), Some(q)) if none => to.go(e, &search::match_pieces(e.match_groups(&q))),
        _ => to.go(e, &search.borrow().hits),
    }
}

/// "{n} more in this note" (NAV-05): the first match on a line after
/// `line`, in the text the pane has now; without one (the note changed),
/// the start of the line after.
fn first_after(hits: &[Hit], line: i32) -> Pos {
    (hits.iter())
        .find(|(l, ..)| *l > line)
        .map_or(Pos::new(line + 1, 0), |(l, r, _)| {
            Pos::new(*l, r.start as i32)
        })
}

/// The note's top, with its title and properties block in view (NAV-05);
/// the cursor goes where a load puts it.
fn go_to_top(e: &LiveEditor) {
    e.place_cursor(e.first_body_pos());
    if let Some(adj) = e.view().vadjustment() {
        adj.set_value(0.0);
    }
}

/// VLT-01: a plain, read-only note has no hidden text, so its own iterator
/// is safe; the column is clamped as `LiveView::iter_at` clamps (§6.1 G3).
fn plain_go(v: &gtk::TextView, to: &Goto) {
    let b = v.buffer();
    let at = match to {
        Goto::Pos(p) | Goto::Front(p) => *p,
        Goto::After(line) => Pos::new(line + 1, 0),
        Goto::Heading(_) | Goto::Top => Pos::new(0, 0),
    };
    let mut it = b
        .iter_at_line(at.line.max(0))
        .unwrap_or_else(|| b.end_iter());
    let line = view::line_str(&it);
    let mut col = at.col.clamp(0, line.len() as i32);
    while !line.is_char_boundary(col as usize) {
        col -= 1;
    }
    it.set_line_index(col);
    b.place_cursor(&it);
    let mark = b.create_mark(None, &it, true);
    v.scroll_to_mark(&mark, 0.0, true, 0.0, 0.3);
    b.delete_mark(&mark);
}

/// Where the note is: its path from the vault's root, the one copy there is.
/// The editor's and the properties block's resolvers share it and read it at
/// every question, so a rename (`set`) reaches them.
struct NotePath {
    root: PathBuf,
    rel: Rc<RefCell<PathBuf>>,
}

impl NotePath {
    fn new(root: PathBuf, rel: &Path) -> Self {
        NotePath {
            root,
            rel: Rc::new(RefCell::new(rel.to_path_buf())),
        }
    }

    /// The path the resolvers share.
    fn shared(&self) -> &Rc<RefCell<PathBuf>> {
        &self.rel
    }

    fn rel(&self) -> PathBuf {
        self.rel.borrow().clone()
    }

    fn full(&self) -> PathBuf {
        self.root.join(&*self.rel.borrow())
    }

    /// Relative wikilinks resolve from the note's folder (LINK-01).
    fn set(&self, rel: &Path) {
        *self.rel.borrow_mut() = rel.to_path_buf();
    }
}

pub struct Pane {
    path: NotePath,
    /// Where to scroll to once the note has loaded (LINK-01, LINK-03).
    heading: Rc<RefCell<Option<Goto>>>,
    /// NAV-05: the search matches shown in the note.
    search: Rc<RefCell<SearchHits>>,
    /// ED-21: the find bar; none for a plain, too-large note (§20).
    find: Option<FindBar>,
    doc: Rc<RefCell<NoteDoc>>,
    body: Body,
    header: NoteHeader,
    /// The note's front matter, in the header (PROP-01).
    properties: PropertiesBlock,
    /// Answers the block's questions about stored types (PROP-03).
    vault: WeakVault,
    banner: adw::Banner,
    /// The changed-on-disk and deleted banner (VLT-08).
    notice: DiskNotice,
    root: gtk::Box,
    loaded: Rc<Cell<bool>>,
    /// Show Markdown Syntax for this window (ED-06), applied at the load.
    raw: Rc<Cell<bool>>,
    /// The file changed or went while the note had edits: they aren't on disk
    /// and the user hasn't chosen (Keep Mine, Reload, Close Note) yet.
    stuck: bool,
    /// The last save was held by a running move: the edits aren't on disk.
    held: bool,
    /// The user chose Discard (FILE-04): the pane still holds the text that
    /// couldn't be saved, but it won't be written. Cleared when the pane is
    /// replaced (it drops) or reloaded from disk.
    discarded: bool,
    /// The text of the last save that wrote the file, until the window has
    /// looked at the auto-title (NOTE-03): the title follows what is on disk,
    /// never a buffer that failed to save.
    retitle: Option<String>,
    hooks: Rc<RefCell<LoadHooks>>,
    /// Where a note made from the autocomplete goes (NOTE-02): the window
    /// knows (it has the sidebar).
    note_folder: NoteFolder,
    /// Where a link followed in a property value goes (ED-10): the window's
    /// handler, once `connect_follow` gives it.
    follow: FollowSlot,
    /// Where a tag clicked in a property value goes (NAV-06): the window's
    /// handler, once `connect_tag` gives it.
    tag: TagSlot,
}

type FollowSlot = Rc<RefCell<Option<Rc<dyn Fn(Follow)>>>>;
type TagSlot = Rc<RefCell<Option<Rc<dyn Fn(String)>>>>;

impl Drop for Pane {
    fn drop(&mut self) {
        self.hooks.borrow_mut().disconnect();
    }
}

/// ED-07, ED-11: the editor asks the vault's index which wikilinks resolve
/// and where images are. Both answers wait for the index: until it is built
/// every link counts as resolved (VLT-07) and images are looked for in the
/// note's folder. The vault is held weakly: it owns the windows, which own
/// the editors.
fn install_resolvers(editor: &LiveEditor, vault: &Vault, from: &Rc<RefCell<PathBuf>>) {
    let (weak, root, note) = (vault.downgrade(), vault.root(), from.clone());
    editor.set_link_resolver(Box::new(move |link| {
        let Some(vault) = weak.upgrade() else {
            return LinkState::Resolved;
        };
        let target = link.target.trim();
        let from = note.borrow().clone();
        // `[[#Heading]]` points into the note itself.
        let known = vault.with_index(|ix| {
            target.is_empty() || ix.catalog().resolve_wiki(&from, target).is_some()
        });
        match known {
            Some(false) => LinkState::Unresolved,
            _ => LinkState::Resolved,
        }
    }));
    let (weak, note) = (vault.downgrade(), from.clone());
    editor.set_image_resolver(Box::new(move |source| {
        let vault = weak.upgrade()?;
        let from = note.borrow().clone();
        let target = vault.with_index(|ix| ix.catalog().resolve_image(&from, source))?;
        Some(match target {
            ImageTarget::File(rel) => Located::File(root.join(rel)),
            ImageTarget::Missing(_) => Located::Missing,
            ImageTarget::Remote(_) => Located::Remote,
        })
    }));
}

/// ED-18: the editor asks where a pasted or dropped attachment goes, at
/// each paste or drop: the vault preference, or `.obsidian/app.json`'s
/// setting, read then so a change made in Obsidian counts. The vault is
/// held weakly (see `install_resolvers`); failures go to the window's toast.
fn install_attach(
    editor: &LiveEditor,
    vault: &Vault,
    from: &Rc<RefCell<PathBuf>>,
    on_toast: &Rc<dyn Fn(String)>,
) {
    let (weak, note) = (vault.downgrade(), from.clone());
    editor.set_attach_target(Box::new(move || {
        let vault = weak.upgrade()?;
        let root = vault.root();
        let note = root.join(&*note.borrow());
        let folder = vault.attachment_folder_for(&note);
        Some(AttachTarget {
            vault: root,
            note,
            folder,
        })
    }));
    let toast = on_toast.clone();
    editor.connect_attach_notice(move |text| toast(text));
}

/// NOTE-02: asks the window where a new note goes. Set after the pane is
/// made; until then (and if the window is gone) the vault root.
type NoteFolder = Rc<RefCell<Option<Box<dyn Fn() -> PathBuf>>>>;

/// ED-16: the autocomplete asks the vault's index for notes, headings and
/// whether a target resolves, and can make a note. Until the index is built
/// the list is a spinner row (VLT-07). The vault is held weakly (see
/// `install_resolvers`). The editor and the property values each get one.
fn completion_source(vault: &Vault, from: &Rc<RefCell<PathBuf>>, folder: &NoteFolder) -> Source {
    let (w1, n1) = (vault.downgrade(), from.clone());
    let (w2, n2) = (vault.downgrade(), from.clone());
    let (w3, n3) = (vault.downgrade(), from.clone());
    let (w4, n4, folder) = (vault.downgrade(), from.clone(), folder.clone());
    Source {
        notes: Box::new(move |query| {
            let vault = w1.upgrade()?;
            let (from, name) = (n1.borrow().clone(), vault.name());
            vault.with_index(|ix| suggest::notes(ix, &from, query, &name))
        }),
        resolves: Box::new(move |target| {
            let Some(vault) = w2.upgrade() else {
                return false;
            };
            let from = n2.borrow().clone();
            vault
                .with_index(|ix| ix.catalog().resolve_wiki(&from, target).is_some())
                .unwrap_or(false)
        }),
        headings: Box::new(move |target| {
            let vault = w3.upgrade()?;
            let from = n3.borrow().clone();
            vault
                .with_index(|ix| {
                    let found = ix.catalog().resolve_wiki(&from, target)?;
                    let info = ix.note(&found.path)?;
                    Some(info.headings.iter().map(|h| h.text.clone()).collect())
                })
                .flatten()
        }),
        create: Box::new(move |target| {
            let vault = w4.upgrade()?;
            let from = n4.borrow().clone();
            // §20: no note is made while a move runs.
            if vault.move_running() {
                vault.say_move_held(&from);
                return None;
            }
            let plan =
                vault.with_index(|ix| follow::plan(ix, &from, &suggest::wiki_link(target)))?;
            let follow::Plan::Create { folder: dir, title } = plan else {
                return None;
            };
            let dir =
                dir.unwrap_or_else(|| folder.borrow().as_ref().map(|f| f()).unwrap_or_default());
            match vault.new_named_note(&dir, &title) {
                Ok(_) => {}
                // The index was behind the disk: the note is there.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    eprintln!("burrow: can't create {title}: {e}");
                    return None;
                }
            }
            Some(target.trim().to_string())
        }),
    }
}

/// §20: the properties block asks the vault's index which wikilinks in
/// values resolve (as the editor's resolver does) and which values to
/// suggest for a list, and hands followed links to the window. The vault is
/// held weakly (see `install_resolvers`).
fn install_property_lookup(
    block: &PropertiesBlock,
    vault: &Vault,
    from: &Rc<RefCell<PathBuf>>,
    follow: &FollowSlot,
    tag: &TagSlot,
    folder: &NoteFolder,
) {
    let (w1, n1) = (vault.downgrade(), from.clone());
    let w2 = vault.downgrade();
    let (w3, w4, w5) = (vault.downgrade(), vault.downgrade(), vault.downgrade());
    let slot = follow.clone();
    let tag_slot = tag.clone();
    block.set_lookup(Lookup {
        resolves: Box::new(move |target| {
            let Some(vault) = w1.upgrade() else {
                return true;
            };
            let from = n1.borrow().clone();
            vault
                .with_index(|ix| ix.catalog().resolve_wiki(&from, target.trim()).is_some())
                .unwrap_or(true)
        }),
        values: Box::new(move |key| {
            let vault = w2.upgrade()?;
            vault.with_index(|ix| match PropType::special(key) {
                Some(PropType::Tags) => ix.tags(),
                _ => ix.property_values(key),
            })
        }),
        follow: Box::new(move |f| {
            let handler = slot.borrow().clone();
            if let Some(h) = handler {
                h(f);
            }
        }),
        tag: Box::new(move |name| {
            let handler = tag_slot.borrow().clone();
            if let Some(h) = handler {
                h(name);
            }
        }),
        names: Box::new(move || {
            let vault = w3.upgrade();
            vault
                .and_then(|v| v.with_index(|ix| ix.property_names()))
                .unwrap_or_default()
        }),
        stored_type: Box::new(move |key| stored_type(&w4, key)),
        set_type: Box::new(move |key, ty| {
            let vault = w5.upgrade().ok_or_else(|| gettext("The vault is closed"))?;
            let before = (vault.set_property_type(key, ty)).map_err(|e| types_error_text(&e))?;
            let weak = vault.downgrade();
            Ok(before.map(|before| -> TypeUndo {
                Box::new(move || {
                    let vault = weak
                        .upgrade()
                        .ok_or_else(|| gettext("The vault is closed"))?;
                    vault
                        .restore_property_type(before)
                        .map_err(|e| types_error_text(&e))
                })
            }))
        }),
        links: completion_source(vault, from, folder),
    });
}

/// What the toast says when a property's type couldn't be stored (§15). A
/// types file that isn't valid JSON is left as it is.
fn types_error_text(e: &TypesError) -> String {
    match e {
        TypesError::Malformed => {
            gettext("The vault’s property types file isn’t valid, so the type wasn’t changed")
        }
        TypesError::Io(_) => gettext("The property type couldn’t be saved"),
    }
}

/// PROP-03: the type stored for a key, while the vault is there.
fn stored_type(vault: &WeakVault, key: &str) -> Option<PropType> {
    vault.upgrade()?.property_type(key)
}

/// PROP-05, §20: put a row's edit into the buffer as one undo step, computed
/// against the text as it is now. An edit that changes nothing is no step at
/// all (FILE-03).
pub(crate) fn apply_property_edit(editor: &LiveEditor, edit: &PropEdit) -> Result<(), Refusal> {
    // A property edit leaves front matter being typed in: the block is told
    // what the note says, whether or not the edit goes in (§20).
    editor.close_front_matter();
    let text = editor.text();
    let Some(splice) = properties::splice_for(&text, edit)? else {
        return Ok(());
    };
    if editor.apply_edits(&text, &[(splice.range, splice.text)]) {
        Ok(())
    } else {
        Err(Refusal::Stale)
    }
}

/// The pane's start, for the developer trace (`BURROW_TRACE_OPEN=1`).
fn trace_open() -> bool {
    crate::hooks::trace(crate::hooks::Trace::Open)
}

/// The hash of the file as it is now: `None` if it is gone, an error for any
/// other failure to read it.
fn disk_hash(path: &Path) -> io::Result<Option<ContentHash>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(content_hash(&bytes))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Pane {
    /// Read the note and build its pane, without loading the text yet (G17).
    /// `Err` if the file can't be read; the caller keeps what it had.
    /// `on_edit` runs after every edit the user makes (the autosave timer);
    /// `on_title` gets what the title field asks for (NOTE-01); `on_notice`
    /// gets the disk banner's buttons (VLT-08); `on_toast` shows a message
    /// about a property edit.
    pub fn open(
        vault: &Vault,
        rel: &Path,
        raw: bool,
        on_edit: impl Fn() + 'static,
        on_title: impl Fn(TitleEvent) + 'static,
        on_notice: impl Fn(NoticeAction) + 'static,
        on_toast: impl Fn(String) + 'static,
    ) -> io::Result<Pane> {
        let t0 = Instant::now();
        let path = NotePath::new(vault.root(), rel);
        let opened = open_note(&path.full())?;
        let doc = Rc::new(RefCell::new(NoteDoc::new(path.full(), &opened)));
        let loaded = Rc::new(Cell::new(false));
        let raw = Rc::new(Cell::new(raw));
        let note_folder = NoteFolder::default();
        let follow = FollowSlot::default();
        let tag = TagSlot::default();
        let search = Rc::new(RefCell::new(SearchHits::default()));
        let mut find = None;

        // The text area. A fresh editor, empty until the first paint.
        let (body, view): (Body, gtk::TextView) = match opened.read_only {
            Some(ReadOnly::TooLarge) => {
                let view = gtk::TextView::builder()
                    .editable(false)
                    .cursor_visible(false)
                    .monospace(true)
                    .wrap_mode(gtk::WrapMode::WordChar)
                    .left_margin(24)
                    .right_margin(24)
                    .build();
                (Body::Plain(view.clone()), view)
            }
            read_only => {
                let editor =
                    LiveEditor::new(path.full().parent().map(PathBuf::from).unwrap_or_default());
                install_resolvers(&editor, vault, path.shared());
                editor.set_completion(completion_source(vault, path.shared(), &note_folder));
                // ED-22, §12: the app's settings (borrowed, then released).
                let settings = vault.app_settings();
                editor.enable_spell_check(&settings);
                editor.follow_preferences(&settings);
                let view: gtk::TextView = editor.view().clone().upcast();
                if read_only.is_some() {
                    view.set_editable(false);
                }
                let (d, l) = (doc.clone(), loaded.clone());
                editor.buffer().connect_changed(move |_| {
                    // The load's own `set_text` is not an edit.
                    if l.get() {
                        d.borrow_mut().edited();
                        on_edit();
                    }
                });
                (Body::Live(editor), view)
            }
        };
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&view)
            .build();
        let header = NoteHeader::new(&scroller, &view);
        header.set_title(&of_path(rel), vault.is_auto_titled(rel));
        header.connect_title(on_title);
        let properties = PropertiesBlock::new();
        header.append_row(properties.widget());
        properties.set_hidden_for_raw(raw.get());
        if let Body::Live(editor) = &body {
            // Shown now, not at the load: the block is in the first frame,
            // so the body's top margin never jumps (ED-24, §6.1 G17).
            let weak = vault.downgrade();
            properties.show(&frontmatter::parse(&opened.text), &|key| {
                stored_type(&weak, key)
            });
            let (block, margin) = (properties.clone(), header.clone());
            let w = weak.clone();
            editor.connect_front_matter(move |parsed| {
                block.show(parsed, &|key| stored_type(&w, key));
                margin.sync_top_margin_for(parsed);
            });
            let on_toast: Rc<dyn Fn(String)> = Rc::new(on_toast);
            install_attach(editor, vault, path.shared(), &on_toast);
            install_property_lookup(
                &properties,
                vault,
                path.shared(),
                &follow,
                &tag,
                &note_folder,
            );
            properties.set_title_widget(header.title());
            // Weak: the header holds this handler, and the block lives in it.
            let block = properties.downgrade();
            header.connect_active(move |on| {
                if let Some(b) = block.upgrade() {
                    b.set_header_active(on);
                }
            });
            properties.set_editable(opened.read_only.is_none());
            // ED-21: find works in a read-only note that shows live, not in
            // a plain one (§20).
            find = Some(FindBar::new(editor, &properties));
            SearchHits::clear_on_change(&search, editor.buffer(), &properties, &loaded);
            let toast = on_toast.clone();
            properties.connect_notice(move |text| toast(text));
            // Weak: the editor's handler above holds the block.
            let (ed, block, l) = (editor.downgrade(), properties.downgrade(), loaded.clone());
            properties.connect_edit(move |edit| {
                let Some(ed) = ed.upgrade().filter(|_| l.get()) else {
                    // Not loaded yet, or gone: an edit is never dropped silently.
                    on_toast(properties::refusal_text(&Refusal::Stale, &edit));
                    return false;
                };
                if let Err(refusal) = apply_property_edit(&ed, &edit) {
                    on_toast(properties::refusal_text(&refusal, &edit));
                    if let (Refusal::Core(EditError::BadInput), PropEdit::Set { index, .. }) =
                        (refusal, &edit)
                        && let Some(block) = block.upgrade()
                    {
                        block.mark_refused(*index);
                    }
                    return false;
                }
                true
            });
        }
        #[cfg(feature = "dev")]
        if probe::requested().is_some() {
            // The leak probe (BURROW_LEAK_PROBE): weak handles on what must die.
            let p = properties.downgrade();
            let (b, v, s, h) = (
                view.buffer().downgrade(),
                view.downgrade(),
                scroller.downgrade(),
                header.widget().downgrade(),
            );
            let mut items: Vec<probe::Tracked> = vec![
                ("buffer", Box::new(move || b.upgrade().is_some())),
                ("view", Box::new(move || v.upgrade().is_some())),
                ("scroller", Box::new(move || s.upgrade().is_some())),
                ("header", Box::new(move || h.upgrade().is_some())),
                ("properties", Box::new(move || p.upgrade().is_some())),
            ];
            if let Body::Live(e) = &body {
                let w = e.downgrade();
                items.push(("editor", Box::new(move || w.upgrade().is_some())));
            }
            if let Some(f) = &find {
                let w = f.widget().downgrade();
                items.push(("find bar", Box::new(move || w.upgrade().is_some())));
            }
            probe::track(items);
        }

        let banner = adw::Banner::builder().revealed(false).build();
        show_read_only(&banner, opened.read_only);
        let notice = DiskNotice::new(on_notice);
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .build();
        root.append(&banner);
        root.append(notice.widget());
        // ED-21: above the title and the text, as in GNOME Text Editor.
        if let Some(f) = &find {
            root.append(f.widget());
        }
        root.append(header.widget());

        let pane = Pane {
            path,
            heading: Rc::default(),
            search,
            find,
            doc,
            body,
            header,
            properties,
            vault: vault.downgrade(),
            banner,
            notice,
            root,
            loaded,
            raw,
            stuck: false,
            held: false,
            discarded: false,
            retitle: None,
            hooks: Rc::new(RefCell::new(LoadHooks::default())),
            note_folder,
            follow,
            tag,
        };
        pane.defer_load(opened, t0);
        Ok(pane)
    }

    /// G17: load once the empty view has been laid out and painted. The pane
    /// isn't in a window yet, so this waits for it to be mapped, then for the
    /// frame clock's next paint.
    fn defer_load(&self, opened: Opened, t0: Instant) {
        let job = Rc::new(RefCell::new(Some(LoadJob {
            text: opened.text,
            ending: opened.ending,
            body: match &self.body {
                Body::Live(e) => WeakBody::Live(e.downgrade()),
                Body::Plain(v) => WeakBody::Plain(v.downgrade()),
            },
            loaded: self.loaded.clone(),
            raw: self.raw.clone(),
            heading: self.heading.clone(),
            search: self.search.clone(),
            block: self.properties.downgrade(),
            rel: self.path.shared().clone(),
            header: self.header.widget().downgrade(),
            t0,
        })));
        let hooks = self.hooks.clone();
        let arm = {
            let hooks = hooks.clone();
            move |w: &gtk::Widget| {
                let Some(clock) = w.frame_clock() else { return };
                let (job, hooks2) = (job.clone(), hooks.clone());
                let id = clock.connect_after_paint(move |c| {
                    // Once: the first frame with the empty pane in it.
                    hooks2.borrow_mut().disconnect();
                    if let Some(job) = job.borrow_mut().take() {
                        job.run(c);
                    }
                });
                hooks.borrow_mut().clock = Some((clock.downgrade(), id));
            }
        };
        if self.root.is_mapped() {
            arm(self.root.upcast_ref());
        } else {
            let hooks2 = hooks.clone();
            let id = self.root.connect_map(move |w| {
                if let Some((mw, id)) = hooks2.borrow_mut().map.take()
                    && let Some(mw) = mw.upgrade()
                {
                    mw.disconnect(id);
                }
                arm(w.upcast_ref());
            });
            hooks.borrow_mut().map = Some((self.root.upcast_ref::<gtk::Widget>().downgrade(), id));
        }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.root.upcast_ref()
    }

    pub fn rel(&self) -> PathBuf {
        self.path.rel()
    }

    /// ED-10: `f` runs when the user follows a link in the note, in its
    /// text or in a property value (§20).
    pub fn connect_follow(&self, f: impl Fn(Follow) + 'static) {
        let f: Rc<dyn Fn(Follow)> = Rc::new(f);
        *self.follow.borrow_mut() = Some(f.clone());
        if let Body::Live(e) = &self.body {
            e.connect_follow(move |link| f(link));
        }
    }

    /// NAV-06: `f` runs with a tag's name when the user clicks a tag in the
    /// note's text or a tag chip, or presses Alt+Enter in a tag (ED-10,
    /// §20).
    pub fn connect_tag(&self, f: impl Fn(String) + 'static) {
        let f: Rc<dyn Fn(String)> = Rc::new(f);
        *self.tag.borrow_mut() = Some(f.clone());
        if let Body::Live(e) = &self.body {
            e.connect_tag(move |name| f(name));
        }
    }

    /// NOTE-02: `f` says where a note made from the autocomplete goes.
    pub fn set_note_folder(&self, f: impl Fn() -> PathBuf + 'static) {
        *self.note_folder.borrow_mut() = Some(Box::new(f));
    }

    /// WIN-04: the window is below 500 sp: the properties block folds to
    /// its summary row (PROP-01, G1).
    /// `focus` is where the focus was as the window crossed 500 sp: a value
    /// being edited keeps the block open.
    pub fn set_compact(&self, compact: bool, focus: Option<&gtk::Widget>) {
        self.properties.set_compact(compact, focus);
    }

    /// LINK-05, VLT-07: what links resolve against changed, or the index
    /// became ready: restyle the wikilinks and re-find the images.
    pub fn links_changed(&self) {
        if let Body::Live(e) = &self.body {
            e.links_changed();
        }
        self.properties.links_changed();
    }

    /// LINK-01, LINK-03: scroll to a heading or a position, now, or once the
    /// note has loaded.
    pub fn go_to(&self, to: Goto) {
        match &self.body {
            Body::Live(e) if self.loaded.get() => go_by_search(e, &self.search, &to),
            Body::Plain(v) if self.loaded.get() => plain_go(v, &to),
            _ => *self.heading.borrow_mut() = Some(to),
        }
    }

    /// How many search matches the note holds (the leak probe).
    #[cfg(feature = "dev")]
    pub fn search_hit_count(&self) -> usize {
        self.search.borrow().hits.len()
    }

    /// NAV-05: show this search's matches in the note (and its rows in the
    /// properties block, §20) until the text changes, or none. Applied now,
    /// or once the note has loaded. A plain, too-large note shows none.
    pub fn set_search(&self, query: Option<&Query>) {
        let mut hits = self.search.borrow_mut();
        hits.query = query.cloned();
        if self.find_open() {
            // ED-21: the find bar's matches show while it is open.
            hits.hits.clear();
            return;
        }
        match &self.body {
            Body::Live(e) if self.loaded.get() => hits.apply(e, &self.properties),
            _ => hits.hits.clear(),
        }
    }

    /// ED-21: whether find in note works here: not in a note opened
    /// read-only as plain text (§20).
    pub fn can_find(&self) -> bool {
        self.find.is_some()
    }

    fn find_open(&self) -> bool {
        self.find.as_ref().is_some_and(FindBar::is_open)
    }

    /// ED-21: Ctrl+F: open the find bar (its matches replace the search's
    /// in this note), or focus it again. Once the note has loaded.
    pub fn find(&self) {
        let (Some(f), Body::Live(e)) = (&self.find, &self.body) else {
            return;
        };
        if !self.loaded.get() {
            return;
        }
        if !f.is_open() {
            self.search.borrow_mut().give_way(e, &self.properties);
        }
        f.open();
    }

    /// Open the find bar with `text` in it (the leak probe).
    pub fn find_for(&self, text: &str) {
        self.find();
        if let Some(f) = self.find.as_ref().filter(|f| f.is_open()) {
            f.entry().set_text(text);
        }
    }

    /// ED-21: Ctrl+G and Ctrl+Shift+G: the next or previous match, while
    /// the find bar is open.
    pub fn find_step(&self, forward: bool) {
        if let Some(f) = &self.find {
            f.step(forward);
        }
    }

    /// PROP-03: the vault's stored property types changed.
    pub fn property_types_changed(&self) {
        // A value still being typed in a row whose type changed goes in
        // first: that row is built again, and would drop it.
        let vault = self.vault.clone();
        if !self.discarded {
            self.properties
                .commit_retyped(&|key| stored_type(&vault, key));
        }
        self.properties.refresh(&|key| stored_type(&vault, key));
        self.header.sync_top_margin();
    }

    /// The note's name: its file name without `.md`.
    pub fn name(&self) -> String {
        of_path(&self.path.rel.borrow())
    }

    pub fn header(&self) -> &NoteHeader {
        &self.header
    }

    pub fn grab_focus(&self) {
        match &self.body {
            Body::Live(e) => {
                e.view().grab_focus();
            }
            Body::Plain(v) => {
                v.grab_focus();
            }
        }
    }

    /// ED-13: whether Insert… works here: the live editor, on a note it
    /// can edit.
    pub fn can_insert(&self) -> bool {
        matches!(&self.body, Body::Live(e) if e.view().is_editable())
    }

    /// ED-13: `f` hears whether Insert… works here whenever the note
    /// becomes, or stops being, one Burrow edits (a reload, VLT-08).
    pub fn connect_can_insert(&self, f: impl Fn(bool) + 'static) {
        if let Body::Live(e) = &self.body {
            e.view()
                .connect_editable_notify(move |v| f(v.is_editable()));
        }
    }

    /// ED-13: Insert… in the main menu: the insert menu at the cursor, the
    /// editor focused. Once the note has loaded.
    pub fn open_insert_menu(&self) {
        if let Body::Live(e) = &self.body
            && self.loaded.get()
        {
            e.open_insert_menu();
        }
    }

    /// The note was renamed or moved, here or outside Burrow.
    pub fn set_rel(&mut self, vault: &Vault, rel: &Path) {
        self.path.set(rel);
        let full = self.path.full();
        if let Body::Live(e) = &self.body {
            // Images found without the index are looked for next to the note.
            e.set_base_dir(full.parent().map(PathBuf::from).unwrap_or_default());
            e.links_changed();
        }
        self.doc.borrow_mut().set_path(full);
        self.header
            .set_title(&of_path(rel), vault.is_auto_titled(rel));
    }

    /// The buffer's text, once it has loaded (a plain, too-large note has
    /// none).
    pub fn text(&self) -> Option<String> {
        match &self.body {
            Body::Live(e) if self.loaded.get() => Some(e.text()),
            _ => None,
        }
    }

    /// NOTE-05: rewritten links go into the buffer as one undo step; the
    /// autosave writes them. `expected` is the text the edits (byte ranges)
    /// were computed from. False, with nothing changed, if the buffer
    /// differs or the pane has no live editor.
    pub fn apply_link_edits(
        &self,
        expected: &str,
        edits: &[(std::ops::Range<usize>, String)],
    ) -> bool {
        match &self.body {
            Body::Live(e) if self.loaded.get() => e.apply_edits(expected, edits),
            _ => false,
        }
    }

    /// What a save wrote since this was last asked (NOTE-03).
    pub fn take_retitle(&mut self) -> Option<String> {
        self.retitle.take()
    }

    /// NOTE-03: the buffer holds nothing (whitespace, no front matter), the
    /// pane loaded it, and the user hasn't given its text up.
    pub fn is_blank(&self) -> bool {
        !self.discarded && self.text().is_some_and(|t| is_empty_note(&t))
    }

    /// ED-06 for this window.
    pub fn set_raw(&self, raw: bool) {
        self.raw.set(raw);
        self.properties.set_hidden_for_raw(raw);
        if self.loaded.get()
            && let Body::Live(e) = &self.body
        {
            e.set_raw(raw);
            // NAV-05, ED-21: front-matter matches move between the text
            // and the block's rows.
            match &self.find {
                Some(f) if f.is_open() => f.refresh(),
                _ => self.search.borrow().show(e, &self.properties),
            }
        }
        self.header.sync_top_margin_after_raw_switch();
    }

    /// Whether leaving needs the user to decide: a write failed (FILE-04), or
    /// the note can't be written because the file changed or went while it
    /// had edits (VLT-08): those edits aren't on disk, so leaving would lose
    /// them. A deleted note nobody edited needs no decision.
    pub fn needs_decision(&self) -> bool {
        let d = self.doc.borrow();
        !self.discarded && d.is_dirty() && (d.save_failed() || self.stuck || self.held)
    }

    /// The edits are stuck behind a disk banner (a changed or deleted file):
    /// saving again won't help until the user picks Keep Mine, Reload or
    /// Close Note.
    pub fn is_stuck(&self) -> bool {
        self.stuck && !self.discarded && self.doc.borrow().is_dirty()
    }

    /// The user gave up the unsaved changes (FILE-04 Discard). The pane isn't
    /// made clean, because it may stay on show (the open that follows can
    /// fail): it just won't write. Whoever keeps the pane calls
    /// `reload_from_disk`.
    pub fn discard(&mut self) {
        self.discarded = true;
    }

    pub fn is_discarded(&self) -> bool {
        self.discarded
    }

    /// Replace the text with what is on disk, for a pane that stays on show
    /// after a Discard. If the file can't be read the discard is withdrawn,
    /// so the unsaved changes are asked about again.
    pub fn reload_from_disk(&mut self) {
        match open_note(&self.path.full()) {
            Ok(opened) => {
                self.reload(opened);
                self.notice.hide();
            }
            Err(e) => {
                eprintln!("burrow: can't reload {}: {e}", self.path.full().display());
                self.discarded = false;
            }
        }
    }

    /// Put `opened` (the file, re-read) in the editor, as a fresh load. It
    /// isn't an edit: the document takes the new hash and ending and is
    /// clean. Loading is verbatim (`load` clears the line ending, set again
    /// after).
    pub fn reload(&mut self, opened: Opened) {
        self.reload_with(opened, Reload::Fresh);
    }

    fn reload_with(&mut self, opened: Opened, how: Reload) {
        self.loaded.set(false);
        // NAV-05: a reload clears the search's matches, like an edit.
        *self.search.borrow_mut() = SearchHits::default();
        self.properties.set_matches(&[]);
        match &self.body {
            Body::Live(e) => {
                match how {
                    Reload::Fresh => e.load(&opened.text),
                    Reload::Keeping => e.reload_keeping_position(&opened.text),
                    Reload::Undoable => e.replace_text(&opened.text),
                }
                e.set_newline(opened.ending.newline());
                if self.raw.get() && how == Reload::Fresh {
                    e.set_raw(true);
                }
                // The file may have become, or stopped being, one Burrow
                // won't edit.
                e.view().set_editable(opened.read_only.is_none());
                self.properties.set_editable(opened.read_only.is_none());
            }
            Body::Plain(v) => v.buffer().set_text(&opened.text),
        }
        show_read_only(&self.banner, opened.read_only);
        self.doc.borrow_mut().reloaded(&opened);
        self.stuck = false;
        self.discarded = false;
        self.loaded.set(true);
    }

    /// VLT-08: the vault says the file changed (and isn't what Burrow wrote).
    /// Judged against the file as it is now.
    pub fn disk_changed(&mut self) -> DiskOutcome {
        if !self.loaded.get() {
            // The first paint hasn't loaded the note yet (G17): what it will
            // load is stale. The caller asks again shortly.
            return DiskOutcome::NotReady;
        }
        let opened = match open_note(&self.path.full()) {
            Ok(o) => o,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.disk_deleted();
                return DiskOutcome::Gone;
            }
            Err(e) => {
                eprintln!("burrow: can't read {}: {e}", self.path.full().display());
                return DiskOutcome::Failed;
            }
        };
        // A discarded pane holds text the user gave up: it has no edits.
        let mut step = if self.discarded {
            DiskStep::Reload
        } else {
            self.doc.borrow().on_disk(Some(opened.hash))
        };
        // A value still being typed is an unsaved edit: it goes into the
        // buffer, and the conflict banner decides (FILE-02), rather than a
        // reload taking the field's row away.
        if matches!(step, DiskStep::Reload) && !self.discarded {
            self.properties.commit_pending();
            step = self.doc.borrow().on_disk(Some(opened.hash));
        }
        match step {
            DiskStep::Ignore => {
                // The file is what this pane last saved or read: a change
                // that was put back, or the file reappeared as it was.
                if self.notice.kind().is_some() {
                    self.notice.hide();
                    self.stuck = false;
                }
                DiskOutcome::Ignored
            }
            DiskStep::Reload => {
                self.reload_with(opened, Reload::Keeping);
                self.notice.hide();
                DiskOutcome::Reloaded
            }
            DiskStep::Conflict => {
                self.stuck = true;
                self.notice.show_changed();
                DiskOutcome::Conflict
            }
            DiskStep::Deleted => {
                self.disk_deleted();
                DiskOutcome::Gone
            }
        }
    }

    /// The file is gone (VLT-08): the deleted banner. Whatever edits there
    /// are can't be saved until the user chooses.
    pub fn disk_deleted(&mut self) {
        self.stuck = true;
        self.notice.show_deleted(self.can_write());
    }

    /// Reload on the conflict banner: the disk's text replaces the buffer as
    /// one undo step, and the note is clean against the disk (Ctrl+Z brings
    /// the replaced text back, as a new edit). False if the file couldn't be
    /// read (gone: the deleted banner replaces this one).
    pub fn reload_undoable(&mut self) -> bool {
        // A value still being typed goes into the step Ctrl+Z brings back.
        self.properties.commit_pending();
        match open_note(&self.path.full()) {
            Ok(opened) => {
                self.reload_with(opened, Reload::Undoable);
                self.notice.hide();
                true
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.disk_deleted();
                false
            }
            Err(e) => {
                eprintln!("burrow: can't reload {}: {e}", self.path.full().display());
                false
            }
        }
    }

    /// Whether Burrow may write this note: the live editor, not read-only.
    pub(crate) fn can_write(&self) -> bool {
        matches!(self.body, Body::Live(_)) && self.doc.borrow().read_only().is_none()
    }

    pub fn notice_kind(&self) -> Option<NoticeKind> {
        self.notice.kind()
    }

    /// FILE-02: save if the note changed. Checks the file against the last
    /// version this pane read or wrote immediately before writing, and never
    /// writes an unchanged note (FILE-03). A property value still being
    /// typed is committed first (§20): this is the save before a note is
    /// left, a window closes or the app quits.
    pub fn save(&mut self, vault: &Vault) -> SaveOutcome {
        if !self.discarded {
            self.properties.commit_pending();
        }
        self.autosave(vault)
    }

    /// FILE-02's timer: saves the buffer. A property value being typed stays
    /// in its field, because only Enter or leaving the field commits it (§20).
    pub fn autosave(&mut self, vault: &Vault) -> SaveOutcome {
        if self.discarded {
            return SaveOutcome::Clean;
        }
        // A move is renaming this note's file: a write to the old path would
        // recreate the note or raise the deleted banner. Held, and counted as
        // unsaved; the vault re-arms the autosave when the move is done.
        // Every other pane saves normally.
        if let Some(held) = self.hold(vault) {
            return held;
        }
        let Some(text) = self.text_to_save() else {
            return SaveOutcome::Clean;
        };
        let disk = match disk_hash(&self.path.full()) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("burrow: can't read {}: {e}", self.path.full().display());
                self.doc.borrow_mut().write_failed();
                return SaveOutcome::Failed;
            }
        };
        let step = self.doc.borrow().prepare_save(&text, disk);
        match step {
            SaveStep::Clean | SaveStep::ReadOnly => {
                // An edit that was undone: nothing is unsaved.
                self.doc.borrow_mut().mark_clean();
                self.stuck = false;
                // A banner for edits that are no longer there (all undone):
                // Keep Mine would put the old text over the outside change.
                // Judge the file again, now that nothing is unsaved: it
                // reloads, or the banner goes.
                if self.notice.kind().is_some() {
                    self.disk_changed();
                }
                SaveOutcome::Clean
            }
            SaveStep::Write { text, hash } => self.write(vault, &text, hash),
            SaveStep::Conflict => {
                self.stuck = true;
                self.notice.show_changed();
                SaveOutcome::Conflict
            }
            SaveStep::Deleted => {
                self.disk_deleted();
                SaveOutcome::Deleted
            }
        }
    }

    /// Keep Mine (E1) and re-creating a deleted note: write the buffer
    /// without the disk checks, even if the note has no edits (a deleted
    /// note comes back as it is). Never for a note Burrow can't write.
    pub fn save_forced(&mut self, vault: &Vault) -> SaveOutcome {
        if !self.loaded.get() {
            return SaveOutcome::Clean;
        }
        self.properties.commit_pending();
        if let Some(held) = self.hold(vault) {
            return held;
        }
        let Body::Live(e) = &self.body else {
            return SaveOutcome::Clean;
        };
        let text = e.text();
        let step = self.doc.borrow().prepare_forced_save(&text);
        match step {
            SaveStep::Write { text, hash } => {
                let out = self.write(vault, &text, hash);
                if out == SaveOutcome::Saved {
                    self.notice.hide();
                }
                out
            }
            _ => SaveOutcome::Clean,
        }
    }

    /// `Some(Held)` if a running move keeps this pane from saving and it has
    /// edits; `Some(Clean)` if it has none; `None` to go ahead. Sets and
    /// clears `held`.
    fn hold(&mut self, vault: &Vault) -> Option<SaveOutcome> {
        self.held = false;
        if !vault.save_held(&self.path.rel.borrow()) {
            return None;
        }
        if self.doc.borrow().is_dirty() {
            self.held = true;
            Some(SaveOutcome::Held)
        } else {
            Some(SaveOutcome::Clean)
        }
    }

    /// The last save was held by a move: the edits aren't on disk.
    pub fn is_held(&self) -> bool {
        self.held && self.doc.borrow().is_dirty()
    }

    /// The hash of the bytes this pane last read or wrote: what the file
    /// holds as far as the pane knows.
    pub fn saved_hash(&self) -> ContentHash {
        self.doc.borrow().saved_hash()
    }

    /// The buffer's text if there is something that may need saving.
    fn text_to_save(&self) -> Option<String> {
        if !self.loaded.get() || !self.doc.borrow().is_dirty() {
            return None;
        }
        match &self.body {
            Body::Live(e) => Some(e.text()),
            Body::Plain(_) => None,
        }
    }

    fn write(&mut self, vault: &Vault, text: &str, hash: ContentHash) -> SaveOutcome {
        match write_note(&self.path.full(), text) {
            Ok(()) => {
                self.doc.borrow_mut().wrote(hash);
                // Before the watcher can see the write (VLT-08).
                vault.note_written(&self.path.rel.borrow(), hash);
                // The index follows the saved text (VLT-08, LINK-05, NOTE-03).
                vault.note_saved(&self.path.rel.borrow(), text);
                self.stuck = false;
                self.retitle = Some(text.to_string());
                SaveOutcome::Saved
            }
            Err(e) => {
                eprintln!("burrow: can't save {}: {e}", self.path.full().display());
                self.doc.borrow_mut().write_failed();
                SaveOutcome::Failed
            }
        }
    }
}

enum WeakBody {
    Live(crate::editor::WeakEditor),
    Plain(glib::WeakRef<gtk::TextView>),
}

/// What the first paint does: load the text.
struct LoadJob {
    text: String,
    ending: LineEnding,
    body: WeakBody,
    loaded: Rc<Cell<bool>>,
    raw: Rc<Cell<bool>>,
    heading: Rc<RefCell<Option<Goto>>>,
    search: Rc<RefCell<SearchHits>>,
    block: properties::WeakBlock,
    rel: Rc<RefCell<PathBuf>>,
    /// The header's overlay, for the trace's clearance check.
    header: glib::WeakRef<gtk::Overlay>,
    t0: Instant,
}

/// The empty pane's frame: the text isn't loaded, and the header's room is
/// reserved from this frame's allocation.
const FIRST_FRAME: &str = "first frame";

/// The trace's check that the body starts below the note header: how far
/// below it the first line is, at `when` (ED-24, §6.1 G17).
fn trace_clearance(rel: &Path, when: &str, header: &glib::WeakRef<gtk::Overlay>) {
    let Some(o) = header.upgrade() else { return };
    match NoteHeader::text_clearance(&o) {
        Some(px) => eprintln!(
            "burrow: open {}: {when}: text {px} px below the header ({})",
            rel.display(),
            if px >= 0 {
                "clear"
            } else if when == FIRST_FRAME {
                "empty body, nothing drawn"
            } else {
                "OVERLAP"
            }
        ),
        None => eprintln!(
            "burrow: open {}: {when}: header not laid out",
            rel.display()
        ),
    }
}

impl LoadJob {
    fn run(self, clock: &gdk::FrameClock) {
        let t_load = Instant::now();
        if trace_open() {
            trace_clearance(&self.rel.borrow(), FIRST_FRAME, &self.header);
        }
        match &self.body {
            WeakBody::Live(e) => {
                let Some(e) = e.upgrade() else { return };
                e.load(&self.text);
                // After the load, which must keep the file's text exactly
                // (FILE-01).
                e.set_newline(self.ending.newline());
                if self.raw.get() {
                    e.set_raw(true);
                }
                // NAV-05: the search's matches, in the text as loaded.
                if let Some(block) = self.block.upgrade() {
                    self.search.borrow_mut().apply(&e, &block);
                }
                // LINK-01: a followed `#Heading` link scrolls to it once the
                // text is in.
                // The note header sets the top margin from an idle after the
                // load (§6.1 G17), which drops a scroll requested before it,
                // so the scroll waits for the next frame.
                if let Some(to) = self.heading.take() {
                    let weak = e.downgrade();
                    let hits = Rc::downgrade(&self.search);
                    let id = Rc::new(Cell::new(None::<glib::SignalHandlerId>));
                    let id2 = id.clone();
                    let handler = clock.connect_after_paint(move |c| {
                        if let Some(h) = id2.take() {
                            c.disconnect(h);
                        }
                        if let (Some(e), Some(hits)) = (weak.upgrade(), hits.upgrade()) {
                            go_by_search(&e, &hits, &to);
                        }
                    });
                    id.set(Some(handler));
                }
            }
            WeakBody::Plain(v) => {
                let Some(v) = v.upgrade() else { return };
                v.buffer().set_text(&self.text);
                // NAV-05: a search result opens at its line (there are no
                // highlights: no live editor), once the text is laid out.
                if let Some(to) = self.heading.take() {
                    let weak = v.downgrade();
                    let id = Rc::new(Cell::new(None::<glib::SignalHandlerId>));
                    let id2 = id.clone();
                    let handler = clock.connect_after_paint(move |c| {
                        if let Some(h) = id2.take() {
                            c.disconnect(h);
                        }
                        if let Some(v) = weak.upgrade() {
                            plain_go(&v, &to);
                        }
                    });
                    id.set(Some(handler));
                }
            }
        }
        self.loaded.set(true);
        if trace_open() {
            // PERF-03: the text is on screen at the next frame's paint.
            let (t0, rel, header) = (self.t0, self.rel.borrow().clone(), self.header);
            let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
            let id = Rc::new(Cell::new(None::<glib::SignalHandlerId>));
            let id2 = id.clone();
            let h = clock.connect_after_paint(move |c| {
                if let Some(h) = id2.take() {
                    c.disconnect(h);
                }
                eprintln!(
                    "burrow: open {}: load {load_ms:.1} ms, content frame {:.1} ms after the pane was built",
                    rel.display(),
                    t0.elapsed().as_secs_f64() * 1000.0
                );
                trace_clearance(&rel, "content frame", &header);
                // Again once GTK has measured the lines (seconds on a huge note).
                let (rel, header) = (rel.clone(), header.clone());
                glib::timeout_add_local_once(std::time::Duration::from_secs(8), move || {
                    trace_clearance(&rel, "settled", &header);
                });
            });
            id.set(Some(h));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::vault::test_support::built_vault_of;

    #[test]
    fn disk_hash_tells_changed_from_gone() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("n.md");
        assert_eq!(disk_hash(&f).unwrap(), None);
        std::fs::write(&f, "a").unwrap();
        let a = disk_hash(&f).unwrap();
        assert_eq!(a, Some(content_hash(b"a")));
        std::fs::write(&f, "b").unwrap();
        assert_ne!(disk_hash(&f).unwrap(), a);
        // A folder where a file should be is an error, not "gone".
        assert!(disk_hash(dir.path()).is_err());
    }

    #[test]
    fn more_in_this_note_opens_at_the_next_matching_line() {
        let hits: Vec<Hit> = vec![
            (2, 0..3, None),
            (9, 4..7, None),
            (9, 9..12, None),
            (14, 1..4, None),
        ];
        assert_eq!(first_after(&hits, 2), Pos::new(9, 4));
        assert_eq!(first_after(&hits, 9), Pos::new(14, 1));
        // None after it (the note changed): the next line.
        assert_eq!(first_after(&hits, 14), Pos::new(15, 0));
    }

    #[test]
    fn a_renamed_note_resolves_its_links_from_the_new_folder() {
        let (dir, vault) = built_vault_of(&[
            ("a/n.md", ""),
            ("a/near-a.md", ""),
            ("b/m.md", ""),
            ("b/near-b.md", ""),
        ]);
        let at = NotePath::new(vault.root(), Path::new("a/n.md"));
        // Made before the rename, as the editor's are.
        let source = completion_source(&vault, at.shared(), &NoteFolder::default());
        assert!((source.resolves)("./near-a"));
        assert!(!(source.resolves)("./near-b"));
        at.set(Path::new("b/m.md"));
        assert!((source.resolves)("./near-b"));
        assert!(!(source.resolves)("./near-a"));
        assert_eq!(at.rel(), Path::new("b/m.md"));
        assert_eq!(at.full(), dir.path().join("b/m.md"));
    }
}
