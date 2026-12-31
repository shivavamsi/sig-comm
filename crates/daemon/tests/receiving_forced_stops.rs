//! A message is saved, or counted as discarded, before Signal may forget it, whatever stops,
//! fails or floods the daemon. Only a standalone text from a contact becomes an event.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, SystemTime};

use sig_comm_core::account::{NewLink, RecordKind};
use sig_comm_core::admission::DiscardReason;
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::health::Warnings;
use sig_comm_core::limits::{Collection, MAXIMUM_ENVELOPE_BYTES, MAXIMUM_PENDING_ENVELOPES};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::signal_service::{Envelope, LinkCode, SignalService};
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact, IDENTITY_BYTES};
use sig_comm_daemon::state::{DaemonState, StateCommand, TrustCommand, Verdict};
use sig_comm_daemon::state_thread::Worker;
use sig_comm_platform::awake_time::SystemClock;
use sig_comm_signal::simulation::messages::{Carried, Flag, Other, Written, other, sent_by_phone};
use sig_comm_signal::simulation::{SimulatedContact, SimulatedSignal};
use sig_comm_store::{Purpose, Store};
use support::connection::{Computer, ConnectionDaemon, within};
use support::{
    APP_WITH_ALEX, Base, FIRST_ACCOUNT, FakeHost, app_with_alex_and, fill_new_work, linked_to,
    report, run_again,
};
use tokio::sync::oneshot;
use tokio::time::sleep;

const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const SAM: AccountId = AccountId::from_bytes([0x5a; 16]);
const APPROVAL: ApprovalId = ApprovalId::from_bytes([0x3c; 16]);
const SECRET: &str = "SECRET-never-kept";
const PAUSED: &str = "Receiving is paused";
const A_WHILE: Duration = Duration::from_secs(30);
/// More than the rolling minute.
const A_MINUTE_LATER: Duration = Duration::from_secs(61);
const EVENT_LIMIT: u32 = 500;

fn account(number: u16) -> AccountId {
    let mut bytes = [0xc0; 16];
    bytes[14..].copy_from_slice(&number.to_be_bytes());
    AccountId::from_bytes(bytes)
}

fn link_of(store: &Store) -> LinkNumber {
    store.link().expect("read").expect("linked").number
}

fn approve(store: &mut Store, who: &SimulatedContact, name: &str) {
    let contact = Contact {
        approval: APPROVAL,
        account: who.account(),
        name: Name::parse(name).expect("a name"),
        identity: who.identity(),
    };
    store.approve(link_of(store), &contact).expect("approved");
}

fn counted(store: &Store) -> Vec<(DiscardReason, u64)> {
    store
        .discards()
        .expect("read")
        .into_iter()
        .map(|discard| (discard.reason, discard.count))
        .collect()
}

fn records(store: &Store, collection: Collection) -> usize {
    store
        .read(|transaction| transaction.count_records(collection))
        .expect("counted")
}

/// What the daemon saved, read once it has stopped.
struct Saved {
    events: Vec<IncomingEvent>,
    discards: Vec<(DiscardReason, u64)>,
    alex_timer: Option<ChatTimer>,
    is_alex_suspended: bool,
    pending: Vec<AccountId>,
}

impl Saved {
    fn in_store(store: &Store) -> Self {
        let link = link_of(store);
        Self {
            events: store.waiting_events(link).expect("read"),
            discards: counted(store),
            alex_timer: store.chat_timer(link, ALEX).expect("read"),
            is_alex_suspended: store.is_suspended(FIRST_ACCOUNT, ALEX).expect("read"),
            pending: store
                .pending_senders(link)
                .expect("read")
                .into_iter()
                .map(|sender| sender.account)
                .collect(),
        }
    }

    fn texts(&self) -> Vec<&str> {
        self.events
            .iter()
            .map(|event| event.text.as_str())
            .collect()
    }
}

/// The link that scanning our code and registering leaves, with the keys made for it.
async fn registered(signal: &SimulatedSignal) -> NewLink {
    let mut code = signal.offer_link().await.expect("a code");
    signal.phone_scans(FIRST_ACCOUNT, "+14155550123");
    let scan = code.scanned().await.expect("scanned");
    signal.register(scan).await.expect("registered")
}

/// A linked daemon that has uploaded its keys, and Alex, a contact who writes to it.
struct Gateway {
    computer: Computer,
    daemon: Option<ConnectionDaemon>,
    alex: SimulatedContact,
}

impl Gateway {
    async fn new() -> Self {
        Self::with("").await
    }

    async fn with(settings: &str) -> Self {
        let computer = Computer::unlinked();
        computer
            .base
            .write_settings(&format!("{settings}{APP_WITH_ALEX}"));
        let link = registered(&computer.signal).await;
        computer
            .base
            .store()
            .activate(&link, computer.clock.true_time())
            .expect("linked");
        let alex = computer.signal.contact(ALEX);
        approve(&mut computer.base.store(), &alex, "alex");
        let mut gateway = Self {
            computer,
            daemon: None,
            alex,
        };
        gateway.start().await;
        gateway
            .alex
            .start_session(FIRST_ACCOUNT, OurIdentity::Account);
        gateway
    }

    async fn start(&mut self) {
        self.daemon = Some(self.computer.start_listening());
        self.computer.connects().await;
        let signal = &self.computer.signal;
        within(A_WHILE, || {
            !signal.held_keys(OurIdentity::Phone).one_time.is_empty()
        })
        .await;
    }

    /// Stops the daemon and opens its data.
    async fn stop(&mut self) -> Store {
        self.daemon.take().expect("running").stop().await;
        self.computer.base.store()
    }

    async fn restart(&mut self) {
        drop(self.stop().await);
        self.start().await;
    }

    async fn saved(&mut self) -> Saved {
        Saved::in_store(&self.stop().await)
    }

    async fn befriend(&mut self, account: AccountId, name: &str) -> SimulatedContact {
        let mut friend = self.computer.signal.contact(account);
        approve(&mut self.stop().await, &friend, name);
        self.computer.base.write_settings(&app_with_alex_and(name));
        self.start().await;
        friend.start_session(FIRST_ACCOUNT, OurIdentity::Account);
        friend
    }

    fn state(&self) -> &support::connection::Direct {
        &self.daemon.as_ref().expect("running").state
    }

    fn untrust(&self, name: &str) {
        let (reply, mut answer) = oneshot::channel();
        let name = Name::parse(name).expect("a name");
        self.state()
            .handle(StateCommand::Trust(TrustCommand::Untrust(name, reply)));
        answer.try_recv().expect("answered").expect("removed");
    }

    fn reload(&self) {
        let (reply, mut answer) = oneshot::channel();
        self.state().handle(StateCommand::Reload(Vec::new(), reply));
        answer.try_recv().expect("answered").expect("reloaded");
    }

    fn is_paused(&self) -> bool {
        self.state()
            .report()
            .warnings
            .iter()
            .any(|warning| warning.starts_with(PAUSED))
    }

    /// Delivers and waits until the daemon has dealt with it for good.
    async fn settles(&self, envelope: &[u8]) {
        let signal = &self.computer.signal;
        let before = signal.acknowledged();
        signal.send(envelope);
        within(A_WHILE, || signal.acknowledged() > before).await;
    }

    /// What the state says the moment it sees `envelope`.
    fn verdict_on(&self, envelope: Envelope, arrived: SystemTime) -> Verdict {
        let (reply, mut verdict) = oneshot::channel();
        self.state().handle(StateCommand::Incoming {
            link: LinkNumber::saved(1),
            envelope,
            arrived,
            reply,
        });
        verdict.try_recv().expect("a verdict")
    }

    /// Delivers and checks that Signal is left holding it.
    async fn holds(&self, envelope: &[u8]) {
        let before = self.computer.signal.acknowledged();
        self.computer.signal.send(envelope);
        sleep(A_WHILE).await;
        assert_eq!(self.computer.signal.acknowledged(), before);
    }
}

#[tokio::test(start_paused = true)]
async fn saves_a_trusted_text_before_signal_may_forget_it() {
    let mut gateway = Gateway::new().await;
    let message = gateway.alex.writes(&Written::text("dinner at eight?"));
    let sent = gateway.computer.clock.true_time();

    gateway.settles(&message).await;
    let saved = gateway.saved().await;

    let [event] = saved.events.as_slice() else {
        panic!("not one event: {:?}", saved.events);
    };
    assert_eq!(event.text.as_str(), "dinner at eight?");
    assert_eq!((event.sender, event.approval), (ALEX, APPROVAL));
    assert!(event.sent_at.is_some());
    assert!(event.received_at >= sent);
    assert_eq!(saved.discards.len(), 0);
}

#[tokio::test(start_paused = true)]
async fn takes_a_message_whose_sender_is_not_sealed() {
    let mut gateway = Gateway::new().await;
    let message = gateway.alex.writes_openly(&Written::text("in the open"));

    gateway.settles(&message).await;

    assert_eq!(gateway.saved().await.texts(), ["in the open"]);
}

#[tokio::test(start_paused = true)]
async fn makes_one_event_of_a_message_delivered_again_and_again() {
    let mut gateway = Gateway::new().await;
    gateway.computer.signal.lose_acknowledgements(true);
    let message = gateway.alex.writes(&Written::text("once"));
    gateway.computer.signal.send(&message);
    let signal = gateway.computer.signal.clone();
    within(A_WHILE, || signal.delivered() >= 1).await;
    sleep(Duration::from_secs(1)).await;
    let first = gateway.saved().await.events;
    gateway.start().await;
    for _ in 0..10 {
        let before = signal.delivered();
        gateway.restart().await;
        within(A_WHILE, || signal.delivered() > before).await;
    }

    signal.lose_acknowledgements(false);
    let before = signal.acknowledged();
    gateway.restart().await;
    within(A_WHILE, || signal.acknowledged() > before).await;
    let saved = gateway.saved().await;

    assert_eq!(first.len(), 1);
    assert_eq!(saved.events, first);
    assert_eq!(saved.discards.len(), 0);
}

#[tokio::test(start_paused = true)]
async fn lists_nobody_for_a_delivery_that_was_handled_before_its_sender_was_removed() {
    let mut gateway = Gateway::new().await;
    let signal = gateway.computer.signal.clone();
    signal.lose_acknowledgements(true);
    signal.send(&gateway.alex.writes(&Written::text("once")));
    within(A_WHILE, || signal.delivered() >= 1).await;
    sleep(Duration::from_secs(1)).await;

    gateway.untrust("alex");
    signal.lose_acknowledgements(false);
    gateway.restart().await;
    within(A_WHILE, || signal.acknowledged() == 1).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.pending, []);
    assert_eq!(saved.events.len(), 0);
    assert_eq!(saved.discards, [(DiscardReason::Withdrawn, 1)]);
}

/// Removes what recognizes the one delivery whose event waits, as eviction would once an app has
/// taken the event.
fn forget_delivery(store: &mut Store) {
    let link = link_of(store);
    let waiting = store.waiting_events(link).expect("read");
    let [event] = waiting.as_slice() else {
        panic!("not one event: {waiting:?}");
    };
    let key = link.key(event.server_id.bytes());
    store
        .write(Purpose::Completion, |transaction| {
            transaction.delete_record(Collection::DuplicateRecords, &key)?;
            transaction.delete_record(Collection::IncomingIndex, &key)
        })
        .expect("removed");
}

#[tokio::test(start_paused = true)]
async fn counts_nothing_for_a_repeat_that_only_the_session_still_recognizes() {
    let mut gateway = Gateway::new().await;
    let signal = gateway.computer.signal.clone();
    signal.lose_acknowledgements(true);
    signal.send(&gateway.alex.writes(&Written::text("once")));
    within(A_WHILE, || signal.delivered() >= 1).await;
    sleep(Duration::from_secs(1)).await;
    forget_delivery(&mut gateway.stop().await);

    signal.lose_acknowledgements(false);
    gateway.start().await;
    within(A_WHILE, || signal.acknowledged() == 1).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.texts(), ["once"]);
    assert_eq!(saved.discards, []);
}

#[tokio::test(start_paused = true)]
async fn holds_a_message_while_our_own_keys_cannot_be_read() {
    let mut gateway = Gateway::new().await;
    let mut store = gateway.stop().await;
    let kind = RecordKind::AccountRegistrationId.stored_code();
    let key = link_of(&store).key(&[kind, 0, 0, 0, 0]);
    store
        .write(Purpose::Completion, |transaction| {
            transaction.delete_record(Collection::ProtocolRecords, &key)
        })
        .expect("removed");
    drop(store);
    gateway.start().await;
    let message = gateway.alex.writes(&Written::text("our fault, not alex's"));

    gateway.holds(&message).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.events.len(), 0);
    assert_eq!(saved.discards, []);
}

#[tokio::test(start_paused = true)]
async fn holds_a_message_while_storage_is_full_and_saves_it_once_there_is_room() {
    let mut gateway = Gateway::with("data_budget_mb = 7\n").await;
    fill_new_work(&mut gateway.stop().await);
    gateway.start().await;
    let long = "x".repeat(60_000);
    let message = gateway.alex.writes(&Written::text(&long));

    gateway.holds(&message).await;
    gateway
        .computer
        .base
        .write_settings(&format!("data_budget_mb = 20\n{APP_WITH_ALEX}"));
    gateway.reload();
    let signal = &gateway.computer.signal;
    within(A_WHILE, || signal.acknowledged() > 0).await;

    assert_eq!(gateway.saved().await.texts(), [long.as_str()]);
}

#[tokio::test(start_paused = true)]
async fn discards_what_waited_for_room_when_its_sender_has_been_removed_since() {
    let mut gateway = Gateway::with("data_budget_mb = 7\n").await;
    fill_new_work(&mut gateway.stop().await);
    gateway.start().await;
    let message = gateway.alex.writes(&Written::text(&"x".repeat(60_000)));
    gateway.holds(&message).await;

    gateway.untrust("alex");
    let signal = &gateway.computer.signal;
    within(A_WHILE, || signal.acknowledged() > 0).await;

    assert_eq!(gateway.saved().await.events.len(), 0);
}

fn waiting_event(number: u32, sender: AccountId) -> IncomingEvent {
    let mut id = [0xee; 16];
    id[12..].copy_from_slice(&number.to_be_bytes());
    IncomingEvent {
        id: EventId::from_bytes(id),
        server_id: ServerId::from_bytes(id),
        sender,
        chat: sender.into(),
        approval: APPROVAL,
        assignment: None,
        sent_at: None,
        received_at: SystemTime::UNIX_EPOCH,
        text: TextMessage::new("waiting".to_owned()).expect("a text"),
    }
}

/// Fills the events that may wait with those of `sender`.
fn fill_with_events(store: &mut Store, sender: AccountId) {
    let link = link_of(store);
    for first in (0..EVENT_LIMIT).step_by(40) {
        store
            .take_in(link, |change| {
                (first..EVENT_LIMIT.min(first + 40))
                    .try_for_each(|number| change.save_event(&waiting_event(number, sender)))
            })
            .expect("stored")
            .expect("saved");
    }
}

/// Alex, with Sam's events taking every place.
async fn without_a_place_for_events() -> Gateway {
    let mut gateway = Gateway::with("sender_messages_per_minute = 1000\n").await;
    let sam = gateway.computer.signal.contact(SAM);
    let mut store = gateway.stop().await;
    approve(&mut store, &sam, "sam");
    fill_with_events(&mut store, SAM);
    drop(store);
    gateway.start().await;
    gateway
}

#[tokio::test(start_paused = true)]
async fn pauses_while_500_messages_wait_and_goes_on_in_order_once_there_is_room() {
    let mut gateway = without_a_place_for_events().await;
    let texts: Vec<String> = (0..80).map(|number| number.to_string()).collect();
    let signal = gateway.computer.signal.clone();
    let (delivered, acknowledged) = (signal.delivered(), signal.acknowledged());

    for text in &texts {
        signal.send(&gateway.alex.writes(&Written::text(text)));
    }
    sleep(A_WHILE).await;

    assert_eq!(signal.acknowledged(), acknowledged);
    assert!(signal.delivered() - delivered <= MAXIMUM_PENDING_ENVELOPES);
    assert!(gateway.is_paused());

    gateway.untrust("sam");
    within(A_WHILE, || {
        signal.acknowledged() == acknowledged + texts.len()
    })
    .await;

    assert!(!gateway.is_paused());
    let saved = gateway.saved().await;
    assert_eq!(saved.texts(), texts);
    assert_eq!(saved.discards, [(DiscardReason::Withdrawn, 500)]);
}

#[tokio::test(start_paused = true)]
async fn goes_on_with_what_needs_no_room_while_texts_wait() {
    let mut gateway = without_a_place_for_events().await;
    let text = gateway.alex.writes(&Written::text("waiting"));
    gateway.holds(&text).await;
    let signal = gateway.computer.signal.clone();
    let before = signal.acknowledged();

    let reaction = Written::text("x").with(Carried::Reaction);
    let reaction = gateway.alex.writes(&reaction);
    gateway.settles(&reaction).await;
    assert_eq!(signal.acknowledged(), before + 1);
    gateway.untrust("sam");
    within(A_WHILE, || signal.acknowledged() == before + 2).await;
    let saved = gateway.saved().await;

    // The session takes the two in the other order.
    assert_eq!(saved.texts(), ["waiting"]);
    assert_eq!(
        saved.discards,
        [
            (DiscardReason::Unsupported, 1),
            (DiscardReason::Withdrawn, 500)
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn judges_what_waited_again_as_a_strangers_once_its_sender_is_removed() {
    let mut gateway = without_a_place_for_events().await;
    let message = gateway.alex.writes(&Written::text("from alex"));
    gateway.holds(&message).await;
    let signal = gateway.computer.signal.clone();
    let before = signal.acknowledged();

    gateway.untrust("alex");
    within(A_WHILE, || signal.acknowledged() > before).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.pending, [ALEX]);
    assert!(saved.events.iter().all(|event| event.sender == SAM));
}

#[tokio::test(start_paused = true)]
async fn lets_go_of_what_it_holds_with_the_connection_so_that_the_next_one_has_room() {
    let mut gateway = without_a_place_for_events().await;
    let signal = gateway.computer.signal.clone();
    let (delivered, acknowledged) = (signal.delivered(), signal.acknowledged());
    let held = MAXIMUM_PENDING_ENVELOPES - 1;
    for number in 0..3 * MAXIMUM_PENDING_ENVELOPES {
        signal.send(&gateway.alex.writes(&Written::text(&number.to_string())));
    }
    sleep(A_WHILE).await;
    assert_eq!(signal.delivered() - delivered, held);

    signal.delay_connections(A_WHILE);
    signal.drop_connection();
    within(A_WHILE, || !gateway.is_paused()).await;
    within(2 * A_WHILE, || signal.delivered() - delivered == 2 * held).await;
    within(A_WHILE, || gateway.is_paused()).await;

    assert_eq!(signal.acknowledged(), acknowledged);
    drop(gateway.stop().await);
}

#[tokio::test(start_paused = true)]
async fn reports_the_pause_when_what_waits_takes_too_much_room() {
    let gateway = without_a_place_for_events().await;
    let large = "x".repeat(60_000);
    let signal = gateway.computer.signal.clone();
    let mut alex = gateway.alex;
    let daemon = gateway.daemon.expect("running");

    signal.send(&alex.writes(&Written::text(&large)));
    sleep(A_WHILE).await;
    let is_paused = |warnings: Vec<String>| warnings.iter().any(|line| line.starts_with(PAUSED));
    assert!(
        !is_paused(daemon.state.report().warnings),
        "one is not many"
    );
    for _ in 0..20 {
        signal.send(&alex.writes(&Written::text(&large)));
    }
    sleep(A_WHILE).await;

    assert!(is_paused(daemon.state.report().warnings));
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn serves_a_contact_through_a_flood_of_strangers_and_of_their_own_messages() {
    let mut gateway = Gateway::new().await;
    let signal = gateway.computer.signal.clone();
    let before = signal.acknowledged();

    for number in 0..150_u16 {
        signal.send(&signal.contact(account(number)).first_message());
        if number % 6 == 0 {
            let text = number.to_string();
            signal.send(&gateway.alex.writes(&Written::text(&text)));
        }
    }
    within(A_WHILE, || signal.acknowledged() == before + 175).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.events.len(), 20);
    assert_eq!(saved.discards, [(DiscardReason::RateLimited, 5)]);
    assert!(saved.pending.len() <= 100);
}

#[tokio::test(start_paused = true)]
async fn accepts_20_messages_a_minute_from_each_sender_and_counts_the_rest() {
    let mut gateway = Gateway::new().await;
    let mut sam = gateway.befriend(SAM, "sam").await;

    for number in 0..25 {
        let message = gateway.alex.writes(&Written::text(&number.to_string()));
        gateway.settles(&message).await;
    }
    gateway
        .settles(&sam.writes(&Written::text("from sam")))
        .await;
    sleep(A_MINUTE_LATER).await;
    let later = gateway.alex.writes(&Written::text("later"));
    gateway.settles(&later).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.events.len(), 22);
    assert_eq!(saved.texts()[19..], ["19", "from sam", "later"]);
    assert_eq!(saved.discards, [(DiscardReason::RateLimited, 5)]);
}

#[tokio::test(start_paused = true)]
async fn counts_a_message_once_towards_the_limit_the_administrator_set() {
    let mut gateway = Gateway::with("sender_messages_per_minute = 2\n").await;
    let signal = gateway.computer.signal.clone();
    signal.lose_acknowledgements(true);
    signal.send(&gateway.alex.writes(&Written::text("first")));
    for _ in 0..3 {
        sleep(Duration::from_secs(1)).await;
        gateway.restart().await;
    }
    signal.lose_acknowledgements(false);
    gateway.restart().await;
    within(A_WHILE, || signal.acknowledged() == 1).await;

    for text in ["second", "third"] {
        let message = gateway.alex.writes(&Written::text(text));
        gateway.settles(&message).await;
    }
    let saved = gateway.saved().await;

    assert_eq!(saved.texts(), ["first", "second"]);
    assert_eq!(saved.discards, [(DiscardReason::RateLimited, 1)]);
}

#[tokio::test(start_paused = true)]
async fn accepts_a_text_of_65536_bytes_and_not_one_more() {
    let mut gateway = Gateway::new().await;
    let largest = "é".repeat(32_768);

    for text in [largest.clone(), format!("{largest}x")] {
        let message = gateway.alex.writes(&Written::text(&text));
        gateway.settles(&message).await;
    }
    let saved = gateway.saved().await;

    assert_eq!(saved.texts(), [largest.as_str()]);
    assert_eq!(saved.discards, [(DiscardReason::TextTooLarge, 1)]);
}

#[tokio::test(start_paused = true)]
async fn makes_no_event_of_anything_but_a_standalone_text() {
    let mut gateway = Gateway::new().await;
    let unsupported = [
        Carried::File,
        Carried::Reaction,
        Carried::Deletion,
        Carried::AdminDeletion,
        Carried::Sticker,
        Carried::Payment,
        Carried::SharedContact,
        Carried::GroupCall,
        Carried::GiftBadge,
        Carried::NewPoll,
        Carried::PollVote,
        Carried::PollEnd,
        Carried::Pin,
        Carried::Unpin,
        Carried::StoryReply,
        Carried::ViewOnce,
    ];
    let text = || Written::text(SECRET);
    let written = unsupported
        .map(|carried| text().with(carried))
        .into_iter()
        .chain([
            text().with(Carried::RestOfTheText),
            text().timer(60, 2),
            text().in_group(sig_comm_core::group::GroupKey::from_bytes([7; 32]), 0),
            text().requiring(9),
            Written::empty().flagged(Flag::EndSession),
            Written::empty().flagged(Flag::ProfileKeyUpdate),
            Written::empty().timer(0, 3).flagged(Flag::TimerUpdate),
        ]);
    let others = [
        Other::Receipt,
        Other::Typing,
        Other::Call,
        Other::Story,
        Other::Edit,
        Other::Padding,
        Other::RetryRequest,
        Other::SenderKey,
        Other::PhoneNumberSignature,
        Other::Nothing,
        Other::SyncedContacts,
    ];

    for message in written {
        let envelope = gateway.alex.writes(&message);
        gateway.settles(&envelope).await;
    }
    for kind in others {
        let envelope = gateway.alex.seals(|_sent| other(kind));
        gateway.settles(&envelope).await;
    }
    let to_a_group = gateway.alex.writes_to_a_group();
    gateway.settles(&to_a_group).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.events.len(), 0);
    assert_eq!(
        saved.discards,
        [
            (DiscardReason::LongText, 1),
            (DiscardReason::Disappearing, 1),
            (DiscardReason::Unsupported, 21),
            // A group message with a key nobody gave.
            (DiscardReason::Unreadable, 1),
            (DiscardReason::GroupNotApproved, 1)
        ]
    );
    let folder = gateway.computer.base.layout().data_folder();
    for file in fs::read_dir(folder).expect("readable") {
        let content = fs::read(file.expect("an entry").path()).expect("readable");
        let marker = SECRET.as_bytes();
        assert!(!content.windows(marker.len()).any(|part| part == marker));
    }
}

#[tokio::test(start_paused = true)]
async fn delivers_a_text_that_quotes_previews_mentions_or_is_forwarded() {
    let mut gateway = Gateway::new().await;
    let text = || Written::text("plain text all the same");
    let decorated = [
        text().with(Carried::Quote),
        text().with(Carried::LinkPreview),
        text().with(Carried::Mention),
        text().flagged(Flag::Forwarded),
    ];

    for message in decorated {
        let envelope = gateway.alex.writes(&message);
        gateway.settles(&envelope).await;
    }

    assert_eq!(gateway.saved().await.events.len(), 4);
}

#[tokio::test(start_paused = true)]
async fn learns_the_timer_of_a_chat_and_never_goes_back() {
    let mut gateway = Gateway::new().await;
    let mut phone = gateway.computer.signal.own_phone(FIRST_ACCOUNT);
    phone.start_session(FIRST_ACCOUNT, OurIdentity::Account);
    let timer = |seconds, version| Some(ChatTimer { seconds, version });

    let gone_soon = gateway
        .alex
        .writes(&Written::text("gone soon").timer(3_600, 2));
    gateway.settles(&gone_soon).await;
    assert_eq!(gateway.saved().await.alex_timer, timer(3_600, 2));
    gateway.start().await;

    let older = Written::empty().timer(60, 1).flagged(Flag::TimerUpdate);
    let older = gateway.alex.writes(&older);
    gateway.settles(&older).await;
    assert_eq!(gateway.saved().await.alex_timer, timer(3_600, 2));
    gateway.start().await;

    let off = Written::empty().timer(0, 3).flagged(Flag::TimerUpdate);
    let from_the_phone = phone.seals(|sent| sent_by_phone(ALEX, &off, sent));
    gateway.settles(&from_the_phone).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.alex_timer, timer(0, 3));
    assert_eq!(saved.events.len(), 0);
}

/// The account's phone, and the copy it sends of what it wrote to alex.
fn copy_from_the_phone(gateway: &Gateway, text: &str) -> Vec<u8> {
    let mut phone = gateway.computer.signal.own_phone(FIRST_ACCOUNT);
    phone.start_session(FIRST_ACCOUNT, OurIdentity::Account);
    let written = Written::text(text);
    phone.seals(|sent| sent_by_phone(ALEX, &written, sent))
}

#[tokio::test(start_paused = true)]
async fn keeps_one_event_of_the_owners_text_however_often_it_is_delivered() {
    let mut gateway = Gateway::new().await;
    gateway.computer.signal.lose_acknowledgements(true);
    let copy = copy_from_the_phone(&gateway, "see you there");
    gateway.computer.signal.send(&copy);
    let signal = gateway.computer.signal.clone();
    within(A_WHILE, || signal.delivered() >= 1).await;
    sleep(Duration::from_secs(1)).await;
    let first = gateway.saved().await.events;

    signal.lose_acknowledgements(false);
    let before = signal.acknowledged();
    gateway.start().await;
    within(A_WHILE, || signal.acknowledged() > before).await;
    let saved = gateway.saved().await;

    let [event] = first.as_slice() else {
        panic!("one event: {first:?}");
    };
    assert_eq!((event.sender, event.chat), (FIRST_ACCOUNT, ALEX.into()));
    assert_eq!(saved.events, first);
    assert_eq!(saved.discards, []);
}

#[tokio::test(start_paused = true)]
async fn holds_the_owners_text_while_storage_is_full_and_saves_it_once_there_is_room() {
    let mut gateway = Gateway::with("data_budget_mb = 7\n").await;
    fill_new_work(&mut gateway.stop().await);
    gateway.start().await;
    let long = "x".repeat(60_000);
    let copy = copy_from_the_phone(&gateway, &long);

    gateway.holds(&copy).await;
    gateway
        .computer
        .base
        .write_settings(&format!("data_budget_mb = 20\n{APP_WITH_ALEX}"));
    gateway.reload();
    let signal = &gateway.computer.signal;
    within(A_WHILE, || signal.acknowledged() > 0).await;

    assert_eq!(gateway.saved().await.texts(), [long.as_str()]);
}

#[tokio::test(start_paused = true)]
async fn reads_what_is_written_to_the_phone_number_identity_and_nothing_to_anothers() {
    let mut gateway = Gateway::new().await;
    gateway
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Phone);
    let by_number = gateway.alex.writes(&Written::text("got your number"));
    gateway.settles(&by_number).await;

    gateway.alex.start_session(SAM, OurIdentity::Phone);
    let misaddressed = gateway.alex.writes(&Written::text("not for us"));
    gateway.settles(&misaddressed).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.texts(), ["got your number"]);
    assert_eq!(saved.discards, [(DiscardReason::Unreadable, 1)]);
}

#[tokio::test(start_paused = true)]
async fn takes_a_request_to_send_again_as_housekeeping() {
    let mut gateway = Gateway::new().await;
    let request = gateway.alex.asks_for_a_resend();

    gateway.settles(&request).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.events.len(), 0);
    assert_eq!(saved.discards, []);
}

#[tokio::test(start_paused = true)]
async fn counts_what_cannot_be_read_and_serves_the_next_message() {
    let mut gateway = Gateway::new().await;
    let too_large = vec![1; MAXIMUM_ENVELOPE_BYTES + 1];
    let without_a_session = gateway.alex.later_message();

    for envelope in [
        b"not an envelope".to_vec(),
        too_large,
        without_a_session,
        gateway.alex.decryption_error(),
    ] {
        gateway.settles(&envelope).await;
    }
    let next = gateway.alex.writes(&Written::text("still here"));
    gateway.settles(&next).await;
    let saved = gateway.saved().await;

    assert_eq!(saved.texts(), ["still here"]);
    assert_eq!(saved.discards, [(DiscardReason::Unreadable, 4)]);
}

#[tokio::test(start_paused = true)]
async fn lets_signal_forget_at_once_what_cannot_be_read() {
    let gateway = Gateway::new().await;
    let arrived = gateway.computer.clock.true_time();
    let unreadable = Envelope::new(gateway.alex.later_message(), arrived, || Ok(()), ());

    let verdict = gateway.verdict_on(unreadable, arrived);

    assert!(matches!(verdict, Verdict::Acknowledge(_)), "{verdict:?}");
}

#[tokio::test(start_paused = true)]
async fn suspends_a_contact_who_writes_with_a_new_identity_and_discards_what_waited() {
    let mut gateway = Gateway::new().await;
    let before = gateway.alex.writes(&Written::text("before"));
    gateway.settles(&before).await;
    gateway.alex.change_identity();
    gateway
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);

    for text in ["after", "and again"] {
        let message = gateway.alex.writes(&Written::text(text));
        gateway.settles(&message).await;
    }
    let saved = gateway.saved().await;

    assert!(saved.is_alex_suspended);
    assert_eq!(saved.events.len(), 0);
    assert_eq!(saved.discards, [(DiscardReason::Withdrawn, 3)]);
}

#[tokio::test(start_paused = true)]
async fn discards_at_start_what_a_removed_contact_left_waiting() {
    let mut gateway = Gateway::new().await;
    let message = gateway.alex.writes(&Written::text("waiting"));
    gateway.settles(&message).await;
    let mut store = gateway.stop().await;
    // As a stop between the removal and the discarding would leave it.
    let key = link_of(&store).key(ALEX.bytes());
    store
        .write(Purpose::Completion, |transaction| {
            transaction.delete_record(Collection::Contacts, &key)
        })
        .expect("removed");
    drop(store);

    gateway.start().await;
    let saved = gateway.saved().await;

    assert_eq!(saved.events.len(), 0);
    assert_eq!(saved.discards, [(DiscardReason::Withdrawn, 1)]);
}

#[tokio::test(start_paused = true)]
async fn retires_events_duplicate_records_and_timers_with_their_link() {
    let mut gateway = Gateway::new().await;
    for message in [
        Written::text("kept until the relink"),
        Written::text("gone soon").timer(60, 2),
    ] {
        let envelope = gateway.alex.writes(&message);
        gateway.settles(&envelope).await;
    }
    let mut store = gateway.stop().await;
    assert_eq!(records(&store, Collection::DuplicateRecords), 2);

    store
        .activate(&linked_to(FIRST_ACCOUNT), SystemTime::now())
        .expect("linked again");

    for collection in [
        Collection::IncomingMessages,
        Collection::IncomingIndex,
        Collection::DuplicateRecords,
        Collection::DuplicateOrder,
        Collection::ChatTimers,
        Collection::SenderRates,
    ] {
        assert_eq!(records(&store, collection), 0, "{collection:?}");
    }
    assert_eq!(counted(&store), [(DiscardReason::Disappearing, 1)]);
}

#[tokio::test(start_paused = true)]
async fn survives_a_panic_while_it_takes_in_a_message_and_serves_the_next() {
    let mut gateway = Gateway::new().await;
    let stranger = gateway.computer.signal.contact(account(9));
    let is_acknowledged = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&is_acknowledged);
    let acknowledge = move || {
        seen.store(true, Ordering::Relaxed);
        Ok(())
    };
    let arrived = gateway.computer.clock.true_time();
    let envelope = Envelope::new(stranger.first_message(), arrived, acknowledge, ());

    gateway.computer.clock.panic_on_next_reading_of_awake();

    let Verdict::Acknowledge(envelope) = gateway.verdict_on(envelope, arrived) else {
        panic!("not to be forgotten");
    };
    assert_eq!(envelope.acknowledge(), Ok(()));
    assert!(is_acknowledged.load(Ordering::Relaxed));
    let next = gateway.alex.writes(&Written::text("still here"));
    gateway.settles(&next).await;
    let saved = gateway.saved().await;
    assert_eq!(saved.texts(), ["still here"]);
    assert_eq!(saved.discards, [(DiscardReason::InternalFault, 1)]);
}

const STOP_BASE: &str = "SIG_COMM_RECEIVE_FOLDER";
const STOP_PENDING: &str = "SIG_COMM_RECEIVE_PENDING";
const STOPS: u32 = 1_000;
const WORKERS: u32 = 8;
/// As many as a child is given at once, so that no worker fills the places for events.
const AT_ONCE: usize = 4;

/// Runs only in the processes started by the next test, which stops it at any moment.
#[test]
fn child_takes_in_messages_until_stopped() {
    let (Some(path), Ok(pending)) = (std::env::var_os(STOP_BASE), std::env::var(STOP_PENDING))
    else {
        return;
    };
    let base = Base::existing(path.into());
    let root = fs::read(base.path().join("root")).expect("a trust root");
    let root: [u8; IDENTITY_BYTES] = root.try_into().expect("a key");
    let mut state = DaemonState::start(
        base.layout(),
        Arc::new(FakeHost::default()),
        Arc::new(SystemClock::new()),
        Warnings::default(),
        vec![root],
    );
    let _listener = support::connection::listen(&mut state, 502, "terminal");
    for number in pending.split(',') {
        let content = fs::read(base.path().join(number)).expect("an envelope");
        let number: u64 = number.parse().expect("a number");
        // Far enough apart that no limit of a minute is met.
        let arrived = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000 + number * 61);
        report(&format!("taking {number}"));
        let (reply, mut verdict) = oneshot::channel();
        state.handle(StateCommand::Incoming {
            link: LinkNumber::saved(1),
            envelope: Envelope::new(content, arrived, || Ok(()), ()),
            arrived,
            reply,
        });
        if matches!(verdict.try_recv(), Ok(Verdict::Acknowledge(_))) {
            report(&format!("acknowledged {number}"));
        }
    }
}

fn start_child(base: &Path, pending: &[u32]) -> Child {
    let pending: Vec<String> = pending.iter().map(ToString::to_string).collect();
    run_again("child_takes_in_messages_until_stopped")
        .env(STOP_BASE, base)
        .env(STOP_PENDING, pending.join(","))
        .stdout(Stdio::piped())
        .spawn()
        .expect("the child starts")
}

/// Stops a child while it takes messages in, or just after it has acknowledged one, and returns
/// those it acknowledged.
fn stop_during_receiving(base: &Path, pending: &[u32], stop: u32) -> Vec<u32> {
    let chosen = pending[usize::try_from(stop % 3)
        .expect("small")
        .min(pending.len() - 1)];
    let (wanted, delay) = if stop.is_multiple_of(2) {
        let delay = Duration::from_micros(u64::from(stop * 37 % 4_000));
        (format!("taking {chosen}"), delay)
    } else {
        (format!("acknowledged {chosen}"), Duration::ZERO)
    };
    let mut child = start_child(base, pending);
    let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
    let mut acknowledged = Vec::new();
    let mut record = |line: &str| {
        if let Some(number) = line.strip_prefix("acknowledged ") {
            acknowledged.push(number.parse().expect("a number"));
        }
    };
    let mut reached = false;
    for line in lines.by_ref() {
        let line = line.expect("readable");
        record(&line);
        if line == wanted {
            reached = true;
            break;
        }
    }
    assert!(reached, "the child ended before {wanted}");
    thread::sleep(delay);
    child.kill().expect("stopped");
    child.wait().expect("ended");
    for line in lines {
        record(&line.expect("readable"));
    }
    acknowledged
}

/// A linked daemon's data with a contact's `count` messages to it, not yet delivered.
fn messages_waiting(count: u32) -> Base {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        let mut gateway = Gateway::new().await;
        drop(gateway.stop().await);
        let base = gateway.computer.base.path();
        let roots = gateway.computer.signal.trust_roots();
        fs::write(base.join("root"), roots[0]).expect("written");
        for number in 0..count {
            let text = number.to_string();
            let envelope = gateway.alex.writes(&Written::text(&text));
            fs::write(base.join(&text), envelope).expect("written");
        }
        gateway.computer.base
    })
}

/// Every event is of a message delivered once, and every acknowledged message has its event.
fn assert_one_event_each(base: &Base, acknowledged: &BTreeSet<u32>) -> usize {
    let store = base.store();
    let events = store.waiting_events(link_of(&store)).expect("read");
    let numbers: BTreeSet<u32> = events
        .iter()
        .map(|event| event.text.as_str().parse().expect("a number"))
        .collect();
    assert_eq!(numbers.len(), events.len(), "a message made two events");
    assert!(
        acknowledged.is_subset(&numbers),
        "lost: {:?}",
        acknowledged.difference(&numbers).collect::<Vec<_>>()
    );
    assert_eq!(counted(&store), []);
    events.len()
}

/// One worker's share of the stops, then the rest taken in without one.
fn stop_again_and_again(worker: u32) -> usize {
    let stops = STOPS / WORKERS;
    let count = stops * u32::try_from(AT_ONCE).expect("small");
    let base = messages_waiting(count);
    let mut pending: Vec<u32> = (0..count).collect();
    let mut acknowledged = BTreeSet::new();
    for stop in 0..stops {
        let window = &pending[..AT_ONCE.min(pending.len())];
        let done = stop_during_receiving(base.path(), window, stop + worker);
        acknowledged.extend(done);
        assert_one_event_each(&base, &acknowledged);
        pending.retain(|number| !acknowledged.contains(number));
    }
    let after_the_stops = acknowledged.len();
    let finished = start_child(base.path(), &pending)
        .wait_with_output()
        .expect("finished");
    let output = String::from_utf8_lossy(&finished.stdout);
    let done = output
        .lines()
        .filter_map(|line| line.strip_prefix("acknowledged "))
        .map(|number| number.parse::<u32>().expect("a number"));
    acknowledged.extend(done);
    assert_eq!(
        assert_one_event_each(&base, &acknowledged),
        acknowledged.len()
    );
    assert_eq!(acknowledged.len(), usize::try_from(count).expect("small"));
    after_the_stops
}

#[test]
fn loses_no_acknowledged_message_and_repeats_none_in_one_thousand_forced_stops() {
    let workers: Vec<_> = (0..WORKERS)
        .map(|worker| thread::spawn(move || stop_again_and_again(worker)))
        .collect();
    let during_the_stops: usize = workers
        .into_iter()
        .map(|worker| worker.join().expect("passed"))
        .sum();

    assert!(
        during_the_stops > 500,
        "too few were acknowledged between stops to prove anything: {during_the_stops}"
    );
}
