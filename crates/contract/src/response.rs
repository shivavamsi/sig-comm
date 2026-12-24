//! The daemon's answers, and how an app reads a line the daemon wrote.

/// What [`read_result`] needs of an outcome, for a caller that is generic over it.
pub use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::control::{Malformed, to_line};
use crate::notification::{Health, Notification};
use crate::rejection::Rejection;
use crate::request::RequestId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloResult {
    pub version: u64,
    pub health: Health,
    pub scope_id: String,
}

/// A send was accepted and will have a result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accepted {
    pub send_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Empty {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResult {
    pub health: Health,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ServerLine {
    Result {
        id: RequestId,
        result: Value,
    },
    Error {
        id: Option<RequestId>,
        rejection: Rejection,
    },
    Notification(Notification),
}

/// The result of a request as what that request returns, unless it is something else.
#[must_use]
pub fn read_result<Outcome: DeserializeOwned>(result: Value) -> Option<Outcome> {
    serde_json::from_value(result).ok()
}

#[derive(Serialize)]
struct ResultLine<'answer, Outcome> {
    jsonrpc: &'static str,
    id: &'answer RequestId,
    result: &'answer Outcome,
}

#[derive(Serialize)]
struct ErrorLine<'answer> {
    jsonrpc: &'static str,
    id: Option<&'answer RequestId>,
    error: ErrorObject,
}

#[derive(Serialize)]
struct ErrorObject {
    code: i32,
    message: &'static str,
    data: Data,
}

#[derive(Serialize)]
struct Data {
    reason: &'static str,
}

#[must_use]
pub fn result_line(id: &RequestId, result: &impl Serialize) -> Vec<u8> {
    to_line(&ResultLine {
        jsonrpc: "2.0",
        id,
        result,
    })
}

/// It repeats nothing of the request but its ID.
#[must_use]
pub fn error_line(id: Option<&RequestId>, rejection: Rejection) -> Vec<u8> {
    to_line(&ErrorLine {
        jsonrpc: "2.0",
        id,
        error: ErrorObject {
            code: rejection.code(),
            message: rejection.message(),
            data: Data {
                reason: rejection.reason(),
            },
        },
    })
}

#[derive(Deserialize)]
struct Read {
    id: Option<RequestId>,
    result: Option<Value>,
    error: Option<ReadError>,
}

#[derive(Deserialize)]
struct ReadError {
    data: ReadData,
}

#[derive(Deserialize)]
struct ReadData {
    reason: String,
}

/// Reads a line of the daemon, without its newline.
///
/// # Errors
/// Refuses a line that is none of a result, an error and a notification of this version.
pub fn read_server_line(line: &[u8]) -> Result<ServerLine, Malformed> {
    let malformed = |_cause: serde_json::Error| Malformed;
    let read: Read = serde_json::from_slice(line).map_err(malformed)?;
    match (read.id, read.result, read.error) {
        (Some(id), Some(result), None) => Ok(ServerLine::Result { id, result }),
        (id, None, Some(error)) => Ok(ServerLine::Error {
            id,
            rejection: Rejection::from_reason(&error.data.reason).ok_or(Malformed)?,
        }),
        (None, None, None) => serde_json::from_slice(line)
            .map(ServerLine::Notification)
            .map_err(malformed),
        _ => Err(Malformed),
    }
}
