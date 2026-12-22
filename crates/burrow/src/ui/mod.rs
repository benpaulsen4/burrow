//! Helpers the feature modules share: result rows and match highlights for
//! suggestion lists, the chipped snippets of backlinks and search, what the
//! modal pickers have in common, and a timer that waits for a pause.
//! They live here so no feature module imports another's.

pub(crate) mod debounce;
pub(crate) mod picker;
pub(crate) mod snippet;
pub(crate) mod suggest;
