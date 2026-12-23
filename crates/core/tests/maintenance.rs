use std::time::{Duration, SystemTime};

use sig_comm_core::account::DeviceId;
use sig_comm_core::key_supply::{
    KeyCounts, LARGEST_KEY_NUMBER, Needs, ONE_TIME_KEY_RETENTION, Retention, SIGNED_KEY_RETENTION,
    is_overdue, next_key_number, removable,
};
use sig_comm_core::protocol_error::ProtocolFailure;
use sig_comm_core::repair::{Remedy, RepairHistory, remedy};

const HOUR: Duration = Duration::from_hours(1);
const DAY: Duration = Duration::from_hours(24);
const MILLISECOND: Duration = Duration::from_millis(1);

fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH + 20_000 * DAY
}

fn counts(one_time: u32, one_time_post_quantum: u32) -> KeyCounts {
    KeyCounts {
        one_time,
        one_time_post_quantum,
    }
}

fn device(number: u8) -> DeviceId {
    DeviceId::new(number).expect("a device")
}

#[test]
fn refills_a_kind_of_one_time_key_only_below_ten() {
    let needs = Needs::of(counts(9, 10), start(), start());

    assert!(needs.one_time);
    assert!(!needs.one_time_post_quantum);
    assert!(!needs.signed);
}

#[test]
fn refills_each_kind_by_itself() {
    let needs = Needs::of(counts(10, 0), start(), start());

    assert!(!needs.one_time);
    assert!(needs.one_time_post_quantum);
}

#[test]
fn needs_nothing_with_enough_keys_and_a_fresh_signed_key() {
    assert!(Needs::of(counts(10, 10), start(), start()).is_empty());
}

#[test]
fn renews_signed_keys_after_36_hours() {
    let just_before = start() + 36 * HOUR - MILLISECOND;

    assert!(!Needs::of(counts(10, 10), start(), just_before).signed);
    assert!(Needs::of(counts(10, 10), start(), start() + 36 * HOUR).signed);
}

#[test]
fn keeps_the_signed_key_while_the_clock_is_behind_it() {
    assert!(!Needs::of(counts(10, 10), start() + DAY, start()).signed);
}

#[test]
fn upkeep_is_overdue_after_14_days() {
    assert!(!is_overdue(start(), start() + 14 * DAY - MILLISECOND));
    assert!(is_overdue(start(), start() + 14 * DAY));
    assert!(!is_overdue(start() + DAY, start()));
}

#[test]
fn forgets_old_keys_beyond_the_newest_once_90_days_old() {
    let keys: Vec<(u32, SystemTime)> = (1..=8)
        .map(|number| (number, start() + number * HOUR))
        .collect();
    let now = start() + 90 * DAY + 2 * HOUR;

    let forgotten = removable(&keys, SIGNED_KEY_RETENTION, now);

    assert_eq!(
        forgotten,
        [1, 2],
        "the third is kept until it is 90 days old"
    );
}

#[test]
fn keeps_the_newest_keys_however_old_they_are() {
    let keys: Vec<(u32, SystemTime)> = (1..=5).map(|number| (number, start())).collect();

    assert_eq!(
        removable(&keys, SIGNED_KEY_RETENTION, start() + 365 * DAY),
        []
    );
}

#[test]
fn newest_means_made_last_not_numbered_highest() {
    let keys = [(7, start()), (1, start() + HOUR)];

    let one = Retention { kept: 1, most: 5 };
    assert_eq!(removable(&keys, one, start() + 100 * DAY), [7]);
}

#[test]
fn keeps_no_more_one_time_keys_than_fit_however_new_they_are() {
    let keys: Vec<(u32, SystemTime)> = (1..=501)
        .map(|number| (number, start() + number * MILLISECOND))
        .collect();
    let now = start() + HOUR;

    assert_eq!(removable(&keys, ONE_TIME_KEY_RETENTION, now), [1]);
    assert_eq!(removable(&keys[1..], ONE_TIME_KEY_RETENTION, now), []);
}

#[test]
fn keeps_200_one_time_keys_and_younger_ones_beyond_them() {
    let keys: Vec<(u32, SystemTime)> = (1..=201)
        .map(|number| (number, start() + number * MILLISECOND))
        .collect();

    let young = removable(&keys, ONE_TIME_KEY_RETENTION, start() + DAY);
    assert_eq!(young, []);
    let old = removable(&keys, ONE_TIME_KEY_RETENTION, start() + 91 * DAY);
    assert_eq!(old, [1]);
}

#[test]
fn key_numbers_start_again_after_the_largest() {
    assert_eq!(next_key_number(0), 1);
    assert_eq!(next_key_number(41), 42);
    assert_eq!(next_key_number(LARGEST_KEY_NUMBER - 1), LARGEST_KEY_NUMBER);
    assert_eq!(next_key_number(LARGEST_KEY_NUMBER), 1);
}

#[test]
fn repairs_one_device_once_an_hour() {
    let mut history = RepairHistory::default();

    assert!(history.allow(device(1), start()));
    assert!(!history.allow(device(1), start() + HOUR - MILLISECOND));
    assert!(
        history.allow(device(2), start()),
        "another device has its own share"
    );
    assert!(history.allow(device(1), start() + HOUR));
}

#[test]
fn repairs_one_contact_five_times_a_day() {
    let mut history = RepairHistory::default();
    for number in 1..=5 {
        assert!(history.allow(device(number), start()), "{number}");
    }

    assert!(!history.allow(device(6), start() + DAY - MILLISECOND));
    assert!(history.allow(device(6), start() + DAY));
    assert_eq!(history.made().len(), 1, "what is a day old is dropped");
}

#[test]
fn a_clock_set_back_gives_no_new_repairs() {
    let mut history = RepairHistory::default();
    assert!(history.allow(device(1), start()));

    assert!(!history.allow(device(1), start() - 3 * DAY));
}

#[test]
fn a_refused_repair_uses_none_of_the_share() {
    let mut history = RepairHistory::default();
    assert!(history.allow(device(1), start()));
    for _ in 0..10 {
        assert!(!history.allow(device(1), start()));
    }

    assert_eq!(history.made(), [(device(1), start())]);
}

fn remedy_for(failure: ProtocolFailure, is_trusted: bool, history: &mut RepairHistory) -> Remedy {
    remedy(failure, is_trusted, history, device(1), start())
}

#[test]
fn only_a_repairable_failure_of_a_trusted_sender_is_repaired() {
    let mut history = RepairHistory::default();
    for failure in [ProtocolFailure::Duplicate, ProtocolFailure::Malformed] {
        assert_eq!(remedy_for(failure, true, &mut history), Remedy::Discard);
    }
    assert_eq!(
        remedy_for(ProtocolFailure::Repairable, false, &mut history),
        Remedy::Discard
    );
    assert_eq!(history.made(), [], "none of these starts a repair");

    assert_eq!(
        remedy_for(ProtocolFailure::Repairable, true, &mut history),
        Remedy::Repair
    );
    assert_eq!(
        remedy_for(ProtocolFailure::Repairable, true, &mut history),
        Remedy::Discard,
        "the share is used up"
    );
}

#[test]
fn a_changed_identity_suspends_and_is_never_repaired() {
    let mut history = RepairHistory::default();

    for is_trusted in [true, false] {
        assert_eq!(
            remedy_for(ProtocolFailure::ChangedIdentity, is_trusted, &mut history),
            Remedy::Suspend
        );
    }
    assert_eq!(history.made(), []);
}
