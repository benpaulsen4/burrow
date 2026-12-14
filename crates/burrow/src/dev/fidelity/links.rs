use super::differs_from_full;
use crate::dev::harness::{Report, settle};
use crate::editor::LiveEditor;
use burrow_core::markdown::{ElementKind, Pos};
use relm4::gtk;
use sourceview5::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// ED-07, ED-10, LINK-01, LINK-05: unresolved wikilinks carry their style,
/// and a change of resolution restyles exactly like a full restyle. A click
/// on a link follows it unless it is active; Ctrl+click and middle-click
/// open a new window; Alt+Enter follows the link under the cursor; and a
/// `#Heading` is found.
pub(super) fn links(ed: &LiveEditor, original: &str, r: &mut Report) {
    use crate::editor::links::{Follow, LinkState};
    use burrow_core::markdown::{LinkKind, LinkRef};
    use gtk::gdk::ModifierType as Mods;
    use std::cell::RefCell;
    use std::rc::Rc;

    let wikis: Vec<LinkRef> = ed.with_model(|m| {
        m.links
            .iter()
            .filter(|l| l.kind == LinkKind::Wiki)
            .cloned()
            .collect()
    });
    if wikis.is_empty() {
        r.skip("links", "no wikilinks in this note");
        return;
    }
    let state = |odd: bool| {
        move |l: &LinkRef| {
            if (l.target.len() % 2 == 1) == odd {
                LinkState::Unresolved
            } else {
                LinkState::Resolved
            }
        }
    };
    let expected = |odd: bool| {
        let mut v: Vec<String> = ed.with_model(|m| {
            m.links
                .iter()
                .filter(|l| l.kind == LinkKind::Wiki && (l.target.len() % 2 == 1) == odd)
                // Links in table cells show as raw text, unstyled (ED-12).
                .filter(|l| {
                    !m.elements.iter().any(|e| {
                        e.kind == ElementKind::Table
                            && e.range.start.line <= l.range.start.line
                            && l.range.start.line <= e.range.end.line
                    })
                })
                .map(|l| l.target.clone())
                .collect()
        });
        v.sort();
        v
    };
    let styled = || {
        let mut v = ed.unresolved_targets();
        v.sort();
        v
    };

    ed.set_link_resolver(Box::new(state(true)));
    ed.load(original);
    settle(ed, r);
    ed.drain_restyle();
    let bad = ed.style_mismatches_all();
    r.check(
        "unresolved wikilinks carry the style, resolved ones don't",
        bad == 0 && styled() == expected(true),
        || {
            format!(
                "{bad} mismatches; styled {} of {}",
                styled().len(),
                expected(true).len()
            )
        },
    );
    // LINK-05: the index changed, and the other half of the links is now
    // unresolved.
    ed.set_link_resolver(Box::new(state(false)));
    ed.drain_restyle();
    let bad = ed.style_mismatches_all();
    let differs = differs_from_full(ed);
    r.check(
        "a change of resolution restyles like a full restyle",
        bad == 0 && differs.is_none() && styled() == expected(false),
        || format!("{bad} mismatches; first difference from full {differs:?}"),
    );
    // Typing into a wikilink's target changes what it points at.
    let first = wikis[0].range;
    let b = ed.buffer().clone();
    let mut it = ed
        .view()
        .iter_at(Pos::new(first.start.line, first.start.col + 2));
    b.begin_user_action();
    b.insert(&mut it, "x");
    b.end_user_action();
    ed.reparse_now();
    let differs = differs_from_full(ed);
    r.check(
        "typing in a wikilink restyles like a full restyle",
        differs.is_none() && ed.style_mismatches_all() == 0,
        || format!("first difference from full {differs:?}"),
    );
    ed.load(original);
    ed.set_link_resolver(Box::new(state(true)));
    settle(ed, r);

    // Clicks. The first wikilink, scrolled into view with the cursor away.
    let follows: Rc<RefCell<Vec<Follow>>> = Rc::default();
    let sink = follows.clone();
    ed.connect_follow(move |f| sink.borrow_mut().push(f));
    let w = wikis[0].clone();
    ed.view().scroll_to_pos(w.range.start, 0.3);
    settle(ed, r);
    let away = Pos::new(
        if w.range.start.line > 4 {
            0
        } else {
            w.range.start.line + 12
        },
        0,
    );
    ed.place_cursor(away);
    settle(ed, r);
    let centres = ed.link_centres();
    let all_hit = centres
        .iter()
        .all(|(l, (x, y))| ed.link_at(*x, *y).as_ref().map(|h| h.range) == Some(l.range));
    r.check(
        "every visible link is hit at its own centre",
        !centres.is_empty() && all_hit,
        || format!("{} links on screen", centres.len()),
    );
    let at = centres
        .iter()
        .find(|(l, _)| l.range == w.range)
        .map(|(_, p)| *p);
    let Some((x, y)) = at else {
        r.check("the first wikilink is on screen", false, || {
            "link_centres lacks it".into()
        });
        return;
    };
    let none = Mods::empty();
    let click = |button: u32, mods: Mods| {
        follows.borrow_mut().clear();
        let claimed = ed.press_at(button, mods, x, y);
        ed.release(button);
        let got = follows.borrow().clone();
        (claimed, got)
    };
    let (claimed, got) = click(1, none);
    r.check(
        "a click on a link that isn't active follows it",
        !claimed
            && got
                == [Follow {
                    link: w.clone(),
                    new_window: false,
                }],
        || format!("claimed {claimed}, followed {got:?}"),
    );
    let (claimed, got) = click(1, Mods::CONTROL_MASK);
    r.check(
        "Ctrl+click opens a new window",
        claimed && got.len() == 1 && got[0].new_window,
        || format!("claimed {claimed}, followed {got:?}"),
    );
    let (claimed, got) = click(2, none);
    r.check(
        "a middle click opens a new window",
        claimed && got.len() == 1 && got[0].new_window,
        || format!("claimed {claimed}, followed {got:?}"),
    );
    let (_, got) = click(3, none);
    r.check("a right click follows nothing", got.is_empty(), || {
        format!("{got:?}")
    });
    follows.borrow_mut().clear();
    ed.press_at(1, none, 2.0, y);
    ed.release(1);
    r.check(
        "a click beside the link follows nothing",
        follows.borrow().is_empty(),
        || format!("{:?}", follows.borrow()),
    );
    // ED-10: a click on an active link just places the cursor.
    ed.place_cursor(Pos::new(w.range.start.line, w.range.start.col + 3));
    settle(ed, r);
    let at = ed
        .link_centres()
        .into_iter()
        .find(|(l, _)| l.range == w.range)
        .map(|(_, p)| p)
        .unwrap_or((x, y));
    follows.borrow_mut().clear();
    ed.press_at(1, none, at.0, at.1);
    ed.release(1);
    let active_plain = follows.borrow().len();
    r.check(
        "a click on an active link follows nothing",
        active_plain == 0,
        || format!("{active_plain} follows"),
    );
    // WIN-01: Ctrl+click and middle-click follow an active link too.
    let mut modified = Vec::new();
    for (button, mods) in [(1, Mods::CONTROL_MASK), (2, none)] {
        follows.borrow_mut().clear();
        ed.press_at(button, mods, at.0, at.1);
        ed.release(button);
        modified.push(follows.borrow().iter().filter(|f| f.new_window).count());
    }
    r.check(
        "Ctrl+click and middle-click open an active link in a new window",
        modified == [1, 1],
        || format!("new-window follows {modified:?}"),
    );
    // ED-06: in Show Markdown Syntax mode a plain click places the cursor.
    ed.place_cursor(away);
    ed.set_raw(true);
    settle(ed, r);
    let at = ed
        .link_centres()
        .into_iter()
        .find(|(l, _)| l.range == w.range)
        .map(|(_, p)| p)
        .unwrap_or((x, y));
    follows.borrow_mut().clear();
    ed.press_at(1, none, at.0, at.1);
    ed.release(1);
    let plain = follows.borrow().len();
    follows.borrow_mut().clear();
    ed.press_at(1, Mods::CONTROL_MASK, at.0, at.1);
    ed.release(1);
    let ctrl = follows.borrow().len();
    ed.set_raw(false);
    settle(ed, r);
    r.check(
        "in Show Markdown Syntax mode a plain click places the cursor and Ctrl+click follows",
        plain == 0 && ctrl == 1,
        || format!("plain {plain}, ctrl {ctrl}"),
    );
    // ED-10: Alt+Enter and Ctrl+Alt+Enter.
    ed.place_cursor(Pos::new(w.range.start.line, w.range.start.col + 3));
    follows.borrow_mut().clear();
    let plain = ed.follow_at_cursor(false);
    let new = ed.follow_at_cursor(true);
    let got = follows.borrow().clone();
    ed.place_cursor(away);
    let outside = ed.follow_at_cursor(false);
    r.check(
        "Alt+Enter follows the link under the cursor, Ctrl+Alt+Enter in a new window",
        plain
            && new
            && !outside
            && got.len() == 2
            && got[0].link == w
            && !got[0].new_window
            && got[1].new_window,
        || format!("{plain} {new} outside {outside}: {got:?}"),
    );

    // LINK-01: a `#Heading` is found (the first of any with the same text),
    // and the cursor goes to it.
    let headings = ed.with_model(|m| burrow_core::index::headings(&ed.text(), m));
    match headings.get(headings.len() / 2) {
        Some(h) => {
            let texts: Vec<String> = headings.iter().map(|h| h.text.clone()).collect();
            let want = burrow_core::links::find_heading(&texts, &h.text.to_uppercase())
                .map(|i| headings[i].line);
            ed.place_cursor(away);
            let found = ed.go_to_heading(&h.text.to_uppercase());
            let at = ed.cursor_pos();
            let missing = ed.go_to_heading("no such heading in this note");
            r.check(
                "a #Heading link puts the cursor on the heading, ignoring case",
                found && Some(at.line) == want && !missing,
                || format!("found {found}, cursor {at:?}, first heading with that text {want:?}"),
            );
        }
        None => r.skip("heading links", "no headings in this note"),
    }
    ed.connect_follow(|_| {});
    ed.set_link_resolver(Box::new(|_| LinkState::Resolved));
}

/// ED-10, NAV-06: tags in the text are hit-tested on their pills (G1/G2:
/// `pill_segments`, the pill's padding included), and a click routes as a
/// link's does: an inactive tag opens the filter, an active one (or any in
/// Show Markdown Syntax mode) just takes the cursor, and Ctrl+click and a
/// middle click open the filter too (a tag has no new window). Alt+Enter
/// and Ctrl+Alt+Enter open it from the cursor. A tag in a table cell has
/// no pill and takes no click, as a link there.
pub(super) fn tag_clicks(ed: &LiveEditor, original: &str, r: &mut Report) {
    use burrow_core::markdown::TagRef;
    use gtk::gdk::ModifierType as Mods;
    use std::cell::RefCell;

    let tags: Vec<TagRef> = ed.with_model(|m| m.tags.clone());
    let Some(t) = tags.first().cloned() else {
        r.skip("tag clicks", "no tags in this note");
        return;
    };
    let shown: Rc<RefCell<Vec<String>>> = Rc::default();
    let sink = shown.clone();
    ed.connect_tag(move |name| sink.borrow_mut().push(name));
    // A link's handler too: a tag must never follow as a link.
    let followed = Rc::new(Cell::new(0));
    let f = followed.clone();
    ed.connect_follow(move |_| f.set(f.get() + 1));
    ed.view().scroll_to_pos(t.range.start, 0.3);
    settle(ed, r);
    let away = Pos::new(
        if t.range.start.line > 4 {
            0
        } else {
            t.range.start.line + 12
        },
        0,
    );
    ed.place_cursor(away);
    settle(ed, r);
    let pieces = ed.tag_pieces();
    let all_hit = pieces
        .iter()
        .all(|(tag, (a, b, y))| ed.tag_at((a + b) / 2.0, *y).map(|h| h.range) == Some(tag.range));
    r.check(
        "every visible tag is hit at its own centre",
        !pieces.is_empty() && all_hit,
        || format!("{} tags on screen", pieces.len()),
    );
    let Some((left, right, y)) = pieces
        .iter()
        .find(|(tag, _)| tag.range == t.range)
        .map(|(_, p)| *p)
    else {
        r.check("the first tag is on screen", false, || {
            "tag_pieces lacks it".into()
        });
        return;
    };
    let hit = |x: f64, y: f64| ed.tag_at(x, y).map(|h| h.range) == Some(t.range);
    r.check(
        "a tag's pill padding counts as the tag, and beyond it doesn't",
        hit(left - 4.0, y) && hit(right + 4.0, y) && !hit(right + 14.0, y),
        || {
            format!(
                "at -4 {}, +4 {}, +14 {}",
                hit(left - 4.0, y),
                hit(right + 4.0, y),
                hit(right + 14.0, y)
            )
        },
    );
    let (x, none) = ((left + right) / 2.0, Mods::empty());
    let click = |button: u32, mods: Mods, x: f64, y: f64| {
        shown.borrow_mut().clear();
        let claimed = ed.press_at(button, mods, x, y);
        ed.release(button);
        let got = shown.borrow().clone();
        (claimed, got)
    };
    let name = vec![t.name.clone()];
    let (claimed, got) = click(1, none, x, y);
    r.check(
        "a click on a tag that isn't active opens its filter",
        !claimed && got == name,
        || format!("claimed {claimed}, shown {got:?}"),
    );
    let (claimed, got) = click(1, none, left - 4.0, y);
    r.check(
        "a click on a tag's pill padding opens its filter",
        !claimed && got == name,
        || format!("claimed {claimed}, shown {got:?}"),
    );
    let (c1, ctrl) = click(1, Mods::CONTROL_MASK, x, y);
    let (c2, middle) = click(2, none, x, y);
    r.check(
        "Ctrl+click and a middle click on a tag open its filter (claimed)",
        c1 && c2 && ctrl == name && middle == name,
        || format!("ctrl {c1} {ctrl:?}, middle {c2} {middle:?}"),
    );
    let (_, got) = click(3, none, x, y);
    r.check(
        "a right click on a tag opens nothing",
        got.is_empty(),
        || format!("{got:?}"),
    );
    // ED-10: a click on an active tag just places the cursor.
    ed.place_cursor(Pos::new(t.range.start.line, t.range.start.col + 2));
    settle(ed, r);
    let at = ed
        .tag_pieces()
        .into_iter()
        .find(|(tag, _)| tag.range == t.range)
        .map_or((x, y), |(_, (a, b, y))| ((a + b) / 2.0, y));
    let (_, plain) = click(1, none, at.0, at.1);
    let (_, ctrl) = click(1, Mods::CONTROL_MASK, at.0, at.1);
    r.check(
        "a click on an active tag places the cursor; Ctrl+click still opens the filter",
        plain.is_empty() && ctrl == name,
        || format!("plain {plain:?}, ctrl {ctrl:?}"),
    );
    // ED-06: in Show Markdown Syntax mode a plain click places the cursor.
    ed.place_cursor(away);
    ed.set_raw(true);
    settle(ed, r);
    let at = ed
        .tag_pieces()
        .into_iter()
        .find(|(tag, _)| tag.range == t.range)
        .map_or((x, y), |(_, (a, b, y))| ((a + b) / 2.0, y));
    let (_, plain) = click(1, none, at.0, at.1);
    ed.set_raw(false);
    settle(ed, r);
    r.check(
        "in Show Markdown Syntax mode a plain click on a tag places the cursor",
        plain.is_empty(),
        || format!("{plain:?}"),
    );
    // ED-10: Alt+Enter and Ctrl+Alt+Enter, at either end of the tag too.
    shown.borrow_mut().clear();
    let mut keyed = Vec::new();
    for (col, new_window) in [
        (t.range.start.col + 1, false),
        (t.range.end.col, true),
        (t.range.start.col, false),
    ] {
        ed.place_cursor(Pos::new(t.range.start.line, col));
        keyed.push(ed.follow_at_cursor(new_window));
    }
    ed.place_cursor(away);
    let outside = ed.follow_at_cursor(false);
    let got = shown.borrow().clone();
    r.check(
        "Alt+Enter and Ctrl+Alt+Enter in a tag open its filter",
        keyed == [true, true, true]
            && !outside
            && got == [t.name.clone(), t.name.clone(), t.name.clone()],
        || format!("{keyed:?}, outside {outside}: {got:?}"),
    );
    r.check("no tag click followed a link", followed.get() == 0, || {
        format!("{} follows", followed.get())
    });
    // LINK-04: a tag in a table cell has no pill, so no click and no
    // Alt+Enter; the same tag outside the table has both.
    ed.load("| a | b |\n|---|---|\n| #cell | x |\n\nAfter #free here\n");
    settle(ed, r);
    shown.borrow_mut().clear();
    let names: Vec<String> = ed.tag_pieces().into_iter().map(|(t, _)| t.name).collect();
    ed.place_cursor(Pos::new(2, 4));
    let in_cell = ed.follow_at_cursor(false);
    ed.place_cursor(Pos::new(4, 8));
    let free = ed.follow_at_cursor(false);
    r.check(
        "a tag in a table cell takes no click or Alt+Enter",
        names == ["free"] && !in_cell && free && *shown.borrow() == ["free"],
        || {
            format!(
                "pills {names:?}, cell {in_cell}, free {free}: {:?}",
                shown.borrow()
            )
        },
    );
    ed.load(original);
    ed.connect_tag(|_| {});
    ed.connect_follow(|_| {});
}
