//! The properties block in the note header (PROP-01, ED-24, boards A1, A2):
//! a note's front matter as rows. Front matter that isn't valid (PROP-06)
//! has no block: the editor shows it as text, with a warning icon.

mod add;
mod chips;
mod date;
mod dates;
pub mod display;
mod editors;
mod link_entry;
pub(crate) mod links;
mod rename;
mod row;
mod suggest;
mod types_menu;

use crate::app::context_menu::{MENU_ARROW_INSET, menu_anchor, popup_menu};
use crate::editor::complete::Source;
use crate::editor::links::Follow;
use crate::i18n::{gettext, gettext_f, ngettext_f};
use burrow_core::edit::Splice;
use burrow_core::frontmatter::edit::{self, EditError, NewValue};
use burrow_core::frontmatter::{Block, Parsed, Prop, PropType, Value, parse};
use burrow_core::index::PropertyName;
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
    /// `base` is the text a field showed when the user began typing: if the
    /// note's value reads differently now, the edit is stale and refused
    /// rather than overwriting the other change (PROP-03). `None` for an
    /// edit that is one click, which has no typing to go stale.
    Set {
        index: usize,
        key: String,
        value: NewValue,
        base: Option<String>,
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
    /// Add property (PROP-04): `key` goes last, with an empty value. `ty` is
    /// the type the user chose. The vault has stored it already, and the
    /// note's text doesn't say it.
    Add {
        key: String,
        ty: PropType,
    },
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
    match edit {
        PropEdit::Add { key, .. } => add_splice(text, key),
        PropEdit::Set {
            index,
            key,
            value,
            base,
        } => {
            let block = existing(text, *index, key)?;
            if let Some(base) = base
                && !reads_as(&block.props[*index], base)
            {
                return Err(Refusal::Stale);
            }
            edit::set_value(text, &block, *index, value).map_err(Refusal::Core)
        }
        PropEdit::SetList {
            index,
            key,
            ty,
            base,
            items,
        } => {
            let block = existing(text, *index, key)?;
            if display::list_items(&block.props[*index].value, *ty).as_ref() != Some(base) {
                return Err(Refusal::Stale);
            }
            // Tag chips are names; the written items they came from change
            // only where a chip was added or removed (PROP-01).
            let items = if *ty == PropType::Tags {
                burrow_core::tags::written_after_edit(&block.props[*index].value, items)
            } else {
                items.clone()
            };
            edit::set_value(text, &block, *index, &NewValue::List(items)).map_err(Refusal::Core)
        }
        PropEdit::Rename {
            index,
            key,
            new_key,
        } => {
            let block = existing(text, *index, key)?;
            edit::rename_key(text, &block, *index, new_key).map_err(Refusal::Core)
        }
        PropEdit::Remove { index, key } => {
            let block = existing(text, *index, key)?;
            edit::remove(text, &block, *index)
                .map(Some)
                .map_err(Refusal::Core)
        }
    }
}

/// Add property: `key` goes last, with an empty value. The first property
/// makes the block, so there may be none yet.
fn add_splice(text: &str, key: &str) -> Result<Option<Splice>, Refusal> {
    edit::add(text, &parse(text), key, &NewValue::Empty)
        .map(Some)
        .map_err(Refusal::Core)
}

/// The note's block, if it still has property `key` at row `index`.
fn existing(text: &str, index: usize, key: &str) -> Result<Block, Refusal> {
    match parse(text) {
        Parsed::Block(block) if block.props.get(index).is_some_and(|p| p.key == key) => Ok(block),
        _ => Err(Refusal::Stale),
    }
}

/// Whether a text field that showed `text` still shows it for `prop`: as
/// the value reads, or as the file writes it (a value that doesn't fit its
/// type is edited as written).
fn reads_as(prop: &Prop, text: &str) -> bool {
    prop.raw == text
        || match &prop.value {
            Value::Empty => text.is_empty(),
            Value::Text(s) | Value::Number(s) => s == text,
            Value::Bool(_) | Value::List { .. } => false,
        }
}

/// What the toast says about a refused edit (§15, §20).
pub fn refusal_text(refusal: &Refusal, edit: &PropEdit) -> String {
    let rename = matches!(edit, PropEdit::Rename { .. });
    let add = matches!(edit, PropEdit::Add { .. });
    match refusal {
        Refusal::Stale => gettext("This property has changed, so the edit wasn’t made"),
        Refusal::Core(EditError::KeyTaken) => gettext("This name is already taken"),
        Refusal::Core(EditError::BadInput) if rename || add => {
            gettext("This name can’t be used for a property")
        }
        Refusal::Core(EditError::BadInput) => gettext("This value can’t be written"),
        Refusal::Core(EditError::NotEditable) if add => {
            gettext("Burrow can’t add a property here. Use Show Markdown Syntax to change it.")
        }
        Refusal::Core(EditError::NotEditable) if rename => {
            gettext("Burrow can’t rename this property. Use Show Markdown Syntax to change it.")
        }
        Refusal::Core(EditError::NotEditable) => {
            gettext("Burrow can’t edit this value. Use Show Markdown Syntax to change it.")
        }
        Refusal::Core(EditError::Unsafe) => {
            gettext("Burrow couldn’t make this edit safely, so the note wasn’t changed")
        }
    }
}

/// The type stored for a key.
pub type TypeOf = Box<dyn Fn(&str) -> Option<PropType>>;

/// Stores a key's type, or says why it couldn't (a message for the user).
/// What puts the types file back as it was, if storing it changed the file.
pub type SetType = Box<dyn Fn(&str, PropType) -> Result<Option<TypeUndo>, String>>;

/// Puts a key's entry in the vault's types file back exactly as it was
/// before its type was stored, or says why it couldn't (a message for the
/// user).
pub type TypeUndo = Box<dyn FnOnce() -> Result<(), String>>;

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
    /// NAV-06 (§20): the user clicked a tag chip's name, or pressed Enter
    /// on a focused tag chip: the tag (no `#`) to filter by.
    pub tag: Box<dyn Fn(String)>,
    /// PROP-04: the property names the vault uses, for Add property's
    /// suggestions. Empty until the index is built.
    pub names: Box<dyn Fn() -> Vec<PropertyName>>,
    /// PROP-03: the type stored for a key.
    pub stored_type: TypeOf,
    /// PROP-03, PROP-04: store a key's type across the vault, and what
    /// undoes it if that wrote anything. An error is the reason it couldn't
    /// be: nothing changed.
    pub set_type: SetType,
    /// ED-16: what `[[` in a Text value or a List's entry completes from,
    /// as in the editor.
    pub links: Source,
}

/// Where the rows' edits go: `true` if the edit went in, `false` if it was
/// refused (the handler has told the user why).
type EditHandler = Rc<dyn Fn(PropEdit) -> bool>;
/// What a row menu item does to the row with this index and key.
type RowAction = fn(&PropertiesBlock, usize, String);
type NoticeHandler = Rc<dyn Fn(String)>;

struct Inner {
    root: gtk::Box,
    /// The rule under the title, which a block of only an Add property row
    /// has no use for.
    rule: gtk::Separator,
    list: gtk::Box,
    /// PROP-01, G1: the summary row the block folds to in a narrow window,
    /// and its text.
    summary: gtk::Button,
    summary_label: gtk::Label,
    /// The window is below 500 sp (WIN-04): the block folds to its summary.
    compact: Cell<bool>,
    /// The summary was tapped: the full block shows until the window is
    /// wide again (a new note is a new block, §20).
    unfolded: Cell<bool>,
    /// PROP-01, PROP-04: Add property, under the rows.
    add: gtk::MenuButton,
    rows: RefCell<Vec<PropertyRow>>,
    /// The title or the header is hovered or has focus: a note with no
    /// properties shows its faint Add property row (PROP-01).
    header_active: Cell<bool>,
    /// The Add property popover is open (or opening): its button stays,
    /// though the pointer and focus are in the popover, not the header.
    add_open: Cell<bool>,
    /// What `show` was last given, to show again when the types change.
    parsed: RefCell<Parsed>,
    /// Show Markdown Syntax is on (ED-06).
    raw: Cell<bool>,
    /// NAV-05: the keys whose values hold a search match (§20).
    matches: RefCell<Vec<String>>,
    /// ED-21: the key whose value holds find in note's current match.
    current_match: RefCell<Option<String>>,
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
    /// True if the edit went in.
    fn edit(&self, edit: PropEdit) -> bool {
        let handler = self
            .0
            .upgrade()
            .and_then(|inner| inner.on_edit.borrow().clone());
        handler.is_some_and(|f| f(edit))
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

    /// NAV-06: open the tag filter for `tag`, as a click on a tag in the
    /// body does.
    pub(crate) fn tag(&self, tag: &str) {
        if let Some(lookup) = self.lookup() {
            (lookup.tag)(tag.to_string());
        }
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

    /// PROP-03: store `ty` for `key`, or why it couldn't be. What undoes
    /// it, if the types file changed.
    pub(crate) fn set_type(&self, key: &str, ty: PropType) -> Result<Option<TypeUndo>, String> {
        match self.lookup() {
            Some(l) => (l.set_type)(key, ty),
            None => Err(gettext("The property type couldn’t be saved")),
        }
    }

    /// The type menu's pick: a toast if it couldn't be stored.
    pub(crate) fn change_type(&self, key: &str, ty: PropType) {
        if let Err(text) = self.set_type(key, ty) {
            self.notice(text);
        }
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
        let add_label = gettext("Add property");
        let summary_tip = gettext("Show Properties");
        relm4::view! {
            root = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_visible: false,
                add_css_class: "properties-block",

                #[name = "rule"]
                gtk::Separator {
                    set_orientation: gtk::Orientation::Horizontal,
                },
                // PROP-01, G1: below 500 sp, one row of up to three values
                // and a chevron; tapping it opens the block in place.
                #[name = "summary"]
                gtk::Button {
                    set_visible: false,
                    set_has_frame: false,
                    set_focus_on_click: false,
                    set_tooltip_text: Some(&summary_tip),
                    add_css_class: "property-summary",

                    #[wrap(Some)]
                    set_child = &gtk::Box {
                        set_spacing: 8,

                        #[name = "summary_label"]
                        gtk::Label {
                            set_xalign: 0.0,
                            set_hexpand: true,
                            set_single_line_mode: true,
                            set_ellipsize: gtk::pango::EllipsizeMode::End,
                        },
                        gtk::Image {
                            set_icon_name: Some("go-next-symbolic"),
                            set_accessible_role: gtk::AccessibleRole::Presentation,
                        },
                    },
                },
                #[name = "list"]
                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    add_css_class: "property-list",
                },
                #[name = "add"]
                gtk::MenuButton {
                    set_halign: gtk::Align::Start,
                    set_has_frame: false,
                    set_visible: false,
                    set_direction: gtk::ArrowType::Down,
                    add_css_class: "property-add-button",
                    update_property: &[gtk::accessible::Property::Label(&add_label)],

                    #[wrap(Some)]
                    set_child = &gtk::Box {
                        set_spacing: 8,

                        gtk::Image {
                            set_icon_name: Some("list-add-symbolic"),
                        },
                        gtk::Label {
                            set_label: &add_label,
                        },
                    },
                },
            }
        }
        let block = Self(Rc::new(Inner {
            root,
            rule,
            list,
            summary,
            summary_label,
            compact: Cell::new(false),
            unfolded: Cell::new(false),
            add,
            rows: RefCell::default(),
            header_active: Cell::new(false),
            add_open: Cell::new(false),
            parsed: RefCell::new(Parsed::None),
            raw: Cell::new(false),
            matches: RefCell::default(),
            current_match: RefCell::default(),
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
        let weak = block.downgrade();
        block.0.summary.connect_clicked(move |button| {
            if let Some(block) = weak.upgrade() {
                block.unfold(button.has_focus());
            }
        });
        let weak = block.downgrade();
        block.0.add.set_create_popup_func(move |button| {
            if let Some(block) = weak.upgrade() {
                block.0.add_open.set(true);
                button.set_popover(Some(&block.add_popover(button)));
            }
        });
        // THEME-01: the links' colours follow the style and the accent.
        let sm = adw::StyleManager::default();
        for prop in ["dark", "accent-color"] {
            let weak = block.downgrade();
            let h = sm.connect_notify_local(Some(prop), move |_, _| {
                if let Some(b) = weak.upgrade() {
                    b.links_changed();
                    b.show_matches();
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

    /// Where the rows' edits go (one handler). It returns whether the edit
    /// went in.
    pub fn connect_edit(&self, f: impl Fn(PropEdit) -> bool + 'static) {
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

    /// Before a types change: commit the fields of rows whose type it
    /// changes, since those rows are built again. Other fields keep their
    /// text as it is being typed.
    pub fn commit_retyped(&self, types: &dyn Fn(&str) -> Option<PropType>) {
        let retyped: Vec<(usize, PropType)> = match &*self.0.parsed.borrow() {
            Parsed::Block(block) => display::rows(block, types)
                .into_iter()
                .map(|m| (m.index, m.ty))
                .collect(),
            _ => Vec::new(),
        };
        // Cloned out: a commit comes back here through `show`.
        let editors: Vec<Editor> = (self.0.rows.borrow().iter())
            .filter(|r| {
                let m = r.model();
                retyped.iter().any(|&(i, ty)| i == m.index && ty != m.ty)
            })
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
        self.update_visibility();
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
            crate::popover_anchor::point_at(
                &popover,
                b.x() as i32 + row::KEY_COLUMN,
                b.y() as i32,
                b.height() as i32,
            );
        }
        *inner.popover.borrow_mut() = Some(popover.clone());
        popover.popup();
    }

    /// PROP-04: the Add property popover, built as it opens, from what the
    /// vault and this note hold now.
    fn add_popover(&self, button: &gtk::MenuButton) -> gtk::Popover {
        let lookup = self.0.lookup.borrow().clone();
        let names = lookup.as_ref().map(|l| (l.names)()).unwrap_or_default();
        let taken = (self.0.rows.borrow().iter())
            .map(|r| r.model().key.clone())
            .collect();
        let (weak, host) = (self.downgrade(), Host(Rc::downgrade(&self.0)));
        let popover = add::build(add::Init {
            names,
            taken,
            stored: Box::new(move |key| host.lookup().and_then(|l| (l.stored_type)(key))),
            add: Box::new(move |key, ty| match weak.upgrade() {
                Some(block) => block.add_property(key, ty),
                None => Ok(()),
            }),
        });
        let weak = self.downgrade();
        popover.connect_closed(move |_| {
            if let Some(block) = weak.upgrade() {
                block.0.add_open.set(false);
                block.update_visibility();
            }
        });
        // As the context menus: the arrow as far in from the popover's start
        // as theirs, and the start lined up with the button's (B1).
        crate::popover_anchor::point_rect(
            &popover,
            &menu_anchor(MENU_ARROW_INSET, 0, button.height()),
        );
        popover
    }

    /// Add property (PROP-04, PROP-05): store the type the user chose, if
    /// the vault has to hold it, then add the key, last and empty, and give
    /// its editor the focus. A types file Burrow can't read stops it all,
    /// and the reason comes back for the popover to show. An add the note
    /// refuses puts the key's entry in the types file back as it was before
    /// this add wrote it (or gone again, if it had none); if the add wrote
    /// nothing there, nothing is put back. The type is the whole vault's
    /// (PROP-03), and this note gained nothing.
    pub(crate) fn add_property(&self, key: &str, ty: PropType) -> Result<(), String> {
        let host = Host(Rc::downgrade(&self.0));
        let lookup = host.lookup();
        let stored = lookup.as_ref().and_then(|l| (l.stored_type)(key));
        let inferred = lookup
            .as_ref()
            .and_then(|l| (l.names)().into_iter().find(|n| n.key == key).map(|n| n.ty));
        let undo = match add::type_to_store(key, ty, stored, inferred) {
            Some(store) => host.set_type(key, store)?,
            None => None,
        };
        let count = |block: &PropertiesBlock, key: &str| {
            (block.0.rows.borrow().iter())
                .filter(|r| r.model().key == key)
                .count()
        };
        let before = count(self, key);
        let handler = self.0.on_edit.borrow().clone();
        let applied = handler.is_some_and(|f| {
            f(PropEdit::Add {
                key: key.to_string(),
                ty,
            })
        });
        if !applied && let Some(undo) = undo {
            // The handler has said why the add was refused; a type that
            // can't be put back is said too.
            if let Err(text) = undo() {
                host.notice(text);
            }
        }
        // Once the popover has closed and given focus back, and the new
        // row has been made from the edit. It is the last row with the key:
        // rows the block hadn't been told about (front matter that was being
        // typed, §20) may have come before it.
        let weak = self.downgrade();
        let key = key.to_string();
        glib::idle_add_local_once(move || {
            let Some(block) = weak.upgrade() else { return };
            // A refused add (a name the note already has) made no row.
            if count(&block, &key) <= before {
                return;
            }
            let editor = {
                let rows = block.0.rows.borrow();
                (rows.iter().rev())
                    .find(|r| r.model().key == key)
                    .and_then(|r| r.editor().cloned())
            };
            if let Some(editor) = editor {
                editor.grab();
            }
        });
        Ok(())
    }

    /// WIN-04: the window is below 500 sp (`true`) or not. The block folds
    /// to its summary row; once the window is wider again, a tap that opened
    /// it is forgotten.
    /// `focus` is where the focus was as the window crossed: in the block, a
    /// value is being edited.
    pub fn set_compact(&self, compact: bool, focus: Option<&gtk::Widget>) {
        if self.0.compact.replace(compact) == compact {
            return;
        }
        if !compact {
            self.0.unfolded.set(false);
        } else if focus.is_some_and(|f| f.is_ancestor(&self.0.root)) {
            // A value being edited stays in view: the block stays open, as
            // if it had been tapped (§20).
            self.0.unfolded.set(true);
        }
        self.update_visibility();
    }

    /// The summary row was tapped: the full block, in place. From the
    /// keyboard, focus goes to the first value, as the row it was on went.
    fn unfold(&self, had_focus: bool) {
        self.0.unfolded.set(true);
        self.update_visibility();
        if had_focus {
            self.0.focus_near(0);
        }
    }

    /// Whether the block shows as its summary row now.
    fn folded(&self) -> bool {
        self.0.compact.get() && !self.0.unfolded.get() && !self.faint()
    }

    /// The header (the title, or anything in it) is hovered or has focus:
    /// a note without properties shows its faint Add property row (PROP-01).
    pub fn set_header_active(&self, active: bool) {
        if self.0.header_active.replace(active) != active {
            self.update_visibility();
        }
    }

    /// Whether the block is only the Add property row: no rows to show.
    /// Front matter that isn't valid has no rows and can't be added to, so
    /// it has no block at all: it shows as text under the title's divider,
    /// with the editor's warning icon on its opening line (PROP-06).
    fn faint(&self) -> bool {
        self.0.rows.borrow().is_empty()
    }

    /// PROP-04, PROP-06: a note with valid or no front matter, that Burrow
    /// can change, can have a property added.
    fn can_add(&self) -> bool {
        self.0.editable.get() && matches!(&*self.0.parsed.borrow(), Parsed::Block(_) | Parsed::None)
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

    /// Each row's key and widget, for the fidelity checks (TEST-02).
    #[cfg(feature = "dev")]
    pub(crate) fn rows_for_checks(&self) -> Vec<(String, gtk::Widget)> {
        (self.0.rows.borrow().iter())
            .map(|r| (r.model().key.clone(), r.widget().clone().upcast()))
            .collect()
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

    /// NAV-05: highlight the values of these keys' rows (a search match is
    /// in them, §20); empty clears. Rows made later follow it.
    pub fn set_matches(&self, keys: &[String]) {
        *self.0.matches.borrow_mut() = keys.to_vec();
        self.show_matches();
    }

    /// ED-21: the row whose value holds find in note's current match (§20)
    /// is highlighted more strongly than the other matched rows; `None`
    /// for none.
    pub fn set_current_match(&self, key: Option<&str>) {
        // A folded block opens to show the match (WIN-04).
        if key.is_some() && self.folded() {
            self.unfold(false);
        }
        *self.0.current_match.borrow_mut() = key.map(str::to_string);
        self.show_matches();
    }

    /// The row holding the current match now (the fidelity checks).
    #[cfg(feature = "dev")]
    pub(crate) fn current_row(&self) -> Option<String> {
        let current = self.0.current_match.borrow();
        (self.0.rows.borrow().iter())
            .map(|r| r.model().key.clone())
            .find(|k| current.as_ref() == Some(k))
    }

    /// The widget of the row for `key` (find in note scrolls it into view).
    pub fn row_widget(&self, key: &str) -> Option<gtk::Widget> {
        (self.0.rows.borrow().iter())
            .find(|r| r.model().key == key)
            .map(|r| r.widget().clone().upcast())
    }

    /// The keys highlighted now (the fidelity checks).
    #[cfg(feature = "dev")]
    pub(crate) fn matched_rows(&self) -> Vec<String> {
        let keys = self.0.matches.borrow();
        (self.0.rows.borrow().iter())
            .map(|r| r.model().key.clone())
            .filter(|k| keys.contains(k))
            .collect()
    }

    fn show_matches(&self) {
        let keys = self.0.matches.borrow();
        let current = self.0.current_match.borrow();
        let dark = adw::StyleManager::default().is_dark();
        for row in self.0.rows.borrow().iter() {
            let key = &row.model().key;
            row.set_matched(keys.contains(key), current.as_ref() == Some(key), dark);
        }
    }

    /// ED-06: Show Markdown Syntax hides the block.
    pub fn set_hidden_for_raw(&self, raw: bool) {
        self.0.raw.set(raw);
        self.update_visibility();
    }

    fn update(&self, types: &dyn Fn(&str) -> Option<PropType>) {
        let models = match &*self.0.parsed.borrow() {
            Parsed::Block(block) => display::rows(block, types),
            Parsed::Invalid { .. } | Parsed::None => Vec::new(),
        };
        let text = summary_text(&display::summary(&models), models.len());
        self.0.summary_label.set_label(&text);
        // Translators: what a screen reader says for the narrow window's
        // properties summary row, "Properties: In progress · 2 tags".
        self.0
            .summary
            .update_property(&[gtk::accessible::Property::Label(&gettext_f(
                "Properties: {summary}",
                &[("summary", &text)],
            ))]);
        self.update_rows(models);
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
        self.show_matches();
        if let Some(index) = refocus {
            self.0.focus_near(index);
        }
    }

    fn update_visibility(&self) {
        let faint = self.faint();
        let can_add = self.can_add();
        // With rows, Add property is part of the block. Without, it is a
        // faint row that shows while the title or the header is hovered or
        // focused (PROP-01).
        let add = can_add && (!faint || self.0.header_active.get());
        // The popover that is open keeps its button, whatever is hovered.
        let add = add || (can_add && self.0.add_open.get());
        // PROP-01, G1: a narrow window shows the summary row instead.
        let folded = self.folded();
        self.0.summary.set_visible(folded);
        // G1 has no rule under the summary row (style.css).
        if folded {
            self.0.root.add_css_class("folded");
        } else {
            self.0.root.remove_css_class("folded");
        }
        self.0.add.set_visible(add && !folded);
        if faint {
            self.0.root.add_css_class("faint");
        } else {
            self.0.root.remove_css_class("faint");
        }
        self.0.rule.set_visible(!faint);
        self.0.list.set_visible(!faint && !folded);
        let content = !faint || add;
        self.0.root.set_visible(content && !self.0.raw.get());
    }
}

/// A date in the summary row after its key, "Due 14 Nov" (G1).
fn keyed(key: &str, date: &str) -> String {
    // Translators: a date property in the narrow window's properties
    // summary: its name, then the date, "Due 14 Nov".
    gettext_f("{key} {date}", &[("key", key), ("date", date)])
}

/// The summary row's text (PROP-01, G1): the values `display::summary`
/// chose, in the locale, joined by " · ". A block whose values are all
/// empty says how many properties it has.
fn summary_text(parts: &[display::Part], rows: usize) -> String {
    use display::Part;
    if parts.is_empty() {
        return ngettext_f(
            "{n} property",
            "{n} properties",
            rows as u32,
            &[("n", &rows.to_string())],
        );
    }
    let said: Vec<String> = parts
        .iter()
        .map(|p| match p {
            Part::Text(s) | Part::Key(s) => s.clone(),
            Part::Count { tags: true, n } => {
                ngettext_f("{n} tag", "{n} tags", *n as u32, &[("n", &n.to_string())])
            }
            Part::Count { tags: false, n } => {
                ngettext_f("{n} item", "{n} items", *n as u32, &[("n", &n.to_string())])
            }
            Part::Date { key, iso } => keyed(key, &display::date_text(iso, &date::short_date)),
            Part::DateTime { key, iso } => {
                keyed(key, &display::date_time_text(iso, &date::short_date_time))
            }
        })
        .collect();
    // PROP-01's separator, as the spec writes it.
    said.join(" · ")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn set(index: usize, key: &str, value: &str) -> PropEdit {
        PropEdit::Set {
            index,
            key: key.into(),
            value: NewValue::Text(value.into()),
            base: None,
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

    fn set_from(index: usize, key: &str, base: &str, value: &str) -> PropEdit {
        PropEdit::Set {
            index,
            key: key.into(),
            value: NewValue::Text(value.into()),
            base: Some(base.into()),
        }
    }

    /// PROP-03 (§20): a text edit made against a value the note no longer
    /// holds is refused, as a list edit is; one made against the value it
    /// holds goes in. A raw field's base is the value as written.
    #[test]
    fn a_text_edit_against_a_changed_value_is_stale() {
        let t = "---\na: new\nb:\nc: 'q'\nd: [x]\n---\n";
        assert_eq!(
            splice_for(t, &set_from(0, "a", "old", "typed")),
            Err(Refusal::Stale)
        );
        assert_eq!(
            applied(t, &set_from(0, "a", "new", "typed")),
            "---\na: typed\nb:\nc: 'q'\nd: [x]\n---\n"
        );
        // An empty field's base is nothing; a quoted value reads decoded,
        // and a raw field's base is as written.
        assert!(splice_for(t, &set_from(1, "b", "", "typed")).is_ok());
        assert_eq!(
            splice_for(t, &set_from(1, "b", "was", "typed")),
            Err(Refusal::Stale)
        );
        assert!(splice_for(t, &set_from(2, "c", "q", "typed")).is_ok());
        assert!(splice_for(t, &set_from(2, "c", "'q'", "typed")).is_ok());
        // A list is not a text field's value.
        assert_eq!(
            splice_for(t, &set_from(3, "d", "x", "typed")),
            Err(Refusal::Stale)
        );
        // An edit with no base (a click) is not checked.
        assert!(splice_for(t, &set(0, "a", "typed")).is_ok());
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
    fn a_tag_chip_edit_changes_only_the_item_it_touches() {
        let apply = |t: &str, base: &[&str], items: &[&str]| {
            let s = set_list(t, "tags", base, items).unwrap().unwrap();
            edit::apply(t, &s)
        };
        let t = "---\ntags: [a, \"#b\", 2024, \"[[My note]]\"]\n---\n";
        let shown = ["a", "b", "[[My", "note]]"];
        assert_eq!(
            apply(t, &shown, &["a", "b", "[[My", "note]]", "new"]),
            "---\ntags: [a, \"#b\", 2024, \"[[My note]]\", new]\n---\n"
        );
        let t = "---\ntags: [a b, c]\n---\n";
        assert_eq!(
            apply(t, &["a", "b", "c"], &["a", "c"]),
            "---\ntags: [a, c]\n---\n"
        );
        let t = "---\ntags: [a, \"#b\", c]\n---\n";
        assert_eq!(
            apply(t, &["a", "b", "c"], &["a", "c"]),
            "---\ntags: [a, c]\n---\n"
        );
    }

    #[test]
    fn tag_chip_edits_are_byte_exact_in_every_list_style() {
        let apply = |t: &str, base: &[&str], items: &[&str]| {
            let s = set_list(t, "tags", base, items).unwrap().unwrap();
            edit::apply(t, &s)
        };
        // A block list with a quoted item and a number; the comment after
        // it is outside the list.
        let t = "---\ntags:\n  - a\n  - \"#b\"\n  - 2024\n# after\n---\nBody\n";
        assert_eq!(
            apply(t, &["a", "b"], &["a", "b", "new"]),
            "---\ntags:\n  - a\n  - \"#b\"\n  - 2024\n  - new\n# after\n---\nBody\n"
        );
        assert_eq!(
            apply(t, &["a", "b"], &["a"]),
            "---\ntags:\n  - a\n  - 2024\n# after\n---\nBody\n"
        );
        // A comment inside the list makes it read-only: no chip edit.
        let t = "---\ntags:\n  - a  # note\n  - b\n---\nBody\n";
        assert!(set_list(t, "tags", &["a", "b"], &["a"]).is_err());
        // A flow list.
        let t = "---\ntags: [a,  \"#b\", 2024, \"c d\"]\n---\nBody\n";
        assert_eq!(
            apply(t, &["a", "b", "c", "d"], &["a", "b", "c", "d", "new"]),
            "---\ntags: [a,  \"#b\", 2024, \"c d\",  new]\n---\nBody\n"
        );
        assert_eq!(
            apply(t, &["a", "b", "c", "d"], &["a", "b", "d"]),
            "---\ntags: [a,  \"#b\", 2024, d]\n---\nBody\n"
        );
        // A scalar.
        let t = "---\ntags: a b\n---\nBody\n";
        assert_eq!(
            apply(t, &["a", "b"], &["a", "b", "new"]),
            "---\ntags:\n  - a b\n  - new\n---\nBody\n"
        );
        assert_eq!(
            apply(t, &["a", "b"], &["a"]),
            "---\ntags:\n  - a\n---\nBody\n"
        );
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

    fn add_edit(key: &str) -> PropEdit {
        PropEdit::Add {
            key: key.into(),
            ty: PropType::Text,
        }
    }

    #[test]
    fn the_first_property_makes_the_block_in_the_notes_line_ending() {
        assert_eq!(applied("Body\n", &add_edit("k")), "---\nk:\n---\nBody\n");
        assert_eq!(
            applied("one\r\ntwo\r\n", &add_edit("k")),
            "---\r\nk:\r\n---\r\none\r\ntwo\r\n"
        );
        // After a byte order mark, which stays first.
        assert_eq!(
            applied("\u{feff}Body\n", &add_edit("k")),
            "\u{feff}---\nk:\n---\nBody\n"
        );
        assert_eq!(applied("", &add_edit("k")), "---\nk:\n---\n");
    }

    #[test]
    fn a_new_property_goes_last_with_an_empty_value() {
        let t = "---\na: 1 # why\nb: [x]\n---\nBody\n";
        assert_eq!(
            applied(t, &add_edit("c")),
            "---\na: 1 # why\nb: [x]\nc:\n---\nBody\n"
        );
        let crlf = "---\r\na: 1\r\n---\r\n";
        assert_eq!(
            applied(crlf, &add_edit("c")),
            "---\r\na: 1\r\nc:\r\n---\r\n"
        );
    }

    #[test]
    fn adding_is_refused_for_a_taken_or_unusable_name_or_invalid_front_matter() {
        let t = "---\na: 1\n---\n";
        assert_eq!(
            splice_for(t, &add_edit("a")),
            Err(Refusal::Core(EditError::KeyTaken))
        );
        for bad in ["", "two\nlines", "<<"] {
            assert_eq!(
                splice_for(t, &add_edit(bad)),
                Err(Refusal::Core(EditError::BadInput)),
                "{bad:?}"
            );
        }
        // Front matter that isn't valid is never changed (PROP-06).
        assert_eq!(
            splice_for("---\na: [\n---\nBody\n", &add_edit("b")),
            Err(Refusal::Core(EditError::NotEditable))
        );
    }

    #[test]
    fn the_refusal_for_an_add_says_what_happened() {
        let e = add_edit("k");
        assert_eq!(
            refusal_text(&Refusal::Core(EditError::KeyTaken), &e),
            "This name is already taken"
        );
        assert_eq!(
            refusal_text(&Refusal::Core(EditError::BadInput), &e),
            "This name can’t be used for a property"
        );
        assert!(
            refusal_text(&Refusal::Core(EditError::NotEditable), &e)
                .starts_with("Burrow can’t add a property here")
        );
    }

    /// The vault's types file, as a block's `Lookup` reaches it.
    type Stored = Rc<RefCell<std::collections::HashMap<String, PropType>>>;

    /// A block showing `text`, whose types go to and come from `stored`, and
    /// whose edits go in when `applies` says so. `seen` says whether the
    /// window has read what `stored` holds: if not, it knows no types yet.
    /// `fails` names the writes (`set`, `undo`) a types file that can't be
    /// written fails.
    fn block_with_types(
        text: &str,
        stored: &Stored,
        seen: bool,
        applies: bool,
        fails: &'static [&'static str],
    ) -> (PropertiesBlock, Rc<Cell<usize>>) {
        let block = PropertiesBlock::new();
        block.show(&parse(text), &|_| None);
        let (s1, s2) = (stored.clone(), stored.clone());
        let fail = move |write: &str| -> Result<(), String> {
            if fails.contains(&write) {
                Err("The property type couldn’t be saved".into())
            } else {
                Ok(())
            }
        };
        block.set_lookup(Lookup {
            resolves: Box::new(|_| true),
            values: Box::new(|_| None),
            follow: Box::new(|_| {}),
            tag: Box::new(|_| {}),
            names: Box::new(Vec::new),
            stored_type: Box::new(move |key| s1.borrow().get(key).copied().filter(|_| seen)),
            set_type: Box::new(move |key, ty| {
                fail("set")?;
                let before = s2.borrow_mut().insert(key.to_string(), ty);
                if before == Some(ty) {
                    // Already so: nothing written, nothing to undo.
                    return Ok(None);
                }
                let (s, key) = (s2.clone(), key.to_string());
                Ok(Some(Box::new(move || {
                    fail("undo")?;
                    match before {
                        Some(ty) => s.borrow_mut().insert(key, ty),
                        None => s.borrow_mut().remove(&key),
                    };
                    Ok(())
                }) as TypeUndo))
            }),
            links: Source {
                notes: Box::new(|_| None),
                resolves: Box::new(|_| true),
                headings: Box::new(|_| None),
                create: Box::new(|_| None),
            },
        });
        let edits = Rc::new(Cell::new(0));
        let n = edits.clone();
        block.connect_edit(move |_| {
            n.set(n.get() + 1);
            applies
        });
        (block, edits)
    }

    /// PROP-03, PROP-04: an add core refuses (a name typed into the front
    /// matter, one too long, a note not loaded yet) leaves every note's
    /// type for that name as it was.
    fn a_refused_add_leaves_the_stored_types_alone() {
        let stored = Stored::default();
        let (block, edits) = block_with_types("---\na: 1\n---\n", &stored, true, false, &[]);
        block.add_property("b", PropType::Date).unwrap();
        assert_eq!(edits.get(), 1);
        assert_eq!(stored.borrow().get("b"), None);

        stored.borrow_mut().insert("b".into(), PropType::Number);
        block.add_property("b", PropType::Date).unwrap();
        assert_eq!(stored.borrow().get("b"), Some(&PropType::Number));
    }

    /// PROP-03, PROP-04: Obsidian has just stored the type and the window
    /// hasn't read it yet. The add stores it again, which writes nothing, so
    /// a refused add takes nothing away: the entry isn't this add's.
    fn a_refused_add_keeps_a_type_it_didnt_write() {
        let stored = Stored::default();
        stored.borrow_mut().insert("b".into(), PropType::Date);
        let (block, edits) = block_with_types("---\na: 1\n---\n", &stored, false, false, &[]);
        block.add_property("b", PropType::Date).unwrap();
        assert_eq!(edits.get(), 1);
        assert_eq!(stored.borrow().get("b"), Some(&PropType::Date));
    }

    /// A refused add whose type can't be put back says so, rather than
    /// leaving the vault's types changed without a word.
    fn a_type_that_cant_be_put_back_is_said() {
        let stored = Stored::default();
        let (block, _) = block_with_types("---\na: 1\n---\n", &stored, true, false, &["undo"]);
        let said = Rc::new(RefCell::new(Vec::new()));
        let s = said.clone();
        block.connect_notice(move |text| s.borrow_mut().push(text));
        block.add_property("b", PropType::Date).unwrap();
        assert_eq!(*said.borrow(), ["The property type couldn’t be saved"]);
    }

    /// PROP-04: an add that goes in stores the type chosen for it.
    fn an_add_that_goes_in_stores_its_type() {
        let stored = Stored::default();
        let (block, _) = block_with_types("---\na: 1\n---\n", &stored, true, true, &[]);
        block.add_property("b", PropType::Date).unwrap();
        assert_eq!(stored.borrow().get("b"), Some(&PropType::Date));
    }

    /// PROP-04: a type that can't be stored stops the add, and the popover
    /// is told why.
    fn a_type_that_cant_be_stored_stops_the_add() {
        let stored = Stored::default();
        let (block, edits) = block_with_types("---\na: 1\n---\n", &stored, true, true, &["set"]);
        assert_eq!(
            block.add_property("b", PropType::Date),
            Err("The property type couldn’t be saved".to_string())
        );
        assert_eq!(edits.get(), 0);
        assert!(stored.borrow().is_empty());
    }

    /// A block whose edits go where the window sends them: the splice
    /// against the note as it is now, then the note shown again.
    struct Note {
        block: PropertiesBlock,
        text: Rc<RefCell<String>>,
        /// One per refused edit: what the toast would be about.
        refused: Rc<RefCell<Vec<Refusal>>>,
    }

    fn note_block(text: &str) -> Note {
        let note = Note {
            block: PropertiesBlock::new(),
            text: Rc::new(RefCell::new(text.to_string())),
            refused: Rc::default(),
        };
        note.block.show(&parse(text), &|_| None);
        let (n, r, weak) = (
            note.text.clone(),
            note.refused.clone(),
            note.block.downgrade(),
        );
        note.block.connect_edit(move |edit| {
            let spliced = splice_for(&n.borrow(), &edit);
            match spliced {
                Ok(splice) => {
                    if let Some(splice) = splice {
                        let now = edit::apply(&n.borrow(), &splice);
                        *n.borrow_mut() = now;
                    }
                    if let Some(block) = weak.upgrade() {
                        block.show(&parse(&n.borrow()), &|_| None);
                    }
                    true
                }
                Err(refusal) => {
                    r.borrow_mut().push(refusal);
                    false
                }
            }
        });
        note
    }

    /// The entry in the row for `key`, found by its style class.
    fn entry_in(block: &PropertiesBlock, key: &str, class: &str) -> gtk::Entry {
        fn find(w: &gtk::Widget, class: &str) -> Option<gtk::Entry> {
            if let Some(e) = w.downcast_ref::<gtk::Entry>()
                && e.has_css_class(class)
            {
                return Some(e.clone());
            }
            let mut child = w.first_child();
            while let Some(c) = child {
                if let Some(found) = find(&c, class) {
                    return Some(found);
                }
                child = c.next_sibling();
            }
            None
        }
        let row = block.row_widget(key).expect("the row is shown");
        find(&row, class).expect("the row has the entry")
    }

    /// PROP-03 (§20): a text field that kept typed text while the note's
    /// value changed meanwhile doesn't overwrite the newer value. The edit
    /// is refused as stale, and the field shows the newer value, whether
    /// Enter or leaving committed it.
    fn a_text_edit_against_a_changed_value_is_refused() {
        for leave in [false, true] {
            let Note {
                block,
                text: note,
                refused,
            } = note_block("---\ntitle: one\n---\n");
            let entry = entry_in(&block, "title", "property-entry");
            entry.set_text("typed");
            // The note changes on disk while the field holds the typed text.
            let newer = "---\ntitle: two\n---\n";
            *note.borrow_mut() = newer.to_string();
            block.show(&parse(newer), &|_| None);
            assert_eq!(entry.text(), "typed", "typing stays (leave: {leave})");
            if leave {
                block.commit_pending();
            } else {
                entry.emit_activate();
            }
            assert_eq!(*refused.borrow(), [Refusal::Stale], "leave: {leave}");
            assert_eq!(*note.borrow(), newer, "leave: {leave}");
            assert_eq!(entry.text(), "two", "leave: {leave}");
            assert!(!entry.has_css_class("error"), "leave: {leave}");
            // The field is whole again: the next edit goes in.
            entry.set_text("three");
            entry.emit_activate();
            assert_eq!(*note.borrow(), "---\ntitle: three\n---\n");
            assert_eq!(refused.borrow().len(), 1);
        }
    }

    /// PROP-02 (§20), R3 ruling 13: a tag of only digits is never listed by
    /// the tag index, so the chips row refuses it before anything is sent:
    /// the entry is marked invalid ("A tag needs at least one letter") and
    /// keeps the text. A tag with a letter goes in.
    fn a_digit_only_tag_marks_the_chip_entry_invalid() {
        let Note {
            block,
            text: note,
            refused,
        } = note_block("---\ntags: [x]\n---\n");
        let entry = entry_in(&block, "tags", "chip-entry");
        entry.set_text("2024");
        entry.emit_activate();
        assert!(entry.has_css_class("error"));
        assert_eq!(entry.text(), "2024");
        assert_eq!(*note.borrow(), "---\ntags: [x]\n---\n");
        assert!(refused.borrow().is_empty(), "nothing was sent");
        // Typing on puts it right.
        entry.set_text("2024a");
        assert!(!entry.has_css_class("error"));
        entry.emit_activate();
        assert!(!entry.has_css_class("error"));
        assert_eq!(entry.text(), "");
        assert_eq!(*note.borrow(), "---\ntags: [x, 2024a]\n---\n");
    }

    /// The block's widgets need GTK and libadwaita initialised: these run
    /// from the crate's one GTK test (`widgets_with_a_display` in `main.rs`).
    pub(crate) fn with_display() {
        a_digit_only_tag_marks_the_chip_entry_invalid();
        a_text_edit_against_a_changed_value_is_refused();
        a_refused_add_leaves_the_stored_types_alone();
        a_refused_add_keeps_a_type_it_didnt_write();
        a_type_that_cant_be_put_back_is_said();
        an_add_that_goes_in_stores_its_type();
        a_type_that_cant_be_stored_stops_the_add();
    }
}
