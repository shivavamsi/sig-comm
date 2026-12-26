//! Who may read what is sent to a group, and what ends the administrator's approval of them.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use sig_comm_core::audience::Audience;
use sig_comm_core::group::{Group, GroupId, GroupKey, Member, Membership};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::send_permission::{
    GroupChat, SendRefusal, reason_to_stop_group, refusal_to_accept_group,
};
use sig_comm_core::send_state::{AcceptedSend, FailureReason, SendId};
use sig_comm_core::text_message::EventId;
use sig_comm_core::trust::ApprovalId;

const OURS: u16 = 1;

fn account(number: u16) -> AccountId {
    let mut bytes = [0xc0; 16];
    bytes[14..].copy_from_slice(&number.to_be_bytes());
    AccountId::from_bytes(bytes)
}

fn joined(number: u16, at: u32) -> Member {
    Member {
        account: account(number),
        is_administrator: false,
        joined_at: at,
    }
}

fn at_version(version: u32, members: &[u16]) -> Membership {
    Membership {
        version,
        timer_seconds: 0,
        members: members.iter().map(|&number| joined(number, 0)).collect(),
    }
}

fn accounts(numbers: &[u16]) -> Vec<AccountId> {
    numbers.iter().map(|&number| account(number)).collect()
}

fn approved() -> Audience {
    Audience::of(&at_version(4, &[OURS, 2, 3]))
}

fn followed(membership: &Membership) -> Audience {
    let mut audience = approved();
    audience.follow(membership);
    audience
}

#[test]
fn approves_exactly_the_members_shown() {
    let audience = approved();

    assert_eq!(audience.members, accounts(&[OURS, 2, 3]));
    assert_eq!((audience.version, audience.is_paused), (4, false));
}

#[test]
fn departures_alone_narrow_the_audience() {
    let one = followed(&at_version(5, &[OURS, 2]));
    // Several can be removed in one change.
    let both = followed(&at_version(5, &[OURS]));

    assert_eq!(one.members, accounts(&[OURS, 2]));
    assert_eq!((one.version, one.is_paused), (5, false));
    assert_eq!(both.members, accounts(&[OURS]));
    assert!(!both.is_paused);
    assert!(!followed(&at_version(4, &[OURS, 2, 3])).is_paused);
}

#[test]
fn a_join_or_a_rejoin_pauses_and_leaves_the_audience_as_it_was() {
    let mut rejoined = at_version(6, &[OURS, 2]);
    rejoined.members.push(joined(3, 6));

    for changed in [
        at_version(5, &[OURS, 2, 3, 4]),
        at_version(6, &[OURS, 2, 4]),
        rejoined,
    ] {
        let audience = followed(&changed);
        assert!(audience.is_paused, "{changed:?}");
        assert_eq!(audience.members, accounts(&[OURS, 2, 3]), "{changed:?}");
        assert_eq!(audience.version, 4, "{changed:?}");
    }
}

#[test]
fn a_revision_that_departures_do_not_explain_pauses() {
    // The same members, two changes for one departure, and an answer older than the approval.
    for changed in [
        at_version(5, &[OURS, 2, 3]),
        at_version(6, &[OURS, 2]),
        at_version(3, &[OURS, 2, 3]),
    ] {
        assert!(followed(&changed).is_paused, "{changed:?}");
    }
}

#[test]
fn stays_paused_until_approved_anew() {
    let mut audience = followed(&at_version(5, &[OURS, 2, 3, 4]));

    audience.follow(&at_version(6, &[OURS, 2, 3]));
    audience.follow(&at_version(7, &[OURS, 2]));

    assert!(audience.is_paused);
}

#[test]
fn sends_only_to_approved_members_who_are_still_there_and_not_to_ourselves() {
    let audience = approved();
    let now = at_version(5, &[OURS, 3, 4]);

    let recipients: Vec<AccountId> = audience.recipients(&now, account(OURS)).collect();

    assert_eq!(recipients, accounts(&[3]));
}

/// SC-001: however the group changes, nobody is sent to who was not approved.
#[test]
fn no_change_ever_widens_who_is_sent_to() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let mut members: BTreeSet<u16> = (1..=20).collect();
    let mut joined_at = [0_u32; 64];
    let mut version = 1;
    let membership = |members: &BTreeSet<u16>, joined_at: &[u32; 64], version| Membership {
        version,
        timer_seconds: 0,
        members: members
            .iter()
            .map(|&number| joined(number, joined_at[usize::from(number)]))
            .collect(),
    };
    let first = membership(&members, &joined_at, version);
    let mut audience = Audience::of(&first);
    let mut readers: BTreeSet<AccountId> = first.members.iter().map(|one| one.account).collect();

    for _ in 0..1_000 {
        // A step is one to three changes of the group between two looks at it.
        for _ in 0..=next(3) {
            let number = u16::try_from(next(30)).expect("small") + 2;
            version += 1;
            if members.remove(&number) {
                readers.remove(&account(number));
            } else {
                members.insert(number);
                joined_at[usize::from(number)] = version;
            }
        }
        let current = membership(&members, &joined_at, version);
        audience.follow(&current);
        if !audience.is_paused {
            let sent_to: BTreeSet<AccountId> =
                audience.recipients(&current, account(OURS)).collect();
            assert!(sent_to.is_subset(&readers), "at revision {version}");
        }
        if audience.is_paused && next(4) == 0 {
            audience = Audience::of(&current);
            readers = current.members.iter().map(|one| one.account).collect();
        }
    }
}

fn group(timer_seconds: u32, is_paused: bool, has_left: bool) -> Group {
    let mut membership = at_version(4, &[OURS, 2]);
    membership.timer_seconds = timer_seconds;
    Group {
        approval: ApprovalId::from_bytes([1; 16]),
        id: GroupId::from_bytes([7; 32]),
        key: GroupKey::from_bytes([7; 32]),
        name: Name::parse("team").expect("a name"),
        audience: Audience {
            is_paused,
            ..Audience::of(&membership)
        },
        membership,
        has_left,
    }
}

fn time(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn send(approval: u8) -> AcceptedSend {
    let group = group(0, false, false);
    AcceptedSend {
        id: SendId::from_bytes([2; 16]),
        event: EventId::from_bytes([3; 16]),
        link: LinkNumber::saved(1),
        approval: ApprovalId::from_bytes([approval; 16]),
        chat: group.id.chat(),
        queued: time(0),
        expires: time(100),
        total_parts: 1,
    }
}

#[test]
fn refuses_and_stops_group_sends_for_each_thing_that_is_wrong() {
    let cases = [
        (group(0, false, false), false, None, None),
        (
            group(0, false, true),
            false,
            Some(SendRefusal::DeniedChat),
            Some(FailureReason::AccessRemoved),
        ),
        (
            group(0, false, false),
            true,
            Some(SendRefusal::Suspended),
            Some(FailureReason::IdentityChanged),
        ),
        (
            group(60, false, false),
            false,
            Some(SendRefusal::TimerActive),
            Some(FailureReason::TimerActive),
        ),
        (
            group(0, true, false),
            false,
            Some(SendRefusal::Unavailable),
            Some(FailureReason::AudienceChanged),
        ),
    ];
    for (group, is_suspended, refusal, reason) in cases {
        let chat = GroupChat {
            group: &group,
            is_suspended,
        };
        assert_eq!(refusal_to_accept_group(chat), refusal, "{group:?}");
        assert_eq!(
            reason_to_stop_group(&send(1), Some(chat), time(1)),
            reason,
            "{group:?}"
        );
    }
}

#[test]
fn stops_a_group_send_whose_approval_is_gone_or_whose_time_is_up() {
    let group = group(0, false, false);
    let chat = GroupChat {
        group: &group,
        is_suspended: false,
    };

    let stopped = |send, chat, now| reason_to_stop_group(&send, chat, time(now));

    assert_eq!(
        stopped(send(1), None, 1),
        Some(FailureReason::AccessRemoved)
    );
    assert_eq!(
        stopped(send(9), Some(chat), 1),
        Some(FailureReason::AccessRemoved)
    );
    assert_eq!(
        stopped(send(1), Some(chat), 100),
        Some(FailureReason::Expired)
    );
}
