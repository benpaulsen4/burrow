//! The call sites of the developer harness. With the `dev` feature each hook
//! forwards to `dev` or reads its `BURROW_*` variable; without it every hook
//! is empty and the harness is not in the binary at all (release builds).

use crate::app::vault::Vault;
use relm4::adw;

/// A developer trace switched on by an environment variable.
#[derive(Clone, Copy)]
pub enum Trace {
    /// `BURROW_TRACE_OPEN`: the pane's start.
    Open,
    /// `BURROW_TRACE_INDEX`: the index's build time (PERF-05).
    Index,
    /// `BURROW_TRACE_MOVE`: a move's timings.
    Move,
    /// `BURROW_TRACE_NO_TRASH`: every location looks like one without a trash.
    NoTrash,
    /// `BURROW_TRACE_SEARCH_FILL_FAILS`: every read of the vault's text for
    /// search panics, to see "Search Unavailable".
    SearchFillFails,
}

/// A developer delay, in milliseconds, from `BURROW_TRACE_<WHAT>_DELAY_MS`.
#[derive(Clone, Copy)]
pub enum Delay {
    Index,
    Move,
}

/// The welcome window is on screen.
pub fn after_welcome() {
    #[cfg(feature = "dev")]
    if crate::dev::a11y::requested() {
        crate::dev::a11y::run(None);
    }
}

/// A vault's windows are restored.
pub fn after_vault_open(vault: &Vault) {
    #[cfg(feature = "dev")]
    {
        if let Some(n) = crate::dev::leak_probe::requested() {
            crate::dev::leak_probe::run(vault, n);
        }
        if crate::dev::layout::requested() {
            crate::dev::layout::run(vault);
        }
        if crate::dev::a11y::requested() {
            crate::dev::a11y::run(Some(vault));
        }
    }
    #[cfg(not(feature = "dev"))]
    let _ = vault;
}

/// ED-18: the Xvfb runs' paste and drop actions (`BURROW_DEV_HOOKS=1`).
pub fn install_window_hooks(root: &adw::ApplicationWindow) {
    #[cfg(feature = "dev")]
    crate::dev::attach::install_hooks(root);
    #[cfg(not(feature = "dev"))]
    let _ = root;
}

/// Whether this trace is switched on.
pub fn trace(what: Trace) -> bool {
    #[cfg(feature = "dev")]
    {
        let name = match what {
            Trace::Open => "BURROW_TRACE_OPEN",
            Trace::Index => "BURROW_TRACE_INDEX",
            Trace::Move => "BURROW_TRACE_MOVE",
            Trace::NoTrash => "BURROW_TRACE_NO_TRASH",
            Trace::SearchFillFails => "BURROW_TRACE_SEARCH_FILL_FAILS",
        };
        std::env::var_os(name).is_some()
    }
    #[cfg(not(feature = "dev"))]
    {
        let _ = what;
        false
    }
}

/// Sleep for the delay's variable, if it is set.
pub fn delay(what: Delay) {
    #[cfg(feature = "dev")]
    {
        let name = match what {
            Delay::Index => "BURROW_TRACE_INDEX_DELAY_MS",
            Delay::Move => "BURROW_TRACE_MOVE_DELAY_MS",
        };
        if let Some(ms) = std::env::var(name).ok().and_then(|v| v.parse().ok()) {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    }
    #[cfg(not(feature = "dev"))]
    let _ = what;
}
