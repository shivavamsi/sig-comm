//! What an app may ask to send, when asking again is the same asking, how often parts may be
//! attempted and who goes next.

#![allow(clippy::panic, reason = "a test fails by panicking")]

use std::time::{Duration, SystemTime};

use sig_comm_core::client_request::{Kept, Repeat, TextFormat};
use sig_comm_core::fair_turns::Turns;
use sig_comm_core::limits::{CLIENT_ID_WINDOW, SEND_ATTEMPTS_PER_WINDOW, SEND_RATE_WINDOW};
use sig_comm_core::link::AccountId;
use sig_comm_core::name::Name;
use sig_comm_core::rate_limit::{counted, wait_for_room};
use sig_comm_core::send_request::Asked;
use sig_comm_core::send_state::SendId;

const MOMENT: Duration = Duration::from_millis(1);
const SEND: SendId = SendId::from_bytes([1; 16]);

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds)
}

fn asked() -> Asked {
    Asked {
        chat: Name::parse("alex").expect("a name"),
        text: "hello".to_owned(),
        format: TextFormat::Plain,
        quote_id: None,
        lifetime: Duration::from_hours(24),
    }
}

#[test]
fn takes_an_unknown_client_id_as_a_new_send() {
    assert_eq!(Repeat::of(None, &asked(), Some(at(0))), Repeat::New);
}

#[test]
fn answers_the_same_request_with_the_send_it_made() {
    let kept = Kept::Unfinished {
        send: SEND,
        asked: asked(),
    };

    assert_eq!(
        Repeat::of(Some(&kept), &asked(), Some(at(0))),
        Repeat::Same(SEND)
    );
}

#[test]
fn refuses_a_client_id_used_again_for_anything_else() {
    let kept = Kept::Unfinished {
        send: SEND,
        asked: asked(),
    };
    let changes: [fn(&mut Asked); 5] = [
        |asked| asked.chat = Name::parse("sam").expect("a name"),
        |asked| asked.text.push('!'),
        |asked| asked.format = TextFormat::Markdown,
        |asked| asked.quote_id = Some("e-1".to_owned()),
        |asked| asked.lifetime = Duration::from_secs(1),
    ];
    for change in changes {
        let mut other = asked();
        change(&mut other);

        assert_eq!(
            Repeat::of(Some(&kept), &other, Some(at(0))),
            Repeat::Conflict
        );
    }
}

#[test]
fn keeps_only_the_send_id_for_a_day_after_the_result() {
    let kept = Kept::Ended {
        send: SEND,
        at: at(100),
    };
    let mut other = asked();
    other.text = "something else".to_owned();
    let last = at(100) + CLIENT_ID_WINDOW - MOMENT;

    assert_eq!(
        Repeat::of(Some(&kept), &other, Some(last)),
        Repeat::Same(SEND)
    );
    assert_eq!(
        Repeat::of(Some(&kept), &other, Some(last + MOMENT)),
        Repeat::New
    );
    // A clock set back does not make it forgotten, nor does a time that is in doubt.
    assert_eq!(
        Repeat::of(Some(&kept), &other, Some(at(0))),
        Repeat::Same(SEND)
    );
    assert_eq!(Repeat::of(Some(&kept), &other, None), Repeat::Same(SEND));
}

#[test]
fn allows_thirty_attempts_in_any_minute() {
    let mut attempts: Vec<SystemTime> = (0..29).map(at).collect();
    assert_eq!(wait_for_room(&counted(&attempts, at(29)), at(29)), None);
    attempts.push(at(29));
    assert_eq!(attempts.len(), SEND_ATTEMPTS_PER_WINDOW);

    let wait = wait_for_room(&counted(&attempts, at(30)), at(30)).expect("full");

    let allowed = at(30) + wait;
    assert_eq!(allowed, at(0) + SEND_RATE_WINDOW + MOMENT);
    assert!(wait_for_room(&counted(&attempts, allowed - MOMENT), allowed - MOMENT).is_some());
    assert_eq!(wait_for_room(&counted(&attempts, allowed), allowed), None);
}

#[test]
fn counts_an_attempt_dated_later_than_now_as_made_now() {
    let attempts = vec![at(10_000); SEND_ATTEMPTS_PER_WINDOW];

    let kept = counted(&attempts, at(0));

    assert_eq!(kept, vec![at(0); SEND_ATTEMPTS_PER_WINDOW]);
    assert_eq!(wait_for_room(&kept, at(0)), Some(SEND_RATE_WINDOW + MOMENT));
    assert_eq!(counted(&kept, at(61)), []);
}

fn chat(number: u8) -> AccountId {
    AccountId::from_bytes([number; 16])
}

/// The order in which the parts listed, oldest first, are taken.
fn taken_in_turn(mut due: Vec<(&str, u8)>) -> Vec<(&str, u8)> {
    let mut turns = Turns::default();
    let mut order = Vec::new();
    while !due.is_empty() {
        let listed: Vec<(&str, AccountId)> = due
            .iter()
            .map(|&(app, number)| (app, chat(number)))
            .collect();
        let next = turns.next(&listed).expect("something is due");
        let (app, number) = due.remove(next);
        turns.took(app, chat(number));
        order.push((app, number));
    }
    order
}

#[test]
fn goes_around_the_apps_and_then_around_each_apps_chats() {
    // Oldest first: one app has much in one chat, another two chats, and a third one.
    let due = vec![
        ("agent", 1),
        ("agent", 1),
        ("agent", 1),
        ("bot", 2),
        ("bot", 3),
        ("bot", 2),
        ("cli", 4),
    ];
    let order = taken_in_turn(due);

    assert_eq!(
        order,
        [
            ("agent", 1),
            ("bot", 2),
            ("cli", 4),
            ("agent", 1),
            ("bot", 3),
            ("agent", 1),
            ("bot", 2),
        ]
    );
}

#[test]
fn gives_three_apps_the_same_turns_however_much_one_has_queued() {
    // Sixty parts: one app queued forty of them before the others queued any.
    let due = [("agent", 1); 40]
        .into_iter()
        .chain([("bot", 2); 5])
        .chain([("bot", 3); 5])
        .chain([("cli", 4); 10])
        .collect();

    let order = taken_in_turn(due);

    for app in ["agent", "bot", "cli"] {
        let turns = order.iter().take(30).filter(|(taker, _)| *taker == app);
        assert_eq!(turns.count(), 10, "{app}");
    }
}
