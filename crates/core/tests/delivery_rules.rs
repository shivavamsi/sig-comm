//! When a message is marked delayed, and in which order what is owed to an app is written.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use sig_comm_core::delay::is_delayed;
use sig_comm_core::replay::{Next, Replay};
use sig_comm_core::send_state::SendId;
use sig_comm_core::text_message::EventId;

const FIVE_MINUTES: Duration = Duration::from_mins(5);
const A_MILLISECOND: Duration = Duration::from_millis(1);
const JUST_UNDER: Duration = Duration::from_millis(299_999);

#[test]
fn marks_a_message_delayed_once_either_age_is_over_five_minutes() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
    let ago = |age: Duration| now.checked_sub(age).expect("after 1970");
    for (sent_age, received_age, is_late) in [
        (JUST_UNDER, Duration::ZERO, false),
        (FIVE_MINUTES, Duration::ZERO, false),
        (FIVE_MINUTES + A_MILLISECOND, Duration::ZERO, true),
        (FIVE_MINUTES, FIVE_MINUTES, false),
        (FIVE_MINUTES, FIVE_MINUTES + A_MILLISECOND, true),
        (Duration::ZERO, Duration::ZERO, false),
    ] {
        let found = is_delayed(Some(ago(sent_age)), ago(received_age), Some(now));
        assert_eq!(found, is_late, "{sent_age:?} {received_age:?}");
    }
}

#[test]
fn marks_a_message_delayed_when_a_time_cannot_be_trusted() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
    let later = now + A_MILLISECOND;

    assert!(is_delayed(None, now, Some(now)), "no time");
    assert!(
        is_delayed(Some(later), now, Some(now)),
        "sent in the future"
    );
    assert!(
        is_delayed(Some(now), later, Some(now)),
        "received in the future"
    );
    assert!(is_delayed(Some(now), now, None), "a clock in doubt");
}

fn event(number: u8) -> EventId {
    EventId::from_bytes([number; 16])
}

fn events(numbers: &[u8]) -> Vec<EventId> {
    numbers.iter().copied().map(event).collect()
}

/// Takes all that is written while `owed` stays as it is.
fn written(replay: &mut Replay, owed: &[u8]) -> Vec<Next> {
    let owed = events(owed);
    std::iter::from_fn(|| replay.next(&owed, &BTreeSet::new())).collect()
}

fn event_of(number: u8) -> Next {
    Next::Event(event(number))
}

#[test]
fn writes_what_waited_then_the_end_of_the_replay_then_what_is_new() {
    let mut replay = Replay::new(events(&[1, 2]));

    assert_eq!(
        written(&mut replay, &[1, 2, 3]),
        [event_of(1), event_of(2), Next::ReplayEnd, event_of(3)]
    );
    assert_eq!(written(&mut replay, &[1, 2, 3, 4]), [event_of(4)]);
}

#[test]
fn ends_the_replay_only_after_what_waited_and_is_held_back() {
    let owed = events(&[1, 2]);
    let held = BTreeSet::from([owed[0]]);
    let mut replay = Replay::new(owed.clone());

    assert_eq!(replay.next(&owed, &held), Some(event_of(2)));
    assert_eq!(replay.next(&owed, &held), None);

    assert_eq!(
        written(&mut replay, &[1, 2]),
        [event_of(1), Next::ReplayEnd]
    );
}

#[test]
fn ends_the_replay_without_what_is_held_once_it_waits_no_longer() {
    let owed = events(&[1, 2]);
    let held = BTreeSet::from([owed[0]]);
    let mut replay = Replay::new(owed.clone());
    assert_eq!(replay.next(&owed, &held), Some(event_of(2)));
    assert_eq!(replay.next(&owed, &held), None);

    replay.stop_waiting();

    assert_eq!(replay.next(&owed, &held), Some(Next::ReplayEnd));
    assert_eq!(replay.next(&owed, &held), None);
    assert_eq!(written(&mut replay, &[1, 2]), [event_of(1)]);
}

#[test]
fn ends_an_empty_replay_once() {
    let mut replay = Replay::new(Vec::new());

    assert_eq!(written(&mut replay, &[]), [Next::ReplayEnd]);
    assert_eq!(written(&mut replay, &[]), []);
}

#[test]
fn does_not_wait_for_what_is_gone_before_it_was_written() {
    let mut replay = Replay::new(events(&[1, 2]));

    let first = replay.next(&events(&[1, 2]), &BTreeSet::new());
    assert_eq!(first, Some(event_of(1)));
    // The second is withdrawn, and something new came in.
    assert_eq!(written(&mut replay, &[3]), [Next::ReplayEnd, event_of(3)]);
}

#[test]
fn writes_an_event_once_on_a_connection_however_often_it_is_still_owed() {
    let mut replay = Replay::new(events(&[1]));
    let first = written(&mut replay, &[1]);

    assert_eq!(first, [event_of(1), Next::ReplayEnd]);
    assert_eq!(written(&mut replay, &[1]), []);
}

#[test]
fn writes_event_and_send_ids_in_one_form_and_reads_no_other() {
    let bytes = [0x7a; 16];
    let digits = "7a".repeat(16);
    let written = format!("e-{digits}");
    let event = EventId::from_bytes(bytes);

    assert_eq!(event.to_string(), written);
    assert_eq!(EventId::as_written(&written), Some(event));
    assert_eq!(SendId::from_bytes(bytes).to_string(), format!("s-{digits}"));
    for other in [
        format!("e-{}", "7A".repeat(16)),
        format!("s-{digits}"),
        digits.clone(),
        format!("{written}0"),
        written.chars().take(written.len() - 1).collect(),
        format!("e-+{}", digits.chars().skip(1).collect::<String>()),
        "e-".to_owned(),
    ] {
        assert_eq!(EventId::as_written(&other), None, "{other}");
    }
}
