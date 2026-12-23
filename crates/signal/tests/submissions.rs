//! Messages handed to Signal and the keys of a recipient's devices, over the daemon's connection,
//! answered as Signal's server does.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use libsignal_net::chat::fake::{FakeChatOptions, FakeChatRemote};
use libsignal_net::chat::{RequestProto, ResponseProto};
use libsignal_protocol::{IdentityKeyPair, KeyPair, kem};
use rand::TryRngCore as _;
use serde_json::{Value, json};
use sig_comm_core::account::DeviceId;
use sig_comm_core::key_supply::{DeviceBundle, PublicPreKey, SignedPublicKey};
use sig_comm_core::link::AccountId;
use sig_comm_core::signal_service::{SignalConnection, SignalRequests};
use sig_comm_core::submission::{DeviceLookupFailure, DeviceMessage, MessageKind, Submission};
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_core::trust::Identity;
use sig_comm_signal::connection::{ChatLink, SignalNetwork};
use tokio::time::timeout;

const BRIEFLY: Duration = Duration::from_millis(500);
const RECIPIENT: AccountId = AccountId::from_bytes([0x1a; 16]);
const JSON: &str = "content-type:application/json";
/// The ID of [`RECIPIENT`] as Signal writes it.
const WRITTEN: &str = "1a1a1a1a-1a1a-1a1a-1a1a-1a1a1a1a1a1a";

fn connected() -> (ChatLink, FakeChatRemote) {
    SignalNetwork::new().connect_to_fake(FakeChatOptions::default())
}

async fn next_request(remote: &FakeChatRemote) -> (RequestProto, u64) {
    let request = timeout(BRIEFLY, remote.receive_request())
        .await
        .expect("in time")
        .expect("received")
        .expect("a request");
    let id = request.id.expect("an ID");
    (request, id)
}

fn respond(remote: &FakeChatRemote, id: u64, status: u32, headers: &[&str], body: &str) {
    let response = ResponseProto {
        id: Some(id),
        status: Some(status),
        message: None,
        headers: headers.iter().map(|&header| header.to_owned()).collect(),
        body: Some(body.as_bytes().to_vec().into()),
    };
    remote.send_response(response).expect("sent");
}

fn device(number: u8) -> DeviceId {
    DeviceId::new(number).expect("a device")
}

fn submission() -> Submission {
    let message = |number, registration_id, kind, content: &[u8]| DeviceMessage {
        device: device(number),
        registration_id,
        kind,
        content: content.to_vec(),
    };
    Submission {
        destination: RECIPIENT,
        sent_milliseconds: 1_798_000_000_123,
        messages: vec![
            message(1, 77, MessageKind::FirstInSession, b"for the phone"),
            message(3, 91, MessageKind::InSession, b"for the desktop"),
        ],
    }
}

async fn answered(status: u32, headers: &[&str], body: &str) -> SubmissionAnswer {
    let (link, remote) = connected();
    let requests = link.requests();
    let answering = async {
        let (_request, id) = next_request(&remote).await;
        respond(&remote, id, status, headers, body);
    };
    let (answer, ()) = tokio::join!(requests.submit(submission()), answering);
    answer
}

#[tokio::test]
async fn hands_over_one_message_for_each_device_with_the_original_time() {
    let (link, remote) = connected();
    let requests = link.requests();
    let answering = async {
        let (request, id) = next_request(&remote).await;
        assert_eq!(request.verb.as_deref(), Some("PUT"));
        assert_eq!(
            request.path.as_deref(),
            Some(format!("/v1/messages/{WRITTEN}").as_str())
        );
        respond(&remote, id, 200, &[JSON], "{}");
        serde_json::from_slice::<Value>(&request.body.expect("a body")).expect("JSON")
    };

    let (answer, body) = tokio::join!(requests.submit(submission()), answering);

    assert_eq!(answer, SubmissionAnswer::Accepted);
    let expected = json!({
        "messages": [
            {
                "type": 3,
                "destinationDeviceId": 1,
                "destinationRegistrationId": 77,
                "content": STANDARD.encode("for the phone"),
            },
            {
                "type": 1,
                "destinationDeviceId": 3,
                "destinationRegistrationId": 91,
                "content": STANDARD.encode("for the desktop"),
            },
        ],
        "online": false,
        "urgent": true,
        "timestamp": 1_798_000_000_123_u64,
    });
    assert_eq!(body, expected);
}

#[tokio::test]
async fn hands_over_a_request_to_send_again_unencrypted() {
    let (link, remote) = connected();
    let requests = link.requests();
    let answering = async {
        let (request, id) = next_request(&remote).await;
        respond(&remote, id, 200, &[JSON], "{}");
        serde_json::from_slice::<Value>(&request.body.expect("a body")).expect("JSON")
    };
    let mut request = submission();
    request.messages.truncate(1);
    request.messages[0].kind = MessageKind::Unencrypted;

    let (_answer, body) = tokio::join!(requests.submit(request), answering);

    // Signal's number for content that is not encrypted.
    assert_eq!(body["messages"][0]["type"], 8);
}

#[tokio::test]
async fn takes_only_a_refusal_signal_names_as_proof_that_nothing_was_accepted() {
    let changed = |missing: &[u8], extra: &[u8], stale: &[u8]| {
        let list = |numbers: &[u8]| numbers.iter().map(|&number| device(number)).collect();
        SubmissionAnswer::DevicesChanged {
            missing: list(missing),
            extra: list(extra),
            stale: list(stale),
        }
    };
    let challenge = r#"{"token": "t", "options": ["captcha"]}"#;
    for (status, headers, body, expected) in [
        (404, &[][..], "", SubmissionAnswer::NoSuchAccount),
        (
            409,
            &[JSON],
            r#"{"missingDevices": [2], "extraDevices": [3]}"#,
            changed(&[2], &[3], &[]),
        ),
        (
            410,
            &[JSON],
            r#"{"staleDevices": [1]}"#,
            changed(&[], &[], &[1]),
        ),
        (
            429,
            &["retry-after:7"],
            "",
            SubmissionAnswer::WaitRequested(Duration::from_secs(7)),
        ),
        (428, &[JSON], challenge, SubmissionAnswer::Challenged(None)),
        (
            428,
            &[JSON, "retry-after:60"],
            challenge,
            SubmissionAnswer::Challenged(Some(Duration::from_secs(60))),
        ),
    ] {
        assert_eq!(answered(status, headers, body).await, expected, "{status}");
    }
}

#[tokio::test]
async fn cannot_tell_what_became_of_a_message_after_any_other_answer() {
    for (status, headers, body) in [
        (500, &[][..], ""),
        (503, &[], ""),
        (401, &[], ""),
        (403, &[], ""),
        (422, &[], ""),
        (429, &[], ""),
        (409, &[JSON], "not JSON"),
        (200, &[JSON], "not JSON"),
    ] {
        assert_eq!(
            answered(status, headers, body).await,
            SubmissionAnswer::InDoubt,
            "{status} {body}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn waits_30_seconds_for_an_answer_and_no_longer() {
    let (link, remote) = connected();
    let requests = link.requests();
    let started = tokio::time::Instant::now();

    let answer = requests.submit(submission()).await;

    assert_eq!(answer, SubmissionAnswer::InDoubt);
    assert_eq!(started.elapsed().as_secs(), 30);
    drop(remote);
}

#[tokio::test]
async fn is_in_doubt_when_the_connection_ends_before_the_answer() {
    let (link, remote) = connected();
    let requests = link.requests();
    let ending = async {
        next_request(&remote).await;
        drop(remote);
    };

    let (answer, ()) = tokio::join!(requests.submit(submission()), ending);

    assert_eq!(answer, SubmissionAnswer::InDoubt);
}

#[tokio::test]
async fn sends_nothing_without_a_message_for_any_device() {
    let (link, remote) = connected();
    let mut empty = submission();
    empty.messages.clear();

    let answer = link.requests().submit(empty).await;

    assert_eq!(
        answer,
        SubmissionAnswer::DevicesChanged {
            missing: Vec::new(),
            extra: Vec::new(),
            stale: Vec::new()
        }
    );
    assert!(timeout(BRIEFLY, remote.receive_request()).await.is_err());
}

fn random() -> impl rand::Rng + rand::CryptoRng {
    rand::rngs::OsRng.unwrap_err()
}

/// The keys of one device, as Signal's server writes them and as they are to be read.
fn published(number: u8, has_one_time: bool, identity: &IdentityKeyPair) -> (Value, DeviceBundle) {
    let public = || {
        KeyPair::generate(&mut random())
            .public_key
            .serialize()
            .to_vec()
    };
    let post_quantum = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut random())
        .public_key
        .serialize()
        .to_vec();
    let signed = |key_number, public_key: Vec<u8>| SignedPublicKey {
        number: key_number,
        public_key,
        signature: vec![9; 64],
    };
    let written = |key: &SignedPublicKey| {
        json!({
            "keyId": key.number,
            // The server pads some of its values and not others.
            "publicKey": STANDARD_NO_PAD.encode(&key.public_key),
            "signature": STANDARD.encode(&key.signature),
        })
    };
    let bundle = DeviceBundle {
        device: device(number),
        registration_id: 100 + u32::from(number),
        identity: Identity::from_bytes(&identity.identity_key().serialize()).expect("an identity"),
        signed: signed(11, public()),
        one_time: has_one_time.then(|| PublicPreKey {
            number: 12,
            public_key: public(),
        }),
        post_quantum: signed(13, post_quantum),
    };
    let value = json!({
        "deviceId": number,
        "registrationId": bundle.registration_id,
        "signedPreKey": written(&bundle.signed),
        "preKey": bundle.one_time.as_ref().map(|key| json!({
            "keyId": key.number,
            "publicKey": STANDARD.encode(&key.public_key),
        })),
        "pqPreKey": written(&bundle.post_quantum),
    });
    (value, bundle)
}

fn listing(identity: &IdentityKeyPair, devices: &[Value]) -> String {
    json!({
        "identityKey": STANDARD.encode(identity.identity_key().serialize()),
        "devices": devices,
    })
    .to_string()
}

async fn looked_up(
    status: u32,
    headers: &[&str],
    body: &str,
) -> Result<Vec<DeviceBundle>, DeviceLookupFailure> {
    let (link, remote) = connected();
    let requests = link.requests();
    let answering = async {
        let (request, id) = next_request(&remote).await;
        assert_eq!(request.verb.as_deref(), Some("GET"));
        assert_eq!(
            request.path.as_deref(),
            Some(format!("/v2/keys/{WRITTEN}/*").as_str())
        );
        respond(&remote, id, status, headers, body);
    };
    let (devices, ()) = tokio::join!(requests.device_keys(RECIPIENT), answering);
    devices
}

#[tokio::test]
async fn reads_the_keys_of_every_device_of_an_account() {
    let identity = IdentityKeyPair::generate(&mut random());
    let (phone, phone_bundle) = published(1, true, &identity);
    let (desktop, desktop_bundle) = published(3, false, &identity);

    let devices = looked_up(200, &[JSON], &listing(&identity, &[phone, desktop])).await;

    assert_eq!(devices, Ok(vec![phone_bundle, desktop_bundle]));
}

#[tokio::test]
async fn says_why_the_keys_cannot_be_had() {
    assert_eq!(
        looked_up(404, &[], "").await,
        Err(DeviceLookupFailure::NoSuchAccount)
    );
    assert_eq!(
        looked_up(429, &["retry-after:9"], "").await,
        Err(DeviceLookupFailure::WaitRequested(Duration::from_secs(9)))
    );
    for status in [401, 422, 500] {
        assert_eq!(
            looked_up(status, &[], "").await,
            Err(DeviceLookupFailure::Unavailable),
            "{status}"
        );
    }
}

#[tokio::test]
async fn takes_no_keys_from_an_answer_it_cannot_read_whole() {
    let identity = IdentityKeyPair::generate(&mut random());
    let (phone, _) = published(1, true, &identity);
    let mut no_post_quantum = phone.clone();
    no_post_quantum["pqPreKey"] = Value::Null;
    let mut no_such_device = phone.clone();
    no_such_device["deviceId"] = json!(128);
    let mut bad_key = phone.clone();
    bad_key["signedPreKey"]["publicKey"] = json!("AAAA");
    let crowd: Vec<Value> = (1..=33)
        .map(|number| {
            let mut device = phone.clone();
            device["deviceId"] = json!(number);
            device
        })
        .collect();
    let oversized = format!(
        "{}{}",
        listing(&identity, std::slice::from_ref(&phone)),
        " ".repeat(65_536)
    );
    for body in [
        String::new(),
        "{}".to_owned(),
        listing(&identity, &[]),
        listing(&identity, &[no_post_quantum]),
        listing(&identity, &[no_such_device]),
        listing(&identity, &[phone.clone(), bad_key]),
        listing(&identity, &[phone.clone(), phone]),
        listing(&identity, &crowd),
        oversized,
    ] {
        let start: String = body.chars().take(60).collect();
        assert_eq!(
            looked_up(200, &[JSON], &body).await,
            Err(DeviceLookupFailure::Unavailable),
            "{start}"
        );
    }
}
