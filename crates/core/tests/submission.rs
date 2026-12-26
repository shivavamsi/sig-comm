//! What each answer from Signal means for a part, how long to wait before trying again, and when a
//! send is refused or stopped.

use std::time::{Duration, SystemTime};

use sig_comm_core::account::DeviceId;
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::retry::{is_expired, next_attempt, wait_after};
use sig_comm_core::send_permission::{
    ChatState, SendRefusal, reason_to_stop, refusal_to_accept, text_to_send,
};
use sig_comm_core::send_state::{
    AcceptedSend, FailureReason, PartState, SendId, SendOutcome, SendResult,
};
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_core::text_message::EventId;
use sig_comm_core::trust::{ApprovalId, Contact, Identity};

const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const OFF: ChatTimer = ChatTimer {
    seconds: 0,
    version: 2,
};
const ON: ChatTimer = ChatTimer {
    seconds: 3_600,
    version: 3,
};

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000 + seconds)
}

fn alex(approval: u8) -> Contact {
    Contact {
        approval: ApprovalId::from_bytes([approval; 16]),
        account: ALEX,
        name: Name::parse("alex").expect("a name"),
        identity: Identity::from_bytes(&[5; 33]).expect("an identity"),
    }
}

fn accepted_for(approval: u8) -> AcceptedSend {
    AcceptedSend {
        id: SendId::from_bytes([1; 16]),
        event: EventId::from_bytes([2; 16]),
        link: LinkNumber::saved(1),
        approval: ApprovalId::from_bytes([approval; 16]),
        chat: ALEX.into(),
        queued: at(0),
        expires: at(100),
        total_parts: 1,
    }
}

fn open_chat(contact: &Contact) -> ChatState<'_> {
    ChatState {
        contact: Some(contact),
        is_suspended: false,
        timer: Some(OFF),
    }
}

#[test]
fn moves_a_part_as_each_answer_requires() {
    let devices = || vec![DeviceId::new(3).expect("a device")];
    let changed = SubmissionAnswer::DevicesChanged {
        missing: devices(),
        extra: Vec::new(),
        stale: Vec::new(),
    };
    for (answer, state, failure) in [
        (SubmissionAnswer::Accepted, PartState::Accepted, None),
        (changed, PartState::Waiting, None),
        (
            SubmissionAnswer::WaitRequested(Duration::from_secs(9)),
            PartState::Waiting,
            None,
        ),
        (SubmissionAnswer::Challenged(None), PartState::Waiting, None),
        (
            SubmissionAnswer::NoSuchAccount,
            PartState::Refused,
            Some(FailureReason::AccountNotFound),
        ),
        (SubmissionAnswer::InDoubt, PartState::Uncertain, None),
    ] {
        assert_eq!(answer.part_state(), state, "{answer:?}");
        assert_eq!(answer.failure(), failure, "{answer:?}");
        assert!(PartState::Attempting.can_become(state), "{answer:?}");
    }
}

#[test]
fn waits_longer_after_each_attempt_up_to_five_minutes() {
    let waits: Vec<u64> = (1..=12).map(|made| wait_after(made).as_secs()).collect();

    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300, 300]);
    assert_eq!(wait_after(0), Duration::from_secs(1));
    assert_eq!(wait_after(u32::MAX), Duration::from_secs(300));
}

#[test]
fn waits_as_long_as_signal_asks_when_that_is_longer() {
    let hour = Duration::from_secs(3_600);

    assert_eq!(next_attempt(at(0), 1, Some(hour)), at(3_600));
    assert_eq!(next_attempt(at(0), 4, Some(Duration::from_secs(2))), at(8));
    assert_eq!(next_attempt(at(0), 2, None), at(2));
}

#[test]
fn expires_a_send_at_its_time_and_not_before() {
    assert!(!is_expired(at(100), at(99)));
    assert!(is_expired(at(100), at(100)));
    assert!(is_expired(at(100), at(5_000)));
}

#[test]
fn takes_text_of_2048_bytes_and_neither_more_nor_none() {
    let longest = "é".repeat(1_024);

    assert_eq!(
        text_to_send(&longest).map(|text| text.as_str().len()),
        Ok(2_048)
    );
    assert_eq!(
        text_to_send(&format!("{longest}a")),
        Err(SendRefusal::TextTooLong)
    );
    assert_eq!(text_to_send(""), Err(SendRefusal::TextEmpty));
}

#[test]
fn accepts_a_send_only_to_a_contact_whose_timer_is_known_to_be_off() {
    let contact = alex(1);
    let open = open_chat(&contact);
    for (chat, refusal) in [
        (open, None),
        // A group or anyone else who is not a contact.
        (
            ChatState {
                contact: None,
                ..open
            },
            Some(SendRefusal::DeniedChat),
        ),
        (
            ChatState {
                is_suspended: true,
                ..open
            },
            Some(SendRefusal::Suspended),
        ),
        (
            ChatState {
                timer: None,
                ..open
            },
            Some(SendRefusal::TimerUnknown),
        ),
        (
            ChatState {
                timer: Some(ON),
                ..open
            },
            Some(SendRefusal::TimerActive),
        ),
    ] {
        assert_eq!(refusal_to_accept(chat), refusal, "{chat:?}");
    }
}

#[test]
fn stops_an_accepted_send_once_it_may_no_longer_go_out() {
    let contact = alex(1);
    let approved_again = alex(2);
    let open = open_chat(&contact);
    let send = accepted_for(1);
    for (chat, now, reason) in [
        (open, at(99), None),
        (open, at(100), Some(FailureReason::Expired)),
        (
            ChatState {
                contact: None,
                ..open
            },
            at(0),
            Some(FailureReason::AccessRemoved),
        ),
        (
            open_chat(&approved_again),
            at(0),
            Some(FailureReason::AccessRemoved),
        ),
        (
            ChatState {
                is_suspended: true,
                ..open
            },
            at(0),
            Some(FailureReason::IdentityChanged),
        ),
        (
            ChatState {
                timer: None,
                ..open
            },
            at(0),
            Some(FailureReason::TimerUnknown),
        ),
        (
            ChatState {
                timer: Some(ON),
                ..open
            },
            at(0),
            Some(FailureReason::TimerActive),
        ),
    ] {
        assert_eq!(reason_to_stop(&send, chat, now), reason, "{chat:?}");
    }
}

#[test]
fn stops_the_whole_send_once_any_part_is_in_doubt() {
    use PartState::{Accepted, Attempting, Refused, Skipped, Uncertain, Waiting};
    for (parts, outcome, confirmed) in [
        // Interrupted before anything was handed over.
        ([Waiting, Waiting, Waiting], SendOutcome::Failed, 0),
        // The answer was lost.
        ([Accepted, Attempting, Waiting], SendOutcome::Unknown, 1),
        // A server error, or an answer that says nothing.
        ([Accepted, Uncertain, Waiting], SendOutcome::Unknown, 1),
        ([Accepted, Refused, Skipped], SendOutcome::Failed, 1),
    ] {
        let result = SendResult::ending(&parts, FailureReason::Expired);

        assert_eq!(result.outcome, outcome, "{parts:?}");
        assert_eq!((result.confirmed_parts, result.total_parts), (confirmed, 3));
    }
    // Nothing moves on from a part in doubt, so it is never tried again.
    for next in [Waiting, Attempting, Accepted, Refused, Uncertain, Skipped] {
        assert!(!Uncertain.can_become(next), "{next:?}");
    }
}

#[test]
fn says_what_a_refusal_shows_about_the_list_of_devices() {
    let device = |number| DeviceId::new(number).expect("a device");
    let mismatch = |missing: &[u8], extra: &[u8], stale: &[u8]| {
        let devices = |numbers: &[u8]| numbers.iter().copied().map(device).collect();
        SubmissionAnswer::DevicesChanged {
            missing: devices(missing),
            extra: devices(extra),
            stale: devices(stale),
        }
    };
    for (answer, outdated, is_incomplete) in [
        (mismatch(&[3], &[], &[]), vec![], true),
        (mismatch(&[], &[4], &[]), vec![device(4)], false),
        (mismatch(&[], &[], &[5]), vec![device(5)], true),
        (mismatch(&[3], &[4], &[5]), vec![device(4), device(5)], true),
        (mismatch(&[], &[], &[]), vec![], false),
        (SubmissionAnswer::Accepted, vec![], false),
        (SubmissionAnswer::InDoubt, vec![], false),
    ] {
        assert_eq!(answer.outdated_devices(), outdated, "{answer:?}");
        assert_eq!(answer.lacks_devices(), is_incomplete, "{answer:?}");
    }
}
