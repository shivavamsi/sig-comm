#![allow(clippy::panic, reason = "a test fails by panicking")]

//! Keeping a connected daemon's keys supplied and its sessions working, on simulated time.

mod support;

use std::collections::HashSet;
use std::time::Duration;

use sig_comm_core::account::DeviceId;
use sig_comm_core::admission::DiscardReason;
use sig_comm_core::health::Warning;
use sig_comm_core::key_supply::{KeyCounts, KeyUpload};
use sig_comm_core::limits::Collection;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::protocol_records::{KeyKind, OurIdentity, ProtocolRecords};
use sig_comm_core::send_state::{SendId, SendOutcome};
use sig_comm_core::signal_service::{
    Envelope, RequestFailure, SignalConnection as _, SignalRequests as _, SignalService as _,
};
use sig_comm_core::submission::{DeviceLookupFailure, MessageKind};
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_daemon::state::{SendCommand, SendStep, StateCommand, UpkeepCommand};
use sig_comm_signal::simulation::messages::Written;
use sig_comm_signal::simulation::{Received, SimulatedContact};
use sig_comm_store::{Purpose, Store};
use support::connection::{Computer, ConnectionDaemon, within};
use support::gateway::{ALEX, BLAKE, Gateway, link_of};
use support::{FIRST_ACCOUNT, report};
use tokio::sync::oneshot;
use tokio::time::sleep;

const ACCOUNT: OurIdentity = OurIdentity::Account;
const HOUR: Duration = Duration::from_hours(1);
const DAY: Duration = Duration::from_hours(24);
/// Long enough for the daemon to notice that time has passed and to act on it.
const A_WHILE: Duration = Duration::from_secs(30);

fn held(computer: &Computer, identity: OurIdentity) -> KeyUpload {
    computer.signal.held_keys(identity)
}

fn one_time_numbers(computer: &Computer, identity: OurIdentity) -> Vec<u32> {
    let keys = held(computer, identity).one_time;
    keys.iter().map(|key| key.number).collect()
}

fn holds_one_upload(computer: &Computer, identity: OurIdentity) -> bool {
    let keys = held(computer, identity);
    (keys.one_time.len(), keys.one_time_post_quantum.len()) == (100, 100)
}

async fn supplied(computer: &Computer) {
    within(A_WHILE, || {
        OurIdentity::ALL
            .into_iter()
            .all(|identity| holds_one_upload(computer, identity))
    })
    .await;
}

/// The computer sleeps, and the daemon has its turn afterwards.
async fn passes(computer: &Computer, time: Duration) {
    computer.clock.computer_sleeps(time);
    sleep(A_WHILE).await;
}

async fn started() -> (Computer, ConnectionDaemon) {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    supplied(&computer).await;
    (computer, daemon)
}

/// The data of a stopped daemon.
fn data(computer: &Computer) -> (Store, LinkNumber) {
    let store = computer.base.store();
    let link = store.link().expect("read").expect("linked").number;
    (store, link)
}

fn saved_keys(store: &mut Store, link: LinkNumber, kind: KeyKind) -> usize {
    let numbers = store
        .attempt(link, |records| records.key_numbers(ACCOUNT, kind))
        .expect("read")
        .expect("listed");
    numbers.len()
}

fn warns_of_overdue_upkeep(daemon: &ConnectionDaemon) -> bool {
    let overdue = Warning::KeyUpkeepOverdue.description();
    daemon.state.report().warnings.iter().any(|w| w == overdue)
}

#[tokio::test(start_paused = true)]
async fn supplies_both_identities_with_one_time_keys_once_connected() {
    let (computer, daemon) = started().await;

    for identity in OurIdentity::ALL {
        // The signed keys were made with the link and are still new.
        assert_eq!(held(&computer, identity).signed, None);
        assert_eq!(held(&computer, identity).last_resort, None);
    }
    assert_eq!(computer.signal.uploads(), 2);
    assert!(!warns_of_overdue_upkeep(&daemon));
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn refills_only_once_fewer_than_ten_one_time_keys_remain() {
    let (computer, daemon) = started().await;
    computer.signal.use_one_time_keys(ACCOUNT, 90);
    let asked = computer.signal.key_counts_asked();

    passes(&computer, 6 * HOUR).await;

    assert!(computer.signal.key_counts_asked() >= asked + 2);
    assert_eq!(computer.signal.uploads(), 2, "ten are enough");
    computer.signal.use_one_time_keys(ACCOUNT, 1);
    passes(&computer, 6 * HOUR).await;
    assert!(holds_one_upload(&computer, ACCOUNT));
    assert_eq!(computer.signal.uploads(), 3, "only what ran low");
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn renews_the_signed_keys_after_a_day_and_a_half() {
    let (computer, daemon) = started().await;

    passes(&computer, 35 * HOUR).await;
    assert_eq!(held(&computer, ACCOUNT).signed, None);
    passes(&computer, 7 * HOUR).await;

    for identity in OurIdentity::ALL {
        let keys = held(&computer, identity);
        assert!(keys.signed.is_some(), "{identity:?}");
        assert!(keys.last_resort.is_some(), "{identity:?}");
    }
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn looks_again_every_six_hours_while_the_connection_stays() {
    let (computer, daemon) = started().await;
    let asked = computer.signal.key_counts_asked();

    sleep(Duration::from_mins(6 * 60 - 1)).await;
    assert_eq!(computer.signal.key_counts_asked(), asked);
    sleep(Duration::from_mins(2)).await;

    assert_eq!(computer.signal.key_counts_asked(), asked + 2);
    assert_eq!(computer.signal.attempts().len(), 1);
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn saves_keys_before_uploading_and_sends_the_same_ones_after_a_restart() {
    let computer = Computer::new();
    computer.signal.lose_next_upload_answer();
    let daemon = computer.start_daemon();
    supplied(&computer).await;
    let uploaded = one_time_numbers(&computer, ACCOUNT);
    daemon.stop().await;
    {
        let (mut store, link) = data(&computer);
        let progress = store.upkeep(link, ACCOUNT).expect("read").expect("saved");
        let pending = progress.pending.expect("not known to have arrived");
        assert_eq!(pending.one_time, uploaded);
        assert_eq!(saved_keys(&mut store, link, KeyKind::OneTime), 100);
        assert_eq!(
            saved_keys(&mut store, link, KeyKind::OneTimePostQuantum),
            100
        );
    }

    let daemon = computer.start_daemon();
    within(A_WHILE, || computer.signal.uploads() == 3).await;

    assert_eq!(one_time_numbers(&computer, ACCOUNT), uploaded);
    passes(&computer, 6 * HOUR).await;
    assert_eq!(computer.signal.uploads(), 3, "and no more once it arrived");
    daemon.stop().await;
    let (mut store, link) = data(&computer);
    let progress = store.upkeep(link, ACCOUNT).expect("read").expect("saved");
    assert_eq!(progress.pending, None);
    assert_eq!(saved_keys(&mut store, link, KeyKind::OneTime), 100);
}

#[tokio::test(start_paused = true)]
async fn makes_new_keys_after_signal_refused_an_upload() {
    let computer = Computer::new();
    computer.signal.fail_next_upload(RequestFailure::Refused);
    let daemon = computer.start_daemon();
    within(A_WHILE, || holds_one_upload(&computer, OurIdentity::Phone)).await;
    assert_eq!(one_time_numbers(&computer, ACCOUNT).len(), 0);
    daemon.stop().await;
    {
        let (store, link) = data(&computer);
        let progress = store.upkeep(link, ACCOUNT).expect("read").expect("saved");
        assert_eq!(progress.pending, None, "given up");
    }

    let daemon = computer.start_daemon();

    supplied(&computer).await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn reports_upkeep_that_has_not_succeeded_for_two_weeks() {
    let computer = Computer::new();
    computer
        .signal
        .fail_key_requests(Some(RequestFailure::Unreachable));
    let daemon = computer.start_daemon();
    computer.connects().await;

    passes(&computer, Duration::from_hours(14 * 24 - 1)).await;
    assert!(!warns_of_overdue_upkeep(&daemon));
    passes(&computer, 2 * HOUR).await;
    assert!(warns_of_overdue_upkeep(&daemon));

    computer.signal.fail_key_requests(None);
    passes(&computer, 6 * HOUR).await;
    assert!(!warns_of_overdue_upkeep(&daemon));
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn leaves_the_keys_alone_for_as_long_as_signal_asks() {
    let computer = Computer::new();
    let wait = RequestFailure::DelayRequested(12 * HOUR);
    computer.signal.fail_next_request(wait);
    let daemon = computer.start_daemon();
    computer.connects().await;
    sleep(A_WHILE).await;

    passes(&computer, 11 * HOUR).await;
    assert_eq!(computer.signal.key_counts_asked(), 1);
    passes(&computer, 2 * HOUR).await;

    supplied(&computer).await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn does_no_upkeep_for_a_link_that_is_not_the_active_one() {
    let other = LinkNumber::saved(99);
    let (computer, daemon) = started().await;

    // Plenty of keys would be noted as upkeep done, and none would have keys made.
    for count in [100, 0] {
        let (reply, planned) = oneshot::channel();
        let counts = KeyCounts {
            one_time: count,
            one_time_post_quantum: count,
        };
        daemon
            .state
            .handle(StateCommand::Upkeep(UpkeepCommand::Plan {
                link: other,
                identity: ACCOUNT,
                counts,
                reply,
            }));
        assert_eq!(planned.await, Ok(None));
    }

    assert_eq!(computer.signal.uploads(), 2);
    daemon.stop().await;
    let (store, _) = data(&computer);
    assert_eq!(store.upkeep(other, ACCOUNT), Ok(None));
}

#[tokio::test(start_paused = true)]
async fn keeps_what_it_planned_although_nobody_took_the_answer() {
    let computer = Computer::new();
    computer
        .signal
        .fail_key_requests(Some(RequestFailure::Unreachable));
    let daemon = computer.start_daemon();
    computer.connects().await;
    let link = LinkNumber::saved(1);
    let counts = KeyCounts {
        one_time: 0,
        one_time_post_quantum: 0,
    };
    let plan = |reply| {
        StateCommand::Upkeep(UpkeepCommand::Plan {
            link,
            identity: ACCOUNT,
            counts,
            reply,
        })
    };

    let (dropped, _) = oneshot::channel();
    daemon.state.handle(plan(dropped));
    let (reply, planned) = oneshot::channel();
    daemon.state.handle(plan(reply));

    let offered = planned.await.expect("answered").expect("an upload");
    daemon.stop().await;
    let (mut store, link) = data(&computer);
    assert_eq!(offered.one_time.len(), 100);
    // The second answer offers the keys of the first, and no others were made.
    assert_eq!(saved_keys(&mut store, link, KeyKind::OneTime), 100);
}

#[tokio::test(start_paused = true)]
async fn never_runs_out_of_keys_in_90_days_of_heavy_use() {
    let (computer, daemon) = started().await;
    let mut signed_keys = HashSet::new();

    for day in 0..90 {
        for identity in OurIdentity::ALL {
            computer.signal.use_one_time_keys(identity, 95);
        }
        passes(&computer, DAY).await;
        for identity in OurIdentity::ALL {
            assert!(holds_one_upload(&computer, identity), "day {day}");
        }
        let signed = held(&computer, ACCOUNT).signed;
        signed_keys.extend(signed.map(|key| key.number));
    }

    // Looked at once a day, a key that lasts a day and a half is replaced every other day.
    assert!(signed_keys.len() >= 44, "{}", signed_keys.len());
    assert!(!warns_of_overdue_upkeep(&daemon));
    daemon.stop().await;
    let (mut store, link) = data(&computer);
    assert_eq!(saved_keys(&mut store, link, KeyKind::OneTime), 500);
    assert_eq!(
        saved_keys(&mut store, link, KeyKind::OneTimePostQuantum),
        500
    );
    assert!(saved_keys(&mut store, link, KeyKind::Signed) <= 62);
}

const AN_HOUR: Duration = Duration::from_hours(1);

/// Time for the daemon to act on what it has just taken in.
async fn settled() {
    sleep(A_WHILE).await;
}

impl Gateway {
    async fn alex_writes_damaged(&mut self) {
        let envelope = self.alex.writes_damaged(&Written::text("lost on the way"));
        self.delivers(&envelope).await;
        settled().await;
    }

    /// The device named as the unread message's sender in each request Alex has had since this
    /// was last asked.
    fn asked_of_alex(&self) -> Vec<Option<u8>> {
        let asked = self.alex.asked_again();
        asked
            .into_iter()
            .map(|(_, request)| request.device.map(DeviceId::number))
            .collect()
    }

    /// The texts waiting for an app and the number of messages that could not be read.
    async fn kept(&mut self) -> (Vec<String>, u64) {
        let store = self.stop().await;
        let events = store.waiting_events(link_of(&store)).expect("read");
        let mut texts: Vec<String> = events
            .iter()
            .map(|event| event.text.as_str().to_owned())
            .collect();
        texts.sort_unstable();
        let unreadable = store
            .discards()
            .expect("read")
            .into_iter()
            .filter(|discard| discard.reason == DiscardReason::Unreadable)
            .map(|discard| discard.count)
            .sum();
        (texts, unreadable)
    }
}

#[tokio::test(start_paused = true)]
async fn asks_a_contact_for_a_message_it_cannot_read_and_starts_a_new_session() {
    let mut gateway = Gateway::new().await;
    let lookups = gateway.signal().device_lookups();

    gateway.alex_writes_damaged().await;

    // Alex's app knows its own message by the device that sent it.
    let alex_device = Some(1);
    assert_eq!(gateway.asked_of_alex(), [alex_device]);
    // One for Alex's devices, to start the new session with.
    assert_eq!(gateway.signal().device_lookups(), lookups + 1);
    gateway.send("still there?");
    settled().await;
    assert_eq!(gateway.alex.reads()[0].text, "still there?");
    let (texts, unreadable) = gateway.kept().await;
    assert_eq!(texts, ["hello there"]);
    assert_eq!(unreadable, 1);
}

#[tokio::test(start_paused = true)]
async fn writes_in_a_new_session_after_asking_for_a_message_again() {
    let mut gateway = Gateway::new().await;
    gateway.send("before");
    settled().await;
    let kind = gateway.alex.last_delivered_kind();
    assert_eq!(kind, Some(MessageKind::InSession));

    gateway.alex_writes_damaged().await;
    gateway.send("after");
    settled().await;

    let kind = gateway.alex.last_delivered_kind();
    assert_eq!(kind, Some(MessageKind::FirstInSession));
}

#[tokio::test(start_paused = true)]
async fn keeps_its_session_with_our_phone_when_that_writes_something_unreadable() {
    let mut gateway = Gateway::new().await;
    gateway
        .phone
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    gateway.send("first");
    settled().await;
    assert_eq!(gateway.phone.reads().len(), 1);

    let damaged = gateway.phone.writes_damaged(&Written::text("unread"));
    gateway.delivers(&damaged).await;
    settled().await;
    gateway.send("second");
    settled().await;

    assert_eq!(gateway.phone.reads()[0].text, "second");
    assert_eq!(gateway.phone.asked_again(), []);
}

#[tokio::test(start_paused = true)]
async fn asks_after_the_wait_signal_wants_before_it_lists_a_contacts_devices() {
    let mut gateway = Gateway::new().await;
    let wait = DeviceLookupFailure::WaitRequested(AN_HOUR);
    gateway.signal().fail_next_device_lookup(wait);

    gateway.alex_writes_damaged().await;
    assert_eq!(gateway.asked_of_alex().len(), 0);
    passes(&gateway.computer, AN_HOUR).await;

    assert_eq!(gateway.asked_of_alex().len(), 1);
}

/// Hands `envelope` to the state as the connection would.
fn take_in(gateway: &Gateway, link: LinkNumber, envelope: Vec<u8>) {
    let arrived = gateway.computer.clock.true_time();
    let (reply, _verdict) = oneshot::channel();
    gateway.handle(StateCommand::Incoming {
        link,
        envelope: Envelope::new(envelope, arrived, || Ok(()), ()),
        arrived,
        reply,
    });
}

#[tokio::test(start_paused = true)]
async fn asks_nothing_of_a_contact_suspended_between_the_lookup_and_the_request() {
    let mut gateway = Gateway::new().await;
    let store = gateway.stop().await;
    let link = link_of(&store);
    let ours = store.link().expect("read").expect("linked").credentials;
    drop(store);
    gateway.start().await;
    gateway.computer.set_network(false);
    sleep(A_WHILE).await;
    // Offline, each step is taken here, so that the suspension can come between two of them.
    let damaged = gateway.alex.writes_damaged(&Written::text("lost"));
    take_in(&gateway, link, damaged);
    let step = gateway.step();
    assert!(matches!(step, SendStep::LookUp(ALEX)), "{step:?}");
    // Signal answers again, while the daemon still takes this computer to be offline.
    gateway.signal().set_reachable(true);
    let connection = gateway.signal().connect(&ours).await.expect("connected");
    let looked_up = connection.requests().device_keys(ALEX).await;
    gateway.handle(StateCommand::Send(SendCommand::Devices {
        link,
        account: ALEX,
        looked_up,
    }));

    gateway.alex.change_identity();
    take_in(&gateway, link, gateway.alex.first_message());

    let step = gateway.step();
    assert!(matches!(step, SendStep::Wait(_)), "{step:?}");
}

#[tokio::test(start_paused = true)]
async fn still_reads_what_was_written_before_the_contact_learned_of_the_new_session() {
    let mut gateway = Gateway::new().await;

    gateway.alex_writes_damaged().await;
    gateway
        .alex_writes(&Written::text("written meanwhile"))
        .await;

    let (texts, unreadable) = gateway.kept().await;
    assert_eq!(texts, ["hello there", "written meanwhile"]);
    assert_eq!(unreadable, 1);
}

#[tokio::test(start_paused = true)]
async fn asks_one_device_only_once_an_hour() {
    let mut gateway = Gateway::new().await;

    gateway.alex_writes_damaged().await;
    gateway.alex_writes_damaged().await;

    assert_eq!(gateway.asked_of_alex().len(), 1);
    passes(&gateway.computer, AN_HOUR).await;
    gateway.alex_writes_damaged().await;
    assert_eq!(gateway.asked_of_alex().len(), 1);
    assert_eq!(gateway.kept().await.1, 3);
}

#[tokio::test(start_paused = true)]
async fn asks_a_contact_no_more_than_five_times_a_day_even_across_restarts() {
    let mut gateway = Gateway::new().await;
    let mut blake = gateway.with_blake().await;

    for _ in 0..5 {
        gateway.alex_writes_damaged().await;
        passes(&gateway.computer, AN_HOUR).await;
    }
    assert_eq!(gateway.asked_of_alex().len(), 5);
    gateway.alex_writes_damaged().await;
    gateway.restart().await;
    gateway.alex_writes_damaged().await;
    assert_eq!(gateway.asked_of_alex().len(), 0);
    let from_blake = blake.writes(&Written::text("all well here"));
    gateway.delivers(&from_blake).await;

    passes(&gateway.computer, 20 * AN_HOUR).await;
    gateway.alex_writes_damaged().await;

    assert_eq!(gateway.asked_of_alex().len(), 1);
    let (texts, unreadable) = gateway.kept().await;
    assert_eq!(texts, ["all well here", "hello there"]);
    assert_eq!(unreadable, 8);
}

#[tokio::test(start_paused = true)]
async fn asks_nothing_of_a_sender_it_does_not_trust() {
    let mut gateway = Gateway::new().await;
    let mut stranger = gateway.computer.signal.contact(BLAKE);
    stranger.start_session(FIRST_ACCOUNT, OurIdentity::Account);
    gateway
        .phone
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    let unread = Written::text("unread");
    let lookups = gateway.signal().device_lookups();
    let submissions = gateway.signal().submissions();

    let from_stranger = stranger.writes_damaged(&unread);
    gateway.delivers(&from_stranger).await;
    let from_our_phone = gateway.phone.writes_damaged(&unread);
    gateway.delivers(&from_our_phone).await;
    gateway.untrust("alex");
    gateway.alex_writes_damaged().await;
    settled().await;

    assert_eq!(gateway.signal().device_lookups(), lookups);
    assert_eq!(gateway.signal().submissions(), submissions);
    assert_eq!(gateway.signal().copies(), 0);
    assert_eq!(stranger.asked_again(), []);
    assert_eq!(gateway.phone.asked_again(), []);
    assert_eq!(gateway.alex.asked_again(), []);
}

#[tokio::test(start_paused = true)]
async fn asks_nothing_of_a_contact_removed_before_the_request_could_go() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .answer_next_submission(SubmissionAnswer::WaitRequested(AN_HOUR));
    gateway.send("first");
    settled().await;

    gateway.alex_writes_damaged().await;
    assert_eq!(gateway.asked_of_alex().len(), 0, "Signal asked for a wait");
    gateway.untrust("alex");
    passes(&gateway.computer, 2 * AN_HOUR).await;

    assert_eq!(gateway.asked_of_alex().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn waits_as_long_as_signal_asked_before_asking_a_contact_anything() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .answer_next_submission(SubmissionAnswer::WaitRequested(AN_HOUR));
    gateway.send("first");
    settled().await;

    gateway.alex_writes_damaged().await;
    assert_eq!(gateway.asked_of_alex().len(), 0);
    passes(&gateway.computer, AN_HOUR).await;

    assert_eq!(gateway.asked_of_alex().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn gives_up_a_request_that_could_not_be_made_and_goes_on() {
    let mut gateway = Gateway::new().await;
    gateway
        .signal()
        .fail_next_device_lookup(DeviceLookupFailure::Unavailable);
    let lookups = gateway.signal().device_lookups();

    gateway.alex_writes_damaged().await;
    passes(&gateway.computer, AN_HOUR).await;

    assert_eq!(gateway.signal().device_lookups(), lookups + 1);
    assert_eq!(gateway.asked_of_alex().len(), 0);
    gateway.send("after all");
    settled().await;
    assert_eq!(gateway.alex.reads()[0].text, "after all");
}

#[tokio::test(start_paused = true)]
async fn starts_a_new_session_when_a_contact_could_not_read_what_it_was_sent() {
    let gateway = Gateway::new().await;
    gateway.send("first");
    settled().await;
    assert_eq!(gateway.alex.reads().len(), 1);
    let request = gateway.alex.asks_to_have_the_last_again();
    let lookups = gateway.signal().device_lookups();

    gateway.delivers(&request).await;
    settled().await;
    assert_eq!(gateway.alex.reads(), [], "no text is kept to send again");
    gateway.send("second");
    settled().await;

    assert_eq!(gateway.signal().device_lookups(), lookups + 1);
    assert_eq!(gateway.alex.reads()[0].text, "second");
}

#[tokio::test(start_paused = true)]
async fn copies_to_our_phone_after_a_month_without_a_word_from_it() {
    let mut gateway = Gateway::new().await;
    gateway.send("first");
    settled().await;
    assert_eq!(gateway.phone.reads().len(), 1);

    passes(&gateway.computer, 31 * DAY).await;
    gateway.send("second");
    settled().await;

    assert_eq!(gateway.phone.reads()[0].text, "second");
    assert_eq!(gateway.stop().await.sync_failures(), Ok(0));
}

#[tokio::test(start_paused = true)]
async fn renews_a_session_a_contact_left_unanswered_for_a_month_before_writing() {
    let gateway = Gateway::never_written().await;
    gateway.send("first");
    settled().await;
    assert_eq!(gateway.alex.reads().len(), 1);
    passes(&gateway.computer, 31 * DAY).await;
    let submissions = gateway.signal().submissions();

    gateway.send("second");
    // Nothing is tried in a session that can no longer be written in, so nothing is put off.
    sleep(Duration::from_millis(1)).await;

    assert_eq!(gateway.signal().submissions(), submissions + 1);
    assert_eq!(gateway.alex.reads()[0].text, "second");
}

#[tokio::test(start_paused = true)]
async fn keeps_a_chat_going_after_more_is_lost_than_a_session_can_hold() {
    let mut gateway = Gateway::new().await;
    for _ in 0..3 {
        // Only the last of these arrives, and a key is kept for each that did not.
        let last = (0..2_001)
            .map(|_| gateway.alex.writes(&Written::text("lost")))
            .last()
            .expect("written");
        gateway.delivers(&last).await;
        gateway.send("on we go");
        settled().await;
        // Reading it moves Alex on, so that the next gap needs keys of its own.
        assert_eq!(gateway.alex.reads().len(), 1);
    }

    gateway.send("are you there");
    settled().await;
    assert_eq!(
        gateway.alex.reads().last().expect("read").text,
        "are you there"
    );
    gateway.alex_writes(&Written::text("here")).await;
    settled().await;

    assert!(gateway.kept().await.0.contains(&"here".to_owned()));
}

#[tokio::test(start_paused = true)]
async fn keeps_other_contacts_working_while_one_session_is_broken() {
    let mut gateway = Gateway::new().await;
    let mut blake = gateway.with_blake().await;
    gateway.alex_writes_damaged().await;

    gateway
        .delivers(&blake.writes(&Written::text("from Blake")))
        .await;
    let send = gateway.try_send(BLAKE, "to Blake");
    settled().await;

    assert!(send.is_ok(), "{send:?}");
    assert_eq!(blake.reads()[0].text, "to Blake");
    let kept = vec!["from Blake".to_owned(), "hello there".to_owned()];
    assert_eq!(gateway.kept().await, (kept, 1));
}

/// The devices of Alex that there is a session with.
async fn alex_sessions(gateway: &mut Gateway) -> Vec<u8> {
    let mut store = gateway.stop().await;
    let devices = store
        .attempt(link_of(&store), |change| {
            change.session_devices(ACCOUNT, ALEX)
        })
        .expect("read")
        .expect("listed");
    drop(store);
    gateway.start().await;
    devices.into_iter().map(DeviceId::number).collect()
}

/// Which of Alex's devices have read something since this was last asked.
fn read_by_alex(gateway: &Gateway) -> Vec<(u8, String)> {
    let read = gateway.alex.reads();
    read.into_iter()
        .map(|message| (message.device, message.text))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn stops_writing_to_a_device_a_contact_has_removed() {
    let mut gateway = Gateway::new().await;
    gateway.alex.registers_device(2, 1_000);
    gateway.send("to both");
    settled().await;
    assert_eq!(read_by_alex(&gateway).len(), 2);

    gateway.alex.removes_device(2);
    gateway.send("to the one left");
    settled().await;

    assert_eq!(read_by_alex(&gateway), [(1, "to the one left".to_owned())]);
    assert_eq!(alex_sessions(&mut gateway).await, [1]);
}

#[tokio::test(start_paused = true)]
async fn leaves_out_a_device_removed_while_its_keys_were_being_fetched() {
    let mut gateway = Gateway::new().await;
    // Signal names a device that is gone again by the time its keys are asked for.
    let refused = SubmissionAnswer::DevicesChanged {
        missing: DeviceId::new(2).into_iter().collect(),
        extra: Vec::new(),
        stale: Vec::new(),
    };
    gateway.signal().answer_next_submission(refused);

    let send = gateway.send("still sent");
    passes(&gateway.computer, AN_HOUR).await;

    assert_eq!(read_by_alex(&gateway), [(1, "still sent".to_owned())]);
    assert_eq!(alex_sessions(&mut gateway).await, [1]);
    let store = gateway.stop().await;
    let result = store.send_result(send).expect("read").expect("ended");
    assert_eq!(result.1.outcome, SendOutcome::Sent);
}

#[tokio::test(start_paused = true)]
async fn sends_to_the_recipient_once_when_every_copy_fails_and_the_daemon_restarts() {
    let mut gateway = Gateway::new().await;
    let mut sends = Vec::new();
    for text in ["one", "two", "three"] {
        let signal = gateway.signal();
        // The part is taken, and its copy is not.
        signal.answer_next_submission(SubmissionAnswer::Accepted);
        signal.answer_next_submission(SubmissionAnswer::InDoubt);
        sends.push(gateway.send(text));
        settled().await;
    }

    gateway.restart().await;
    passes(&gateway.computer, DAY).await;

    assert_eq!(gateway.signal().submissions(), 3);
    assert_eq!(gateway.signal().copies(), 3);
    let store = gateway.stop().await;
    assert_eq!(store.sync_failures(), Ok(3));
    for send in sends {
        let result = store.send_result(send).expect("read").expect("ended");
        assert_eq!(result.1.outcome, SendOutcome::Sent);
    }
    assert_eq!(store.waiting_copies(link_of(&store)), Ok(Vec::new()));
}

/// Operations carried out before the daemon is given time to act on them, all at once.
const TOGETHER: usize = 20;
/// Ten thousand operations, one group at a time, cover a little over 90 days.
const BETWEEN_GROUPS: Duration = Duration::from_mins(13 * TOGETHER as u64);
const GROUPS_BETWEEN_RESTARTS: usize = 20;

/// The texts the first device of a contact, or of our own phone, has read.
fn on_first_device(read: Vec<Received>) -> impl Iterator<Item = String> {
    read.into_iter()
        .filter(|message| message.device == 1)
        .map(|message| message.text)
}

fn sorted(mut texts: Vec<String>) -> Vec<String> {
    texts.sort_unstable();
    texts
}

/// What each side wrote and read in a long run.
struct Run {
    gateway: Gateway,
    blake: SimulatedContact,
    /// Envelopes Signal holds for us until they are acknowledged.
    delivered: usize,
    written: Vec<String>,
    received: Vec<String>,
    damaged: u64,
    /// Every send, and those whose result has not been looked at.
    to_alex: Vec<String>,
    to_blake: Vec<String>,
    unchecked: Vec<SendId>,
    read_by_alex: Vec<String>,
    read_by_blake: Vec<String>,
    copied: Vec<String>,
}

impl Run {
    async fn new() -> Self {
        let mut gateway = Gateway::new().await;
        let mut blake = gateway.with_blake().await;
        // So that the chat's timer is known.
        let hello = blake.writes(&Written::text("blake is here"));
        gateway.delivers(&hello).await;
        let delivered = gateway.signal().acknowledged();
        Self {
            gateway,
            blake,
            delivered,
            written: vec!["hello there".to_owned(), "blake is here".to_owned()],
            received: Vec::new(),
            damaged: 0,
            to_alex: Vec::new(),
            to_blake: Vec::new(),
            unchecked: Vec::new(),
            read_by_alex: Vec::new(),
            read_by_blake: Vec::new(),
            copied: Vec::new(),
        }
    }

    fn deliver(&mut self, envelope: &[u8]) {
        self.delivered += 1;
        self.gateway.signal().send(envelope);
    }

    fn send(&mut self, chat: AccountId, text: String) {
        let send = self.gateway.try_send(chat, &text).expect("accepted");
        self.unchecked.push(send);
        if chat == ALEX {
            self.to_alex.push(text);
        } else {
            self.to_blake.push(text);
        }
    }

    fn alex_writes(&mut self, text: String) {
        let envelope = self.gateway.alex.writes(&Written::text(&text));
        self.deliver(&envelope);
        self.written.push(text);
    }

    fn blake_writes(&mut self, text: String) {
        let envelope = self.blake.writes(&Written::text(&text));
        self.deliver(&envelope);
        self.written.push(text);
    }

    fn operation(&mut self, group: usize, step: usize, is_blake_away: bool) {
        let text = format!("{group}-{step}");
        match step % 5 {
            0 => self.send(ALEX, text),
            2 if !is_blake_away => self.send(BLAKE, text),
            3 if !is_blake_away => self.blake_writes(text),
            4 if group % 5 == 4 && step == 4 => {
                let envelope = self.gateway.alex.writes_damaged(&Written::text(&text));
                self.deliver(&envelope);
                self.damaged += 1;
            }
            _ => self.alex_writes(text),
        }
    }

    /// Waits until everything has been acted on, and lets everyone read.
    async fn settle(&mut self) {
        let signal = self.gateway.signal();
        within(A_WHILE, || signal.acknowledged() == self.delivered).await;
        sleep(A_WHILE).await;
        self.read_by_alex
            .extend(on_first_device(self.gateway.alex.reads()));
        self.read_by_blake
            .extend(on_first_device(self.blake.reads()));
        self.copied
            .extend(on_first_device(self.gateway.phone.reads()));
    }

    /// Takes what waits for an app and the results, as apps will, so that neither fills up.
    async fn restart_and_collect(&mut self) {
        let mut store = self.gateway.stop().await;
        let link = link_of(&store);
        let events = store.waiting_events(link).expect("read");
        self.received
            .extend(events.iter().map(|event| event.text.as_str().to_owned()));
        for contact in [ALEX, BLAKE] {
            let now = self.gateway.computer.clock.true_time();
            store.withdraw(link, contact, now).expect("taken");
        }
        for send in &self.unchecked {
            let result = store.send_result(*send).expect("read");
            let outcome = result.map(|(_, result)| result.outcome);
            assert_eq!(outcome, Some(SendOutcome::Sent), "{result:?}");
        }
        // One change may touch only so many records.
        for chunk in std::mem::take(&mut self.unchecked).chunks(50) {
            store
                .write(Purpose::Completion, |transaction| {
                    chunk.iter().try_for_each(|send| {
                        transaction.delete_record(Collection::Results, send.bytes())
                    })
                })
                .expect("taken");
        }
        drop(store);
        self.gateway.start().await;
    }

    /// Things that happen around the messages: keys are taken by others, uploads go unanswered,
    /// Alex adds and removes a device and Blake starts anew.
    fn disturb(&mut self, group: usize) {
        let signal = self.gateway.signal();
        signal.use_one_time_keys(ACCOUNT, 10);
        if group % 15 == 7 {
            signal.lose_next_upload_answer();
        }
        match group % 25 {
            10 => self.gateway.alex.registers_device(2, 1_000),
            20 => self.gateway.alex.removes_device(2),
            _ => {}
        }
    }

    async fn group(&mut self, group: usize) {
        // Blake takes a key and first writes with it two days later, when it must still be there.
        let is_blake_away = (12..24).contains(&(group % 30));
        if group % 30 == 12 {
            self.blake
                .start_session(FIRST_ACCOUNT, OurIdentity::Account);
        }
        for step in 0..TOGETHER {
            self.operation(group, step, is_blake_away);
        }
        self.settle().await;
        self.disturb(group);
        passes(&self.gateway.computer, BETWEEN_GROUPS).await;
        if group % GROUPS_BETWEEN_RESTARTS == GROUPS_BETWEEN_RESTARTS - 1 {
            self.restart_and_collect().await;
        }
    }
}

/// Every message arrives once, whatever else is going on, and both contacts can still be written
/// to and heard at the end.
async fn keeps_every_session_usable(operations: usize) {
    let mut run = Run::new().await;

    for group in 0..operations / TOGETHER {
        run.group(group).await;
    }
    run.alex_writes("alex at the end".to_owned());
    run.blake_writes("blake at the end".to_owned());
    run.settle().await;
    run.send(ALEX, "to alex at the end".to_owned());
    run.send(BLAKE, "to blake at the end".to_owned());
    run.settle().await;
    run.restart_and_collect().await;

    assert_eq!(sorted(run.received), sorted(run.written));
    assert_eq!(run.read_by_alex, run.to_alex);
    assert_eq!(run.read_by_blake, run.to_blake);
    let sent = run.to_alex.into_iter().chain(run.to_blake).collect();
    assert_eq!(sorted(run.copied), sorted(sent));
    let mut gateway = run.gateway;
    assert!(!warns_of_overdue_upkeep(
        gateway.daemon.as_ref().expect("running")
    ));
    assert_eq!(gateway.kept().await.1, run.damaged);
}

#[tokio::test(start_paused = true)]
async fn keeps_every_session_usable_through_600_mixed_operations() {
    keeps_every_session_usable(600).await;
}

/// Run by name in a release build: it takes several minutes.
#[tokio::test(start_paused = true)]
#[ignore = "takes several minutes"]
async fn keeps_every_session_usable_through_10_000_mixed_operations() {
    let started = std::time::Instant::now();
    keeps_every_session_usable(10_000).await;
    report(&format!("10,000 operations took {:?}", started.elapsed()));
}

#[tokio::test(start_paused = true)]
async fn leaves_the_keys_alone_while_the_time_is_in_doubt() {
    let (computer, daemon) = started().await;

    computer.clock.set(40 * DAY, Duration::ZERO);
    sleep(A_WHILE).await;

    assert_eq!(computer.signal.uploads(), 2);
    computer.clock.set(Duration::ZERO, Duration::ZERO);
    sleep(A_WHILE).await;
    daemon.stop().await;
    let (store, link) = data(&computer);
    let done = store.upkeep(link, ACCOUNT).expect("read").expect("noted");
    assert!(done.last_done <= computer.clock.true_time());
}

#[tokio::test(start_paused = true)]
async fn waits_as_long_as_signal_asks_from_when_it_asked() {
    let computer = Computer::new();
    computer.signal.delay_key_counts(Duration::from_secs(20));
    let wait = RequestFailure::DelayRequested(Duration::from_secs(30));
    computer.signal.fail_next_request(wait);
    let daemon = computer.start_daemon();
    within(A_WHILE, || computer.signal.key_counts_asked() == 1).await;

    // The answer comes after 20 seconds, so the wait ends after 50.
    sleep(Duration::from_secs(42)).await;
    assert_eq!(computer.signal.key_counts_asked(), 1);

    computer.signal.delay_key_counts(Duration::ZERO);
    supplied(&computer).await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn waits_as_long_as_signal_asks_across_a_restart() {
    let computer = Computer::new();
    let wait = RequestFailure::DelayRequested(12 * HOUR);
    computer.signal.fail_next_request(wait);
    let daemon = computer.start_daemon();
    computer.connects().await;
    sleep(A_WHILE).await;
    daemon.stop().await;

    let daemon = computer.start_daemon();
    computer.connects().await;
    sleep(A_WHILE).await;
    assert_eq!(computer.signal.key_counts_asked(), 1);
    passes(&computer, 13 * HOUR).await;

    supplied(&computer).await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn keeps_no_more_requests_waiting_for_a_contact_than_a_day_allows() {
    let mut gateway = Gateway::new().await;
    let wait = SubmissionAnswer::WaitRequested(50 * HOUR);
    gateway.signal().answer_next_submission(wait);
    gateway.send("held up");
    settled().await;

    for _ in 0..8 {
        gateway.alex_writes_damaged().await;
        passes(&gateway.computer, 6 * HOUR).await;
    }
    assert_eq!(gateway.asked_of_alex().len(), 0);
    passes(&gateway.computer, 3 * HOUR).await;

    assert_eq!(gateway.asked_of_alex().len(), 5);
}

#[tokio::test(start_paused = true)]
async fn leaves_the_keys_alone_when_it_starts_with_a_clock_signal_disagrees_with() {
    let computer = Computer::new();
    computer.clock.set(40 * DAY, Duration::ZERO);
    let daemon = computer.start_daemon();
    computer.connects().await;
    sleep(A_WHILE).await;

    assert_eq!(computer.signal.key_counts_asked(), 0);
    daemon.stop().await;
}
