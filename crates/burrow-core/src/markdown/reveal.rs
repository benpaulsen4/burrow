//! Which elements are active, so their syntax markers show (spec ED-03).

use super::model::{ElementKind, Model};
use super::pos::{Caret, Pos};

/// Where the user is: a collapsed cursor, or a selection (either order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Caret(Caret),
    Selection(Pos, Pos),
}

/// One flag per element in `model.elements`: true when its markers show.
///
/// - An element is active when the caret touches it (`Range::touches`), or
///   the selection overlaps it (`Range::overlaps`).
/// - Every active element's ancestors are active too, except list and task
///   items, which reveal only at their own marker (§20, rev 3). The walk
///   carries on past them, so a quote holding a list still reveals.
/// - Front matter (`never_reveal`) is never active (ED-05).
pub fn active_elements(model: &Model, cursor: Cursor) -> Vec<bool> {
    let els = &model.elements;
    let mut active = vec![false; els.len()];
    for (i, e) in els.iter().enumerate() {
        if e.never_reveal {
            continue;
        }
        let hit = match cursor {
            Cursor::Caret(c) => e.range.touches(c),
            Cursor::Selection(a, b) => e.range.overlaps(a, b),
        };
        if !hit {
            continue;
        }
        active[i] = true;
        let mut p = e.parent;
        while let Some(j) = p {
            let anc = &els[j];
            let marker_only = matches!(anc.kind, ElementKind::ListItem | ElementKind::Task);
            if !marker_only && !anc.never_reveal {
                active[j] = true;
            }
            p = anc.parent;
        }
    }
    active
}
