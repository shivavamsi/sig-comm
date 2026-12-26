//! Accepted sends: what is kept, how each part moves and the one result, without text, that is left.

mod support;

use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink};
use sig_comm_core::formatting::Part;
use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::{ProtocolRecords as _, RecordKey};
use sig_comm_core::send_state::{
    AcceptedSend, FailureReason, PartState, SendId, SendOutcome, SendPart, SendResult, SyncCopy,
};
use sig_comm_core::submission::{DeviceMessage, MessageKind};
use sig_comm_core::text_message::{EventId, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_store::{NewSend, PartOutcome, SendHold, Store, StoreError};
use support::{Folder, fill_to_the_last_page};

const OURS: AccountId = AccountId::from_bytes([0xa1; 16]);
const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const SAM: AccountId = AccountId::from_bytes([0x5a; 16]);

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000 + seconds)
}

fn open(folder: &Folder) -> Store {
    Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens")
}

fn activate(store: &mut Store) -> LinkNumber {
    let new = NewLink {
        credentials: Credentials {
            account: OURS,
            device: DeviceId::new(2).expect("a device"),
            password: "password".to_owned(),
        },
        phone_identity: OURS,
        records: Vec::new(),
    };
    store.activate(&new, at(0)).expect("linked")
}

fn contact(account: AccountId, alias: &str) -> Contact {
    Contact {
        approval: ApprovalId::from_bytes([3; 16]),
        account,
        name: Name::parse(alias).expect("a name"),
        identity: Identity::from_bytes(&[1; 33]).expect("an identity"),
    }
}

fn linked(name: &str) -> (Folder, Store, LinkNumber) {
    let folder = Folder::new(name);
    let mut store = open(&folder);
    let link = activate(&mut store);
    for (account, alias) in [(ALEX, "alex"), (SAM, "sam")] {
        store
            .approve(link, &contact(account, alias))
            .expect("approved");
    }
    (folder, store, link)
}

fn send_id(number: u16) -> SendId {
    let mut bytes = [0x5e; 16];
    bytes[14..].copy_from_slice(&number.to_be_bytes());
    SendId::from_bytes(bytes)
}

fn event_of(number: u16) -> EventId {
    let mut bytes = [0xe7; 16];
    bytes[14..].copy_from_slice(&number.to_be_bytes());
    EventId::from_bytes(bytes)
}

fn queue(
    store: &mut Store,
    link: LinkNumber,
    number: u16,
    chat: AccountId,
    texts: &[&str],
) -> Result<(), StoreError> {
    let texts: Vec<Part> = texts
        .iter()
        .map(|text| Part::plain(TextMessage::new((*text).to_owned()).expect("a text")))
        .collect();
    let send = NewSend {
        id: send_id(number),
        event: event_of(number),
        approval: ApprovalId::from_bytes([3; 16]),
        chat: chat.into(),
        expires: at(1_000),
        parts: &texts,
        members: &[],
    };
    store.queue_send(link, &send, at(10))
}

fn parts(store: &Store, link: LinkNumber) -> Vec<SendPart> {
    store.unfinished_parts(link).expect("read")
}

fn states(store: &Store, link: LinkNumber) -> Vec<(u16, PartState)> {
    parts(store, link)
        .iter()
        .map(|part| (part.number, part.state))
        .collect()
}

fn hand_over(store: &mut Store, link: LinkNumber, send: u16, part: u16) {
    let moved = store.attempt(link, |change| change.hand_over(send_id(send), part));
    assert_eq!(moved, Ok(Ok(true)));
}

fn settle(store: &mut Store, link: LinkNumber, send: u16, part: u16, outcome: PartOutcome) {
    let moved = store.attempt(link, |change| change.settle(send_id(send), part, outcome));
    assert_eq!(moved, Ok(Ok(true)));
}

fn result(store: &Store, send: u16) -> Option<SendResult> {
    let found = store.send_result(send_id(send)).expect("read")?;
    assert_eq!(found.0, event_of(send));
    Some(found.1)
}

fn ended(
    outcome: SendOutcome,
    reason: Option<FailureReason>,
    confirmed: u16,
    total: u16,
) -> SendResult {
    SendResult {
        outcome,
        reason,
        confirmed_parts: confirmed,
        total_parts: total,
        members: None,
    }
}

fn holds_text(folder: &Folder, text: &str) -> bool {
    folder.contents().values().any(|content| {
        content
            .windows(text.len())
            .any(|window| window == text.as_bytes())
    })
}

#[test]
fn keeps_what_was_accepted_across_a_restart() {
    let (folder, mut store, link) = linked("accepted");

    queue(&mut store, link, 1, ALEX, &["first", "second"]).expect("accepted");
    drop(store);
    let kept = parts(&open(&folder), link);

    assert_eq!(kept.len(), 2);
    let send = AcceptedSend {
        id: send_id(1),
        event: event_of(1),
        link,
        approval: ApprovalId::from_bytes([3; 16]),
        chat: ALEX.into(),
        queued: at(10),
        expires: at(1_000),
        total_parts: 2,
    };
    let expected: Vec<SendPart> = [
        (0, 1_798_000_010_000, "first"),
        (1, 1_798_000_010_001, "second"),
    ]
    .into_iter()
    .map(|(number, sent_milliseconds, text)| SendPart {
        send,
        number,
        sent_milliseconds,
        state: PartState::Waiting,
        attempts: 0,
        next_attempt: at(10),
        text: TextMessage::new(text.to_owned()).expect("a text"),
        styles: Vec::new(),
        members: Vec::new(),
    })
    .collect();
    assert_eq!(kept, expected);
}

#[test]
fn gives_every_message_a_time_no_other_has() {
    let (folder, mut store, link) = linked("times");
    queue(&mut store, link, 1, ALEX, &["a", "b"]).expect("accepted");
    drop(store);
    let mut store = open(&folder);
    queue(&mut store, link, 2, SAM, &["c"]).expect("accepted");

    let times: Vec<u64> = parts(&store, link)
        .iter()
        .map(|part| part.sent_milliseconds)
        .collect();

    let first = 1_798_000_010_000;
    assert_eq!(times, [first, first + 1, first + 2]);
}

#[test]
fn ends_a_send_as_sent_once_every_part_is_accepted_and_keeps_no_text() {
    let (folder, mut store, link) = linked("sent");
    queue(&mut store, link, 1, ALEX, &["TEXT-ONE", "TEXT-TWO"]).expect("accepted");

    hand_over(&mut store, link, 1, 0);
    assert_eq!(
        states(&store, link),
        [(0, PartState::Attempting), (1, PartState::Waiting)]
    );
    assert_eq!(parts(&store, link)[0].attempts, 1);
    settle(&mut store, link, 1, 0, PartOutcome::Accepted);
    assert_eq!(result(&store, 1), None);
    hand_over(&mut store, link, 1, 1);
    settle(&mut store, link, 1, 1, PartOutcome::Accepted);

    assert_eq!(
        result(&store, 1),
        Some(ended(SendOutcome::Sent, None, 2, 2))
    );
    assert_eq!(parts(&store, link), []);
    assert!(!holds_text(&folder, "TEXT-ONE"));
    assert!(!holds_text(&folder, "TEXT-TWO"));
}

#[test]
fn keeps_a_part_signal_did_not_take_for_the_next_attempt() {
    let (_folder, mut store, link) = linked("again");
    queue(&mut store, link, 1, ALEX, &["text"]).expect("accepted");
    let sent = parts(&store, link)[0].sent_milliseconds;
    hand_over(&mut store, link, 1, 0);

    settle(&mut store, link, 1, 0, PartOutcome::TryAgain(at(77)));

    let part = parts(&store, link).remove(0);
    assert_eq!(part.state, PartState::Waiting);
    assert_eq!(part.next_attempt, at(77));
    assert_eq!(part.attempts, 1);
    assert_eq!(part.sent_milliseconds, sent);
    assert_eq!(result(&store, 1), None);
}

#[test]
fn skips_the_rest_of_a_send_once_a_part_is_refused_or_in_doubt() {
    for (outcome, expected) in [
        (
            PartOutcome::Refused(FailureReason::AccountNotFound),
            ended(
                SendOutcome::Failed,
                Some(FailureReason::AccountNotFound),
                1,
                3,
            ),
        ),
        (
            PartOutcome::InDoubt,
            ended(SendOutcome::Unknown, Some(FailureReason::Uncertain), 1, 3),
        ),
    ] {
        let (_folder, mut store, link) = linked("stop");
        queue(&mut store, link, 1, ALEX, &["a", "b", "c"]).expect("accepted");
        hand_over(&mut store, link, 1, 0);
        settle(&mut store, link, 1, 0, PartOutcome::Accepted);
        hand_over(&mut store, link, 1, 1);

        settle(&mut store, link, 1, 1, outcome);

        assert_eq!(result(&store, 1), Some(expected), "{outcome:?}");
        assert_eq!(parts(&store, link), []);
    }
}

#[test]
fn moves_no_part_that_is_not_where_the_move_starts() {
    let (_folder, mut store, link) = linked("moves");
    queue(&mut store, link, 1, ALEX, &["text"]).expect("accepted");
    let accept = |store: &mut Store| {
        store.attempt(link, |change| {
            change.settle(send_id(1), 0, PartOutcome::Accepted)
        })
    };

    // Nothing was handed over, so there is no answer to record.
    assert_eq!(accept(&mut store), Ok(Ok(false)));
    assert_eq!(states(&store, link), [(0, PartState::Waiting)]);
    hand_over(&mut store, link, 1, 0);
    // It is not handed over twice.
    let again = store.attempt(link, |change| change.hand_over(send_id(1), 0));
    assert_eq!(again, Ok(Ok(false)));
    assert_eq!(parts(&store, link)[0].attempts, 1);
    assert_eq!(accept(&mut store), Ok(Ok(true)));
    assert_eq!(accept(&mut store), Ok(Ok(false)));
}

#[test]
fn takes_a_part_handed_over_before_a_stop_as_in_doubt() {
    let (folder, mut store, link) = linked("interrupted");
    queue(&mut store, link, 1, ALEX, &["a", "b"]).expect("accepted");
    queue(&mut store, link, 2, SAM, &["c"]).expect("accepted");
    hand_over(&mut store, link, 1, 0);
    drop(store);
    let mut store = open(&folder);

    store.settle_interrupted(link).expect("settled");

    assert_eq!(
        result(&store, 1),
        Some(ended(
            SendOutcome::Unknown,
            Some(FailureReason::Uncertain),
            0,
            2
        ))
    );
    assert_eq!(states(&store, link), [(0, PartState::Waiting)]);
    assert_eq!(result(&store, 2), None);
}

#[test]
fn ends_the_sends_of_a_chat_that_have_nothing_at_signal() {
    let (_folder, mut store, link) = linked("chat");
    queue(&mut store, link, 1, ALEX, &["a", "b"]).expect("accepted");
    queue(&mut store, link, 2, ALEX, &["c"]).expect("accepted");
    queue(&mut store, link, 3, SAM, &["d"]).expect("accepted");
    hand_over(&mut store, link, 1, 0);

    store
        .stop_chat_sends(link, ALEX.into(), FailureReason::TimerActive)
        .expect("stopped");

    assert_eq!(
        result(&store, 2),
        Some(ended(
            SendOutcome::Failed,
            Some(FailureReason::TimerActive),
            0,
            1
        ))
    );
    // Its answer is still to come.
    assert_eq!(result(&store, 1), None);
    assert_eq!(result(&store, 3), None);
    assert_eq!(parts(&store, link).len(), 3);
}

#[test]
fn ends_a_send_at_its_expiry() {
    let (_folder, mut store, link) = linked("expiry");
    queue(&mut store, link, 1, ALEX, &["a"]).expect("accepted");

    store.expire_sends(link, at(999)).expect("looked");
    assert_eq!(result(&store, 1), None);
    store.expire_sends(link, at(1_000)).expect("looked");

    assert_eq!(
        result(&store, 1),
        Some(ended(
            SendOutcome::Failed,
            Some(FailureReason::Expired),
            0,
            1
        ))
    );
}

#[test]
fn stops_what_waits_for_a_contact_who_is_removed_or_suspended_and_erases_its_text() {
    let (folder, mut store, link) = linked("withdrawn");
    queue(&mut store, link, 1, ALEX, &["TEXT-FOR-ALEX"]).expect("accepted");
    queue(&mut store, link, 2, SAM, &["TEXT-FOR-SAM"]).expect("accepted");

    store
        .remove_contact(link, OURS, ALEX, at(20))
        .expect("removed");
    let seen = Identity::from_bytes(&[2; 33]).expect("an identity");
    store
        .suspend(link, OURS, SAM, seen, at(20))
        .expect("suspended");

    for (send, reason) in [
        (1, FailureReason::AccessRemoved),
        (2, FailureReason::IdentityChanged),
    ] {
        assert_eq!(
            result(&store, send),
            Some(ended(SendOutcome::Failed, Some(reason), 0, 1))
        );
    }
    assert!(!holds_text(&folder, "TEXT-FOR-ALEX"));
    assert!(!holds_text(&folder, "TEXT-FOR-SAM"));
}

#[test]
fn stops_at_start_what_waits_for_anyone_no_longer_trusted() {
    let (_folder, mut store, link) = linked("start");
    queue(&mut store, link, 1, ALEX, &["a"]).expect("accepted");
    queue(&mut store, link, 2, SAM, &["b"]).expect("accepted");
    // As a stop between removing a contact and stopping their sends would leave it.
    store
        .write(sig_comm_store::Purpose::Completion, |transaction| {
            transaction.delete_record(Collection::Contacts, &link.key(ALEX.bytes()))
        })
        .expect("removed without the rest");

    store.withdraw_untrusted(link, OURS, at(20)).expect("swept");

    assert_eq!(
        result(&store, 1),
        Some(ended(
            SendOutcome::Failed,
            Some(FailureReason::AccessRemoved),
            0,
            1
        ))
    );
    assert_eq!(result(&store, 2), None);
}

#[test]
fn accepts_500_parts_and_no_more() {
    let (_folder, mut store, link) = linked("parts");
    for number in 0..100 {
        queue(&mut store, link, number, ALEX, &["a", "b", "c", "d", "e"]).expect("accepted");
    }

    assert_eq!(
        queue(&mut store, link, 100, ALEX, &["one more"]),
        Err(StoreError::LimitReached(Collection::OutgoingParts))
    );
    assert_eq!(parts(&store, link).len(), 500);
}

#[test]
fn accepts_a_send_of_one_to_five_parts() {
    let (_folder, mut store, link) = linked("five");

    for texts in [[].as_slice(), &["a", "b", "c", "d", "e", "f"]] {
        assert_eq!(
            queue(&mut store, link, 1, ALEX, texts),
            Err(StoreError::TooLarge),
            "{texts:?}"
        );
    }
    assert_eq!(parts(&store, link), []);
    queue(&mut store, link, 1, ALEX, &["a", "b", "c", "d", "e"]).expect("accepted");
}

#[test]
fn accepts_a_send_only_while_there_is_room_for_its_result() {
    let (_folder, mut store, link) = linked("results");
    store
        .write(sig_comm_store::Purpose::Completion, |transaction| {
            (0..99_u32).try_for_each(|number| {
                transaction.put_record(Collection::Results, &number.to_be_bytes(), &[0])
            })
        })
        .expect("filled");
    for chunk in 0..9_u32 {
        store
            .write(sig_comm_store::Purpose::Completion, |transaction| {
                (0..100_u32).try_for_each(|number| {
                    let key = (1_000 + chunk * 100 + number).to_be_bytes();
                    transaction.put_record(Collection::Results, &key, &[0])
                })
            })
            .expect("filled");
    }

    queue(&mut store, link, 1, ALEX, &["the last one with room"]).expect("accepted");
    assert_eq!(
        queue(&mut store, link, 2, ALEX, &["no room"]),
        Err(StoreError::LimitReached(Collection::Results))
    );
    // What was accepted still gets its result.
    hand_over(&mut store, link, 1, 0);
    settle(&mut store, link, 1, 0, PartOutcome::Accepted);
    assert_eq!(
        result(&store, 1),
        Some(ended(SendOutcome::Sent, None, 1, 1))
    );
}

#[test]
fn finishes_an_accepted_send_when_nothing_new_fits() {
    let folder = Folder::new("full");
    let mut store = Store::open(folder.path(), 7_000_000).expect("opens");
    let link = activate(&mut store);
    store
        .approve(link, &contact(ALEX, "alex"))
        .expect("approved");
    queue(&mut store, link, 1, ALEX, &["text"]).expect("accepted");
    fill_to_the_last_page(&mut store);

    assert_eq!(
        queue(&mut store, link, 2, ALEX, &["another"]),
        Err(StoreError::Full)
    );
    hand_over(&mut store, link, 1, 0);
    settle(&mut store, link, 1, 0, PartOutcome::Accepted);

    assert_eq!(
        result(&store, 1),
        Some(ended(SendOutcome::Sent, None, 1, 1))
    );
}

#[test]
fn remembers_that_sending_is_held() {
    let (folder, mut store, link) = linked("hold");
    assert_eq!(store.send_hold(), Ok(SendHold::default()));
    let hold = SendHold {
        until: Some(at(60)),
        challenged: Some(link),
        is_attempt_allowed: false,
    };

    store.save_send_hold(hold).expect("saved");
    drop(store);

    assert_eq!(open(&folder).send_hold(), Ok(hold));
}

#[test]
fn ends_the_sends_it_is_given_a_reason_for_and_no_other() {
    let (_folder, mut store, link) = linked("named");
    queue(&mut store, link, 1, ALEX, &["a"]).expect("accepted");
    queue(&mut store, link, 2, ALEX, &["b"]).expect("accepted");
    queue(&mut store, link, 3, ALEX, &["c"]).expect("accepted");
    hand_over(&mut store, link, 3, 0);

    store
        .end_sends(link, |send| {
            (send.id != send_id(2)).then_some(FailureReason::TimerUnknown)
        })
        .expect("ended");

    let reason = Some(FailureReason::TimerUnknown);
    assert_eq!(
        result(&store, 1),
        Some(ended(SendOutcome::Failed, reason, 0, 1))
    );
    assert_eq!(result(&store, 2), None);
    // Its answer is still to come.
    assert_eq!(result(&store, 3), None);
}

#[test]
fn puts_off_a_waiting_part_without_handing_it_over() {
    let (_folder, mut store, link) = linked("postponed");
    queue(&mut store, link, 1, ALEX, &["text"]).expect("accepted");
    let postpone =
        |store: &mut Store| store.attempt(link, |change| change.postpone(send_id(1), 0, at(55)));

    assert_eq!(postpone(&mut store), Ok(Ok(true)));

    let part = parts(&store, link).remove(0);
    assert_eq!(part.state, PartState::Waiting);
    assert_eq!(part.next_attempt, at(55));
    // The waits grow with every try, whatever stopped it.
    assert_eq!(part.attempts, 1);
    hand_over(&mut store, link, 1, 0);
    assert_eq!(postpone(&mut store), Ok(Ok(false)));
}

#[test]
fn forgets_how_a_contact_wrote_with_the_rest_of_their_chat() {
    let (_folder, mut store, link) = linked("phone-number");
    let key = RecordKey::WritesToPhoneNumber(ALEX);
    let saved = store.attempt(link, |change| change.save(key, &[1]));
    assert_eq!(saved, Ok(Ok(())));

    store
        .remove_contact(link, OURS, ALEX, at(20))
        .expect("removed");

    let kept = store.attempt(link, |change| change.record(key));
    assert_eq!(kept, Ok(Ok(None)));
}

fn copy(send: u16, expires: u64) -> SyncCopy {
    let message = |device, kind, byte| DeviceMessage {
        device: DeviceId::new(device).expect("a device"),
        registration_id: 4_000 + u32::from(device),
        kind,
        content: vec![byte; 700],
    };
    SyncCopy {
        send: send_id(send),
        number: 0,
        sent_milliseconds: 1_798_000_010_000 + u64::from(send),
        expires: at(expires),
        messages: vec![
            message(1, MessageKind::InSession, 0xc1),
            message(3, MessageKind::FirstInSession, 0xc3),
        ],
    }
}

fn keep_copy(store: &mut Store, link: LinkNumber, copy: &SyncCopy) -> bool {
    let saved = store.attempt(link, |change| change.save_copy(copy));
    saved.expect("written").expect("kept")
}

fn hand_over_copy(store: &mut Store, link: LinkNumber, send: u16) -> bool {
    let moved = store.attempt(link, |change| change.hand_over_copy(send_id(send), 0));
    moved.expect("written").expect("moved")
}

fn finish_copy(store: &mut Store, link: LinkNumber, send: u16, is_synced: bool) -> bool {
    let moved = store.attempt(link, |change| {
        change.finish_copy(send_id(send), 0, is_synced)
    });
    moved.expect("written").expect("finished")
}

fn copies(store: &Store, link: LinkNumber) -> Vec<SyncCopy> {
    store.waiting_copies(link).expect("read")
}

/// Whether any file holds a run of this byte, as the content of a copy is made of.
fn holds_bytes(folder: &Folder, byte: u8) -> bool {
    folder
        .contents()
        .values()
        .any(|content| content.windows(64).any(|window| window == [byte; 64]))
}

#[test]
fn keeps_a_copy_until_it_has_been_tried_once() {
    let (folder, mut store, link) = linked("copy");
    let (second, first) = (copy(2, 1_000), copy(1, 1_000));
    assert!(keep_copy(&mut store, link, &second));
    assert!(keep_copy(&mut store, link, &first));
    drop(store);
    let mut store = open(&folder);

    // In the order the messages they copy were sent.
    assert_eq!(copies(&store, link), [first, second.clone()]);
    assert!(hand_over_copy(&mut store, link, 1));
    assert!(!hand_over_copy(&mut store, link, 1));
    assert_eq!(copies(&store, link), [second]);
    assert!(finish_copy(&mut store, link, 1, true));
    assert!(!finish_copy(&mut store, link, 1, true));
    // A copy that was not handed over is not finished.
    assert!(!finish_copy(&mut store, link, 2, true));

    assert_eq!(store.sync_failures(), Ok(0));
}

#[test]
fn keeps_no_copy_once_it_has_been_tried() {
    let (folder, mut store, link) = linked("erased");
    assert!(keep_copy(&mut store, link, &copy(1, 1_000)));
    assert!(holds_bytes(&folder, 0xc1));
    assert!(hand_over_copy(&mut store, link, 1));

    assert!(finish_copy(&mut store, link, 1, false));

    assert!(!holds_bytes(&folder, 0xc1));
    assert!(!holds_bytes(&folder, 0xc3));
}

#[test]
fn counts_every_copy_that_did_not_get_through() {
    let (folder, mut store, link) = linked("failures");
    assert!(keep_copy(&mut store, link, &copy(1, 1_000)));
    assert!(hand_over_copy(&mut store, link, 1));
    assert!(finish_copy(&mut store, link, 1, false));
    // One that could not be made at all.
    let counted = store.attempt(link, |change| -> Result<(), StoreError> {
        change.count_sync_failure()?;
        Ok(())
    });
    assert_eq!(counted, Ok(Ok(())));
    drop(store);

    assert_eq!(open(&folder).sync_failures(), Ok(2));
}

#[test]
fn keeps_a_copy_nobody_submitted() {
    let (_folder, mut store, link) = linked("returned");
    assert!(keep_copy(&mut store, link, &copy(1, 1_000)));
    assert!(hand_over_copy(&mut store, link, 1));

    let returned = store.attempt(link, |change| change.return_copy(send_id(1), 0));

    assert_eq!(returned, Ok(Ok(true)));
    assert_eq!(copies(&store, link), [copy(1, 1_000)]);
    assert_eq!(store.sync_failures(), Ok(0));
}

#[test]
fn never_tries_again_a_copy_handed_over_before_a_stop() {
    let (folder, mut store, link) = linked("copy-interrupted");
    assert!(keep_copy(&mut store, link, &copy(1, 1_000)));
    assert!(keep_copy(&mut store, link, &copy(2, 1_000)));
    assert!(hand_over_copy(&mut store, link, 1));
    drop(store);
    let mut store = open(&folder);

    store.settle_interrupted(link).expect("settled");

    assert_eq!(copies(&store, link), [copy(2, 1_000)]);
    assert!(!finish_copy(&mut store, link, 1, true));
    assert_eq!(store.sync_failures(), Ok(1));
}

#[test]
fn drops_a_copy_at_the_expiry_of_its_send() {
    let (_folder, mut store, link) = linked("copy-expiry");
    assert!(keep_copy(&mut store, link, &copy(1, 1_000)));
    assert!(keep_copy(&mut store, link, &copy(2, 2_000)));

    store.expire_sends(link, at(999)).expect("looked");
    assert_eq!(copies(&store, link).len(), 2);
    store.expire_sends(link, at(1_000)).expect("looked");

    assert_eq!(copies(&store, link), [copy(2, 2_000)]);
    assert_eq!(store.sync_failures(), Ok(1));
}

#[test]
fn shares_the_room_of_500_parts_with_the_copies() {
    let (_folder, mut store, link) = linked("copy-room");
    for number in 0..99 {
        queue(&mut store, link, number, ALEX, &["a", "b", "c", "d", "e"]).expect("accepted");
    }
    queue(&mut store, link, 99, ALEX, &["a", "b", "c", "d"]).expect("accepted");
    assert!(keep_copy(&mut store, link, &copy(200, 1_000)));

    // 499 parts and one copy.
    assert_eq!(
        queue(&mut store, link, 100, ALEX, &["one more"]),
        Err(StoreError::LimitReached(Collection::OutgoingParts))
    );
    assert!(!keep_copy(&mut store, link, &copy(201, 1_000)));
    assert_eq!(copies(&store, link).len(), 1);
}

#[test]
fn retires_the_copies_of_an_earlier_link() {
    let (_folder, mut store, link) = linked("copy-relink");
    assert!(keep_copy(&mut store, link, &copy(1, 1_000)));

    activate(&mut store);
    store.retire_earlier_links().expect("retired");

    assert_eq!(copies(&store, link), []);
}
