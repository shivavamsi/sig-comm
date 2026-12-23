use std::time::{Duration, SystemTime};

use sig_comm_core::reconnect::{Backoff, RequestedDelay};

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

#[test]
fn waits_grow_from_one_second_to_a_minute_within_a_random_range() {
    let ranges = [
        (1, 2),
        (2, 4),
        (4, 8),
        (8, 16),
        (16, 32),
        (30, 60),
        (30, 60),
    ];
    let mut shortest = Backoff::default();
    let mut longest = Backoff::default();
    for (lowest, highest) in ranges {
        assert_eq!(shortest.next_wait(0), seconds(lowest));
        assert_eq!(longest.next_wait(u64::MAX), seconds(highest));
    }
}

#[test]
fn draws_a_wait_between_the_ends_of_its_range() {
    let wait = Backoff::default().next_wait(u64::MAX / 2);
    assert!(wait > Duration::from_millis(1_400) && wait < Duration::from_millis(1_600));
}

#[test]
fn starts_again_from_the_shortest_wait_after_a_reset() {
    let mut backoff = Backoff::default();
    for _ in 0..1_000 {
        assert!(backoff.next_wait(u64::MAX) <= seconds(60));
    }
    backoff.reset();
    assert_eq!(backoff.next_wait(u64::MAX), seconds(2));
}

#[test]
fn keeps_a_requested_delay_until_it_has_passed() {
    let asked_at = SystemTime::UNIX_EPOCH + seconds(1_000_000);
    let delay = RequestedDelay::starting(asked_at, seconds(3_600));
    assert_eq!(delay.remaining(asked_at), seconds(3_600));
    assert_eq!(delay.remaining(asked_at + seconds(3_599)), seconds(1));
    assert_eq!(delay.remaining(asked_at + seconds(3_600)), Duration::ZERO);
    assert_eq!(delay.remaining(asked_at + seconds(86_400)), Duration::ZERO);
}

#[test]
fn never_waits_longer_than_asked_when_the_clock_is_set_back() {
    let asked_at = SystemTime::UNIX_EPOCH + seconds(1_000_000);
    let delay = RequestedDelay::starting(asked_at, seconds(60));
    assert_eq!(delay.remaining(SystemTime::UNIX_EPOCH), seconds(60));
}

#[test]
fn comes_back_the_same_from_what_was_saved() {
    let delay = RequestedDelay::starting(SystemTime::UNIX_EPOCH + seconds(50), seconds(10));
    assert_eq!(RequestedDelay::saved(delay.until(), delay.length()), delay);
    assert_eq!(delay.until(), SystemTime::UNIX_EPOCH + seconds(60));
    assert_eq!(delay.length(), seconds(10));
}

#[test]
fn accepts_a_delay_too_long_for_the_calendar() {
    let now = SystemTime::UNIX_EPOCH + seconds(1_000_000);
    let delay = RequestedDelay::starting(now, Duration::MAX);
    assert!(delay.remaining(now) > seconds(365 * 86_400));
}
