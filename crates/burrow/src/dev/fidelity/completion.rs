use crate::dev::harness::{Report, pump};
use crate::editor::LiveEditor;
use burrow_core::markdown::Pos;
use relm4::gtk;
use sourceview5::prelude::*;

/// ED-16: wikilink autocomplete, driven by key events on a stub vault: `[[`
/// closes the link and opens the popover, the arrow keys and Enter choose,
/// `|` and `#` move on to the alias and the headings, "Create note" makes a
/// note, `]]` steps over the closer, Backspace removes the pair, Esc leaves
/// the text, code gets no pairs, and each choice is one undo step.
pub(super) fn completion(ed: &LiveEditor, original: &str, r: &mut Report) {
    use crate::editor::complete::{Notes, Source, Suggestion};
    use gtk::gdk::{Key, ModifierType as Mods};
    use std::cell::RefCell;
    use std::rc::Rc;

    let note = |label: &str, detail: &str, insert: &str, alias: Option<&str>| Suggestion {
        label: label.into(),
        positions: vec![0, 1, 2],
        detail: detail.into(),
        insert: insert.into(),
        alias: alias.map(String::from),
    };
    let made: Rc<RefCell<Vec<String>>> = Rc::default();
    let made2 = made.clone();
    ed.set_completion(Source {
        notes: Box::new(move |q| {
            let mut items = vec![
                note("Network notes", "Homelab", "Network notes", None),
                note("Network printer", "Work", "Network printer", None),
            ];
            if q.to_lowercase().starts_with("nic") {
                items = vec![note("Nick", "Aliased · Notes", "Aliased", Some("Nick"))];
            }
            Some(Notes {
                items,
                create: (!q.trim().is_empty()).then(|| q.trim().to_string()),
            })
        }),
        resolves: Box::new(|t| t == "Network notes"),
        headings: Box::new(|t| {
            (t == "Network notes").then(|| vec!["Setup".to_string(), "Wifi".to_string()])
        }),
        create: Box::new(move |t| {
            made2.borrow_mut().push(t.to_string());
            Some(t.to_string())
        }),
    });
    let b = ed.buffer().clone();
    let press = |k: Key| ed.complete_key(k, Mods::empty());
    let fresh = |text: &str| {
        ed.load(text);
        let end = ed.view().iter_at(Pos::new(0, i32::MAX));
        b.place_cursor(&end);
        ed.reparse_now();
        pump(20);
    };
    let rows = || ed.completion_rows();
    let text = || ed.text();

    // `[[` pairs, opens, and lists the notes then "Create note".
    fresh("See ");
    ed.type_text("[[Net");
    let shown = rows();
    r.check(
        "completion: [[ closes the link and opens the list",
        text() == "See [[Net]]"
            && shown.as_ref().is_some_and(|(v, at)| {
                *at == 0
                    && v.len() == 3
                    && v[0].starts_with("Network notes")
                    && v[2] == "Create note “Net”"
            }),
        || format!("text {:?}, rows {shown:?}", text()),
    );
    // The popover is on screen next to the cursor, and keeps the focus off.
    let pop = ed.completion_popover();
    r.check(
        "completion: the popover is up and never takes focus",
        pop.is_visible() && !pop.is_focusable(),
        || "the popover isn't visible".into(),
    );

    // Down, Down, Up: the selection moves and wraps.
    press(Key::Down);
    press(Key::Down);
    let at = rows().map(|(_, a)| a);
    press(Key::Down);
    let wrapped = rows().map(|(_, a)| a);
    r.check(
        "completion: arrow keys move the selection and wrap",
        at == Some(2) && wrapped == Some(0),
        || format!("at {at:?}, after wrap {wrapped:?}"),
    );
    press(Key::Down);
    ed.flush_completion();
    // Enter inserts the second result, the cursor lands after `]]`, one undo.
    let took = press(Key::Return);
    let cursor = b.iter_at_mark(&b.get_insert()).line_index();
    r.check(
        "completion: Enter inserts the target and moves past ]]",
        took && text() == "See [[Network printer]]" && cursor == 23 && rows().is_none(),
        || format!("text {:?}, cursor {cursor}", text()),
    );
    b.undo();
    r.check(
        "completion: a choice is one undo step",
        text() == "See [[Net]]",
        || format!("after one undo: {:?}", text()),
    );

    // The keypad's Enter and ISO_Enter are Enter.
    let mut entered = Vec::new();
    for key in [Key::KP_Enter, Key::ISO_Enter] {
        fresh("See ");
        ed.type_text("[[Net");
        ed.flush_completion();
        entered.push((press(key), text(), rows().is_none()));
    }
    r.check(
        "completion: keypad Enter and ISO_Enter insert the target as Enter does",
        entered
            .iter()
            .all(|(took, t, closed)| *took && t == "See [[Network notes]]" && *closed),
        || format!("{entered:?}"),
    );

    // Tab fills the target in and stays in the link with the list open
    // (ED-16); `#` then lists the headings, and Enter
    // finishes. Each Tab is one undo step.
    let cursor = || b.iter_at_mark(&b.get_insert()).line_index();
    fresh("See ");
    ed.type_text("[[Net");
    let took = press(Key::Tab);
    ed.flush_completion();
    let tabbed = (text(), cursor(), rows().is_some());
    b.undo();
    let undone = text();
    b.redo();
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 19)));
    ed.flush_completion();
    ed.type_text("#");
    let heads = rows();
    r.check(
        "completion: Tab fills the target in, stays in the link, and # follows",
        took && tabbed == ("See [[Network notes]]".to_string(), 19, true)
            && undone == "See [[Net]]"
            && text() == "See [[Network notes#]]"
            && heads
                .as_ref()
                .is_some_and(|(v, _)| v == &["Setup".to_string(), "Wifi".to_string()]),
        || {
            format!(
                "tab {tabbed:?}, undone {undone:?}, then {:?} {heads:?}",
                text()
            )
        },
    );
    press(Key::Tab);
    ed.flush_completion();
    let heading_tab = (text(), cursor());
    press(Key::Return);
    r.check(
        "completion: Tab fills a heading, then Enter steps past ]]",
        heading_tab == ("See [[Network notes#Setup]]".to_string(), 25)
            && text() == "See [[Network notes#Setup]]"
            && cursor() == 27
            && rows().is_none(),
        || format!("tab {heading_tab:?}, enter {:?} at {}", text(), cursor()),
    );
    fresh("");
    ed.type_text("[[nic");
    press(Key::Tab);
    ed.flush_completion();
    let alias_tab = (text(), cursor());
    fresh("");
    ed.type_text("[[Brand new");
    press(Key::Up);
    let create_tab = press(Key::Tab);
    ed.flush_completion();
    r.check(
        "completion: Tab on an alias fills Target|alias; on Create it leaves the text",
        alias_tab == ("[[Aliased|Nick]]".to_string(), 14)
            && create_tab
            && text() == "[[Brand new]]"
            && made.borrow().is_empty(),
        || format!("alias {alias_tab:?}, create {:?}", text()),
    );

    // Esc leaves the text as it is.
    fresh("See ");
    ed.type_text("[[Net");
    let esc = press(Key::Escape);
    r.check(
        "completion: Esc closes and leaves the text",
        esc && text() == "See [[Net]]" && rows().is_none(),
        || format!("esc {:?}", text()),
    );
    ed.type_text("x");
    r.check(
        "completion: typing after Esc doesn't reopen it",
        rows().is_none(),
        || "the list came back".into(),
    );

    // An alias result writes `[[Target|alias]]`.
    fresh("");
    ed.type_text("[[nic");
    press(Key::Return);
    r.check(
        "completion: an alias result writes [[Target|alias]]",
        text() == "[[Aliased|Nick]]",
        || format!("text {:?}", text()),
    );

    // `|` completes the selected target and moves on to the alias.
    fresh("");
    ed.type_text("[[Net|");
    let piped = text();
    let closed = rows().is_none();
    ed.type_text("my");
    r.check(
        "completion: | completes the target and moves to the alias",
        piped == "[[Network notes|]]" && closed && text() == "[[Network notes|my]]",
        || format!("text {piped:?}, closed {closed}"),
    );

    // `#` after a target lists its headings; choosing one writes it.
    fresh("");
    ed.type_text("[[Net#");
    let headings = rows();
    r.check(
        "completion: # lists the note's headings",
        text() == "[[Network notes#]]"
            && headings
                .as_ref()
                .is_some_and(|(v, _)| v == &["Setup".to_string(), "Wifi".to_string()]),
        || format!("text {:?}, rows {headings:?}", text()),
    );
    ed.type_text("wi");
    press(Key::Return);
    r.check(
        "completion: a heading is written as [[Target#Heading]]",
        text() == "[[Network notes#Wifi]]",
        || format!("text {:?}", text()),
    );

    // Create note: makes it, then writes the link.
    fresh("");
    ed.type_text("[[Brand new");
    press(Key::Up);
    let at_create = rows().map(|(_, a)| a);
    press(Key::Return);
    r.check(
        "completion: Create note makes the note and links it",
        at_create == Some(2)
            && text() == "[[Brand new]]"
            && *made.borrow() == ["Brand new".to_string()],
        || {
            format!(
                "text {:?}, made {:?}, at {at_create:?}",
                text(),
                made.borrow()
            )
        },
    );

    // `]]` over the closer, Backspace after `[[`, no pairs in code.
    fresh("");
    ed.type_text("[[abc]]");
    r.check(
        "completion: typing ]] steps over the closer",
        text() == "[[abc]]" && rows().is_none(),
        || format!("text {:?}", text()),
    );
    fresh("x ");
    ed.type_text("[[");
    press(Key::BackSpace);
    r.check(
        "completion: Backspace after [[ removes both pairs",
        text() == "x " && rows().is_none(),
        || format!("text {:?}", text()),
    );
    fresh("`a b`");
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 3)));
    ed.type_text("[[");
    let in_code = text();
    fresh("```\ncode\n```\n");
    b.place_cursor(&ed.view().iter_at(Pos::new(1, 2)));
    ed.type_text("[[");
    r.check(
        "completion: no pairs or list in inline code or a code block",
        in_code == "`a [[b`" && text() == "```\nco[[de\n```\n" && rows().is_none(),
        || format!("inline {in_code:?}, block {:?}", text()),
    );

    // `]` steps over only the `]]` this session added (ED-16).
    fresh("see [[a]] ");
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 6)));
    ed.type_text("]");
    let old = text();
    fresh("x ");
    ed.type_text("[[Net");
    press(Key::Escape);
    ed.type_text("]]");
    r.check(
        "completion: ] doesn't step over a closer that isn't this session's",
        old == "see [[]a]] " && text() == "x [[Net]]]]",
        || format!("existing {old:?}, after Esc {:?}", text()),
    );

    // A selection whose cursor end is at the closer keeps it (ED-16).
    fresh("");
    ed.type_text("[[Wee");
    let at = |col| ed.view().iter_at(Pos::new(0, col));
    b.place_cursor(&at(4));
    ed.flush_completion();
    b.select_range(&at(5), &at(4));
    ed.flush_completion();
    b.place_cursor(&at(5));
    ed.flush_completion();
    ed.type_text("]]");
    r.check(
        "completion: ] steps over the closer after a selection that ended at it",
        text() == "[[Wee]]",
        || format!("text {:?}", text()),
    );

    // Undo of the auto-inserted pair.
    fresh("a ");
    ed.type_text("[[");
    let paired = text();
    b.undo();
    let one = text();
    r.check(
        "completion: one undo takes the typed [[ and the auto-inserted ]] back",
        paired == "a [[]]" && one == "a ",
        || format!("paired {paired:?}, after one undo {one:?}"),
    );

    // An input method's composition owns Enter, Esc, the arrows and
    // Backspace until it commits (ED-16).
    fresh("");
    ed.type_text("[[Net");
    ed.test_preedit("かな");
    let keys = [
        Key::Return,
        Key::Tab,
        Key::Escape,
        Key::Down,
        Key::BackSpace,
    ]
    .map(|k| ed.complete_key(k, Mods::empty()));
    let still = rows().is_some() && text() == "[[Net]]";
    ed.test_preedit("");
    let after = press(Key::Down);
    r.check(
        "completion: keys pass through while an input method is composing",
        keys == [false; 5] && still && after,
        || format!("taken {keys:?}, still open {still}, after {after}"),
    );
    fresh("x ");
    ed.type_text("[[");
    ed.test_preedit("あ");
    let bs = ed.complete_key(Key::BackSpace, Mods::empty());
    ed.test_preedit("");
    r.check(
        "completion: Backspace after [[ leaves the pair alone during a preedit",
        !bs && text() == "x [[]]",
        || format!("taken {bs}, text {:?}", text()),
    );

    // `[[#`: the note's own headings.
    ed.load("# Intro\n\n## Setup\n\nSee ");
    b.place_cursor(&b.end_iter());
    ed.reparse_now();
    ed.type_text("[[#");
    let own = rows();
    r.check(
        "completion: [[# lists this note's own headings",
        text().ends_with("See [[#]]")
            && own
                .as_ref()
                .is_some_and(|(v, _)| v == &["Intro".to_string(), "Setup".to_string()]),
        || format!("text {:?}, rows {own:?}", text()),
    );

    // The list closes when the editor loses focus.
    fresh("See ");
    ed.type_text("[[Net");
    let was = rows().is_some();
    if let Some(win) = ed
        .view()
        .root()
        .and_then(|r| r.downcast::<gtk::Window>().ok())
    {
        gtk::prelude::GtkWindowExt::set_focus(&win, None::<&gtk::Widget>);
    }
    pump(30);
    r.check(
        "completion: the list closes when the editor loses focus",
        was && rows().is_none(),
        || format!("was open {was}, open now {}", rows().is_some()),
    );
    ed.view().grab_focus();

    // Editing a link that is there already opens the list
    // (ED-16); moving the cursor into it doesn't. A choice replaces the
    // whole target and keeps the heading and alias.
    let at = |col: i32| {
        b.place_cursor(&ed.view().iter_at(Pos::new(0, col)));
        ed.flush_completion();
    };
    fresh("See [[Network printer#Setup|the printer]] now");
    at(9);
    let moved = rows().is_none();
    ed.type_text("w");
    let opened = rows();
    press(Key::Return);
    r.check(
        "completion: an edit in a link's target opens the list; Enter replaces the target",
        moved
            && opened
                .as_ref()
                .is_some_and(|(v, _)| v[0].starts_with("Network notes"))
            && text() == "See [[Network notes#Setup|the printer]] now"
            && cursor() == 39
            && rows().is_none(),
        || {
            format!(
                "moved {moved}, rows {opened:?}, text {:?} at {}",
                text(),
                cursor()
            )
        },
    );
    fresh("[[Network notes#Wif]] x");
    at(19);
    press(Key::BackSpace);
    let heads = rows();
    let mut del_from = ed.view().iter_at(Pos::new(0, 18));
    let mut del_to = ed.view().iter_at(Pos::new(0, 19));
    // Backspace as the view does it, after the key controller passed it on.
    b.begin_user_action();
    b.delete(&mut del_from, &mut del_to);
    b.end_user_action();
    ed.flush_completion();
    let heads_after = rows();
    press(Key::Return);
    r.check(
        "completion: a deletion in a link's heading lists the headings; a choice replaces it",
        heads.is_none()
            && heads_after
                .as_ref()
                .is_some_and(|(v, _)| v.contains(&"Wifi".to_string()))
            && text() == "[[Network notes#Wifi]] x",
        || format!("rows {heads_after:?}, text {:?}", text()),
    );
    fresh("[[Network notes|the]] ![[Net]] `[[Net]]`");
    at(19);
    ed.type_text("m");
    let in_alias = rows().is_none();
    at(26);
    ed.type_text("w");
    let in_embed = rows().is_some();
    press(Key::Escape);
    ed.type_text("o");
    let after_esc = rows().is_none();
    at(37);
    ed.type_text("w");
    let in_code = rows().is_none();
    r.check(
        "completion: an edit in an alias or in code opens nothing; an embed is a link; Esc holds",
        in_alias && in_embed && after_esc && in_code,
        || format!("alias {in_alias}, embed {in_embed}, after Esc {after_esc}, code {in_code}"),
    );

    // A session belongs to the link it started in: a click into another
    // link closes the list, even when the key beats the idle update, and
    // Enter is then an ordinary key.
    fresh("[[Network notez]] and [[Network printer]]");
    at(15);
    press(Key::BackSpace);
    let mut del_from = ed.view().iter_at(Pos::new(0, 14));
    let mut del_to = ed.view().iter_at(Pos::new(0, 15));
    b.begin_user_action();
    b.delete(&mut del_from, &mut del_to);
    b.end_user_action();
    ed.flush_completion();
    let opened = rows().is_some();
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 30)));
    ed.flush_completion();
    let closed = rows().is_none();
    let taken = press(Key::Return);
    let kept = text();
    r.check(
        "completion: a click into another link closes the list; Enter rewrites nothing",
        opened && closed && !taken && kept == "[[Network note]] and [[Network printer]]",
        || format!("opened {opened}, closed {closed}, taken {taken}, text {kept:?}"),
    );
    fresh("[[Network notez]] and [[Network printer]]");
    at(15);
    ed.type_text("s");
    let opened = rows().is_some();
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 30)));
    let taken = press(Key::Return);
    let closed = rows().is_none();
    let kept = text();
    r.check(
        "completion: Enter before the update after a click rewrites nothing",
        opened && closed && !taken && kept == "[[Network notezs]] and [[Network printer]]",
        || format!("opened {opened}, closed {closed}, taken {taken}, text {kept:?}"),
    );

    // Esc holds for the link itself, wherever its line goes, and only for it.
    fresh("[[Network notes]]\n[[Network printer]]");
    at(4);
    ed.type_text("x");
    let opened = rows().is_some();
    press(Key::Escape);
    let start = ed.view().iter_at(Pos::new(0, 0));
    b.insert(&mut start.clone(), "\n");
    ed.flush_completion();
    b.place_cursor(&ed.view().iter_at(Pos::new(1, 5)));
    ed.type_text("y");
    let held = rows().is_none();
    b.place_cursor(&ed.view().iter_at(Pos::new(2, 4)));
    ed.type_text("z");
    let other = rows().is_some();
    r.check(
        "completion: Esc holds in its link when the line moves, and not in the next link",
        opened && held && other,
        || format!("opened {opened}, held {held}, other {other}"),
    );

    // A Tab that would write the same text adds no undo step.
    fresh("See ");
    ed.type_text("[[Net");
    press(Key::Tab);
    ed.flush_completion();
    press(Key::Tab);
    ed.flush_completion();
    let twice = text();
    b.undo();
    r.check(
        "completion: a second Tab is no undo step",
        twice == "See [[Network notes]]" && text() == "See [[Net]]",
        || format!("twice {twice:?}, undone {:?}", text()),
    );

    // While indexing: a spinner row, and Enter and Tab pass through.
    ed.set_completion(Source {
        notes: Box::new(|_| None),
        resolves: Box::new(|_| false),
        headings: Box::new(|_| None),
        create: Box::new(|_| None),
    });
    fresh("");
    ed.type_text("[[Net");
    let waiting = rows();
    let took = press(Key::Return);
    r.check(
        "completion: while indexing Enter closes the list and isn't taken",
        waiting.as_ref().is_some_and(|(v, _)| v.len() == 1) && !took && rows().is_none(),
        || format!("rows {waiting:?}, taken {took}"),
    );

    // The list closes when the cursor leaves the brackets.
    fresh("See ");
    ed.type_text("[[Net");
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 1)));
    ed.flush_completion();
    r.check(
        "completion: the list closes when the cursor leaves the link",
        rows().is_none(),
        || "still open".into(),
    );
    ed.load(original);
}
