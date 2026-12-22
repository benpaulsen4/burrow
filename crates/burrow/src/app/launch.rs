//! Handing a URL or a file to the desktop (ED-10, NAV-02): what every
//! `gtk::UriLauncher` and `gtk::FileLauncher` call does with its answer.

use relm4::gtk::{self, glib};

/// The callback for a launcher call. A dismissed chooser is silent, as is
/// success; any other failure is logged (`burrow: can't {what}: …`) and
/// `on_failure` runs: the caller's toast.
pub fn launch_done(
    what: String,
    on_failure: impl FnOnce() + 'static,
) -> impl FnOnce(Result<(), glib::Error>) + 'static {
    move |res| {
        if let Some(e) = failure(res) {
            eprintln!("burrow: can't {what}: {e}");
            on_failure();
        }
    }
}

/// The failure in a launcher's answer, if it is one: the user dismissing the
/// app chooser is not an error.
fn failure(res: Result<(), glib::Error>) -> Option<glib::Error> {
    res.err()
        .filter(|e| !e.matches(gtk::DialogError::Dismissed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use relm4::gtk::gio;
    use std::cell::Cell;
    use std::rc::Rc;

    /// How often `launch_done(…)` told its caller of a failure, given `res`.
    fn failures(res: Result<(), glib::Error>) -> usize {
        let told = Rc::new(Cell::new(0));
        let t = told.clone();
        launch_done("open x".into(), move || t.set(t.get() + 1))(res);
        told.get()
    }

    #[test]
    fn a_dismissed_chooser_and_a_success_are_silent_and_any_other_failure_is_not() {
        let dismissed = glib::Error::new(gtk::DialogError::Dismissed, "Dismissed by user");
        let failed = glib::Error::new(gtk::DialogError::Failed, "No file manager");
        assert_eq!(failures(Ok(())), 0);
        assert_eq!(failures(Err(dismissed)), 0);
        assert_eq!(failures(Err(failed)), 1);
        // Not only the dialog domain: the portal's own failures count too.
        assert_eq!(
            failures(Err(glib::Error::new(gio::IOErrorEnum::NotFound, "gone"))),
            1
        );
    }
}
