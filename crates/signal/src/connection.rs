//! The connection to Signal, through Signal's own library and its own server verification.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use http::header::RETRY_AFTER;
use http::{HeaderMap, HeaderName, Method, StatusCode, uri::PathAndQuery};
use libsignal_net::chat::server_requests::ServerEvent;
use libsignal_net::chat::ws::{EventListener, ListenerEvent};
use libsignal_net::chat::{
    AuthenticatedChatHeaders, ChatConnection, ChatHeaders, ConnectError, GrpcOverride,
    LanguageList, Request,
};
use libsignal_net::connect_state::{ConnectState, ConnectionResources, SUGGESTED_CONNECT_CONFIG};
use libsignal_net::env::constants::{CHAT_PROVISIONING_PATH, CHAT_WEBSOCKET_PATH};
use libsignal_net::env::{PROD, StaticIpOrder, UserAgent};
use libsignal_net::infra::dns::DnsResolver;
use libsignal_net::infra::route::{
    DirectOrProxyMode, DirectOrProxyProvider, PreconnectingFactory, RouteProvider, TransportRoute,
    UnresolvedHttpsServiceRoute,
};
use libsignal_net::infra::utils::no_network_change_events;
use libsignal_net::infra::{EnableDomainFronting, OverrideNagleAlgorithm};
use libsignal_protocol::{Aci, DeviceId};
use sig_comm_core::account::{Credentials, NewLink};
use sig_comm_core::group::GroupKey;
use sig_comm_core::key_supply::{DeviceBundle, KeyCounts, KeyUpload};
use sig_comm_core::limits::{
    GROUP_ANSWER_TIME_LIMIT, MAXIMUM_LINKING_UNDELIVERED_BYTES, MAXIMUM_UNDELIVERED_BYTES,
    SIGNAL_REQUEST_TIME_LIMIT,
};
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::signal_service::{
    ConnectFailure, ConnectionEvent, ConnectionLost, GroupFailure, GroupState, IdentityFailure,
    LinkFailure, RequestFailure, SignalConnection, SignalRequests, SignalService,
};
use sig_comm_core::submission::{DeviceLookupFailure, Submission};
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_core::trust::{IDENTITY_BYTES, Identity};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at, timeout};
use zkgroup::ServerPublicParams;

use crate::devices;
use crate::groups::{self, CredentialCache, GroupService, Reply};
use crate::identity;
use crate::intake::{self, Events, Intake, Limits};
use crate::key_requests;
use crate::provisioning::{self, PendingLink, PhoneAnswer};
use crate::register_device;
use crate::sender;
use crate::submit;
use crate::transport::{MeteredConnectorFactory, ReadBudget};

/// How long Signal has to answer whether a connection still works.
const CHECK_TIME_LIMIT: Duration = Duration::from_secs(5);
/// A quiet connection is asked for an answer this often. The library's own pings are too small to
/// be seen here, and the answer gives the read budget a fresh start.
pub const KEEPALIVE_INTERVAL: Duration = Duration::from_mins(5);
/// How long closing may take before the connection is simply dropped.
pub(crate) const CLOSE_TIME_LIMIT: Duration = Duration::from_secs(2);
const LOG_TAG: &str = "sig-comm";
/// The requests libsignal would otherwise send over a second channel. Signal's answers to them are
/// classed as this channel gives them.
const OVER_THE_SOCKET: [&str; 1] = ["MessagesSendMessage"];

type Transports = PreconnectingFactory<TransportRoute, MeteredConnectorFactory>;

/// How libsignal presents a linked device. Nothing when the device number is one it refuses.
fn headers(credentials: &Credentials) -> Option<ChatHeaders> {
    Some(ChatHeaders::Auth(AuthenticatedChatHeaders {
        aci: Aci::from_uuid_bytes(*credentials.account.bytes()),
        device_id: DeviceId::new(credentials.device.number()).ok()?,
        password: credentials.password.clone(),
        receive_stories: false.into(),
        languages: LanguageList::default(),
    }))
}

/// The status a request from Signal is answered with.
pub(crate) const fn http_ok() -> StatusCode {
    StatusCode::OK
}

/// A linking step that could not connect.
const fn link_failure(failure: ConnectFailure) -> LinkFailure {
    match failure {
        ConnectFailure::DelayRequested(length) => LinkFailure::DelayRequested(length),
        ConnectFailure::VersionExpired => LinkFailure::VersionExpired,
        ConnectFailure::NotLinked | ConnectFailure::Unreachable => LinkFailure::Unreachable,
    }
}

const fn identity_failure(failure: ConnectFailure) -> IdentityFailure {
    match failure {
        ConnectFailure::DelayRequested(length) => IdentityFailure::DelayRequested(length),
        ConnectFailure::VersionExpired => IdentityFailure::VersionExpired,
        ConnectFailure::NotLinked | ConnectFailure::Unreachable => IdentityFailure::Unreachable,
    }
}

/// The connections for one purpose, and what they may read ahead of delivery.
struct Line {
    connect_state: Mutex<ConnectState<Transports>>,
    budget: Arc<ReadBudget>,
}

impl Line {
    fn reading_at_most(bytes: usize) -> Self {
        let budget = ReadBudget::new(bytes);
        let connectors = MeteredConnectorFactory::new(Arc::clone(&budget));
        let transports = PreconnectingFactory::new(connectors, Duration::ZERO);
        Self {
            connect_state: ConnectState::new_with_transport_connector(
                SUGGESTED_CONNECT_CONFIG,
                transports,
            ),
            budget,
        }
    }

    /// For a connection that only carries this side's requests.
    fn ignoring(&self) -> EventListener {
        let budget = Arc::clone(&self.budget);
        Box::new(move |_event| budget.delivered())
    }
}

/// What reading a group needs beside the connection for messages.
struct Groups {
    names: DnsResolver,
    params: ServerPublicParams,
    credentials: CredentialCache,
}

/// Signal's production service. Nothing can point it elsewhere or relax how it is verified.
pub struct SignalNetwork {
    messages: Line,
    /// Apart, so that messages waiting for room do not hold up linking and lookups.
    requests: Line,
    names: DnsResolver,
    groups: Arc<Groups>,
    limits: Limits,
    user_agent: UserAgent,
}

impl fmt::Debug for SignalNetwork {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SignalNetwork")
            .finish_non_exhaustive()
    }
}

impl Default for SignalNetwork {
    fn default() -> Self {
        Self::new()
    }
}

impl SignalNetwork {
    #[must_use]
    pub fn new() -> Self {
        let names = DnsResolver::new_with_static_fallback(
            PROD.static_fallback(StaticIpOrder::HARDCODED),
            &no_network_change_events(),
        );
        Self {
            messages: Line::reading_at_most(MAXIMUM_UNDELIVERED_BYTES),
            requests: Line::reading_at_most(MAXIMUM_LINKING_UNDELIVERED_BYTES),
            groups: Arc::new(Groups {
                names: names.clone(),
                params: groups::production_params(),
                credentials: CredentialCache::default(),
            }),
            names,
            limits: Limits::default(),
            user_agent: UserAgent::with_libsignal_version(concat!(
                "sig-comm/",
                env!("CARGO_PKG_VERSION")
            )),
        }
    }

    /// Connects to the server at `address` in place of Signal's, verified in exactly the same way.
    #[cfg(feature = "simulation")]
    pub async fn connect_at(
        &self,
        address: std::net::SocketAddr,
    ) -> Result<ChatLink, ConnectFailure> {
        use libsignal_net::infra::route::{DirectOrProxyRoute, RouteProviderExt, UnresolvedHost};

        let routes = production_routes().map_routes(move |mut route| {
            if let DirectOrProxyRoute::Direct(tcp) = &mut route.inner.inner {
                tcp.address = UnresolvedHost(address.ip().to_string().into());
                tcp.port = std::num::NonZeroU16::new(address.port()).unwrap_or(tcp.port);
            }
            route
        });
        let (intake, events) = intake::open(&self.limits);
        let listener = listener(intake, Arc::clone(&self.messages.budget), Handle::current());
        let chat = self
            .open(&self.messages, routes, CHAT_WEBSOCKET_PATH, None, listener)
            .await?;
        Ok(ChatLink::new(
            chat,
            events,
            Arc::clone(&self.messages.budget),
            Arc::clone(&self.groups),
        ))
    }

    /// Offers a linking code over the library's own stand-in for Signal's server.
    #[cfg(feature = "simulation")]
    pub fn offer_link_to_fake(
        &self,
    ) -> (
        impl Future<Output = Result<PendingLink, LinkFailure>> + Send,
        libsignal_net::chat::fake::FakeChatRemote,
    ) {
        let (listener, incoming) = provisioning::listener(Arc::clone(&self.requests.budget));
        let options = libsignal_net::chat::fake::FakeChatOptions::default();
        let (chat, remote) = ChatConnection::new_fake(Handle::current(), listener, options);
        (provisioning::offer(chat, incoming), remote)
    }

    /// Registers over the library's own stand-in for Signal's server.
    #[cfg(feature = "simulation")]
    pub fn register_to_fake(
        &self,
        answer: PhoneAnswer,
    ) -> (
        impl Future<Output = Result<NewLink, LinkFailure>> + Send,
        libsignal_net::chat::fake::FakeChatRemote,
    ) {
        let options = libsignal_net::chat::fake::FakeChatOptions::default();
        let listener = self.requests.ignoring();
        let (chat, remote) = ChatConnection::new_fake(Handle::current(), listener, options);
        (
            async move { register_device::register(&chat, answer).await },
            remote,
        )
    }

    /// Looks up an identity over the library's own stand-in for Signal's server.
    #[cfg(feature = "simulation")]
    pub fn fetch_identity_to_fake(
        &self,
        account: AccountId,
    ) -> (
        impl Future<Output = Result<Identity, IdentityFailure>> + Send,
        libsignal_net::chat::fake::FakeChatRemote,
    ) {
        let options = libsignal_net::chat::fake::FakeChatOptions::default();
        let listener = self.requests.ignoring();
        let (chat, remote) = ChatConnection::new_fake(Handle::current(), listener, options);
        (async move { identity::fetch(&chat, account).await }, remote)
    }

    #[cfg(feature = "simulation")]
    #[must_use]
    pub fn read_budget(&self) -> Arc<ReadBudget> {
        Arc::clone(&self.messages.budget)
    }

    #[cfg(feature = "simulation")]
    #[must_use]
    pub fn linking_budget(&self) -> Arc<ReadBudget> {
        Arc::clone(&self.requests.budget)
    }

    /// Connects to the library's own stand-in for Signal's server.
    #[cfg(feature = "simulation")]
    #[must_use]
    pub fn connect_to_fake(
        &self,
        mut options: libsignal_net::chat::fake::FakeChatOptions<'_>,
    ) -> (ChatLink, libsignal_net::chat::fake::FakeChatRemote) {
        options.grpc_overrides.extend(OVER_THE_SOCKET);
        let (intake, events) = intake::open(&self.limits);
        let listener = listener(intake, Arc::clone(&self.messages.budget), Handle::current());
        let (chat, remote) = ChatConnection::new_fake(Handle::current(), listener, options);
        (
            ChatLink::new(
                chat,
                events,
                Arc::clone(&self.messages.budget),
                Arc::clone(&self.groups),
            ),
            remote,
        )
    }

    async fn open(
        &self,
        line: &Line,
        routes: impl RouteProvider<Route = UnresolvedHttpsServiceRoute> + Send,
        path: &'static str,
        headers: Option<ChatHeaders>,
        listener: EventListener,
    ) -> Result<ChatConnection, ConnectFailure> {
        line.budget.delivered();
        let network_changes = no_network_change_events();
        let resources = ConnectionResources {
            connect_state: &line.connect_state,
            dns_resolver: &self.names,
            network_change_event: &network_changes,
            confirmation_header_name: PROD
                .chat_domain_config
                .connect
                .confirmation_header_name
                .map(HeaderName::from_static),
        };
        let pending = ChatConnection::start_connect_with(
            resources,
            PROD.chat_domain_config.connect.service,
            routes,
            path,
            &self.user_agent,
            PROD.chat_ws_config,
            headers,
            LOG_TAG,
        )
        .await
        .map_err(|error| failure_of(&error))?;

        Ok(ChatConnection::finish_connect(
            Handle::current(),
            pending,
            HashMap::from(OVER_THE_SOCKET.map(|name| (name, GrpcOverride::UseWs))),
            false,
            listener,
        ))
    }
}

fn production_routes() -> impl RouteProvider<Route = UnresolvedHttpsServiceRoute> + Send {
    DirectOrProxyProvider {
        inner: PROD.chat_domain_config.connect.route_provider(
            EnableDomainFronting::No,
            OverrideNagleAlgorithm::UseSystemDefault,
        ),
        mode: DirectOrProxyMode::DirectOnly,
    }
}

impl SignalService for SignalNetwork {
    type Connection = ChatLink;
    type LinkCode = PendingLink;

    async fn connect(&self, credentials: &Credentials) -> Result<ChatLink, ConnectFailure> {
        let headers = headers(credentials).ok_or(ConnectFailure::NotLinked)?;
        let (intake, events) = intake::open(&self.limits);
        let listener = listener(intake, Arc::clone(&self.messages.budget), Handle::current());
        let chat = self
            .open(
                &self.messages,
                production_routes(),
                CHAT_WEBSOCKET_PATH,
                Some(headers),
                listener,
            )
            .await?;
        Ok(ChatLink::new(
            chat,
            events,
            Arc::clone(&self.messages.budget),
            Arc::clone(&self.groups),
        ))
    }

    async fn offer_link(&self) -> Result<PendingLink, LinkFailure> {
        let (listener, incoming) = provisioning::listener(Arc::clone(&self.requests.budget));
        let chat = self
            .open(
                &self.requests,
                production_routes(),
                CHAT_PROVISIONING_PATH,
                None,
                listener,
            )
            .await
            .map_err(link_failure)?;
        provisioning::offer(chat, incoming).await
    }

    async fn register(&self, answer: PhoneAnswer) -> Result<NewLink, LinkFailure> {
        let chat = self
            .open(
                &self.requests,
                production_routes(),
                CHAT_WEBSOCKET_PATH,
                None,
                self.requests.ignoring(),
            )
            .await
            .map_err(link_failure)?;
        let outcome = register_device::register(&chat, answer).await;
        let _unanswered = timeout(CLOSE_TIME_LIMIT, chat.disconnect()).await;
        outcome
    }

    async fn fetch_identity(&self, account: AccountId) -> Result<Identity, IdentityFailure> {
        let chat = self
            .open(
                &self.requests,
                production_routes(),
                CHAT_WEBSOCKET_PATH,
                None,
                self.requests.ignoring(),
            )
            .await
            .map_err(identity_failure)?;
        let outcome = identity::fetch(&chat, account).await;
        let _unanswered = timeout(CLOSE_TIME_LIMIT, chat.disconnect()).await;
        outcome
    }

    fn trust_roots(&self) -> Vec<[u8; IDENTITY_BYTES]> {
        sender::production_trust_roots()
    }
}

/// Why a connection attempt failed, as far as it changes what to do next.
#[must_use]
pub fn failure_of(error: &ConnectError) -> ConnectFailure {
    match error {
        ConnectError::AppExpired => ConnectFailure::VersionExpired,
        ConnectError::DeviceDeregistered => ConnectFailure::NotLinked,
        ConnectError::RetryLater(later) => {
            ConnectFailure::DelayRequested(Duration::from_secs(later.retry_after_seconds.into()))
        }
        ConnectError::Timeout
        | ConnectError::AllAttemptsFailed
        | ConnectError::InvalidConnectionConfiguration
        | ConnectError::WebSocket(_) => ConnectFailure::Unreachable,
    }
}

fn time_of(epoch_milliseconds: u64) -> SystemTime {
    let since = Duration::from_millis(epoch_milliseconds);
    SystemTime::UNIX_EPOCH
        .checked_add(since)
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// The library calls this off the async threads, and reads no further until it returns.
fn listener(mut intake: Intake, budget: Arc<ReadBudget>, runtime: Handle) -> EventListener {
    Box::new(move |event| {
        budget.delivered();
        if matches!(event, ListenerEvent::Finished(_)) {
            intake.report_lost();
            return;
        }
        match ServerEvent::try_from(event) {
            Ok(ServerEvent::ServerTimestamp(time)) => {
                let time = time_of(time.epoch_millis());
                runtime.block_on(intake.report(ConnectionEvent::ServerTime(time)));
            }
            Ok(ServerEvent::IncomingMessage {
                envelope,
                server_delivery_timestamp,
                send_ack,
                request_id: _,
            }) => {
                let delivered_at = time_of(server_delivery_timestamp.epoch_millis());
                let acknowledge = move || send_ack(StatusCode::OK).map_err(|_cause| ConnectionLost);
                runtime.block_on(intake.take_in(envelope.to_vec(), delivered_at, acknowledge));
            }
            Ok(ServerEvent::QueueEmpty) => {
                runtime.block_on(intake.report(ConnectionEvent::QueueEmptied));
            }
            // Alerts carry nothing sig-comm acts on, and unknown requests are not answered.
            Ok(ServerEvent::Alerts(_) | ServerEvent::Stopped(_)) | Err(_) => {}
        }
    })
}

/// Requests over the connection for messages. Signal answers them between the messages.
#[derive(Clone)]
pub struct ChatRequests {
    chat: Arc<ChatConnection>,
    budget: Arc<ReadBudget>,
    groups: Arc<Groups>,
}

impl fmt::Debug for ChatRequests {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ChatRequests")
            .finish_non_exhaustive()
    }
}

impl ChatRequests {
    /// An answer, like a message, shows that what was read was used.
    fn answered<T>(&self, outcome: Result<T, RequestFailure>) -> Result<T, RequestFailure> {
        if !matches!(outcome, Err(RequestFailure::Unreachable)) {
            self.budget.delivered();
        }
        outcome
    }
}

impl SignalRequests for ChatRequests {
    async fn key_counts(&self, identity: OurIdentity) -> Result<KeyCounts, RequestFailure> {
        self.answered(key_requests::counts(&self.chat, identity).await)
    }

    async fn upload_keys(
        &self,
        identity: OurIdentity,
        keys: KeyUpload,
    ) -> Result<(), RequestFailure> {
        self.answered(key_requests::upload(&self.chat, identity, &keys).await)
    }

    async fn device_keys(
        &self,
        account: AccountId,
    ) -> Result<Vec<DeviceBundle>, DeviceLookupFailure> {
        let devices = devices::fetch(&self.chat, account).await;
        if !matches!(devices, Err(DeviceLookupFailure::Unavailable)) {
            self.budget.delivered();
        }
        devices
    }

    async fn group(&self, ours: AccountId, key: GroupKey) -> Result<GroupState, GroupFailure> {
        let lookup = groups::look_up(
            self,
            &self.groups.params,
            &self.groups.credentials,
            ours,
            key,
            SystemTime::now(),
        );
        timeout(GROUP_ANSWER_TIME_LIMIT, lookup)
            .await
            .unwrap_or(Err(GroupFailure::Unreachable))
    }

    async fn submit(&self, submission: Submission) -> SubmissionAnswer {
        let answer = submit::submit(&self.chat, &submission).await;
        if answer != SubmissionAnswer::InDoubt {
            self.budget.delivered();
        }
        answer
    }
}

impl GroupService for ChatRequests {
    async fn credentials(&self, path: String) -> Result<Reply, GroupFailure> {
        let path = PathAndQuery::try_from(path).map_err(|_cause| GroupFailure::Refused)?;
        let request = Request {
            method: Method::GET,
            path,
            headers: HeaderMap::new(),
            body: None,
        };
        let response = self
            .chat
            .send(request, SIGNAL_REQUEST_TIME_LIMIT)
            .await
            .map_err(|_cause| GroupFailure::Unreachable)?;
        self.budget.delivered();
        Ok(Reply {
            status: response.status.as_u16(),
            retry_after: response
                .headers
                .get(RETRY_AFTER)
                .map(|_named| register_device::requested_delay(&response)),
            body: response.body.map_or_else(Vec::new, Vec::from),
        })
    }

    async fn group(&self, authorization: String) -> Result<Reply, GroupFailure> {
        groups::storage::get_group(&self.groups.names, &authorization).await
    }
}

pub struct ChatLink {
    chat: Arc<ChatConnection>,
    events: Events,
    budget: Arc<ReadBudget>,
    groups: Arc<Groups>,
    keepalive: Interval,
    question: Option<JoinHandle<()>>,
}

impl ChatLink {
    fn new(
        chat: ChatConnection,
        events: Events,
        budget: Arc<ReadBudget>,
        groups: Arc<Groups>,
    ) -> Self {
        let mut keepalive = interval_at(Instant::now() + KEEPALIVE_INTERVAL, KEEPALIVE_INTERVAL);
        keepalive.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Self {
            chat: Arc::new(chat),
            events,
            budget,
            groups,
            keepalive,
            question: None,
        }
    }
}

impl fmt::Debug for ChatLink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("ChatLink").finish_non_exhaustive()
    }
}

impl SignalConnection for ChatLink {
    type Requests = ChatRequests;

    fn requests(&self) -> ChatRequests {
        ChatRequests {
            chat: Arc::clone(&self.chat),
            budget: Arc::clone(&self.budget),
            groups: Arc::clone(&self.groups),
        }
    }

    async fn next_event(&mut self) -> ConnectionEvent {
        loop {
            tokio::select! {
                event = self.events.next() => return event,
                _ = self.keepalive.tick() => self.check(),
            }
        }
    }

    fn check(&mut self) {
        // While nothing can be processed an answer may never come, and one question is enough.
        if self
            .question
            .as_ref()
            .is_some_and(|question| !question.is_finished())
        {
            return;
        }
        let chat = Arc::clone(&self.chat);
        let budget = Arc::clone(&self.budget);
        let checking = async move {
            let question = Request {
                method: Method::GET,
                path: PathAndQuery::from_static("/v1/keepalive"),
                headers: HeaderMap::new(),
                body: None,
            };
            if chat.send(question, CHECK_TIME_LIMIT).await.is_ok() {
                budget.delivered();
            } else {
                chat.disconnect().await;
            }
        };
        // The connection reports the outcome, so the task itself is not awaited.
        self.question = Some(tokio::spawn(checking));
    }

    async fn close(mut self) {
        self.events.close();
        // A server that does not answer the goodbye does not delay a stop.
        let _unanswered = timeout(CLOSE_TIME_LIMIT, self.chat.disconnect()).await;
    }
}
