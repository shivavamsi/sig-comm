mod tls_server;

use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::Duration;

use libsignal_net::infra::OverrideNagleAlgorithm;
use libsignal_net::infra::certs::RootCertificates;
use libsignal_net::infra::host::Host;
use libsignal_net::infra::route::{
    Connector, ConnectorFactory, DirectOrProxyRoute, TcpRoute, TlsRoute, TlsRouteFragment,
    TransportRoute,
};
use sig_comm_signal::transport::{Metered, MeteredConnectorFactory, ReadBudget};
use tls_server::{SERVER_NAME, TestCertificate};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::time::timeout;

const LIMIT: usize = 1_000;
const BRIEFLY: Duration = Duration::from_millis(50);

async fn far_end_that_sends(bytes: usize) -> (DuplexStream, DuplexStream) {
    let (near, mut far) = duplex(64 * 1024);
    far.write_all(&vec![7; bytes]).await.expect("buffered");
    (near, far)
}

/// Reads until reading pauses, and reports how much arrived.
async fn read_until_paused(reader: &mut (impl AsyncRead + Unpin)) -> usize {
    let mut chunk = [0; 4_096];
    let mut total = 0;
    while let Ok(read) = timeout(BRIEFLY, reader.read(&mut chunk)).await {
        let length = read.expect("readable");
        assert_ne!(length, 0, "the far end is still there");
        total += length;
    }
    total
}

#[tokio::test(start_paused = true)]
async fn stops_reading_at_the_budget_until_a_message_arrives() {
    let (near, _far) = far_end_that_sends(2 * LIMIT + 1).await;
    let budget = ReadBudget::new(LIMIT);
    let mut reader = Metered::new(near, Arc::clone(&budget));

    assert_eq!(read_until_paused(&mut reader).await, LIMIT);
    budget.delivered();
    assert_eq!(read_until_paused(&mut reader).await, LIMIT);
    budget.delivered();
    assert_eq!(read_until_paused(&mut reader).await, 1);
}

#[tokio::test]
async fn wakes_a_paused_reader_when_a_message_arrives() {
    let (near, _far) = far_end_that_sends(LIMIT + 1).await;
    let budget = ReadBudget::new(LIMIT);
    let mut reader = Metered::new(near, Arc::clone(&budget));
    let mut all_of_it = vec![0; LIMIT];
    reader.read_exact(&mut all_of_it).await.expect("read");

    let paused = tokio::spawn(async move {
        let mut next = [0; 1];
        reader.read_exact(&mut next).await.map(|_| next)
    });
    tokio::time::sleep(BRIEFLY).await;
    assert!(!paused.is_finished());
    budget.delivered();
    let next = timeout(Duration::from_secs(5), paused)
        .await
        .expect("woken");
    assert_eq!(next.expect("joined").expect("read"), [7]);
}

#[tokio::test]
async fn writes_without_a_limit() {
    let (near, mut far) = duplex(64 * 1024);
    let mut writer = Metered::new(near, ReadBudget::new(1));
    writer.write_all(&[3; 5_000]).await.expect("written");
    writer.flush().await.expect("flushed");
    let mut received = vec![0; 5_000];
    far.read_exact(&mut received).await.expect("read");
    assert_eq!(received, [3; 5_000]);
}

/// The connectors handed to Signal's library keep the limit on their TLS connections.
#[tokio::test]
async fn limits_what_is_read_from_a_real_connection() {
    let certificate = TestCertificate::generate();
    let (address, serving) = certificate.serve_one(20 * LIMIT);
    let budget = ReadBudget::new(LIMIT);
    let factory = MeteredConnectorFactory::new(Arc::clone(&budget));
    let route: TransportRoute = TlsRoute {
        fragment: TlsRouteFragment {
            root_certs: RootCertificates::FromDer(certificate.certificate.to_vec().into()),
            sni: Host::Domain(SERVER_NAME.into()),
            alpn: None,
            min_protocol_version: None,
        },
        inner: DirectOrProxyRoute::Direct(TcpRoute {
            address: address.ip(),
            port: NonZeroU16::new(address.port()).expect("a port"),
            override_nagle_algorithm: OverrideNagleAlgorithm::UseSystemDefault,
        }),
    };

    let connector = ConnectorFactory::<TransportRoute>::make(&factory);
    let mut stream = connector
        .connect_over((), route, "test")
        .await
        .expect("connected");
    let mut first = vec![0; LIMIT];
    stream.read_exact(&mut first).await.expect("read");
    let mut more = [0; 1];
    let beyond = timeout(Duration::from_millis(300), stream.read(&mut more)).await;
    assert!(beyond.is_err(), "{beyond:?}");

    budget.delivered();
    let read_on = timeout(Duration::from_secs(5), stream.read_exact(&mut first)).await;
    read_on.expect("not held back").expect("read on");
    drop(stream);
    assert_eq!(serving.join().expect("served"), Ok(()));
}
