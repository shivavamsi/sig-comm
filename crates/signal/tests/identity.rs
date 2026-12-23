use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use libsignal_net::chat::ResponseProto;
use libsignal_net::chat::fake::FakeChatRemote;
use libsignal_protocol::IdentityKeyPair;
use rand::TryRngCore as _;
use serde_json::{Value, json};
use sig_comm_core::link::AccountId;
use sig_comm_core::signal_service::IdentityFailure;
use sig_comm_core::trust::Identity;
use sig_comm_signal::connection::SignalNetwork;
use sig_comm_signal::identity::{public_identity, safety_number};
use sig_comm_signal::simulation::{our_identity, our_identity_keys};
use tokio::time::timeout;

const BRIEFLY: Duration = Duration::from_millis(500);
const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);

fn some_identity() -> Identity {
    let mut random = rand::rngs::OsRng.unwrap_err();
    let keys = IdentityKeyPair::generate(&mut random);
    Identity::from_bytes(&keys.identity_key().serialize()).expect("an identity")
}

fn found(uuid: &str, key: &[u8]) -> Value {
    json!({"elements": [{"uuid": uuid, "identityKey": STANDARD.encode(key)}]})
}

/// Asks for Alex's identity and answers as `status`, `body` and `headers` say.
async fn answered(
    status: u32,
    body: Vec<u8>,
    headers: &[&str],
) -> Result<Identity, IdentityFailure> {
    let network = SignalNetwork::new();
    let (fetching, remote) = network.fetch_identity_to_fake(ALEX);
    let answering = async {
        let (request, id) = next_request(&remote).await;
        assert_eq!(request.verb.as_deref(), Some("POST"));
        assert_eq!(
            request.path.as_deref(),
            Some("/v1/profile/identity_check/batch")
        );
        assert!(
            request
                .headers
                .iter()
                .all(|header| !header.to_ascii_lowercase().starts_with("authorization")),
            "asked without saying who is asking"
        );
        let asked: Value = serde_json::from_slice(&request.body.expect("a body")).expect("JSON");
        assert_eq!(
            asked,
            json!({"elements": [{"uuid": ALEX.to_string(), "fingerprint": "AAAAAA=="}]})
        );
        let response = ResponseProto {
            id: Some(id),
            status: Some(status),
            message: None,
            headers: headers.iter().map(|&header| header.to_owned()).collect(),
            body: Some(body.into()),
        };
        remote.send_response(response).expect("sent");
    };
    let (outcome, ()) = tokio::join!(fetching, answering);
    outcome
}

async fn next_request(remote: &FakeChatRemote) -> (libsignal_net::chat::RequestProto, u64) {
    let request = timeout(BRIEFLY, remote.receive_request())
        .await
        .expect("in time")
        .expect("received")
        .expect("a request");
    let id = request.id.expect("an ID");
    (request, id)
}

async fn answered_with(body: &Value) -> Result<Identity, IdentityFailure> {
    answered(200, body.to_string().into_bytes(), &[]).await
}

#[tokio::test]
async fn gives_the_identity_signal_holds_for_the_account() {
    let identity = some_identity();
    let body = found(&ALEX.to_string(), identity.bytes());

    assert_eq!(answered_with(&body).await, Ok(identity));
}

#[tokio::test]
async fn says_when_signal_holds_none() {
    let nobody = json!({"elements": []});
    assert_eq!(
        answered_with(&nobody).await,
        Err(IdentityFailure::NoSuchAccount)
    );
}

#[tokio::test]
async fn believes_only_a_usable_answer_about_the_account_asked_for() {
    let identity = some_identity();
    let other = AccountId::from_bytes([0x2b; 16]).to_string();
    let alex = ALEX.to_string();
    for body in [
        found(&other, identity.bytes()),
        found(&alex, &identity.bytes()[..32]),
        found(&alex, &[9; 33]),
        json!({"elements": [{"uuid": alex, "identityKey": "not base64!"}]}),
        json!({"elements": [{"uuid": alex}]}),
        json!({"elements": "none"}),
        json!({}),
    ] {
        assert_eq!(
            answered_with(&body).await,
            Err(IdentityFailure::BadAnswer),
            "{body}"
        );
    }
    assert_eq!(
        answered(200, b"not JSON".to_vec(), &[]).await,
        Err(IdentityFailure::BadAnswer)
    );
    let oversized = vec![b' '; 100_000];
    assert_eq!(
        answered(200, oversized, &[]).await,
        Err(IdentityFailure::BadAnswer)
    );
}

#[tokio::test]
async fn passes_on_that_signal_asked_to_wait_or_refused() {
    assert_eq!(
        answered(429, Vec::new(), &["retry-after:30"]).await,
        Err(IdentityFailure::DelayRequested(Duration::from_secs(30)))
    );
    assert_eq!(
        answered(500, Vec::new(), &[]).await,
        Err(IdentityFailure::BadAnswer)
    );
}

#[tokio::test]
async fn counts_a_lost_connection_as_signal_out_of_reach() {
    let network = SignalNetwork::new();
    let (fetching, remote) = network.fetch_identity_to_fake(ALEX);
    let leaving = async {
        next_request(&remote).await;
        drop(remote);
    };

    let (outcome, ()) = tokio::join!(fetching, leaving);
    assert_eq!(outcome, Err(IdentityFailure::Unreachable));
}

#[test]
fn reads_our_public_identity_from_the_saved_pair() {
    assert_eq!(public_identity(&our_identity_keys()), Some(our_identity()));
    assert_eq!(public_identity(b"damaged"), None);
}

/// libsignal's own test vector for the number two people compare.
#[test]
fn makes_the_safety_number_signal_shows() {
    let key = |hex: &str| {
        let bytes: Vec<u8> = hex
            .as_bytes()
            .chunks(2)
            .map(|pair| {
                let pair = std::str::from_utf8(pair).expect("ASCII");
                u8::from_str_radix(pair, 16).expect("hex")
            })
            .collect();
        Identity::from_bytes(&bytes).expect("an identity")
    };
    let alice = key("0506863bc66d02b40d27b8d49ca7c09e9239236f9d7d25d6fcca5ce13c7064d868");
    let bob = key("05f781b6fb32fed9ba1cf2de978d4d5da28dc34046ae814402b5c0dbd96fda907b");
    let expected = "300354477692869396892869876765458257569162576843440918079131";

    assert_eq!(
        safety_number(b"+14152222222", alice, b"+14153333333", bob).as_deref(),
        Some(expected)
    );
    assert_eq!(
        safety_number(b"+14153333333", bob, b"+14152222222", alice).as_deref(),
        Some(expected)
    );
}
