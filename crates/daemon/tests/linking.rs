#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sig_comm_contract::control::{Answer, Confirmation, Request, parse, to_line};
use sig_comm_contract::link::{LinkDetails, LinkResult, Retirement};
use sig_comm_contract::status::StatusReport;
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::formatting::Part;
use sig_comm_core::limits::{Collection, LINK_ATTEMPT_TIME_LIMIT, LINK_CODE_LIFETIME};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::send_state::{FailureReason, SendId, SendOutcome};
use sig_comm_core::signal_service::{ConnectFailure, LinkFailure};
use sig_comm_core::text_message::{EventId, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_daemon::control_socket::{
    ControlHandler, ControlLimits, Outcome, bind_control_socket, serve_control,
};
use sig_comm_daemon::link_session;
use sig_comm_daemon::state::StateCommand;
use sig_comm_signal::simulation::SimulatedSignal;
use sig_comm_store::{NewSend, Purpose, SendHold, Store};
use support::connection::{Computer, ConnectionDaemon, Direct, within};
use support::{Base, FIRST_ACCOUNT, FakeHost, RunningDaemon, linked_to};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};

const OTHER_ACCOUNT: AccountId = AccountId::from_bytes([0xb2; 16]);
const CONTACT: AccountId = AccountId::from_bytes([0xc3; 16]);
const NUMBER: &str = "+14155550123";
const WRITTEN_TO: AccountId = AccountId::from_bytes([0xd4; 16]);
const APPROVAL: ApprovalId = ApprovalId::from_bytes([3; 16]);

/// In the year 2096.
fn far_ahead() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(4_000_000_000)
}

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

struct LinkingHandler {
    signal: Arc<SimulatedSignal>,
    state: Direct,
}

impl ControlHandler for LinkingHandler {
    fn handle(&self, request: Request) -> impl Future<Output = Outcome> + Send {
        std::future::ready(self.outcome_of(&request))
    }
}

impl LinkingHandler {
    fn outcome_of(&self, request: &Request) -> Outcome {
        match request {
            Request::Status {} => Outcome::Answer(self.state.report().into_answer()),
            Request::Reload {} => Outcome::Answer(Answer::done()),
            Request::Link {} => {
                let signal = Arc::clone(&self.signal);
                let state = self.state.clone();
                Outcome::session(move |conversation| {
                    link_session::conduct(conversation, signal, state)
                })
            }
            other => Outcome::Answer(Answer::Refused {
                reason: format!("{other:?} is not part of linking"),
                next_step: String::new(),
            }),
        }
    }
}

/// The connection task and the administrator's socket, as the daemon runs them.
struct Daemon {
    connection: ConnectionDaemon,
    control: JoinHandle<()>,
    stop_control: watch::Sender<bool>,
}

fn start(computer: &Computer) -> Daemon {
    let connection = computer.start_daemon();
    let layout = computer.base.layout();
    fs::create_dir_all(layout.run_folder()).expect("run folder");
    let listener = bind_control_socket(&layout.control_socket()).expect("bound");
    let handler = Arc::new(LinkingHandler {
        signal: Arc::new(computer.signal.clone()),
        state: connection.state.clone(),
    });
    let (stop_control, stopping) = watch::channel(false);
    let control = tokio::spawn(serve_control(
        listener,
        Arc::<FakeHost>::clone(&computer.host),
        handler,
        ControlLimits::default(),
        stopping,
    ));
    Daemon {
        connection,
        control,
        stop_control,
    }
}

impl Daemon {
    fn report(&self) -> StatusReport {
        self.connection.state.report()
    }

    fn blocked_reasons(&self) -> String {
        let mut reasons = String::new();
        for problem in self.report().blocked {
            reasons.extend([&problem.reason, " ", &problem.next_step, "\n"]);
        }
        reasons
    }

    async fn stop(self) {
        let _already_stopped = self.stop_control.send(true);
        self.connection.stop().await;
        timeout(seconds(5), self.control)
            .await
            .expect("stopped within five seconds")
            .expect("the server did not fail");
    }

    /// Ends every task where it stands, as a killed process would.
    async fn crash(self) {
        self.control.abort();
        let _aborted = self.control.await;
        self.connection.crash().await;
        sleep(seconds(1)).await;
    }
}

/// The administrator's end of one `link` command.
struct Admin(BufReader<UnixStream>);

impl Admin {
    async fn link(computer: &Computer) -> Self {
        let socket = computer.base.layout().control_socket();
        let stream = UnixStream::connect(socket).await.expect("connected");
        let mut admin = Self(BufReader::new(stream));
        let request = Request::Link {};
        admin.send(to_line(&request)).await;
        admin
    }

    async fn send(&mut self, line: Vec<u8>) {
        self.0.get_mut().write_all(&line).await.expect("sent");
    }

    /// The next answer, or nothing once the daemon has closed the connection.
    async fn next(&mut self) -> Option<Answer> {
        let mut line = String::new();
        match self.0.read_line(&mut line).await {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(parse(line.trim_end().as_bytes()).expect("an answer")),
        }
    }

    async fn shown(&mut self) -> LinkDetails {
        match self.next().await {
            Some(Answer::Show { details }) => LinkDetails::from_value(details).expect("a stage"),
            other => panic!("nothing shown: {other:?}"),
        }
    }

    /// The code and the seconds left that are shown next.
    async fn code(&mut self) -> (String, u64) {
        match self.shown().await {
            LinkDetails::Scan { code, seconds_left } => (code, seconds_left),
            other => panic!("no code: {other:?}"),
        }
    }

    async fn asked(&mut self) -> (String, LinkDetails) {
        match self.next().await {
            Some(Answer::Confirm { token, details }) => {
                (token, LinkDetails::from_value(details).expect("a stage"))
            }
            other => panic!("no question: {other:?}"),
        }
    }

    async fn answer(&mut self, token: String, accepted: bool) {
        self.send(to_line(&Confirmation { token, accepted })).await;
    }

    /// The words of a refusal, and the end of the conversation.
    async fn refusal(&mut self) -> String {
        match self.next().await {
            Some(Answer::Refused { reason, next_step }) => {
                assert_eq!(self.next().await, None);
                format!("{reason} {next_step}")
            }
            other => panic!("not refused: {other:?}"),
        }
    }

    /// Scans the code on show and accepts the account.
    async fn scan_and_accept(&mut self, computer: &Computer, account: AccountId) {
        self.code().await;
        computer.signal.phone_scans(account, NUMBER);
        let (token, _details) = self.asked().await;
        self.answer(token, true).await;
        assert_eq!(self.shown().await, LinkDetails::Registering);
    }

    async fn linked(&mut self) -> LinkResult {
        match self.next().await {
            Some(Answer::Ok { result }) => LinkResult::from_value(result).expect("an account"),
            other => panic!("not linked: {other:?}"),
        }
    }
}

async fn link_first_account(computer: &Computer) {
    let mut admin = Admin::link(computer).await;
    admin.scan_and_accept(computer, FIRST_ACCOUNT).await;
    admin.linked().await;
}

fn nothing_retired() -> Retirement {
    Retirement {
        approvals: 0,
        waiting_events: 0,
        unfinished_sends: 0,
    }
}

/// Whether any file under `folder` holds `text`.
fn holds(folder: &Path, text: &str) -> bool {
    fs::read_dir(folder).expect("readable").any(|entry| {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            holds(&path, text)
        } else {
            fs::read(&path).is_ok_and(|bytes| {
                bytes
                    .windows(text.len())
                    .any(|window| window == text.as_bytes())
            })
        }
    })
}

#[tokio::test(start_paused = true)]
async fn links_only_once_the_administrator_confirms_the_account() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    sleep(Duration::from_mins(1)).await;
    assert!(
        computer.signal.attempts().is_empty(),
        "nothing to connect as"
    );
    assert!(daemon.blocked_reasons().contains("not linked"));

    let mut admin = Admin::link(&computer).await;
    let (code, seconds_left) = admin.code().await;
    assert!(code.starts_with("sgnl://linkdevice?"), "{code}");
    assert_eq!(seconds_left, LINK_ATTEMPT_TIME_LIMIT.as_secs());
    computer.signal.phone_scans(FIRST_ACCOUNT, NUMBER);
    let (token, details) = admin.asked().await;
    assert_eq!(
        details,
        LinkDetails::Account {
            phone_number: NUMBER.to_owned(),
            account_id: FIRST_ACCOUNT.to_string(),
            retirement: None,
        }
    );
    assert_eq!(computer.signal.registrations(), 0);
    assert!(daemon.blocked_reasons().contains("not linked"));

    admin.answer(token, true).await;
    assert_eq!(admin.shown().await, LinkDetails::Registering);
    let linked = admin.linked().await;
    assert_eq!(linked.account_id, FIRST_ACCOUNT.to_string());
    assert_eq!(linked.phone_number, NUMBER);
    assert_eq!(admin.next().await, None);

    within(seconds(1), || computer.signal.is_connected()).await;
    assert_eq!(daemon.report().blocked, []);
    assert_eq!(computer.signal.registrations(), 1);
    assert_eq!(computer.signal.open_codes(), 0);
    assert!(!holds(computer.base.path(), &code));
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn keeps_nothing_when_the_account_is_declined() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    let mut admin = Admin::link(&computer).await;
    admin.code().await;
    computer.signal.phone_scans(OTHER_ACCOUNT, NUMBER);
    let (token, _details) = admin.asked().await;
    admin.answer(token, false).await;
    assert!(admin.refusal().await.contains("declined"));

    assert_eq!(computer.signal.registrations(), 0);
    assert_eq!(computer.signal.open_codes(), 0);
    assert!(daemon.blocked_reasons().contains("not linked"));
    daemon.stop().await;
    assert_eq!(computer.base.store().link(), Ok(None));

    let restarted = start(&computer);
    link_first_account(&computer).await;
    restarted.stop().await;
}

#[tokio::test(start_paused = true)]
async fn refuses_a_confirmation_that_names_something_else() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    let mut admin = Admin::link(&computer).await;
    admin.code().await;
    computer.signal.phone_scans(FIRST_ACCOUNT, NUMBER);
    let (_token, _details) = admin.asked().await;
    admin.answer("0".repeat(32), true).await;
    assert!(admin.refusal().await.contains("does not match"));
    assert_eq!(computer.signal.registrations(), 0);
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn keeps_nothing_when_the_administrator_leaves_before_confirming() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    for has_scanned in [false, true] {
        let mut admin = Admin::link(&computer).await;
        admin.code().await;
        if has_scanned {
            computer.signal.phone_scans(FIRST_ACCOUNT, NUMBER);
            admin.asked().await;
        }
        drop(admin);
        within(seconds(1), || computer.signal.open_codes() == 0).await;
    }
    assert_eq!(computer.signal.registrations(), 0);
    link_first_account(&computer).await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn replaces_the_code_every_45_seconds_and_keeps_one_open() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    let mut admin = Admin::link(&computer).await;
    let (first, _) = admin.code().await;
    let shown = Instant::now();
    assert!(
        timeout(LINK_CODE_LIFETIME.saturating_sub(seconds(1)), admin.next())
            .await
            .is_err(),
        "replaced too soon"
    );
    let (second, seconds_left) = admin.code().await;
    assert!(shown.elapsed() <= LINK_CODE_LIFETIME + seconds(1));
    assert_ne!(first, second);
    assert_eq!(
        seconds_left,
        LINK_ATTEMPT_TIME_LIMIT
            .saturating_sub(LINK_CODE_LIFETIME)
            .as_secs()
    );
    assert_eq!(computer.signal.offered_codes(), 2);
    assert_eq!(computer.signal.open_codes(), 1);

    // A scan of the newer code is the one that counts.
    computer.signal.phone_scans(FIRST_ACCOUNT, NUMBER);
    admin.asked().await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn ends_the_attempt_after_five_minutes() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    let began = Instant::now();
    let mut admin = Admin::link(&computer).await;
    let mut left = Vec::new();
    let end = loop {
        match admin.next().await {
            Some(Answer::Show { details }) => match LinkDetails::from_value(details) {
                Ok(LinkDetails::Scan { seconds_left, .. }) => left.push(seconds_left),
                other => panic!("not a code: {other:?}"),
            },
            end => break end,
        }
    };
    assert_eq!(left, [300, 255, 210, 165, 120, 75, 30]);
    let Some(Answer::Refused { reason, .. }) = end else {
        panic!("not refused: {end:?}");
    };
    assert!(reason.contains("expired"), "{reason}");
    let took = began.elapsed();
    assert!(
        took >= LINK_ATTEMPT_TIME_LIMIT && took <= LINK_ATTEMPT_TIME_LIMIT + seconds(1),
        "{took:?}"
    );
    assert_eq!(computer.signal.open_codes(), 0);
    link_first_account(&computer).await;
    daemon.stop().await;
}

/// The computer's timers stop while it sleeps, so the calendar has to end the attempt.
#[tokio::test(start_paused = true)]
async fn counts_sleep_towards_the_five_minutes() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    for has_scanned in [false, true] {
        let mut admin = Admin::link(&computer).await;
        admin.code().await;
        if has_scanned {
            computer.signal.phone_scans(FIRST_ACCOUNT, NUMBER);
            let (token, _details) = admin.asked().await;
            computer.clock.computer_sleeps(Duration::from_mins(5));
            admin.answer(token, true).await;
        } else {
            computer.clock.computer_sleeps(Duration::from_mins(5));
            computer.signal.phone_scans(FIRST_ACCOUNT, NUMBER);
        }
        assert!(admin.refusal().await.contains("expired"));
    }
    assert_eq!(computer.signal.registrations(), 0);
    assert_eq!(computer.signal.open_codes(), 0);
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn allows_only_one_attempt_at_a_time() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    let mut first = Admin::link(&computer).await;
    first.code().await;
    let mut second = Admin::link(&computer).await;
    assert!(second.refusal().await.contains("in progress"));
    assert_eq!(computer.signal.offered_codes(), 1);

    computer.signal.phone_scans(FIRST_ACCOUNT, NUMBER);
    let (token, _details) = first.asked().await;
    first.answer(token, true).await;
    first.shown().await;
    first.linked().await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn says_why_no_code_can_be_shown() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    for (failure, expected) in [
        (LinkFailure::Unreachable, "cannot be reached"),
        (LinkFailure::BadAnswer, "could not be trusted"),
        (LinkFailure::VersionExpired, "no longer accepts"),
        (LinkFailure::DelayRequested(seconds(90)), "90 seconds"),
    ] {
        computer.signal.fail_next_code(failure);
        let mut admin = Admin::link(&computer).await;
        let refusal = admin.refusal().await;
        assert!(refusal.contains(expected), "{refusal} lacks {expected}");
    }
    assert!(daemon.blocked_reasons().contains("not linked"));
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn says_why_signal_did_not_add_the_device_and_stays_unlinked() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    for (failure, expected) in [
        (LinkFailure::Refused, "refused"),
        (LinkFailure::TooManyDevices, "no room"),
        (LinkFailure::DelayRequested(seconds(90)), "90 seconds"),
        (LinkFailure::Unreachable, "cannot be reached"),
    ] {
        computer.signal.fail_next_registration(failure);
        let mut admin = Admin::link(&computer).await;
        admin.scan_and_accept(&computer, FIRST_ACCOUNT).await;
        let refusal = admin.refusal().await;
        assert!(refusal.contains(expected), "{refusal} lacks {expected}");
        assert!(daemon.blocked_reasons().contains("not linked"));
    }
    assert_eq!(computer.signal.registrations(), 0);
    daemon.stop().await;
}

/// Signal may list the device although the daemon never learnt of it.
#[tokio::test(start_paused = true)]
async fn points_to_the_phone_when_the_reply_to_registration_is_lost() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    computer
        .signal
        .fail_next_registration(LinkFailure::Uncertain);
    let mut admin = Admin::link(&computer).await;
    admin.scan_and_accept(&computer, FIRST_ACCOUNT).await;
    let refusal = admin.refusal().await;
    assert!(refusal.contains("phone"), "{refusal}");
    assert_eq!(computer.signal.registrations(), 1);
    assert!(daemon.blocked_reasons().contains("not linked"));
    assert_eq!(computer.signal.attempts(), []);
    daemon.stop().await;
    assert_eq!(computer.base.store().link(), Ok(None));
}

#[tokio::test(start_paused = true)]
async fn finishes_a_confirmed_link_although_the_administrator_left() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    let mut admin = Admin::link(&computer).await;
    admin.code().await;
    computer.signal.phone_scans(FIRST_ACCOUNT, NUMBER);
    let (token, _details) = admin.asked().await;
    computer.signal.delay_connections(seconds(10));
    admin.answer(token, true).await;
    drop(admin);
    within(seconds(30), || computer.signal.is_connected()).await;
    assert_eq!(daemon.report().blocked, []);
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn keeps_nothing_after_a_crash_before_confirmation() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    let mut admin = Admin::link(&computer).await;
    admin.code().await;
    computer.signal.phone_scans(FIRST_ACCOUNT, NUMBER);
    admin.asked().await;
    daemon.crash().await;
    assert_eq!(computer.base.store().link(), Ok(None));
}

#[tokio::test(start_paused = true)]
async fn keeps_a_complete_link_after_a_crash_after_confirmation() {
    let computer = Computer::unlinked();
    let daemon = start(&computer);
    link_first_account(&computer).await;
    daemon.crash().await;

    let restarted = start(&computer);
    within(seconds(1), || computer.signal.is_connected()).await;
    assert_eq!(restarted.report().blocked, []);
    restarted.stop().await;
}

#[tokio::test(start_paused = true)]
async fn gives_up_linking_when_the_daemon_is_stopped() {
    for is_registering in [false, true] {
        let computer = Computer::unlinked();
        let daemon = start(&computer);
        let mut admin = Admin::link(&computer).await;
        admin.code().await;
        if is_registering {
            computer.signal.phone_scans(FIRST_ACCOUNT, NUMBER);
            let (token, _details) = admin.asked().await;
            computer.signal.delay_connections(Duration::from_hours(1));
            admin.answer(token, true).await;
            assert_eq!(admin.shown().await, LinkDetails::Registering);
        }
        let stopping = tokio::spawn(daemon.stop());
        let refusal = admin.refusal().await;
        assert!(refusal.contains("stopping"), "{refusal}");
        assert_eq!(refusal.contains("phone"), is_registering, "{refusal}");
        stopping.await.expect("stopped");
        assert_eq!(computer.signal.open_codes(), 0);
        assert_eq!(computer.base.store().link(), Ok(None));
    }
}

#[tokio::test(start_paused = true)]
async fn stops_connecting_once_the_phone_removes_the_device() {
    let computer = Computer::new();
    let daemon = start(&computer);
    computer.connects().await;
    computer.signal.remove_device();
    within(seconds(40), || {
        daemon.blocked_reasons().contains("removed this device")
    })
    .await;
    assert!(daemon.blocked_reasons().contains("sig-comm link"));
    let attempts = computer.signal.attempts().len();
    sleep(Duration::from_hours(1)).await;
    assert_eq!(computer.signal.attempts().len(), attempts);
    assert_eq!(computer.signal.open_connections(), 0);
    daemon.stop().await;

    let restarted = start(&computer);
    sleep(Duration::from_hours(1)).await;
    assert!(restarted.blocked_reasons().contains("removed this device"));
    assert_eq!(computer.signal.attempts().len(), attempts);

    let mut admin = Admin::link(&computer).await;
    let (token, details) = admin.asked().await;
    assert_eq!(details, LinkDetails::Retirement(nothing_retired()));
    admin.answer(token, true).await;
    admin.scan_and_accept(&computer, FIRST_ACCOUNT).await;
    admin.linked().await;
    within(seconds(1), || computer.signal.is_connected()).await;
    assert_eq!(restarted.report().blocked, []);
    restarted.stop().await;
}

fn put(store: &mut Store, collection: Collection, key: &[u8], value: &[u8]) {
    store
        .write(Purpose::NewWork, |transaction| {
            transaction.put_record(collection, key, value)
        })
        .expect("saved");
}

fn count(store: &Store, collection: Collection) -> usize {
    store
        .read(|transaction| transaction.count_records(collection))
        .expect("counted")
}

const UNFINISHED: SendId = SendId::from_bytes([7; 16]);

/// Two approvals, one waiting event and one send without a result, as later features leave them.
fn give_work(computer: &Computer) {
    let mut store = computer.base.store();
    let link = LinkNumber::saved(1);
    for (account, name) in [(CONTACT, "one"), (WRITTEN_TO, "two")] {
        let contact = Contact {
            approval: APPROVAL,
            account,
            name: Name::parse(name).expect("a name"),
            identity: Identity::from_bytes(&[5; 33]).expect("an identity"),
        };
        store.approve(link, &contact).expect("approved");
    }
    let key = link.key(b"event");
    put(
        &mut store,
        Collection::IncomingMessages,
        &key,
        b"waiting text",
    );
    // Nothing is accepted for a chat whose timer is not known.
    let timer = ChatTimer {
        seconds: 0,
        version: 1,
    };
    store
        .attempt(link, |change| change.save_chat_timer(WRITTEN_TO, timer))
        .expect("saved")
        .expect("saved");
    let texts = [Part::plain(
        TextMessage::new("waiting to go".to_owned()).expect("a text"),
    )];
    let send = NewSend {
        id: UNFINISHED,
        event: EventId::from_bytes([9; 16]),
        approval: APPROVAL,
        chat: WRITTEN_TO.into(),
        expires: far_ahead(),
        parts: &texts,
        members: &[],
    };
    store
        .queue_send(link, &send, SystemTime::UNIX_EPOCH)
        .expect("accepted");
    // It waits, so that it is still unfinished when the next link retires it.
    let hold = SendHold {
        until: Some(far_ahead()),
        challenged: None,
        is_attempt_allowed: false,
    };
    store.save_send_hold(hold).expect("held");
    let suspension = Store::suspension_key(FIRST_ACCOUNT, CONTACT);
    put(&mut store, Collection::Suspensions, &suspension, b"x");
}

fn given_work() -> Retirement {
    Retirement {
        approvals: 2,
        waiting_events: 1,
        unfinished_sends: 1,
    }
}

#[tokio::test(start_paused = true)]
async fn retires_nothing_until_the_counts_are_accepted() {
    let computer = Computer::new();
    give_work(&computer);
    let daemon = start(&computer);
    computer.connects().await;

    let mut admin = Admin::link(&computer).await;
    let (token, details) = admin.asked().await;
    assert_eq!(details, LinkDetails::Retirement(given_work()));
    assert_eq!(computer.signal.offered_codes(), 0);
    admin.answer(token, false).await;
    assert!(admin.refusal().await.contains("declined"));

    assert!(computer.signal.is_connected(), "the old link goes on");
    daemon.stop().await;
    let store = computer.base.store();
    assert_eq!(count(&store, Collection::Contacts), 2);
    assert_eq!(count(&store, Collection::IncomingMessages), 1);
    assert_eq!(count(&store, Collection::OutgoingParts), 1);
}

async fn relink(computer: &Computer, account: AccountId, expected: Retirement) {
    let mut admin = Admin::link(computer).await;
    let (token, details) = admin.asked().await;
    assert_eq!(details, LinkDetails::Retirement(expected));
    admin.answer(token, true).await;
    admin.code().await;
    computer.signal.phone_scans(account, NUMBER);
    let (token, details) = admin.asked().await;
    let LinkDetails::Account { retirement, .. } = details else {
        panic!("no account: {details:?}");
    };
    assert_eq!(retirement, Some(expected));
    admin.answer(token, true).await;
    assert_eq!(admin.shown().await, LinkDetails::Registering);
    assert_eq!(admin.linked().await.account_id, account.to_string());
}

#[tokio::test(start_paused = true)]
async fn retires_old_work_and_keeps_each_suspension_to_its_account() {
    let computer = Computer::new();
    give_work(&computer);
    let daemon = start(&computer);
    computer.connects().await;

    relink(&computer, OTHER_ACCOUNT, given_work()).await;
    within(seconds(1), || computer.signal.attempts().len() == 2).await;
    within(seconds(1), || computer.signal.is_connected()).await;
    daemon.stop().await;
    {
        let store = computer.base.store();
        let link = store.link().expect("read").expect("linked");
        assert_eq!(link.credentials.account, OTHER_ACCOUNT);
        for collection in [
            Collection::Contacts,
            Collection::IncomingMessages,
            Collection::OutgoingParts,
        ] {
            assert_eq!(count(&store, collection), 0, "{collection:?}");
        }
        let (_, result) = store
            .send_result(UNFINISHED)
            .expect("read")
            .expect("a result");
        assert_eq!(result.outcome, SendOutcome::Failed);
        assert_eq!(result.reason, Some(FailureReason::Relinked));
        assert_eq!(store.is_suspended(OTHER_ACCOUNT, CONTACT), Ok(false));
        assert_eq!(store.is_suspended(FIRST_ACCOUNT, CONTACT), Ok(true));
    }

    let restarted = start(&computer);
    computer.connects().await;
    relink(&computer, FIRST_ACCOUNT, nothing_retired()).await;
    restarted.stop().await;
    let store = computer.base.store();
    assert_eq!(store.is_suspended(FIRST_ACCOUNT, CONTACT), Ok(true));
    assert_eq!(computer.signal.most_connections_at_once(), 1);
}

/// Nothing may arrive for the old link while the new device is being added, so that what was
/// accepted stays what is retired.
#[tokio::test(start_paused = true)]
async fn holds_the_old_link_still_while_the_new_device_is_registered() {
    let computer = Computer::new();
    let daemon = start(&computer);
    computer.connects().await;
    for succeeds in [false, true] {
        let mut admin = Admin::link(&computer).await;
        let (token, _details) = admin.asked().await;
        admin.answer(token, true).await;
        admin.code().await;
        computer.signal.phone_scans(OTHER_ACCOUNT, NUMBER);
        let (token, _details) = admin.asked().await;
        if !succeeds {
            computer.signal.fail_next_registration(LinkFailure::Refused);
        }
        computer.signal.delay_connections(seconds(10));
        let attempts = computer.signal.attempts().len();
        admin.answer(token, true).await;
        admin.shown().await;
        within(seconds(1), || computer.signal.open_connections() == 0).await;
        sleep(seconds(8)).await;
        assert_eq!(computer.signal.attempts().len(), attempts);
        computer.signal.delay_connections(Duration::ZERO);
        match admin.next().await {
            Some(Answer::Ok { .. }) => assert!(succeeds),
            Some(Answer::Refused { .. }) => assert!(!succeeds),
            other => panic!("no end: {other:?}"),
        }
        within(seconds(1), || computer.signal.is_connected()).await;
    }
    daemon.stop().await;
}

/// A report about the link that was replaced may still be on its way.
#[tokio::test(start_paused = true)]
async fn ignores_a_removal_report_for_an_earlier_link() {
    let computer = Computer::new();
    let daemon = start(&computer);
    computer.connects().await;
    relink(&computer, FIRST_ACCOUNT, nothing_retired()).await;

    let replaced = StateCommand::DeviceRemoved(LinkNumber::saved(1));
    daemon.connection.state.handle(replaced);

    assert_eq!(daemon.report().blocked, []);
    daemon.stop().await;
    let link = computer.base.store().link().expect("read").expect("linked");
    assert!(!link.is_removed);
}

/// Linking again is not a way around a wait that Signal asked for.
#[tokio::test(start_paused = true)]
async fn still_waits_as_signal_asked_after_linking_again() {
    let computer = Computer::new();
    let hour = Duration::from_hours(1);
    computer.signal.refuse(ConnectFailure::DelayRequested(hour));
    let daemon = start(&computer);
    within(seconds(1), || computer.signal.attempts().len() == 1).await;

    relink(&computer, FIRST_ACCOUNT, nothing_retired()).await;

    sleep(Duration::from_mins(55)).await;
    assert_eq!(computer.signal.attempts().len(), 1);
    within(Duration::from_mins(6), || computer.signal.is_connected()).await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn finishes_an_interrupted_retirement_before_serving() {
    let computer = Computer::new();
    {
        let mut store = computer.base.store();
        store
            .activate(&linked_to(OTHER_ACCOUNT), SystemTime::now())
            .expect("relinked");
        let left_over = LinkNumber::saved(1).key(b"event");
        put(&mut store, Collection::IncomingMessages, &left_over, b"old");
    }
    let daemon = start(&computer);
    computer.connects().await;
    daemon.stop().await;
    let store = computer.base.store();
    assert_eq!(count(&store, Collection::IncomingMessages), 0);
}

#[test]
fn links_through_the_daemon_as_it_runs() {
    let base = Base::new();
    base.write_settings("");
    let signal = SimulatedSignal::new(std::time::SystemTime::now);
    let surroundings = sig_comm_daemon::serve::Surroundings {
        signal: signal.clone(),
        host: Arc::new(FakeHost::default()),
        clock: Arc::new(sig_comm_platform::awake_time::SystemClock::new()),
    };
    let daemon = RunningDaemon::start_against(&base, surroundings);
    let mut client = daemon.client().expect("connected");

    let request = Request::Link {};
    let Ok(Answer::Show { .. }) = client.request(&request) else {
        panic!("no code");
    };
    signal.phone_scans(FIRST_ACCOUNT, NUMBER);
    let Ok(Answer::Confirm { token, .. }) = client.next_answer() else {
        panic!("no question");
    };
    let confirmation = Confirmation {
        token,
        accepted: true,
    };
    let Ok(Answer::Show { .. }) = client.confirm(&confirmation) else {
        panic!("not registering");
    };
    let Ok(Answer::Ok { .. }) = client.next_answer() else {
        panic!("not linked");
    };

    assert!(daemon.status().ready);
    let started = std::time::Instant::now();
    while !signal.is_connected() {
        assert!(started.elapsed() < seconds(10), "not connected");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The status comes from the running daemon, which an outage or a hanging attempt must not hold up.
#[test]
fn answers_status_at_once_while_signal_is_out_of_reach() {
    for is_hanging in [false, true] {
        let base = Base::new();
        base.write_settings("");
        base.link();
        let signal = SimulatedSignal::new(std::time::SystemTime::now);
        if is_hanging {
            signal.delay_connections(Duration::from_hours(1));
        } else {
            signal.set_reachable(false);
        }
        let surroundings = sig_comm_daemon::serve::Surroundings {
            signal: signal.clone(),
            host: Arc::new(FakeHost::default()),
            clock: Arc::new(sig_comm_platform::awake_time::SystemClock::new()),
        };
        let daemon = RunningDaemon::start_against(&base, surroundings);
        let started = std::time::Instant::now();
        while signal.attempts().is_empty() {
            assert!(started.elapsed() < seconds(10), "no attempt");
            std::thread::sleep(Duration::from_millis(20));
        }

        let asked = std::time::Instant::now();
        let report = daemon.status();
        assert!(asked.elapsed() < seconds(1), "{is_hanging}");
        assert_eq!(report.blocked, [], "{is_hanging}");
    }
}
