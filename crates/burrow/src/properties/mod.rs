//! The properties block in the note header (PROP-01, ED-24, boards A1, A2):
//! a note's front matter as rows, or a warning when it isn't valid (PROP-06).

mod chips;
mod date;
mod dates;
pub mod display;
mod editors;
mod links;
mod rename;
mod row;
mod suggest;

use crate::app::context_menu::{menu_anchor, popup_menu};
use crate::editor::links::Follow;
use crate::i18n::gettext;
use burrow_core::frontmatter::edit::{self, EditError, NewValue, Splice};
use burrow_core::frontmatter::{Parsed, PropType, parse};
use burrow_core::markdown::{LinkKind, LinkRef, Pos, Range};
use display::ValueLink;
use editors::{Commit, Editor};
use relm4::adw;
use relm4::gtk::{self, gio, glib, graphene, prelude::*};
use row::PropertyRow;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// What a row asks for. The block turns it into a splice against the note's
/// *current* text.
#[derive(Clone, Debug, PartialEq)]
pub enum PropEdit {
    Set {
        index: usize,
        key: String,
        value: NewValue,
    },
    /// A list row's new items. `base` is the list the row showed when the
    /// user acted: if the note's list is different now, the edit is stale
    /// and refused rather than undoing the other change.
    SetList {
        index: usize,
        key: String,
        /// The row's type, which says how a scalar reads as a list.
        ty: PropType,
        base: Vec<String>,
        items: Vec<String>,
    },
    Rename {
        index: usize,
        key: String,
        new_key: String,
    },
    Remove {
        index: usize,
        key: String,
    },
}

impl PropEdit {
    fn target(&self) -> (usize, &str) {
        match self {
            PropEdit::Set { index, key, .. }
            | PropEdit::SetList { index, key, .. }
            | PropEdit::Rename { index, key, .. }
            | PropEdit::Remove { index, key } => (*index, key),
        }
    }
}

/// Why an edit didn't go in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The note no longer has this property at this place.
    Stale,
    Core(EditError),
}

/// The splice for `edit` against `text`, the note as it is now. `Ok(None)`
/// when the note already says this (FILE-03).
pub fn splice_for(text: &str, edit: &PropEdit) -> Result<Option<Splice>, Refusal> {
    let Parsed::Block(block) = parse(text) else {
        return Err(Refusal::Stale);
    };
    let (index, key) = edit.target();
    let Some(prop) = block.props.get(index).filter(|p| p.key == key) else {
        return Err(Refusal::Stale);
    };
    match edit {
        PropEdit::Set { value, .. } => edit::set_value(text, &block, index, value),
        PropEdit::SetList {
            ty, base, items, ..
        } => {
            if display::list_items(&prop.value, *ty).as_ref() != Some(base) {
                return Err(Refusal::Stale);
            }
            edit::set_value(text, &block, index, &NewValue::List(items.clone()))
        }
        PropEdit::Rename { new_key, .. } => edit::rename_key(text, &block, index, new_key),
        PropEdit::Remove { .. } => edit::remove(text, &block, index).map(Some),
    }
    .map_err(Refusal::Core)
}

/// What the toast says about a refused edit (§15, §20).
pub fn refusal_text(refusal: &Refusal, edit: &PropEdit) -> String {
    let rename = matches!(edit, PropEdit::Rename { .. });
    match refusal {
        Refusal::Stale => gettext("This property has changed, so the edit wasn't made"),
        Refusal::Core(EditError::KeyTaken) => gettext("This name is already taken"),
        Refusal::Core(EditError::BadInput) if rename => {
            gettext("This name can't be used for a property")
        }
        Refusal::Core(EditError::BadInput) => gettext("This value can't be written"),
        Refusal::Core(EditError::NotEditable) if rename => {
            gettext("Burrow can't rename this property. Use Show Markdown Syntax to change it.")
        }
        Refusal::Core(EditError::NotEditable) => {
            gettext("Burrow can't edit this value. Use Show Markdown Syntax to change it.")
        }
        Refusal::Core(EditError::Unsafe) => {
            gettext("Burrow couldn't make this edit safely, so the note wasn't changed")
        }
    }
}

/// A key's values across the vault, with how many notes use each.
pub type ValuesFn = Box<dyn Fn(&str) -> Option<Vec<(String, usize)>>>;

/// What the block asks the vault and the window (§20): which wikilinks
/// resolve, which values to suggest, and where a followed link goes.
pub struct Lookup {
    /// Does this wikilink target name a note? `true` until the index is
    /// built (VLT-07), as in the editor.
    pub resolves: Box<dyn Fn(&str) -> bool>,
    /// The values the vault uses for a key, with how many notes use each:
    /// `Index::tags()` for `tags`, `Index::property_values` for the rest.
    /// `None` until the index is built: no suggestions then.
    pub values: ValuesFn,
    /// ED-10: the user followed a link in a value.
    pub follow: Box<dyn Fn(Follow)>,
}

type EditHandler = Rc<dyn Fn(PropEdit)>;
/// What a row menu item does to the row with this index and key.
type RowAction = fn(&PropertiesBlock, usize, String);
type NoticeHandler = Rc<dyn Fn(String)>;

struct Inner {
    root: gtk::Box,
    list: gtk::Box,
    invalid: gtk::Image,
    rows: RefCell<Vec<PropertyRow>>,
    /// What `show` was last given, to show again when the types change.
    parsed: RefCell<Parsed>,
    /// Show Markdown Syntax is on (ED-06).
    raw: Cell<bool>,
    /// False on a note Burrow won't change: values have no editors.
    editable: Cell<bool>,
    on_edit: RefCell<Option<EditHandler>>,
    on_notice: RefCell<Option<NoticeHandler>>,
    lookup: RefCell<Option<Rc<Lookup>>>,
    /// THEME-01: the style manager handlers that restyle the links.
    style_handlers: RefCell<Vec<glib::SignalHandlerId>>,
    /// Takes focus when the last row with an editor goes (the note's title).
    title: RefCell<Option<glib::WeakRef<gtk::Widget>>>,
    /// The row menu or rename popover that's open.
    popover: RefCell<Option<gtk::Popover>>,
    /// Where keyboard focus was when the row menu opened: a popover on its
    /// own hands focus to its parent, and this block can't hold it.
    focus_before: RefCell<Option<glib::WeakRef<gtk::Widget>>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let sm = adw::StyleManager::default();
        for h in self.style_handlers.take() {
            sm.disconnect(h);
        }
        // A popover can't outlive the widget it is parented to.
        if let Some(p) = self.popover.take()
            && p.parent().is_some()
        {
            p.unparent();
        }
    }
}

impl Inner {
    fn dismiss(&self) {
        let open = self.popover.take();
        if let Some(p) = open {
            p.popdown();
            if p.parent().is_some() {
                p.unparent();
            }
        }
    }

    fn forget_popover(&self, popover: &gtk::Popover) {
        let ours = self.popover.borrow().as_ref() == Some(popover);
        if ours {
            self.popover.take();
        }
    }

    /// Back to where focus was, unless another popover has it now. An entry
    /// keeps its cursor. False if there is nowhere to go back to.
    fn restore_focus(&self) -> bool {
        if self.popover.borrow().is_some() {
            return true;
        }
        let before = self.focus_before.take().and_then(|w| w.upgrade());
        let Some(w) = before.filter(|w| w.root().is_some()) else {
            return false;
        };
        match w.downcast_ref::<gtk::Text>() {
            Some(text) => {
                text.grab_focus_without_selecting();
            }
            None => {
                w.grab_focus();
            }
        }
        true
    }

    /// Focus the editor at `index`, the next one after it, the one before
    /// it, or the title.
    fn focus_near(&self, index: usize) {
        let target: Option<Editor> = {
            let rows = self.rows.borrow();
            let at = index.min(rows.len());
            let (before, after) = rows.split_at(at);
            after
                .iter()
                .chain(before.iter().rev())
                .find_map(|r| r.editor().cloned())
        };
        match target {
            Some(editor) => editor.grab(),
            None => {
                let title = self.title.borrow().as_ref().and_then(|t| t.upgrade());
                // Without selecting: one keystroke would replace the title.
                match title.as_ref().map(|t| (t, t.downcast_ref::<gtk::Entry>())) {
                    Some((_, Some(entry))) => {
                        entry.grab_focus_without_selecting();
                        entry.set_position(-1);
                    }
                    Some((title, None)) => {
                        title.grab_focus();
                    }
                    None => {}
                }
            }
        }
    }
}

/// What a row reaches the block through. Weak: the block owns its rows.
#[derive(Clone)]
pub(crate) struct Host(Weak<Inner>);

impl Host {
    fn edit(&self, edit: PropEdit) {
        let handler = self
            .0
            .upgrade()
            .and_then(|inner| inner.on_edit.borrow().clone());
        if let Some(f) = handler {
            f(edit);
        }
    }

    fn lookup(&self) -> Option<Rc<Lookup>> {
        self.0.upgrade()?.lookup.borrow().clone()
    }

    /// Does a wikilink to `target` resolve? Yes while nothing can say.
    pub(crate) fn resolves(&self, target: &str) -> bool {
        self.lookup().is_none_or(|l| (l.resolves)(target))
    }

    /// The vault's values for `key`; `None` before the index is ready.
    pub(crate) fn values(&self, key: &str) -> Option<Vec<(String, usize)>> {
        self.lookup().and_then(|l| (l.values)(key))
    }

    /// ED-10: follow a link in a value, as a click in the body does.
    pub(crate) fn follow(&self, link: &ValueLink, new_window: bool) {
        let Some(lookup) = self.lookup() else { return };
        let at = Pos::new(0, 0);
        (lookup.follow)(Follow {
            link: LinkRef {
                kind: LinkKind::Wiki,
                range: Range { start: at, end: at },
                target: link.target.clone(),
                heading: link.heading.clone(),
                alias: link.alias.clone(),
            },
            new_window,
        });
    }

    fn notice(&self, text: String) {
        let handler = self
            .0
            .upgrade()
            .and_then(|inner| inner.on_notice.borrow().clone());
        if let Some(f) = handler {
            f(text);
        }
    }

    /// PROP-01: `menu` over `row`, at the pointer or, from the keyboard, at
    /// the row's start.
    fn open_menu(&self, menu: gio::Menu, row: &gtk::Widget, at: Option<(f64, f64)>) {
        let Some(inner) = self.0.upgrade() else {
            return;
        };
        let root: &gtk::Widget = inner.root.upcast_ref();
        let anchor = match at {
            Some((x, y)) => row
                .compute_point(root, &graphene::Point::new(x as f32, y as f32))
                .map(|p| menu_anchor(p.x() as i32, p.y() as i32, 1)),
            None => row
                .compute_bounds(root)
                .map(|b| menu_anchor(b.x() as i32 + MENU_KEY_X, b.y() as i32, b.height() as i32)),
        };
        inner.dismiss();
        let focused = root.root().and_then(|r| r.focus());
        *inner.focus_before.borrow_mut() = focused.map(|w| w.downgrade());
        let host = self.clone();
        let popover = popup_menu(root, anchor, &menu, move |p| {
            if let Some(inner) = host.0.upgrade() {
                inner.forget_popover(p.upcast_ref());
                inner.restore_focus();
            }
        });
        *inner.popover.borrow_mut() = Some(popover.upcast());
    }
}

/// Where the rename popover points along the row: the start of the value
/// column.
const RENAME_ANCHOR_X: i32 = 148;

/// How far along the row a menu opened from the keyboard points.
const MENU_KEY_X: i32 = 48;

/// Cheap to clone; clones share one block.
#[derive(Clone)]
pub struct PropertiesBlock(Rc<Inner>);

/// A handle that doesn't keep the block alive, for the block's own handlers.
#[derive(Clone)]
pub struct WeakBlock(Weak<Inner>);

impl WeakBlock {
    pub fn upgrade(&self) -> Option<PropertiesBlock> {
        self.0.upgrade().map(PropertiesBlock)
    }
}

impl PropertiesBlock {
    pub fn new() -> Self {
        relm4::view! {
            root = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_visible: false,
                add_css_class: "properties-block",

                gtk::Separator {
                    set_orientation: gtk::Orientation::Horizontal,
                },
                #[name = "list"]
                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    add_css_class: "property-list",
                },
                #[name = "invalid"]
                gtk::Image {
                    set_icon_name: Some("dialog-warning-symbolic"),
                    set_halign: gtk::Align::Start,
                    set_visible: false,
                    add_css_class: "warning",
                    add_css_class: "property-invalid",
                },
            }
        }
        let message = gettext("This front matter isn't valid YAML, so it is shown as text.");
        invalid.set_tooltip_text(Some(&message));
        invalid.update_property(&[
            gtk::accessible::Property::Label(&gettext("Warning")),
            gtk::accessible::Property::Description(&message),
        ]);
        let block = Self(Rc::new(Inner {
            root,
            list,
            invalid,
            rows: RefCell::default(),
            parsed: RefCell::new(Parsed::None),
            raw: Cell::new(false),
            editable: Cell::new(true),
            on_edit: RefCell::default(),
            on_notice: RefCell::default(),
            lookup: RefCell::default(),
            style_handlers: RefCell::default(),
            title: RefCell::default(),
            popover: RefCell::default(),
            focus_before: RefCell::default(),
        }));
        block.install_actions();
        // THEME-01: the links' colours follow the style and the accent.
        let sm = adw::StyleManager::default();
        for prop in ["dark", "accent-color"] {
            let weak = block.downgrade();
            let h = sm.connect_notify_local(Some(prop), move |_, _| {
                if let Some(b) = weak.upgrade() {
                    b.links_changed();
                }
            });
            block.0.style_handlers.borrow_mut().push(h);
        }
        block
    }

    /// What the block asks the vault and the window (§20).
    pub fn set_lookup(&self, lookup: Lookup) {
        *self.0.lookup.borrow_mut() = Some(Rc::new(lookup));
        self.links_changed();
    }

    /// LINK-05, VLT-07: what links resolve against changed, or the index
    /// became ready: restyle the links in values.
    pub fn links_changed(&self) {
        // Cloned out: restyling asks the lookup, which may reach the vault.
        let rows: Vec<row::Restyle> = self.0.rows.borrow().iter().map(|r| r.restyler()).collect();
        let host = Host(Rc::downgrade(&self.0));
        for r in rows {
            r.restyle(&host);
        }
    }

    /// `prop.rename` and `prop.remove`, for the row menu. Their target is
    /// the row's index and key.
    fn install_actions(&self) {
        let group = gio::SimpleActionGroup::new();
        let target = glib::VariantTy::new("(iay)").expect("a valid variant type");
        let actions: [(&str, RowAction); 2] = [
            ("rename", PropertiesBlock::start_rename),
            ("remove", PropertiesBlock::remove_row),
        ];
        for (name, run) in actions {
            let action = gio::SimpleAction::new(name, Some(target));
            let weak = self.downgrade();
            action.connect_activate(move |_, arg| {
                let row = arg.and_then(|v| v.get::<(i32, Vec<u8>)>());
                let row = row.and_then(|(i, key)| Some((i, String::from_utf8(key).ok()?)));
                if let (Some(block), Some((index, key))) = (weak.upgrade(), row) {
                    run(&block, index as usize, key);
                }
            });
            group.add_action(&action);
        }
        self.0.root.insert_action_group("prop", Some(&group));
    }

    pub fn downgrade(&self) -> WeakBlock {
        WeakBlock(Rc::downgrade(&self.0))
    }

    /// Where the rows' edits go (one handler).
    pub fn connect_edit(&self, f: impl Fn(PropEdit) + 'static) {
        *self.0.on_edit.borrow_mut() = Some(Rc::new(f));
    }

    /// Where the rows' messages for a toast go (one handler).
    pub fn connect_notice(&self, f: impl Fn(String) + 'static) {
        *self.0.on_notice.borrow_mut() = Some(Rc::new(f));
    }

    /// The widget that takes focus when no row is left to (the note's title).
    pub fn set_title_widget(&self, title: &impl IsA<gtk::Widget>) {
        *self.0.title.borrow_mut() = Some(title.upcast_ref::<gtk::Widget>().downgrade());
    }

    /// Commit a field that's being edited. Called before the note is left,
    /// saved on quit, or switched away from.
    pub fn commit_pending(&self) {
        // Cloned out: a commit comes back here through `show`.
        let editors: Vec<Editor> = (self.0.rows.borrow().iter())
            .filter_map(|r| r.editor().cloned())
            .collect();
        for editor in editors {
            editor.commit(Commit::Leave);
        }
    }

    /// Read-only notes and notes the editor can't change show values without
    /// editors.
    pub fn set_editable(&self, editable: bool) {
        if self.0.editable.replace(editable) == editable {
            return;
        }
        // Every row is built again, with or without its editor.
        let rows = self.0.rows.take();
        let models = rows.iter().map(|r| r.model().clone()).collect();
        for row in &rows {
            self.0.list.remove(row.widget());
        }
        self.update_rows(models);
    }

    /// The edit of row `index` couldn't be written: its field shows that and
    /// keeps the text.
    pub fn mark_refused(&self, index: usize) {
        let editor = self
            .0
            .rows
            .borrow()
            .get(index)
            .and_then(|r| r.editor().cloned());
        match editor {
            Some(Editor::Field(field)) => field.refused(),
            Some(Editor::Chips(chips)) => chips.refused(),
            _ => {}
        }
    }

    /// Rename Property… (PROP-01): the popover on the row.
    fn start_rename(&self, index: usize, key: String) {
        let inner = &self.0;
        let (others, row) = {
            let rows = inner.rows.borrow();
            let Some(row) = rows.get(index).filter(|r| r.model().key == key) else {
                return;
            };
            let others = (rows.iter().enumerate())
                .filter(|(i, _)| *i != index)
                .map(|(_, r)| r.model().key.clone())
                .collect();
            (others, row.widget().clone())
        };
        inner.dismiss();
        let weak = self.downgrade();
        let old = key.clone();
        let commit = move |new_key: &str| {
            let Some(block) = weak.upgrade() else { return };
            if new_key != old {
                block.edit_and_focus(
                    PropEdit::Rename {
                        index,
                        key: old.clone(),
                        new_key: new_key.to_string(),
                    },
                    index,
                );
            }
        };
        let weak = self.downgrade();
        let popover = rename::build(rename::Init {
            key: display::shown_key(&key),
            others,
            commit: Box::new(commit),
            closed: Box::new(move |p| {
                if let Some(block) = weak.upgrade() {
                    block.0.forget_popover(p);
                    // Opened from a field's own context menu, focus was there.
                    if !block.0.restore_focus() {
                        block.0.focus_near(index);
                    }
                }
            }),
        });
        popover.set_parent(&inner.root);
        if let Some(b) = row.compute_bounds(&inner.root) {
            popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(
                b.x() as i32 + RENAME_ANCHOR_X,
                b.y() as i32,
                1,
                b.height() as i32,
            )));
        }
        *inner.popover.borrow_mut() = Some(popover.clone());
        popover.popup();
    }

    /// Remove Property (PROP-01): at once, one undo step, no dialog.
    fn remove_row(&self, index: usize, key: String) {
        self.edit_and_focus(PropEdit::Remove { index, key }, index);
    }

    /// Send `edit`, then put focus on the row now at `index`, once the menu
    /// or popover that asked has given it back.
    fn edit_and_focus(&self, edit: PropEdit, index: usize) {
        let handler = self.0.on_edit.borrow().clone();
        if let Some(f) = handler {
            f(edit);
        }
        let weak = self.downgrade();
        glib::idle_add_local_once(move || {
            if let Some(block) = weak.upgrade() {
                block.0.focus_near(index);
            }
        });
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.0.root.upcast_ref()
    }

    /// Show this note's front matter. A row whose model is unchanged keeps
    /// its widget.
    pub fn show(&self, parsed: &Parsed, types: &dyn Fn(&str) -> Option<PropType>) {
        *self.0.parsed.borrow_mut() = parsed.clone();
        self.update(types);
    }

    /// PROP-03: the vault's stored types changed.
    pub fn refresh(&self, types: &dyn Fn(&str) -> Option<PropType>) {
        self.update(types);
    }

    /// ED-06: Show Markdown Syntax hides the block.
    pub fn set_hidden_for_raw(&self, raw: bool) {
        self.0.raw.set(raw);
        self.update_visibility();
    }

    fn update(&self, types: &dyn Fn(&str) -> Option<PropType>) {
        let (models, invalid) = match &*self.0.parsed.borrow() {
            Parsed::Block(block) => (display::rows(block, types), false),
            Parsed::Invalid { .. } => (Vec::new(), true),
            Parsed::None => (Vec::new(), false),
        };
        self.update_rows(models);
        self.0.invalid.set_visible(invalid);
        self.update_visibility();
    }

    /// Replace only the rows that can't take their new model in place. A
    /// row that held the focus hands it on.
    fn update_rows(&self, models: Vec<display::RowModel>) {
        let list = &self.0.list;
        let host = Host(Rc::downgrade(&self.0));
        let editable = self.0.editable.get();
        // Out of the cell, so no borrow is held across the GTK calls.
        let mut rows = self.0.rows.take();
        let count = models.len();
        let mut previous: Option<gtk::Box> = None;
        let mut refocus = None;
        for (i, model) in models.into_iter().enumerate() {
            if !rows.get_mut(i).is_some_and(|row| row.update(&model)) {
                let row = PropertyRow::new(model, &host, editable);
                list.insert_child_after(row.widget(), previous.as_ref());
                match rows.get_mut(i) {
                    Some(old) => {
                        if old.has_focus() {
                            refocus = Some(i);
                        }
                        list.remove(old.widget());
                        *old = row;
                    }
                    None => rows.push(row),
                }
            }
            previous = Some(rows[i].widget().clone());
        }
        for row in rows.drain(count..) {
            if row.has_focus() {
                refocus = Some(count);
            }
            list.remove(row.widget());
        }
        *self.0.rows.borrow_mut() = rows;
        if let Some(index) = refocus {
            self.0.focus_near(index);
        }
    }

    fn update_visibility(&self) {
        let content = !self.0.rows.borrow().is_empty() || self.0.invalid.get_visible();
        self.0.root.set_visible(content && !self.0.raw.get());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(index: usize, key: &str, value: &str) -> PropEdit {
        PropEdit::Set {
            index,
            key: key.into(),
            value: NewValue::Text(value.into()),
        }
    }

    fn applied(text: &str, e: &PropEdit) -> String {
        edit::apply(text, &splice_for(text, e).unwrap().unwrap())
    }

    #[test]
    fn an_edit_changes_only_its_own_value() {
        let t = "---\na: 1 # why\nb: old # keep\n---\nBody\n";
        assert_eq!(
            applied(t, &set(1, "b", "new")),
            "---\na: 1 # why\nb: new # keep\n---\nBody\n"
        );
    }

    #[test]
    fn a_stale_key_is_refused() {
        let t = "---\na: 1\nb: 2\n---\n";
        assert_eq!(splice_for(t, &set(0, "b", "x")), Err(Refusal::Stale));
        assert_eq!(splice_for(t, &set(5, "a", "x")), Err(Refusal::Stale));
        let gone = PropEdit::Remove {
            index: 0,
            key: "z".into(),
        };
        assert_eq!(splice_for(t, &gone), Err(Refusal::Stale));
    }

    #[test]
    fn a_note_without_a_block_refuses_every_edit() {
        for t in ["Just text\n", "---\na: [\n---\n"] {
            assert_eq!(
                splice_for(t, &set(0, "a", "x")),
                Err(Refusal::Stale),
                "{t:?}"
            );
        }
    }

    #[test]
    fn saying_the_same_thing_is_no_edit() {
        let t = "---\na: old\n---\n";
        assert_eq!(splice_for(t, &set(0, "a", "old")), Ok(None));
    }

    #[test]
    fn core_refusals_come_through() {
        let t = "---\na:\n  b: 1\nc: 2\n---\n";
        assert_eq!(
            splice_for(t, &set(0, "a", "x")),
            Err(Refusal::Core(EditError::NotEditable))
        );
        let taken = PropEdit::Rename {
            index: 1,
            key: "c".into(),
            new_key: "a".into(),
        };
        assert_eq!(
            splice_for(t, &taken),
            Err(Refusal::Core(EditError::KeyTaken))
        );
    }

    fn set_list(
        t: &str,
        key: &str,
        base: &[&str],
        items: &[&str],
    ) -> Result<Option<Splice>, Refusal> {
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect();
        splice_for(
            t,
            &PropEdit::SetList {
                index: 0,
                key: key.into(),
                ty: PropType::special(key).unwrap_or(PropType::List),
                base: v(base),
                items: v(items),
            },
        )
    }

    #[test]
    fn a_list_edit_against_a_list_that_changed_is_stale() {
        let t = "---\ntags: [a, b]\n---\n";
        let s = set_list(t, "tags", &["a", "b"], &["a", "b", "c"])
            .unwrap()
            .unwrap();
        assert_eq!(edit::apply(t, &s), "---\ntags: [a, b, c]\n---\n");
        assert_eq!(
            set_list(t, "tags", &["a"], &["a", "c"]),
            Err(Refusal::Stale)
        );
        // A scalar `tags` reads as its split items, and an empty value as [].
        let t = "---\ntags: a, b\nl:\n---\n";
        assert!(set_list(t, "tags", &["a", "b"], &["a"]).unwrap().is_some());
        let t = "---\nl:\n---\n";
        assert!(set_list(t, "l", &[], &["x"]).unwrap().is_some());
    }

    #[test]
    fn rename_and_remove_work_on_read_only_rows() {
        let t = "---\na:\n  b: 1\nc: 2\n---\n";
        let rename = PropEdit::Rename {
            index: 0,
            key: "a".into(),
            new_key: "z".into(),
        };
        assert_eq!(applied(t, &rename), "---\nz:\n  b: 1\nc: 2\n---\n");
        let remove = PropEdit::Remove {
            index: 0,
            key: "a".into(),
        };
        assert_eq!(applied(t, &remove), "---\nc: 2\n---\n");
    }
}
