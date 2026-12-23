//! The spell check fidelity checks (spec ED-22, TEST-02), run by
//! `--fidelity` after the others.
//!
//! - Only prose is underlined: a misspelling in inline code, a code block, a
//!   bare URL, a Markdown link's URL, a wikilink, a tag and front matter
//!   isn't, while one in bold text is.
//! - Every hidden letter and digit carries the no-spell-check tag (on the note
//!   under test, r1.md in the strict run).
//! - §6.1 G2: the right-click hit-test sweeps every few pixels of the
//!   visible lines in several cursor states and never lands on hidden text;
//!   a right-click on a misspelling puts the cursor in it and fills the
//!   menu's suggestions.
//! - The menu: in the view's right-click menu while checking is on and the
//!   note can be edited; libspelling's "Check Spelling" item left out.
//! - The language: chosen from the menu's action, it is the one a new
//!   editor starts with (one checker for the app, §20).
//! - A word with an apostrophe in it is checked whole.

use super::harness::{Report, pump};
use crate::editor::{LiveEditor, view};
use burrow_core::markdown::{ElementKind, Pos};
use libspelling::prelude::*;
use relm4::gtk::{self, gio, glib};

/// A note with the same misspelling ("wrod", "mispelt") in every kind of
/// text ED-22 names.
const NOTE: &str = "---
titel: mispelt wrod
---
Prose with a mispelt wrod in it, and **wrod** in bold.

Some `mispelt wrod` code, and a [mispelt link](https://example.com/wrodd) and
https://example.com/mispelt as a bare URL.

A wikilink to [[Mispelt Wrod]], one with [[Mispelt Wrod|a mispelt alias]] and a tag #mispelt.

Embeds ![[Mispelt Wrod]] and ![[wrodd.png]] here.

```
mispelt wrod in a code block
```
";

/// The misspelling the Ignore check ignores, in place of "wrod" (no other
/// check uses it).
const IGNORED: &str = "ignorwrod";

/// The `n`th (0-based) occurrence of `needle` in the buffer, hidden text
/// included.
fn find(ed: &LiveEditor, needle: &str, n: usize) -> Option<gtk::TextIter> {
    let mut it = ed.buffer().start_iter();
    let mut seen = 0;
    while let Some((s, e)) = it.forward_search(needle, gtk::TextSearchFlags::empty(), None) {
        if seen == n {
            return Some(s);
        }
        seen += 1;
        it = e;
    }
    None
}

/// Whether the `n`th `needle` starts under the misspelling tag.
fn underlined(ed: &LiveEditor, tag: &gtk::TextTag, needle: &str, n: usize) -> Option<bool> {
    find(ed, needle, n).map(|it| {
        let mut mid = it;
        mid.forward_char();
        it.has_tag(tag) || mid.has_tag(tag)
    })
}

/// The suggestions libspelling's menu holds now.
fn suggestions(adapter: &libspelling::TextBufferAdapter) -> i32 {
    adapter
        .menu_model()
        .item_link(0, gio::MENU_LINK_SECTION)
        .and_then(|m| m.item_link(0, gio::MENU_LINK_SECTION))
        .map(|c| c.n_items())
        .unwrap_or(0)
}

/// Every action named in a menu model, submenus and sections included.
fn actions(m: &gio::MenuModel, out: &mut Vec<String>) {
    for i in 0..m.n_items() {
        if let Some(a) = m
            .item_attribute_value(i, gio::MENU_ATTRIBUTE_ACTION, Some(glib::VariantTy::STRING))
            .and_then(|v| v.str().map(String::from))
        {
            out.push(a);
        }
        for link in [gio::MENU_LINK_SECTION, gio::MENU_LINK_SUBMENU] {
            if let Some(sub) = m.item_link(i, link) {
                actions(&sub, out);
            }
        }
    }
}

/// Wait for libspelling's checking (a worker thread, then idles) to
/// settle on `needle` being underlined. Up to 15 s: re-checking a long note
/// after a language change can take several seconds on a slow CI runner.
fn wait_underlined(ed: &LiveEditor, tag: &gtk::TextTag, needle: &str, n: usize) -> bool {
    for _ in 0..150 {
        pump(100);
        if underlined(ed, tag, needle, n) == Some(true) {
            pump(300);
            return true;
        }
    }
    false
}

pub fn run(ed: &LiveEditor, original: &str, r: &mut Report) {
    let Some(adapter) = ed.spell_adapter() else {
        r.check("spell check is set up (ED-22)", false, || {
            "the editor has no spell check adapter".into()
        });
        return;
    };
    r.check(
        "spell check is on by default (ED-22)",
        adapter.is_enabled(),
        || "the adapter is disabled".into(),
    );
    let provider = libspelling::Provider::default();
    let installed = provider.supports_language("en_US");
    r.check("the en_US dictionary is installed", installed, || {
        "enchant has no en_US dictionary (tools/xvfb/Containerfile)".into()
    });
    if !installed {
        return;
    }
    adapter.set_language("en_US");
    ed.load(NOTE);
    ed.drain_restyle();
    let Some(tag) = adapter.tag() else {
        r.check("libspelling made its tag", false, || "no tag".into());
        return;
    };
    let checked = wait_underlined(ed, &tag, "mispelt", 1);
    r.check(
        "a misspelling in prose is underlined (ED-22)",
        checked,
        || "\"mispelt\" in the first paragraph has no underline after 4 s".into(),
    );
    let expect = [
        ("in front matter", "mispelt", 0, false),
        ("in prose", "wrod", 1, true),
        ("in bold, beside its markers", "wrod", 2, true),
        ("in inline code", "mispelt", 2, false),
        ("in a Markdown link's text", "mispelt", 3, true),
        ("in a Markdown link's URL", "wrodd", 0, false),
        ("in a bare URL", "mispelt", 4, false),
        (
            "in a plain wikilink (its target shows)",
            "Mispelt",
            0,
            false,
        ),
        ("in an aliased wikilink's target", "Mispelt", 1, false),
        ("in a wikilink's alias", "mispelt", 5, true),
        ("in a tag", "mispelt", 6, false),
        ("in a note embed", "Mispelt", 2, false),
        ("in an image embed", "wrodd", 1, false),
        ("in a code block", "mispelt", 7, false),
    ];
    for (place, needle, n, want) in expect {
        let got = underlined(ed, &tag, needle, n);
        let verb = if want { "underlined" } else { "not underlined" };
        r.check(
            &format!("a misspelling {place} is {verb} (ED-22)"),
            got == Some(want),
            || format!("{needle} #{n}: {got:?}"),
        );
    }
    // The view draws the underline; the tag has no style of its own, so
    // its changes never make GTK re-measure lines (PERF-01).
    ed.view().scroll_to_pos(Pos::new(0, 0), 0.0);
    pump(300);
    let drawn = ed.view().misspellings_shown().len();
    let plain: bool = tag.property("underline-set");
    r.check(
        "misspellings are drawn by the view, and the tag has no underline",
        drawn > 0 && !plain,
        || format!("{drawn} drawn, underline-set {plain}"),
    );
    cursor_move(ed, &tag, r);
    edit_before(ed, &tag, r);
    last_word(ed, &tag, r);
    contractions(ed, &tag, r);
    right_click_suggests(ed, &adapter, r);
    menu(ed, &adapter, r);
    language(ed, &adapter, &tag, r);
    rechecks_drop_running_checks(r);
    ed.load(original);
    ed.drain_restyle();
    hidden_is_unchecked(ed, r);
    hit_test_sweep(ed, r);
    adapter.set_language("en_US");
}

/// A right-click on a misspelling moves the cursor into it and the menu
/// offers suggestions; with a selection the cursor stays.
fn right_click_suggests(ed: &LiveEditor, adapter: &libspelling::TextBufferAdapter, r: &mut Report) {
    let Some(word) = find(ed, "wrod", 1) else {
        return;
    };
    ed.place_cursor(ed.first_body_pos());
    ed.view().scroll_to_pos(Pos::new(word.line(), 0), 0.0);
    pump(300);
    let mut mid = word;
    mid.forward_chars(2);
    let rect = ed.view().pos_rect(&mid);
    let (x, y) = ed.view().buffer_to_window_coords(
        gtk::TextWindowType::Widget,
        rect.x() + 1,
        rect.y() + rect.height() / 2,
    );
    ed.spell_right_click(x as f64, y as f64);
    ed.set_pointer_down(false);
    let at = ed.buffer().iter_at_mark(&ed.buffer().get_insert());
    let inside = at.line() == word.line()
        && at.line_offset() >= word.line_offset()
        && at.line_offset() <= word.line_offset() + 4;
    r.check(
        "a right-click puts the cursor in the word under the pointer (ED-22, G2)",
        inside,
        || {
            format!(
                "cursor at {}:{}, word at {}:{}",
                at.line(),
                at.line_offset(),
                word.line(),
                word.line_offset()
            )
        },
    );
    let n = suggestions(adapter);
    r.check("the menu offers suggestions for it", n > 0, || {
        "no suggestions".into()
    });
    // ED-04: the press holds back the reveal its cursor move causes: a
    // right-click into bold text leaves the `**` hidden until the release.
    if let Some(bold) = find(ed, "wrod", 2) {
        ed.place_cursor(ed.first_body_pos());
        ed.drain_restyle();
        let mut mid = bold;
        mid.forward_chars(2);
        let rect = ed.view().pos_rect(&mid);
        let (x, y) = ed.view().buffer_to_window_coords(
            gtk::TextWindowType::Widget,
            rect.x() + 1,
            rect.y() + rect.height() / 2,
        );
        let star = |ed: &LiveEditor| {
            let mut it = find(ed, "**wrod", 0).expect("bold");
            it.forward_char();
            view::is_hidden(&it)
        };
        ed.spell_right_click(x as f64, y as f64);
        ed.drain_restyle();
        let held = star(ed);
        ed.set_pointer_down(false);
        ed.drain_restyle();
        let shown = !star(ed);
        r.check(
            "a right-click's reveal waits for the release (ED-04)",
            held && shown,
            || format!("hidden while held {held}, shown after release {shown}"),
        );
    }
    // Left of the text, the line's first word is taken, not the old cursor's.
    ed.place_cursor(ed.first_body_pos());
    let (_, ly) = ed.view().buffer_to_window_coords(
        gtk::TextWindowType::Widget,
        0,
        rect.y() + rect.height() / 2,
    );
    ed.spell_right_click(1.0, ly as f64);
    ed.set_pointer_down(false);
    let at = ed.buffer().iter_at_mark(&ed.buffer().get_insert());
    r.check(
        "a right-click left of the text takes the line's first character",
        at.line() == word.line() && at.line_offset() == 0,
        || format!("cursor at {}:{}", at.line(), at.line_offset()),
    );
    // A note that can't be edited keeps its cursor (it has no menu).
    ed.place_cursor(ed.first_body_pos());
    let before = ed.buffer().iter_at_mark(&ed.buffer().get_insert()).offset();
    ed.view().set_editable(false);
    ed.spell_right_click(x as f64, y as f64);
    ed.set_pointer_down(false);
    ed.view().set_editable(true);
    let after = ed.buffer().iter_at_mark(&ed.buffer().get_insert()).offset();
    r.check(
        "a right-click in a note that can't be edited keeps the cursor",
        before == after,
        || format!("cursor moved from {before} to {after}"),
    );
    // A selection is left for the menu's Cut and Copy.
    let mut end = word;
    end.forward_chars(4);
    ed.buffer().select_range(&word, &end);
    ed.spell_right_click(5.0, 5.0);
    r.check(
        "a right-click keeps a selection",
        ed.buffer().has_selection(),
        || "the selection was dropped".into(),
    );
    ed.place_cursor(ed.first_body_pos());
}

/// The menu is in the view's menu while checking is on and the note can
/// be edited, without libspelling's "Check Spelling".
fn menu(ed: &LiveEditor, adapter: &libspelling::TextBufferAdapter, r: &mut Report) {
    let view = ed.view();
    let mut acts = Vec::new();
    if let Some(m) = view.extra_menu() {
        actions(&m, &mut acts);
    }
    let has = |a: &str| acts.iter().any(|x| x == a);
    r.check(
        "the right-click menu has Add to Dictionary, Ignore and the languages (ED-22)",
        has("spell.add") && has("spell.ignore") && has("spelling.language"),
        || format!("actions {acts:?}"),
    );
    r.check(
        "the right-click menu leaves out Check Spelling (its switch is in Preferences)",
        !has("spelling.enabled"),
        || format!("actions {acts:?}"),
    );
    view.set_editable(false);
    let read_only = view.extra_menu().is_none();
    view.set_editable(true);
    r.check(
        "a note that can't be edited has no spelling menu",
        read_only,
        || "the menu stayed".into(),
    );
    ed.spell_set_enabled(false);
    let off = view.extra_menu().is_none() && !adapter.is_enabled();
    ed.spell_set_enabled(true);
    r.check(
        "with spell check off there is no spelling menu",
        off,
        || "the menu stayed".into(),
    );
    r.check(
        "the menu comes back when checking is on again",
        view.extra_menu().is_some(),
        || "no menu".into(),
    );
}

/// The misspelled runs in the buffer, as `line:column"text"`.
fn misspelled(ed: &LiveEditor, tag: &gtk::TextTag) -> String {
    let mut out = Vec::new();
    let mut it = ed.buffer().start_iter();
    while it.forward_to_tag_toggle(Some(tag)) {
        if it.starts_tag(Some(tag)) {
            let mut end = it;
            end.forward_to_tag_toggle(Some(tag));
            let text = ed.buffer().text(&it, &end, true);
            out.push(format!("{}:{}{text:?}", it.line(), it.line_offset()));
            it = end;
        }
    }
    out.join(" ")
}

/// Start a check of the whole note and run the main loop until it's on its
/// worker thread; the sleep lets the worker finish, so its result is
/// waiting for the main loop. Whatever re-checks the note next must drop
/// it (`editor::spell::discard_running`). Returns whether it was still
/// running, as "mispelt" (#1, prose) not yet underlined again shows.
fn check_in_flight(ed: &LiveEditor, tag: &gtk::TextTag) -> bool {
    ed.spell_recheck();
    let ctx = glib::MainContext::default();
    while ctx.pending() {
        ctx.iteration(false);
    }
    let running = underlined(ed, tag, "mispelt", 1) == Some(false);
    std::thread::sleep(std::time::Duration::from_millis(50));
    running
}

/// A cursor move keeps the underline of the misspelling after the
/// cursor's word. libspelling re-checks the word the cursor moves into
/// with a run that ends at the end of the next word, and never checks a
/// run's last word (`editor::spell::check_run_ends`).
fn cursor_move(ed: &LiveEditor, tag: &gtk::TextTag, r: &mut Report) {
    let Some(a) = find(ed, "a mispelt", 0) else {
        return;
    };
    let Some(word) = find(ed, "mispelt", 1) else {
        return;
    };
    ed.place_cursor(ed.first_body_pos());
    pump(400);
    let before = underlined(ed, tag, "mispelt", 1);
    let cleared = after_recheck(ed, tag, &word, || ed.buffer().place_cursor(&a));
    let after = underlined(ed, tag, "mispelt", 1);
    r.check(
        "a cursor move keeps the next misspelling's underline (ED-22)",
        before == Some(true) && cleared && after == Some(true),
        || {
            format!(
                "\"mispelt\" underlined before {before:?}, re-checked {cleared}, after \
                 {after:?}; underlined: {}",
                misspelled(ed, tag)
            )
        },
    );
    ed.place_cursor(ed.first_body_pos());
    pump(400);
}

/// Do `f`, then wait until libspelling has re-checked a run over `word`
/// (it clears its tag from each run it checks) and settled. Returns
/// whether that re-check came.
fn after_recheck(
    ed: &LiveEditor,
    tag: &gtk::TextTag,
    word: &gtk::TextIter,
    f: impl FnOnce(),
) -> bool {
    let mark = ed.buffer().create_mark(None, word, true);
    let cleared = std::rc::Rc::new(std::cell::Cell::new(false));
    let (c, t, m) = (cleared.clone(), tag.clone(), mark.clone());
    let handler = ed.buffer().connect_remove_tag(move |b, tg, s, e| {
        let at = b.iter_at_mark(&m).offset();
        if tg == &t && s.offset() <= at && e.offset() > at {
            c.set(true);
        }
    });
    f();
    for _ in 0..50 {
        pump(100);
        if cleared.get() {
            break;
        }
    }
    pump(300);
    ed.buffer().disconnect(handler);
    ed.buffer().delete_mark(&mark);
    cleared.get()
}

/// Typing before a misspelling keeps its underline: libspelling re-checks
/// the typed text with a run that ends at the end of the next word, which
/// it never checks (`editor::spell::check_run_ends`). The text goes in away
/// from the cursor, so only the edit re-checks it (`cursor_move` covers the
/// cursor).
fn edit_before(ed: &LiveEditor, tag: &gtk::TextTag, r: &mut Report) {
    ed.load(NOTE);
    ed.drain_restyle();
    ed.place_cursor(ed.first_body_pos());
    let settled = wait_underlined(ed, tag, "mispelt", 1);
    let (Some(mut a), Some(word)) = (find(ed, "a mispelt", 0), find(ed, "mispelt", 1)) else {
        return;
    };
    let before = underlined(ed, tag, "mispelt", 1);
    // "a" becomes "an".
    a.forward_char();
    let cleared = after_recheck(ed, tag, &word, || {
        let b = ed.buffer();
        b.begin_user_action();
        b.insert(&mut a, "n");
        b.end_user_action();
    });
    let after = underlined(ed, tag, "mispelt", 1);
    r.check(
        "typing before a misspelling keeps its underline (ED-22)",
        settled && before == Some(true) && cleared && after == Some(true),
        || {
            format!(
                "\"mispelt\" underlined before {before:?}, re-checked {cleared}, after \
                 {after:?}; underlined: {}",
                misspelled(ed, tag)
            )
        },
    );
}

/// A word with an apostrophe in it ("doesn't") is checked whole, with a
/// straight apostrophe as with a curly one, at a run's end too
/// (`editor::spell::check_run_ends`), the note's last word included.
fn contractions(ed: &LiveEditor, tag: &gtk::TextTag, r: &mut Report) {
    ed.load(
        "It doesn't work, it doesn\u{2019}t work, I can't and should've.\n\
         A doesnn't and a mispelt, and they won't",
    );
    ed.drain_restyle();
    ed.place_cursor(ed.first_body_pos());
    let settled = wait_underlined(ed, tag, "mispelt", 0);
    // Let the idle re-check of the last word land.
    pump(300);
    let got = misspelled(ed, tag);
    r.check(
        "a word with an apostrophe is checked whole (ED-22)",
        settled && got == "1:2\"doesnn't\" 1:17\"mispelt\"",
        || format!("underlined: {got} (settled {settled})"),
    );
    ed.load(NOTE);
    ed.drain_restyle();
}

/// A misspelling at the very end of a note, with no line break after it,
/// is underlined (§20): libspelling never checks a note's last word
/// (`editor::spell::check_run_ends`). Not at the cursor, as anywhere else.
fn last_word(ed: &LiveEditor, tag: &gtk::TextTag, r: &mut Report) {
    ed.load("Prose to end with, see you tomorow");
    ed.drain_restyle();
    ed.place_cursor(ed.first_body_pos());
    let shown = wait_underlined(ed, tag, "tomorow", 0);
    r.check(
        "a misspelling at the end of a note with no final line break is underlined (ED-22)",
        shown,
        || {
            format!(
                "\"tomorow\" not underlined; underlined: {}",
                misspelled(ed, tag)
            )
        },
    );
    // Typing at the end leaves the word at the cursor alone until the
    // cursor leaves it.
    ed.buffer().place_cursor(&ed.buffer().end_iter());
    super::harness::type_text(ed, " agian");
    let mut agian = ed.buffer().end_iter();
    agian.backward_chars(5);
    let typing = after_recheck(ed, tag, &agian, || {});
    let at_cursor = underlined(ed, tag, "agian", 0);
    ed.place_cursor(ed.first_body_pos());
    let left = wait_underlined(ed, tag, "agian", 0);
    r.check(
        "the last word is underlined only once the cursor leaves it (ED-22)",
        typing && at_cursor == Some(false) && left,
        || {
            format!(
                "\"agian\" underlined at the cursor {at_cursor:?} (re-checked {typing}), \
                 after the cursor left {left}; underlined: {}",
                misspelled(ed, tag)
            )
        },
    );
    ed.load(NOTE);
    ed.drain_restyle();
    ed.place_cursor(ed.first_body_pos());
    wait_underlined(ed, tag, "mispelt", 1);
}

/// Whether every misspelled run is one whole word.
fn whole_words(ed: &LiveEditor, tag: &gtk::TextTag) -> bool {
    let mut it = ed.buffer().start_iter();
    while it.forward_to_tag_toggle(Some(tag)) {
        if it.starts_tag(Some(tag)) {
            let mut end = it;
            end.forward_to_tag_toggle(Some(tag));
            let mut word = it;
            if !it.starts_word() || !word.forward_word_end() || word != end {
                return false;
            }
            it = end;
        }
    }
    true
}

/// Choosing a language from the menu's action switches this note and is
/// the language a new editor starts in. The switch comes while a check in
/// the old language is still running, whose results must not land
/// (`editor::spell::discard_running`).
fn language(
    ed: &LiveEditor,
    adapter: &libspelling::TextBufferAdapter,
    tag: &gtk::TextTag,
    r: &mut Report,
) {
    let provider = libspelling::Provider::default();
    if !provider.supports_language("de_DE") {
        r.check("the de_DE dictionary is installed", false, || {
            "enchant has no de_DE dictionary (tools/xvfb/Containerfile)".into()
        });
        return;
    }
    let running = check_in_flight(ed, tag);
    if !running {
        r.note("the English check had landed before German was chosen");
    }
    ed.view()
        .activate_action("spelling.language", Some(&"de_DE".to_variant()))
        .ok();
    // "with" is English: wrong in German ("Prose" is German too).
    let switched = wait_underlined(ed, tag, "with", 0);
    r.check(
        "choosing German from the menu re-checks the note in German",
        adapter.language().as_deref() == Some("de_DE") && switched,
        || {
            format!(
                "language {:?}, \"with\" underlined {switched}, English check \
                 running at the switch {running}, underlined: {}",
                adapter.language(),
                misspelled(ed, tag)
            )
        },
    );
    let other = LiveEditor::new(std::path::PathBuf::new());
    other.enable_spell_check(&crate::settings::in_memory());
    let lang = other.spell_adapter().and_then(|a| a.language());
    r.check(
        "a new note starts in the chosen language (one checker, §20)",
        lang.as_deref() == Some("de_DE"),
        || format!("{lang:?}"),
    );
    ed.view()
        .activate_action("spelling.language", Some(&"en_US".to_variant()))
        .ok();
    pump(300);
}

/// Turning checking off and on, and Ignore, drop the results of a check
/// still running (`editor::spell::Recheck`): otherwise they land after the
/// re-check starts and that text counts as checked. Each runs on its own
/// editor, with its own settings. Add to Dictionary takes the same path;
/// it isn't run here because it writes the personal dictionary.
fn rechecks_drop_running_checks(r: &mut Report) {
    let settings = crate::settings::in_memory();
    let ed = LiveEditor::new(std::path::PathBuf::new());
    ed.enable_spell_check(&settings);
    let Some(adapter) = ed.spell_adapter() else {
        return;
    };
    adapter.set_language("en_US");
    let Some(tag) = adapter.tag() else {
        return;
    };
    let start = |ed: &LiveEditor, note: &str, word: &str| {
        ed.load(note);
        ed.drain_restyle();
        wait_underlined(ed, &tag, word, 2)
    };
    // Off, an edit, on: the old check's results would land on text that
    // has moved since.
    let ready = start(&ed, NOTE, "wrod");
    let running = check_in_flight(&ed, &tag);
    settings.set_boolean("spell-check", false).ok();
    if let Some(mut at) = find(&ed, "Prose", 0) {
        ed.buffer().insert(&mut at, "The ");
    }
    settings.set_boolean("spell-check", true).ok();
    let landed = wait_underlined(&ed, &tag, "mispelt", 1);
    let runs = misspelled(&ed, &tag);
    let whole = whole_words(&ed, &tag);
    r.check(
        "turning spell check off and on drops a check still running (ED-22)",
        ready && adapter.is_enabled() && landed && whole,
        || {
            format!(
                "on {}, re-checked {landed}, check running at the switch {running}, \
                 underlined: {runs}",
                adapter.is_enabled()
            )
        },
    );
    // Ignore the word with the cursor in its first one: the bold one must
    // lose its underline too. The word is ignored for the rest of the run
    // (the checker is the app's; libspelling can't un-ignore), so it is
    // one no other check uses.
    let note = NOTE.replace("wrod", IGNORED);
    let ready = start(&ed, &note, IGNORED);
    if let Some(mut w) = find(&ed, IGNORED, 1) {
        w.forward_chars(2);
        ed.buffer().place_cursor(&w);
    }
    pump(400);
    let mut acts = Vec::new();
    if let Some(m) = ed.view().extra_menu() {
        actions(&m, &mut acts);
    }
    let ignore = acts.into_iter().find(|a| a.ends_with(".ignore"));
    let running = check_in_flight(&ed, &tag);
    if let Some(a) = &ignore {
        ed.view().activate_action(a, None).ok();
    }
    let landed = wait_underlined(&ed, &tag, "mispelt", 1);
    let bold = underlined(&ed, &tag, IGNORED, 2);
    r.check(
        "Ignore drops a check still running (ED-22)",
        ready && ignore.is_some() && landed && bold == Some(false),
        || {
            format!(
                "action {ignore:?}, re-checked {landed}, bold {IGNORED:?} underlined {bold:?}, \
                 check running at the action {running}, underlined: {}",
                misspelled(&ed, &tag)
            )
        },
    );
}

/// Every hidden letter and digit is skipped by spell check.
fn hidden_is_unchecked(ed: &LiveEditor, r: &mut Report) {
    let table = ed.buffer().tag_table();
    let Some(no_spell) = table.lookup(crate::editor::spell::NO_SPELL_CHECK) else {
        r.check("the no-spell-check tag exists", false, || "missing".into());
        return;
    };
    let (mut hidden, mut bad) = (0, Vec::new());
    let mut it = ed.buffer().start_iter();
    while !it.is_end() {
        // Hidden punctuation that starts a skipped range is left to the
        // checker (it holds no words; see `Inner::spell_skip`).
        if it.char().is_alphanumeric() && view::is_hidden(&it) {
            hidden += 1;
            if !it.has_tag(&no_spell) && bad.len() < 5 {
                bad.push((it.line(), it.line_offset(), it.char()));
            }
        }
        it.forward_char();
    }
    let name = "every hidden letter and digit has the no-spell-check tag (ED-22)";
    if hidden == 0 {
        r.skip(name, "the note hides no letters or digits");
        return;
    }
    r.check(name, bad.is_empty(), || {
        format!("{hidden} hidden, first without the tag {bad:?}")
    });
}

/// §6.1 G2: the right-click hit-test never returns hidden text, and the
/// right-click path survives on every probed pixel of lines with hidden
/// markers, in tables, headings and callouts.
fn hit_test_sweep(ed: &LiveEditor, r: &mut Report) {
    let first_of = |kind: ElementKind| {
        ed.with_model(|m| {
            m.elements
                .iter()
                .find(|e| e.kind == kind)
                .map(|e| e.range.start.line)
        })
    };
    let states = [
        ("cursor at the start", Some(ed.first_body_pos()), false),
        (
            "cursor on a heading",
            first_of(ElementKind::Heading).map(|l| Pos::new(l, 3)),
            false,
        ),
        (
            "cursor in a table",
            first_of(ElementKind::Table).map(|l| Pos::new(l, 2)),
            false,
        ),
        (
            "cursor in a callout",
            first_of(ElementKind::Callout).map(|l| Pos::new(l, 3)),
            false,
        ),
        ("raw mode", Some(ed.first_body_pos()), true),
    ];
    for (name, at, raw) in states {
        let Some(at) = at else {
            r.skip(
                &format!("right-click hit-test sweep ({name})"),
                "no such element",
            );
            continue;
        };
        ed.set_raw(raw);
        ed.place_cursor(at);
        ed.view().scroll_to_pos(Pos::new(at.line, 0), 0.0);
        pump(200);
        ed.drain_restyle();
        let view = ed.view();
        let (first, last) = view.visible_lines();
        let width = view.width();
        let (mut found, mut probes, mut on_hidden) = (0u64, 0u64, 0u64);
        for line in first..=last {
            let (y0, h) = view.line_yrange(&view.iter_at(Pos::new(line, 0)));
            for y in (y0..y0 + h).step_by(2) {
                for x in (0..width).step_by(7) {
                    probes += 1;
                    if let Some(it) = view.iter_at_point(x, y) {
                        found += 1;
                        if view::is_hidden(&it) {
                            on_hidden += 1;
                        }
                    }
                }
            }
        }
        r.check(
            &format!("right-click hit-test sweep never lands on hidden text ({name}, G2)"),
            found > 0 && on_hidden == 0,
            || format!("{probes} probes, {found} found, {on_hidden} on hidden text"),
        );
        // The whole right-click path, cursor move and suggestions, on a
        // coarser grid of each visible line.
        for line in first..=last {
            let (y0, h) = view.line_yrange(&view.iter_at(Pos::new(line, 0)));
            let (_, wy) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, y0 + h / 2);
            for x in (0..width).step_by(60) {
                ed.set_pointer_down(true);
                ed.spell_right_click(x as f64, wy as f64);
                ed.set_pointer_down(false);
                ed.place_cursor(at);
            }
        }
        r.check(
            &format!("the right-click path survives every visible line ({name}, G2)"),
            true,
            String::new,
        );
    }
    ed.set_raw(false);
}
