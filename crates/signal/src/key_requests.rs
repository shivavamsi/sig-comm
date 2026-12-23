//! The requests about our keys, which libsignal has no functions for. Signal's server defines
//! their form.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http::header::CONTENT_TYPE;
use http::{HeaderMap, HeaderValue, Method, uri::PathAndQuery};
use libsignal_net::chat::{ChatConnection, Request, Response};
use serde_json::{Map, Value, json};
use sig_comm_core::key_supply::{KeyCounts, KeyUpload, SignedPublicKey};
use sig_comm_core::limits::{MAXIMUM_PROVISIONING_BYTES, SIGNAL_REQUEST_TIME_LIMIT};
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::signal_service::RequestFailure;

use crate::register_device::requested_delay;

const fn path(identity: OurIdentity) -> &'static str {
    match identity {
        OurIdentity::Account => "/v2/keys?identity=aci",
        OurIdentity::Phone => "/v2/keys?identity=pni",
    }
}

async fn send(chat: &ChatConnection, request: Request) -> Result<Response, RequestFailure> {
    let response = chat
        .send(request, SIGNAL_REQUEST_TIME_LIMIT)
        .await
        .map_err(|_cause| RequestFailure::Unreachable)?;
    match response.status.as_u16() {
        200..=299 => Ok(response),
        429 => Err(RequestFailure::DelayRequested(requested_delay(&response))),
        400..=499 => Err(RequestFailure::Refused),
        _ => Err(RequestFailure::Unreachable),
    }
}

fn counts_in(body: Option<&[u8]>) -> Option<KeyCounts> {
    let body = body.filter(|body| body.len() <= MAXIMUM_PROVISIONING_BYTES)?;
    let body: Value = serde_json::from_slice(body).ok()?;
    let count = |name: &str| u32::try_from(body[name].as_u64()?).ok();
    Some(KeyCounts {
        one_time: count("count")?,
        one_time_post_quantum: count("pqCount")?,
    })
}

pub(crate) async fn counts(
    chat: &ChatConnection,
    identity: OurIdentity,
) -> Result<KeyCounts, RequestFailure> {
    let request = Request {
        method: Method::GET,
        path: PathAndQuery::from_static(path(identity)),
        headers: HeaderMap::new(),
        body: None,
    };
    let response = send(chat, request).await?;
    counts_in(response.body.as_deref()).ok_or(RequestFailure::BadAnswer)
}

fn signed(key: &SignedPublicKey) -> Value {
    json!({
        "keyId": key.number,
        "publicKey": STANDARD.encode(&key.public_key),
        "signature": STANDARD.encode(&key.signature),
    })
}

/// The kinds left out stay as Signal has them.
fn body_of(keys: &KeyUpload) -> Value {
    let mut body = Map::new();
    let mut add = |name: &str, value: Option<Value>| {
        if let Some(value) = value {
            body.insert(name.to_owned(), value);
        }
    };
    let one_time = keys
        .one_time
        .iter()
        .map(|key| json!({"keyId": key.number, "publicKey": STANDARD.encode(&key.public_key)}));
    let listed = |list: Vec<Value>| (!list.is_empty()).then_some(Value::Array(list));
    add("preKeys", listed(one_time.collect()));
    add(
        "pqPreKeys",
        listed(keys.one_time_post_quantum.iter().map(signed).collect()),
    );
    add("signedPreKey", keys.signed.as_ref().map(signed));
    add("pqLastResortPreKey", keys.last_resort.as_ref().map(signed));
    Value::Object(body)
}

pub(crate) async fn upload(
    chat: &ChatConnection,
    identity: OurIdentity,
    keys: &KeyUpload,
) -> Result<(), RequestFailure> {
    let request = Request {
        method: Method::PUT,
        path: PathAndQuery::from_static(path(identity)),
        headers: HeaderMap::from_iter([(
            CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        )]),
        body: Some(body_of(keys).to_string().into_bytes().into()),
    };
    send(chat, request).await.map(|_accepted| ())
}
