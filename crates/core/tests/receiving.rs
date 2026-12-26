#![allow(clippy::panic, reason = "a test fails by panicking")]

use std::time::{Duration, SystemTime};

use sig_comm_core::admission::{Admission, DiscardReason, Meaning, admit};
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::delivery_identity::{DeliveryIdentity, ServerId};
use sig_comm_core::limits::MAXIMUM_TEXT_BYTES;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::sender_rate::accepted;
use sig_comm_core::text_message::TextMessage;

fn at(milliseconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(1_000_000_000 + milliseconds)
}

fn text(content: &str) -> TextMessage {
    TextMessage::new(content.to_owned()).expect("a text")
}

/// The times kept after accepting a message at each of `arrivals`, all of which must be taken.
fn accepted_at(arrivals: impl IntoIterator<Item = u64>, limit: u32) -> Vec<SystemTime> {
    arrivals.into_iter().fold(Vec::new(), |times, arrival| {
        accepted(&times, at(arrival), limit).expect("within the limit")
    })
}

#[test]
fn takes_20_messages_in_a_minute_and_not_a_21st() {
    let times = accepted_at((0..20).map(|number| number * 100), 20);

    assert_eq!(accepted(&times, at(2_000), 20), None);
    assert_eq!(accepted(&times, at(59_999), 20), None);
    assert!(accepted(&times, at(60_000), 20).is_some());
}

#[test]
fn keeps_only_the_times_that_still_count() {
    let times = accepted_at([0, 30_000, 60_000, 120_000], 2);
    assert_eq!(times, [at(120_000)]);
}

#[test]
fn applies_the_configured_limit() {
    let times = accepted_at([0], 1);
    assert_eq!(accepted(&times, at(1), 1), None);
    assert!(accepted(&times, at(1), 2).is_some());
}

#[test]
fn counts_later_arrivals_against_a_message_judged_late() {
    // A message that waited for room is judged after ones that arrived later.
    let times = accepted_at([30_000, 40_000], 2);

    assert_eq!(accepted(&times, at(0), 2), None);
    let times = accepted_at([70_000, 80_000], 2);
    let with_the_old_one = accepted(&times, at(0), 2).expect("a minute before both");
    assert_eq!(accepted(&with_the_old_one, at(80_001), 2), None);
}

#[test]
fn does_not_let_times_from_before_the_clock_was_set_back_stop_a_sender() {
    let times = accepted_at([600_000, 600_001], 2);
    assert!(accepted(&times, at(0), 2).is_some());
}

#[test]
fn takes_the_first_timer_it_sees_as_the_chats() {
    let off = ChatTimer {
        seconds: 0,
        version: 0,
    };
    assert_eq!(ChatTimer::updated(None, off), Some(off));
    assert!(!off.is_active());
}

#[test]
fn never_goes_back_to_an_older_timer() {
    let known = ChatTimer {
        seconds: 60,
        version: 3,
    };
    let seen = |seconds, version| ChatTimer::updated(Some(known), ChatTimer { seconds, version });

    assert_eq!(seen(0, 2), None);
    assert_eq!(seen(0, 0), None);
    assert_eq!(seen(60, 3), None);
    // Two devices changed it at once: the later one stands, as in Signal's apps.
    assert_eq!(
        seen(0, 3),
        Some(ChatTimer {
            seconds: 0,
            version: 3
        })
    );
    assert_eq!(
        seen(60, 4),
        Some(ChatTimer {
            seconds: 60,
            version: 4
        })
    );
    assert!(known.is_active());
}

#[test]
fn takes_a_text_of_at_most_65536_bytes() {
    assert_eq!(MAXIMUM_TEXT_BYTES, 65_536);
    assert!(TextMessage::new("a".repeat(65_536)).is_some());
    assert!(TextMessage::new("a".repeat(65_537)).is_none());
    // Counted in bytes, not characters.
    assert!(TextMessage::new("é".repeat(32_769)).is_none());
    assert!(TextMessage::new(String::new()).is_none());
}

#[test]
fn never_shows_what_a_text_says() {
    let shown = format!("{:?}", text("the secret plan"));
    assert!(!shown.contains("secret"), "{shown}");
}

#[test]
fn saves_a_text_and_counts_it_towards_the_senders_minute() {
    let meaning = Meaning::Text {
        text: text("hello"),
        timer: None,
    };

    assert_eq!(
        admit(meaning, &[], at(5), 20),
        Admission::Save(text("hello"), vec![at(5)])
    );
}

#[test]
fn discards_a_text_over_the_limit() {
    let meaning = Meaning::Text {
        text: text("hello"),
        timer: None,
    };

    assert_eq!(
        admit(meaning, &[at(0)], at(5), 1),
        Admission::Discard(DiscardReason::RateLimited)
    );
}

#[test]
fn counts_nothing_towards_the_minute_for_what_is_not_saved() {
    let discarded = Meaning::Discard {
        reason: DiscardReason::Unsupported,
        timer: None,
    };
    let control = Meaning::Control { timer: None };
    let echo = Meaning::SentByUs {
        to: AccountId::from_bytes([1; 16]),
        timer: None,
    };

    assert_eq!(
        admit(discarded, &[], at(0), 1),
        Admission::Discard(DiscardReason::Unsupported)
    );
    assert_eq!(admit(control, &[], at(0), 1), Admission::Nothing);
    assert_eq!(admit(echo, &[], at(0), 1), Admission::Nothing);
}

#[test]
fn names_every_reason_as_the_app_protocol_does() {
    let names: Vec<_> = DiscardReason::ALL.map(DiscardReason::name).to_vec();
    assert_eq!(
        names,
        [
            "rate_limited",
            "text_too_large",
            "long_text",
            "disappearing",
            "unsupported",
            "unreadable",
            "withdrawn",
            "internal_fault",
            "unassigned",
            "no_listener",
            "group_not_approved",
            "not_a_member",
            "membership_unconfirmed",
            "not_a_contact",
        ]
    );
    // Stored with each count, so they never change.
    assert_eq!(
        DiscardReason::ALL.map(DiscardReason::stored_code),
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]
    );
}

#[test]
fn knows_a_delivery_by_its_link_and_signals_id() {
    let id = ServerId::parse("0f8fad5b-d9cb-469f-a165-70867728950e").expect("an ID");
    let first = DeliveryIdentity {
        link: LinkNumber::saved(1),
        server_id: id,
    };
    let second = DeliveryIdentity {
        link: LinkNumber::saved(2),
        server_id: id,
    };

    assert_ne!(first.key(), second.key());
    assert_eq!(
        first.key(),
        LinkNumber::saved(1).key(id.bytes()),
        "kept under its link"
    );
    assert_eq!(ServerId::parse("not an ID"), None);
    assert_eq!(ServerId::from_bytes(*id.bytes()), id);
}
