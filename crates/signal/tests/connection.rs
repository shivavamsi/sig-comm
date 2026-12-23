mod tls_server;

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use libsignal_net::chat::fake::{FakeChatOptions, FakeChatRemote, ReceiveRequestError};
use libsignal_net::chat::{ConnectError, RequestProto, ResponseProto};
use libsignal_net::infra::errors::RetryLater;
use sig_comm_core::limits::{
    MAXIMUM_ENVELOPE_BYTES, MAXIMUM_LINKING_UNDELIVERED_BYTES, MAXIMUM_PENDING_ENVELOPES,
    MAXIMUM_QUEUED_ENVELOPE_BYTES, MAXIMUM_UNDELIVERED_BYTES,
};
use sig_comm_core::signal_service::{ConnectFailure, ConnectionEvent, Envelope, SignalConnection};
use sig_comm_signal::connection::{ChatLink, KEEPALIVE_INTERVAL, SignalNetwork, failure_of};
use sig_comm_signal::transport::Metered;
use tls_server::{SERVER_NAME, TestCertificate};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::time::timeout;

const BRIEFLY: Duration = Duration::from_millis(200);

async fn connected() -> (ChatLink, FakeChatRemote) {
    connected_to(&SignalNetwork::new()).await
}

async fn connected_to(network: &SignalNetwork) -> (ChatLink, FakeChatRemote) {
    let (mut link, remote) = network.connect_to_fake(FakeChatOptions::default());
    let opening = next(&mut link).await;
    let signals_time = SystemTime::UNIX_EPOCH + Duration::from_millis(500);
    assert!(
        matches!(opening, Some(ConnectionEvent::ServerTime(time)) if time == signals_time),
        "{opening:?}"
    );
    (link, remote)
}

fn message(id: u64, content: Vec<u8>) -> RequestProto {
    RequestProto {
        verb: Some("PUT".to_owned()),
        path: Some("/api/v1/message".to_owned()),
        body: Some(content.into()),
        headers: vec!["x-signal-timestamp:1700000000000".to_owned()],
        id: Some(id),
    }
}

async fn next(link: &mut ChatLink) -> Option<ConnectionEvent> {
    timeout(BRIEFLY, link.next_event()).await.ok()
}

async fn next_envelope(link: &mut ChatLink) -> Option<Envelope> {
    match next(link).await? {
        ConnectionEvent::Envelope(envelope) => Some(envelope),
        _ => None,
    }
}

async fn all_that_arrive(link: &mut ChatLink) -> Vec<Envelope> {
    let mut envelopes = Vec::new();
    while let Some(envelope) = next_envelope(link).await {
        envelopes.push(envelope);
    }
    envelopes
}

async fn has_been_acknowledged(remote: &FakeChatRemote) -> bool {
    let sent = timeout(BRIEFLY, remote.receive_request()).await;
    matches!(sent, Ok(Err(ReceiveRequestError::GotResponse)))
}

#[tokio::test]
async fn delivers_a_message_and_acknowledges_it_only_when_told() {
    let (mut link, remote) = connected().await;
    remote
        .send_request(message(1, b"sealed".to_vec()))
        .expect("sent");

    let envelope = next_envelope(&mut link).await.expect("delivered");
    assert_eq!(envelope.content(), b"sealed");
    let sent_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    assert_eq!(envelope.delivered_at(), sent_at);
    assert!(!has_been_acknowledged(&remote).await);

    assert_eq!(envelope.acknowledge(), Ok(()));
    assert!(has_been_acknowledged(&remote).await);
}

#[tokio::test]
async fn never_holds_more_than_the_allowed_number_of_messages() {
    let (mut link, remote) = connected().await;
    for id in 0..70 {
        remote.send_request(message(id, vec![1])).expect("sent");
    }

    // One more message is waiting for room, and counts towards the limit.
    let mut held = all_that_arrive(&mut link).await;
    assert_eq!(held.len(), MAXIMUM_PENDING_ENVELOPES - 1);
    assert!(!has_been_acknowledged(&remote).await);

    drop(held.pop());
    assert_eq!(all_that_arrive(&mut link).await.len(), 1);
}

#[tokio::test]
async fn never_holds_more_bytes_of_messages_than_allowed() {
    let (mut link, remote) = connected().await;
    for id in 0..6 {
        let content = vec![1; MAXIMUM_ENVELOPE_BYTES];
        remote.send_request(message(id, content)).expect("sent");
    }

    let mut held = all_that_arrive(&mut link).await;
    let fitting = MAXIMUM_QUEUED_ENVELOPE_BYTES / MAXIMUM_ENVELOPE_BYTES;
    assert_eq!(held.len(), fitting);

    drop(held.pop());
    assert_eq!(all_that_arrive(&mut link).await.len(), 1);
}

#[tokio::test]
async fn holds_exactly_the_allowed_bytes_and_not_one_more() {
    let (mut link, remote) = connected().await;
    let fitting = MAXIMUM_QUEUED_ENVELOPE_BYTES / MAXIMUM_ENVELOPE_BYTES;
    let remainder = MAXIMUM_QUEUED_ENVELOPE_BYTES % MAXIMUM_ENVELOPE_BYTES;
    let sizes = std::iter::repeat_n(MAXIMUM_ENVELOPE_BYTES, fitting).chain([remainder, 1]);
    for (id, size) in (0..).zip(sizes) {
        let content = vec![1; size];
        remote.send_request(message(id, content)).expect("sent");
    }

    let mut held = all_that_arrive(&mut link).await;
    assert_eq!(held.len(), fitting + 1);
    let bytes: usize = held.iter().map(|envelope| envelope.content().len()).sum();
    assert_eq!(bytes, MAXIMUM_QUEUED_ENVELOPE_BYTES);

    drop(held.pop());
    assert_eq!(all_that_arrive(&mut link).await.len(), 1);
}

#[tokio::test]
async fn counts_messages_still_held_from_an_earlier_connection() {
    let network = SignalNetwork::new();
    let (mut first, remote) = connected_to(&network).await;
    for id in 0..70 {
        remote.send_request(message(id, vec![1])).expect("sent");
    }
    let held = all_that_arrive(&mut first).await;
    assert_eq!(held.len(), MAXIMUM_PENDING_ENVELOPES - 1);
    // Closing releases the one that was waiting for room.
    let closing = timeout(Duration::from_secs(1), first.close()).await;
    closing.expect("closing is not held up by a full intake");

    let (mut second, remote) = connected_to(&network).await;
    for id in 0..70 {
        remote.send_request(message(id, vec![1])).expect("sent");
    }
    assert!(all_that_arrive(&mut second).await.is_empty());
    drop(held);
    let after = all_that_arrive(&mut second).await;
    assert_eq!(after.len(), MAXIMUM_PENDING_ENVELOPES - 1);
}

/// Its bytes are dropped at once. What is left is refused like any other unreadable envelope, so
/// that Signal does not deliver it for ever.
#[tokio::test]
async fn hands_on_a_message_over_the_size_limit_without_its_bytes() {
    let (mut link, remote) = connected().await;
    let content = vec![1; MAXIMUM_ENVELOPE_BYTES + 1];
    remote.send_request(message(1, content)).expect("sent");

    let emptied = next_envelope(&mut link).await.expect("delivered");
    assert_eq!(emptied.content(), b"");
    assert!(!has_been_acknowledged(&remote).await);
    assert_eq!(emptied.acknowledge(), Ok(()));
    assert!(has_been_acknowledged(&remote).await);

    remote.send_request(message(2, vec![1])).expect("sent");
    let next = next_envelope(&mut link).await.expect("still delivering");
    assert_eq!(next.content(), [1]);
}

#[tokio::test]
async fn keeps_a_message_of_exactly_the_size_limit() {
    let (mut link, remote) = connected().await;
    let content = vec![1; MAXIMUM_ENVELOPE_BYTES];
    remote.send_request(message(1, content)).expect("sent");

    let envelope = next_envelope(&mut link).await.expect("delivered");

    assert_eq!(envelope.content().len(), MAXIMUM_ENVELOPE_BYTES);
}

#[tokio::test]
async fn reports_the_queue_being_empty() {
    let (mut link, remote) = connected().await;
    let mut request = message(1, Vec::new());
    request.path = Some("/api/v1/queue/empty".to_owned());
    remote.send_request(request).expect("sent");
    let event = next(&mut link).await;
    assert!(
        matches!(event, Some(ConnectionEvent::QueueEmptied)),
        "{event:?}"
    );
}

#[tokio::test]
async fn reports_a_closed_connection_as_lost() {
    let (mut link, remote) = connected().await;
    remote.send_close(Some(1_000)).expect("sent");
    assert!(matches!(next(&mut link).await, Some(ConnectionEvent::Lost)));
}

#[tokio::test]
async fn stays_connected_when_the_server_answers_a_check() {
    let (mut link, remote) = connected().await;
    link.check();
    let question = remote.receive_request().await.expect("readable");
    let question = question.expect("still open");
    assert_eq!(question.verb.as_deref(), Some("GET"));
    assert_eq!(question.path.as_deref(), Some("/v1/keepalive"));
    remote
        .send_response(ResponseProto {
            id: question.id,
            status: Some(200),
            message: Some("OK".to_owned()),
            headers: Vec::new(),
            body: None,
        })
        .expect("sent");
    assert!(next(&mut link).await.is_none());
}

#[tokio::test(start_paused = true)]
async fn drops_a_connection_that_does_not_answer_a_check() {
    let (mut link, _remote) = connected().await;
    link.check();
    let event = timeout(Duration::from_secs(30), link.next_event()).await;
    assert!(matches!(event, Ok(ConnectionEvent::Lost)), "{event:?}");
}

#[test]
fn tells_the_reasons_a_connection_was_refused_apart() {
    let later = RetryLater {
        retry_after_seconds: 90,
    };
    for (error, failure) in [
        (ConnectError::AppExpired, ConnectFailure::VersionExpired),
        (ConnectError::DeviceDeregistered, ConnectFailure::NotLinked),
        (
            ConnectError::RetryLater(later),
            ConnectFailure::DelayRequested(Duration::from_secs(90)),
        ),
        (ConnectError::Timeout, ConnectFailure::Unreachable),
        (ConnectError::AllAttemptsFailed, ConnectFailure::Unreachable),
        (
            ConnectError::InvalidConnectionConfiguration,
            ConnectFailure::Unreachable,
        ),
    ] {
        assert_eq!(failure_of(&error), failure, "{error}");
    }
}

#[tokio::test(start_paused = true)]
async fn asks_a_quiet_connection_for_an_answer_now_and_then() {
    let (mut link, remote) = connected().await;
    // The fake server gives up on a request after three seconds, so each wait here is shorter.
    let shortly = Duration::from_secs(2);
    let almost = KEEPALIVE_INTERVAL.saturating_sub(Duration::from_secs(3));
    let event = timeout(almost, link.next_event()).await;
    assert!(event.is_err(), "{event:?}");
    let asked = timeout(shortly, remote.receive_request()).await;
    assert!(asked.is_err(), "nothing is asked early");

    let (_event, asked) = tokio::join!(
        timeout(shortly, link.next_event()),
        timeout(shortly, remote.receive_request()),
    );
    let question = asked.expect("asked").expect("readable").expect("open");
    assert_eq!(question.path.as_deref(), Some("/v1/keepalive"));
}

/// The server here is verified exactly as Signal's would be, and there is no setting that relaxes
/// it.
#[tokio::test]
async fn refuses_a_server_that_signal_has_not_signed_every_time() {
    let certificate = TestCertificate::generate();
    let network = SignalNetwork::new();
    for attempt in 0..5 {
        let (address, serving) = certificate.serve_one(0);
        let outcome = network.connect_at(address).await;
        assert_eq!(
            outcome.err(),
            Some(ConnectFailure::Unreachable),
            "attempt {attempt}"
        );
        let handshake = serving.join().expect("served");
        assert!(
            matches!(handshake, Err(rustls::Error::AlertReceived(_))),
            "attempt {attempt}: {handshake:?}"
        );
    }
}

/// Shows that the refusal above is about who signed the certificate, not a broken test server.
#[test]
fn the_test_server_is_accepted_by_a_client_that_trusts_its_certificate() {
    let certificate = TestCertificate::generate();
    let (address, serving) = certificate.serve_one(1);
    let mut roots = rustls::RootCertStore::empty();
    roots.add(certificate.certificate.clone()).expect("root");
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = SERVER_NAME.try_into().expect("a name");
    let mut client = rustls::ClientConnection::new(Arc::new(config), name).expect("client");
    let mut socket = std::net::TcpStream::connect(address).expect("connected");
    let mut stream = rustls::Stream::new(&mut client, &mut socket);
    let mut byte = [0; 1];
    std::io::Read::read_exact(&mut stream, &mut byte).expect("read");
    drop(socket);
    assert_eq!(serving.join().expect("served"), Ok(()));
}

/// While nothing can be processed, an answer may never come. Questions must not pile up.
#[tokio::test]
async fn asks_again_only_once_the_last_question_is_settled() {
    let (mut link, remote) = connected().await;
    link.check();
    link.check();
    let question = remote.receive_request().await.expect("readable");
    let question = question.expect("still open");
    let another = timeout(BRIEFLY, remote.receive_request()).await;
    assert!(another.is_err(), "a second question was sent");

    remote
        .send_response(ResponseProto {
            id: question.id,
            status: Some(200),
            message: Some("OK".to_owned()),
            headers: Vec::new(),
            body: None,
        })
        .expect("sent");
    assert!(next(&mut link).await.is_none());
    link.check();
    let next_question = remote.receive_request().await.expect("readable");
    assert!(next_question.is_some());
}

/// Waits until the server's opening notices are through, as each one restarts the read limit.
async fn settle(link: &mut ChatLink, remote: &FakeChatRemote) {
    let mut emptied = message(0, Vec::new());
    emptied.path = Some("/api/v1/queue/empty".to_owned());
    remote.send_request(emptied).expect("sent");
    let event = next(link).await;
    assert!(
        matches!(event, Some(ConnectionEvent::QueueEmptied)),
        "{event:?}"
    );
}

/// A connection under this network's read limit, read up to that limit.
async fn spent(network: &SignalNetwork) -> (Metered<DuplexStream>, DuplexStream) {
    let (near, mut far) = duplex(2 * MAXIMUM_UNDELIVERED_BYTES);
    let waiting = vec![0; MAXIMUM_UNDELIVERED_BYTES + 1];
    far.write_all(&waiting).await.expect("buffered");
    let mut reader = Metered::new(near, network.read_budget());
    let mut allowed = vec![0; MAXIMUM_UNDELIVERED_BYTES];
    reader.read_exact(&mut allowed).await.expect("read");
    assert!(!reads_one_more(&mut reader).await);
    (reader, far)
}

async fn reads_one_more(reader: &mut Metered<DuplexStream>) -> bool {
    timeout(BRIEFLY, reader.read_exact(&mut [0])).await.is_ok()
}

/// Messages waiting for room must not keep the administrator from linking again.
#[tokio::test]
async fn reads_linking_traffic_up_to_its_own_limit_while_message_reading_has_stopped() {
    let network = SignalNetwork::new();
    let (_messages, _their_end) = spent(&network).await;

    let (near, mut far) = duplex(2 * MAXIMUM_LINKING_UNDELIVERED_BYTES);
    let waiting = vec![0; MAXIMUM_LINKING_UNDELIVERED_BYTES + 1];
    far.write_all(&waiting).await.expect("buffered");
    let mut linking = Metered::new(near, network.linking_budget());
    let mut allowed = vec![0; MAXIMUM_LINKING_UNDELIVERED_BYTES];
    linking.read_exact(&mut allowed).await.expect("read");
    assert!(!reads_one_more(&mut linking).await);
}

#[tokio::test]
async fn reads_on_once_a_message_has_arrived() {
    let network = SignalNetwork::new();
    let (mut link, remote) = connected_to(&network).await;
    settle(&mut link, &remote).await;
    let (mut reader, _far) = spent(&network).await;

    remote.send_request(message(1, vec![1])).expect("sent");
    next_envelope(&mut link).await.expect("delivered");
    assert!(reads_one_more(&mut reader).await);
}

#[tokio::test]
async fn reads_on_once_the_server_has_answered_a_check() {
    let network = SignalNetwork::new();
    let (mut link, remote) = connected_to(&network).await;
    settle(&mut link, &remote).await;
    let (mut reader, _far) = spent(&network).await;

    link.check();
    let question = remote.receive_request().await.expect("readable");
    remote
        .send_response(ResponseProto {
            id: question.expect("still open").id,
            status: Some(200),
            message: Some("OK".to_owned()),
            headers: Vec::new(),
            body: None,
        })
        .expect("sent");
    assert!(next(&mut link).await.is_none());
    assert!(reads_one_more(&mut reader).await);
}
