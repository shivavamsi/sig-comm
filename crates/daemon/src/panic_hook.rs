//! A panic means the daemon can no longer trust itself, so it ends at once. One step is excepted,
//! the taking in of one message, so that a defect it brings to light cannot stop all the others.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};

thread_local! {
    static IS_CONTAINED: Cell<bool> = const { Cell::new(false) };
}

/// Ends the process on any panic outside [`contain`], before anything is printed or unwound.
pub fn install() {
    std::panic::set_hook(Box::new(|_panic| {
        if !IS_CONTAINED.get() {
            std::process::abort();
        }
    }));
}

/// Runs `step`, which must leave nothing half done when it unwinds. `None` says that it panicked.
/// What it panicked with is not shown, as it may hold message content.
pub fn contain<Outcome>(step: impl FnOnce() -> Outcome) -> Option<Outcome> {
    let was_contained = IS_CONTAINED.replace(true);
    let outcome = catch_unwind(AssertUnwindSafe(step));
    IS_CONTAINED.set(was_contained);
    outcome.ok()
}
