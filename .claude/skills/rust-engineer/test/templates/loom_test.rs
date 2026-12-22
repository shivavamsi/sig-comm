//! loom model test. Copy to `tests/loom_test.rs`, then run:
//! `RUSTFLAGS="--cfg loom" cargo test --release --test loom_test`
//! See `test/verification.md` for the Cargo.toml lines it needs.

#![cfg(loom)]

use loom::sync::Arc;
use loom::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use loom::thread;

/// A value published once. Swap in the type under test, built on loom's types.
struct Published {
    value: AtomicUsize,
    ready: AtomicBool,
}

impl Published {
    fn publish(&self, value: usize) {
        self.value.store(value, Ordering::Relaxed);
        self.ready.store(true, Ordering::Release); // make this Relaxed to see loom fail
    }

    fn read(&self) -> Option<usize> {
        self.ready
            .load(Ordering::Acquire)
            .then(|| self.value.load(Ordering::Relaxed))
    }
}

#[test]
fn a_reader_never_sees_an_unfinished_value() {
    loom::model(|| {
        let shared = Arc::new(Published {
            value: AtomicUsize::new(0),
            ready: AtomicBool::new(false),
        });
        let writer = Arc::clone(&shared);
        let handle = thread::spawn(move || writer.publish(42));

        if let Some(value) = shared.read() {
            assert_eq!(value, 42);
        }
        handle.join().expect("writer thread panicked");
    });
}
