//! What the vault service does outside its own state: timers and the
//! clock. `Vault::open` takes them: the app passes `GioEffects`, and the
//! unit tests pass `test_support::FakeEffects`, so the tests run the same
//! code paths as the app without real time.

use relm4::gtk::glib;
use std::any::Any;
use std::time::{Duration, Instant};

pub(crate) trait Effects: Any {
    /// Run `f` once on the main loop after `delay`.
    fn after(&self, delay: Duration, f: Box<dyn FnOnce()>);
    /// The time now, for the trash's six seconds.
    fn now(&self) -> Instant;
}

/// The app's effects: GIO, GLib's main loop, threads and the real clock.
pub(crate) struct GioEffects;

impl Effects for GioEffects {
    fn after(&self, delay: Duration, f: Box<dyn FnOnce()>) {
        glib::timeout_add_local_once(delay, f);
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}
