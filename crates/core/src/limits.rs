//! Every limit that more than one part of sig-comm relies on.

use std::time::Duration;

pub const DEFAULT_DATA_BUDGET_BYTES: u64 = 50_000_000;
/// Kept free of new work, so that accepted work, session changes and maintenance can finish.
pub const DATA_RESERVE_BYTES: u64 = 5_000_000;
pub const MAXIMUM_STORED_KEY_BYTES: usize = 512;
pub const MAXIMUM_STORED_VALUE_BYTES: usize = 256 * 1024;
/// A session keeps a key for each message that never arrived, which can take it to several hundred
/// KiB. One that outgrows this is dropped, and the chat starts anew.
pub const MAXIMUM_SESSION_RECORD_BYTES: usize = 160 * 1024;
/// Keeps the write-ahead log, and so the data on disk, inside the budget.
pub const MAXIMUM_TRANSACTION_BYTES: usize = 1_000_000;
/// Each change can rewrite several pages, so their number is limited as well as their size.
pub const MAXIMUM_TRANSACTION_CHANGES: usize = 100;
pub const LOG_FILE_BYTES: u64 = 2_000_000;
pub const LOG_FILE_COUNT: u32 = 5;
pub const SETTINGS_FILE_BYTES: u64 = 256 * 1024;
pub const MAXIMUM_APPS: usize = 16;
pub const DEFAULT_SENDER_MESSAGES_PER_MINUTE: u32 = 20;
pub const MAXIMUM_SENDER_MESSAGES_PER_MINUTE: u32 = 1_000;
pub const DEFAULT_STATUS_CONNECTIONS: u32 = 4;
pub const MAXIMUM_STATUS_CONNECTIONS: u32 = 16;
/// Commands that may wait for the state thread before new ones are refused.
pub const STATE_QUEUE_LENGTH: usize = 64;
pub const CONTROL_LINE_BYTES: usize = 64 * 1024;
/// The longest answer to the administrator, whose lists name every contact and group.
pub const CONTROL_ANSWER_BYTES: usize = 128 * 1024;
/// The longest line between an app and the daemon, without its newline.
pub const APP_LINE_BYTES: usize = 1_048_576;
/// App connections that may be open before they have introduced themselves.
pub const PENDING_APP_CONNECTIONS: usize = 8;
pub const APP_HELLO_TIME_LIMIT: Duration = Duration::from_secs(5);
/// How long an app has to finish a line it has started, and to read what waits for it.
pub const APP_STALL_TIME_LIMIT: Duration = Duration::from_secs(30);
pub const STATUS_ANSWER_TIME_LIMIT: Duration = Duration::from_secs(1);
/// How often an app is told of changed health at most.
pub const APP_HEALTH_INTERVAL: Duration = Duration::from_secs(5);
pub const MAXIMUM_CLIENT_ID_BYTES: usize = 128;
pub const MAXIMUM_SCOPE_ID_BYTES: usize = 64;
pub const CONTROL_CONNECTIONS: usize = 4;
pub const CONTROL_REQUEST_TIME_LIMIT: Duration = Duration::from_secs(5);
pub const CONFIRMATION_TIME_LIMIT: Duration = Duration::from_mins(5);
/// How long one QR code is offered before a new one takes its place.
pub const LINK_CODE_LIFETIME: Duration = Duration::from_secs(45);
pub const LINK_ATTEMPT_TIME_LIMIT: Duration = Duration::from_mins(5);
/// How long Signal has to answer each step of linking.
pub const LINK_ANSWER_TIME_LIMIT: Duration = Duration::from_secs(30);
/// The phone's answer is a few hundred bytes.
pub const MAXIMUM_PROVISIONING_BYTES: usize = 64 * 1024;
/// What a linking connection may read without a message arriving: a handshake and one answer.
pub const MAXIMUM_LINKING_UNDELIVERED_BYTES: usize = 128 * 1024;
/// How long adding the device may take in all: connecting and the one request.
pub const LINK_REGISTRATION_TIME_LIMIT: Duration = Duration::from_secs(60);
/// How long the administrator's program waits for the next word while linking. The longest step is
/// the life of one code and the offer of the next.
pub const LINK_CLIENT_TIME_LIMIT: Duration = Duration::from_secs(90);
const _: () = assert!(MAXIMUM_LINKING_UNDELIVERED_BYTES > MAXIMUM_PROVISIONING_BYTES);
// Signal allows an account six devices, and writing to all of them is one change.
const _: () = assert!(6 * MAXIMUM_SESSION_RECORD_BYTES < MAXIMUM_TRANSACTION_BYTES);
const _: () = assert!(MAXIMUM_SESSION_RECORD_BYTES <= MAXIMUM_STORED_VALUE_BYTES);
const _: () = assert!(
    LINK_CLIENT_TIME_LIMIT.as_secs()
        > LINK_CODE_LIFETIME.as_secs() + LINK_ANSWER_TIME_LIMIT.as_secs()
);
const _: () = assert!(LINK_CLIENT_TIME_LIMIT.as_secs() > LINK_REGISTRATION_TIME_LIMIT.as_secs());

/// Strangers whose message is looked at in any stretch of the window. The rest are forgotten.
pub const UNKNOWN_SENDER_CHECKS: usize = 60;
pub const UNKNOWN_SENDER_CHECK_WINDOW: Duration = Duration::from_mins(1);
/// How many first messages one last resort key takes before it takes no more. It is replaced after
/// a day and a half, so only a flood reaches this.
pub const MAXIMUM_LAST_RESORT_USES: usize = 1_000;
/// How long Signal has to answer a request made over the daemon's connection.
pub const SIGNAL_REQUEST_TIME_LIMIT: Duration = Duration::from_secs(30);
/// How long Signal has to give an account's identity.
pub const IDENTITY_LOOKUP_TIME_LIMIT: Duration = Duration::from_secs(30);

pub const MAXIMUM_GROUPS: usize = 20;
pub const MAXIMUM_GROUP_MEMBERS: usize = 100;
/// How long a confirmation of a group's members is relied on.
pub const CONFIRMATION_LIFETIME: Duration = Duration::from_secs(60);
/// The shortest time between two questions about one group while a member waits for the answer.
pub const GROUP_ASKING_PAUSE: Duration = Duration::from_secs(10);
/// The same for a sender nobody knows, so that strangers cannot cause more work.
pub const GROUP_ASKING_PAUSE_FOR_STRANGERS: Duration = CONFIRMATION_LIFETIME;
/// A message waits no longer than this for Signal to confirm its group.
pub const LONGEST_GROUP_WAIT: Duration = Duration::from_secs(30);
/// How long Signal has to answer about one group, the credential included.
pub const GROUP_ANSWER_TIME_LIMIT: Duration = Duration::from_secs(10);
/// How long a command waits for that answer, which only comes while the daemon is connected.
pub const GROUP_QUESTION_TIME_LIMIT: Duration = Duration::from_secs(15);
/// A group's members, invited people and banned people all come in one answer.
pub const MAXIMUM_GROUP_ANSWER_BYTES: usize = 1_048_576;

/// The longest text one incoming message may carry.
pub const MAXIMUM_TEXT_BYTES: usize = 65_536;
/// The longest text one outgoing part carries. Signal's apps attach what is longer as a file.
pub const MAXIMUM_PART_BYTES: usize = 2_048;
/// The most parts one send may have.
pub const MAXIMUM_PARTS_PER_SEND: u16 = 5;
/// How long a send is tried for unless it asks for less.
pub const DEFAULT_SEND_LIFETIME: Duration = Duration::from_hours(24);
/// The answer listing the keys of an account's devices, which hold a post-quantum key each.
pub const MAXIMUM_DEVICE_KEYS_BYTES: usize = 64 * 1024;
/// More devices than Signal lets an account have.
pub const MAXIMUM_PEER_DEVICES: usize = 32;
/// How long a change that takes a send back waits for Signal's answer to it.
pub const WITHDRAWN_ANSWER_WAIT: Duration = Duration::from_secs(1);
/// How long Signal has to answer one submission.
pub const SUBMISSION_TIME_LIMIT: Duration = Duration::from_secs(30);
/// How long a delivery is remembered, so that a repeat of it makes nothing.
pub const DUPLICATE_WINDOW: Duration = Duration::from_hours(45 * 24);
/// How long an app may repeat that it has taken an event over.
pub const ACKNOWLEDGED_WINDOW: Duration = Duration::from_hours(24);
/// How long after its result a client ID still stands for its send.
pub const CLIENT_ID_WINDOW: Duration = Duration::from_hours(24);
/// Part attempts that may be made in any stretch of the window, retries among them.
pub const SEND_ATTEMPTS_PER_WINDOW: usize = 30;
pub const SEND_RATE_WINDOW: Duration = Duration::from_mins(1);
/// The stretch of time over which one sender's messages are counted.
pub const SENDER_RATE_WINDOW: Duration = Duration::from_mins(1);

/// Messages delivered by Signal and not yet dealt with, across the connection and the daemon.
pub const MAXIMUM_PENDING_ENVELOPES: usize = 64;
/// The memory those messages may take, together with what was read but not yet delivered.
pub const MAXIMUM_PENDING_ENVELOPE_BYTES: usize = 4_000_000;
/// Signal's server accepts at most 96 KiB of content in one message.
pub const MAXIMUM_ENVELOPE_BYTES: usize = 256 * 1024;
/// What HTTP/2 and the websocket may hold that is not yet part of a message.
pub const TRANSPORT_BUFFER_BYTES: usize = 2 * 1024 * 1024 + 128 * 1024;
/// Reading pauses after this many bytes without a whole message.
pub const MAXIMUM_UNDELIVERED_BYTES: usize = 512 * 1024;
/// The share of the pending bytes left for queued messages, beside the one waiting to be queued.
pub const MAXIMUM_QUEUED_ENVELOPE_BYTES: usize = MAXIMUM_PENDING_ENVELOPE_BYTES
    - TRANSPORT_BUFFER_BYTES
    - MAXIMUM_UNDELIVERED_BYTES
    - MAXIMUM_ENVELOPE_BYTES;
const _: () = assert!(MAXIMUM_QUEUED_ENVELOPE_BYTES >= MAXIMUM_ENVELOPE_BYTES);
const _: () = assert!(MAXIMUM_UNDELIVERED_BYTES > MAXIMUM_ENVELOPE_BYTES);

/// A stored collection with a limit on how many records it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Collection {
    IncomingMessages,
    OutgoingParts,
    PendingSenders,
    DuplicateRecords,
    Results,
    ClientIds,
    AcknowledgedIds,
    Contacts,
    ConnectionState,
    Account,
    ProtocolRecords,
    Suspensions,
    /// Which delivery made each waiting message, and who sent it.
    IncomingIndex,
    /// The duplicate records again, by when they arrived.
    DuplicateOrder,
    ChatTimers,
    /// When the recent messages of each sender arrived.
    SenderRates,
    DiscardCounters,
    /// The hold on sending, the last message time given out and the copies that did not get
    /// through.
    SendState,
    /// The encrypted copies of accepted parts that our other devices are still to get.
    SyncCopies,
    /// Deliveries thrown away unread, apart from the duplicate records so that strangers cannot
    /// push those out.
    DiscardedDeliveries,
    /// The discarded deliveries again, by when they arrived.
    DiscardedOrder,
    /// The budget applied last, which tells a smaller one from the same one.
    DataBudget,
    /// Which app has which chat, and what ties each app to its computer account.
    Routes,
    /// The results of what apps sent, until each app takes its own over.
    AppResults,
    /// The acknowledged IDs again, by when they were acknowledged.
    AcknowledgedOrder,
    /// The client IDs of sends that have their result, by when they got it.
    ClientIdOrder,
    /// Which app asked for each send that has no result yet.
    AppSends,
    /// When the daemon started and how each run ended.
    RunHistory,
    /// The approved groups and their members as Signal last gave them.
    Groups,
    /// The identity each member who is no contact was first seen with.
    MemberIdentities,
    /// Accounts whose approval was taken back, so that no group lets them in again.
    Revocations,
}

impl Collection {
    pub const ALL: [Self; 31] = [
        Self::IncomingMessages,
        Self::OutgoingParts,
        Self::PendingSenders,
        Self::DuplicateRecords,
        Self::Results,
        Self::ClientIds,
        Self::AcknowledgedIds,
        Self::Contacts,
        Self::ConnectionState,
        Self::Account,
        Self::ProtocolRecords,
        Self::Suspensions,
        Self::IncomingIndex,
        Self::DuplicateOrder,
        Self::ChatTimers,
        Self::SenderRates,
        Self::DiscardCounters,
        Self::SendState,
        Self::SyncCopies,
        Self::DiscardedDeliveries,
        Self::DiscardedOrder,
        Self::DataBudget,
        Self::Routes,
        Self::AppResults,
        Self::AcknowledgedOrder,
        Self::ClientIdOrder,
        Self::AppSends,
        Self::RunHistory,
        Self::Groups,
        Self::MemberIdentities,
        Self::Revocations,
    ];

    #[must_use]
    pub const fn limit(self) -> usize {
        match self {
            Self::IncomingMessages
            | Self::OutgoingParts
            | Self::Contacts
            | Self::IncomingIndex
            | Self::ChatTimers
            | Self::SenderRates
            | Self::SyncCopies
            | Self::AppSends => 500,
            Self::PendingSenders => 100,
            Self::DuplicateRecords
            | Self::ClientIds
            | Self::DuplicateOrder
            | Self::ClientIdOrder => 50_000,
            // Each reason and the repairs, in all and for each app.
            Self::DiscardCounters => 300,
            Self::Results
            | Self::Suspensions
            | Self::DiscardedDeliveries
            | Self::DiscardedOrder
            | Self::AppResults => 1_000,
            // Revocations are kept for as long as the data is, so their room is generous.
            Self::AcknowledgedIds
            | Self::ProtocolRecords
            | Self::AcknowledgedOrder
            | Self::Revocations => 10_000,
            Self::ConnectionState | Self::SendState => 4,
            // One record, and room for that of a new link before the old one is retired.
            Self::Routes => 2,
            Self::Account | Self::DataBudget | Self::RunHistory => 1,
            // The approved ones, and those of an earlier link until they are retired.
            Self::Groups => 2 * MAXIMUM_GROUPS,
            Self::MemberIdentities => 2 * MAXIMUM_GROUPS * MAXIMUM_GROUP_MEMBERS,
        }
    }

    /// Whether its records belong to one link and are retired when another takes its place.
    #[must_use]
    pub const fn is_retired_on_relink(self) -> bool {
        matches!(
            self,
            Self::IncomingMessages
                | Self::OutgoingParts
                | Self::PendingSenders
                | Self::DuplicateRecords
                | Self::AcknowledgedIds
                | Self::Contacts
                | Self::ProtocolRecords
                | Self::IncomingIndex
                | Self::DuplicateOrder
                | Self::ChatTimers
                | Self::SenderRates
                | Self::SyncCopies
                | Self::DiscardedDeliveries
                | Self::DiscardedOrder
                | Self::Routes
                | Self::AppResults
                | Self::AcknowledgedOrder
                | Self::ClientIds
                | Self::ClientIdOrder
                | Self::AppSends
                | Self::Groups
        )
    }

    /// Whether its records carry message text or secrets, which must not linger once they are
    /// replaced or removed.
    #[must_use]
    pub const fn holds_sensitive_content(self) -> bool {
        matches!(
            self,
            Self::IncomingMessages
                | Self::OutgoingParts
                | Self::Account
                | Self::ProtocolRecords
                | Self::SyncCopies
                | Self::ClientIds
                | Self::Groups
        )
    }

    /// The number that marks the collection in stored data, so it never changes.
    #[must_use]
    pub const fn stored_code(self) -> i64 {
        match self {
            Self::IncomingMessages => 1,
            Self::OutgoingParts => 2,
            Self::PendingSenders => 3,
            Self::DuplicateRecords => 4,
            Self::Results => 5,
            Self::ClientIds => 6,
            Self::AcknowledgedIds => 7,
            Self::Contacts => 8,
            Self::ConnectionState => 9,
            Self::Account => 10,
            Self::ProtocolRecords => 11,
            Self::Suspensions => 12,
            Self::IncomingIndex => 13,
            Self::DuplicateOrder => 14,
            Self::ChatTimers => 15,
            Self::SenderRates => 16,
            Self::DiscardCounters => 17,
            Self::SendState => 18,
            Self::SyncCopies => 19,
            Self::DiscardedDeliveries => 20,
            Self::DiscardedOrder => 21,
            Self::DataBudget => 22,
            Self::Routes => 23,
            Self::AppResults => 24,
            Self::AcknowledgedOrder => 25,
            Self::ClientIdOrder => 26,
            Self::AppSends => 27,
            Self::RunHistory => 28,
            Self::Groups => 29,
            Self::MemberIdentities => 30,
            Self::Revocations => 31,
        }
    }
}
