//! What the daemon tells an app unasked, and the health it reports.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::control::to_line;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatKind {
    Direct,
    Group,
}

/// A message for the app. The sender is the one Signal authenticated.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageNotice {
    pub event_id: String,
    pub chat_kind: ChatKind,
    pub chat_id: String,
    pub chat: String,
    pub sender_id: String,
    pub sender_alias: Option<String>,
    pub text: String,
    pub sent_at_ms: Option<u64>,
    pub received_at_ms: u64,
    pub delayed: bool,
    /// Whether the account's owner wrote it on another device.
    pub is_own: bool,
}

/// What it says, and who said it, is never shown.
impl fmt::Debug for MessageNotice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MessageNotice")
            .field("event_id", &self.event_id)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Sent,
    Failed,
    Unknown,
}

/// The one result of a send. The member counts are for group sends alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryNotice {
    pub event_id: String,
    pub send_id: String,
    pub client_id: String,
    pub outcome: Outcome,
    pub reason: Option<String>,
    pub confirmed_parts: u16,
    pub total_parts: u16,
    pub accepted_members: Option<u32>,
    pub total_members: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Connection {
    Connected,
    Connecting,
    Waiting,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockedReason {
    Suspended,
    TimerActive,
    TimerUnknown,
    MembershipUnconfirmed,
    AudienceChanged,
    LeftGroup,
}

/// Every field is always there. Counts and aliases are of the asking app's own chats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub ready: bool,
    pub connection: Connection,
    pub daemon_version: String,
    pub libsignal_version: String,
    pub waiting_events: u64,
    pub waiting_bytes: u64,
    pub unfinished_parts: u64,
    pub oldest_age_ms: Option<u64>,
    pub blocked_chats: BTreeMap<String, BlockedReason>,
    pub discarded: BTreeMap<String, u64>,
    pub recovery_failures: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Notification {
    Message(MessageNotice),
    Delivery(DeliveryNotice),
    Health { health: Health },
    // Braces, so that it is written with an empty `params` like every other line.
    ReplayEnd {},
}

#[derive(Serialize)]
struct Outgoing<'notification> {
    jsonrpc: &'static str,
    #[serde(flatten)]
    notification: &'notification Notification,
}

/// The line the daemon writes, with its newline.
#[must_use]
pub fn notification_line(notification: &Notification) -> Vec<u8> {
    to_line(&Outgoing {
        jsonrpc: "2.0",
        notification,
    })
}
