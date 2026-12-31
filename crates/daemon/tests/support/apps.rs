//! An app as the daemon sees it: a connection to its socket that writes and reads lines.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use sig_comm_contract::control::{Answer, Request};

use sig_comm_contract::lines::LineBuffer;
use sig_comm_contract::notification::{DeliveryNotice, MessageNotice, Notification};
use sig_comm_contract::response::{
    Accepted, HealthResult, HelloResult, ServerLine, read_result, read_server_line,
};
use sig_comm_contract::status::StatusReport;
use sig_comm_core::clock::Clock;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::formatting::Part;
use sig_comm_core::health::Warnings;
use sig_comm_core::host::Caller;
use sig_comm_core::layout::Layout;
use sig_comm_core::limits::APP_LINE_BYTES;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::send_state::SendId;
use sig_comm_core::signal_service::{LinkCode, SignalService};
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_daemon::app_socket::AppLimits;
use sig_comm_daemon::serve::Surroundings;
use sig_comm_signal::simulation::messages::{Written, sent_by_phone};
use sig_comm_signal::simulation::{SimulatedContact, SimulatedSignal};
use sig_comm_store::{NewSend, Store};

use super::{Base, FIRST_ACCOUNT, FakeHost, RunningDaemon, asks, set, surroundings};

pub const AGENT: u32 = 502;
pub const TERMINAL: u32 = 503;
pub const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
pub const SAM: AccountId = AccountId::from_bytes([0x5a; 16]);

/// Two apps with one chat each.
pub const TWO_APPS: &str = r#"
[apps.agent]
user_id = 502
chats = ["alex"]

[apps.terminal]
user_id = 503
chats = ["sam"]
"#;

const DEADLINE: Duration = Duration::from_secs(10);

pub fn an_identity() -> Identity {
    Identity::from_bytes(&[5; 33]).expect("an identity")
}

/// Records each contact as approved, before a daemon opens the data.
pub fn approve(base: &Base, contacts: &[(AccountId, &str, Identity)]) {
    let mut store = base.store();
    let link = store.link().expect("read").expect("linked").number;
    for &(account, name, identity) in contacts {
        let contact = Contact {
            approval: ApprovalId::from_bytes([account.bytes()[0]; 16]),
            account,
            name: Name::parse(name).expect("a name"),
            identity,
        };
        store.approve(link, &contact).expect("approved");
    }
}

/// A linked computer on which alex and sam are trusted.
pub fn installed(settings: &str) -> (Base, Arc<FakeHost>) {
    let base = Base::new();
    base.write_settings(settings);
    base.link_at(SystemTime::now());
    approve(
        &base,
        &[(ALEX, "alex", an_identity()), (SAM, "sam", an_identity())],
    );
    (base, Arc::default())
}

/// Waits until `condition` holds.
pub fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < DEADLINE, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn send_line(scope: &str, client_id: &str, chat: &str, text: &str, more: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":4,"method":"send","params":{{"scope_id":"{scope}","client_id":"{client_id}","chat":"{chat}","text":"{text}"{more}}}}}"#
    )
}

/// A time of day that a test moves on, on a computer that is awake unless told to sleep.
pub struct Moving {
    started: Instant,
    ahead: Mutex<Duration>,
    asleep: Mutex<Duration>,
}

impl Moving {
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            started: Instant::now(),
            ahead: Mutex::default(),
            asleep: Mutex::default(),
        })
    }

    pub fn move_on(&self, by: Duration) {
        *self.ahead.lock().expect("unpoisoned") += by;
    }

    /// The time of day moves on and the time awake does not.
    pub fn sleep_through(&self, length: Duration) {
        *self.asleep.lock().expect("unpoisoned") += length;
    }

    /// Takes back what `sleep_through` added, as putting right a clock that was set ahead does.
    pub fn set_right(&self) {
        *self.asleep.lock().expect("unpoisoned") = Duration::ZERO;
    }
}

impl Clock for Moving {
    fn now(&self) -> SystemTime {
        let asleep = *self.asleep.lock().expect("unpoisoned");
        SystemTime::now() + *self.ahead.lock().expect("unpoisoned") + asleep
    }

    fn awake(&self) -> Duration {
        self.started.elapsed() + *self.ahead.lock().expect("unpoisoned")
    }
}

pub fn link_of(store: &Store) -> LinkNumber {
    store.link().expect("read").expect("linked").number
}

/// Puts `count` messages from each of `chats` in the queue of the app that has the chat.
pub fn fill_waiting(base: &Base, chats: &[(AccountId, u16)]) {
    let mut store = base.store();
    let link = link_of(&store);
    let routes = store.routes(link).expect("read");
    let mut events = Vec::new();
    for &(chat, count) in chats {
        let contact = store.contact(link, chat).expect("read").expect("trusted");
        let assignment = routes
            .assignments
            .iter()
            .find(|assignment| assignment.chat == chat.into())
            .expect("assigned")
            .id;
        for number in 0..count {
            let mut id = [chat.bytes()[0]; 16];
            id[..2].copy_from_slice(&number.to_be_bytes());
            events.push(IncomingEvent {
                id: EventId::from_bytes(id),
                server_id: ServerId::from_bytes(id),
                sender: chat,
                chat: chat.into(),
                approval: contact.approval,
                assignment: Some(assignment),
                sent_at: None,
                received_at: SystemTime::now(),
                text: TextMessage::new("waits".to_owned()).expect("a text"),
            });
        }
    }
    // One change holds only so much.
    for batch in events.chunks(10) {
        store
            .take_in(link, |change| {
                batch.iter().try_for_each(|event| change.save_event(event))
            })
            .expect("stored")
            .expect("saved");
    }
}

/// Sends of other origin that leave room for `free` parts, and are due in an hour.
pub fn leave_room_for(receiving: &Receiving, free: u16) {
    let mut store = receiving.base.store();
    let link = link_of(&store);
    let approval = store.contact(link, ALEX).expect("read").expect("alex");
    let in_a_day = SystemTime::now() + Duration::from_hours(24);
    let text = TextMessage::new("waits".to_owned()).expect("a text");
    let parts = 500 - free;
    for number in 0..parts.div_ceil(5) {
        let texts = vec![Part::plain(text.clone()); usize::from((parts - number * 5).min(5))];
        let mut id = [0x5e; 16];
        id[..2].copy_from_slice(&number.to_be_bytes());
        let send = NewSend {
            id: SendId::from_bytes(id),
            event: EventId::from_bytes(id),
            approval: approval.approval,
            chat: ALEX.into(),
            expires: in_a_day,
            parts: &texts,
            members: &[],
        };
        store
            .queue_send(link, &send, SystemTime::now())
            .expect("queued");
    }
}

/// One status caller, and what it was told before the daemon hung up.
pub fn status_of(base: &Base, host: &FakeHost, user_id: u32) -> Option<StatusReport> {
    set(&host.caller, Caller::User(user_id));
    let mut caller = App::open(&base.layout().status_socket());
    let line = caller.next_bytes()?;
    assert!(caller.is_closed(), "one answer and no more");
    let answer: Answer = sig_comm_contract::control::parse(&line).expect("an answer");
    match answer {
        Answer::Ok { result } => Some(StatusReport::from_result(result).expect("a status")),
        other => panic!("no status: {other:?}"),
    }
}

#[derive(Debug)]
pub struct App {
    stream: UnixStream,
    received: LineBuffer,
}

impl App {
    /// Connects as `user_id`. The caller the host reports stays that until it is set again, as it
    /// is read when the daemon accepts, which may be after this returns.
    pub fn connect(layout: &Layout, host: &FakeHost, user_id: u32) -> Self {
        set(&host.caller, Caller::User(user_id));
        Self::open(&layout.app_socket())
    }

    pub fn open(socket: &Path) -> Self {
        let stream = UnixStream::connect(socket).expect("connected");
        stream.set_read_timeout(Some(DEADLINE)).expect("a limit");
        stream.set_write_timeout(Some(DEADLINE)).expect("a limit");
        Self {
            stream,
            received: LineBuffer::with_limit(APP_LINE_BYTES),
        }
    }

    /// For an answer that may rightly take longer than most.
    pub fn waits_up_to(&mut self, limit: Duration) {
        self.stream.set_read_timeout(Some(limit)).expect("a limit");
    }

    /// Whether the daemon still took it.
    pub fn write(&mut self, bytes: &[u8]) -> bool {
        self.stream.write_all(bytes).is_ok()
    }

    /// The answer to `request`. What is delivered meanwhile is read and dropped.
    pub fn ask(&mut self, request: &str) -> Option<ServerLine> {
        self.write(format!("{request}\n").as_bytes());
        loop {
            match self.next() {
                Some(ServerLine::Notification(_)) => {}
                answer => return answer,
            }
        }
    }

    /// The next line the daemon writes, as it is, or nothing once it has closed.
    pub fn next_bytes(&mut self) -> Option<Vec<u8>> {
        let mut chunk = [0; 4_096];
        loop {
            if let Some(line) = self.received.take_line().expect("within the limit") {
                return Some(line);
            }
            match self.stream.read(&mut chunk) {
                Ok(0) => return None,
                Ok(length) => self.received.push(&chunk[..length]),
                Err(error) if error.kind() == ErrorKind::ConnectionReset => return None,
                Err(error) => panic!("nothing came: {error}"),
            }
        }
    }

    /// Waits for the first bytes of what comes next, and keeps them for the line they belong to.
    pub fn receive_some(&mut self) {
        let mut chunk = [0; 64];
        let length = self.stream.read(&mut chunk).expect("something comes");
        assert!(length > 0, "closed");
        self.received.push(&chunk[..length]);
    }

    pub fn next(&mut self) -> Option<ServerLine> {
        self.next_bytes()
            .map(|line| read_server_line(&line).expect("a line of the protocol"))
    }

    /// Whether the daemon has closed the connection without answering more.
    pub fn is_closed(&mut self) -> bool {
        loop {
            match self.next() {
                Some(ServerLine::Notification(_)) => {}
                other => return other.is_none(),
            }
        }
    }

    pub fn notification(&mut self) -> Notification {
        match self.next() {
            Some(ServerLine::Notification(notification)) => notification,
            other => panic!("no notification: {other:?}"),
        }
    }

    pub fn message(&mut self) -> MessageNotice {
        match self.notification() {
            Notification::Message(message) => message,
            other => panic!("no message: {other:?}"),
        }
    }

    pub fn delivery(&mut self) -> DeliveryNotice {
        match self.notification() {
            Notification::Delivery(delivery) => delivery,
            other => panic!("no result: {other:?}"),
        }
    }

    /// The next result, whether it is replayed or new, past whatever messages wait.
    pub fn result(&mut self) -> DeliveryNotice {
        loop {
            if let Notification::Delivery(delivery) = self.notification() {
                return delivery;
            }
        }
    }

    /// The texts of the messages up to the end of the replay.
    pub fn replayed(&mut self) -> Vec<String> {
        let mut texts = Vec::new();
        loop {
            match self.notification() {
                Notification::Message(message) => texts.push(message.text),
                Notification::ReplayEnd {} => return texts,
                other => panic!("not replayed: {other:?}"),
            }
        }
    }

    /// Whether the daemon took the acknowledgement, or why it did not.
    pub fn ack(&mut self, event_id: &str) -> Result<(), &'static str> {
        let line = self.ask(&format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"ack","params":{{"event_id":"{event_id}"}}}}"#
        ));
        match line {
            Some(ServerLine::Result { .. }) => Ok(()),
            refused => Err(refusal_of(refused)),
        }
    }

    /// Asks to send `text` to `chat` under `client_id`, with any further fields, and gives the
    /// send's ID or why there is none.
    pub fn send(
        &mut self,
        scope: &str,
        client_id: &str,
        chat: &str,
        text: &str,
        more: &str,
    ) -> Result<String, &'static str> {
        match self.ask(&send_line(scope, client_id, chat, text, more)) {
            Some(ServerLine::Result { result, .. }) => {
                Ok(read_result::<Accepted>(result).expect("a send").send_id)
            }
            refused => Err(refusal_of(refused)),
        }
    }

    pub fn hello(&mut self, app: &str) -> Option<ServerLine> {
        self.ask(&format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"app":"{app}","version":1}}}}"#
        ))
    }

    pub fn hello_for(&mut self, app: &str, chat: &str) -> Option<ServerLine> {
        self.ask(&format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"hello","params":{{"app":"{app}","version":1,"chat":"{chat}"}}}}"#
        ))
    }

    /// Introduces itself and expects to be accepted.
    pub fn introduce(&mut self, app: &str) -> HelloResult {
        welcome(self.hello(app))
    }

    pub fn health(&mut self) -> HealthResult {
        let line = self.ask(r#"{"jsonrpc":"2.0","id":2,"method":"health","params":{}}"#);
        match line {
            Some(ServerLine::Result { result, .. }) => read_result(result).expect("health"),
            other => panic!("no health: {other:?}"),
        }
    }
}

pub fn welcome(line: Option<ServerLine>) -> HelloResult {
    match line {
        Some(ServerLine::Result { result, .. }) => read_result(result).expect("a welcome"),
        other => panic!("not welcomed: {other:?}"),
    }
}

/// Connects and introduces itself, also while the daemon has yet to notice that the app's earlier
/// connection is gone.
/// Runs one statement on the daemon's database from outside, to make a write of the daemon's fail.
pub fn alter(layout: &Layout, statement: &str) {
    let status = Command::new("sqlite3")
        .arg(layout.data_folder().join("sig-comm.db"))
        .arg(statement)
        .status()
        .expect("sqlite3 runs");
    assert!(status.success(), "{statement}");
}

pub fn introduced(
    layout: &Layout,
    host: &FakeHost,
    user_id: u32,
    app: &str,
    chat: Option<&str>,
) -> (App, HelloResult) {
    let started = Instant::now();
    loop {
        let mut client = App::connect(layout, host, user_id);
        let answer = match chat {
            Some(chat) => client.hello_for(app, chat),
            None => client.hello(app),
        };
        match answer {
            Some(ServerLine::Error { rejection, .. })
                if rejection.reason() == "already_connected" =>
            {
                assert!(started.elapsed() < DEADLINE, "still connected");
                std::thread::sleep(Duration::from_millis(5));
            }
            answer => return (client, welcome(answer)),
        }
    }
}

/// Why the daemon refused.
pub fn refusal_of(line: Option<ServerLine>) -> &'static str {
    match line {
        Some(ServerLine::Error { rejection, .. }) => rejection.reason(),
        other => panic!("not refused: {other:?}"),
    }
}

/// Trusted contacts that can really write, and a daemon that receives from them.
pub struct Receiving {
    pub base: Base,
    pub host: Arc<FakeHost>,
    pub signal: SimulatedSignal,
    pub daemon: Option<RunningDaemon>,
    pub alex: SimulatedContact,
    pub sam: SimulatedContact,
    clock: Arc<dyn Clock>,
    /// What the daemon is started with, from the next restart on.
    pub limits: AppLimits,
    /// When the pinned release was published, if the daemon is to judge its age.
    pub released: Option<SystemTime>,
}

/// Links as a phone does, so that the contacts can start sessions with the daemon's keys.
pub fn link_to(base: &Base, signal: &SimulatedSignal) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let link = runtime.block_on(async {
        let mut code = signal.offer_link().await.expect("a code");
        signal.phone_scans(FIRST_ACCOUNT, "+14155550123");
        let scan = code.scanned().await.expect("scanned");
        signal.register(scan).await.expect("registered")
    });
    base.store()
        .activate(&link, SystemTime::now())
        .expect("linked");
}

impl Receiving {
    pub fn start(settings: &str) -> Self {
        let real = surroundings(Arc::default()).clock;
        Self::start_at(settings, real)
    }

    /// On a computer whose time of day is `clock`'s, which Signal agrees with.
    pub fn start_at(settings: &str, clock: Arc<dyn Clock>) -> Self {
        Self::start_against(settings, Arc::clone(&clock), clock)
    }

    /// On a computer whose time of day is `clock`'s, while Signal's is `signals_clock`'s.
    pub fn start_against(
        settings: &str,
        clock: Arc<dyn Clock>,
        signals_clock: Arc<dyn Clock>,
    ) -> Self {
        let base = Base::new();
        base.write_settings(settings);
        let host: Arc<FakeHost> = Arc::default();
        let signal = SimulatedSignal::new(move || signals_clock.now());
        link_to(&base, &signal);
        let alex = signal.contact(ALEX);
        let sam = signal.contact(SAM);
        approve(
            &base,
            &[
                (ALEX, "alex", alex.identity()),
                (SAM, "sam", sam.identity()),
            ],
        );
        let mut receiving = Self {
            base,
            host,
            signal,
            daemon: None,
            alex,
            sam,
            clock,
            limits: AppLimits::default(),
            released: None,
        };
        receiving.restart();
        wait_until("the daemon's keys", || {
            !receiving
                .signal
                .held_keys(OurIdentity::Account)
                .one_time
                .is_empty()
        });
        for contact in [&mut receiving.alex, &mut receiving.sam] {
            contact.start_session(FIRST_ACCOUNT, OurIdentity::Account);
        }
        receiving
    }

    pub fn stop(&mut self) {
        drop(self.daemon.take());
    }

    /// Starts the daemon anew, stopping the one that runs.
    pub fn restart(&mut self) {
        self.stop();
        let surroundings = Surroundings {
            signal: self.signal.clone(),
            host: Arc::<FakeHost>::clone(&self.host),
            clock: Arc::clone(&self.clock),
        };
        let mut warnings = Warnings::default();
        if let Some(published) = self.released {
            warnings.record_release(published);
        }
        self.daemon = Some(RunningDaemon::start_warned(
            &self.base,
            surroundings,
            self.limits,
            warnings,
        ));
    }

    pub fn daemon(&self) -> &RunningDaemon {
        self.daemon.as_ref().expect("running")
    }

    /// Delivers `envelope` and waits until the daemon has taken it.
    pub fn delivers(&self, envelope: &[u8]) {
        let before = self.signal.acknowledged();
        self.signal.send(envelope);
        wait_until("the message to be taken", || {
            self.signal.acknowledged() > before
        });
    }

    /// Disconnect after receipt but before acknowledging, leaving work for a replay.
    pub fn leave_for_agent(&mut self, text: &str) {
        let _listener = self.introduced(AGENT, "agent", None);
        self.alex_writes(text);
    }

    pub fn leave_for_terminal(&mut self, text: &str) {
        let _listener = self.introduced(TERMINAL, "terminal", None);
        self.sam_writes(text);
    }

    pub fn alex_writes(&mut self, text: &str) {
        let envelope = self.alex.writes(&Written::text(text));
        self.delivers(&envelope);
    }

    pub fn sam_writes(&mut self, text: &str) {
        let envelope = self.sam.writes(&Written::text(text));
        self.delivers(&envelope);
    }

    /// This account's own phone, which can copy to the daemon what it sends.
    pub fn phone(&self) -> SimulatedContact {
        let mut phone = self.signal.own_phone(FIRST_ACCOUNT);
        phone.start_session(FIRST_ACCOUNT, OurIdentity::Account);
        phone
    }

    /// Approves the account's own chat as `notes`, as the administrator would, and gives the
    /// phone that writes there.
    pub fn approve_notes(&mut self) -> SimulatedContact {
        self.stop();
        let ours = sig_comm_signal::simulation::our_identity();
        approve(&self.base, &[(FIRST_ACCOUNT, "notes", ours)]);
        self.restart();
        self.phone()
    }

    /// The owner writes `written` to `to` on the phone.
    pub fn owner_writes(&self, phone: &mut SimulatedContact, to: AccountId, written: &Written) {
        let envelope = phone.seals(|sent| sent_by_phone(to, written, sent));
        self.delivers(&envelope);
    }

    /// Everything discarded so far, by reason, as root is told.
    pub fn discarded(&self) -> BTreeMap<String, u64> {
        let (_, Answer::Ok { result }) = asks(&self.base, &self.host, &Request::Status {}) else {
            panic!("no status");
        };
        let status = StatusReport::from_result(result).expect("a status");
        let queue = status.facts.totals.and_then(|totals| totals.queue);
        queue.expect("counts").discarded
    }

    pub fn connect(&self, user_id: u32) -> App {
        App::connect(&self.base.layout(), &self.host, user_id)
    }

    /// A connection of an app that may have had one a moment ago.
    pub fn introduced(&self, user_id: u32, app: &str, chat: Option<&str>) -> App {
        introduced(&self.base.layout(), &self.host, user_id, app, chat).0
    }
}
