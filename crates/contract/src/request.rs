//! What an app asks. A line is checked as a whole before any part of it is used.

use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use serde_json::error::Category;
use sig_comm_core::client_request::{ClientId, ScopeId, TextFormat};
use sig_comm_core::name::Name;

use crate::control::to_line;
use crate::rejection::Rejection;

/// The largest whole number that every program can hold exactly.
pub const LARGEST_ID: u64 = 9_007_199_254_740_991;
const LONGEST_ID_BYTES: usize = 64;
const LONGEST_LIFETIME_MILLISECONDS: u64 = 86_400_000;
/// The object, its `params` or `result`, and two levels within.
const DEEPEST_NESTING: usize = 4;

/// The app's own mark on a request, which the answer carries back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequestId {
    Number(u64),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Hello(HelloRequest),
    Send(SendRequest),
    Ack(AckRequest),
    Health,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelloRequest {
    pub app: Name,
    pub version: u64,
    pub chat: Option<Name>,
}

/// Its text is checked once it has been formatted.
#[derive(Clone, PartialEq, Eq)]
pub struct SendRequest {
    pub scope_id: ScopeId,
    pub client_id: ClientId,
    pub chat: Name,
    pub text: String,
    pub format: Option<TextFormat>,
    pub quote_id: Option<String>,
    pub ttl_ms: Option<u64>,
}

/// What it says is never shown.
impl std::fmt::Debug for SendRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SendRequest")
            .field("text_bytes", &self.text.len())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AckRequest {
    pub event_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    pub id: RequestId,
    pub request: Request,
}

/// Why a line is refused, and the ID to answer it under when one could be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub id: Option<RequestId>,
    pub rejection: Rejection,
}

impl From<Rejection> for Refusal {
    fn from(rejection: Rejection) -> Self {
        Self {
            id: None,
            rejection,
        }
    }
}

/// An optional field that is there has to hold a value: `null` is not a way to leave it out.
fn present<'de, D, Field>(deserializer: D) -> Result<Option<Field>, D::Error>
where
    D: Deserializer<'de>,
    Field: Deserialize<'de>,
{
    Field::deserialize(deserializer).map(Some)
}

/// Fields by name. A plain struct would also be read from a list, by position.
struct Named<Fields>(Fields);

impl<'de, Fields: Deserialize<'de>> Deserialize<'de> for Named<Fields> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ByName<Fields>(PhantomData<Fields>);

        impl<'de, Fields: Deserialize<'de>> Visitor<'de> for ByName<Fields> {
            type Value = Named<Fields>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<Map: MapAccess<'de>>(self, map: Map) -> Result<Self::Value, Map::Error> {
                Fields::deserialize(MapAccessDeserializer::new(map)).map(Named)
            }
        }

        deserializer.deserialize_map(ByName(PhantomData))
    }
}

/// A request as it stands on its line.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line<Params> {
    jsonrpc: String,
    id: Value,
    method: String,
    #[serde(default)]
    params: Params,
}

/// The fields of every method, so that a line is read once whichever it names. Each method takes
/// its own, and one that is left over does not belong to it.
#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Fields {
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    app: Option<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    version: Option<u64>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    scope_id: Option<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    client_id: Option<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    chat: Option<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    // Text, because serde reports another kind of value for an enum as broken JSON.
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    format: Option<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    quote_id: Option<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    ttl_ms: Option<u64>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    event_id: Option<String>,
}

/// Whether objects and lists stand within one another more than `DEEPEST_NESTING` times. Brackets
/// inside text do not count.
fn is_too_deep(line: &str) -> bool {
    let (mut depth, mut is_text, mut is_escaped) = (0_usize, false, false);
    for byte in line.bytes() {
        if is_text {
            is_text = is_escaped || byte != b'"';
            is_escaped = !is_escaped && byte == b'\\';
            continue;
        }
        match byte {
            b'"' => is_text = true,
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth > DEEPEST_NESTING {
            return true;
        }
    }
    false
}

/// A fault in the JSON itself closes; anything else is `otherwise`.
fn fault(error: &serde_json::Error, otherwise: Rejection) -> Rejection {
    match error.classify() {
        Category::Data => otherwise,
        Category::Syntax | Category::Eof | Category::Io => Rejection::InvalidJson,
    }
}

fn request_id(value: Value) -> Option<RequestId> {
    match value {
        Value::Number(number) => number
            .as_u64()
            .filter(|&number| number <= LARGEST_ID)
            .map(RequestId::Number),
        Value::String(text) => (1..=LONGEST_ID_BYTES)
            .contains(&text.len())
            .then_some(RequestId::Text(text)),
        _ => None,
    }
}

fn required<Field>(field: Option<Field>) -> Result<Field, Rejection> {
    field.ok_or(Rejection::InvalidParams)
}

fn name(text: &str) -> Result<Name, Rejection> {
    Name::parse(text).ok_or(Rejection::InvalidParams)
}

fn hello(fields: &mut Fields) -> Result<Request, Rejection> {
    Ok(Request::Hello(HelloRequest {
        app: name(&required(fields.app.take())?)?,
        version: required(fields.version.take())?,
        chat: fields.chat.take().as_deref().map(name).transpose()?,
    }))
}

fn send(fields: &mut Fields) -> Result<Request, Rejection> {
    let ttl_ms = fields.ttl_ms.take();
    let is_in_range = |lifetime: u64| (1..=LONGEST_LIFETIME_MILLISECONDS).contains(&lifetime);
    if !ttl_ms.is_none_or(is_in_range) {
        return Err(Rejection::InvalidParams);
    }
    let format = match fields.format.take().as_deref() {
        None => None,
        Some("plain") => Some(TextFormat::Plain),
        Some("markdown") => Some(TextFormat::Markdown),
        Some(_) => return Err(Rejection::InvalidParams),
    };
    let scope = required(fields.scope_id.take())?;
    let client = required(fields.client_id.take())?;
    Ok(Request::Send(SendRequest {
        scope_id: required(ScopeId::parse(&scope))?,
        client_id: required(ClientId::parse(&client))?,
        chat: name(&required(fields.chat.take())?)?,
        text: required(fields.text.take())?,
        format,
        quote_id: fields.quote_id.take(),
        ttl_ms,
    }))
}

fn request(method: &str, mut fields: Fields) -> Result<Request, Rejection> {
    let request = match method {
        "hello" => hello(&mut fields)?,
        "send" => send(&mut fields)?,
        "ack" => Request::Ack(AckRequest {
            event_id: required(fields.event_id.take())?,
        }),
        "health" => Request::Health,
        _ => return Err(Rejection::UnknownMethod),
    };
    required((fields == Fields::default()).then_some(request))
}

fn is_known(method: &str) -> bool {
    matches!(method, "hello" | "send" | "ack" | "health")
}

/// The ID of a line that is a request whatever its `params` hold.
fn envelope(jsonrpc: &str, id: Value) -> Result<RequestId, Refusal> {
    let (Some(id), "2.0") = (request_id(id), jsonrpc) else {
        return Err(Rejection::InvalidRequest.into());
    };
    Ok(id)
}

fn answerable(id: RequestId, rejection: Rejection) -> Refusal {
    Refusal {
        id: Some(id),
        rejection,
    }
}

/// Why a line that could not be read in one go is refused.
fn unread(text: &str) -> Refusal {
    let line = match serde_json::from_str::<Line<IgnoredAny>>(text) {
        Ok(line) => line,
        Err(error) => return fault(&error, Rejection::InvalidRequest).into(),
    };
    match envelope(&line.jsonrpc, line.id) {
        Ok(id) if is_known(&line.method) => answerable(id, Rejection::InvalidParams),
        Ok(id) => answerable(id, Rejection::UnknownMethod),
        Err(refusal) => refusal,
    }
}

/// What the line asks, if it is one good request.
fn read(text: &str) -> Result<Incoming, Refusal> {
    // A list would be read as the fields in their order, so only an object is looked at.
    if !text.trim_ascii_start().starts_with('{') {
        return Err(Rejection::InvalidRequest.into());
    }
    let line: Line<Option<Named<Fields>>> =
        serde_json::from_str(text).map_err(|error| match error.classify() {
            Category::Data => unread(text),
            Category::Syntax | Category::Eof | Category::Io => Rejection::InvalidJson.into(),
        })?;
    let id = envelope(&line.jsonrpc, line.id)?;
    let asked = match line.params {
        Some(Named(fields)) => request(&line.method, fields),
        None if is_known(&line.method) => Err(Rejection::InvalidParams),
        None => Err(Rejection::UnknownMethod),
    };
    match asked {
        Ok(request) => Ok(Incoming { id, request }),
        Err(rejection) => Err(answerable(id, rejection)),
    }
}

/// Reads one line, without its newline.
///
/// # Errors
/// Refuses anything but one request of the protocol, with each field once and no other.
pub fn read_request(line: &[u8]) -> Result<Incoming, Refusal> {
    let text = std::str::from_utf8(line).map_err(|_cause| Rejection::InvalidJson)?;
    read(text).map_err(|refusal| {
        // Looked at only once something is wrong: no good request nests deeper than its types
        // allow, and reading it has shown it to be JSON.
        let is_broken = refusal.rejection == Rejection::InvalidJson
            || is_too_deep(text)
            || serde_json::from_str::<IgnoredAny>(text).is_err();
        if is_broken {
            // Nothing of a line that is not JSON is carried back.
            Rejection::InvalidJson.into()
        } else {
            refusal
        }
    })
}

#[derive(Serialize)]
struct Outgoing<'request> {
    jsonrpc: &'static str,
    id: &'request RequestId,
    method: &'static str,
    params: Fields,
}

/// The line an app writes, with its newline.
#[must_use]
pub fn request_line(incoming: &Incoming) -> Vec<u8> {
    let (method, params) = match &incoming.request {
        Request::Hello(hello) => (
            "hello",
            Fields {
                app: Some(hello.app.to_string()),
                version: Some(hello.version),
                chat: hello.chat.as_ref().map(Name::to_string),
                ..Fields::default()
            },
        ),
        Request::Send(send) => (
            "send",
            Fields {
                scope_id: Some(send.scope_id.as_str().to_owned()),
                client_id: Some(send.client_id.as_str().to_owned()),
                chat: Some(send.chat.to_string()),
                text: Some(send.text.clone()),
                format: send.format.map(|format| match format {
                    TextFormat::Plain => "plain".to_owned(),
                    TextFormat::Markdown => "markdown".to_owned(),
                }),
                quote_id: send.quote_id.clone(),
                ttl_ms: send.ttl_ms,
                ..Fields::default()
            },
        ),
        Request::Ack(ack) => (
            "ack",
            Fields {
                event_id: Some(ack.event_id.clone()),
                ..Fields::default()
            },
        ),
        Request::Health => ("health", Fields::default()),
    };
    to_line(&Outgoing {
        jsonrpc: "2.0",
        id: &incoming.id,
        method,
        params,
    })
}
