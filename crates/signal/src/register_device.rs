//! The one request libsignal has no function for: adding this daemon to the scanned account, with
//! the keys others need to write to it. Signal Desktop defines its form.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http::header::{AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER};
use http::{HeaderMap, HeaderValue, Method, uri::PathAndQuery};
use libsignal_net::chat::{ChatConnection, Request, Response};
use libsignal_protocol::{
    GenericSignedPreKey, IdentityKeyPair, KeyPair, KyberPreKeyId, KyberPreKeyRecord,
    SignedPreKeyId, SignedPreKeyRecord, Timestamp, kem,
};
use rand::{CryptoRng, Rng, TryRngCore as _};
use serde_json::{Value, json};
use sig_comm_core::account::{Credentials, DeviceId, NewLink, ProtocolRecord, RecordKind};
use sig_comm_core::limits::{LINK_ANSWER_TIME_LIMIT, MAXIMUM_PROVISIONING_BYTES};
use sig_comm_core::link::AccountId;
use sig_comm_core::signal_service::LinkFailure;

use crate::provisioning::PhoneAnswer;

const PASSWORD_BYTES: usize = 24;
/// Signal's range for the number that tells installations of one device apart.
const LARGEST_REGISTRATION_ID: u32 = 16_383;
const LARGEST_KEY_ID: u32 = 0x00FF_FFFF;
/// Waited when Signal asks for a delay without naming one.
pub(crate) const UNNAMED_DELAY_SECONDS: u64 = 60;

/// One identity's share of the request, and the records that keep its private halves.
struct IdentityUpload {
    registration_id: u32,
    signed_key: Value,
    last_resort_key: Value,
    records: [ProtocolRecord; 4],
}

struct Kinds {
    identity: RecordKind,
    registration_id: RecordKind,
    signed_key: RecordKind,
    last_resort_key: RecordKind,
}

const ACCOUNT_KINDS: Kinds = Kinds {
    identity: RecordKind::AccountIdentity,
    registration_id: RecordKind::AccountRegistrationId,
    signed_key: RecordKind::AccountSignedPreKey,
    last_resort_key: RecordKind::AccountLastResortKey,
};

const PHONE_KINDS: Kinds = Kinds {
    identity: RecordKind::PhoneIdentity,
    registration_id: RecordKind::PhoneRegistrationId,
    signed_key: RecordKind::PhoneSignedPreKey,
    last_resort_key: RecordKind::PhoneLastResortKey,
};

/// Nothing was sent when this fails.
fn unprepared<Cause>(_cause: Cause) -> LinkFailure {
    LinkFailure::BadAnswer
}

fn uploaded(id: u32, public_key: &[u8], signature: &[u8]) -> Value {
    json!({
        "keyId": id,
        "publicKey": STANDARD.encode(public_key),
        "signature": STANDARD.encode(signature),
    })
}

fn prepare(
    keys: &IdentityKeyPair,
    kinds: &Kinds,
    random: &mut (impl Rng + CryptoRng),
) -> Result<IdentityUpload, LinkFailure> {
    let registration_id = random.random_range(1..=LARGEST_REGISTRATION_ID);

    let signed_id = random.random_range(1..=LARGEST_KEY_ID);
    let pair = KeyPair::generate(random);
    let public_key = pair.public_key.serialize();
    let signature = keys
        .private_key()
        .calculate_signature(&public_key, random)
        .map_err(unprepared)?;
    let made = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(unprepared)?;
    let signed = SignedPreKeyRecord::new(
        SignedPreKeyId::from(signed_id),
        Timestamp::from_epoch_millis(u64::try_from(made.as_millis()).map_err(unprepared)?),
        &pair,
        &signature,
    );

    let last_resort_id = random.random_range(1..=LARGEST_KEY_ID);
    let last_resort = KyberPreKeyRecord::generate(
        kem::KeyType::Kyber1024,
        KyberPreKeyId::from(last_resort_id),
        keys.private_key(),
    )
    .map_err(unprepared)?;
    let last_resort_public = last_resort.public_key().map_err(unprepared)?.serialize();
    let last_resort_signature = last_resort.signature().map_err(unprepared)?;

    let record = |kind, id, content| ProtocolRecord { kind, id, content };
    Ok(IdentityUpload {
        registration_id,
        signed_key: uploaded(signed_id, &public_key, &signature),
        last_resort_key: uploaded(last_resort_id, &last_resort_public, &last_resort_signature),
        records: [
            record(kinds.identity, 0, keys.serialize().into_vec()),
            record(
                kinds.registration_id,
                0,
                registration_id.to_be_bytes().to_vec(),
            ),
            record(
                kinds.signed_key,
                signed_id,
                signed.serialize().map_err(unprepared)?,
            ),
            record(
                kinds.last_resort_key,
                last_resort_id,
                last_resort.serialize().map_err(unprepared)?,
            ),
        ],
    })
}

/// A request that is ready to send, and what to keep if Signal accepts it.
struct Registration {
    request: Request,
    account: AccountId,
    phone_identity: AccountId,
    password: String,
    records: Vec<ProtocolRecord>,
}

impl Registration {
    fn of(answer: &PhoneAnswer) -> Result<Self, LinkFailure> {
        let mut random = rand::rngs::OsRng.unwrap_err();
        let mut password = [0; PASSWORD_BYTES];
        rand::RngCore::fill_bytes(&mut random, &mut password);
        let password = STANDARD.encode(password);

        let account = prepare(&answer.account_keys, &ACCOUNT_KINDS, &mut random)?;
        let phone = prepare(&answer.phone_keys, &PHONE_KINDS, &mut random)?;
        let body = json!({
            "verificationCode": &answer.code,
            "accountAttributes": {
                "fetchesMessages": true,
                "registrationId": account.registration_id,
                "pniRegistrationId": phone.registration_id,
                // sig-comm claims none of the features a capability stands for.
                "capabilities": {},
            },
            "aciSignedPreKey": account.signed_key,
            "aciPqLastResortPreKey": account.last_resort_key,
            "pniSignedPreKey": phone.signed_key,
            "pniPqLastResortPreKey": phone.last_resort_key,
        });

        let credentials = STANDARD.encode(format!("{}:{password}", answer.account));
        let mut authorization =
            HeaderValue::from_str(&format!("Basic {credentials}")).map_err(unprepared)?;
        authorization.set_sensitive(true);
        let headers = HeaderMap::from_iter([
            (CONTENT_TYPE, HeaderValue::from_static("application/json")),
            (AUTHORIZATION, authorization),
        ]);
        Ok(Self {
            request: Request {
                method: Method::PUT,
                path: PathAndQuery::from_static("/v1/devices/link"),
                headers,
                body: Some(body.to_string().into_bytes().into()),
            },
            account: answer.account,
            phone_identity: answer.phone_identity,
            password,
            records: account.records.into_iter().chain(phone.records).collect(),
        })
    }
}

/// The device Signal says it added, if the reply is what such a reply looks like.
fn added_device(response: &Response, account: AccountId) -> Option<DeviceId> {
    let body = response
        .body
        .as_deref()
        .filter(|body| body.len() <= MAXIMUM_PROVISIONING_BYTES)?;
    let body: Value = serde_json::from_slice(body).ok()?;
    let is_same_account = body["uuid"].as_str().and_then(AccountId::parse) == Some(account);
    let device = body["deviceId"].as_u64()?;
    DeviceId::new(u8::try_from(device).ok()?).filter(|_| is_same_account)
}

/// How long Signal asked to wait before the next request.
pub(crate) fn requested_delay(response: &Response) -> Duration {
    let seconds = response
        .headers
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok()?.parse().ok())
        .unwrap_or(UNNAMED_DELAY_SECONDS);
    Duration::from_secs(seconds)
}

fn refusal(response: &Response) -> LinkFailure {
    match response.status.as_u16() {
        411 => LinkFailure::TooManyDevices,
        429 => LinkFailure::DelayRequested(requested_delay(response)),
        400..=499 => LinkFailure::Refused,
        // A success without a usable body, or a fault on Signal's side: the device may be there.
        _ => LinkFailure::Uncertain,
    }
}

/// Sends the request once. A repeat could add a second device.
pub(crate) async fn register(
    chat: &ChatConnection,
    answer: PhoneAnswer,
) -> Result<NewLink, LinkFailure> {
    let registration = Registration::of(&answer)?;
    let response = chat
        .send(registration.request, LINK_ANSWER_TIME_LIMIT)
        .await
        .map_err(|_cause| LinkFailure::Uncertain)?;
    if response.status != http::StatusCode::OK {
        return Err(refusal(&response));
    }
    let device = added_device(&response, registration.account).ok_or(LinkFailure::Uncertain)?;
    Ok(NewLink {
        credentials: Credentials {
            account: registration.account,
            device,
            password: registration.password,
        },
        phone_identity: registration.phone_identity,
        records: registration.records,
    })
}
