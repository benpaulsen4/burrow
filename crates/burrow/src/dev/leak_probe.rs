//! A leak probe for the per-note panes (developer check, not a user feature).
//! `BURROW_LEAK_PROBE=N burrow` switches notes N times in the first window,
//! keeps a weak reference to each pane's editor, buffer, view and header, and
//! prints whether every pane but the one on show was freed (spike findings
//! §6: a leaked pane is a whole editor per note switch).
//! `BURROW_LEAK_PROBE_QUERY=word` opens the search with that query first,
//! so every pane switched to holds search highlights (NAV-05).
//! `BURROW_LEAK_PROBE_FIND=word` opens find in note with that text in each
//! pane before it is left (ED-21).

use crate::app::vault::{Vault, WinId};
use crate::app::window::{SideMsg, WinMsg};
use relm4::gtk::glib;
use std::cell::RefCell;
use std::time::Duration;

type Alive = Box<dyn Fn() -> bool>;

/// One tracked object: its kind, and whether it is still alive.
pub type Tracked = (&'static str, Alive);

thread_local! {
    static PANES: RefCell<Vec<Vec<Tracked>>> = const { RefCell::new(Vec::new()) };
}

/// The number of switches to make, if the probe is on.
pub fn requested() -> Option<u32> {
    std::env::var("BURROW_LEAK_PROBE").ok()?.parse().ok()
}

/// Remember one pane's objects.
pub fn track(items: Vec<Tracked>) {
    PANES.with(|p| p.borrow_mut().push(items));
}

/// Objects of every pane but the newest that are still alive, by kind.
fn alive_in_old_panes() -> (usize, Vec<(&'static str, usize)>) {
    PANES.with(|p| {
        let p = p.borrow();
        let old = p.len().saturating_sub(1);
        let mut counts: Vec<(&'static str, usize)> = Vec::new();
        for pane in &p[..old] {
            for (name, alive) in pane {
                let n = usize::from(alive());
                match counts.iter_mut().find(|(k, _)| k == name) {
                    Some(c) => c.1 += n,
                    None => counts.push((name, n)),
                }
            }
        }
        (old, counts)
    })
}

/// Switch notes `switches` times in window 1, then report.
pub fn run(vault: &Vault, switches: u32) {
    let notes = vault.notes();
    if notes.len() < 2 {
        eprintln!("LEAK PROBE: needs at least two notes in the vault");
        return;
    }
    let vault = vault.clone();
    if let Ok(q) = std::env::var("BURROW_LEAK_PROBE_QUERY") {
        vault.send(WinId(1), WinMsg::Side(SideMsg::SearchFor(q)));
    }
    let find = std::env::var("BURROW_LEAK_PROBE_FIND").ok();
    let mut i = 0u32;
    glib::timeout_add_local(Duration::from_millis(60), move || {
        if i < switches {
            if let Some(text) = &find {
                vault.send(WinId(1), WinMsg::FindFor(text.clone()));
            }
            // The first note is already open; each step opens the next.
            let note = notes[(i as usize + 1) % notes.len()].clone();
            vault.send(WinId(1), WinMsg::Open(note));
            i += 1;
            return glib::ControlFlow::Continue;
        }
        // Let the last switches settle (idle drops, deferred loads).
        let vault = vault.clone();
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            let (old, counts) = alive_in_old_panes();
            let leaked: usize = counts.iter().map(|(_, n)| n).sum();
            eprintln!(
                "LEAK PROBE: {switches} switches, {old} old panes, alive: {counts:?}, search matches in the shown note: {} -> {}",
                vault.shown_search_hits(WinId(1)),
                if leaked == 0 { "PASS" } else { "FAIL" }
            );
            vault.close_all();
        });
        glib::ControlFlow::Break
    });
}
