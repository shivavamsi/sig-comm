#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use sig_comm_contract::client::ControlClient;
use sig_comm_contract::control::{Answer, Confirmation, Details, Request};
use sig_comm_contract::trust::{
    ContactEntry, ContactList, PendingCheck, PendingEntry, PendingList, SafetyCheck, Verified,
};
use sig_comm_core::admission::DiscardReason;
use sig_comm_core::host::{Caller, ROOT_USER};
use sig_comm_core::limits::Collection;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::send_permission::SendRefusal;
use sig_comm_core::send_state::{FailureReason, SendOutcome};
use sig_comm_core::signal_service::{Envelope, IdentityFailure};
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_daemon::state::{StateCommand, Verdict};
use sig_comm_platform::awake_time::SystemClock;
use sig_comm_signal::identity::safety_number;
use sig_comm_signal::simulation::messages::{Written, sent_by_phone};
use sig_comm_signal::simulation::{SimulatedContact, SimulatedSignal, our_identity};
use sig_comm_store::{Purpose, Store};
use support::connection::{Computer, within};
use support::gateway::{self as messaging, ALEX, Gateway as Messaging, link_of};
use support::{Base, FIRST_ACCOUNT, FakeHost, RunningDaemon, fill_new_work, linked_to, set};
use tokio::sync::oneshot;
use tokio::time::sleep;

const DEADLINE: Duration = Duration::from_secs(10);

fn account(number: u16) -> AccountId {
    let mut bytes = [0xc0; 16];
    bytes[14..].copy_from_slice(&number.to_be_bytes());
    AccountId::from_bytes(bytes)
}

fn wait_until(condition: impl Fn() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < DEADLINE, "not within {DEADLINE:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn result_of(answer: Answer) -> Details {
    match answer {
        Answer::Ok { result } => result,
        other => panic!("not done: {other:?}"),
    }
}

fn reason_of(answer: Answer) -> String {
    match answer {
        Answer::Refused { reason, .. } => reason,
        other => panic!("not refused: {other:?}"),
    }
}

/// A change the daemon has shown and waits to have confirmed.
struct Shown {
    client: ControlClient,
    token: String,
    check: SafetyCheck,
}

impl Shown {
    fn answer(mut self, accepted: bool) -> Answer {
        self.client
            .confirm(&Confirmation {
                token: self.token,
                accepted,
            })
            .expect("answered")
    }

    fn accept(self) -> Answer {
        self.answer(true)
    }
}

struct Gateway {
    base: Base,
    host: Arc<FakeHost>,
    signal: SimulatedSignal,
    daemon: Option<RunningDaemon>,
}

impl Gateway {
    fn new() -> Self {
        Self::after(|_store| {})
    }

    /// Linked as a phone links it, so that the account's own phone can start a session.
    fn registered() -> Self {
        let base = Base::new();
        base.write_settings("");
        let signal = SimulatedSignal::new(SystemTime::now);
        support::apps::link_to(&base, &signal);
        let mut gateway = Self {
            base,
            host: Arc::default(),
            signal,
            daemon: None,
        };
        gateway.start();
        gateway
    }

    /// A linked daemon whose data `prepare` changed before it started.
    fn after(prepare: impl FnOnce(&mut Store)) -> Self {
        let base = Base::new();
        base.write_settings("");
        base.link();
        prepare(&mut base.store());
        let mut gateway = Self {
            base,
            host: Arc::default(),
            signal: SimulatedSignal::new(SystemTime::now),
            daemon: None,
        };
        gateway.start();
        gateway
    }

    fn start(&mut self) {
        let surroundings = sig_comm_daemon::serve::Surroundings {
            signal: self.signal.clone(),
            host: Arc::<FakeHost>::clone(&self.host),
            clock: Arc::new(SystemClock::new()),
        };
        self.daemon = Some(RunningDaemon::start_against(&self.base, surroundings));
        wait_until(|| self.signal.is_connected());
    }

    fn stop(&mut self) {
        self.daemon = None;
    }

    fn daemon(&self) -> &RunningDaemon {
        self.daemon.as_ref().expect("running")
    }

    fn ask(&self, request: Request) -> Answer {
        self.daemon().ask(request).expect("answered")
    }

    /// Sends and waits until the daemon has dealt with it for good.
    fn settles(&self, content: &[u8]) {
        let before = self.signal.acknowledged();
        self.signal.send(content);
        wait_until(|| self.signal.acknowledged() > before);
    }

    /// Sends and checks that Signal is left holding it.
    fn is_held(&self, content: &[u8]) {
        let (delivered, acknowledged) = (self.signal.delivered(), self.signal.acknowledged());
        self.signal.send(content);
        wait_until(|| self.signal.delivered() > delivered);
        // The status answer comes after the state has seen the message.
        self.daemon().status();
        thread::sleep(Duration::from_millis(100));
        assert_eq!(self.signal.acknowledged(), acknowledged);
    }

    fn pending(&self) -> Vec<PendingEntry> {
        PendingList::from_value(result_of(self.ask(Request::Pending {})))
            .expect("a list")
            .pending
    }

    fn contacts(&self) -> Vec<ContactEntry> {
        ContactList::from_value(result_of(self.ask(Request::List {})))
            .expect("a list")
            .contacts
    }

    fn contact(&self, alias: &str) -> ContactEntry {
        self.contacts()
            .into_iter()
            .find(|entry| entry.alias == alias)
            .expect("listed")
    }

    fn showing(&self, request: &Request) -> Shown {
        let mut client = self.daemon().client().expect("connected");
        match client.request(request).expect("answered") {
            Answer::Confirm { token, details } => Shown {
                client,
                token,
                check: SafetyCheck::from_value(details).expect("a safety check"),
            },
            other => panic!("nothing to confirm: {other:?}"),
        }
    }

    fn approval(&self, account: AccountId, alias: &str) -> Shown {
        self.showing(&trust(&account.to_string(), alias))
    }

    fn verification(&self, alias: &str) -> Shown {
        self.showing(&verify(alias))
    }

    /// Someone who writes and is approved under `alias`.
    fn approved(&self, number: u16, alias: &str) -> SimulatedContact {
        let contact = self.signal.contact(account(number));
        self.settles(&contact.first_message());
        result_of(self.approval(contact.account(), alias).accept());
        contact
    }
}

fn discards(store: &Store) -> Vec<(DiscardReason, u64)> {
    store
        .discards()
        .expect("read")
        .into_iter()
        .map(|discard| (discard.reason, discard.count))
        .collect()
}

fn trust(account_id: &str, alias: &str) -> Request {
    Request::TrustContact {
        account_id: account_id.to_owned(),
        alias: alias.to_owned(),
    }
}

fn inspect(account_id: &str) -> Request {
    Request::InspectPending {
        account_id: account_id.to_owned(),
    }
}

fn untrust(alias: &str) -> Request {
    Request::Untrust {
        alias: alias.to_owned(),
    }
}

fn verify(alias: &str) -> Request {
    Request::Verify {
        alias: alias.to_owned(),
    }
}

fn expected_number(contact: &SimulatedContact) -> String {
    safety_number(
        FIRST_ACCOUNT.bytes(),
        our_identity(),
        contact.account().bytes(),
        contact.identity(),
    )
    .expect("a safety number")
}

#[test]
fn keeps_only_who_wrote_and_how_often_and_tells_the_sender_nothing() {
    let gateway = Gateway::new();
    let stranger = gateway.signal.contact(account(1));
    let sealed = stranger.sealed_message();

    for message in [
        sealed.clone(),
        stranger.first_message(),
        stranger.later_message(),
        stranger.decryption_error(),
    ] {
        gateway.settles(&message);
    }

    let pending = gateway.pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].account_id, account(1).to_string());
    assert_eq!(pending[0].count, 4);
    assert!(pending[0].seconds_since_seen < 10);
    assert_eq!(gateway.signal.lookups(), 0);
    assert_eq!(gateway.contacts(), []);
    let kept = std::fs::read(gateway.base.layout().data_folder().join("sig-comm.db-wal"))
        .expect("the log of changes");
    let ciphertext = &sealed[sealed.len() - 48..];
    assert!(!kept.windows(48).any(|window| window == ciphertext));
}

#[test]
fn forgets_what_names_no_sender_it_can_prove() {
    let gateway = Gateway::new();
    let stranger = gateway.signal.contact(account(1));

    for message in [
        stranger.sealed_with_expired_certificate(),
        stranger.sealed_by_another_server(),
        stranger.sealed_for(stranger.identity()),
        stranger.sealed_without_a_time(),
        stranger.message_from_a_phone_number_identity(),
        stranger.delivery_receipt(),
        b"not an envelope".to_vec(),
    ] {
        gateway.settles(&message);
    }

    assert_eq!(gateway.pending(), []);
}

#[test]
fn approves_a_waiting_sender_after_showing_the_safety_number() {
    let gateway = Gateway::new();
    let alex = gateway.signal.contact(account(1));
    gateway.settles(&alex.sealed_message());

    let shown = gateway.approval(alex.account(), "alex");
    assert_eq!(
        shown.check,
        SafetyCheck {
            alias: "alex".to_owned(),
            account_id: account(1).to_string(),
            safety_number: Some(expected_number(&alex)),
            is_suspended: false,
            is_this_account: false,
        }
    );
    assert_eq!(gateway.contacts(), []);
    let approved = ContactEntry::from_value(result_of(shown.accept())).expect("a contact");

    assert!(!approved.is_suspended);
    assert_eq!(gateway.contacts(), [approved]);
    assert_eq!(gateway.pending(), []);
    // What a contact writes is no longer listed as waiting for approval.
    gateway.settles(&alex.sealed_message());
    gateway.settles(&alex.later_message());
    assert_eq!(gateway.pending(), []);
}

#[test]
fn refuses_to_approve_without_a_message_a_free_name_and_a_written_id() {
    let gateway = Gateway::new();
    gateway.approved(1, "alex");
    let sam = gateway.signal.contact(account(2));
    gateway.settles(&sam.first_message());
    let silent = gateway.signal.contact(account(3));
    let written = account(2).to_string();

    for (request, reason) in [
        (trust(&silent.account().to_string(), "quiet"), "not written"),
        (trust(&written, "alex"), "already used"),
        (trust(&written.to_uppercase(), "sam"), "account ID"),
        (trust(&written.replace('-', ""), "sam"), "account ID"),
        (trust("+14155550123", "sam"), "account ID"),
        (trust(&written, "Sam"), "name"),
        (trust(&written, "s\u{1b}am"), "name"),
        (trust(&written, &"a".repeat(33)), "name"),
        (trust(&written, ""), "name"),
    ] {
        let refused = reason_of(gateway.ask(request.clone()));
        assert!(refused.contains(reason), "{request:?}: {refused}");
    }

    assert_eq!(gateway.contacts().len(), 1);
    assert_eq!(gateway.pending().len(), 1);
}

#[test]
fn refuses_an_approval_when_the_identity_changed_while_it_was_shown() {
    let gateway = Gateway::new();
    let mut alex = gateway.signal.contact(account(1));
    gateway.settles(&alex.first_message());

    let shown = gateway.approval(alex.account(), "alex");
    alex.change_identity();
    let refused = reason_of(shown.accept());

    assert!(refused.contains("changed"), "{refused}");
    assert_eq!(gateway.contacts(), []);
    assert_eq!(gateway.pending().len(), 1);
}

#[test]
fn refuses_an_approval_when_the_name_was_taken_while_it_was_shown() {
    let gateway = Gateway::new();
    let alex = gateway.signal.contact(account(1));
    gateway.settles(&alex.first_message());
    let shown = gateway.approval(alex.account(), "alex");

    gateway.approved(2, "alex");

    assert!(reason_of(shown.accept()).contains("already used"));
    assert_eq!(gateway.contact("alex").account_id, account(2).to_string());
}

#[test]
fn changes_nothing_when_a_confirmation_is_declined() {
    let gateway = Gateway::new();
    let alex = gateway.signal.contact(account(1));
    gateway.settles(&alex.first_message());

    let declined = gateway.approval(alex.account(), "alex").answer(false);

    assert!(reason_of(declined).contains("declined"));
    assert_eq!(gateway.contacts(), []);
    assert_eq!(gateway.pending().len(), 1);
}

#[test]
fn says_why_an_identity_cannot_be_had() {
    let gateway = Gateway::new();
    let alex = gateway.signal.contact(account(1));
    gateway.settles(&alex.first_message());

    for (failure, reason) in [
        (IdentityFailure::Unreachable, "could not be reached"),
        (
            IdentityFailure::DelayRequested(Duration::from_secs(90)),
            "wait",
        ),
        (IdentityFailure::NoSuchAccount, "no account"),
        (IdentityFailure::BadAnswer, "cannot be read"),
        (IdentityFailure::VersionExpired, "no longer accepts"),
    ] {
        gateway.signal.fail_next_lookup(failure);
        let refused = reason_of(gateway.ask(trust(&account(1).to_string(), "alex")));
        assert!(refused.contains(reason), "{failure:?}: {refused}");
    }

    assert_eq!(gateway.contacts(), []);
    let status = gateway.daemon().status();
    assert!(!status.ready);
}

fn contacts_up_to(store: &mut Store, count: u16) {
    let link = store.link().expect("read").expect("linked").number;
    for number in 0..count {
        let contact = Contact {
            approval: ApprovalId::from_bytes([1; 16]),
            account: account(number + 1_000),
            name: Name::parse(&format!("{number:0>32}")).expect("a name"),
            identity: Identity::from_bytes(&[5; 33]).expect("an identity"),
        };
        store.approve(link, &contact).expect("saved");
    }
}

#[test]
fn keeps_500_contacts_and_lists_every_one() {
    let gateway = Gateway::after(|store| contacts_up_to(store, 499));
    gateway.approved(1, "last");
    let extra = gateway.signal.contact(account(2));
    gateway.settles(&extra.first_message());

    let refused = reason_of(gateway.ask(trust(&account(2).to_string(), "extra")));

    assert!(refused.contains("500"), "{refused}");
    assert_eq!(gateway.contacts().len(), 500);
}

#[test]
fn suspends_a_contact_whose_identity_changed_and_drops_what_they_write() {
    let gateway = Gateway::new();
    let mut alex = gateway.approved(1, "alex");
    let mut sam = gateway.approved(2, "sam");
    alex.change_identity();
    sam.change_identity();

    gateway.settles(&alex.first_message());
    gateway.settles(&sam.sealed_message());

    assert!(gateway.contact("alex").is_suspended);
    assert!(gateway.contact("sam").is_suspended);
    // Nothing more from them is kept, whichever way it comes.
    gateway.settles(&alex.later_message());
    gateway.settles(&alex.sealed_message());
    gateway.settles(&alex.decryption_error());
    assert_eq!(gateway.pending(), []);
    assert!(gateway.contact("alex").is_suspended);
}

#[test]
fn keeps_a_suspension_through_removal_approval_restart_and_a_new_link() {
    let mut gateway = Gateway::new();
    let mut alex = gateway.approved(1, "alex");
    alex.change_identity();
    gateway.settles(&alex.first_message());

    result_of(gateway.ask(untrust("alex")));
    gateway.settles(&alex.first_message());
    let shown = gateway.approval(alex.account(), "again");
    assert!(shown.check.is_suspended);
    let approved = ContactEntry::from_value(result_of(shown.accept())).expect("a contact");
    assert!(approved.is_suspended);

    gateway.stop();
    gateway.start();
    assert!(gateway.contact("again").is_suspended);

    // Another account takes the link in between.
    for linked_account in [account(9), FIRST_ACCOUNT] {
        gateway.stop();
        gateway
            .base
            .store()
            .activate(&linked_to(linked_account), SystemTime::now())
            .expect("linked again");
        gateway.start();
    }
    assert_eq!(gateway.contacts(), []);
    gateway.settles(&alex.first_message());
    let shown = gateway.approval(alex.account(), "third");
    assert!(shown.check.is_suspended);
    result_of(shown.accept());
    assert!(gateway.contact("third").is_suspended);
}

#[test]
fn resumes_a_contact_once_the_current_identity_is_verified() {
    let mut gateway = Gateway::new();
    let mut alex = gateway.approved(1, "alex");
    alex.change_identity();
    gateway.settles(&alex.first_message());

    let shown = gateway.verification("alex");
    assert_eq!(shown.check.safety_number, Some(expected_number(&alex)));
    assert!(shown.check.is_suspended);
    let verified = Verified::from_value(result_of(shown.accept())).expect("verified");

    assert!(verified.has_resumed);
    assert!(!gateway.contact("alex").is_suspended);
    gateway.settles(&alex.first_message());
    assert!(!gateway.contact("alex").is_suspended);

    // Nothing changed since, so there is nothing to confirm.
    let again = Verified::from_value(result_of(gateway.ask(verify("alex")))).expect("verified");
    assert_eq!(
        again,
        Verified {
            alias: "alex".to_owned(),
            safety_number: expected_number(&alex),
            has_resumed: false,
        }
    );
    gateway.stop();
    // The first was withdrawn with the suspension. The second was read as a contact's again.
    assert_eq!(
        discards(&gateway.base.store()),
        [
            (DiscardReason::Unreadable, 1),
            (DiscardReason::Withdrawn, 1)
        ]
    );
}

#[test]
fn refuses_a_verification_of_an_identity_that_changed_again() {
    let gateway = Gateway::new();
    let mut alex = gateway.approved(1, "alex");
    alex.change_identity();
    gateway.settles(&alex.first_message());

    let shown = gateway.verification("alex");
    alex.change_identity();
    let refused = reason_of(shown.accept());

    assert!(refused.contains("changed"), "{refused}");
    assert!(gateway.contact("alex").is_suspended);
}

#[test]
fn suspends_when_verify_finds_a_change_nobody_has_written_about() {
    let gateway = Gateway::new();
    let mut alex = gateway.approved(1, "alex");
    alex.change_identity();

    let shown = gateway.verification("alex");

    assert!(shown.check.is_suspended);
    assert!(reason_of(shown.answer(false)).contains("declined"));
    assert!(gateway.contact("alex").is_suspended);
}

#[test]
fn judges_what_a_removed_contact_writes_as_a_strangers() {
    let gateway = Gateway::new();
    let alex = gateway.approved(1, "alex");
    gateway.settles(&alex.sealed_message());
    assert_eq!(gateway.pending(), []);

    result_of(gateway.ask(untrust("alex")));
    gateway.settles(&alex.sealed_message());

    assert_eq!(gateway.pending().len(), 1);
    assert_eq!(gateway.pending()[0].account_id, account(1).to_string());
}

#[test]
fn refuses_a_verification_shown_for_an_earlier_approval() {
    let gateway = Gateway::new();
    let mut alex = gateway.approved(1, "alex");
    alex.change_identity();
    gateway.settles(&alex.first_message());
    let shown = gateway.verification("alex");

    result_of(gateway.ask(untrust("alex")));
    gateway.settles(&alex.first_message());
    result_of(gateway.approval(alex.account(), "alex").accept());

    assert!(reason_of(shown.accept()).contains("changed"));
    assert!(gateway.contact("alex").is_suspended);
}

#[test]
fn keeps_the_suspension_after_a_return_to_the_old_identity() {
    let gateway = Gateway::new();
    let alex = gateway.approved(1, "alex");
    let mut impostor = gateway.signal.contact(account(1));
    impostor.change_identity();
    gateway.settles(&impostor.first_message());

    gateway.settles(&alex.first_message());

    assert!(gateway.contact("alex").is_suspended);
}

#[test]
fn removes_a_contact_at_once_and_refuses_an_unknown_name() {
    let gateway = Gateway::new();
    let alex = gateway.approved(1, "alex");
    gateway.approved(2, "sam");

    result_of(gateway.ask(untrust("alex")));

    assert_eq!(gateway.contacts().len(), 1);
    gateway.settles(&alex.sealed_message());
    assert_eq!(gateway.pending()[0].account_id, account(1).to_string());
    for request in [untrust("alex"), untrust("nobody"), verify("nobody")] {
        assert!(reason_of(gateway.ask(request)).contains("No contact"));
    }
    assert_eq!(gateway.contacts().len(), 1);
}

#[test]
fn points_to_both_lists_for_an_unknown_name_or_an_unsuspended_account() {
    let gateway = Gateway::new();
    for request in [verify("nobody"), verify(&account(3).to_string())] {
        let answer = gateway.ask(request);
        let Answer::Refused { next_step, .. } = answer else {
            panic!("not refused: {answer:?}");
        };
        assert_eq!(
            next_step,
            "Check `sudo sig-comm list-contacts` and `sudo sig-comm list-groups`."
        );
    }
}

#[test]
fn gives_a_phone_number_no_standing_when_another_account_has_it() {
    let gateway = Gateway::new();
    let former = gateway.signal.contact(account(1));
    gateway.settles(&former.sealed_message_with_number("+14155550123"));
    result_of(gateway.approval(former.account(), "alex").accept());

    let new_owner = gateway.signal.contact(account(2));
    gateway.settles(&new_owner.sealed_message_with_number("+14155550123"));

    assert_eq!(gateway.pending()[0].account_id, account(2).to_string());
    assert_eq!(gateway.contacts().len(), 1);
}

#[test]
fn hears_only_root_about_trust() {
    let gateway = Gateway::new();
    let alex = gateway.signal.contact(account(1));
    gateway.settles(&alex.first_message());
    result_of(gateway.approval(alex.account(), "alex").accept());

    set(&gateway.host.caller, Caller::User(501));
    for request in [
        trust(&account(1).to_string(), "again"),
        untrust("alex"),
        verify("alex"),
        Request::Pending {},
        Request::List {},
    ] {
        assert!(gateway.daemon().ask(request).is_err());
    }
    set(&gateway.host.caller, Caller::User(ROOT_USER));

    assert_eq!(gateway.contacts().len(), 1);
    assert_eq!(gateway.signal.lookups(), 2);
}

#[test]
fn never_lists_its_own_account_as_a_stranger() {
    let gateway = Gateway::new();
    let phone = gateway.signal.contact(FIRST_ACCOUNT);

    gateway.settles(&phone.later_message());

    assert_eq!(gateway.pending(), []);
}

fn damage(store: &mut Store, collection: Collection) {
    let link = store.link().expect("read").expect("linked").number;
    store
        .write(Purpose::NewWork, |transaction| {
            transaction.put_record(collection, &link.key(account(1).bytes()), b"?")
        })
        .expect("saved");
}

#[test]
fn lets_nothing_through_when_trust_cannot_be_read() {
    let gateway = Gateway::after(|store| damage(store, Collection::Contacts));
    let alex = gateway.signal.contact(account(1));

    gateway.is_held(&alex.sealed_message());

    for request in [Request::List {}, trust(&account(1).to_string(), "alex")] {
        assert!(reason_of(gateway.ask(request)).contains("data"));
    }
}

#[test]
fn stops_messaging_while_a_changed_identity_cannot_be_saved() {
    let mut gateway = Gateway::new();
    let mut alex = gateway.approved(1, "alex");
    let mut sam = gateway.approved(2, "sam");
    alex.change_identity();
    gateway.settles(&alex.first_message());
    gateway.stop();
    {
        let mut store = gateway.base.store();
        for first in (0..999_u16).step_by(100) {
            store
                .write(Purpose::Completion, |transaction| {
                    for number in first..999.min(first + 100) {
                        let other = account(number + 2_000);
                        let key = Store::suspension_key(FIRST_ACCOUNT, other);
                        transaction.put_record(Collection::Suspensions, &key, &[5; 33])?;
                    }
                    Ok(())
                })
                .expect("saved");
        }
    }
    gateway.start();
    sam.change_identity();
    let bystander = gateway.signal.contact(account(3));

    gateway.is_held(&sam.first_message());
    gateway.is_held(&bystander.first_message());
    let status = gateway.daemon().status();
    assert!(!status.ready);
    assert!(
        status
            .blocked
            .iter()
            .any(|problem| problem.reason.contains("changed identity"))
    );

    // Verifying another contact makes room, and the denial is saved at once.
    result_of(gateway.verification("alex").accept());
    assert!(gateway.daemon().status().ready);
    assert!(gateway.contact("sam").is_suspended);
}

#[test]
fn forgets_strangers_but_still_suspends_when_storage_is_full() {
    let mut gateway = Gateway::new();
    gateway.base.write_settings("data_budget_mb = 7\n");
    let mut alex = gateway.approved(1, "alex");
    gateway.stop();
    fill_new_work(&mut gateway.base.store());
    gateway.start();
    let stranger = gateway.signal.contact(account(2));
    alex.change_identity();

    gateway.settles(&stranger.first_message());
    gateway.settles(&alex.first_message());

    assert_eq!(gateway.pending(), []);
    assert!(gateway.contact("alex").is_suspended);
}

#[test]
fn stops_within_five_seconds_while_waiting_for_an_identity() {
    let mut gateway = Gateway::new();
    let alex = gateway.signal.contact(account(1));
    gateway.settles(&alex.first_message());
    gateway.signal.delay_lookups(Duration::from_hours(1));
    let mut client = gateway.daemon().client().expect("connected");
    let request = trust(&account(1).to_string(), "alex");
    let asked = thread::spawn(move || client.request(&request).expect("answered"));
    wait_until(|| gateway.signal.lookups() == 1);

    let started = Instant::now();
    gateway.stop();

    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(reason_of(asked.join().expect("answered")).contains("stopping"));
}

fn pending_of(computer: &Computer) -> (LinkNumber, Vec<AccountId>) {
    let store = computer.base.store();
    let link = store.link().expect("read").expect("linked").number;
    let waiting = store.pending_senders(link).expect("read");
    (link, waiting.iter().map(|entry| entry.account).collect())
}

async fn settle_all(computer: &Computer, numbers: std::ops::Range<u16>) {
    for number in numbers {
        let before = computer.signal.acknowledged();
        let stranger = computer.signal.contact(account(number));
        computer.signal.send(&stranger.first_message());
        within(Duration::from_secs(5), || {
            computer.signal.acknowledged() > before
        })
        .await;
    }
}

#[tokio::test(start_paused = true)]
async fn checks_60_strangers_a_minute_and_forgets_the_rest() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    computer.connects().await;

    settle_all(&computer, 1..62).await;
    sleep(Duration::from_secs(60)).await;
    settle_all(&computer, 62..63).await;
    daemon.stop().await;

    let (_, waiting) = pending_of(&computer);
    assert_eq!(waiting.len(), 61);
    assert!(!waiting.contains(&account(61)));
    assert!(waiting.contains(&account(62)));
}

#[tokio::test(start_paused = true)]
async fn keeps_100_waiting_senders_however_many_write() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    computer.connects().await;

    settle_all(&computer, 1..61).await;
    sleep(Duration::from_secs(60)).await;
    settle_all(&computer, 61..102).await;
    daemon.stop().await;

    let (_, waiting) = pending_of(&computer);
    assert_eq!(waiting.len(), 100);
    assert!(!waiting.contains(&account(1)));
    assert!(waiting.contains(&account(101)));
}

/// What the state decides about an unreadable message of `link`, after `before`, and whether it
/// acknowledged it.
async fn judged(link: LinkNumber, before: Option<StateCommand>) -> (Verdict, bool) {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    computer.connects().await;
    let (reply, answer) = oneshot::channel();
    let acknowledged = Arc::new(Mutex::new(false));
    let seen = Arc::clone(&acknowledged);
    let acknowledge = move || {
        *seen.lock().expect("unpoisoned") = true;
        Ok(())
    };
    let envelope = Envelope::new(b"old".to_vec(), SystemTime::now(), acknowledge, ());
    if let Some(command) = before {
        daemon.state.handle(command);
    }
    daemon.state.handle(StateCommand::Incoming {
        link,
        envelope,
        arrived: SystemTime::now(),
        reply,
    });
    let verdict = answer.await.expect("a verdict");
    let is_acknowledged = *acknowledged.lock().expect("unpoisoned");
    daemon.stop().await;
    (verdict, is_acknowledged)
}

#[tokio::test(start_paused = true)]
async fn leaves_a_message_of_an_earlier_link_with_signal() {
    let (verdict, is_acknowledged) = judged(LinkNumber::saved(99), None).await;

    assert!(matches!(verdict, Verdict::Hold(_)));
    assert!(!is_acknowledged);
}

#[tokio::test(start_paused = true)]
async fn leaves_a_message_of_a_removed_link_with_signal() {
    let link = LinkNumber::saved(1);

    let (verdict, is_acknowledged) = judged(link, Some(StateCommand::DeviceRemoved(link))).await;

    assert!(matches!(verdict, Verdict::Hold(_)));
    assert!(!is_acknowledged);
}

/// The same message of the current link is forgotten, so the two above are held for their link.
#[tokio::test(start_paused = true)]
async fn forgets_an_unreadable_message_of_the_current_link() {
    let (verdict, _) = judged(LinkNumber::saved(1), None).await;

    assert!(matches!(verdict, Verdict::Acknowledge(_)));
}

/// Both directions of Alex's chat, which carry nothing while Alex's identity is in doubt.
async fn assert_nothing_passes(messaging: &mut Messaging) {
    let envelope = messaging.alex.first_message();
    messaging.delivers(&envelope).await;
    let refused = messaging.try_send(ALEX, "out of bounds");
    assert!(
        matches!(
            refused,
            Err(SendRefusal::Suspended | SendRefusal::DeniedChat)
        ),
        "{refused:?}"
    );
    sleep(messaging::A_WHILE).await;
    assert_eq!(messaging.signal().submissions(), 0);
    assert_eq!(messaging.signal().copies(), 0);
}

#[tokio::test(start_paused = true)]
async fn lets_nothing_pass_either_way_after_an_identity_change_until_it_is_verified() {
    let mut messaging = Messaging::new().await;
    messaging.alex.change_identity();
    // The daemon learns of the change when the new identity first writes.
    assert_nothing_passes(&mut messaging).await;
    let lookups = messaging.signal().device_lookups();

    // The new identity asks for a session to be reset.
    let request = messaging.alex.asks_for_a_resend();
    messaging.delivers(&request).await;
    assert_nothing_passes(&mut messaging).await;
    assert_eq!(messaging.signal().device_lookups(), lookups);
    // It is removed and approved again.
    messaging.untrust("alex");
    assert_nothing_passes(&mut messaging).await;
    let identity = messaging.alex.identity();
    let approved = messaging.approve(ALEX, identity, "alex").expect("approved");
    assert!(approved.is_suspended);
    assert_nothing_passes(&mut messaging).await;
    messaging.restart().await;
    assert_nothing_passes(&mut messaging).await;
    // The same account is linked again.
    let mut store = messaging.stop().await;
    let now = messaging.computer.clock.true_time();
    store
        .activate(&linked_to(FIRST_ACCOUNT), now)
        .expect("linked again");
    drop(store);
    // Signal holds keys by device, and a new link is a new device without any.
    for identity in [OurIdentity::Account, OurIdentity::Phone] {
        messaging.signal().use_one_time_keys(identity, usize::MAX);
    }
    messaging.start().await;
    assert_nothing_passes(&mut messaging).await;
    let approved = messaging.approve(ALEX, identity, "alex").expect("approved");
    assert!(approved.is_suspended);
    assert_nothing_passes(&mut messaging).await;

    let current = messaging.alex.identity();
    messaging.verify("alex", current).expect("verified");
    // The signed key of the new link reaches Signal when it is next renewed.
    let two_days = Duration::from_hours(48);
    messaging.computer.clock.computer_sleeps(two_days);
    sleep(messaging::A_WHILE).await;

    messaging
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    messaging.alex_writes(&Written::text("it is me")).await;
    messaging.send("good to have you back");
    sleep(messaging::A_WHILE).await;
    assert_eq!(messaging.alex.reads()[0].text, "good to have you back");
}

#[tokio::test(start_paused = true)]
async fn denies_both_directions_at_once_when_trust_is_removed_during_traffic() {
    let mut messaging = Messaging::new().await;
    let answers_after = Duration::from_secs(20);
    messaging.signal().delay_submission_answers(answers_after);
    let at_signal = messaging.send("on its way");
    let waiting = messaging.send("behind it");
    let signal = messaging.signal();
    within(messaging::A_WHILE, || signal.submissions() == 1).await;
    let on_the_way_in = messaging.alex.writes(&Written::text("crossing"));

    messaging.untrust("alex");

    assert_eq!(
        messaging.try_send(ALEX, "after"),
        Err(SendRefusal::DeniedChat)
    );
    messaging.delivers(&on_the_way_in).await;
    sleep(messaging::A_WHILE).await;
    messaging.restart().await;
    assert_eq!(
        messaging.try_send(ALEX, "after a restart"),
        Err(SendRefusal::DeniedChat)
    );
    let identity = messaging.alex.identity();
    let again = messaging.alex.writes(&Written::text("may I"));
    messaging.delivers(&again).await;
    messaging.approve(ALEX, identity, "alex").expect("approved");
    // Nothing of the old approval carries over, not even what was known of the chat.
    assert_eq!(
        messaging.try_send(ALEX, "too soon"),
        Err(SendRefusal::TimerUnknown)
    );
    sleep(messaging::A_WHILE).await;

    assert_eq!(messaging.signal().submissions(), 1);
    let store = messaging.stop().await;
    let result = |send| {
        let found = store.send_result(send).expect("read");
        found.map(|(_, result)| (result.outcome, result.reason))
    };
    let link = link_of(&store);
    assert_eq!(
        result(waiting),
        Some((SendOutcome::Failed, Some(FailureReason::AccessRemoved)))
    );
    assert!(result(at_signal).is_some(), "settled one way or the other");
    assert_eq!(store.waiting_events(link).expect("read"), []);
}

fn waiting_events(store: &Store) -> usize {
    store.waiting_events(link_of(store)).expect("read").len()
}

/// A stranger whose messages could be read, had they been approved.
fn stranger_with_a_session(gateway: &Messaging, number: u16) -> SimulatedContact {
    let mut stranger = gateway.computer.signal.contact(account(number));
    stranger.start_session(FIRST_ACCOUNT, OurIdentity::Account);
    stranger
}

#[tokio::test(start_paused = true)]
async fn does_not_take_a_strangers_message_again_once_they_are_approved() {
    let mut gateway = Messaging::quiet().await;
    let mut sam = stranger_with_a_session(&gateway, 1);
    let message = sam.writes(&Written::text("let me in"));
    gateway.delivers(&message).await;
    gateway
        .approve(sam.account(), sam.identity(), "sam")
        .expect("approved");
    gateway.restart().await;

    gateway.delivers(&message).await;

    assert_eq!(waiting_events(&gateway.stop().await), 0);
}

#[tokio::test(start_paused = true)]
async fn does_not_take_it_again_either_when_the_stranger_was_over_the_limit() {
    let mut gateway = Messaging::quiet().await;
    let mut sam = stranger_with_a_session(&gateway, 1);
    gateway
        .delivers(&sam.writes(&Written::text("listed")))
        .await;
    for number in 100..159 {
        let other = gateway.computer.signal.contact(account(number));
        gateway.delivers(&other.first_message()).await;
    }
    let unlooked_at = sam.writes(&Written::text("one too many"));
    gateway.delivers(&unlooked_at).await;
    gateway
        .approve(sam.account(), sam.identity(), "sam")
        .expect("approved");

    gateway.delivers(&unlooked_at).await;

    assert_eq!(waiting_events(&gateway.stop().await), 0);
}

#[tokio::test(start_paused = true)]
async fn does_not_take_a_suspended_contacts_message_again_once_verified() {
    let mut gateway = Messaging::new().await;
    gateway.alex.change_identity();
    gateway
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    let message = gateway.alex.writes(&Written::text("who is this"));
    gateway.delivers(&message).await;
    gateway
        .verify("alex", gateway.alex.identity())
        .expect("verified");

    gateway.delivers(&message).await;

    let store = gateway.stop().await;
    let events = store.waiting_events(link_of(&store)).expect("read");
    let texts: Vec<_> = events.iter().map(|event| event.text.as_str()).collect();
    // Suspending discards what already waited, so nothing at all is left.
    assert_eq!(texts, [""; 0]);
}

fn rename(alias: &str, new_alias: &str) -> Request {
    Request::Rename {
        alias: alias.to_owned(),
        new_alias: new_alias.to_owned(),
    }
}

#[test]
fn renames_a_contact_who_stays_approved_and_suspended_as_before() {
    let gateway = Gateway::new();
    let mut alex = gateway.approved(1, "alex");
    alex.change_identity();
    gateway.settles(&alex.first_message());
    let before = gateway.contact("alex");
    assert!(before.is_suspended);

    result_of(gateway.ask(rename("alex", "alexa")));

    let renamed = ContactEntry {
        alias: "alexa".to_owned(),
        ..before
    };
    assert_eq!(gateway.contacts(), [renamed]);
    // The changed identity is verified under the new name, and the old one is free again.
    result_of(gateway.verification("alexa").accept());
    assert!(!gateway.contact("alexa").is_suspended);
    gateway.approved(2, "alex");
}

#[test]
fn refuses_a_rename_it_cannot_make_and_changes_nothing() {
    let gateway = Gateway::new();
    gateway.approved(1, "alex");
    gateway.approved(2, "sam");
    let before = gateway.contacts();

    for (alias, new_alias, reason) in [
        ("nobody", "alexa", "No contact or group has that name."),
        ("alex", "sam", "That name is already used."),
        ("alex", "alex", "That name is already used."),
    ] {
        assert_eq!(reason_of(gateway.ask(rename(alias, new_alias))), reason);
    }
    for new_alias in ["", "Alexa", "a b", &"a".repeat(33)] {
        reason_of(gateway.ask(rename("alex", new_alias)));
    }
    assert_eq!(gateway.contacts(), before);
}

/// A start reads the file, and takes a chat from an app that names no contact for it.
#[test]
fn refuses_a_rename_while_an_app_would_lose_the_chat_at_a_restart() {
    let gateway = Gateway::new();
    gateway.approved(1, "alex");
    let app = |chats: &str| format!("[apps.agent]\nuser_id = 502\nchats = [{chats}]\n");
    // Not reloaded: the file is what counts.
    gateway.base.write_settings(&app("\"alex\""));

    let reason = reason_of(gateway.ask(rename("alex", "alexa")));

    assert!(reason.contains("apps.agent"), "{reason}");
    gateway.base.write_settings("not settings at all");
    reason_of(gateway.ask(rename("alex", "alexa")));
    assert_eq!(gateway.contacts()[0].alias, "alex");

    gateway.base.write_settings(&app("\"alex\", \"alexa\""));
    result_of(gateway.ask(rename("alex", "alexa")));
    assert_eq!(gateway.contacts()[0].alias, "alexa");
}

#[test]
fn shows_the_safety_number_of_each_waiting_sender_and_trusts_nobody() {
    let gateway = Gateway::new();
    let mut sam = gateway.signal.contact(account(1));
    let other = gateway.signal.contact(account(2));
    gateway.settles(&sam.first_message());
    gateway.settles(&other.first_message());
    let inspected = |contact: &SimulatedContact| {
        let answer = gateway.ask(inspect(&contact.account().to_string()));
        PendingCheck::from_value(result_of(answer)).expect("a check")
    };

    for contact in [&sam, &other] {
        let check = inspected(contact);
        assert_eq!(check.account_id, contact.account().to_string());
        assert_eq!(check.safety_number, Some(expected_number(contact)));
    }

    assert_eq!(gateway.contacts(), []);
    assert_eq!(gateway.pending().len(), 2);
    // A check made earlier confirms nothing: approval shows what Signal holds then.
    let earlier = inspected(&sam).safety_number;
    sam.change_identity();
    let now = gateway
        .approval(sam.account(), "sam")
        .check
        .safety_number
        .clone();
    assert_ne!(now, earlier);
}

#[test]
fn inspects_only_an_account_that_waits_and_is_named_in_full() {
    let gateway = Gateway::new();
    gateway.approved(1, "alex");
    let waiting = gateway.signal.contact(account(2));
    gateway.settles(&waiting.first_message());
    let lookups = gateway.signal.lookups();

    for other in [account(1), account(3)] {
        assert_eq!(
            reason_of(gateway.ask(inspect(&other.to_string()))),
            "That account has not written, or is already a contact."
        );
    }
    let part: String = account(2).to_string().chars().take(8).collect();
    assert_eq!(
        reason_of(gateway.ask(inspect(&part))),
        "That is not an account ID as `pending` shows it."
    );
    assert_eq!(gateway.signal.lookups(), lookups);
}

#[test]
fn shows_no_number_when_the_identity_cannot_be_looked_up() {
    let gateway = Gateway::new();
    let waiting = gateway.signal.contact(account(1));
    gateway.settles(&waiting.first_message());
    gateway
        .signal
        .fail_next_lookup(IdentityFailure::Unreachable);

    let answer = gateway.ask(inspect(&account(1).to_string()));

    assert_eq!(reason_of(answer), "Signal could not be reached.");
    assert_eq!(gateway.contacts(), []);
}

#[test]
fn shows_no_number_of_a_sender_who_stopped_waiting_during_the_check() {
    let gateway = Gateway::new();
    let waiting = gateway.signal.contact(account(1));
    gateway.settles(&waiting.first_message());
    gateway.signal.delay_lookups(Duration::from_secs(1));
    let lookups = gateway.signal.lookups();

    let answer = thread::scope(|scope| {
        let inspecting = scope.spawn(|| gateway.ask(inspect(&account(1).to_string())));
        wait_until(|| gateway.signal.lookups() > lookups);
        gateway.signal.delay_lookups(Duration::ZERO);
        result_of(gateway.approval(account(1), "sam").accept());
        inspecting.join().expect("answered")
    });

    assert_eq!(
        reason_of(answer),
        "That account has not written, or is already a contact."
    );
}

#[test]
fn checks_the_waiting_sender_again_after_a_restart() {
    let mut gateway = Gateway::new();
    let sender = gateway.signal.contact(account(1));
    gateway.settles(&sender.first_message());
    let before = result_of(gateway.ask(inspect(&account(1).to_string())));

    gateway.stop();
    gateway.start();

    assert_eq!(
        result_of(gateway.ask(inspect(&account(1).to_string()))),
        before
    );
    assert_eq!(gateway.contacts(), []);
}

/// The account's own phone, with a session to the daemon.
fn own_phone(gateway: &Gateway) -> SimulatedContact {
    let mut phone = gateway.signal.own_phone(FIRST_ACCOUNT);
    wait_until(|| {
        !gateway
            .signal
            .held_keys(OurIdentity::Account)
            .one_time
            .is_empty()
    });
    phone.start_session(FIRST_ACCOUNT, OurIdentity::Account);
    phone
}

/// What the phone tells the daemon of a note its owner wrote to themselves.
fn note(phone: &mut SimulatedContact, text: &str) -> Vec<u8> {
    let written = Written::text(text);
    phone.seals(|sent| sent_by_phone(FIRST_ACCOUNT, &written, sent))
}

#[test]
fn offers_the_own_chat_once_a_note_arrives_and_approves_it_without_a_safety_number() {
    let mut gateway = Gateway::registered();
    let mut phone = own_phone(&gateway);
    let own = FIRST_ACCOUNT.to_string();
    let unknown = reason_of(gateway.ask(trust(&own, "notes")));
    assert_eq!(
        unknown,
        "That account has not written, or is already a contact."
    );

    gateway.settles(&note(&mut phone, "before approval"));

    let pending = gateway.pending();
    let [waiting] = pending.as_slice() else {
        panic!("one entry: {pending:?}");
    };
    assert_eq!(
        (waiting.account_id.as_str(), waiting.count),
        (own.as_str(), 1)
    );
    assert!(waiting.is_this_account);
    let inspected =
        PendingCheck::from_value(result_of(gateway.ask(inspect(&own)))).expect("a check");
    assert_eq!(inspected.safety_number, None);
    let lookups = gateway.signal.lookups();
    let shown = gateway.approval(FIRST_ACCOUNT, "notes");
    assert_eq!(
        shown.check,
        SafetyCheck {
            alias: "notes".to_owned(),
            account_id: own.clone(),
            safety_number: None,
            is_suspended: false,
            is_this_account: true,
        }
    );
    let approved = ContactEntry::from_value(result_of(shown.accept())).expect("a contact");

    assert!(approved.is_this_account);
    assert_eq!(gateway.contacts(), [approved]);
    assert_eq!(gateway.pending(), []);
    // Signal is not asked who we are.
    assert_eq!(gateway.signal.lookups(), lookups);
    assert_eq!(
        reason_of(gateway.ask(verify("notes"))),
        "That is your own account. There is no safety number to compare."
    );
    gateway.stop();
    let store = gateway.base.store();
    // The note that asked for approval is gone, and is nobody's loss to count.
    assert_eq!(store.waiting_events(link_of(&store)), Ok(Vec::new()));
    assert_eq!(discards(&store), []);
}

#[test]
fn lists_the_own_chat_again_at_the_first_note_after_it_was_removed() {
    let gateway = Gateway::registered();
    let mut phone = own_phone(&gateway);
    gateway.settles(&note(&mut phone, "hello"));
    result_of(gateway.approval(FIRST_ACCOUNT, "notes").accept());
    result_of(gateway.ask(rename("notes", "me")));
    assert!(gateway.contact("me").is_this_account);

    result_of(gateway.ask(untrust("me")));

    assert_eq!(gateway.contacts(), []);
    gateway.settles(&note(&mut phone, "again"));
    let pending = gateway.pending();
    assert!(
        matches!(pending.as_slice(), [entry] if entry.is_this_account),
        "{pending:?}"
    );
    result_of(gateway.approval(FIRST_ACCOUNT, "notes").accept());
}

const SHARED: &str = "+14155550111";
const CHANGED: &str = "+14155550122";

/// Each waiting sender's number, those who wrote last first.
fn numbers(gateway: &Gateway) -> Vec<(String, Option<String>)> {
    let waiting = gateway.pending().into_iter();
    waiting
        .map(|entry| (entry.account_id, entry.phone_number))
        .collect()
}

fn inspected(gateway: &Gateway, who: AccountId) -> PendingCheck {
    let answer = gateway.ask(inspect(&who.to_string()));
    PendingCheck::from_value(result_of(answer)).expect("a check")
}

#[test]
fn shows_the_number_of_each_senders_last_message_and_of_no_older_one() {
    let mut gateway = Gateway::new();
    let shares = gateway.signal.contact(account(1));
    let hides = gateway.signal.contact(account(2));
    let first = shares.sealed_message_with_number(SHARED);
    gateway.settles(&first);
    gateway.settles(&hides.sealed_message());

    gateway.stop();
    gateway.start();

    let expected = [
        (account(2).to_string(), None),
        (account(1).to_string(), Some(SHARED.to_owned())),
    ];
    assert_eq!(numbers(&gateway), expected);
    let check = inspected(&gateway, account(1));
    assert_eq!(check.phone_number.as_deref(), Some(SHARED));
    assert_eq!(gateway.contacts(), []);
    let status = format!("{:?}", gateway.ask(Request::Status {}));
    assert!(!status.contains("4155550111"), "{status}");

    gateway.settles(&shares.sealed_message());
    // Delivered again, the earlier message brings nothing back.
    gateway.signal.send(&first);
    gateway.settles(&hides.sealed_message_with_number(CHANGED));

    let expected = [
        (account(2).to_string(), Some(CHANGED.to_owned())),
        (account(1).to_string(), None),
    ];
    assert_eq!(numbers(&gateway), expected);
}

#[test]
fn shows_the_number_that_is_current_once_signal_has_answered() {
    let gateway = Gateway::new();
    let sam = gateway.signal.contact(account(1));
    gateway.settles(&sam.sealed_message_with_number(SHARED));
    gateway.signal.delay_lookups(Duration::from_millis(500));
    let mut client = gateway.daemon().client().expect("connected");
    let request = inspect(&account(1).to_string());
    let asking = thread::spawn(move || client.request(&request).expect("answered"));
    wait_until(|| gateway.signal.lookups() == 1);

    gateway.settles(&sam.sealed_message_with_number(CHANGED));

    let answer = asking.join().expect("answered");
    let check = PendingCheck::from_value(result_of(answer)).expect("a check");
    assert_eq!(check.phone_number.as_deref(), Some(CHANGED));
}

#[tokio::test(start_paused = true)]
async fn leaves_the_number_as_it_is_for_a_message_that_is_not_looked_at() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    computer.connects().await;
    settle_all(&computer, 1..60).await;
    let sam = computer.signal.contact(account(100));
    let numbers_of_sam = || {
        let store = computer.base.store();
        let link = store.link().expect("read").expect("linked").number;
        let waiting = store.pending_senders(link).expect("read").into_iter();
        let sam = waiting.filter(|entry| entry.account == account(100));
        sam.map(|entry| entry.phone_number.map(|number| number.as_str().to_owned()))
            .collect::<Vec<_>>()
    };
    let deliver = async |envelope: Vec<u8>| {
        let before = computer.signal.acknowledged();
        computer.signal.send(&envelope);
        within(Duration::from_secs(5), || {
            computer.signal.acknowledged() > before
        })
        .await;
    };

    // The 60th stranger of the minute is looked at, and the 61st message is not.
    deliver(sam.sealed_message_with_number(SHARED)).await;
    deliver(sam.sealed_message()).await;
    daemon.stop().await;
    assert_eq!(numbers_of_sam(), [Some(SHARED.to_owned())]);

    let daemon = computer.start_daemon();
    computer.connects().await;
    deliver(sam.sealed_message()).await;
    daemon.stop().await;
    assert_eq!(numbers_of_sam(), [None]);
}
