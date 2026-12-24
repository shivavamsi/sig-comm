//! How each run ended and how often the daemon has started lately.

use std::time::{Duration, SystemTime};

use sig_comm_core::run_history::{Exit, MAXIMUM_RUNS, RunHistory};

const HOUR: Duration = Duration::from_hours(1);

fn at(since: Duration) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_hours(500_000) + since
}

#[test]
fn has_no_earlier_exit_and_no_restart_at_the_first_start() {
    let mut history = RunHistory::default();

    history.start(at(HOUR));

    assert_eq!(history.previous_exit(), None);
    assert_eq!(history.restarts_in_last_day(at(HOUR)), Some(0));
}

#[test]
fn tells_a_stop_that_was_asked_for_from_one_that_left_no_word() {
    let mut history = RunHistory::default();
    history.start(at(HOUR));
    history.stop(at(HOUR * 2));
    history.start(at(HOUR * 3));
    assert_eq!(history.previous_exit(), Some(Exit::Stopped));

    // Forced, crashed or without power.
    history.start(at(HOUR * 4));

    assert_eq!(history.previous_exit(), Some(Exit::Unknown));
    assert_eq!(history.restarts_in_last_day(at(HOUR * 4)), Some(2));
}

#[test]
fn counts_only_restarts_of_the_last_24_hours() {
    let mut history = RunHistory::default();
    history.start(at(HOUR));
    history.start(at(HOUR * 2));
    history.start(at(HOUR * 30));

    assert_eq!(history.restarts_in_last_day(at(HOUR * 30)), Some(1));
    assert_eq!(history.restarts_in_last_day(at(HOUR * 55)), Some(0));
    // After the clock is set back, a start counts as just made.
    assert_eq!(history.restarts_in_last_day(at(Duration::ZERO)), Some(2));
}

#[test]
fn does_not_know_the_count_until_a_forgotten_start_is_a_day_old() {
    let mut history = RunHistory::default();
    let minute = Duration::from_secs(60);
    let starts = u32::try_from(MAXIMUM_RUNS).expect("small") + 1;
    for number in 0..starts {
        history.start(at(minute * number));
    }
    assert_eq!(history.runs().len(), MAXIMUM_RUNS);
    assert_eq!(history.evicted_start(), Some(at(Duration::ZERO)));

    assert_eq!(history.restarts_in_last_day(at(minute * starts)), None);
    // The forgotten start has aged out, and the 100 kept all followed an earlier run.
    assert_eq!(
        history.restarts_in_last_day(at(HOUR * 24 + Duration::from_secs(1))),
        Some(100)
    );
}
