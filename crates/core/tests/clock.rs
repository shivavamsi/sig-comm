use std::time::{Duration, SystemTime};

use sig_comm_core::clock::{ClockWatch, Passage, Stopwatch};

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

fn at(second: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + seconds(1_000_000 + second)
}

#[test]
fn tells_steady_time_from_sleep_and_from_a_clock_set_back() {
    let mut stopwatch = Stopwatch::started(at(0), seconds(0));
    assert_eq!(stopwatch.lap(at(5), seconds(5)), Passage::Steady);
    // Each lap is measured from the one before.
    assert_eq!(
        stopwatch.lap(at(70), seconds(10)),
        Passage::Slept(seconds(60))
    );
    assert_eq!(stopwatch.lap(at(75), seconds(15)), Passage::Steady);
    assert_eq!(
        stopwatch.lap(at(81), seconds(20)),
        Passage::Slept(seconds(1))
    );
    assert_eq!(stopwatch.lap(at(60), seconds(25)), Passage::WentBack);
}

#[test]
fn counts_the_time_since_it_started_by_the_clock_that_makes_it_longer() {
    let stopwatch = Stopwatch::started(at(100), seconds(10));

    assert_eq!(stopwatch.elapsed(at(105), seconds(15)), seconds(5));
    // Through sleep only the time of day goes on.
    assert_eq!(stopwatch.elapsed(at(3_700), seconds(15)), seconds(3_600));
    // A clock that was set back takes nothing away from the time spent awake.
    assert_eq!(stopwatch.elapsed(at(40), seconds(15)), seconds(5));
}

#[test]
fn ignores_the_small_corrections_a_clock_makes() {
    let mut stopwatch = Stopwatch::started(at(0), seconds(0));
    let ahead = at(5) + Duration::from_millis(500);
    assert_eq!(stopwatch.lap(ahead, seconds(5)), Passage::Steady);
    let behind = ahead + seconds(5) - Duration::from_millis(500);
    assert_eq!(stopwatch.lap(behind, seconds(10)), Passage::Steady);
}

#[test]
fn trusts_a_clock_that_is_not_behind_the_last_trusted_time() {
    assert!(ClockWatch::new(None, at(0)).is_certain());
    assert!(ClockWatch::new(Some(at(0)), at(0)).is_certain());
    assert!(!ClockWatch::new(Some(at(1)), at(0)).is_certain());
}

#[test]
fn doubts_the_clock_after_a_long_sleep_or_a_step_back() {
    for (passage, expected) in [
        (Passage::Steady, true),
        (Passage::Slept(seconds(10)), true),
        (
            Passage::Slept(seconds(10) + Duration::from_millis(1)),
            false,
        ),
        (Passage::WentBack, false),
    ] {
        let mut watch = ClockWatch::new(None, at(0));
        watch.observe(passage);
        assert_eq!(watch.is_certain(), expected, "{passage:?}");
    }
}

#[test]
fn stays_in_doubt_until_signal_agrees() {
    let mut watch = ClockWatch::new(None, at(0));
    watch.observe(Passage::WentBack);
    watch.observe(Passage::Steady);
    assert!(!watch.is_certain());
    watch.compare_with_signal(at(100), at(100));
    assert!(watch.is_certain());
    assert_eq!(watch.latest_trusted(), Some(at(100)));
}

#[test]
fn accepts_up_to_a_minute_of_difference_from_signal() {
    let near = Duration::from_secs(60);
    let far = near + Duration::from_millis(1);
    for (signal, expected) in [
        (at(1_000) + near, true),
        (at(1_000) - near, true),
        (at(1_000) + far, false),
        (at(1_000) - far, false),
    ] {
        let mut watch = ClockWatch::new(Some(at(1)), at(1_000));
        watch.compare_with_signal(signal, at(1_000));
        assert_eq!(watch.is_certain(), expected, "{signal:?}");
        let trusted = if expected { at(1_000) } else { at(1) };
        assert_eq!(watch.latest_trusted(), Some(trusted));
    }
}
