//! Spell check (spec ED-22), with libspelling's `TextBufferAdapter`.
//!
//! - **G2 audit** (libspelling 0.4.11, 2026-11-28, `docs/editor-notes.md`):
//!   the adapter, its engine and its menu work on buffer iterators and a
//!   `GMenuModel`; the library calls no `gtk_text_view_*` function. The
//!   menu corrects the word at the *cursor*. libspelling's own sample moves
//!   the cursor to a right-click with `gtk_text_view_get_iter_at_location`,
//!   the aborting API (§6.1 G2), so Burrow moves it with its own hit-test
//!   instead (`LiveView::iter_at_point`).
//! - **What is checked:** prose, including a wikilink's alias. Code,
//!   URLs, wikilink targets, `![[…]]` embeds, tags, front matter and every
//!   syntax marker, hidden or shown, carry the tag libspelling skips
//!   (`Tags::no_spell`, applied by the restyle; §20).
//! - **The underline** is drawn by `LiveView`: libspelling's tag is left
//!   without a style, because an underline would make GTK re-measure every
//!   line a result touches (PERF-01).
//! - **Language** (§20, "Decided while planning milestone 7"): one checker
//!   for the whole app, so the language chosen in any note's menu is used by
//!   every note and window. It starts in the system language and the choice
//!   is remembered in the `spell-language` setting.
//! - **On and off:** the `spell-check` setting, followed live. Its
//!   Preferences switch turns it off, so libspelling's own "Check Spelling"
//!   item is left out of the menu.
//! - **Re-checking the whole note** (a language change, turning checking
//!   on or off, Add to Dictionary, Ignore) goes through `Recheck`, which
//!   first drops the results of a check still running (libspelling 0.4.11
//!   would apply them after the re-check started).
//! - **Words with an apostrophe** ("doesn't", "should've") are checked
//!   whole, straight or curly, where libspelling and GTK's word boundaries
//!   can split them (`check_run_ends`).

use super::{Inner, LiveEditor};
use crate::settings;
use burrow_core::markdown::Style;
use libspelling::prelude::*;
use relm4::gtk::{self, gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The tag name libspelling skips (`NO_SPELL_CHECK_TAG` in its adapter).
pub const NO_SPELL_CHECK: &str = "gtksourceview:context-classes:no-spell-check";

/// The action group name libspelling's menu items use.
const GROUP: &str = "spelling";

/// Burrow's action group for the menu items that re-check the note, in
/// place of libspelling's (`own_action`).
const OWN_GROUP: &str = "spell";

/// The action behind libspelling's "Check Spelling" item, which Burrow
/// leaves out: checking follows the `spell-check` setting (Preferences has the
/// switch).
const ENABLED_ACTION: &str = "spelling.enabled";

thread_local! {
    /// The app's one checker, made on first use (main thread only).
    static CHECKER: RefCell<Option<libspelling::Checker>> = const { RefCell::new(None) };
}

/// The language a note's spell check starts in (ED-22, §20): the saved one
/// if its dictionary is installed; else the system language `system` if it
/// has one; else an installed dictionary of the same language (`en_AU` →
/// `en_US`, the plain one before a variant like `en_US-large`, then by
/// name); else `None`, leaving libspelling's default.
pub fn start_language(
    saved: Option<&str>,
    system: Option<&str>,
    installed: &[String],
) -> Option<String> {
    let has = |code: &str| installed.iter().any(|c| c == code);
    if let Some(code) = saved.filter(|c| has(c)) {
        return Some(code.to_string());
    }
    let system = system?;
    if has(system) {
        return Some(system.to_string());
    }
    let language = |code: &str| {
        code.split(['_', '-', '@', '.'])
            .next()
            .unwrap_or("")
            .to_string()
    };
    let want = language(system);
    let mut same: Vec<&String> = installed
        .iter()
        .filter(|c| !want.is_empty() && language(c) == want)
        .collect();
    same.sort_by_key(|c| (c.contains('-') || c.contains('@'), c.as_str()));
    same.first().map(|c| (*c).clone())
}

/// Whether a libspelling menu item with this action stays in Burrow's menu.
pub fn keeps_item(action: Option<&str>) -> bool {
    action != Some(ENABLED_ACTION)
}

/// The action in Burrow's `spell` group that a libspelling menu item with
/// this action uses instead, if any: Add to Dictionary and Ignore re-check
/// the note, so they go through `Recheck`. The rest stay libspelling's.
pub fn own_action(action: &str) -> Option<&'static str> {
    match action {
        "spelling.add" => Some("spell.add"),
        "spelling.ignore" => Some("spell.ignore"),
        _ => None,
    }
}

/// Whether text in `style` is skipped (ED-22): code, front matter and tags.
/// The restyle also skips syntax markers, bare URLs, a plain `[[Note]]`'s
/// target and `![[…]]` embeds; a wikilink's alias is checked (§20).
pub fn unchecked_style(style: Style) -> bool {
    matches!(
        style,
        Style::InlineCode | Style::CodeBlock | Style::FrontMatter | Style::Tag
    )
}

/// The shared checker. The first call sets its language from `settings`,
/// and from then on a language chosen from a menu is saved there.
fn checker(settings: &gio::Settings) -> libspelling::Checker {
    CHECKER.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(|| {
                libspelling::init();
                let checker = libspelling::Checker::default();
                let provider = checker.provider();
                let saved = settings::spell_language(settings);
                let list = provider.list_languages();
                let installed: Vec<String> = (0..list.n_items())
                    .filter_map(|i| list.item(i).and_downcast::<libspelling::Language>())
                    .filter_map(|l| l.code().map(String::from))
                    .collect();
                let system = provider.default_code();
                if let Some(code) = start_language(saved.as_deref(), system.as_deref(), &installed)
                {
                    checker.set_language(&code);
                }
                let s = settings.clone();
                checker.connect_language_notify(move |c| {
                    if let Some(code) = c.language() {
                        settings::remember_spell_language(&s, &code);
                    }
                });
                checker
            })
            .clone()
    })
}

/// libspelling's menu without its "Check Spelling" item, with Add to
/// Dictionary and Ignore on Burrow's actions (`own_action`). Its model is
/// one section holding the menu; the items are copied with their links, so
/// the suggestions section and the language list stay libspelling's live
/// ones.
fn burrow_menu(spelling: &gio::MenuModel) -> gio::Menu {
    let items = gio::Menu::new();
    if let Some(inner) = spelling.item_link(0, gio::MENU_LINK_SECTION) {
        for i in 0..inner.n_items() {
            let action = inner
                .item_attribute_value(i, gio::MENU_ATTRIBUTE_ACTION, Some(glib::VariantTy::STRING))
                .and_then(|v| v.str().map(String::from));
            if keeps_item(action.as_deref()) {
                let item = gio::MenuItem::from_model(&inner, i);
                if let Some(own) = action.as_deref().and_then(own_action) {
                    item.set_action_and_target_value(Some(own), None);
                }
                items.append_item(&item);
            }
        }
    }
    let top = gio::Menu::new();
    top.append_section(None, &items);
    top
}

/// What throws away the results of the check libspelling is running on
/// `buffer` now (ED-22). Make it after the adapter: it relies on
/// libspelling's `remove-tag` handler running before its own.
///
/// libspelling 0.4.11 checks on a worker thread. `invalidate_all` forgets
/// the running check but doesn't stop it, and its results still land when
/// it finishes: after a language change, that text keeps the old
/// language's underlines and counts as checked, so it is never checked in
/// the new language. libspelling does drop a running check's results for
/// text invalidated while it runs, which a change to its no-spell-check tag
/// does. So this tells libspelling the tag is removed from the whole note,
/// then stops the removal: nothing changes but that the running check's
/// results are dropped. (libspelling's main branch ignores a superseded
/// check since b4e1fe04, after 0.4.11; there this is one more re-check.)
fn discard_running(buffer: &sourceview5::Buffer) -> Rc<dyn Fn()> {
    let stopping = Rc::new(Cell::new(false));
    let s = stopping.clone();
    buffer.connect_remove_tag(move |b, tag, _, _| {
        if s.get() && tag.name().as_deref() == Some(NO_SPELL_CHECK) {
            b.stop_signal_emission_by_name("remove-tag");
        }
    });
    let b = buffer.downgrade();
    Rc::new(move || {
        let Some(b) = b.upgrade() else {
            return;
        };
        let Some(tag) = b.tag_table().lookup(NO_SPELL_CHECK) else {
            return;
        };
        stopping.set(true);
        b.remove_tag(&tag, &b.start_iter(), &b.end_iter());
        stopping.set(false);
    })
}

/// Checks the word libspelling leaves out at the end of a run (ED-22).
///
/// libspelling 0.4.11's check never checks a run's last word (its word
/// scan stops one character before the run's end), yet clears its tag from
/// the whole run and counts it as checked. A run it re-checks (around the
/// word a cursor move leaves or enters, or an edit) is extended to the end
/// of the next word, so that word loses its underline until it is next
/// edited; and the note's last word, with no line break after it, is never
/// checked at all (§20). So each time libspelling clears its tag from text
/// ending exactly at the end of a word, that word is checked here once the
/// main loop is idle, and underlined if it's wrong, as libspelling would:
/// not in text it skips, at the cursor, or with checking off. Marks keep
/// the words in place across an edit in between.
///
/// A word with an apostrophe between letters ("doesn't") is one word
/// here (`word_at_end`), and libspelling checks some of them in parts: it
/// underlines "ve" in "should've". So when it underlines part of such a
/// word, the whole word is checked here the same way, and its underline
/// cleared if the word is right.
fn check_run_ends(
    buffer: &sourceview5::Buffer,
    adapter: &libspelling::TextBufferAdapter,
    checker: &libspelling::Checker,
) {
    let Some(tag) = adapter.tag() else {
        return;
    };
    let pending: Rc<RefCell<Vec<(gtk::TextMark, gtk::TextMark)>>> = Rc::default();
    let queued = Rc::new(Cell::new(false));
    let check = {
        let (pending, queued, tag) = (pending.clone(), queued.clone(), tag.clone());
        let (a, c) = (adapter.downgrade(), checker.downgrade());
        move |b: &sourceview5::Buffer| {
            queued.set(false);
            let words: Vec<_> = pending
                .take()
                .into_iter()
                .map(|(ms, me)| {
                    let word = (b.iter_at_mark(&ms), b.iter_at_mark(&me));
                    b.delete_mark(&ms);
                    b.delete_mark(&me);
                    word
                })
                .collect();
            let (Some(a), Some(c)) = (a.upgrade(), c.upgrade()) else {
                return;
            };
            let skip = b.tag_table().lookup(NO_SPELL_CHECK);
            let cursor = b.iter_at_mark(&b.get_insert()).offset();
            for (s, e) in words {
                let one_word = e.ends_word() && word_at_end(&e) == (s, e);
                let skipped = skip.as_ref().is_some_and(|t| {
                    let mut i = s;
                    s.has_tag(t) || (i.forward_to_tag_toggle(Some(t)) && i < e)
                });
                let at_cursor = s.offset() <= cursor && e.offset() >= cursor;
                if !a.is_enabled() || !one_word || skipped || at_cursor {
                    continue;
                }
                let mut i = s;
                let tagged = s.has_tag(&tag) || (i.forward_to_tag_toggle(Some(&tag)) && i < e);
                if !c.check_word(&b.slice(&s, &e, true)) {
                    b.apply_tag(&tag, &s, &e);
                } else if tagged {
                    b.remove_tag(&tag, &s, &e);
                }
            }
        }
    };
    let queue = move |b: &sourceview5::Buffer, (s, e): (gtk::TextIter, gtk::TextIter)| {
        pending.borrow_mut().push((
            b.create_mark(None, &s, false),
            b.create_mark(None, &e, true),
        ));
        if !queued.replace(true) {
            let (b, check) = (b.downgrade(), check.clone());
            glib::idle_add_local_once(move || {
                if let Some(b) = b.upgrade() {
                    check(&b);
                }
            });
        }
    };
    let a = adapter.downgrade();
    {
        let (a, tag, queue) = (a.clone(), tag.clone(), queue.clone());
        buffer.connect_closure(
            "apply-tag",
            true,
            glib::closure_local!(move |b: sourceview5::Buffer,
                                       t: gtk::TextTag,
                                       s: gtk::TextIter,
                                       e: gtk::TextIter| {
                let (s, e) = if s <= e { (s, e) } else { (e, s) };
                if t != tag || !e.ends_word() || !a.upgrade().is_some_and(|a| a.is_enabled()) {
                    return;
                }
                let word = word_at_end(&e);
                if word != (s, e) {
                    queue(&b, word);
                }
            }),
        );
    }
    buffer.connect_closure(
        "remove-tag",
        true,
        glib::closure_local!(move |b: sourceview5::Buffer,
                                   t: gtk::TextTag,
                                   s: gtk::TextIter,
                                   e: gtk::TextIter| {
            let e = if s <= e { e } else { s };
            if t != tag || !e.ends_word() || !a.upgrade().is_some_and(|a| a.is_enabled()) {
                return;
            }
            queue(&b, word_at_end(&e));
        }),
    );
}

/// The word that ends at `e`, a word end: the letters on either side of
/// an apostrophe between letters ("doesn't") are one word, as libspelling
/// checks them, where GTK's word boundaries stop at a straight one.
fn word_at_end(e: &gtk::TextIter) -> (gtk::TextIter, gtk::TextIter) {
    let apostrophe = |c: char| c == '\'' || c == '\u{2019}';
    let mut end = *e;
    loop {
        let mut next = end;
        if !apostrophe(end.char()) || !next.forward_char() || !next.char().is_alphanumeric() {
            break;
        }
        // `forward_word_end` returns false on reaching the end of the
        // note, where the last word ends.
        next.forward_word_end();
        end = next;
    }
    let mut start = *e;
    start.backward_word_start();
    loop {
        let mut before = start;
        if !before.backward_char() || !apostrophe(before.char()) {
            break;
        }
        let mut letter = before;
        if !letter.backward_char() || !letter.char().is_alphanumeric() {
            break;
        }
        before.backward_word_start();
        start = before;
    }
    (start, end)
}

/// What makes libspelling check a whole note again (ED-22). Each of its
/// re-checks (`invalidate_all`, inside a language change, turning
/// checking on or off, Add to Dictionary and Ignore) forgets the running
/// check, whose results then land after the re-check starts. So Burrow
/// starts every one of them through `run`, which drops those results first
/// (`discard_running`).
#[derive(Clone)]
struct Recheck {
    adapter: glib::WeakRef<libspelling::TextBufferAdapter>,
    discard: Rc<dyn Fn()>,
}

impl Recheck {
    /// Do `f`, which makes libspelling re-check the whole note, after
    /// dropping the results of the check it is running.
    fn run(&self, f: impl FnOnce(&libspelling::TextBufferAdapter)) {
        if let Some(a) = self.adapter.upgrade() {
            (self.discard)();
            f(&a);
        }
    }

    /// Check the whole note again.
    fn all(&self) {
        self.run(|a| a.invalidate_all());
    }

    /// Turn checking on or off.
    fn set_enabled(&self, on: bool) {
        if let Some(a) = self.adapter.upgrade()
            && a.is_enabled() != on
        {
            self.run(|a| a.set_enabled(on));
        }
    }
}

/// Burrow's Add to Dictionary and Ignore (`own_action`): libspelling's
/// actions through `recheck`, enabled while libspelling's are.
fn own_actions(
    adapter: &libspelling::TextBufferAdapter,
    recheck: &Recheck,
) -> gio::SimpleActionGroup {
    let group = gio::SimpleActionGroup::new();
    for name in ["add", "ignore"] {
        let action = gio::SimpleAction::new(name, None);
        let r = recheck.clone();
        action.connect_activate(move |_, _| r.run(|a| a.activate_action(name, None)));
        let w = action.downgrade();
        adapter.connect_action_enabled_changed(Some(name), move |_, _, on| {
            if let Some(a) = w.upgrade() {
                a.set_enabled(on);
            }
        });
        action.set_enabled(adapter.is_action_enabled(name));
        group.add_action(&action);
    }
    group
}

/// One note's spell check.
pub struct Spell {
    adapter: libspelling::TextBufferAdapter,
    checker: libspelling::Checker,
    language: Option<glib::SignalHandlerId>,
    settings: gio::Settings,
    enabled: Option<glib::SignalHandlerId>,
    #[cfg(feature = "dev")]
    recheck: Recheck,
}

impl Spell {
    /// Check `buffer`, shown in `view`, while the `spell-check` setting is
    /// on. The menu is in `view`'s right-click menu while checking is on and
    /// the note can be edited (a correction is an edit).
    pub fn new(
        buffer: &sourceview5::Buffer,
        view: &gtk::TextView,
        settings: &gio::Settings,
    ) -> Self {
        let checker = checker(settings);
        let adapter = libspelling::TextBufferAdapter::new(buffer, &checker);
        check_run_ends(buffer, &adapter, &checker);
        let recheck = Recheck {
            adapter: adapter.downgrade(),
            discard: discard_running(buffer),
        };
        view.insert_action_group(GROUP, Some(&adapter));
        view.insert_action_group(OWN_GROUP, Some(&own_actions(&adapter, &recheck)));
        // Connected before the first read: GSettings signals a change only
        // to a key read since.
        let r = recheck.clone();
        let enabled = settings.connect_changed(Some("spell-check"), move |s, key| {
            r.set_enabled(s.boolean(key));
        });
        adapter.set_enabled(settings.boolean("spell-check"));
        // libspelling re-checks only the note whose menu chose a language;
        // the checker is shared, so every other note re-checks too. This
        // runs before libspelling's own re-check, so a check still running
        // in the old language is discarded first.
        let r = recheck.clone();
        let language = checker.connect_language_notify(move |_| r.all());
        let menu = burrow_menu(&adapter.menu_model());
        let sync = {
            let (a, v) = (adapter.downgrade(), view.downgrade());
            move || {
                if let (Some(a), Some(v)) = (a.upgrade(), v.upgrade()) {
                    let on = a.is_enabled() && v.is_editable();
                    v.set_extra_menu(on.then_some(&menu));
                }
            }
        };
        sync();
        let s = sync.clone();
        adapter.connect_enabled_notify(move |_| s());
        view.connect_editable_notify(move |_| sync());
        Self {
            adapter,
            checker,
            language: Some(language),
            settings: settings.clone(),
            enabled: Some(enabled),
            #[cfg(feature = "dev")]
            recheck,
        }
    }

    /// Check the whole note again, dropping the results of a check still
    /// running (what a language change does; for the fidelity checks).
    #[cfg(feature = "dev")]
    pub fn recheck(&self) {
        self.recheck.all();
    }

    /// Turn checking on or off, as the `spell-check` setting does (for the
    /// fidelity checks).
    #[cfg(feature = "dev")]
    pub fn set_enabled(&self, on: bool) {
        self.recheck.set_enabled(on);
    }

    /// Whether checking is on (the `spell-check` setting).
    pub fn enabled(&self) -> bool {
        self.adapter.is_enabled()
    }

    /// The adapter, for a caller that mustn't hold this across GTK calls.
    pub fn adapter(&self) -> libspelling::TextBufferAdapter {
        self.adapter.clone()
    }

    /// libspelling's misspelling tag, stripped of its style (ED-22): its
    /// underline would make GTK re-measure every line a result touches, so
    /// `LiveView` draws the underline instead, in the theme's error colour
    /// (THEME-01). libspelling sets the style at creation and again on a
    /// style scheme change, which the editor (no scheme) never has.
    pub fn plain_tag(&self) -> Option<gtk::TextTag> {
        let tag = self.adapter.tag()?;
        // Stays stripped only because the buffer never has a style scheme
        // (THEME-01, §20): libspelling restyles the tag on a scheme change.
        tag.set_property("underline-set", false);
        tag.set_property("underline-rgba-set", false);
        Some(tag)
    }
}

impl Drop for Spell {
    fn drop(&mut self) {
        if let Some(h) = self.language.take() {
            self.checker.disconnect(h);
        }
        if let Some(h) = self.enabled.take() {
            self.settings.disconnect(h);
        }
    }
}

impl LiveEditor {
    /// ED-22: check spelling while the `spell-check` setting is on, in the
    /// app's language (`spell-language`). The app calls this once per
    /// editor; a plain, too-large note has no editor and no checking.
    pub fn enable_spell_check(&self, settings: &gtk::gio::Settings) {
        if self.inner.spell.borrow().is_some() {
            return;
        }
        let view: &gtk::TextView = self.inner.view.upcast_ref();
        let s = Spell::new(&self.inner.buffer, view, settings);
        let tag = s.plain_tag();
        // The view draws the misspellings and keeps them between frames: a
        // change to its tag redraws, and any tag change or edit (which can
        // move text) makes it draw them afresh.
        for remove in [false, true] {
            let (t, v) = (tag.clone(), self.inner.view.downgrade());
            let changed = move |tg: &gtk::TextTag| {
                if let Some(v) = v.upgrade() {
                    v.spell_changed();
                    if t.as_ref() == Some(tg) {
                        v.queue_draw();
                    }
                }
            };
            if remove {
                self.inner
                    .buffer
                    .connect_remove_tag(move |_, tg, _, _| changed(tg));
            } else {
                self.inner
                    .buffer
                    .connect_apply_tag(move |_, tg, _, _| changed(tg));
            }
        }
        let v = self.inner.view.downgrade();
        self.inner.buffer.connect_changed(move |_| {
            if let Some(v) = v.upgrade() {
                v.spell_changed();
            }
        });
        self.inner.view.set_spell_tag(tag);
        *self.inner.spell.borrow_mut() = Some(s);
    }
}

impl Inner {
    /// ED-22: before the right-click menu opens, put the cursor on the
    /// character under the pointer (Burrow's own hit-test, §6.1 G2) and
    /// have libspelling look up that word's suggestions. A selection is
    /// left alone, for the menu's Cut and Copy; so is everything while
    /// checking is off or the note can't be edited (there's no spelling
    /// menu then). The press holds back the reveal the cursor move causes
    /// until its release (ED-04), whatever order GTK runs the press
    /// controllers in.
    pub(super) fn spell_at_point(&self, x: f64, y: f64) {
        let Some(adapter) = self
            .spell
            .borrow()
            .as_ref()
            .filter(|s| s.enabled())
            .map(|s| s.adapter())
        else {
            return;
        };
        if self.buffer.has_selection() || !self.view.is_editable() {
            return;
        }
        let (bx, by) =
            self.view
                .window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        // No shown character there: the old cursor's suggestions would be
        // for a word elsewhere, so look none up.
        let Some(it) = self.view.iter_at_point(bx, by) else {
            return;
        };
        if !self.state.borrow().pointer_down {
            self.set_pointer_down(true);
        }
        self.buffer.place_cursor(&it);
        adapter.update_corrections();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(c: &[&str]) -> Vec<String> {
        c.iter().map(|c| c.to_string()).collect()
    }

    #[test]
    fn starts_in_the_saved_language_only_if_installed() {
        let installed = codes(&["en_US", "de_DE"]);
        let go = |saved, system| start_language(saved, system, &installed);
        assert_eq!(go(Some("de_DE"), None).as_deref(), Some("de_DE"));
        // Saved but not installed, and no system language: libspelling's.
        assert_eq!(go(Some("fr_FR"), None), None);
        assert_eq!(go(None, None), None);
        // The saved language wins over the system's.
        assert_eq!(go(Some("de_DE"), Some("en_US")).as_deref(), Some("de_DE"));
    }

    #[test]
    fn with_nothing_saved_starts_in_the_system_language_or_its_nearest() {
        // en_AU locale, only en_US and en_US-large installed.
        let ben = codes(&["en_US-large", "en_US"]);
        assert_eq!(
            start_language(None, Some("en_AU"), &ben).as_deref(),
            Some("en_US")
        );
        // The system language itself, when it is installed.
        let more = codes(&["en_US", "en_AU", "de_DE"]);
        assert_eq!(
            start_language(None, Some("en_AU"), &more).as_deref(),
            Some("en_AU")
        );
        // A saved language that is gone falls back the same way.
        assert_eq!(
            start_language(Some("fr_FR"), Some("en_AU"), &ben).as_deref(),
            Some("en_US")
        );
        // Only variants of the language: the first by name.
        let variants = codes(&["en_US-large", "en_GB-large"]);
        assert_eq!(
            start_language(None, Some("en_AU"), &variants).as_deref(),
            Some("en_GB-large")
        );
        // No dictionary of that language: none.
        assert_eq!(start_language(None, Some("fr_FR"), &ben), None);
        assert_eq!(start_language(None, Some(""), &ben), None);
    }

    #[test]
    fn code_tags_and_front_matter_are_unchecked() {
        for s in [
            Style::InlineCode,
            Style::CodeBlock,
            Style::FrontMatter,
            Style::Tag,
        ] {
            assert!(unchecked_style(s), "{s:?}");
        }
        for s in [
            // An alias is prose; the restyle skips a plain link's target.
            Style::WikiLink,
            Style::Heading(1),
            Style::Strong,
            Style::Emph,
            Style::Link,
            Style::Quote,
            Style::TaskDone,
        ] {
            assert!(!unchecked_style(s), "{s:?}");
        }
    }

    #[test]
    fn add_and_ignore_use_burrows_actions() {
        assert_eq!(own_action("spelling.add"), Some("spell.add"));
        assert_eq!(own_action("spelling.ignore"), Some("spell.ignore"));
        for a in ["spelling.correct", "spelling.language", "spelling.enabled"] {
            assert_eq!(own_action(a), None, "{a}");
        }
    }

    #[test]
    fn the_menu_leaves_out_check_spelling_only() {
        assert!(!keeps_item(Some("spelling.enabled")));
        for a in ["spelling.add", "spelling.ignore", "spelling.correct"] {
            assert!(keeps_item(Some(a)));
        }
        // Sections and submenus (the suggestions, the language list).
        assert!(keeps_item(None));
    }
}
