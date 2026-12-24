//! When the watchdog ends a daemon that no longer moves.

use std::time::Duration;

use sig_comm_core::progress::{STALL_LIMIT, Watch};

const fn at(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// Looks every five seconds up to `until`, with the counts `counts` gives for each moment, and
/// says when it first found a stall.
fn first_stall(until: u64, counts: impl Fn(u64) -> [u64; 2]) -> Option<u64> {
    let mut watch = Watch::new(at(0), STALL_LIMIT);
    (0..=until)
        .step_by(5)
        .find(|&second| watch.is_stalled(at(second), counts(second)))
}

#[test]
fn acts_once_either_thread_has_stood_still_for_a_minute_and_not_before() {
    // Each thread stops moving at second 100, while the other goes on.
    for stopped in 0..2 {
        let counts = |second: u64| {
            let mut counts = [second, second];
            counts[stopped] = second.min(100);
            counts
        };
        assert_eq!(first_stall(155, counts), None, "thread {stopped}");
        assert_eq!(first_stall(300, counts), Some(160), "thread {stopped}");
    }
}

#[test]
fn leaves_alone_a_daemon_that_moves_however_little() {
    // One step in each look is all an idle or offline daemon takes.
    assert_eq!(first_stall(3_600, |second| [second / 5, second / 5]), None);
}

#[test]
fn counts_the_time_awake_so_that_sleep_is_no_stall() {
    // A sleeping computer does not let awake time pass, however long it sleeps.
    let mut watch = Watch::new(at(0), STALL_LIMIT);
    for _ in 0..1_000 {
        assert!(!watch.is_stalled(at(10), [1, 1]));
    }
}

#[test]
fn starts_again_after_the_whole_process_was_held_still() {
    // Stopped by the system, the watchdog could not look either. What it missed is not a stall.
    let mut watch = Watch::new(at(0), STALL_LIMIT);
    assert!(!watch.is_stalled(at(5), [1, 1]));
    assert!(!watch.is_stalled(at(600), [1, 1]));
    // From then on a thread that stays still is one.
    let stall = (605..=700)
        .step_by(5)
        .find(|&second| watch.is_stalled(at(second), [1, 1]));
    assert_eq!(stall, Some(660));
}
