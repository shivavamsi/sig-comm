use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use libsignal_net::chat::fake::FakeChatRemote;
use libsignal_net::chat::{RequestProto, ResponseProto};
use libsignal_protocol::{
    GenericSignedPreKey, IdentityKey, IdentityKeyPair, KeyPair, KyberPreKeyRecord, PublicKey,
    SignedPreKeyRecord,
};
use prost::Message;
use rand::TryRngCore as _;
use serde_json::{Value, json};
use sig_comm_core::account::{NewLink, RecordKind};
use sig_comm_core::limits::MAXIMUM_PROVISIONING_BYTES;
use sig_comm_core::signal_service::{LinkCode, LinkFailure, ScannedAccount};
use sig_comm_signal::connection::SignalNetwork;
use sig_comm_signal::provisioning::{PendingLink, PhoneAnswer};
use sig_comm_signal::simulation::phone::{ProvisionMessage, ProvisioningAddress};
use tokio::time::timeout;

const BRIEFLY: Duration = Duration::from_millis(500);
const ADDRESS: &str = "a+device/address=";
const ACI: &str = "1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809";
const PNI: &str = "99999999-8888-7777-6666-555555555555";
const NUMBER: &str = "+14155550123";
const CODE: &str = "one-use-code";

/// The keys of the phone whose account is being linked.
struct Phone {
    account_keys: IdentityKeyPair,
    phone_keys: IdentityKeyPair,
}

impl Phone {
    fn new() -> Self {
        let mut rng = rand::rngs::OsRng.unwrap_err();
        Self {
            account_keys: IdentityKeyPair::generate(&mut rng),
            phone_keys: IdentityKeyPair::generate(&mut rng),
        }
    }

    fn message(&self) -> ProvisionMessage {
        ProvisionMessage {
            aci: Some(ACI.to_owned()),
            pni: Some(PNI.to_owned()),
            number: Some(NUMBER.to_owned()),
            provisioning_code: Some(CODE.to_owned()),
            aci_identity_key_private: Some(self.account_keys.private_key().serialize()),
            aci_identity_key_public: Some(self.account_keys.identity_key().serialize().into_vec()),
            pni_identity_key_private: Some(self.phone_keys.private_key().serialize()),
            master_key: Some(vec![9; 32]),
            account_entropy_pool: Some("secret words".to_owned()),
            ..ProvisionMessage::default()
        }
    }
}

fn request(path: &str, body: Vec<u8>) -> RequestProto {
    RequestProto {
        verb: Some("PUT".to_owned()),
        path: Some(path.to_owned()),
        body: Some(body.into()),
        headers: Vec::new(),
        id: Some(1),
    }
}

/// The server gives the new connection its address.
async fn offered(network: &SignalNetwork) -> (PendingLink, FakeChatRemote) {
    let (offering, remote) = network.offer_link_to_fake();
    let address = ProvisioningAddress {
        address: Some(ADDRESS.to_owned()),
    };
    remote
        .send_request(request("/v1/address", address.encode_to_vec()))
        .expect("sent");
    let pending = timeout(BRIEFLY, offering)
        .await
        .expect("in time")
        .expect("a code");
    (pending, remote)
}

/// The value of `name` in the query of a QR code's text, decoded.
fn query_value(url: &str, name: &str) -> String {
    let (_, query) = url.split_once('?').expect("a query");
    let value = query
        .split('&')
        .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
        .expect("the value");
    let mut bytes = Vec::new();
    let mut rest = value.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let hex = [rest.next(), rest.next()].map(|digit| digit.expect("two digits"));
            let hex = std::str::from_utf8(&hex).expect("digits").to_owned();
            bytes.push(u8::from_str_radix(&hex, 16).expect("hex"));
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).expect("text")
}

/// What the phone sends after scanning `url`.
fn encrypted(url: &str, message: &[u8]) -> Vec<u8> {
    let public_key = STANDARD
        .decode(query_value(url, "pub_key"))
        .expect("base64");
    let public_key: [u8; 33] = public_key.try_into().expect("a public key");
    let mut rng = rand::rngs::OsRng.unwrap_err();
    libsignal_provisioning::encrypt_provision_message(&mut rng, &public_key, message)
        .expect("encrypted")
}

async fn scan(body: impl FnOnce(&str) -> Vec<u8>) -> Result<PhoneAnswer, LinkFailure> {
    let network = SignalNetwork::new();
    let (mut pending, remote) = offered(&network).await;
    let body = body(pending.url());
    remote
        .send_request(request("/v1/message", body))
        .expect("sent");
    timeout(BRIEFLY, pending.scanned()).await.expect("in time")
}

async fn answer_of(phone: &Phone) -> PhoneAnswer {
    let message = phone.message().encode_to_vec();
    scan(|url| encrypted(url, &message))
        .await
        .expect("accepted")
}

#[tokio::test]
async fn offers_the_address_and_a_public_key_as_a_link() {
    let network = SignalNetwork::new();
    let (pending, _remote) = offered(&network).await;
    let url = pending.url();
    assert!(url.starts_with("sgnl://linkdevice?uuid="), "{url}");
    assert_eq!(query_value(url, "uuid"), ADDRESS);
    assert!(url.contains("uuid=a%2Bdevice%2Faddress%3D&"), "{url}");
    let public_key = STANDARD
        .decode(query_value(url, "pub_key"))
        .expect("base64");
    assert_eq!(public_key.len(), 33);
    assert!(!url.contains("capabilities"), "{url}");
    assert!(!format!("{pending:?}").contains("sgnl"));
}

#[tokio::test]
async fn offers_a_different_key_every_time() {
    let network = SignalNetwork::new();
    let (first, _first_remote) = offered(&network).await;
    let (second, _second_remote) = offered(&network).await;
    assert_ne!(
        query_value(first.url(), "pub_key"),
        query_value(second.url(), "pub_key")
    );
}

#[tokio::test(start_paused = true)]
async fn gives_up_when_no_address_comes() {
    let network = SignalNetwork::new();
    let (offering, _remote) = network.offer_link_to_fake();
    assert_eq!(offering.await.err(), Some(LinkFailure::Unreachable));
}

#[tokio::test]
async fn refuses_an_address_that_cannot_be_one() {
    for address in [String::new(), "x".repeat(257), "with space".to_owned()] {
        let network = SignalNetwork::new();
        let (offering, remote) = network.offer_link_to_fake();
        let body = ProvisioningAddress {
            address: Some(address),
        };
        remote
            .send_request(request("/v1/address", body.encode_to_vec()))
            .expect("sent");
        let offered = timeout(BRIEFLY, offering).await.expect("in time");
        assert_eq!(offered.err(), Some(LinkFailure::BadAnswer));
    }
}

#[tokio::test]
async fn reads_the_account_the_phone_answers_with() {
    let answer = answer_of(&Phone::new()).await;
    assert_eq!(answer.account().to_string(), ACI);
    assert_eq!(answer.phone_number().as_str(), NUMBER);
    let shown = format!("{answer:?}");
    assert!(!shown.contains(CODE) && !shown.contains("1a2b"), "{shown}");
}

#[tokio::test]
async fn accepts_the_binary_form_of_the_identifiers() {
    let phone = Phone::new();
    let account = sig_comm_core::link::AccountId::parse(ACI).expect("a UUID");
    let mut message = phone.message();
    message.aci = None;
    message.aci_binary = Some(account.bytes().to_vec());
    let message = message.encode_to_vec();
    let answer = scan(|url| encrypted(url, &message))
        .await
        .expect("accepted");
    assert_eq!(answer.account(), account);
}

#[tokio::test]
async fn refuses_an_answer_that_was_altered_or_meant_for_another_code() {
    let message = Phone::new().message().encode_to_vec();
    let altered = scan(|url| {
        let mut body = encrypted(url, &message);
        let last = body.len() - 1;
        body[last] ^= 1;
        body
    });
    assert_eq!(altered.await.err(), Some(LinkFailure::BadAnswer));

    let network = SignalNetwork::new();
    let (earlier, _remote) = offered(&network).await;
    let replayed = encrypted(earlier.url(), &message);
    assert_eq!(scan(|_| replayed).await.err(), Some(LinkFailure::BadAnswer));
}

#[tokio::test]
async fn refuses_an_answer_over_the_size_limit() {
    let mut message = Phone::new().message();
    message.user_agent = Some("x".repeat(MAXIMUM_PROVISIONING_BYTES));
    let message = message.encode_to_vec();
    let oversized = scan(|url| encrypted(url, &message));
    assert_eq!(oversized.await.err(), Some(LinkFailure::BadAnswer));
}

#[tokio::test]
async fn refuses_an_answer_with_anything_missing_or_inconsistent() {
    type Spoil = fn(&mut ProvisionMessage);
    let spoilt: [(&str, Spoil); 14] = [
        ("no account", |message| message.aci = None),
        ("bad account", |message| message.aci = Some("x".to_owned())),
        ("two accounts", |message| {
            message.aci_binary = Some(vec![1; 16]);
        }),
        ("no phone identity", |message| message.pni = None),
        ("no number", |message| message.number = None),
        ("bad number", |message| {
            message.number = Some("4155550123".to_owned());
        }),
        ("no code", |message| message.provisioning_code = None),
        ("empty code", |message| {
            message.provisioning_code = Some(String::new());
        }),
        ("long code", |message| {
            message.provisioning_code = Some("x".repeat(257));
        }),
        ("no key", |message| message.aci_identity_key_private = None),
        ("short key", |message| {
            message.aci_identity_key_private = Some(vec![1; 31]);
        }),
        ("no second key", |message| {
            message.pni_identity_key_private = None;
        }),
        ("mismatched public key", |message| {
            let other = Phone::new().account_keys.identity_key().serialize();
            message.aci_identity_key_public = Some(other.into_vec());
        }),
        ("binary of the wrong length", |message| {
            message.aci = None;
            message.aci_binary = Some(vec![1; 15]);
        }),
    ];
    for (fault, spoil) in spoilt {
        let mut message = Phone::new().message();
        spoil(&mut message);
        let message = message.encode_to_vec();
        let outcome = scan(|url| encrypted(url, &message)).await;
        assert_eq!(outcome.err(), Some(LinkFailure::BadAnswer), "{fault}");
    }
    let garbage = scan(|url| encrypted(url, b"not a message"));
    assert_eq!(garbage.await.err(), Some(LinkFailure::BadAnswer));
}

#[tokio::test]
async fn reports_a_connection_that_ends_before_the_phone_answers() {
    let network = SignalNetwork::new();
    let (mut pending, remote) = offered(&network).await;
    remote.send_close(Some(1_000)).expect("sent");
    let outcome = timeout(BRIEFLY, pending.scanned()).await.expect("in time");
    assert_eq!(outcome.err(), Some(LinkFailure::Unreachable));
}

/// The registration request as the server received it.
struct Registration {
    headers: BTreeMap<String, String>,
    body: Value,
}

async fn received(remote: &FakeChatRemote) -> (u64, Registration) {
    loop {
        let sent = timeout(BRIEFLY, remote.receive_request())
            .await
            .expect("a request")
            .expect("readable")
            .expect("open");
        if sent.path.as_deref() != Some("/v1/devices/link") {
            continue;
        }
        assert_eq!(sent.verb.as_deref(), Some("PUT"));
        let headers = sent
            .headers
            .iter()
            .filter_map(|header| header.split_once(':'))
            .map(|(name, value)| (name.to_owned(), value.trim().to_owned()))
            .collect();
        let body = serde_json::from_slice(sent.body.as_deref().expect("a body")).expect("JSON");
        return (sent.id.expect("an id"), Registration { headers, body });
    }
}

fn accepted(device: u64) -> Value {
    json!({ "uuid": ACI, "pni": PNI, "deviceId": device })
}

fn respond(remote: &FakeChatRemote, id: u64, status: u32, body: &Value, headers: &[&str]) {
    let response = ResponseProto {
        id: Some(id),
        status: Some(status),
        message: None,
        headers: headers.iter().map(|&header| header.to_owned()).collect(),
        body: Some(body.to_string().into_bytes().into()),
    };
    remote.send_response(response).expect("sent");
}

/// Registers, with the server answering as `serve` says.
async fn register(
    phone: &Phone,
    serve: impl AsyncFnOnce(FakeChatRemote),
) -> Result<NewLink, LinkFailure> {
    let answer = answer_of(phone).await;
    let network = SignalNetwork::new();
    let (registering, remote) = network.register_to_fake(answer);
    let (outcome, ()) = tokio::join!(registering, serve(remote));
    outcome
}

async fn register_and_answer(status: u32, body: Value) -> Result<NewLink, LinkFailure> {
    register(&Phone::new(), async |remote| {
        let (id, _) = received(&remote).await;
        respond(&remote, id, status, &body, &[]);
    })
    .await
}

fn content(link: &NewLink, kind: RecordKind) -> Vec<u8> {
    let mut found = link.records.iter().filter(|record| record.kind == kind);
    let record = found.next().expect("a record");
    assert!(found.next().is_none(), "two records of {kind:?}");
    record.content.clone()
}

fn decoded(value: &Value) -> Vec<u8> {
    STANDARD
        .decode(value.as_str().expect("text"))
        .expect("base64")
}

/// The uploaded key is signed by the account's identity and matches the record that is kept.
fn assert_uploaded(uploaded: &Value, identity: &IdentityKey, public_key: &[u8], id: u32) {
    assert_eq!(uploaded["keyId"].as_u64(), Some(u64::from(id)));
    assert_eq!(decoded(&uploaded["publicKey"]), public_key);
    let signature = decoded(&uploaded["signature"]);
    assert!(
        identity
            .public_key()
            .verify_signature(public_key, &signature)
    );
}

#[tokio::test]
async fn registers_the_device_with_keys_signed_by_both_identities() {
    let phone = Phone::new();
    let mut sent = None;
    let link = register(&phone, async |remote| {
        let (id, registration) = received(&remote).await;
        respond(&remote, id, 200, &accepted(3), &[]);
        sent = Some(registration);
    })
    .await
    .expect("registered");
    let Registration { headers, body } = sent.expect("sent");

    assert_eq!(headers["content-type"], "application/json");
    let authorization = headers["authorization"]
        .strip_prefix("Basic ")
        .expect("basic authorization");
    let authorization = STANDARD.decode(authorization).expect("base64");
    assert_eq!(
        String::from_utf8(authorization).expect("text"),
        format!("{ACI}:{}", link.credentials.password)
    );
    assert!(link.credentials.password.len() >= 24);
    assert_eq!(link.credentials.account.to_string(), ACI);
    assert_eq!(link.credentials.device.number(), 3);
    assert_eq!(link.phone_identity.to_string(), PNI);

    assert_eq!(body["verificationCode"], CODE);
    let attributes = body["accountAttributes"].as_object().expect("an object");
    assert_eq!(attributes["fetchesMessages"], true);
    assert_eq!(attributes["capabilities"], json!({}));
    assert!(!attributes.contains_key("name"));
    for (field, kind) in [
        ("registrationId", RecordKind::AccountRegistrationId),
        ("pniRegistrationId", RecordKind::PhoneRegistrationId),
    ] {
        let number = attributes[field].as_u64().expect("a number");
        assert!((1..=16_383).contains(&number), "{number}");
        let kept = content(&link, kind);
        assert_eq!(
            u64::from(u32::from_be_bytes(kept.try_into().expect("four bytes"))),
            number
        );
    }

    for (keys, identity_kind, signed_kind, kyber_kind, signed_field, kyber_field) in [
        (
            &phone.account_keys,
            RecordKind::AccountIdentity,
            RecordKind::AccountSignedPreKey,
            RecordKind::AccountLastResortKey,
            "aciSignedPreKey",
            "aciPqLastResortPreKey",
        ),
        (
            &phone.phone_keys,
            RecordKind::PhoneIdentity,
            RecordKind::PhoneSignedPreKey,
            RecordKind::PhoneLastResortKey,
            "pniSignedPreKey",
            "pniPqLastResortPreKey",
        ),
    ] {
        let kept = IdentityKeyPair::try_from(content(&link, identity_kind).as_slice())
            .expect("an identity");
        assert_eq!(kept.identity_key(), keys.identity_key());

        let signed =
            SignedPreKeyRecord::deserialize(&content(&link, signed_kind)).expect("a signed key");
        let public_key = signed.public_key().expect("a key").serialize();
        let pair = KeyPair::new(
            PublicKey::deserialize(&public_key).expect("public"),
            signed.private_key().expect("private"),
        );
        assert_eq!(pair.public_key.serialize(), public_key);
        let id = u32::from(signed.id().expect("an id"));
        assert_uploaded(&body[signed_field], keys.identity_key(), &public_key, id);

        let kyber =
            KyberPreKeyRecord::deserialize(&content(&link, kyber_kind)).expect("a last resort key");
        let public_key = kyber.public_key().expect("a key").serialize();
        let id = u32::from(kyber.id().expect("an id"));
        assert_uploaded(&body[kyber_field], keys.identity_key(), &public_key, id);
    }
    assert_eq!(link.records.len(), 8);
}

#[tokio::test]
async fn takes_a_refusal_as_no_registration() {
    for (status, expected) in [
        (403, LinkFailure::Refused),
        (409, LinkFailure::Refused),
        (422, LinkFailure::Refused),
        (411, LinkFailure::TooManyDevices),
    ] {
        let outcome = register_and_answer(status, json!({})).await;
        assert_eq!(outcome.err(), Some(expected), "status {status}");
    }
    let delayed = register(&Phone::new(), async |remote| {
        let (id, _) = received(&remote).await;
        respond(&remote, id, 429, &json!({}), &["retry-after: 90"]);
    })
    .await;
    let expected = LinkFailure::DelayRequested(Duration::from_secs(90));
    assert_eq!(delayed.err(), Some(expected));
}

/// Signal may have added the device, so it must not be reported as refused.
#[tokio::test]
async fn reports_a_lost_or_unreadable_reply_as_uncertain() {
    let closed = register(&Phone::new(), async |remote| {
        received(&remote).await;
        remote.send_close(Some(1_000)).expect("sent");
    })
    .await;
    assert_eq!(closed.err(), Some(LinkFailure::Uncertain));

    for (status, body) in [
        (500, json!({})),
        (200, json!({})),
        (200, json!("text")),
        (200, accepted(0)),
        (200, accepted(128)),
        (200, accepted(4_294_967_297)),
        (200, json!({ "uuid": PNI, "pni": PNI, "deviceId": 3 })),
    ] {
        let outcome = register_and_answer(status, body.clone()).await;
        assert_eq!(
            outcome.err(),
            Some(LinkFailure::Uncertain),
            "{status} {body}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn reports_no_reply_in_time_as_uncertain() {
    let silent = register(&Phone::new(), async |remote| {
        received(&remote).await;
        tokio::time::sleep(Duration::from_mins(2)).await;
    })
    .await;
    assert_eq!(silent.err(), Some(LinkFailure::Uncertain));
}
