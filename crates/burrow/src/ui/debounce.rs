//! A timer that waits for a pause: each `arm` restarts the wait, and the
//! callback runs once, when nothing re-armed it for `delay`. Find in note
//! (ED-21) and code highlighting (ED-20) both wait out the typing this way
//! (PERF-01).

use relm4::gtk::glib;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// One restartable, run-once timeout. Dropping it cancels the wait.
#[derive(Default)]
pub(crate) struct Debounce {
    /// The pending timeout. The timeout takes it out before the callback
    /// runs, so a source that has run is never removed.
    slot: Rc<Cell<Option<glib::SourceId>>>,
}

impl Debounce {
    /// Run `f` once after `delay`, unless `arm` or `cancel` comes first. A
    /// wait still out is dropped: only the newest `f` runs.
    pub(crate) fn arm(&self, delay: Duration, f: impl FnOnce() + 'static) {
        self.cancel();
        let slot = self.slot.clone();
        let id = glib::timeout_add_local_once(delay, move || {
            slot.take();
            f();
        });
        self.slot.set(Some(id));
    }

    /// Drop the wait, if one is out.
    pub(crate) fn cancel(&self) {
        if let Some(id) = self.slot.take() {
            id.remove();
        }
    }

    /// Whether a wait is out (armed, and neither run nor cancelled).
    #[cfg(feature = "dev")]
    pub(crate) fn is_pending(&self) -> bool {
        let id = self.slot.take();
        let pending = id.is_some();
        self.slot.set(id);
        pending
    }
}

impl Drop for Debounce {
    fn drop(&mut self) {
        self.cancel();
    }
}
