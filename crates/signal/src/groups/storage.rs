//! One request to Signal's group service, over HTTPS. The connection is libsignal's, verified
//! against Signal's own certificate authority; the service speaks HTTP, which hyper does.

use std::net::IpAddr;
use std::num::NonZeroU16;
use std::time::Duration;

use http::header::{ACCEPT, AUTHORIZATION, HOST, RETRY_AFTER, USER_AGENT};
use http::{HeaderValue, Request};
use http_body_util::{BodyExt as _, Empty, Limited};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use libsignal_net::certs::SIGNAL_ROOT_CERTIFICATES;
use libsignal_net::infra::certs::RootCertificates;
use libsignal_net::infra::dns::DnsResolver;
use libsignal_net::infra::errors::TransportConnectError;
use libsignal_net::infra::host::Host;
use libsignal_net::infra::route::{
    ComposedConnector, ErrorHandling, NoDelay, TcpRoute, TlsRoute, TlsRouteFragment,
    connect_resolved,
};
use libsignal_net::infra::tcp_ssl::{StatelessTcp, StatelessTls};
use libsignal_net::infra::{Alpn, OverrideNagleAlgorithm};
use sig_comm_core::limits::MAXIMUM_GROUP_ANSWER_BYTES;
use sig_comm_core::signal_service::GroupFailure;

use super::Reply;

const SERVICE: &str = "storage.signal.org";
const HTTPS_PORT: NonZeroU16 = NonZeroU16::new(443).expect("not zero");
const AGENT: &str = concat!("sig-comm/", env!("CARGO_PKG_VERSION"));

fn retry_after(value: Option<&HeaderValue>) -> Option<Duration> {
    let seconds = value?.to_str().ok()?.parse().ok()?;
    Some(Duration::from_secs(seconds))
}

/// `GET /v2/groups`, which answers about the group that `authorization` belongs to. The caller
/// bounds the time.
pub(crate) async fn get_group(
    names: &DnsResolver,
    authorization: &str,
) -> Result<Reply, GroupFailure> {
    let addresses = names
        .lookup_ip(SERVICE)
        .await
        .map_err(|_cause| GroupFailure::Unreachable)?;
    request(
        addresses.into_iter(),
        HTTPS_PORT,
        SIGNAL_ROOT_CERTIFICATES,
        authorization,
    )
    .await
}

/// The same request to any address, trusting only `root_certs`.
pub(super) async fn request(
    addresses: impl Iterator<Item = IpAddr>,
    port: NonZeroU16,
    root_certs: RootCertificates,
    authorization: &str,
) -> Result<Reply, GroupFailure> {
    let routes: Vec<_> = addresses
        .map(|address| TlsRoute {
            fragment: TlsRouteFragment {
                root_certs: root_certs.clone(),
                sni: Host::Domain(SERVICE.into()),
                alpn: Some(Alpn::Http1_1),
                min_protocol_version: None,
            },
            inner: TcpRoute {
                address,
                port,
                override_nagle_algorithm: OverrideNagleAlgorithm::UseSystemDefault,
            },
        })
        .collect();
    if routes.is_empty() {
        return Err(GroupFailure::Unreachable);
    }
    let (connected, _outcomes) = connect_resolved(
        routes,
        NoDelay,
        ComposedConnector::new(StatelessTls, StatelessTcp),
        (),
        "sig-comm",
        |_error: TransportConnectError| ErrorHandling::<TransportConnectError>::Continue,
    )
    .await;
    let stream = connected.map_err(|_cause| GroupFailure::Unreachable)?;

    let (mut sender, connection) = http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|_cause| GroupFailure::Unreachable)?;
    let request = Request::get("/v2/groups")
        .header(HOST, SERVICE)
        .header(USER_AGENT, AGENT)
        .header(ACCEPT, "application/x-protobuf")
        .header(AUTHORIZATION, authorization)
        .body(Empty::<&'static [u8]>::new())
        .map_err(|_cause| GroupFailure::Refused)?;
    let exchange = async {
        let response = sender.send_request(request).await.ok()?;
        let (head, body) = response.into_parts();
        let body = Limited::new(body, MAXIMUM_GROUP_ANSWER_BYTES)
            .collect()
            .await
            .ok()?;
        Some(Reply {
            status: head.status.as_u16(),
            retry_after: retry_after(head.headers.get(RETRY_AFTER)),
            body: body.to_bytes().to_vec(),
        })
    };
    // The connection has to be driven while the answer is read.
    tokio::pin!(exchange);
    tokio::select! {
        reply = &mut exchange => reply,
        _closed = connection => exchange.await,
    }
    .ok_or(GroupFailure::Unreachable)
}
