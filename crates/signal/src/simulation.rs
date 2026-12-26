//! A simulated Signal for tests: it can delay, drop, reorder, fail and lose answers. What arrives
//! goes through the same bounded intake as the real adapter.

use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink, ProtocolRecord, RecordKind};
use sig_comm_core::link::AccountId;
use sig_comm_core::phone_number::PhoneNumber;
use sig_comm_core::signal_service::{
    ConnectFailure, ConnectionEvent, ConnectionLost, IdentityFailure, LinkCode, LinkFailure,
    ScannedAccount, SignalConnection, SignalService,
};
use sig_comm_core::submission::DeviceLookupFailure;
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_core::trust::{IDENTITY_BYTES, Identity};
use tokio::sync::{Notify, watch};
use tokio::time::{Instant, sleep};

use crate::intake::{self, Events, Intake, Limits};

mod contact;
mod groups;
mod keys;
pub mod messages;
mod recipients;

use contact::TrustChain;
pub use contact::{SimulatedContact, our_identity, our_identity_keys};
pub use keys::SimulatedRequests;
pub use recipients::{Received, is_phone_link};

/// Signal's definitions of what a phone sends while linking.
pub mod phone {
    pub use crate::proto::{ProvisionMessage, ProvisioningAddress};
}

/// The real adapter allows this long for the answer to a check.
const CHECK_TIME_LIMIT: Duration = Duration::from_secs(5);

type SignalsTime = Arc<dyn Fn() -> SystemTime + Send + Sync>;

#[derive(Debug, Clone)]
struct Message {
    id: u64,
    content: Vec<u8>,
    sent_at: SystemTime,
}

#[derive(Debug, Default)]
struct Server {
    is_unreachable: bool,
    refusals: VecDeque<ConnectFailure>,
    connection_delay: Duration,
    loses_acknowledgements: bool,
    /// Messages not yet acknowledged, in the order they will be delivered.
    waiting: VecDeque<Message>,
    next_message: u64,
    next_session: u64,
    silenced_session: Option<u64>,
    attempts: Vec<Instant>,
    open_connections: usize,
    most_connections_at_once: usize,
    checks: usize,
    delivered: usize,
    acknowledged: usize,
    /// Passwords of devices that were removed from their account.
    removed: HashSet<String>,
    /// The password last used or given out, which is the device a removal takes away.
    latest_password: Option<String>,
    registrations: usize,
    offered_codes: usize,
    open_codes: usize,
    link_failures: VecDeque<LinkFailure>,
    registration_failures: VecDeque<LinkFailure>,
    /// The identity of every account that exists.
    identities: Vec<(AccountId, Identity)>,
    lookup_failures: VecDeque<IdentityFailure>,
    lookup_delay: Duration,
    lookups: usize,
    keys: keys::KeyServer,
    directory: recipients::Directory,
    groups: groups::GroupServer,
}

struct Shared {
    server: Mutex<Server>,
    /// The session that may still deliver and acknowledge, if any.
    current: watch::Sender<Option<u64>>,
    news: Notify,
    /// The scan of a code, addressed by the code's number.
    scans: watch::Sender<Option<(usize, SimulatedScan)>>,
    time: SignalsTime,
    limits: Limits,
    trust: TrustChain,
}

impl fmt::Debug for Shared {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Shared").finish_non_exhaustive()
    }
}

impl Shared {
    fn server(&self) -> MutexGuard<'_, Server> {
        self.server.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_current(&self, session: u64) -> bool {
        *self.current.borrow() == Some(session)
    }

    fn end(&self, session: u64) {
        self.current
            .send_if_modified(|current| current.take_if(|held| *held == session).is_some());
    }

    fn acknowledge(&self, session: u64, message: u64) -> Result<(), ConnectionLost> {
        if !self.is_current(session) {
            return Err(ConnectionLost);
        }
        let mut server = self.server();
        if !server.loses_acknowledgements {
            server.waiting.retain(|waiting| waiting.id != message);
            server.acknowledged += 1;
        }
        Ok(())
    }

    fn next_undelivered(&self, session: u64, delivered: &HashSet<u64>) -> Option<Message> {
        let server = self.server();
        if server.silenced_session == Some(session) {
            return None;
        }
        server
            .waiting
            .iter()
            .find(|message| !delivered.contains(&message.id))
            .cloned()
    }
}

/// Delivers what the server holds, for as long as the session lasts.
async fn serve(shared: &Arc<Shared>, intake: &mut Intake, session: u64) {
    let time = (shared.time)();
    intake.report(ConnectionEvent::ServerTime(time)).await;
    let mut delivered = HashSet::new();
    let mut has_reported_empty = false;
    loop {
        if let Some(message) = shared.next_undelivered(session, &delivered) {
            let acknowledging = Arc::clone(shared);
            let id = message.id;
            let acknowledge = move || acknowledging.acknowledge(session, id);
            intake
                .take_in(message.content, message.sent_at, acknowledge)
                .await;
            delivered.insert(id);
            shared.server().delivered += 1;
        } else {
            if !has_reported_empty {
                intake.report(ConnectionEvent::QueueEmptied).await;
                has_reported_empty = true;
            }
            shared.news.notified().await;
        }
    }
}

/// Clones share one server.
#[derive(Clone)]
pub struct SimulatedSignal {
    shared: Arc<Shared>,
}

impl fmt::Debug for SimulatedSignal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SimulatedSignal")
            .finish_non_exhaustive()
    }
}

impl SimulatedSignal {
    /// `time` gives Signal's time of day, which need not agree with the computer's.
    #[must_use]
    pub fn new(time: impl Fn() -> SystemTime + Send + Sync + 'static) -> Self {
        Self {
            shared: Arc::new(Shared {
                server: Mutex::default(),
                current: watch::Sender::new(None),
                news: Notify::new(),
                scans: watch::Sender::new(None),
                time: Arc::new(time),
                limits: Limits::default(),
                trust: TrustChain::new(),
            }),
        }
    }

    /// Holds a message until it is acknowledged.
    pub fn send(&self, content: &[u8]) {
        let sent_at = (self.shared.time)();
        {
            let mut server = self.shared.server();
            let id = server.next_message;
            server.next_message += 1;
            server.waiting.push_back(Message {
                id,
                content: content.to_vec(),
                sent_at,
            });
        }
        self.shared.news.notify_one();
    }

    pub fn reverse_waiting(&self) {
        self.shared.server().waiting.make_contiguous().reverse();
    }

    pub fn delay_connections(&self, delay: Duration) {
        self.shared.server().connection_delay = delay;
    }

    /// The next attempt not yet spoken for fails in this way.
    pub fn refuse(&self, failure: ConnectFailure) {
        self.shared.server().refusals.push_back(failure);
    }

    /// Out of reach, attempts fail and an open connection ends.
    pub fn set_reachable(&self, is_reachable: bool) {
        self.shared.server().is_unreachable = !is_reachable;
        if !is_reachable {
            self.drop_connection();
        }
    }

    pub fn drop_connection(&self) {
        self.shared.current.send_replace(None);
    }

    /// The open connection stops carrying anything, without saying so.
    pub fn silence_connection(&self) {
        let current = *self.shared.current.borrow();
        self.shared.server().silenced_session = current;
    }

    pub fn lose_acknowledgements(&self, loses: bool) {
        self.shared.server().loses_acknowledgements = loses;
    }

    /// The next submission is answered in this way, and takes nothing.
    pub fn answer_next_submission(&self, answer: SubmissionAnswer) {
        self.shared.server().directory.refusals.push_back(answer);
    }

    /// The next submission is taken, and its answer is lost.
    pub fn lose_next_submission_answer(&self) {
        self.shared.server().directory.loses_next_answer = true;
    }

    /// Submissions are taken at once and answered after this long.
    pub fn delay_submission_answers(&self, delay: Duration) {
        self.shared.server().directory.answer_delay = delay;
    }

    /// The next lookup of an account's devices fails in this way.
    pub fn fail_next_device_lookup(&self, failure: DeviceLookupFailure) {
        self.shared
            .server()
            .directory
            .lookup_failures
            .push_back(failure);
    }

    /// Submissions to other accounts that reached the server, taken or not.
    #[must_use]
    pub fn submissions(&self) -> usize {
        self.shared.server().directory.submitted.len()
    }

    /// When each of those reached Signal, for measuring how long a send takes.
    #[must_use]
    pub fn submission_times(&self) -> Vec<std::time::Instant> {
        self.shared.server().directory.submitted.clone()
    }

    /// Submissions to the sender's own account, which carry copies, taken or not.
    #[must_use]
    pub fn copies(&self) -> usize {
        self.shared.server().directory.copies
    }

    /// Lookups of an account's devices that reached the server.
    #[must_use]
    pub fn device_lookups(&self) -> usize {
        self.shared.server().directory.lookups
    }

    /// The next identity lookup fails in this way.
    pub fn fail_next_lookup(&self, failure: IdentityFailure) {
        self.shared.server().lookup_failures.push_back(failure);
    }

    /// Identity lookups get no answer for this long.
    pub fn delay_lookups(&self, delay: Duration) {
        self.shared.server().lookup_delay = delay;
    }

    /// Identity lookups begun so far.
    #[must_use]
    pub fn lookups(&self) -> usize {
        self.shared.server().lookups
    }

    /// A phone scans the newest code and offers its account.
    pub fn phone_scans(&self, account: AccountId, number: &str) {
        let code = self.shared.server().offered_codes;
        let number = PhoneNumber::parse(number);
        let scan = number.map(|number| (code, SimulatedScan { account, number }));
        self.shared.scans.send_replace(scan);
    }

    /// The next code cannot be offered.
    pub fn fail_next_code(&self, failure: LinkFailure) {
        self.shared.server().link_failures.push_back(failure);
    }

    /// The next registration fails. When the reply is lost, the device has been added.
    pub fn fail_next_registration(&self, failure: LinkFailure) {
        self.shared
            .server()
            .registration_failures
            .push_back(failure);
    }

    /// The phone removes the newest device.
    pub fn remove_device(&self) {
        {
            let mut server = self.shared.server();
            if let Some(password) = server.latest_password.clone() {
                server.removed.insert(password);
            }
        }
        self.drop_connection();
    }

    /// Devices added to an account.
    #[must_use]
    pub fn registrations(&self) -> usize {
        self.shared.server().registrations
    }

    #[must_use]
    pub fn offered_codes(&self) -> usize {
        self.shared.server().offered_codes
    }

    /// Codes whose connection is still open.
    #[must_use]
    pub fn open_codes(&self) -> usize {
        self.shared.server().open_codes
    }

    #[must_use]
    pub fn attempts(&self) -> Vec<Instant> {
        self.shared.server().attempts.clone()
    }

    #[must_use]
    pub fn open_connections(&self) -> usize {
        self.shared.server().open_connections
    }

    #[must_use]
    pub fn most_connections_at_once(&self) -> usize {
        self.shared.server().most_connections_at_once
    }

    #[must_use]
    pub fn checks(&self) -> usize {
        self.shared.server().checks
    }

    /// Whether a connection is open that still carries traffic.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        let current = *self.shared.current.borrow();
        current.is_some() && current != self.shared.server().silenced_session
    }

    /// Envelopes handed over, counting each delivery of the same message.
    #[must_use]
    pub fn delivered(&self) -> usize {
        self.shared.server().delivered
    }

    #[must_use]
    pub fn acknowledged(&self) -> usize {
        self.shared.server().acknowledged
    }
}

#[derive(Debug, Clone)]
pub struct SimulatedScan {
    account: AccountId,
    number: PhoneNumber,
}

impl ScannedAccount for SimulatedScan {
    fn account(&self) -> AccountId {
        self.account
    }

    fn phone_number(&self) -> &PhoneNumber {
        &self.number
    }
}

#[derive(Debug)]
pub struct SimulatedCode {
    shared: Arc<Shared>,
    number: usize,
    url: String,
    scans: watch::Receiver<Option<(usize, SimulatedScan)>>,
}

impl LinkCode for SimulatedCode {
    type Scan = SimulatedScan;

    fn url(&self) -> &str {
        &self.url
    }

    async fn scanned(&mut self) -> Result<SimulatedScan, LinkFailure> {
        let number = self.number;
        let scan = self
            .scans
            .wait_for(|scan| scan.as_ref().is_some_and(|(code, _)| *code == number))
            .await
            .map_err(|_closed| LinkFailure::Unreachable)?;
        scan.as_ref()
            .map(|(_, scan)| scan.clone())
            .ok_or(LinkFailure::Unreachable)
    }

    async fn close(self) {
        drop(self);
    }
}

impl Drop for SimulatedCode {
    fn drop(&mut self) {
        self.shared.server().open_codes -= 1;
    }
}

impl SignalService for SimulatedSignal {
    type Connection = SimulatedLink;
    type LinkCode = SimulatedCode;

    async fn offer_link(&self) -> Result<SimulatedCode, LinkFailure> {
        let delay = self.shared.server().connection_delay;
        sleep(delay).await;
        let number = {
            let mut server = self.shared.server();
            if let Some(failure) = server.link_failures.pop_front() {
                return Err(failure);
            }
            if server.is_unreachable {
                return Err(LinkFailure::Unreachable);
            }
            server.offered_codes += 1;
            server.open_codes += 1;
            server.offered_codes
        };
        Ok(SimulatedCode {
            shared: Arc::clone(&self.shared),
            number,
            url: format!("sgnl://linkdevice?uuid=simulated-{number}&pub_key=none"),
            scans: self.shared.scans.subscribe(),
        })
    }

    async fn register(&self, scan: SimulatedScan) -> Result<NewLink, LinkFailure> {
        let delay = self.shared.server().connection_delay;
        sleep(delay).await;
        let number = {
            let mut server = self.shared.server();
            if server.is_unreachable {
                return Err(LinkFailure::Unreachable);
            }
            let failure = server.registration_failures.pop_front();
            if let Some(failure) = failure
                && failure != LinkFailure::Uncertain
            {
                return Err(failure);
            }
            server.registrations += 1;
            server.latest_password = Some(format!("simulated-{}", server.registrations));
            if failure.is_some() {
                return Err(LinkFailure::Uncertain);
            }
            server.registrations
        };
        let record = |kind| ProtocolRecord {
            kind,
            id: 0,
            content: match kind {
                RecordKind::AccountIdentity | RecordKind::PhoneIdentity => our_identity_keys(),
                _ => u32::try_from(number).unwrap_or(1).to_be_bytes().to_vec(),
            },
        };
        let mut records = vec![
            record(RecordKind::AccountIdentity),
            record(RecordKind::PhoneIdentity),
            record(RecordKind::AccountRegistrationId),
            record(RecordKind::PhoneRegistrationId),
        ];
        let made = (self.shared.time)();
        records.extend(self.shared.server().keys.register(made));
        Ok(NewLink {
            credentials: Credentials {
                account: scan.account,
                device: DeviceId::new(2).ok_or(LinkFailure::Refused)?,
                password: format!("simulated-{number}"),
            },
            phone_identity: scan.account,
            records,
        })
    }

    async fn fetch_identity(&self, account: AccountId) -> Result<Identity, IdentityFailure> {
        let delay = {
            let mut server = self.shared.server();
            server.lookups += 1;
            server.connection_delay + server.lookup_delay
        };
        sleep(delay).await;
        let mut server = self.shared.server();
        if let Some(failure) = server.lookup_failures.pop_front() {
            return Err(failure);
        }
        if server.is_unreachable {
            return Err(IdentityFailure::Unreachable);
        }
        server
            .identities
            .iter()
            .find(|(known, _)| *known == account)
            .map(|(_, identity)| *identity)
            .ok_or(IdentityFailure::NoSuchAccount)
    }

    fn trust_roots(&self) -> Vec<[u8; IDENTITY_BYTES]> {
        self.shared.trust.roots()
    }

    async fn connect(&self, credentials: &Credentials) -> Result<SimulatedLink, ConnectFailure> {
        let delay = {
            let mut server = self.shared.server();
            server.attempts.push(Instant::now());
            server.connection_delay
        };
        sleep(delay).await;

        let session = {
            let mut server = self.shared.server();
            if let Some(failure) = server.refusals.pop_front() {
                return Err(failure);
            }
            if server.is_unreachable {
                return Err(ConnectFailure::Unreachable);
            }
            if server.removed.contains(&credentials.password) {
                return Err(ConnectFailure::NotLinked);
            }
            server.latest_password = Some(credentials.password.clone());
            server.directory.sender = Some((credentials.account, credentials.device));
            server.open_connections += 1;
            server.most_connections_at_once =
                server.most_connections_at_once.max(server.open_connections);
            server.next_session += 1;
            server.next_session
        };
        self.shared.current.send_replace(Some(session));

        let (mut intake, events) = intake::open(&self.shared.limits);
        let shared = Arc::clone(&self.shared);
        let mut current = self.shared.current.subscribe();
        drop(tokio::spawn(async move {
            tokio::select! {
                biased;
                _ = current.wait_for(|held| *held != Some(session)) => {}
                () = serve(&shared, &mut intake, session) => {}
            }
            intake.report_lost();
        }));
        Ok(SimulatedLink {
            shared: Arc::clone(&self.shared),
            events,
            session,
        })
    }
}

#[derive(Debug)]
pub struct SimulatedLink {
    shared: Arc<Shared>,
    events: Events,
    session: u64,
}

impl SignalConnection for SimulatedLink {
    type Requests = SimulatedRequests;

    fn requests(&self) -> SimulatedRequests {
        SimulatedRequests::new(Arc::clone(&self.shared), self.session)
    }

    async fn next_event(&mut self) -> ConnectionEvent {
        self.events.next().await
    }

    fn check(&mut self) {
        let is_silent = {
            let mut server = self.shared.server();
            server.checks += 1;
            server.silenced_session == Some(self.session)
        };
        if is_silent {
            let shared = Arc::clone(&self.shared);
            let session = self.session;
            drop(tokio::spawn(async move {
                sleep(CHECK_TIME_LIMIT).await;
                shared.end(session);
            }));
        }
    }

    async fn close(self) {
        drop(self);
    }
}

impl Drop for SimulatedLink {
    fn drop(&mut self) {
        self.shared.end(self.session);
        self.shared.server().open_connections -= 1;
    }
}
