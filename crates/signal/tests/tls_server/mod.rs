//! A local TLS server whose certificate is made for the test, so Signal has not signed it.

#![allow(
    dead_code,
    reason = "each test binary that has this module uses a part of it"
)]

use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection};

pub const SERVER_NAME: &str = "grpc.chat.signal.org";

pub struct TestCertificate {
    pub certificate: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
}

impl TestCertificate {
    /// Self-signed, for Signal's server name. Made afresh so that no private key is committed.
    pub fn generate() -> Self {
        Self::generate_for(SERVER_NAME)
    }

    pub fn generate_for(server_name: &str) -> Self {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("certificate-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let output = Command::new("openssl")
            .current_dir(&folder)
            .args(["req", "-x509", "-nodes", "-days", "1"])
            .args(["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1"])
            .args(["-keyout", "key.pem", "-out", "certificate.pem"])
            .args(["-subj", &format!("/CN={server_name}")])
            .args(["-addext", &format!("subjectAltName=DNS:{server_name}")])
            .args(["-addext", "basicConstraints=critical,CA:FALSE"])
            .output()
            .expect("openssl runs");
        assert!(output.status.success(), "{output:?}");
        let made = Self {
            certificate: CertificateDer::from_pem_file(folder.join("certificate.pem"))
                .expect("certificate"),
            key: PrivateKeyDer::from_pem_file(folder.join("key.pem")).expect("key"),
        };
        std::fs::remove_dir_all(&folder).expect("removed");
        made
    }

    fn config(&self) -> ServerConfig {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(vec![self.certificate.clone()], self.key.clone_key())
            .expect("usable certificate")
    }

    /// Serves one HTTP request with `response`, and returns the request's head.
    pub fn answer_one(&self, response: Vec<u8>) -> (SocketAddr, JoinHandle<String>) {
        let config = self.config();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
        let address = listener.local_addr().expect("address");
        let serving = thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("a client");
            let mut server = ServerConnection::new(Arc::new(config)).expect("server");
            let mut stream = rustls::Stream::new(&mut server, &mut socket);
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n")
                && std::io::Read::read(&mut stream, &mut byte).is_ok_and(|read| read == 1)
            {
                head.extend(byte);
            }
            // The client may stop reading an answer that is too large.
            let _sent = std::io::Write::write_all(&mut stream, &response);
            let _sent = std::io::Write::flush(&mut stream);
            server.send_close_notify();
            let _closing = server.complete_io(&mut socket);
            String::from_utf8_lossy(&head).into_owned()
        });
        (address, serving)
    }

    /// Serves one connection. After the handshake it sends `bytes` bytes, and reports how the
    /// handshake ended. The connection stays open until the client closes it.
    pub fn serve_one(&self, bytes: usize) -> (SocketAddr, JoinHandle<Result<(), rustls::Error>>) {
        let config = self.config();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
        let address = listener.local_addr().expect("address");
        let serving = thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("a client");
            let mut server = ServerConnection::new(Arc::new(config)).expect("server");
            while server.is_handshaking() {
                if let Err(error) = server.complete_io(&mut socket) {
                    let cause = error.get_ref().and_then(|cause| cause.downcast_ref());
                    return Err(cause.cloned().unwrap_or_else(|| {
                        rustls::Error::General(format!("connection ended: {error}"))
                    }));
                }
            }
            let mut stream = rustls::Stream::new(&mut server, &mut socket);
            // The client may stop reading, or leave, before everything is sent.
            let _sent = std::io::Write::write_all(&mut stream, &vec![7; bytes]);
            let _until_closed = std::io::copy(&mut stream, &mut std::io::sink());
            Ok(())
        });
        (address, serving)
    }
}
