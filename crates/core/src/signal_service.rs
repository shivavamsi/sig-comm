//! What sig-comm needs from Signal. The real adapter and the simulation both provide it.

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::account::{Credentials, NewLink};
use crate::group::{GroupKey, Membership};
use crate::key_supply::{DeviceBundle, KeyCounts, KeyUpload};
use crate::link::AccountId;
use crate::phone_number::PhoneNumber;
use crate::protocol_records::OurIdentity;
use crate::submission::{DeviceLookupFailure, Submission};
use crate::submission_answer::SubmissionAnswer;
use crate::trust::{IDENTITY_BYTES, Identity};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectFailure {
    /// There is no linked account to connect with.
    NotLinked,
    Unreachable,
    /// Signal asked for no new attempt before this much time has passed.
    DelayRequested(Duration),
    VersionExpired,
}

/// The connection ended before an acknowledgement could be sent, so Signal will deliver again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionLost;

#[derive(Debug)]
pub enum ConnectionEvent {
    /// Signal's time of day, sent when a connection opens.
    ServerTime(SystemTime),
    Envelope(Envelope),
    /// Every message Signal had been holding has been delivered.
    QueueEmptied,
    Lost,
}

type Acknowledge = Box<dyn FnOnce() -> Result<(), ConnectionLost> + Send>;

/// An encrypted message as Signal delivered it. It takes up room in the intake until it is
/// dropped, and Signal keeps it until it is acknowledged.
pub struct Envelope {
    content: Vec<u8>,
    delivered_at: SystemTime,
    acknowledge: Acknowledge,
    _room: Box<dyn Send>,
}

impl Envelope {
    #[must_use]
    pub fn new(
        content: Vec<u8>,
        delivered_at: SystemTime,
        acknowledge: impl FnOnce() -> Result<(), ConnectionLost> + Send + 'static,
        room: impl Send + 'static,
    ) -> Self {
        Self {
            content,
            delivered_at,
            acknowledge: Box::new(acknowledge),
            _room: Box::new(room),
        }
    }

    #[must_use]
    pub fn content(&self) -> &[u8] {
        &self.content
    }

    #[must_use]
    pub const fn delivered_at(&self) -> SystemTime {
        self.delivered_at
    }

    /// Lets Signal forget the message. Call only after what it carried is committed.
    ///
    /// # Errors
    /// Fails when the connection that delivered it has ended.
    pub fn acknowledge(self) -> Result<(), ConnectionLost> {
        (self.acknowledge)()
    }
}

/// The content is never shown, not even encrypted.
impl fmt::Debug for Envelope {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Envelope")
            .field("bytes", &self.content.len())
            .finish_non_exhaustive()
    }
}

/// Why a step of linking failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkFailure {
    /// Signal could not be reached, or the connection ended before the phone answered.
    Unreachable,
    DelayRequested(Duration),
    VersionExpired,
    /// What Signal or the phone sent cannot be read or trusted.
    BadAnswer,
    /// Signal refused the device, and did not add it.
    Refused,
    /// The account has no room for another device.
    TooManyDevices,
    /// The request was sent and no usable reply came: the phone may list the device.
    Uncertain,
}

/// Why the identity of an account could not be had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityFailure {
    /// Signal could not be reached, or no answer arrived.
    Unreachable,
    DelayRequested(Duration),
    VersionExpired,
    /// Signal holds no identity under this ID.
    NoSuchAccount,
    /// What Signal sent cannot be read.
    BadAnswer,
}

/// What the phone said about the account it offers to link.
pub trait ScannedAccount: Send {
    fn account(&self) -> AccountId;

    fn phone_number(&self) -> &PhoneNumber;
}

/// One QR code, and the wait for a phone to scan it.
pub trait LinkCode: Send {
    type Scan: ScannedAccount;

    /// The text of the QR code. Whoever sees it can answer it.
    fn url(&self) -> &str;

    /// Waits for the phone. Dropping the wait loses nothing.
    fn scanned(&mut self) -> impl Future<Output = Result<Self::Scan, LinkFailure>> + Send;

    fn close(self) -> impl Future<Output = ()> + Send;
}

pub trait SignalService: Send + Sync + 'static {
    type Connection: SignalConnection;
    type LinkCode: LinkCode;

    fn connect(
        &self,
        credentials: &Credentials,
    ) -> impl Future<Output = Result<Self::Connection, ConnectFailure>> + Send;

    fn offer_link(&self) -> impl Future<Output = Result<Self::LinkCode, LinkFailure>> + Send;

    /// Adds this daemon to the account of the phone that scanned.
    fn register(
        &self,
        scan: <Self::LinkCode as LinkCode>::Scan,
    ) -> impl Future<Output = Result<NewLink, LinkFailure>> + Send;

    /// The identity Signal holds for `account` now. Nothing is sent to that account.
    fn fetch_identity(
        &self,
        account: AccountId,
    ) -> impl Future<Output = Result<Identity, IdentityFailure>> + Send;

    /// The public keys under which Signal signs the certificates of sealed senders.
    fn trust_roots(&self) -> Vec<[u8; IDENTITY_BYTES]>;
}

/// Why a request made over the daemon's connection got no usable answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestFailure {
    /// No answer arrived, or Signal failed. The request may have taken effect.
    Unreachable,
    DelayRequested(Duration),
    /// Signal turned the request down.
    Refused,
    /// What Signal sent cannot be read.
    BadAnswer,
}

/// What Signal's group service says about one group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupState {
    /// Written by the group's members, so it is shown as any other text from outside.
    pub title: String,
    pub membership: Membership,
    /// An administrator of the group ended it.
    pub has_ended: bool,
}

/// Why Signal did not say who is in a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupFailure {
    Unreachable,
    DelayRequested(Duration),
    /// The account is not in the group.
    NotAMember,
    NoSuchGroup,
    Refused,
    /// What Signal sent cannot be read, or is not about this group.
    BadAnswer,
}

/// Requests made over the daemon's connection. They get no answer once it has ended.
pub trait SignalRequests: Clone + Send + Sync + 'static {
    /// How many one-time keys of each kind Signal still holds for `identity`.
    fn key_counts(
        &self,
        identity: OurIdentity,
    ) -> impl Future<Output = Result<KeyCounts, RequestFailure>> + Send;

    /// Gives Signal the public halves. A kind left empty stays as Signal has it.
    fn upload_keys(
        &self,
        identity: OurIdentity,
        keys: KeyUpload,
    ) -> impl Future<Output = Result<(), RequestFailure>> + Send;

    /// What is needed to start a session with each device of `account`.
    fn device_keys(
        &self,
        account: AccountId,
    ) -> impl Future<Output = Result<Vec<DeviceBundle>, DeviceLookupFailure>> + Send;

    /// Who is in the group of `key` now. `ours` is this account.
    fn group(
        &self,
        ours: AccountId,
        key: GroupKey,
    ) -> impl Future<Output = Result<GroupState, GroupFailure>> + Send;

    /// Hands Signal one message for each device of its destination, which Signal takes for all of
    /// them or for none.
    fn submit(&self, submission: Submission) -> impl Future<Output = SubmissionAnswer> + Send;
}

pub trait SignalConnection: Send {
    type Requests: SignalRequests;

    /// Handles for requests, which can wait for answers while messages keep arriving.
    fn requests(&self) -> Self::Requests;

    /// Waits for what comes next. Dropping the wait loses nothing.
    fn next_event(&mut self) -> impl Future<Output = ConnectionEvent> + Send;

    /// Asks for proof that the connection still works. A connection that fails to give it
    /// reports that it is lost.
    fn check(&mut self);

    fn close(self) -> impl Future<Output = ()> + Send;
}

/// The connection task and linking use one service.
impl<Service: SignalService> SignalService for Arc<Service> {
    type Connection = Service::Connection;
    type LinkCode = Service::LinkCode;

    fn connect(
        &self,
        credentials: &Credentials,
    ) -> impl Future<Output = Result<Self::Connection, ConnectFailure>> + Send {
        self.as_ref().connect(credentials)
    }

    fn offer_link(&self) -> impl Future<Output = Result<Self::LinkCode, LinkFailure>> + Send {
        self.as_ref().offer_link()
    }

    fn register(
        &self,
        scan: <Self::LinkCode as LinkCode>::Scan,
    ) -> impl Future<Output = Result<NewLink, LinkFailure>> + Send {
        self.as_ref().register(scan)
    }

    fn fetch_identity(
        &self,
        account: AccountId,
    ) -> impl Future<Output = Result<Identity, IdentityFailure>> + Send {
        self.as_ref().fetch_identity(account)
    }

    fn trust_roots(&self) -> Vec<[u8; IDENTITY_BYTES]> {
        self.as_ref().trust_roots()
    }
}
