//! The keys with which a session with each device of an account is started. libsignal has no
//! function for this request over the daemon's connection. Signal's server defines its form.

use std::collections::HashSet;

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use http::{HeaderMap, Method, uri::PathAndQuery};
use libsignal_net::chat::{ChatConnection, Request};
use libsignal_protocol::{IdentityKey, PublicKey, kem};
use serde_json::Value;
use sig_comm_core::account::DeviceId;
use sig_comm_core::key_supply::{DeviceBundle, PublicPreKey, SignedPublicKey};
use sig_comm_core::limits::{
    MAXIMUM_DEVICE_KEYS_BYTES, MAXIMUM_PEER_DEVICES, SIGNAL_REQUEST_TIME_LIMIT,
};
use sig_comm_core::link::AccountId;
use sig_comm_core::submission::DeviceLookupFailure;
use sig_comm_core::trust::Identity;

use crate::register_device::requested_delay;
use crate::sender::identity_of;

/// Signal's server pads some of its values and not others.
const PADDED_OR_NOT: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

pub(crate) async fn fetch(
    chat: &ChatConnection,
    account: AccountId,
) -> Result<Vec<DeviceBundle>, DeviceLookupFailure> {
    let path = PathAndQuery::try_from(format!("/v2/keys/{account}/*"))
        .map_err(|_cause| DeviceLookupFailure::Unavailable)?;
    let request = Request {
        method: Method::GET,
        path,
        headers: HeaderMap::new(),
        body: None,
    };
    let response = chat
        .send(request, SIGNAL_REQUEST_TIME_LIMIT)
        .await
        .map_err(|_cause| DeviceLookupFailure::Unavailable)?;
    match response.status.as_u16() {
        200 => devices_in(response.body.as_deref()).ok_or(DeviceLookupFailure::Unavailable),
        404 => Err(DeviceLookupFailure::NoSuchAccount),
        429 => Err(DeviceLookupFailure::WaitRequested(requested_delay(
            &response,
        ))),
        _ => Err(DeviceLookupFailure::Unavailable),
    }
}

fn bytes_in(value: &Value) -> Option<Vec<u8>> {
    PADDED_OR_NOT.decode(value.as_str()?).ok()
}

fn number_in(value: &Value) -> Option<u32> {
    u32::try_from(value.as_u64()?).ok()
}

fn public_key_in(value: &Value) -> Option<Vec<u8>> {
    let bytes = bytes_in(value)?;
    PublicKey::deserialize(&bytes).ok()?;
    Some(bytes)
}

fn signed_in(value: &Value, is_of_the_kind: fn(&[u8]) -> bool) -> Option<SignedPublicKey> {
    let public_key = bytes_in(&value["publicKey"])?;
    is_of_the_kind(&public_key).then_some(())?;
    Some(SignedPublicKey {
        number: number_in(&value["keyId"])?,
        public_key,
        signature: bytes_in(&value["signature"])?,
    })
}

fn device_in(value: &Value, identity: Identity) -> Option<DeviceBundle> {
    let device = u8::try_from(number_in(&value["deviceId"])?).ok()?;
    let one_time = match &value["preKey"] {
        Value::Null => None,
        key => Some(PublicPreKey {
            number: number_in(&key["keyId"])?,
            public_key: public_key_in(&key["publicKey"])?,
        }),
    };
    Some(DeviceBundle {
        // Signal's devices are numbered from 1 to 127.
        device: DeviceId::new(device).filter(|device| device.number() < 128)?,
        registration_id: number_in(&value["registrationId"])?,
        identity,
        signed: signed_in(&value["signedPreKey"], |key| {
            PublicKey::deserialize(key).is_ok()
        })?,
        one_time,
        post_quantum: signed_in(&value["pqPreKey"], |key| {
            kem::PublicKey::deserialize(key).is_ok()
        })?,
    })
}

/// Every device, or nothing when any of them cannot be read.
fn devices_in(body: Option<&[u8]>) -> Option<Vec<DeviceBundle>> {
    let body = body.filter(|body| body.len() <= MAXIMUM_DEVICE_KEYS_BYTES)?;
    let body: Value = serde_json::from_slice(body).ok()?;
    let identity = IdentityKey::decode(&bytes_in(&body["identityKey"])?).ok()?;
    let identity = identity_of(identity.public_key())?;
    let listed = body["devices"].as_array()?;
    (1..=MAXIMUM_PEER_DEVICES)
        .contains(&listed.len())
        .then_some(())?;
    let devices: Vec<DeviceBundle> = listed
        .iter()
        .map(|device| device_in(device, identity))
        .collect::<Option<_>>()?;
    let numbers: HashSet<u8> = devices
        .iter()
        .map(|bundle| bundle.device.number())
        .collect();
    (numbers.len() == devices.len()).then_some(devices)
}
