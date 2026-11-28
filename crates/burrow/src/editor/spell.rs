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
//!   Preferences switch is milestone 8, so libspelling's own "Check
//!   Spelling" item is left out of the menu.

use crate::settings;
use burrow_core::markdown::Style;
use libspelling::prelude::*;
use relm4::gtk::{self, gio, glib};
use std::cell::RefCell;

/// The tag name libspelling skips (`NO_SPELL_CHECK_TAG` in its adapter).
pub const NO_SPELL_CHECK: &str = "gtksourceview:context-classes:no-spell-check";

/// The action group name libspelling's menu items use.
const GROUP: &str = "spelling";

/// The action behind libspelling's "Check Spelling" item, which Burrow
/// leaves out: checking follows the `spell-check` setting (M8 adds its
/// switch).
const ENABLED_ACTION: &str = "spelling.enabled";

thread_local! {
    /// The app's one checker, made on first use (main thread only).
    static CHECKER: RefCell<Option<libspelling::Checker>> = const { RefCell::new(None) };
}

/// The saved language to start in: `saved` if its dictionary is installed.
/// `None` leaves libspelling's default, the system language.
pub fn start_language(saved: Option<&str>, installed: impl Fn(&str) -> bool) -> Option<&str> {
    saved.filter(|code| installed(code))
}

/// Whether a libspelling menu item with this action stays in Burrow's menu.
pub fn keeps_item(action: Option<&str>) -> bool {
    action != Some(ENABLED_ACTION)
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

/// The `![[…]]` embeds on one line, as byte ranges (ED-22): their targets
/// are file and note names. An unclosed `![[` is not an embed.
pub fn embeds(line: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = line[from..].find("![[") {
        let start = from + i;
        let Some(j) = line[start + 3..].find("]]") else {
            break;
        };
        let end = start + 3 + j + 2;
        out.push((start, end));
        from = end;
    }
    out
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
                if let Some(code) =
                    start_language(saved.as_deref(), |code| provider.supports_language(code))
                {
                    checker.set_language(code);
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

/// libspelling's menu without its "Check Spelling" item. Its model is one
/// section holding the menu; the items are copied with their links, so the
/// suggestions section and the language list stay libspelling's live ones.
fn burrow_menu(spelling: &gio::MenuModel) -> gio::Menu {
    let items = gio::Menu::new();
    if let Some(inner) = spelling.item_link(0, gio::MENU_LINK_SECTION) {
        for i in 0..inner.n_items() {
            let action = inner
                .item_attribute_value(i, gio::MENU_ATTRIBUTE_ACTION, Some(glib::VariantTy::STRING))
                .and_then(|v| v.str().map(String::from));
            if keeps_item(action.as_deref()) {
                items.append_item(&gio::MenuItem::from_model(&inner, i));
            }
        }
    }
    let top = gio::Menu::new();
    top.append_section(None, &items);
    top
}

/// One note's spell check.
pub struct Spell {
    adapter: libspelling::TextBufferAdapter,
    checker: libspelling::Checker,
    language: Option<glib::SignalHandlerId>,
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
        view.insert_action_group(GROUP, Some(&adapter));
        settings
            .bind("spell-check", &adapter, "enabled")
            .flags(gio::SettingsBindFlags::GET)
            .build();
        // libspelling re-checks only the note whose menu chose a language;
        // the checker is shared, so every other note re-checks too.
        let a = adapter.downgrade();
        let language = checker.connect_language_notify(move |_| {
            if let Some(a) = a.upgrade() {
                a.invalidate_all();
            }
        });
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
        }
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_in_the_saved_language_only_if_installed() {
        let installed = |c: &str| c == "en_US" || c == "de_DE";
        assert_eq!(start_language(Some("de_DE"), installed), Some("de_DE"));
        assert_eq!(start_language(Some("fr_FR"), installed), None);
        assert_eq!(start_language(None, installed), None);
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
    fn finds_embeds_on_a_line() {
        assert_eq!(
            embeds("see ![[Note]] and ![[a.png|200]]."),
            [(4, 13), (18, 32)]
        );
        assert_eq!(embeds("[[Note]] is a link, not an embed"), []);
        assert_eq!(embeds("an unclosed ![[Note"), []);
        assert_eq!(embeds("café ![[Ünï]]"), [(6, 16)]);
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
