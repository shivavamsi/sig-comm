//! The identity key Signal holds for an account, and the number two identities make, which people
//! compare to be sure of each other.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http::header::CONTENT_TYPE;
use http::{HeaderMap, HeaderValue, Method, uri::PathAndQuery};
use libsignal_net::chat::{ChatConnection, Request};
use libsignal_protocol::{Fingerprint, IdentityKey, IdentityKeyPair};
use rand::TryRngCore as _;
use serde_json::{Value, json};
use sig_comm_core::limits::{LINK_ANSWER_TIME_LIMIT, MAXIMUM_PROVISIONING_BYTES};
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_error::StepFailure;
use sig_comm_core::protocol_records::{OurIdentity, ProtocolRecords, RecordKey, RecordsFailure};
use sig_comm_core::signal_service::IdentityFailure;
use sig_comm_core::trust::Identity;

use crate::content::PhoneLink;
use crate::register_device::requested_delay;
use crate::sender::identity_of;

/// Signal's lookup answers only about keys that differ from the one named. No key starts like this,
/// so it answers with the key there is.
const NO_KNOWN_KEY: [u8; 4] = [0; 4];
/// The version and rounds Signal's apps compare numbers with.
const FINGERPRINT_VERSION: u32 = 2;
const FINGERPRINT_ROUNDS: u32 = 5_200;

/// Asks without saying who is asking. The lookup takes no one-time keys.
pub(crate) async fn fetch(
    chat: &ChatConnection,
    account: AccountId,
) -> Result<Identity, IdentityFailure> {
    let body = json!({
        "elements": [{
            "uuid": account.to_string(),
            "fingerprint": STANDARD.encode(NO_KNOWN_KEY),
        }]
    });
    let request = Request {
        method: Method::POST,
        path: PathAndQuery::from_static("/v1/profile/identity_check/batch"),
        headers: HeaderMap::from_iter([(
            CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        )]),
        body: Some(body.to_string().into_bytes().into()),
    };
    let response = chat
        .send(request, LINK_ANSWER_TIME_LIMIT)
        .await
        .map_err(|_cause| IdentityFailure::Unreachable)?;
    match response.status.as_u16() {
        200 => identity_in(response.body.as_deref(), account),
        429 => Err(IdentityFailure::DelayRequested(requested_delay(&response))),
        _ => Err(IdentityFailure::BadAnswer),
    }
}

fn identity_in(body: Option<&[u8]>, account: AccountId) -> Result<Identity, IdentityFailure> {
    let unreadable = IdentityFailure::BadAnswer;
    let body = body
        .filter(|body| body.len() <= MAXIMUM_PROVISIONING_BYTES)
        .ok_or(unreadable)?;
    let body: Value = serde_json::from_slice(body).map_err(|_cause| unreadable)?;
    let found = body["elements"].as_array().ok_or(unreadable)?;
    if found.is_empty() {
        return Err(IdentityFailure::NoSuchAccount);
    }
    let written = account.to_string();
    let key = found
        .iter()
        .find(|element| element["uuid"].as_str() == Some(&written))
        .and_then(|element| element["identityKey"].as_str())
        .and_then(|key| STANDARD.decode(key).ok())
        .ok_or(unreadable)?;
    let key = IdentityKey::decode(&key).map_err(|_cause| unreadable)?;
    identity_of(key.public_key()).ok_or(unreadable)
}

/// The signature that ties the phone number's identity to the account's, made from their saved
/// records.
///
/// # Errors
/// Fails when the records cannot be read or hold no such identities.
pub fn phone_link(
    records: &dyn ProtocolRecords,
    phone_number_identity: AccountId,
) -> Result<PhoneLink, StepFailure> {
    let keys = |identity| {
        records
            .record(RecordKey::Identity(identity))?
            .and_then(|record| IdentityKeyPair::try_from(record.as_slice()).ok())
            .ok_or(RecordsFailure)
    };
    let account = keys(OurIdentity::Account)?;
    let signature = keys(OurIdentity::Phone)?
        .sign_alternate_identity(account.identity_key(), &mut rand::rngs::OsRng.unwrap_err())
        .map_err(|_cause| RecordsFailure)?;
    Ok(PhoneLink {
        phone_number_identity,
        signature: signature.into_vec(),
    })
}

/// The public half of the saved identity record of this account.
#[must_use]
pub fn public_identity(key_pair: &[u8]) -> Option<Identity> {
    let keys = IdentityKeyPair::try_from(key_pair).ok()?;
    identity_of(keys.identity_key().public_key())
}

/// The sixty digits Signal's apps show for these two accounts. Both sides get the same ones.
#[must_use]
pub fn safety_number(
    our_id: &[u8],
    ours: Identity,
    their_id: &[u8],
    theirs: Identity,
) -> Option<String> {
    let key = |identity: Identity| IdentityKey::decode(identity.bytes()).ok();
    Fingerprint::new(
        FINGERPRINT_VERSION,
        FINGERPRINT_ROUNDS,
        our_id,
        &key(ours)?,
        their_id,
        &key(theirs)?,
    )
    .ok()?
    .display_string()
    .ok()
}
