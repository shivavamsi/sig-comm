use std::time::{Duration, SystemTime};

use sig_comm_core::group::{GroupId, GroupKey};
use sig_comm_core::limits::Collection;
use sig_comm_core::link::AccountId;
use sig_comm_core::name::Name;
use sig_comm_core::pending::{PendingGroup, PendingSender, RollingAllowance, Waiting, noted};
use sig_comm_core::trust::{
    ApprovalId, ApprovalRefusal, Contact, Identity, Standing, may_approve, may_rename, standing,
};

const WINDOW: Duration = Duration::from_secs(60);

fn account(number: u16) -> AccountId {
    let mut bytes = [0; 16];
    bytes[14..].copy_from_slice(&number.to_be_bytes());
    AccountId::from_bytes(bytes)
}

fn identity(value: u8) -> Identity {
    let mut bytes = [value; 33];
    bytes[0] = 5;
    Identity::from_bytes(&bytes).expect("an identity")
}

fn name(text: &str) -> Name {
    Name::parse(text).expect("a name")
}

fn contact(number: u16, alias: &str) -> Contact {
    Contact {
        approval: ApprovalId::from_bytes([1; 16]),
        account: account(number),
        name: name(alias),
        identity: identity(1),
    }
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

#[test]
fn an_identity_has_the_length_signal_gives_it() {
    for length in [0, 32, 34] {
        assert!(Identity::from_bytes(&vec![5; length]).is_none(), "{length}");
    }
    assert_eq!(identity(7).bytes().len(), 33);
    assert_eq!(format!("{:?}", identity(7)), "Identity(..)");
}

#[test]
fn approves_only_a_sender_who_is_waiting_under_a_free_name() {
    let contacts = [contact(1, "alex")];

    assert_eq!(may_approve(&contacts, &[], true, &name("sam")), Ok(()));
    assert_eq!(
        may_approve(&contacts, &[], false, &name("sam")),
        Err(ApprovalRefusal::NotPending)
    );
    assert_eq!(
        may_approve(&contacts, &[], true, &name("alex")),
        Err(ApprovalRefusal::NameInUse)
    );
}

#[test]
fn renames_a_contact_only_to_a_name_that_is_free() {
    let contacts = [contact(1, "alex"), contact(2, "sam")];

    let renamed = may_rename(&contacts, &[], &name("alex"), &name("alexa"));
    assert_eq!(renamed, Ok(&contacts[0]));
    for (from, to, refusal) in [
        ("nobody", "sam", ApprovalRefusal::UnknownName),
        ("alex", "sam", ApprovalRefusal::NameInUse),
        ("alex", "alex", ApprovalRefusal::NameInUse),
    ] {
        let refused = may_rename(&contacts, &[], &name(from), &name(to));
        assert_eq!(refused, Err(refusal), "{from} {to}");
    }
}

#[test]
fn approves_no_more_contacts_than_are_kept() {
    let limit = u16::try_from(Collection::Contacts.limit()).expect("small");
    let contacts: Vec<_> = (0..limit)
        .map(|number| contact(number, &format!("c{number}")))
        .collect();

    assert_eq!(
        may_approve(&contacts[1..], &[], true, &name("one-more")),
        Ok(())
    );
    assert_eq!(
        may_approve(&contacts, &[], true, &name("one-more")),
        Err(ApprovalRefusal::TooManyContacts)
    );
}

#[test]
fn suspends_on_a_new_identity_and_stays_suspended() {
    let alex = contact(1, "alex");

    assert_eq!(standing(&alex, false, None), Standing::Trusted);
    assert_eq!(standing(&alex, false, Some(identity(1))), Standing::Trusted);
    assert_eq!(
        standing(&alex, false, Some(identity(2))),
        Standing::Changed(identity(2))
    );
    for presented in [None, Some(identity(1)), Some(identity(2))] {
        assert_eq!(standing(&alex, true, presented), Standing::Suspended);
    }
}

fn pending(number: u16, recency: u64) -> PendingSender {
    PendingSender {
        account: account(number),
        last_seen: at(recency),
        count: 1,
        recency,
        phone_number: None,
    }
}

#[test]
fn counts_each_message_of_a_waiting_sender() {
    let entries = [pending(1, 1), pending(2, 2)];

    let again = noted(&entries, &[], sender(1), at(50));
    assert_eq!(again.count, 2);
    assert_eq!(again.last_seen, at(50));
    assert_eq!(again.recency, 3);
    assert_eq!(again.evicted, None);

    let new = noted(&entries, &[], sender(3), at(50));
    assert_eq!(new.count, 1);
    assert_eq!(new.recency, 3);
    assert_eq!(new.evicted, None);
}

#[test]
fn drops_the_least_recently_seen_of_100_waiting_senders() {
    let limit = u16::try_from(Collection::PendingSenders.limit()).expect("small");
    assert_eq!(limit, 100);
    let mut entries: Vec<_> = (1..=limit)
        .map(|number| pending(number, u64::from(number)))
        .collect();

    assert_eq!(noted(&entries[1..], &[], sender(900), at(1)).evicted, None);
    assert_eq!(
        noted(&entries, &[], sender(900), at(1)).evicted,
        Some(sender(1))
    );
    // Recency decides, not the clock, which can be set back.
    entries[0].recency = 200;
    entries[0].last_seen = at(0);
    assert_eq!(
        noted(&entries, &[], sender(900), at(1)).evicted,
        Some(sender(2))
    );
    assert_eq!(noted(&entries, &[], sender(5), at(1)).evicted, None);
}

#[test]
fn waiting_groups_and_senders_share_the_100_places() {
    let group = |number: u8, recency| PendingGroup {
        group: GroupId::from_bytes([number; 32]),
        key: GroupKey::from_bytes([number; 32]),
        last_seen: at(recency),
        count: 3,
        recency,
    };
    let waiting = Waiting::Group(GroupId::from_bytes([1; 32]));
    let senders: Vec<_> = (2..=100)
        .map(|number| pending(number, u64::from(number)))
        .collect();
    let groups = [group(1, 1)];

    let again = noted(&senders, &groups, waiting, at(500));
    assert_eq!((again.count, again.recency, again.evicted), (4, 101, None));
    // The group is the oldest of the 100, so it makes room for a sender who is new.
    assert_eq!(
        noted(&senders, &groups, sender(900), at(500)).evicted,
        Some(waiting)
    );
    let new_group = Waiting::Group(GroupId::from_bytes([2; 32]));
    let newest = [group(1, 1_000)];
    assert_eq!(
        noted(&senders, &newest, new_group, at(500)).evicted,
        Some(sender(2))
    );
}

fn sender(number: u16) -> Waiting {
    Waiting::Sender(account(number))
}

#[test]
fn a_name_belongs_to_one_contact_or_one_group() {
    let contacts = [contact(1, "alex")];
    let groups = [name("team")];

    assert_eq!(
        may_approve(&contacts, &groups, true, &name("team")),
        Err(ApprovalRefusal::NameInUse)
    );
    assert_eq!(
        may_rename(&contacts, &groups, &name("alex"), &name("team")),
        Err(ApprovalRefusal::NameInUse)
    );
}

#[test]
fn allows_60_in_any_60_seconds() {
    let mut allowance = RollingAllowance::new(60, WINDOW);
    let start = Duration::from_secs(1_000);

    for taken in 0..60 {
        assert!(
            allowance.take(start + Duration::from_millis(taken)),
            "{taken}"
        );
    }
    assert!(!allowance.take(start + Duration::from_secs(30)));
    assert!(!allowance.take(start + Duration::from_millis(59_999)));
    // The first one leaves the window, and only it.
    assert!(allowance.take(start + WINDOW));
    assert!(!allowance.take(start + WINDOW));
    assert!(allowance.take(start + WINDOW + Duration::from_millis(1)));
}
