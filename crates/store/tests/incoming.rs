//! Waiting events, discard counts and what is known of each chat, saved with the message that
//! caused them.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink};
use sig_comm_core::admission::DiscardReason;
use sig_comm_core::assignment::{AccountIdentity, AppBinding, Assignment, AssignmentId, Routes};
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::client_request::ScopeId;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_store::{Owner, Purpose, Store, StoreError};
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

fn linked(name: &str) -> (Folder, Store, LinkNumber) {
    let folder = Folder::new(name);
    let mut store = open(&folder);
    let new = NewLink {
        credentials: Credentials {
            account: OURS,
            device: DeviceId::new(2).expect("a device"),
            password: "password".to_owned(),
        },
        phone_identity: AccountId::from_bytes([0xb2; 16]),
        records: Vec::new(),
    };
    let link = store.activate(&new, at(0)).expect("linked");
    (folder, store, link)
}

fn contact(account: AccountId) -> Contact {
    Contact {
        approval: ApprovalId::from_bytes([3; 16]),
        account,
        name: Name::parse(if account == ALEX { "alex" } else { "sam" }).expect("a name"),
        identity: Identity::from_bytes(&[1; 33]).expect("an identity"),
    }
}

fn event(number: u8, sender: AccountId, text: &str) -> IncomingEvent {
    IncomingEvent {
        id: EventId::from_bytes([number; 16]),
        server_id: ServerId::from_bytes([number; 16]),
        sender,
        chat: sender.into(),
        approval: ApprovalId::from_bytes([3; 16]),
        assignment: Some(AssignmentId::from_bytes([3; 16])),
        sent_at: number.is_multiple_of(2).then(|| at(1)),
        received_at: at(u64::from(number)),
        text: TextMessage::new(text.to_owned()).expect("a text"),
    }
}

fn save(store: &mut Store, link: LinkNumber, events: &[IncomingEvent]) {
    for event in events {
        store
            .take_in(link, |change| change.save_event(event))
            .expect("stored")
            .expect("saved");
    }
}

fn counted(store: &Store) -> Vec<(DiscardReason, u64)> {
    store
        .discards()
        .expect("read")
        .into_iter()
        .map(|discard| (discard.reason, discard.count))
        .collect()
}

#[test]
fn gives_back_waiting_events_in_the_order_they_were_saved() {
    let (folder, mut store, link) = linked("order");
    let events = [
        event(9, ALEX, "first"),
        event(2, SAM, "second"),
        event(7, ALEX, &"é".repeat(32_768)),
    ];
    save(&mut store, link, &events);
    drop(store);

    assert_eq!(open(&folder).waiting_events(link), Ok(events.to_vec()));
}

#[test]
fn keeps_500_waiting_events_and_refuses_the_next() {
    let (_folder, mut store, link) = linked("events-full");
    let all: Vec<_> = (0..500_u16)
        .map(|number| {
            let mut event = event(1, ALEX, "x");
            let mut id = [0; 16];
            id[..2].copy_from_slice(&number.to_be_bytes());
            event.server_id = ServerId::from_bytes(id);
            event
        })
        .collect();
    save(&mut store, link, &all);

    let next = event(9, ALEX, "one too many");
    let outcome = store.take_in(link, |change| {
        change.remember(next.server_id, at(9))?;
        change.save_event(&next)
    });

    assert_eq!(
        outcome,
        Err(StoreError::LimitReached(Collection::IncomingMessages))
    );
    assert!(
        !store
            .has_delivery(link, next.server_id, at(10))
            .expect("read")
    );
}

#[test]
fn takes_in_nothing_new_once_the_budget_is_reached() {
    let (_folder, mut store, link) = linked("full");
    fill_to_the_last_page(&mut store);

    // Large enough to need room of its own.
    let large = event(1, ALEX, &"x".repeat(65_536));
    let outcome = store.take_in(link, |change| change.save_event(&large));

    assert_eq!(outcome, Err(StoreError::Full));
    // A count of what was dropped still fits, so that nothing is dropped unrecorded.
    store
        .record_discard(DiscardReason::Unreadable, at(1))
        .expect("counted");
}

#[test]
fn counts_discards_by_reason_with_the_last_time_and_keeps_them_over_a_relink() {
    let (folder, mut store, link) = linked("counts");
    store
        .take_in(link, |change| {
            change.count_discard(DiscardReason::Unsupported, &[], at(1))?;
            change.count_discard(DiscardReason::Unsupported, &[], at(2))
        })
        .expect("stored")
        .expect("counted");
    store
        .record_discard(DiscardReason::RateLimited, at(3))
        .expect("counted");
    drop(store);

    let store = open(&folder);

    assert_eq!(
        counted(&store),
        [
            (DiscardReason::RateLimited, 1),
            (DiscardReason::Unsupported, 2)
        ]
    );
    assert_eq!(store.discards().expect("read")[1].last, at(2));
}

#[test]
fn keeps_each_chats_timer_and_each_senders_times() {
    let (folder, mut store, link) = linked("chats");
    let timer = ChatTimer {
        seconds: 3_600,
        version: 7,
    };
    let accepted = [at(1), at(2)];
    store
        .take_in(link, |change| {
            assert_eq!(change.chat_timer(ALEX)?, None);
            assert_eq!(change.accepted_times(ALEX)?, []);
            change.save_chat_timer(ALEX, timer)?;
            change.save_accepted_times(ALEX, &accepted)
        })
        .expect("stored")
        .expect("saved");
    drop(store);

    let mut store = open(&folder);

    assert_eq!(store.chat_timer(link, ALEX), Ok(Some(timer)));
    assert_eq!(store.chat_timer(link, SAM), Ok(None));
    store
        .take_in(link, |change| {
            assert_eq!(change.accepted_times(ALEX)?, accepted);
            Ok::<_, StoreError>(())
        })
        .expect("stored")
        .expect("read");
}

/// Alex and Sam are contacts with a timer each and events that wait.
fn two_chats(name: &str) -> (Folder, Store, LinkNumber) {
    let (folder, mut store, link) = linked(name);
    for account in [ALEX, SAM] {
        store.approve(link, &contact(account)).expect("approved");
        store
            .take_in(link, |change| {
                change.save_chat_timer(
                    account,
                    ChatTimer {
                        seconds: 0,
                        version: 1,
                    },
                )?;
                change.save_accepted_times(account, &[at(1)])
            })
            .expect("stored")
            .expect("saved");
    }
    let large = "x".repeat(65_536);
    let events: Vec<_> = (0..40)
        .map(|number| event(number, if number < 30 { ALEX } else { SAM }, &large))
        .collect();
    save(&mut store, link, &events);
    (folder, store, link)
}

fn senders(store: &Store, link: LinkNumber) -> Vec<AccountId> {
    store
        .waiting_events(link)
        .expect("read")
        .into_iter()
        .map(|event| event.sender)
        .collect()
}

#[test]
fn discards_what_waits_and_forgets_the_chat_when_trust_is_removed() {
    let (_folder, mut store, link) = two_chats("untrust");

    store
        .remove_contact(link, OURS, ALEX, at(50))
        .expect("removed");

    assert_eq!(senders(&store, link), [SAM; 10]);
    assert_eq!(counted(&store), [(DiscardReason::Withdrawn, 30)]);
    assert_eq!(store.chat_timer(link, ALEX), Ok(None));
    assert!(store.chat_timer(link, SAM).expect("read").is_some());
    store
        .take_in(link, |change| {
            assert_eq!(change.accepted_times(ALEX)?, []);
            // What was handled stays known, so a repeat cannot bring it back.
            assert!(!change.is_duplicate(ServerId::from_bytes([1; 16]), at(51))?);
            Ok::<_, StoreError>(())
        })
        .expect("stored")
        .expect("read");
}

#[test]
fn discards_what_waits_when_a_contact_is_suspended() {
    let (_folder, mut store, link) = two_chats("suspend");
    let seen = Identity::from_bytes(&[2; 33]).expect("an identity");

    store
        .suspend(link, OURS, SAM, seen, at(50))
        .expect("suspended");

    assert_eq!(senders(&store, link), [ALEX; 30]);
    assert_eq!(counted(&store), [(DiscardReason::Withdrawn, 10)]);
}

/// The owner's text waits under the chat it was written to, not under its writer.
fn own_text(number: u8, chat: AccountId) -> IncomingEvent {
    IncomingEvent {
        chat: chat.into(),
        ..event(number, OURS, "mine")
    }
}

/// A text of the owner's to each of alex and sam, and one from sam.
fn owners_and_theirs(name: &str) -> (Folder, Store, LinkNumber, [IncomingEvent; 3]) {
    let (folder, mut store, link) = linked(name);
    for account in [ALEX, SAM] {
        store.approve(link, &contact(account)).expect("approved");
    }
    let events = [own_text(1, ALEX), own_text(2, SAM), event(3, SAM, "theirs")];
    save(&mut store, link, &events);
    (folder, store, link, events)
}

#[test]
fn keeps_the_owners_texts_while_their_chat_is_trusted() {
    let (folder, mut store, link, events) = owners_and_theirs("own-kept");

    store.withdraw_untrusted(link, OURS, at(50)).expect("swept");
    drop(store);

    assert_eq!(open(&folder).waiting_events(link), Ok(events.to_vec()));
}

#[test]
fn discards_the_owners_texts_with_the_chat_they_are_in() {
    let (_folder, mut store, link, [_, to_sam, theirs]) = owners_and_theirs("own-untrust");

    store
        .remove_contact(link, OURS, ALEX, at(50))
        .expect("removed");
    assert_eq!(store.waiting_events(link), Ok(vec![to_sam, theirs]));

    let seen = Identity::from_bytes(&[2; 33]).expect("an identity");
    store
        .suspend(link, OURS, SAM, seen, at(50))
        .expect("suspended");

    assert_eq!(store.waiting_events(link), Ok(Vec::new()));
    assert_eq!(counted(&store), [(DiscardReason::Withdrawn, 3)]);
}

#[test]
fn sweeps_away_the_owners_texts_of_a_chat_that_is_no_longer_trusted() {
    let (_folder, mut store, link, [_, to_sam, theirs]) = owners_and_theirs("own-sweep");
    store
        .write(Purpose::Completion, |transaction| {
            transaction.delete_record(Collection::Contacts, &link.key(ALEX.bytes()))
        })
        .expect("removed without the sweep");

    store.withdraw_untrusted(link, OURS, at(50)).expect("swept");

    assert_eq!(store.waiting_events(link), Ok(vec![to_sam, theirs]));
}

#[test]
fn takes_the_owners_texts_of_the_named_apps_alone_and_clears_them_later() {
    let (_folder, mut store, link, events) = owners_and_theirs("own-disabled");
    let elsewhere = IncomingEvent {
        assignment: Some(AssignmentId::from_bytes([4; 16])),
        ..own_text(4, ALEX)
    };
    save(&mut store, link, std::slice::from_ref(&elsewhere));
    let mut saved = routes(&[(ALEX, 3), (SAM, 4)]);
    saved.assignments[1].app = Name::parse("agent").expect("a name");
    saved.apps = vec![binding("terminal"), binding("agent")];

    let taken = store.retire_own(link, &saved, OURS, |app| app.as_str() == "terminal", at(50));

    assert_eq!(taken, Ok(2));
    assert_eq!(store.routes(link), Ok(saved.clone()));
    let [first, _, theirs] = events;
    let terminal = binding("terminal");
    let owner = Owner {
        scope: &terminal.scope,
        assignments: &[AssignmentId::from_bytes([3; 16])],
        chat: None,
    };
    assert_eq!(store.owed(link, &owner), Ok(vec![theirs.id]));
    // A late acknowledgement is one of what was taken over.
    assert_eq!(store.acknowledge(link, &owner, first.id, at(51)), Ok(true));
    let cleared = store.withdraw_unrouted(link, &saved, at(52));
    assert_eq!(cleared, Ok(0), "counted once already");
    assert_eq!(store.waiting_events(link), Ok(vec![theirs, elsewhere]));
    assert_eq!(counted(&store), [(DiscardReason::Withdrawn, 2)]);
}

#[test]
fn sweeps_away_what_waits_from_anyone_no_longer_trusted() {
    let (_folder, mut store, link) = two_chats("sweep");
    store
        .write(sig_comm_store::Purpose::Completion, |transaction| {
            transaction.delete_record(Collection::Contacts, &link.key(ALEX.bytes()))
        })
        .expect("removed without the sweep");

    store.withdraw_untrusted(link, OURS, at(50)).expect("swept");

    assert_eq!(senders(&store, link), [SAM; 10]);
}

#[test]
fn sweeps_away_what_waits_from_a_contact_whose_suspension_was_saved_without_it() {
    let (_folder, mut store, link) = two_chats("sweep-suspended");
    // As a stop between saving a suspension and discarding what waits would leave it.
    let key = Store::suspension_key(OURS, SAM);
    store
        .write(sig_comm_store::Purpose::Completion, |transaction| {
            transaction.put_record(Collection::Suspensions, &key, &[2; 33])
        })
        .expect("suspended without the sweep");

    store.withdraw_untrusted(link, OURS, at(50)).expect("swept");

    assert_eq!(senders(&store, link), [ALEX; 30]);
}

#[test]
fn keeps_nothing_of_a_step_that_panics_and_stays_usable() {
    let (_folder, mut store, link) = linked("panics");

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        store.take_in(link, |change| -> Result<(), StoreError> {
            change.save_event(&event(1, ALEX, "half done"))?;
            panic!("a defect put there by a test");
        })
    }));

    assert!(outcome.is_err());
    assert_eq!(store.waiting_events(link), Ok(Vec::new()));
    save(&mut store, link, &[event(2, ALEX, "afterwards")]);
    assert_eq!(store.waiting_events(link).map(|events| events.len()), Ok(1));
}

fn binding(name: &str) -> AppBinding {
    AppBinding {
        name: Name::parse(name).expect("a name"),
        user_id: 502,
        identity: AccountIdentity::from_bytes([1; 16]),
        scope: ScopeId::parse(&format!("scope-{name}")).expect("a scope"),
    }
}

fn routes(assigned: &[(AccountId, u8)]) -> Routes {
    Routes {
        apps: Vec::new(),
        assignments: assigned
            .iter()
            .map(|&(chat, id)| Assignment {
                chat: chat.into(),
                app: Name::parse("terminal").expect("a name"),
                id: AssignmentId::from_bytes([id; 16]),
                since: None,
            })
            .collect(),
    }
}

fn assigned(store: &Store, link: LinkNumber) -> Vec<(AccountId, Option<u8>, u64)> {
    store
        .waiting_sizes(link)
        .expect("read")
        .into_iter()
        .map(|text| {
            let id = text.assignment.map(|id| id.bytes()[0]);
            (text.chat.contact(), id, text.bytes)
        })
        .collect()
}

#[test]
fn tells_the_chat_assignment_and_size_of_each_waiting_text() {
    let (_folder, mut store, link) = linked("sizes");
    let untied = IncomingEvent {
        assignment: None,
        ..event(2, SAM, "four")
    };
    save(&mut store, link, &[event(1, ALEX, "three!!"), untied]);

    let mut sizes = assigned(&store, link);
    sizes.sort_by_key(|&(_, _, bytes)| bytes);

    assert_eq!(sizes, [(SAM, None, 4), (ALEX, Some(3), 7)]);
}

#[test]
fn discards_the_texts_of_an_assignment_that_has_ended() {
    let (_folder, mut store, link) = linked("unrouted");
    let untied = IncomingEvent {
        assignment: None,
        ..event(2, SAM, "from before any app")
    };
    save(
        &mut store,
        link,
        &[event(1, ALEX, "for the old app"), untied],
    );

    store
        .withdraw_unrouted(link, &routes(&[(ALEX, 4)]), at(9))
        .expect("withdrawn");

    let left = store.waiting_events(link).expect("read");
    assert_eq!(left.len(), 1, "one with no assignment waits for one");
    assert_eq!(left[0].sender, SAM);
    assert_eq!(counted(&store), [(DiscardReason::Withdrawn, 1)]);
}

#[test]
fn ties_a_text_from_before_any_app_to_its_chats_first_assignment() {
    let (_folder, mut store, link) = linked("tied");
    let untied = |number, sender| IncomingEvent {
        assignment: None,
        ..event(number, sender, "from before any app")
    };
    save(&mut store, link, &[untied(1, ALEX), untied(2, SAM)]);

    store.tie_events(link, &routes(&[(ALEX, 4)])).expect("tied");
    store.tie_events(link, &routes(&[(ALEX, 5)])).expect("tied");

    let mut sizes = assigned(&store, link);
    sizes.sort_by_key(|&(chat, _, _)| *chat.bytes());
    assert_eq!(sizes, [(ALEX, Some(4), 19), (SAM, None, 19)]);
    let events = store.waiting_events(link).expect("read");
    assert_eq!(
        events[0].assignment,
        Some(AssignmentId::from_bytes([4; 16]))
    );
    assert_eq!(events[0].text.as_str(), "from before any app");
}

/// Data written before apps existed has no assignment to read.
#[test]
fn reads_an_event_saved_before_there_were_assignments() {
    let (_folder, mut store, link) = linked("legacy");
    let mut record = vec![1];
    record.extend([9; 16]);
    record.extend([8; 16]);
    record.extend(ALEX.bytes());
    record.extend([3; 16]);
    record.push(0);
    record.extend(0_u64.to_be_bytes());
    record.extend(5_000_u64.to_be_bytes());
    record.extend(b"old text");
    let entry = [1_u64.to_be_bytes().as_slice(), ALEX.bytes()].concat();
    store
        .write(Purpose::NewWork, |transaction| {
            let key = link.key(&1_u64.to_be_bytes());
            transaction.put_record(Collection::IncomingMessages, &key, &record)?;
            transaction.put_record(Collection::IncomingIndex, &link.key(&[8; 16]), &entry)
        })
        .expect("written");

    let events = store.waiting_events(link).expect("read");
    assert_eq!(events[0].assignment, None);
    assert_eq!(events[0].text.as_str(), "old text");
    store.tie_events(link, &routes(&[(ALEX, 4)])).expect("tied");
    assert_eq!(assigned(&store, link), [(ALEX, Some(4), 8)]);
}

#[test]
fn brings_nothing_back_when_a_contact_is_verified_after_a_suspension_saved_alone() {
    let (_folder, mut store, link) = two_chats("verify-suspended");
    let key = Store::suspension_key(OURS, SAM);
    store
        .write(sig_comm_store::Purpose::Completion, |transaction| {
            transaction.put_record(Collection::Suspensions, &key, &[2; 33])
        })
        .expect("suspended without what follows from it");

    store
        .verify(link, OURS, &contact(SAM), at(50))
        .expect("verified");

    assert_eq!(senders(&store, link), [ALEX; 30]);
}

fn counted_for(store: &Store, app: &str) -> Vec<(DiscardReason, u64)> {
    let app = Name::parse(app).expect("a name");
    store
        .app_discards(&app)
        .expect("read")
        .into_iter()
        .map(|discard| (discard.reason, discard.count))
        .collect()
}

#[test]
fn counts_a_discard_for_its_app_as_well_as_in_all_until_the_app_is_gone() {
    let (_folder, mut store, link) = linked("per-app");
    let agent = Name::parse("agent").expect("a name");
    let terminal = Name::parse("terminal").expect("a name");
    store
        .take_in(link, |change| {
            change.count_discard(DiscardReason::Unsupported, &[&agent], at(1))?;
            change.count_repair_failure(&[&agent], at(1))?;
            change.count_discard(DiscardReason::Unsupported, &[], at(2))
        })
        .expect("stored")
        .expect("counted");

    assert_eq!(counted(&store), [(DiscardReason::Unsupported, 2)]);
    assert_eq!(
        counted_for(&store, "agent"),
        [(DiscardReason::Unsupported, 1)]
    );
    assert_eq!(counted_for(&store, "terminal"), []);
    assert_eq!(store.repair_failures(Some(&agent)), Ok(1));
    assert_eq!(store.repair_failures(Some(&terminal)), Ok(0));
    assert_eq!(store.repair_failures(None), Ok(1));

    store.forget_counts_outside(&[terminal]).expect("forgotten");

    assert_eq!(counted_for(&store, "agent"), []);
    assert_eq!(store.repair_failures(Some(&agent)), Ok(0));
    assert_eq!(counted(&store), [(DiscardReason::Unsupported, 2)]);
    assert_eq!(store.repair_failures(None), Ok(1));
}

#[test]
fn counts_a_shared_discard_and_repair_once_for_each_app_and_once_in_total() {
    let (_folder, mut store, link) = linked("shared-counts");
    let agent = Name::parse("agent").expect("a name");
    let terminal = Name::parse("terminal").expect("a name");
    store
        .take_in(link, |change| {
            change.count_discard(DiscardReason::Unsupported, &[&agent, &terminal], at(1))?;
            change.count_repair_failure(&[&agent, &terminal], at(1))
        })
        .expect("stored")
        .expect("counted");
    assert_eq!(counted(&store), [(DiscardReason::Unsupported, 1)]);
    for app in [&agent, &terminal] {
        assert_eq!(
            counted_for(&store, app.as_str()),
            [(DiscardReason::Unsupported, 1)]
        );
        assert_eq!(store.repair_failures(Some(app)), Ok(1));
    }
    assert_eq!(store.repair_failures(None), Ok(1));
}

#[test]
fn counts_a_withdrawal_for_the_app_that_still_has_the_chat() {
    let (_folder, mut store, link) = two_chats("withdrawn-per-app");
    store
        .save_routes(link, &routes(&[(ALEX, 3)]))
        .expect("saved");

    store.withdraw(link, ALEX, at(50)).expect("withdrawn");

    let assigned_to = routes(&[(ALEX, 3)]).assignments[0].app.clone();
    assert_eq!(
        counted_for(&store, assigned_to.as_str()),
        [(DiscardReason::Withdrawn, 30)]
    );
}

#[test]
fn tells_when_a_waiting_text_arrived() {
    let (_folder, mut store, link) = linked("arrived");
    save(
        &mut store,
        link,
        &[event(7, ALEX, "first"), event(9, SAM, "second")],
    );
    let waiting = store.waiting_sizes(link).expect("read");

    let first = waiting
        .iter()
        .map(|text| text.sequence)
        .min()
        .expect("some");

    assert_eq!(store.received_at(link, first), Ok(Some(at(7))));
    assert_eq!(store.received_at(link, first + 100), Ok(None));
}
