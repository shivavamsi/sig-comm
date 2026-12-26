//! Who may be heard through a group, and when Signal's word about one can be relied on.

use std::time::{Duration, SystemTime};

use sig_comm_core::audience::Audience;
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::group::{
    Confirmation, Group, GroupId, GroupKey, GroupRefusal, Hearing, Member, Membership, hearing,
    may_rely_on, may_trust_group, member_standing,
};
use sig_comm_core::link::{AccountId, Moment};
use sig_comm_core::name::Name;
use sig_comm_core::trust::{ApprovalId, Contact, Identity, Standing};

fn account(number: u16) -> AccountId {
    let mut bytes = [0xc0; 16];
    bytes[14..].copy_from_slice(&number.to_be_bytes());
    AccountId::from_bytes(bytes)
}

fn group_id(number: u8) -> GroupId {
    GroupId::from_bytes([number; 32])
}

fn name(text: &str) -> Name {
    Name::parse(text).expect("a name")
}

fn identity(byte: u8) -> Identity {
    Identity::from_bytes(&[byte; 33]).expect("33 bytes")
}

fn at(seconds: u64) -> Moment {
    Moment {
        now: SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 + seconds),
        awake: Duration::from_secs(seconds),
    }
}

const OURS: u16 = 1;
const ALEX: u16 = 2;
const STRANGER: u16 = 3;

fn member(number: u16) -> Member {
    Member {
        account: account(number),
        is_administrator: false,
        joined_at: 0,
    }
}

fn membership(members: impl IntoIterator<Item = u16>) -> Membership {
    Membership {
        version: 4,
        timer_seconds: 0,
        members: members.into_iter().map(member).collect(),
    }
}

fn group(number: u8, alias: &str) -> Group {
    Group {
        approval: ApprovalId::from_bytes([number; 16]),
        id: group_id(number),
        key: GroupKey::from_bytes([number; 32]),
        name: name(alias),
        membership: membership([OURS, ALEX]),
        audience: Audience::of(&membership([OURS, ALEX])),
        has_left: false,
    }
}

fn confirmed_at(moment: Moment) -> Confirmation {
    let mut confirmation = Confirmation::default();
    confirmation.asking(moment);
    confirmation.answered(true);
    confirmation
}

#[test]
fn a_group_id_has_one_written_form() {
    let id = group_id(0xab);
    let written = "ab".repeat(32);

    assert_eq!(id.to_string(), written);
    assert_eq!(GroupId::as_written(&written), Some(id));
    for refused in [
        "AB".repeat(32),
        "ab".repeat(31),
        "ab".repeat(33),
        format!("{}g", "a".repeat(63)),
    ] {
        assert_eq!(GroupId::as_written(&refused), None, "{refused}");
    }
    assert_eq!(id.chat(), ChatId::from_bytes([0xab; 16]));
}

#[test]
fn relies_on_a_confirmation_for_60_seconds_and_no_longer() {
    let group = group(7, "team");
    let confirmation = confirmed_at(at(0));
    let heard = |moment| {
        hearing(
            &group,
            &confirmation,
            account(ALEX),
            account(OURS),
            4,
            moment,
        )
    };

    assert_eq!(heard(at(60)), Hearing::Member);
    assert_eq!(heard(at(61)), Hearing::Unconfirmed);
    // Sleep shows only on the calendar.
    let slept = Moment {
        now: at(3_600).now,
        awake: at(1).awake,
    };
    assert_eq!(heard(slept), Hearing::Unconfirmed);
    let never = Confirmation::default();
    assert_eq!(
        hearing(&group, &never, account(ALEX), account(OURS), 4, at(0)),
        Hearing::Unconfirmed
    );
}

#[test]
fn a_newer_revision_than_the_one_confirmed_has_to_be_confirmed_first() {
    let group = group(7, "team");
    let confirmation = confirmed_at(at(0));
    let heard = |revision| {
        hearing(
            &group,
            &confirmation,
            account(ALEX),
            account(OURS),
            revision,
            at(1),
        )
    };

    assert_eq!(heard(3), Hearing::Member);
    assert_eq!(heard(4), Hearing::Member);
    assert_eq!(heard(5), Hearing::Unconfirmed);
}

#[test]
fn hears_only_members_and_only_while_the_account_is_one() {
    let mut group = group(7, "team");
    let confirmation = confirmed_at(at(0));
    let heard = |group: &Group, sender| {
        hearing(
            group,
            &confirmation,
            account(sender),
            account(OURS),
            0,
            at(1),
        )
    };

    assert_eq!(heard(&group, ALEX), Hearing::Member);
    assert_eq!(heard(&group, STRANGER), Hearing::Outsider);
    group.membership = membership([ALEX]);
    assert_eq!(heard(&group, ALEX), Hearing::Outsider);
    group.membership = membership([OURS, ALEX]);
    group.has_left = true;
    assert_eq!(heard(&group, ALEX), Hearing::Outsider);
}

#[test]
fn asks_again_only_after_the_pause_and_never_twice_at_once() {
    let pause = Duration::from_secs(10);
    let mut confirmation = Confirmation::default();
    assert!(confirmation.may_ask(at(0), pause));

    confirmation.asking(at(0));
    assert!(confirmation.is_asking());
    assert!(!confirmation.may_ask(at(100), pause));

    confirmation.answered(false);
    assert!(!confirmation.may_ask(at(9), pause));
    assert!(confirmation.may_ask(at(10), pause));
    // An answer that did not come confirms nothing.
    assert!(!confirmation.holds(at(1)));
}

#[test]
fn a_question_that_fails_ends_reliance_on_the_earlier_answer() {
    let mut confirmation = confirmed_at(at(0));
    confirmation.asking(at(1));
    assert!(confirmation.holds(at(1)));

    confirmation.answered(false);

    assert!(!confirmation.holds(at(2)));
    assert!(!confirmation.may_ask(at(10), Duration::from_secs(10)));
}

#[test]
fn a_question_that_was_dropped_can_be_asked_again_and_confirms_nothing() {
    let mut confirmation = confirmed_at(at(0));
    confirmation.forget();

    assert!(!confirmation.holds(at(1)));
    assert!(confirmation.may_ask(at(1), Duration::from_secs(10)));
}

#[test]
fn approves_a_waiting_group_under_a_free_name() {
    let alex = Contact {
        approval: ApprovalId::from_bytes([1; 16]),
        account: account(ALEX),
        name: name("alex"),
        identity: identity(1),
    };
    let contacts = [alex];
    let groups = [group(7, "team")];
    let trust = |number, is_pending, alias: &str| {
        may_trust_group(
            &contacts,
            &groups,
            group_id(number),
            is_pending,
            &name(alias),
        )
    };

    assert_eq!(trust(8, true, "family"), Ok(()));
    assert_eq!(trust(8, false, "family"), Err(GroupRefusal::NotPending));
    assert_eq!(trust(8, true, "alex"), Err(GroupRefusal::NameInUse));
    assert_eq!(trust(8, true, "team"), Err(GroupRefusal::NameInUse));
    // The account left and was let in again: the same group keeps its name.
    assert_eq!(trust(7, true, "team"), Ok(()));
}

#[test]
fn keeps_at_most_20_groups() {
    let mut groups: Vec<_> = (1..=19)
        .map(|number| group(number, &format!("g{number}")))
        .collect();
    let trust = |groups: &[Group], number| {
        may_trust_group(&[], groups, group_id(number), true, &name("new"))
    };

    assert_eq!(trust(&groups, 100), Ok(()));
    groups.push(group(20, "g20"));
    assert_eq!(trust(&groups, 100), Err(GroupRefusal::TooManyGroups));
    // Approving one of the 20 anew adds none.
    assert_eq!(trust(&groups, 20), Ok(()));
}

#[test]
fn relies_on_an_answer_only_when_the_account_is_a_member_of_a_group_of_at_most_100() {
    let ours = account(OURS);
    let full = membership(1..=100);

    assert_eq!(may_rely_on(&full, false, ours), Ok(()));
    // Also when the account is not among those that were read.
    for members in [1..=101, 2..=102] {
        assert_eq!(
            may_rely_on(&membership(members), false, ours),
            Err(GroupRefusal::TooManyMembers)
        );
    }
    assert_eq!(
        may_rely_on(&membership([ALEX]), false, ours),
        Err(GroupRefusal::NotAMember)
    );
    assert_eq!(may_rely_on(&full, true, ours), Err(GroupRefusal::Ended));
}

#[test]
fn judges_a_member_who_is_no_contact_by_the_identity_first_seen() {
    let known = Some(identity(1));
    assert_eq!(member_standing(None, false, known), Standing::Trusted);
    assert_eq!(member_standing(known, false, known), Standing::Trusted);
    assert_eq!(member_standing(known, false, None), Standing::Trusted);
    assert_eq!(
        member_standing(known, false, Some(identity(2))),
        Standing::Changed(identity(2))
    );
    assert_eq!(member_standing(known, true, known), Standing::Suspended);
    assert_eq!(member_standing(None, true, None), Standing::Suspended);
}
