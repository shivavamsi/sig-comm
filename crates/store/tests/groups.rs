//! Approved and waiting groups, what is kept of their members, and the keys they write with.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sig_comm_core::account::{Credentials, DeviceId, NewLink};
use sig_comm_core::assignment::AssignmentId;
use sig_comm_core::audience::Audience;
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::formatting::Part;
use sig_comm_core::group::{Group, GroupId, GroupKey, Member, Membership};
use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES, MAXIMUM_GROUPS};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::{PeerDevice, ProtocolRecords, RecordKey};
use sig_comm_core::send_state::{FailureReason, PartState, SendId, SendOutcome};
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_store::{NewSend, PartOutcome, Purpose, Store, StoreError};
use support::Folder;

const OURS: AccountId = AccountId::from_bytes([0xa1; 16]);
const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const SAM: AccountId = AccountId::from_bytes([0x5a; 16]);
const ROUTE: AssignmentId = AssignmentId::from_bytes([3; 16]);
const SEND: SendId = SendId::from_bytes([6; 16]);

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_798_000_000 + seconds)
}

fn new_link() -> NewLink {
    NewLink {
        credentials: Credentials {
            account: OURS,
            device: DeviceId::new(2).expect("a device"),
            password: "password".to_owned(),
        },
        phone_identity: AccountId::from_bytes([0xb2; 16]),
        records: Vec::new(),
    }
}

fn linked(name: &str) -> (Folder, Store, LinkNumber) {
    let folder = Folder::new(name);
    let mut store = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    let link = store.activate(&new_link(), at(0)).expect("linked");
    (folder, store, link)
}

fn member(account: AccountId, is_administrator: bool) -> Member {
    Member {
        account,
        is_administrator,
        joined_at: 2,
    }
}

fn group(number: u8, name: &str, members: &[AccountId]) -> Group {
    let mut group = Group {
        approval: ApprovalId::from_bytes([number; 16]),
        id: GroupId::from_bytes([number; 32]),
        key: GroupKey::from_bytes([number; 32]),
        name: Name::parse(name).expect("a name"),
        membership: Membership {
            version: 4,
            timer_seconds: 0,
            members: members
                .iter()
                .map(|&account| member(account, account == OURS))
                .collect(),
        },
        audience: Audience::default(),
        has_left: false,
    };
    group.audience = Audience::of(&group.membership);
    group
}

/// A send of one part for each text to the group, for `members`.
fn send_to(store: &mut Store, link: LinkNumber, to: &Group, texts: usize, members: &[AccountId]) {
    let texts: Vec<Part> = (0..texts)
        .map(|_| Part::plain(TextMessage::new("to the group".to_owned()).expect("a text")))
        .collect();
    let send = NewSend {
        id: SEND,
        event: EventId::from_bytes([7; 16]),
        approval: to.approval,
        chat: to.id.chat(),
        expires: at(1_000),
        parts: &texts,
        members,
    };
    store.queue_send(link, &send, at(2)).expect("queued");
}

/// Hands one member their turn and records what Signal answered.
fn answered(
    store: &mut Store,
    link: LinkNumber,
    part: u16,
    member: AccountId,
    outcome: PartOutcome,
) {
    store
        .attempt(link, |change| -> Result<(), StoreError> {
            assert!(change.hand_over_member(SEND, part, member, false)?);
            assert!(change.settle(SEND, part, outcome)?);
            Ok(())
        })
        .expect("stored")
        .expect("saved");
}

fn result(store: &Store) -> Option<(SendOutcome, Option<FailureReason>, u16, u16, u16)> {
    let (_, result) = store.send_result(SEND).expect("read")?;
    let members = result.members.expect("counts of a group send");
    Some((
        result.outcome,
        result.reason,
        result.confirmed_parts,
        members.accepted,
        members.total,
    ))
}

fn said(number: u8, sender: AccountId, chat: ChatId) -> IncomingEvent {
    IncomingEvent {
        id: EventId::from_bytes([number; 16]),
        server_id: ServerId::from_bytes([number; 16]),
        sender,
        chat,
        approval: ApprovalId::from_bytes([9; 16]),
        assignment: Some(ROUTE),
        sent_at: Some(at(1)),
        received_at: at(2),
        text: TextMessage::new(format!("message {number}")).expect("a text"),
    }
}

fn save(store: &mut Store, link: LinkNumber, event: &IncomingEvent) {
    store
        .take_in(link, |change| change.save_event(event))
        .expect("stored")
        .expect("saved");
}

/// As the daemon notes a group: in the change that takes the message.
fn note(store: &mut Store, link: LinkNumber, group: &Group, seen: SystemTime) {
    store
        .take_in(link, |change| {
            change.note_pending_group(group.id, group.key, seen)
        })
        .expect("written")
        .expect("noted");
}

fn waiting_chats(store: &Store, link: LinkNumber) -> Vec<(ChatId, AccountId)> {
    let waiting = store.waiting_events(link).expect("read");
    waiting
        .into_iter()
        .map(|event| (event.chat, event.sender))
        .collect()
}

#[test]
fn keeps_an_approved_group_and_takes_it_off_the_waiting_list() {
    let (_folder, mut store, link) = linked("approved");
    let family = group(1, "family", &[OURS, ALEX]);
    note(&mut store, link, &family, at(1));
    note(&mut store, link, &family, at(5));
    let waiting = store.pending_groups(link).expect("read");
    assert_eq!(waiting.len(), 1);
    assert_eq!((waiting[0].count, waiting[0].last_seen), (2, at(5)));
    assert_eq!(waiting[0].key, family.key);

    store.approve_group(link, &family).expect("approved");

    assert_eq!(store.pending_groups(link), Ok(Vec::new()));
    assert_eq!(store.groups(link), Ok(vec![family.clone()]));
    assert_eq!(store.group(link, family.id), Ok(Some(family)));
    assert_eq!(store.group(link, GroupId::from_bytes([2; 32])), Ok(None));
}

#[test]
fn keeps_waiting_senders_and_groups_apart_and_within_one_limit() {
    let (_folder, mut store, link) = linked("shared-limit");
    let family = group(1, "family", &[OURS]);
    note(&mut store, link, &family, at(0));
    for number in 0..100_u16 {
        let mut bytes = [0; 16];
        bytes[..2].copy_from_slice(&number.to_be_bytes());
        store
            .note_pending(link, AccountId::from_bytes(bytes), None, at(1))
            .expect("noted");
    }

    // The group was heard from longest ago, so it is the one that had to go.
    assert_eq!(store.pending_senders(link).map(|all| all.len()), Ok(100));
    assert_eq!(store.pending_groups(link), Ok(Vec::new()));

    note(&mut store, link, &family, at(2));
    assert_eq!(store.pending_senders(link).map(|all| all.len()), Ok(99));
    assert_eq!(store.pending_groups(link).map(|all| all.len()), Ok(1));
}

#[test]
fn discards_what_waits_from_those_who_are_gone_from_a_group() {
    let (_folder, mut store, link) = linked("gone");
    let mut family = group(1, "family", &[OURS, ALEX, SAM]);
    store.approve_group(link, &family).expect("approved");
    let chat = family.id.chat();
    save(&mut store, link, &said(1, ALEX, chat));
    save(&mut store, link, &said(2, SAM, chat));
    save(&mut store, link, &said(3, SAM, SAM.into()));

    family.membership.version = 5;
    family
        .membership
        .members
        .retain(|member| member.account != SAM);
    assert_eq!(store.save_group(link, OURS, &family, at(3)), Ok(1));

    assert_eq!(
        waiting_chats(&store, link),
        [(chat, ALEX), (SAM.into(), SAM)]
    );

    family.has_left = true;
    assert_eq!(store.save_group(link, OURS, &family, at(4)), Ok(1));
    assert_eq!(waiting_chats(&store, link), [(SAM.into(), SAM)]);
    assert_eq!(store.group(link, family.id), Ok(Some(family)));
}

#[test]
fn takes_back_a_group_with_all_that_waits_from_it() {
    let (_folder, mut store, link) = linked("removed");
    let family = group(1, "family", &[OURS, ALEX]);
    store.approve_group(link, &family).expect("approved");
    save(&mut store, link, &said(1, ALEX, family.id.chat()));
    save(&mut store, link, &said(2, ALEX, ALEX.into()));

    let withdrawn = store.remove_group(link, family.id, at(3)).expect("removed");

    assert_eq!(withdrawn.discarded_messages, 1);
    assert_eq!(store.groups(link), Ok(Vec::new()));
    assert_eq!(waiting_chats(&store, link), [(ALEX.into(), ALEX)]);
}

#[test]
fn withdraws_at_startup_only_what_may_no_longer_be_heard() {
    let (_folder, mut store, link) = linked("startup");
    let family = group(1, "family", &[OURS, ALEX, SAM]);
    store.approve_group(link, &family).expect("approved");
    let chat = family.id.chat();
    store
        .remove_contact(link, OURS, SAM, at(1))
        .expect("revoked");
    // Neither is a contact: ALEX may speak in the group, and only there. What waits from SAM is
    // what a stop between the revocation and the withdrawal would leave.
    save(&mut store, link, &said(1, ALEX, chat));
    save(&mut store, link, &said(2, SAM, chat));
    save(&mut store, link, &said(3, ALEX, ALEX.into()));

    store.withdraw_untrusted(link, OURS, at(4)).expect("swept");

    assert_eq!(waiting_chats(&store, link), [(chat, ALEX)]);
}

#[test]
fn keeps_revocations_and_member_identities_across_links() {
    let (_folder, mut store, link) = linked("identities");
    let identity = Identity::from_bytes(&[5; 33]).expect("an identity");
    store
        .take_in(link, |change| {
            change.save_member_identity(OURS, ALEX, identity)
        })
        .expect("stored")
        .expect("saved");
    store
        .remove_contact(link, OURS, SAM, at(1))
        .expect("revoked");
    let family = group(1, "family", &[OURS, ALEX]);
    store.approve_group(link, &family).expect("approved");
    let family_too = group(2, "family-too", &[OURS, ALEX]);
    store.approve_group(link, &family_too).expect("approved");
    store
        .suspend(link, OURS, ALEX, identity, at(2))
        .expect("suspended");
    send_to(&mut store, link, &family, 1, &[ALEX]);

    let next = store.activate(&new_link(), at(10)).expect("linked again");

    // The groups, their audiences and every member's turn are gone with the link.
    assert_eq!(store.groups(next), Ok(Vec::new()));
    assert_eq!(store.unfinished_parts(next), Ok(Vec::new()));
    // What was held against a member is not.
    assert_eq!(store.is_suspended(OURS, ALEX), Ok(true));
    assert_eq!(store.member_identity(OURS, ALEX), Ok(Some(identity)));
    assert_eq!(store.is_revoked(OURS, SAM), Ok(true));
    assert_eq!(store.is_revoked(OURS, ALEX), Ok(false));
    assert_eq!(store.is_revoked(ALEX, SAM), Ok(false));
}

#[test]
fn holds_a_removed_contact_to_the_identity_they_had() {
    let (_folder, mut store, link) = linked("removed");
    let identity = Identity::from_bytes(&[5; 33]).expect("an identity");
    let alex = Contact {
        approval: ApprovalId::from_bytes([1; 16]),
        account: ALEX,
        name: Name::parse("alex").expect("a name"),
        identity,
    };
    store.approve(link, &alex).expect("approved");

    store
        .remove_contact(link, OURS, ALEX, at(1))
        .expect("removed");

    assert_eq!(store.member_identity(OURS, ALEX), Ok(Some(identity)));
}

#[test]
fn verifies_a_member_who_is_no_contact() {
    let (_folder, mut store, link) = linked("verify");
    let old = Identity::from_bytes(&[5; 33]).expect("an identity");
    let new = Identity::from_bytes(&[6; 33]).expect("an identity");
    store.suspend(link, OURS, ALEX, new, at(1)).expect("saved");
    assert_eq!(store.suspended_accounts(OURS), Ok(vec![ALEX]));

    store
        .verify_member(link, OURS, ALEX, new, at(2))
        .expect("verified");

    assert_eq!(store.suspended_accounts(OURS), Ok(Vec::new()));
    assert_eq!(store.member_identity(OURS, ALEX), Ok(Some(new)));
    assert_ne!(store.member_identity(OURS, ALEX), Ok(Some(old)));
}

#[test]
fn keeps_so_many_sender_keys_of_one_device() {
    let (_folder, mut store, link) = linked("sender-keys");
    let phone = PeerDevice {
        account: ALEX,
        device: DeviceId::new(1).expect("a device"),
    };
    let laptop = PeerDevice {
        account: ALEX,
        device: DeviceId::new(2).expect("a device"),
    };
    let key = |peer, number| RecordKey::SenderKey(peer, [number; 16]);
    let held = |store: &mut Store, which: RecordKey| {
        store
            .attempt(link, |change| change.record(which))
            .expect("read")
            .expect("loaded")
    };
    let keep = |store: &mut Store, which: RecordKey| {
        store
            .attempt(link, |change| change.save(which, b"key"))
            .expect("stored")
            .expect("saved");
    };
    let most = u8::try_from(MAXIMUM_GROUPS).expect("a small limit");
    for number in 0..most {
        keep(&mut store, key(phone, number));
    }
    keep(&mut store, key(laptop, 0));
    // Saving one again takes no new place.
    keep(&mut store, key(phone, 0));
    assert!(held(&mut store, key(phone, 1)).is_some());

    keep(&mut store, key(phone, most));

    assert!(held(&mut store, key(phone, 1)).is_none());
    assert!(held(&mut store, key(phone, most)).is_some());
    assert!(held(&mut store, key(laptop, 0)).is_some());

    store
        .remove_contact(link, OURS, ALEX, at(1))
        .expect("removed");
    assert!(held(&mut store, key(phone, most)).is_none());
    assert!(held(&mut store, key(laptop, 0)).is_none());
}

#[test]
fn answers_damaged_group_data_with_an_error() {
    let (_folder, mut store, link) = linked("damaged");
    let family = group(1, "family", &[OURS]);
    store.approve_group(link, &family).expect("approved");
    let key = link.key(family.id.bytes());
    store
        .write(Purpose::Completion, |transaction| {
            transaction.put_record(Collection::Groups, &key, &[9])
        })
        .expect("saved");

    assert_eq!(store.groups(link), Err(StoreError::Unavailable));
}

#[test]
fn counts_a_group_send_by_member_and_reports_a_part_of_them_as_such() {
    let (folder, mut store, link) = linked("group-counts");
    let family = group(1, "family", &[OURS, ALEX, SAM]);
    store.approve_group(link, &family).expect("approved");
    send_to(&mut store, link, &family, 2, &[ALEX, SAM]);

    answered(&mut store, link, 0, ALEX, PartOutcome::Accepted);
    drop(store);
    let mut store = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens again");
    let refused = PartOutcome::Refused(FailureReason::AccountNotFound);
    answered(&mut store, link, 0, SAM, refused);

    let failed = SendOutcome::Failed;
    let partly = Some(FailureReason::PartlyAccepted);
    assert_eq!(result(&store), Some((failed, partly, 0, 0, 2)));
    assert_eq!(store.unfinished_parts(link), Ok(Vec::new()));
}

#[test]
fn reports_an_answer_lost_for_the_last_member_of_the_last_part() {
    const BLAIR: AccountId = AccountId::from_bytes([0xb1; 16]);
    let (_folder, mut store, link) = linked("group-lost");
    let members = [ALEX, SAM, BLAIR];
    let family = group(1, "family", &[OURS, ALEX, SAM, BLAIR]);
    store.approve_group(link, &family).expect("approved");
    send_to(&mut store, link, &family, 2, &members);

    for member in members {
        answered(&mut store, link, 0, member, PartOutcome::Accepted);
    }
    answered(&mut store, link, 1, ALEX, PartOutcome::Accepted);
    answered(&mut store, link, 1, SAM, PartOutcome::Accepted);
    answered(&mut store, link, 1, BLAIR, PartOutcome::InDoubt);

    let unknown = SendOutcome::Unknown;
    let uncertain = Some(FailureReason::Uncertain);
    assert_eq!(result(&store), Some((unknown, uncertain, 1, 2, 3)));
}

#[test]
fn leaves_out_a_member_who_may_not_be_sent_to_any_more() {
    let (_folder, mut store, link) = linked("group-skip");
    let family = group(1, "family", &[OURS, ALEX, SAM]);
    store.approve_group(link, &family).expect("approved");
    send_to(&mut store, link, &family, 1, &[ALEX, SAM]);

    store
        .attempt(link, |change| {
            change.skip_members(SEND, 0, |account| account != SAM)
        })
        .expect("saved")
        .expect("skipped");
    let waiting = store.unfinished_parts(link).expect("read");
    assert_eq!(waiting[0].state, PartState::Waiting);
    answered(&mut store, link, 0, ALEX, PartOutcome::Accepted);

    assert_eq!(result(&store), Some((SendOutcome::Sent, None, 1, 1, 1)));
}

#[test]
fn ends_waiting_group_sends_when_their_audience_may_not_read_on() {
    let paused = Some(FailureReason::AudienceChanged);
    let suspended = Some(FailureReason::IdentityChanged);
    let timer = Some(FailureReason::TimerActive);
    let gone = Some(FailureReason::AccessRemoved);
    for (case, reason) in [
        ("revoked", paused),
        ("suspended", suspended),
        ("joined", paused),
        ("timer", timer),
        ("left", gone),
    ] {
        let (_folder, mut store, link) = linked(case);
        let mut family = group(1, "family", &[OURS, ALEX, SAM]);
        store.approve_group(link, &family).expect("approved");
        send_to(&mut store, link, &family, 1, &[ALEX, SAM]);

        match case {
            "revoked" => {
                store
                    .remove_contact(link, OURS, SAM, at(3))
                    .expect("removed");
                let kept = store.group(link, family.id).expect("read").expect("kept");
                assert!(kept.audience.is_paused, "until it is seen again");
            }
            "suspended" => {
                let seen = Identity::from_bytes(&[6; 33]).expect("an identity");
                store.suspend(link, OURS, SAM, seen, at(3)).expect("saved");
            }
            _ => {
                family.audience.is_paused = case == "joined";
                family.membership.timer_seconds = if case == "timer" { 60 } else { 0 };
                family.has_left = case == "left";
                store.save_group(link, OURS, &family, at(3)).expect("saved");
            }
        }

        assert_eq!(
            result(&store),
            Some((SendOutcome::Failed, reason, 0, 0, 2)),
            "{case}"
        );
    }
}

#[test]
fn keeps_a_waiting_group_send_over_a_restart() {
    let (_folder, mut store, link) = linked("group-restart");
    let family = group(1, "family", &[OURS, ALEX]);
    store.approve_group(link, &family).expect("approved");
    send_to(&mut store, link, &family, 1, &[ALEX]);

    store.withdraw_untrusted(link, OURS, at(4)).expect("swept");

    assert_eq!(result(&store), None);
    assert_eq!(store.unfinished_parts(link).expect("read").len(), 1);
}
