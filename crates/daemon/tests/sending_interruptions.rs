//! Every accepted send ends with one result, and nothing is sent a second time on a guess,
//! whatever stops, fails or changes while it is on its way.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use sig_comm_core::account::{DeviceId, RecordKind};
use sig_comm_core::clock::Clock;
use sig_comm_core::formatting::Part;
use sig_comm_core::health::Warnings;
use sig_comm_core::limits::Collection;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::{OurIdentity, ProtocolRecords as _, RecordKey};
use sig_comm_core::send_permission::SendRefusal;
use sig_comm_core::send_state::{FailureReason, SendId, SendOutcome, SendResult};
use sig_comm_core::submission::DeviceLookupFailure;
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_core::text_message::{EventId, TextMessage};
use sig_comm_core::trust::Contact;
use sig_comm_core::withdrawal::Withdrawn;
use sig_comm_daemon::state::{DaemonState, Reloaded, SendCommand, SendStep, StateCommand};
use sig_comm_daemon::state_thread::Worker as _;
use sig_comm_signal::identity::public_identity;
use sig_comm_signal::simulation::messages::{Flag, Written};
use sig_comm_signal::simulation::{Received, is_phone_link, our_identity};
use sig_comm_store::{NewSend, Purpose, SendHold, Store};
use support::connection::within;
use support::gateway::{A_WHILE, ALEX, APPROVAL, BLAKE, Gateway, link_of, save_timer};
use support::{Base, FIRST_ACCOUNT, FakeHost, fill_new_work, linked_to, report, run_again};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, sleep_until};

const STRANGER: AccountId = AccountId::from_bytes([0x77; 16]);
const AN_HOUR: Duration = Duration::from_hours(1);

fn sent(confirmed: u16) -> SendResult {
    SendResult {
        outcome: SendOutcome::Sent,
        reason: None,
        confirmed_parts: confirmed,
        total_parts: 1,
        members: None,
    }
}

fn failed(reason: FailureReason) -> SendResult {
    SendResult {
        outcome: SendOutcome::Failed,
        reason: Some(reason),
        confirmed_parts: 0,
        total_parts: 1,
        members: None,
    }
}

const UNKNOWN: SendResult = SendResult {
    outcome: SendOutcome::Unknown,
    reason: Some(FailureReason::Uncertain),
    confirmed_parts: 0,
    total_parts: 1,
    members: None,
};

/// What each of our other devices has been given a copy of since this was last asked.
fn copies_read(gateway: &Gateway) -> Vec<(u8, String)> {
    let read = gateway.phone.reads();
    read.into_iter()
        .map(|copy| {
            assert_eq!(copy.copy_of_message_to, Some(ALEX));
            (copy.device, copy.text)
        })
        .collect()
}

fn copy_of(device: u8, text: &str) -> (u8, String) {
    (device, text.to_owned())
}

fn texts(read: &[Received]) -> Vec<&str> {
    read.iter().map(|message| message.text.as_str()).collect()
}

/// The texts Alex's devices have read since this was last asked.
fn texts_read(gateway: &Gateway) -> Vec<String> {
    let read = gateway.alex.reads();
    read.into_iter().map(|message| message.text).collect()
}

#[tokio::test(start_paused = true)]
async fn sends_a_text_the_contact_reads_once_and_keeps_only_its_result() {
    let mut gateway = Gateway::new().await;

    let send = gateway.send("SECRET-never-kept");
    sleep(A_WHILE).await;

    let read = gateway.alex.reads();
    assert_eq!(texts(&read), ["SECRET-never-kept"]);
    assert_eq!((read[0].device, read[0].timer_version), (1, Some(1)));
    assert_eq!(read[0].phone_link, None);
    assert_eq!(gateway.signal().submissions(), 1);
    // For our own devices only: Alex's session came with Alex's message.
    assert_eq!(gateway.signal().device_lookups(), 1);
    let store = gateway.stop().await;
    let (_, result) = store.send_result(send).expect("read").expect("a result");
    assert_eq!(result, sent(1));
    assert_eq!(store.unfinished_parts(link_of(&store)).expect("read"), []);
}

#[tokio::test(start_paused = true)]
async fn starts_a_session_with_a_contact_who_has_not_written() {
    let mut gateway = Gateway::never_written().await;

    let send = gateway.send("first words");
    sleep(A_WHILE).await;

    assert_eq!(texts(&gateway.alex.reads()), ["first words"]);
    // For our own devices and for Alex's.
    assert_eq!(gateway.signal().device_lookups(), 2);
    assert_eq!(gateway.results([send]).await, [Some(sent(1))]);
}

#[tokio::test(start_paused = true)]
async fn sends_the_texts_of_a_chat_in_the_order_they_were_accepted() {
    let mut gateway = Gateway::new().await;

    let sends = ["one", "two", "three"].map(|text| gateway.send(text));
    sleep(A_WHILE).await;

    assert_eq!(texts(&gateway.alex.reads()), ["one", "two", "three"]);
    assert_eq!(gateway.results(sends).await, [Some(sent(1)); 3]);
}

#[tokio::test(start_paused = true)]
async fn calls_a_send_unknown_when_the_answer_is_lost_and_never_sends_it_again() {
    let mut gateway = Gateway::new().await;
    gateway.signal().lose_next_submission_answer();

    let send = gateway.send("only once");
    sleep(A_WHILE).await;
    gateway.restart().await;
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().submissions(), 1);
    assert_eq!(texts(&gateway.alex.reads()), ["only once"]);
    assert_eq!(gateway.results([send]).await, [Some(UNKNOWN)]);
}

/// Several parts, as later features split a long text into them.
#[tokio::test(start_paused = true)]
async fn skips_the_rest_of_a_send_whose_answer_was_lost_halfway() {
    let mut gateway = Gateway::new().await;
    let send = SendId::from_bytes([7; 16]);
    let texts = ["one", "two", "three"]
        .map(|text| Part::plain(TextMessage::new(text.to_owned()).expect("a text")));
    let now = gateway.computer.clock.true_time();
    let mut store = gateway.stop().await;
    let new = NewSend {
        id: send,
        event: EventId::from_bytes([9; 16]),
        approval: APPROVAL,
        chat: ALEX.into(),
        expires: now + AN_HOUR,
        parts: &texts,
        members: &[],
    };
    store
        .queue_send(link_of(&store), &new, now)
        .expect("accepted");
    drop(store);
    gateway
        .signal()
        .delay_submission_answers(Duration::from_secs(5));
    gateway.start().await;
    let signal = gateway.signal();
    // The copy of the first part is on its way, and the next submission is the second part.
    within(A_WHILE, || signal.copies() == 1).await;
    gateway.signal().lose_next_submission_answer();

    sleep(A_WHILE).await;
    gateway.restart().await;
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().submissions(), 2);
    assert_eq!(texts_read(&gateway), ["one", "two"]);
    let halfway = SendResult {
        confirmed_parts: 1,
        total_parts: 3,
        ..UNKNOWN
    };
    assert_eq!(gateway.results([send]).await, [Some(halfway)]);
}

#[tokio::test(start_paused = true)]
async fn calls_a_send_unknown_when_it_is_killed_while_signal_has_the_part() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .delay_submission_answers(Duration::from_secs(20));
    let send = gateway.send("only once");
    let signal = gateway.signal();
    within(A_WHILE, || signal.submissions() == 1).await;

    gateway.daemon.take().expect("running").crash().await;
    gateway.start().await;
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().submissions(), 1);
    assert_eq!(gateway.results([send]).await, [Some(UNKNOWN)]);
}

#[tokio::test(start_paused = true)]
async fn calls_a_send_unknown_when_the_connection_ends_while_signal_has_the_part() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .delay_submission_answers(Duration::from_secs(20));
    let send = gateway.send("only once");
    let signal = gateway.signal();
    within(A_WHILE, || signal.submissions() == 1).await;

    gateway.signal().drop_connection();
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().submissions(), 1);
    assert_eq!(gateway.results([send]).await, [Some(UNKNOWN)]);
}

#[tokio::test(start_paused = true)]
async fn keeps_a_send_that_no_failure_has_let_reach_signal() {
    let mut gateway = Gateway::never_written().await;
    // The lookup of the keys goes into a connection that carries nothing, and then there is none.
    gateway.signal().silence_connection();
    let send = gateway.send("whenever you can");
    sleep(A_WHILE).await;
    gateway.computer.set_network(false);
    sleep(AN_HOUR).await;
    assert_eq!(gateway.signal().submissions(), 0);
    gateway.restart_offline().await;

    gateway.computer.set_network(true);
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().submissions(), 1);
    assert_eq!(texts(&gateway.alex.reads()), ["whenever you can"]);
    assert_eq!(gateway.results([send]).await, [Some(sent(1))]);
}

#[tokio::test(start_paused = true)]
async fn keeps_the_order_of_a_chat_while_its_first_text_waits_to_be_tried_again() {
    let mut gateway = Gateway::new().await;
    let refused = SubmissionAnswer::DevicesChanged {
        missing: Vec::new(),
        extra: Vec::new(),
        stale: Vec::new(),
    };
    gateway.signal().answer_next_submission(refused);

    let first = gateway.send("first");
    let second = gateway.send("second");
    sleep(AN_HOUR).await;

    assert_eq!(texts(&gateway.alex.reads()), ["first", "second"]);
    assert_eq!(gateway.results([first, second]).await, [Some(sent(1)); 2]);
}

#[tokio::test(start_paused = true)]
async fn holds_every_chat_back_for_as_long_as_signal_asks() {
    let mut gateway = Gateway::new().await;
    let mut blake = gateway.with_blake().await;
    gateway.delivers(&blake.writes(&Written::text("hi"))).await;
    let wait = SubmissionAnswer::WaitRequested(AN_HOUR);
    gateway.signal().answer_next_submission(wait);

    gateway.send("for alex");
    sleep(A_WHILE).await;
    gateway.try_send(BLAKE, "for blake").expect("accepted");
    sleep(A_WHILE).await;

    assert_eq!(gateway.signal().submissions(), 1);
    sleep(AN_HOUR).await;
    assert_eq!(texts(&blake.reads()), ["for blake"]);
    assert_eq!(texts(&gateway.alex.reads()), ["for alex"]);
}

#[tokio::test(start_paused = true)]
async fn keeps_every_chat_waiting_as_long_as_signal_asked_across_a_restart() {
    let mut gateway = Gateway::new().await;
    let mut blake = gateway.with_blake().await;
    gateway.delivers(&blake.writes(&Written::text("hi"))).await;
    let wait = SubmissionAnswer::WaitRequested(AN_HOUR);
    gateway.signal().answer_next_submission(wait);
    gateway.send("for alex");
    sleep(A_WHILE).await;

    drop(gateway.stop().await);
    gateway.start().await;
    gateway.try_send(BLAKE, "for blake").expect("accepted");
    sleep(AN_HOUR / 2).await;
    assert_eq!(gateway.signal().submissions(), 1);
    sleep(AN_HOUR).await;

    assert_eq!(texts(&blake.reads()), ["for blake"]);
}

#[tokio::test(start_paused = true)]
async fn waits_when_signal_asks_it_of_a_copy() {
    let gateway = Gateway::new().await;
    // The part is taken, and the wait is asked in answer to its copy.
    let signal = gateway.signal();
    signal.answer_next_submission(SubmissionAnswer::Accepted);
    signal.answer_next_submission(SubmissionAnswer::WaitRequested(AN_HOUR));
    gateway.send("first");
    sleep(A_WHILE).await;
    assert_eq!(gateway.signal().copies(), 1);

    gateway.send("second");
    sleep(A_WHILE).await;

    assert_eq!(gateway.signal().submissions(), 1);
    sleep(AN_HOUR).await;
    assert_eq!(gateway.signal().submissions(), 2);
}

#[tokio::test(start_paused = true)]
async fn keeps_a_part_nobody_took_for_the_next_turn() {
    let gateway = Gateway::new().await;
    gateway.send("first");
    sleep(A_WHILE).await;
    gateway.computer.set_network(false);
    sleep(A_WHILE).await;
    gateway.send("second");

    gateway.drop_next_step();

    let step = gateway.step();
    assert!(matches!(step, SendStep::Submit { .. }), "{step:?}");
}

#[tokio::test(start_paused = true)]
async fn keeps_a_copy_nobody_took_for_the_next_turn() {
    let gateway = with_a_copy_waiting("second").await;

    gateway.drop_next_step();

    let step = gateway.step();
    assert!(matches!(step, SendStep::Copy { .. }), "{step:?}");
}

#[tokio::test(start_paused = true)]
async fn sends_nothing_while_the_time_is_in_doubt() {
    let gateway = Gateway::new().await;
    gateway.computer.set_network(false);
    sleep(A_WHILE).await;
    gateway.send("queued before");

    gateway.computer.clock.set(Duration::ZERO, AN_HOUR);
    gateway.handle(StateCommand::SignalTime(gateway.computer.clock.true_time()));

    assert_eq!(
        gateway.try_send(ALEX, "queued after"),
        Err(SendRefusal::Unavailable)
    );
    let step = gateway.step();
    assert!(matches!(step, SendStep::Wait(_)), "{step:?}");
}

/// Room for no further suspension.
fn fill_suspensions(store: &mut Store) {
    for first in (0..1_000_u16).step_by(100) {
        store
            .write(Purpose::Completion, |transaction| {
                for number in first..first + 100 {
                    let mut other = [0xee; 16];
                    other[..2].copy_from_slice(&number.to_be_bytes());
                    let key = Store::suspension_key(FIRST_ACCOUNT, AccountId::from_bytes(other));
                    transaction.put_record(Collection::Suspensions, &key, &[5; 33])?;
                }
                Ok(())
            })
            .expect("saved");
    }
}

#[tokio::test(start_paused = true)]
async fn sends_nothing_while_a_changed_identity_cannot_be_saved() {
    let mut gateway = Gateway::new().await;
    let mut blake = gateway.with_blake().await;
    fill_suspensions(&mut gateway.stop().await);
    gateway.start().await;
    let wait = SubmissionAnswer::WaitRequested(AN_HOUR);
    gateway.signal().answer_next_submission(wait);
    gateway.send("waiting");
    sleep(A_WHILE).await;
    assert_eq!(gateway.signal().submissions(), 1);

    blake.change_identity();
    gateway.signal().send(&blake.first_message());
    sleep(AN_HOUR * 2).await;

    assert_eq!(gateway.signal().submissions(), 1);
    assert_eq!(
        gateway.try_send(ALEX, "more"),
        Err(SendRefusal::Unavailable)
    );
}

#[tokio::test(start_paused = true)]
async fn copies_to_our_devices_that_are_listed_now_after_one_was_removed() {
    let mut gateway = Gateway::new().await;
    gateway.phone.registers_device(3, 93);
    gateway.send("first");
    sleep(A_WHILE).await;
    assert_eq!(
        copies_read(&gateway),
        [copy_of(1, "first"), copy_of(3, "first")]
    );

    gateway.phone.removes_device(3);
    gateway.restart().await;
    gateway.send("second");
    sleep(A_WHILE).await;

    assert_eq!(copies_read(&gateway), [copy_of(1, "second")]);
}

#[tokio::test(start_paused = true)]
async fn starts_anew_with_a_device_of_ours_that_was_registered_again() {
    let mut gateway = Gateway::new().await;
    gateway.send("first");
    sleep(A_WHILE).await;
    assert_eq!(copies_read(&gateway), [copy_of(1, "first")]);

    gateway.phone.registers_device(1, 94);
    gateway.restart().await;
    gateway.send("second");
    sleep(A_WHILE).await;

    assert_eq!(copies_read(&gateway), [copy_of(1, "second")]);
}

#[tokio::test(start_paused = true)]
async fn leaves_out_a_listed_device_that_holds_another_identity_than_ours() {
    let gateway = Gateway::new().await;
    gateway.phone.lists_a_device_of_another_identity(3, 93);

    gateway.send("first");
    sleep(A_WHILE).await;

    // Signal refuses a copy that does not name every device it lists, so none arrives, but none
    // is written to that device either.
    assert_eq!(gateway.signal().copies(), 1);
}

#[tokio::test(start_paused = true)]
async fn starts_no_session_with_itself_when_it_is_listed_among_our_devices() {
    let mut gateway = Gateway::new().await;
    gateway.phone.registers_device(2, 92);

    gateway.send("first");
    sleep(A_WHILE).await;

    assert_eq!(copies_read(&gateway), [copy_of(1, "first")]);
    let mut store = gateway.stop().await;
    let ours = store
        .attempt(link_of(&store), |change| {
            change.session_devices(OurIdentity::Account, FIRST_ACCOUNT)
        })
        .expect("read")
        .expect("listed");
    assert_eq!(ours, [DeviceId::new(1).expect("a device")]);
}

#[tokio::test(start_paused = true)]
async fn waits_as_long_as_signal_asks_and_keeps_the_messages_time() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .answer_next_submission(SubmissionAnswer::WaitRequested(Duration::from_secs(600)));
    let accepted = gateway.computer.clock.true_time();

    let send = gateway.send("after the wait");
    let later = gateway.send("and then this");
    sleep(Duration::from_secs(590)).await;
    assert_eq!(gateway.signal().submissions(), 1);
    sleep(A_WHILE).await;

    let read = gateway.alex.reads();
    assert_eq!(texts(&read), ["after the wait", "and then this"]);
    let since_1970 = accepted
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after 1970");
    assert_eq!(
        u128::from(read[0].sent_milliseconds),
        since_1970.as_millis()
    );
    assert_eq!(gateway.results([send, later]).await, [Some(sent(1)); 2]);
}

#[tokio::test(start_paused = true)]
async fn waits_longer_after_each_refusal_up_to_five_minutes() {
    let mut gateway = Gateway::new().await;
    for _ in 0..10 {
        gateway
            .signal()
            .answer_next_submission(SubmissionAnswer::WaitRequested(Duration::ZERO));
    }

    let started = Instant::now();
    let send = gateway.send("patience");

    // The waits are 1, 2, 4, 8, 16, 32, 64, 128 and 256 seconds, and then 300.
    for (milliseconds, attempts) in [
        (500, 1),
        (1_500, 2),
        (2_500, 2),
        (3_500, 3),
        (250_000, 8),
        (500_000, 9),
        (520_000, 10),
        (800_000, 10),
        (820_000, 11),
    ] {
        sleep_until(started + Duration::from_millis(milliseconds)).await;
        assert_eq!(
            gateway.signal().submissions(),
            attempts,
            "after {milliseconds} ms"
        );
    }
    assert_eq!(texts(&gateway.alex.reads()), ["patience"]);
    assert_eq!(gateway.results([send]).await, [Some(sent(1))]);
}

#[tokio::test(start_paused = true)]
async fn sends_to_every_device_once_signal_names_them() {
    let mut gateway = Gateway::new().await;
    gateway.alex.registers_device(2, 99);

    let send = gateway.send("to all of you");
    sleep(A_WHILE).await;

    let read = gateway.alex.reads();
    let devices: Vec<u8> = read.iter().map(|message| message.device).collect();
    assert_eq!(devices, [1, 2]);
    assert_eq!(gateway.signal().submissions(), 2);
    // For our own devices, and for Alex's once Signal named the new one.
    assert_eq!(gateway.signal().device_lookups(), 2);

    gateway.alex.removes_device(2);
    let after = gateway.send("just you");
    sleep(A_WHILE).await;

    assert_eq!(texts(&gateway.alex.reads()), ["just you"]);
    // A device that is gone is only left out, without asking.
    assert_eq!(gateway.signal().device_lookups(), 2);
    assert_eq!(gateway.results([send, after]).await, [Some(sent(1)); 2]);
}

#[tokio::test(start_paused = true)]
async fn starts_anew_with_a_device_that_was_registered_again() {
    let mut gateway = Gateway::new().await;
    gateway.alex.registers_device(1, 4_321);

    let send = gateway.send("to your new phone");
    sleep(A_WHILE).await;

    assert_eq!(texts(&gateway.alex.reads()), ["to your new phone"]);
    assert_eq!(gateway.results([send]).await, [Some(sent(1))]);
}

#[tokio::test(start_paused = true)]
async fn asks_again_for_keys_it_could_not_get() {
    let mut gateway = Gateway::never_written().await;
    gateway
        .signal()
        .fail_next_device_lookup(DeviceLookupFailure::Unavailable);

    let send = gateway.send("first words");
    sleep(A_WHILE).await;

    assert_eq!(gateway.signal().device_lookups(), 2);
    assert_eq!(texts(&gateway.alex.reads()), ["first words"]);
    assert_eq!(gateway.results([send]).await, [Some(sent(1))]);
}

#[tokio::test(start_paused = true)]
async fn ends_a_waiting_send_when_its_contact_is_removed() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .answer_next_submission(SubmissionAnswer::WaitRequested(AN_HOUR));
    let send = gateway.send("never mind");
    sleep(A_WHILE).await;

    gateway.untrust("alex");
    sleep(AN_HOUR * 2).await;

    assert_eq!(gateway.signal().submissions(), 1);
    let removed = failed(FailureReason::AccessRemoved);
    assert_eq!(gateway.results([send]).await, [Some(removed)]);
}

#[tokio::test(start_paused = true)]
async fn ends_a_send_when_a_timer_starts_while_it_waits() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .answer_next_submission(SubmissionAnswer::WaitRequested(Duration::from_secs(600)));
    let send = gateway.send("do not keep this");
    sleep(A_WHILE).await;

    let timer = Written::empty().timer(60, 2).flagged(Flag::TimerUpdate);
    gateway.alex_writes(&timer).await;
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().submissions(), 1);
    let stopped = failed(FailureReason::TimerActive);
    assert_eq!(gateway.results([send]).await, [Some(stopped)]);
}

#[tokio::test(start_paused = true)]
async fn suspends_a_contact_whose_keys_show_another_identity() {
    let mut gateway = Gateway::never_written().await;
    gateway.alex.change_identity();

    let send = gateway.send("is that you?");
    sleep(A_WHILE).await;

    assert_eq!(gateway.signal().submissions(), 0);
    assert_eq!(
        gateway.try_send(ALEX, "and again"),
        Err(SendRefusal::Suspended)
    );
    let changed = failed(FailureReason::IdentityChanged);
    assert_eq!(gateway.results([send]).await, [Some(changed)]);
}

#[tokio::test(start_paused = true)]
async fn fails_a_send_once_its_time_is_up() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .answer_next_submission(SubmissionAnswer::WaitRequested(AN_HOUR * 25));

    let send = gateway.send("too late");
    sleep(AN_HOUR * 23 + Duration::from_mins(59)).await;
    assert_eq!(gateway.signal().submissions(), 1);
    sleep(Duration::from_mins(2)).await;

    let expired = failed(FailureReason::Expired);
    assert_eq!(gateway.results([send]).await, [Some(expired)]);
}

#[tokio::test(start_paused = true)]
async fn fails_what_expired_while_the_computer_slept() {
    let mut gateway = Gateway::new().await;
    gateway.computer.set_network(false);
    // The daemon notices that the connection is gone.
    sleep(A_WHILE).await;
    let send = gateway.send("too late");
    sleep(A_WHILE).await;

    gateway.computer.clock.computer_sleeps(AN_HOUR * 25);
    gateway.computer.set_network(true);
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().submissions(), 0);
    let expired = failed(FailureReason::Expired);
    assert_eq!(gateway.results([send]).await, [Some(expired)]);
}

#[tokio::test(start_paused = true)]
async fn holds_every_send_while_signal_asks_for_a_verification() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .answer_next_submission(SubmissionAnswer::Challenged(None));

    let sends = ["one", "two"].map(|text| gateway.send(text));
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().submissions(), 1);
    let warnings = gateway.warnings();
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("verification")),
        "{warnings:?}"
    );
    gateway.restart().await;
    sleep(AN_HOUR).await;
    assert_eq!(gateway.signal().submissions(), 1);
    assert_eq!(gateway.results(sends).await, [None, None]);
}

#[tokio::test(start_paused = true)]
async fn fails_every_send_to_an_account_that_is_gone() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .answer_next_submission(SubmissionAnswer::NoSuchAccount);

    let sends = ["one", "two"].map(|text| gateway.send(text));
    sleep(A_WHILE).await;

    assert_eq!(gateway.signal().submissions(), 1);
    let gone = failed(FailureReason::AccountNotFound);
    assert_eq!(gateway.results(sends).await, [Some(gone); 2]);
}

#[tokio::test(start_paused = true)]
async fn ties_the_phone_number_to_the_account_until_the_contact_writes_to_the_account() {
    let mut gateway = Gateway::quiet().await;
    gateway
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Phone);
    gateway
        .alex_writes(&Written::text("found your number"))
        .await;

    gateway.send("that was me");
    sleep(A_WHILE).await;
    let (phone_number_id, signature) = gateway.alex.reads()[0].phone_link.clone().expect("a link");

    gateway
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    gateway.alex_writes(&Written::text("got it")).await;
    gateway.send("good");
    sleep(A_WHILE).await;

    assert_eq!(gateway.alex.reads()[0].phone_link, None);
    let store = gateway.stop().await;
    let link = store.link().expect("read").expect("linked");
    let identity = |kind| {
        let record = store.protocol_record(link.number, kind, 0).expect("read");
        public_identity(&record.expect("saved")).expect("an identity")
    };
    assert_eq!(phone_number_id, link.phone_identity.bytes());
    assert!(is_phone_link(
        identity(RecordKind::PhoneIdentity).bytes(),
        identity(RecordKind::AccountIdentity).bytes(),
        &signature
    ));
}

#[tokio::test(start_paused = true)]
async fn refuses_a_chat_that_may_not_be_written_to() {
    let mut gateway = Gateway::quiet().await;
    assert_eq!(
        gateway.try_send(STRANGER, "hello"),
        Err(SendRefusal::DeniedChat)
    );
    assert_eq!(
        gateway.try_send(FIRST_ACCOUNT, "note to self"),
        Err(SendRefusal::DeniedChat)
    );
    assert_eq!(
        gateway.try_send(ALEX, "hello"),
        Err(SendRefusal::TimerUnknown)
    );

    gateway
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    let timed = Written::text("gone soon").timer(60, 2);
    gateway.alex_writes(&timed).await;
    assert_eq!(
        gateway.try_send(ALEX, "hello"),
        Err(SendRefusal::TimerActive)
    );

    let cleared = Written::empty().timer(0, 3).flagged(Flag::TimerUpdate);
    gateway.alex_writes(&cleared).await;
    assert_eq!(gateway.try_send(ALEX, ""), Err(SendRefusal::TextEmpty));
    let longest = "a".repeat(2_048);
    let too_long = format!("{longest}a");
    assert_eq!(
        gateway.try_send(ALEX, &too_long),
        Err(SendRefusal::TextTooLong)
    );
    gateway.send(&longest);
    sleep(A_WHILE).await;
    assert_eq!(texts(&gateway.alex.reads()), [longest.as_str()]);

    gateway.alex.change_identity();
    gateway
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    gateway.alex_writes(&Written::text("new phone")).await;
    assert_eq!(gateway.try_send(ALEX, "hello"), Err(SendRefusal::Suspended));
}

#[tokio::test(start_paused = true)]
async fn takes_no_send_while_it_cannot_serve() {
    let gateway = Gateway::new().await;

    gateway.handle(StateCommand::VersionExpired);

    assert_eq!(
        gateway.try_send(ALEX, "hello"),
        Err(SendRefusal::Unavailable)
    );
}

#[tokio::test(start_paused = true)]
async fn takes_no_more_than_500_waiting_parts() {
    let mut gateway = Gateway::new().await;
    gateway.computer.set_network(false);
    sleep(A_WHILE).await;
    for number in 0..500 {
        gateway.send(&number.to_string());
    }

    assert_eq!(
        gateway.try_send(ALEX, "one too many"),
        Err(SendRefusal::Capacity)
    );
    let store = gateway.stop().await;
    let waiting = store.unfinished_parts(link_of(&store)).expect("read");
    assert_eq!(waiting.len(), 500);
}

#[tokio::test(start_paused = true)]
async fn takes_no_send_without_room_for_it() {
    let mut gateway = Gateway::new().await;
    let mut store = gateway.stop().await;
    fill_new_work(&mut store);
    drop(store);
    gateway
        .computer
        .base
        .write_settings(&format!("data_budget_mb = 7\n{}", support::APP_WITH_ALEX));
    gateway.start().await;

    assert_eq!(
        gateway.try_send(ALEX, "no room"),
        Err(SendRefusal::Capacity)
    );
}

#[tokio::test(start_paused = true)]
async fn gives_waiting_and_unanswered_sends_their_results_before_a_relink_retires_them() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .delay_submission_answers(Duration::from_secs(20));
    let [at_signal, waiting] = ["one", "two"].map(|text| gateway.send(text));
    let signal = gateway.signal();
    within(A_WHILE, || signal.submissions() == 1).await;
    gateway.daemon.take().expect("running").crash().await;

    let mut store = gateway.computer.base.store();
    store
        .activate(
            &linked_to(FIRST_ACCOUNT),
            gateway.computer.clock.true_time(),
        )
        .expect("linked");
    store.retire_earlier_links().expect("retired");

    let result = |send| {
        let found = store.send_result(send).expect("read");
        found.map(|(_, result)| result)
    };
    assert_eq!(result(at_signal), Some(UNKNOWN));
    assert_eq!(result(waiting), Some(failed(FailureReason::Relinked)));
    assert_eq!(store.unfinished_parts(LinkNumber::saved(1)), Ok(Vec::new()));
}

#[tokio::test(start_paused = true)]
async fn shows_the_phone_what_was_sent_and_to_whom() {
    let mut gateway = Gateway::new().await;

    let send = gateway.send("see this on the phone");
    sleep(A_WHILE).await;

    let sent_to_alex = gateway.alex.reads();
    let copies = gateway.phone.reads();
    assert_eq!(texts(&copies), ["see this on the phone"]);
    assert_eq!(copies[0].copy_of_message_to, Some(ALEX));
    assert_eq!(
        (copies[0].sent_milliseconds, copies[0].timer_version),
        (
            sent_to_alex[0].sent_milliseconds,
            sent_to_alex[0].timer_version
        )
    );
    let store = gateway.stop().await;
    assert_eq!(store.sync_failures(), Ok(0));
    assert_eq!(store.waiting_copies(link_of(&store)), Ok(Vec::new()));
    let (_, result) = store.send_result(send).expect("read").expect("a result");
    assert_eq!(result, sent(1));
}

#[tokio::test(start_paused = true)]
async fn tries_a_copy_once_and_leaves_the_result_as_it_is() {
    let another_device = DeviceId::new(9).expect("a device");
    for answer in [
        SubmissionAnswer::InDoubt,
        SubmissionAnswer::NoSuchAccount,
        SubmissionAnswer::WaitRequested(Duration::from_secs(5)),
        SubmissionAnswer::Challenged(None),
        SubmissionAnswer::DevicesChanged {
            missing: vec![another_device],
            extra: Vec::new(),
            stale: Vec::new(),
        },
    ] {
        let mut gateway = Gateway::new().await;
        gateway
            .signal()
            .delay_submission_answers(Duration::from_secs(5));
        let send = gateway.send("once");
        let signal = gateway.signal();
        within(A_WHILE, || signal.submissions() == 1).await;
        // The next submission is the copy.
        gateway.signal().answer_next_submission(answer.clone());

        sleep(AN_HOUR).await;

        assert_eq!(gateway.signal().submissions(), 1, "{answer:?}");
        assert_eq!(gateway.signal().copies(), 1, "{answer:?}");
        assert_eq!(texts(&gateway.alex.reads()), ["once"]);
        let store = gateway.stop().await;
        assert_eq!(store.sync_failures(), Ok(1), "{answer:?}");
        let (_, result) = store.send_result(send).expect("read").expect("a result");
        assert_eq!(result, sent(1), "{answer:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn never_tries_again_a_copy_whose_answer_a_stop_took_away() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .delay_submission_answers(Duration::from_secs(5));
    let send = gateway.send("once on each");
    let signal = gateway.signal();
    within(A_WHILE, || signal.copies() == 1).await;

    gateway.daemon.take().expect("running").crash().await;
    gateway.start().await;
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().submissions(), 1);
    assert_eq!(gateway.signal().copies(), 1);
    assert_eq!(copies_read(&gateway), [copy_of(1, "once on each")]);
    let store = gateway.stop().await;
    assert_eq!(store.sync_failures(), Ok(1));
    let (_, result) = store.send_result(send).expect("read").expect("a result");
    assert_eq!(result, sent(1));
}

/// A daemon with a session with the phone, whose next accepted part has no connection to copy it
/// over.
async fn with_a_copy_waiting(text: &str) -> Gateway {
    let gateway = Gateway::new().await;
    gateway.send("first");
    sleep(A_WHILE).await;
    assert_eq!(copies_read(&gateway), [copy_of(1, "first")]);
    gateway.computer.set_network(false);
    sleep(A_WHILE).await;
    let send = gateway.send(text);
    gateway.accept_without_a_connection(send);
    gateway
}

#[tokio::test(start_paused = true)]
async fn sends_a_copy_that_was_still_waiting_when_the_daemon_stopped() {
    let mut gateway = with_a_copy_waiting("second").await;
    gateway.restart_offline().await;

    gateway.computer.set_network(true);
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().copies(), 2);
    assert_eq!(copies_read(&gateway), [copy_of(1, "second")]);
    assert_eq!(gateway.stop().await.sync_failures(), Ok(0));
}

#[tokio::test(start_paused = true)]
async fn drops_a_copy_that_could_not_be_sent_before_the_send_expired() {
    let mut gateway = with_a_copy_waiting("too late").await;

    sleep(AN_HOUR * 24).await;
    gateway.computer.set_network(true);
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().copies(), 1);
    assert_eq!(gateway.stop().await.sync_failures(), Ok(1));
}

#[tokio::test(start_paused = true)]
async fn drops_a_copy_that_expires_while_signal_asks_to_wait() {
    let mut gateway = with_a_copy_waiting("held too long").await;
    let until = gateway.computer.clock.true_time() + AN_HOUR * 25;
    let mut store = gateway.stop().await;
    let hold = SendHold {
        until: Some(until),
        challenged: None,
        is_attempt_allowed: false,
    };
    store.save_send_hold(hold).expect("saved");
    drop(store);
    gateway.computer.set_network(true);
    gateway.start().await;

    sleep(AN_HOUR * 26).await;

    assert_eq!(gateway.signal().copies(), 1);
    assert_eq!(gateway.stop().await.sync_failures(), Ok(1));
}

#[tokio::test(start_paused = true)]
async fn makes_no_second_copy_when_an_answer_is_told_twice() {
    let mut gateway = Gateway::new().await;
    gateway.send("first");
    sleep(A_WHILE).await;
    gateway.computer.set_network(false);
    sleep(A_WHILE).await;
    let send = SendId::from_bytes([7; 16]);
    let texts =
        ["one", "two"].map(|text| Part::plain(TextMessage::new(text.to_owned()).expect("a text")));
    let now = gateway.computer.clock.true_time();
    let mut store = gateway.stop().await;
    let new = NewSend {
        id: send,
        event: EventId::from_bytes([9; 16]),
        approval: APPROVAL,
        chat: ALEX.into(),
        expires: now + AN_HOUR,
        parts: &texts,
        members: &[],
    };
    store
        .queue_send(link_of(&store), &new, now)
        .expect("accepted");
    drop(store);
    gateway.daemon = Some(gateway.computer.start_daemon());
    gateway.handle(StateCommand::SignalTime(gateway.computer.clock.true_time()));
    let SendStep::LookUp(account) = gateway.step() else {
        panic!("our own devices are looked up first");
    };
    let link = LinkNumber::saved(1);
    gateway.handle(StateCommand::Send(SendCommand::Devices {
        link,
        account,
        looked_up: Err(DeviceLookupFailure::Unavailable),
    }));
    gateway.accept_without_a_connection(send);
    let step = gateway.step();
    assert!(matches!(step, SendStep::Copy { .. }), "{step:?}");

    gateway.handle(StateCommand::Send(SendCommand::Answered {
        link,
        send,
        number: 0,
        answer: SubmissionAnswer::Accepted,
    }));

    let step = gateway.step();
    assert!(
        matches!(step, SendStep::Submit { number: 1, .. }),
        "{step:?}"
    );
}

/// What could not be saved would only be asked for again, over and over.
#[tokio::test(start_paused = true)]
async fn waits_instead_of_asking_again_when_what_it_learned_cannot_be_saved() {
    let mut gateway = Gateway::never_written().await;
    gateway.computer.set_network(false);
    sleep(A_WHILE).await;
    gateway.send("not yet");
    let mut store = gateway.stop().await;
    let link = link_of(&store);
    store
        .attempt(link, |change| {
            change.save(RecordKey::Identity(OurIdentity::Account), b"damaged")
        })
        .expect("saved")
        .expect("saved");
    drop(store);
    gateway.daemon = Some(gateway.computer.start_daemon());
    gateway.handle(StateCommand::SignalTime(gateway.computer.clock.true_time()));
    let SendStep::LookUp(account) = gateway.step() else {
        panic!("our own devices are looked up first");
    };

    gateway.handle(StateCommand::Send(SendCommand::Devices {
        link,
        account,
        looked_up: Ok(Vec::new()),
    }));

    let step = gateway.step();
    assert!(matches!(step, SendStep::Wait(_)), "{step:?}");
}

#[tokio::test(start_paused = true)]
async fn copies_to_a_device_of_ours_that_was_added_later() {
    let mut gateway = Gateway::new().await;
    gateway.send("one");
    sleep(A_WHILE).await;

    gateway.phone.registers_device(3, 5_555);
    let sends = ["two", "three"].map(|text| gateway.send(text));
    sleep(A_WHILE).await;

    // Signal refuses the copy that leaves the new device out, and it is not made again.
    assert_eq!(
        copies_read(&gateway),
        [copy_of(1, "one"), copy_of(1, "three"), copy_of(3, "three")]
    );
    assert_eq!(texts_read(&gateway), ["one", "two", "three"]);
    assert_eq!(gateway.results(sends).await, [Some(sent(1)); 2]);
    assert_eq!(gateway.computer.base.store().sync_failures(), Ok(1));
}

#[tokio::test(start_paused = true)]
async fn sends_the_text_when_our_own_devices_cannot_be_had() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .fail_next_device_lookup(DeviceLookupFailure::Unavailable);

    let first = gateway.send("without a copy");
    sleep(A_WHILE).await;
    let second = gateway.send("with one");
    sleep(A_WHILE).await;

    assert_eq!(texts_read(&gateway), ["without a copy", "with one"]);
    assert_eq!(copies_read(&gateway), [copy_of(1, "with one")]);
    assert_eq!(gateway.results([first, second]).await, [Some(sent(1)); 2]);
    assert_eq!(gateway.computer.base.store().sync_failures(), Ok(1));
}

const STOP_BASE: &str = "SIG_COMM_SEND_FOLDER";
const STOPS: u32 = 1_000;
const WORKERS: u32 = 8;
/// More than a worker's stops can get through.
const SENDS: u32 = 2 * STOPS / WORKERS + 1;

/// The computer's clock in a child, going on from the last attempt before it.
struct FromThen {
    then: SystemTime,
    started: std::time::Instant,
    moved_on: Mutex<Duration>,
}

impl Clock for FromThen {
    fn now(&self) -> SystemTime {
        self.then + self.awake()
    }

    fn awake(&self) -> Duration {
        self.started.elapsed() + *self.moved_on.lock().expect("unpoisoned")
    }
}

/// Far enough apart that the pace of 30 a minute holds no attempt back.
const BETWEEN_ATTEMPTS: Duration = Duration::from_millis(2_100);

fn name_of(send: SendId) -> String {
    format!("{:032x}", u128::from_be_bytes(*send.bytes()))
}

/// Runs only in the processes started by the next test, which stops it at any moment. It stands
/// for the connection: it takes each step the state gives and answers that Signal accepted it.
#[test]
fn child_sends_until_stopped() {
    let Some(path) = std::env::var_os(STOP_BASE) else {
        return;
    };
    let base = Base::existing(path.into());
    let then = fs::read_to_string(base.path().join("time")).expect("a time");
    let then = SystemTime::UNIX_EPOCH + Duration::from_millis(then.parse().expect("a number"));
    let attempts = base.store().send_attempts().expect("read");
    let after_the_last = attempts
        .into_iter()
        .max()
        .map(|last| last + BETWEEN_ATTEMPTS);
    let clock = Arc::new(FromThen {
        then: after_the_last.map_or(then, |next| next.max(then)),
        started: std::time::Instant::now(),
        moved_on: Mutex::default(),
    });
    let mut state = DaemonState::start(
        base.layout(),
        Arc::new(FakeHost::default()),
        Arc::<FromThen>::clone(&clock),
        Warnings::default(),
        Vec::new(),
    );
    state.handle(StateCommand::SignalTime(clock.now()));
    report("started");
    let link = LinkNumber::saved(1);
    let answer = SubmissionAnswer::Accepted;
    loop {
        let (reply, mut step) = oneshot::channel();
        let (accounts_reply, mut accounts) = oneshot::channel();
        state.handle(StateCommand::Send(SendCommand::Accounts {
            link,
            reply: accounts_reply,
        }));
        let accounts = sig_comm_daemon::state::check_send_accounts(
            &FakeHost::default(),
            accounts.try_recv().expect("accounts"),
        );
        state.handle(StateCommand::Send(SendCommand::Next {
            link,
            accounts,
            reply,
        }));
        match step.try_recv().expect("a step") {
            SendStep::Submit { send, number, .. } => {
                *clock.moved_on.lock().expect("unpoisoned") += BETWEEN_ATTEMPTS;
                report(&format!("submitting {}", name_of(send)));
                state.handle(StateCommand::Send(SendCommand::Answered {
                    link,
                    send,
                    number,
                    answer: answer.clone(),
                }));
                report("answered");
            }
            SendStep::Copy { send, number, .. } => {
                report(&format!("copying {}", name_of(send)));
                state.handle(StateCommand::Send(SendCommand::Copied {
                    link,
                    send,
                    number,
                    answer: answer.clone(),
                }));
                report("copied");
            }
            // Nothing here goes to a group.
            SendStep::CheckGroup(_) => unreachable!("no group is approved"),
            // There is a session with each device already, so their keys are not needed.
            SendStep::LookUp(account) => {
                state.handle(StateCommand::Send(SendCommand::Devices {
                    link,
                    account,
                    looked_up: Err(DeviceLookupFailure::Unavailable),
                }));
            }
            SendStep::AskAgain(_) => panic!("nothing here was unreadable"),
            SendStep::Wait(_) => break,
        }
    }
}

fn start_child(base: &Path) -> Child {
    run_again("child_sends_until_stopped")
        .env(STOP_BASE, base)
        .stdout(Stdio::piped())
        .spawn()
        .expect("the child starts")
}

/// Adds what `line` says was submitted, a part or its copy, which neither may be twice.
fn note_submission(line: &str, submitted: &mut BTreeSet<String>) {
    if line.starts_with("submitting ") || line.starts_with("copying ") {
        assert!(submitted.insert(line.to_owned()), "{line} happened twice");
    }
}

/// Stops a child while it saves an attempt or an answer, of a part or of its copy, or between two
/// of these.
fn stop_during_sending(base: &Path, stop: u32, submitted: &mut BTreeSet<String>) {
    let delay = Duration::from_micros(u64::from(stop * 37 % 4_000));
    let (wanted, delay) = match stop % 7 {
        // While the first attempt is being saved.
        0 => ("started", delay),
        // Before the answer is recorded.
        1 => ("submitting ", Duration::ZERO),
        // While the answer and the copy are being saved.
        2 => ("submitting ", delay),
        // While the copy is being handed over.
        3 => ("answered", delay),
        4 => ("copying ", Duration::ZERO),
        // While the end of the copy is being saved.
        5 => ("copying ", delay),
        // Between one send and the attempt at the next.
        _ => ("copied", delay),
    };
    let mut child = start_child(base);
    let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
    let mut reached = false;
    for line in lines.by_ref() {
        let line = line.expect("readable");
        note_submission(&line, submitted);
        if line.starts_with(wanted) {
            reached = true;
            break;
        }
    }
    assert!(reached, "the child ended before {wanted}");
    thread::sleep(delay);
    child.kill().expect("stopped");
    child.wait().expect("ended");
    for line in lines {
        note_submission(&line.expect("readable"), submitted);
    }
}

/// A linked daemon's data with sends to a contact accepted and none of them attempted.
fn sends_waiting() -> (Base, Vec<SendId>) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        let mut gateway = Gateway::new().await;
        // So that there is a session with the phone too.
        gateway.send("first");
        sleep(A_WHILE).await;
        gateway.computer.set_network(false);
        sleep(A_WHILE).await;
        let sends = (0..SENDS)
            .map(|number| gateway.send(&number.to_string()))
            .collect();
        let then = gateway.computer.clock.true_time();
        drop(gateway.stop().await);
        let since_1970 = then
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("after 1970");
        let path = gateway.computer.base.path().join("time");
        fs::write(path, since_1970.as_millis().to_string()).expect("written");
        (gateway.computer.base, sends)
    })
}

/// One worker's share of the stops, then the rest sent without one. Returns how many ended as sent
/// and how many as unknown.
fn stop_sending_again_and_again(worker: u32) -> (usize, usize) {
    let (base, sends) = sends_waiting();
    let mut submitted = BTreeSet::new();
    for stop in 0..STOPS / WORKERS {
        stop_during_sending(base.path(), stop + worker, &mut submitted);
    }
    let finished = start_child(base.path())
        .wait_with_output()
        .expect("finished");
    assert!(finished.status.success());
    for line in String::from_utf8_lossy(&finished.stdout).lines() {
        note_submission(line, &mut submitted);
    }
    let store = base.store();
    assert_eq!(store.unfinished_parts(LinkNumber::saved(1)), Ok(Vec::new()));
    let mut ended = (0, 0);
    for send in sends {
        let (_, result) = store.send_result(send).expect("read").expect("one result");
        if result == sent(1) {
            assert!(
                submitted.contains(&format!("submitting {}", name_of(send))),
                "sent without a submission"
            );
            ended.0 += 1;
        } else {
            assert_eq!(result, UNKNOWN);
            ended.1 += 1;
        }
    }
    ended
}

#[test]
fn sends_nothing_twice_in_one_thousand_forced_stops() {
    let workers: Vec<_> = (0..WORKERS)
        .map(|worker| thread::spawn(move || stop_sending_again_and_again(worker)))
        .collect();
    let (mut sent, mut unknown) = (0, 0);
    for worker in workers {
        let ended = worker.join().expect("passed");
        sent += ended.0;
        unknown += ended.1;
    }

    assert_eq!(
        sent + unknown,
        usize::try_from(WORKERS * SENDS).expect("small")
    );
    assert!(
        unknown > 100,
        "too few stops hit an attempt to prove anything: {unknown}"
    );
    let stops = usize::try_from(STOPS).expect("small");
    assert!(unknown <= stops, "more unknown than stops: {unknown}");
}

/// The `percent` percentile of what was timed.
fn percentile(timed: &[Duration], percent: usize) -> Duration {
    let mut ordered = timed.to_vec();
    ordered.sort_unstable();
    ordered[(ordered.len() * percent).div_ceil(100) - 1]
}

/// Times the daemon's own part of a send, without a network: from a text of 1 KiB until it is saved
/// and encrypted, then the save of Signal's answer with the copy, then the copy.
#[tokio::test(start_paused = true)]
#[ignore = "timing depends on the computer and on what else it is doing"]
async fn times_a_thousand_sends() {
    let text = "a".repeat(1_024);
    let link = LinkNumber::saved(1);
    let mut timed = [Vec::new(), Vec::new(), Vec::new()];
    // Results are kept, and 1,000 of them are all there is room for.
    for _ in 0..2 {
        let gateway = Gateway::new().await;
        gateway.send("first");
        sleep(A_WHILE).await;
        gateway.computer.set_network(false);
        sleep(A_WHILE).await;
        for _ in 0..500 {
            let started = std::time::Instant::now();
            let send = gateway.send(&text);
            let SendStep::Submit { number, .. } = gateway.step() else {
                panic!("a part to submit");
            };
            let ready = std::time::Instant::now();
            gateway.handle(StateCommand::Send(SendCommand::Answered {
                link,
                send,
                number,
                answer: SubmissionAnswer::Accepted,
            }));
            let saved = std::time::Instant::now();
            let SendStep::Copy { number, .. } = gateway.step() else {
                panic!("a copy to submit");
            };
            gateway.handle(StateCommand::Send(SendCommand::Copied {
                link,
                send,
                number,
                answer: SubmissionAnswer::Accepted,
            }));
            timed[0].push(ready - started);
            timed[1].push(saved - ready);
            timed[2].push(saved.elapsed());
        }
    }
    for (name, timed) in ["ready", "answer", "copy"].iter().zip(&timed) {
        let [median, high, higher] = [50, 95, 99].map(|percent| percentile(timed, percent));
        let longest = percentile(timed, 100);
        report(&format!(
            "{name}: median {median:?}, 95th {high:?}, 99th {higher:?}, longest {longest:?}"
        ));
    }
}

/// The state asks for the next step only after it was told the last answer. A part still marked as
/// attempting at that point has an answer that could not be saved.
#[tokio::test(start_paused = true)]
async fn gives_a_result_to_a_send_whose_answer_could_not_be_saved() {
    let mut gateway = Gateway::new().await;
    gateway.computer.set_network(false);
    sleep(A_WHILE).await;
    let send = gateway.send("once");
    if let SendStep::LookUp(account) = gateway.step() {
        gateway.handle(StateCommand::Send(SendCommand::Devices {
            link: LinkNumber::saved(1),
            account,
            looked_up: Err(DeviceLookupFailure::Unavailable),
        }));
    }
    let SendStep::Submit { .. } = gateway.step() else {
        panic!("the part is submitted");
    };

    let step = gateway.step();

    assert!(matches!(step, SendStep::Wait(_)), "{step:?}");
    let [result] = gateway.results([send]).await;
    assert_eq!(result, Some(UNKNOWN));
}

#[tokio::test(start_paused = true)]
async fn copies_a_text_with_the_timer_version_it_was_sent_with() {
    let mut gateway = Gateway::new().await;
    gateway
        .computer
        .signal
        .delay_submission_answers(Duration::from_secs(20));
    gateway.send("before the timer");
    within(A_WHILE, || gateway.computer.signal.submissions() == 1).await;

    gateway
        .alex_writes(&Written::text("timer on").timer(3_600, 2))
        .await;
    sleep(Duration::from_secs(60)).await;

    let sent = gateway.alex.reads()[0].timer_version;
    let copied: Vec<_> = gateway
        .phone
        .reads()
        .into_iter()
        .map(|copy| copy.timer_version)
        .collect();
    assert_eq!(copied, [sent]);
}

/// Another process holding the database's write lock, so that the daemon's writes fail for as long
/// as this lasts.
struct WriteLock(Child);

impl WriteLock {
    fn hold(base: &Base) -> Self {
        let database = base.layout().data_folder().join("sig-comm.db");
        let mut holder = Command::new("sqlite3")
            .arg(database)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("sqlite3 runs");
        holder
            .stdin
            .as_mut()
            .expect("piped")
            .write_all(b"BEGIN IMMEDIATE;\n.print held\n")
            .expect("asked");
        let mut line = String::new();
        BufReader::new(holder.stdout.as_mut().expect("piped"))
            .read_line(&mut line)
            .expect("answered");
        assert_eq!(line, "held\n");
        Self(holder)
    }
}

impl Drop for WriteLock {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ended = self.0.wait();
    }
}

#[tokio::test(start_paused = true)]
async fn is_blocked_once_its_data_cannot_be_written_until_a_reload_opens_it_again() {
    let mut gateway = Gateway::new().await;
    let report = || gateway.daemon.as_ref().expect("running").state.report();
    let fault = WriteLock::hold(&gateway.computer.base);

    assert!(gateway.try_send(ALEX, "not saved").is_err());

    let blocked = report();
    assert!(!blocked.ready);
    assert_eq!(blocked.blocked.len(), 1);
    drop(fault);
    let (reply, mut reloaded) = oneshot::channel();
    gateway.handle(StateCommand::Reload(Vec::new(), reply));
    assert_eq!(
        reloaded.try_recv(),
        Ok(Ok(Reloaded::Done(Withdrawn::default())))
    );
    assert!(report().ready);
    let send = gateway.send("saved");
    sleep(A_WHILE).await;
    let [result] = gateway.results([send]).await;
    assert_eq!(result, Some(sent(1)));
}

/// The own chat is approved as `notes` and known to have no timer, and there is no session with
/// the owner's phone yet.
async fn with_notes() -> Gateway {
    let mut gateway = Gateway::quiet().await;
    let mut store = gateway.stop().await;
    let own = Contact {
        approval: APPROVAL,
        account: FIRST_ACCOUNT,
        name: Name::parse("notes").expect("a name"),
        identity: our_identity(),
    };
    store.approve(link_of(&store), &own).expect("approved");
    save_timer(&mut store, FIRST_ACCOUNT);
    drop(store);
    gateway.start().await;
    gateway
}

fn note(gateway: &Gateway, text: &str) -> SendId {
    gateway.try_send(FIRST_ACCOUNT, text).expect("accepted")
}

#[tokio::test(start_paused = true)]
async fn waits_before_trying_again_when_the_owners_devices_cannot_be_looked_up() {
    let mut gateway = with_notes().await;
    // Only the steps taken here are taken.
    gateway.computer.set_network(false);
    gateway.restart_offline().await;
    let _send = note(&gateway, "note");
    for looked_up in [Err(DeviceLookupFailure::Unavailable), Ok(Vec::new())] {
        let step = gateway.step();
        assert!(
            matches!(step, SendStep::LookUp(account) if account == FIRST_ACCOUNT),
            "{step:?}"
        );

        gateway.handle(StateCommand::Send(SendCommand::Devices {
            link: LinkNumber::saved(1),
            account: FIRST_ACCOUNT,
            looked_up,
        }));

        let step = gateway.step();
        assert!(matches!(step, SendStep::Wait(_)), "{step:?}");
        // Past the wait, and well within the time the note has.
        sleep(Duration::from_secs(60)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn holds_the_owners_notes_to_30_attempts_a_minute() {
    let gateway = with_notes().await;
    for number in 0..31 {
        note(&gateway, &format!("note {number}"));
    }

    sleep(A_WHILE).await;
    assert_eq!(gateway.signal().copies(), 30);

    sleep(Duration::from_secs(60)).await;
    assert_eq!(gateway.signal().copies(), 31);
}

#[tokio::test(start_paused = true)]
async fn calls_a_note_unknown_when_the_answer_is_lost_and_never_sends_it_again() {
    let mut gateway = with_notes().await;
    gateway.signal().lose_next_submission_answer();

    let send = note(&gateway, "only once");
    sleep(A_WHILE).await;
    gateway.restart().await;
    sleep(AN_HOUR).await;

    assert_eq!(gateway.signal().copies(), 1);
    assert_eq!(texts(&gateway.phone.reads()), ["only once"]);
    assert_eq!(gateway.results([send]).await, [Some(UNKNOWN)]);
}

#[tokio::test(start_paused = true)]
async fn stops_a_waiting_note_when_the_own_chat_is_removed() {
    let mut gateway = with_notes().await;
    gateway.computer.set_network(false);
    gateway.restart_offline().await;
    let send = note(&gateway, "never sent");
    let mut store = gateway.stop().await;

    let withdrawn = store
        .remove_contact(
            link_of(&store),
            FIRST_ACCOUNT,
            FIRST_ACCOUNT,
            gateway.computer.clock.true_time(),
        )
        .expect("removed");

    assert_eq!(withdrawn.stopped_sends, 1);
    drop(store);
    gateway.computer.set_network(true);
    gateway.start().await;
    assert_eq!(
        gateway.results([send]).await,
        [Some(failed(FailureReason::AccessRemoved))]
    );
    assert_eq!(gateway.signal().copies(), 0);
}
