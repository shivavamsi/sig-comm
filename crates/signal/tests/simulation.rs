use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId};
use sig_comm_core::key_supply::{KeyCounts, KeyUpload, PublicPreKey, SignedPublicKey};
use sig_comm_core::limits::MAXIMUM_PENDING_ENVELOPES;
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::signal_service::{
    ConnectFailure, ConnectionEvent, ConnectionLost, Envelope, RequestFailure, SignalConnection,
    SignalRequests, SignalService,
};
use sig_comm_signal::simulation::{SimulatedLink, SimulatedSignal};
use tokio::time::{Instant, timeout};

const BRIEFLY: Duration = Duration::from_secs(1);

fn credentials() -> Credentials {
    Credentials {
        account: AccountId::from_bytes([1; 16]),
        device: DeviceId::new(2).expect("a device"),
        password: "password".to_owned(),
    }
}

fn signals_time() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000)
}

async fn connect(signal: &SimulatedSignal) -> SimulatedLink {
    let mut link = signal.connect(&credentials()).await.expect("connected");
    let opening = next(&mut link).await;
    assert!(
        matches!(opening, Some(ConnectionEvent::ServerTime(time)) if time == signals_time()),
        "{opening:?}"
    );
    link
}

async fn next(link: &mut SimulatedLink) -> Option<ConnectionEvent> {
    timeout(BRIEFLY, link.next_event()).await.ok()
}

/// Everything delivered until nothing more arrives.
async fn delivered(link: &mut SimulatedLink) -> Vec<Envelope> {
    let mut envelopes = Vec::new();
    while let Some(event) = next(link).await {
        if let ConnectionEvent::Envelope(envelope) = event {
            envelopes.push(envelope);
        }
    }
    envelopes
}

fn contents(envelopes: &[Envelope]) -> Vec<&[u8]> {
    envelopes.iter().map(Envelope::content).collect()
}

fn signal() -> SimulatedSignal {
    SimulatedSignal::new(signals_time)
}

#[tokio::test(start_paused = true)]
async fn delivers_what_it_holds_and_keeps_it_until_acknowledged() {
    let signal = signal();
    signal.send(b"first");
    signal.send(b"second");
    let mut link = connect(&signal).await;

    let mut envelopes = delivered(&mut link).await;
    assert_eq!(contents(&envelopes), [&b"first"[..], b"second"]);
    assert_eq!(envelopes.remove(0).acknowledge(), Ok(()));
    assert_eq!(signal.acknowledged(), 1);
    link.close().await;

    let mut again = connect(&signal).await;
    assert_eq!(contents(&delivered(&mut again).await), [b"second"]);
}

#[tokio::test(start_paused = true)]
async fn says_when_it_has_nothing_more_and_delivers_what_comes_later() {
    let signal = signal();
    let mut link = connect(&signal).await;
    let empty = next(&mut link).await;
    assert!(
        matches!(empty, Some(ConnectionEvent::QueueEmptied)),
        "{empty:?}"
    );
    signal.send(b"later");
    assert_eq!(contents(&delivered(&mut link).await), [b"later"]);
}

#[tokio::test(start_paused = true)]
async fn delays_a_connection() {
    let signal = signal();
    signal.delay_connections(Duration::from_secs(20));
    let started = Instant::now();
    connect(&signal).await;
    assert_eq!(started.elapsed().as_secs(), 20);
}

#[tokio::test(start_paused = true)]
async fn fails_connections_as_told_and_records_every_attempt() {
    let signal = signal();
    let asked_to_wait = ConnectFailure::DelayRequested(Duration::from_secs(90));
    signal.refuse(asked_to_wait);
    signal.refuse(ConnectFailure::VersionExpired);
    for failure in [asked_to_wait, ConnectFailure::VersionExpired] {
        assert_eq!(signal.connect(&credentials()).await.err(), Some(failure));
    }
    signal.set_reachable(false);
    let outcome = signal.connect(&credentials()).await;
    assert_eq!(outcome.err(), Some(ConnectFailure::Unreachable));
    signal.set_reachable(true);
    connect(&signal).await;
    assert_eq!(signal.attempts().len(), 4);
}

#[tokio::test(start_paused = true)]
async fn drops_a_connection_and_delivers_again_on_the_next() {
    let signal = signal();
    signal.send(b"kept");
    let mut link = connect(&signal).await;
    let mut envelopes = delivered(&mut link).await;

    assert!(signal.is_connected());
    assert_eq!(signal.delivered(), 1);
    signal.drop_connection();
    assert!(!signal.is_connected());
    let lost = next(&mut link).await;
    assert!(matches!(lost, Some(ConnectionEvent::Lost)), "{lost:?}");
    assert_eq!(envelopes.remove(0).acknowledge(), Err(ConnectionLost));
    assert_eq!(signal.acknowledged(), 0);

    let mut again = connect(&signal).await;
    assert_eq!(contents(&delivered(&mut again).await), [b"kept"]);
}

#[tokio::test(start_paused = true)]
async fn loses_an_acknowledgement_without_telling() {
    let signal = signal();
    signal.send(b"repeated");
    signal.lose_acknowledgements(true);
    let mut link = connect(&signal).await;
    let envelope = delivered(&mut link).await.remove(0);
    assert_eq!(envelope.acknowledge(), Ok(()));
    link.close().await;

    signal.lose_acknowledgements(false);
    let mut again = connect(&signal).await;
    assert_eq!(contents(&delivered(&mut again).await), [b"repeated"]);
}

#[tokio::test(start_paused = true)]
async fn delivers_out_of_order_when_told() {
    let signal = signal();
    signal.send(b"first");
    signal.send(b"second");
    signal.reverse_waiting();
    let mut link = connect(&signal).await;
    assert_eq!(
        contents(&delivered(&mut link).await),
        [&b"second"[..], b"first"]
    );
}

#[tokio::test(start_paused = true)]
async fn keeps_a_checked_connection_that_still_works() {
    let signal = signal();
    let mut link = connect(&signal).await;
    delivered(&mut link).await;
    link.check();
    let event = timeout(Duration::from_mins(1), link.next_event()).await;
    assert!(event.is_err(), "{event:?}");
    assert_eq!(signal.checks(), 1);
}

/// A connection can die without a word, as after sleep. Only a check finds out.
#[tokio::test(start_paused = true)]
async fn lets_a_silent_connection_be_found_by_a_check() {
    let signal = signal();
    let mut link = connect(&signal).await;
    delivered(&mut link).await;
    signal.silence_connection();
    assert!(!signal.is_connected());
    signal.send(b"never arrives here");
    let event = timeout(Duration::from_mins(1), link.next_event()).await;
    assert!(event.is_err(), "{event:?}");

    let checked_at = Instant::now();
    link.check();
    let lost = timeout(Duration::from_mins(1), link.next_event()).await;
    assert!(matches!(lost, Ok(ConnectionEvent::Lost)), "{lost:?}");
    assert_eq!(checked_at.elapsed().as_secs(), 5);

    let mut again = connect(&signal).await;
    assert_eq!(delivered(&mut again).await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn holds_no_more_than_the_real_adapter_would() {
    let signal = signal();
    for _ in 0..2 * MAXIMUM_PENDING_ENVELOPES {
        signal.send(b"one of many");
    }
    let mut link = connect(&signal).await;
    assert_eq!(
        delivered(&mut link).await.len(),
        MAXIMUM_PENDING_ENVELOPES - 1
    );
}

#[tokio::test(start_paused = true)]
async fn counts_messages_still_held_from_an_earlier_connection() {
    let signal = signal();
    for _ in 0..2 * MAXIMUM_PENDING_ENVELOPES {
        signal.send(b"one of many");
    }
    let mut first = connect(&signal).await;
    let held = delivered(&mut first).await;
    first.close().await;

    let mut second = connect(&signal).await;
    assert!(delivered(&mut second).await.is_empty());
    drop(held);
    assert!(!delivered(&mut second).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn counts_the_connections_open_at_once() {
    let signal = signal();
    let first = connect(&signal).await;
    let second = connect(&signal).await;
    assert_eq!(signal.open_connections(), 2);
    drop(first);
    second.close().await;
    assert_eq!(signal.open_connections(), 0);
    assert_eq!(signal.most_connections_at_once(), 2);
}

fn one_time_keys(count: u32) -> KeyUpload {
    KeyUpload {
        one_time: (1..=count)
            .map(|number| PublicPreKey {
                number,
                public_key: vec![1],
            })
            .collect(),
        ..KeyUpload::default()
    }
}

const fn holding(one_time: u32) -> KeyCounts {
    KeyCounts {
        one_time,
        one_time_post_quantum: 0,
    }
}

#[tokio::test(start_paused = true)]
async fn holds_the_keys_uploaded_to_it_and_counts_what_is_left() {
    let signal = signal();
    let link = connect(&signal).await;
    let requests = link.requests();
    let account = OurIdentity::Account;
    assert_eq!(requests.key_counts(account).await, Ok(holding(0)));

    requests
        .upload_keys(account, one_time_keys(3))
        .await
        .expect("uploaded");
    let signed = KeyUpload {
        signed: Some(SignedPublicKey {
            number: 9,
            public_key: vec![2],
            signature: vec![3],
        }),
        ..KeyUpload::default()
    };
    requests
        .upload_keys(account, signed.clone())
        .await
        .expect("uploaded");

    // An upload replaces the kinds it names and leaves the others.
    assert_eq!(requests.key_counts(account).await, Ok(holding(3)));
    assert_eq!(signal.held_keys(account).signed, signed.signed);
    assert_eq!(
        requests.key_counts(OurIdentity::Phone).await,
        Ok(holding(0))
    );
    signal.use_one_time_keys(account, 2);
    assert_eq!(requests.key_counts(account).await, Ok(holding(1)));
    assert_eq!(signal.uploads(), 2);
}

#[tokio::test(start_paused = true)]
async fn fails_requests_as_told_and_once_the_connection_has_ended() {
    let signal = signal();
    let link = connect(&signal).await;
    let requests = link.requests();
    let account = OurIdentity::Account;

    signal.fail_next_request(RequestFailure::Refused);
    let refused = requests.upload_keys(account, one_time_keys(1)).await;
    assert_eq!(refused, Err(RequestFailure::Refused));
    assert_eq!(requests.key_counts(account).await, Ok(holding(0)));

    signal.lose_next_upload_answer();
    let unanswered = requests.upload_keys(account, one_time_keys(2)).await;
    assert_eq!(unanswered, Err(RequestFailure::Unreachable));
    assert_eq!(
        requests.key_counts(account).await,
        Ok(holding(2)),
        "it took effect"
    );

    signal.drop_connection();
    assert_eq!(
        requests.key_counts(account).await,
        Err(RequestFailure::Unreachable)
    );
}
