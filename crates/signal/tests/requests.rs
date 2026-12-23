//! The requests about keys, sent over the daemon's connection and answered as Signal's server does.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use libsignal_net::chat::fake::{FakeChatOptions, FakeChatRemote};
use libsignal_net::chat::{RequestProto, ResponseProto};
use serde_json::{Value, json};
use sig_comm_core::key_supply::{KeyCounts, KeyUpload, PublicPreKey, SignedPublicKey};
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::signal_service::{RequestFailure, SignalConnection, SignalRequests};
use sig_comm_signal::connection::{ChatLink, SignalNetwork};
use tokio::time::timeout;

const BRIEFLY: Duration = Duration::from_millis(500);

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

async fn counted(status: u32, headers: &[&str], body: &str) -> Result<KeyCounts, RequestFailure> {
    let (link, remote) = connected();
    let requests = link.requests();
    let answering = async {
        let (request, id) = next_request(&remote).await;
        assert_eq!(request.verb.as_deref(), Some("GET"));
        assert_eq!(request.path.as_deref(), Some("/v2/keys?identity=aci"));
        respond(&remote, id, status, headers, body);
    };
    let (outcome, ()) = tokio::join!(requests.key_counts(OurIdentity::Account), answering);
    outcome
}

#[tokio::test]
async fn asks_how_many_one_time_keys_signal_holds() {
    let counts = counted(200, &[], r#"{"count": 7, "pqCount": 100}"#).await;

    assert_eq!(
        counts,
        Ok(KeyCounts {
            one_time: 7,
            one_time_post_quantum: 100
        })
    );
}

#[tokio::test]
async fn does_not_guess_from_an_answer_it_cannot_read() {
    for body in [
        "",
        "{}",
        r#"{"count": 7}"#,
        r#"{"count": -1, "pqCount": 0}"#,
    ] {
        assert_eq!(
            counted(200, &[], body).await,
            Err(RequestFailure::BadAnswer),
            "{body}"
        );
    }
    assert_eq!(counted(401, &[], "").await, Err(RequestFailure::Refused));
    assert_eq!(
        counted(500, &[], "").await,
        Err(RequestFailure::Unreachable)
    );
    assert_eq!(
        counted(429, &["retry-after:30"], "").await,
        Err(RequestFailure::DelayRequested(Duration::from_secs(30)))
    );
}

fn signed(number: u32) -> SignedPublicKey {
    SignedPublicKey {
        number,
        public_key: vec![5; 33],
        signature: vec![6; 64],
    }
}

/// Uploads `keys` for the phone number identity and gives the body that was sent.
async fn uploaded(keys: KeyUpload, status: u32) -> (Value, Result<(), RequestFailure>) {
    let (link, remote) = connected();
    let requests = link.requests();
    let answering = async {
        let (request, id) = next_request(&remote).await;
        assert_eq!(request.verb.as_deref(), Some("PUT"));
        assert_eq!(request.path.as_deref(), Some("/v2/keys?identity=pni"));
        assert!(
            request
                .headers
                .iter()
                .any(|header| header.eq_ignore_ascii_case("content-type: application/json"))
        );
        respond(&remote, id, status, &[], "");
        serde_json::from_slice(&request.body.expect("a body")).expect("JSON")
    };
    let (outcome, body) = tokio::join!(requests.upload_keys(OurIdentity::Phone, keys), answering);
    (body, outcome)
}

#[tokio::test]
async fn uploads_the_public_halves_in_signals_form() {
    let keys = KeyUpload {
        one_time: vec![PublicPreKey {
            number: 1,
            public_key: vec![4; 33],
        }],
        one_time_post_quantum: vec![signed(2)],
        signed: Some(signed(3)),
        last_resort: Some(signed(4)),
    };

    let (body, outcome) = uploaded(keys, 200).await;

    assert_eq!(outcome, Ok(()));
    let with_signature = |number: u32| {
        json!({
            "keyId": number,
            "publicKey": STANDARD.encode([5; 33]),
            "signature": STANDARD.encode([6; 64]),
        })
    };
    assert_eq!(
        body,
        json!({
            "preKeys": [{"keyId": 1, "publicKey": STANDARD.encode([4; 33])}],
            "pqPreKeys": [with_signature(2)],
            "signedPreKey": with_signature(3),
            "pqLastResortPreKey": with_signature(4),
        })
    );
}

#[tokio::test]
async fn leaves_out_the_kinds_it_is_not_replacing() {
    let keys = KeyUpload {
        signed: Some(signed(3)),
        ..KeyUpload::default()
    };

    let (body, outcome) = uploaded(keys, 422).await;

    assert_eq!(outcome, Err(RequestFailure::Refused));
    let fields: Vec<&String> = body.as_object().expect("an object").keys().collect();
    assert_eq!(fields, ["signedPreKey"]);
}
