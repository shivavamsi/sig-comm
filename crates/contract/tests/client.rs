use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::BorrowedFd;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::thread;

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Confirmation, Request};
use sig_comm_core::health::DiskEncryption;
use sig_comm_core::host::{Account, Caller, HostSystem, ProtectionFault};

/// Reports one chosen caller for every connection.
struct PeerIs(Caller);

impl HostSystem for PeerIs {
    fn disk_encryption(&self) -> DiskEncryption {
        DiskEncryption::Unknown
    }

    fn caller(&self, _connection: BorrowedFd<'_>) -> Caller {
        self.0
    }

    fn account(&self, _user_id: u32) -> Account {
        Account::Unknown
    }

    fn open_protected_file(&self, _path: &Path) -> Result<File, ProtectionFault> {
        Err(ProtectionFault::Unavailable)
    }

    fn has_usable_network(&self) -> bool {
        true
    }
}

/// Names the caller only once the daemon has hung up, as it does on anyone it refuses.
struct PeerHangsUpFirst {
    user: u32,
    hung_up: Mutex<mpsc::Receiver<()>>,
}

impl HostSystem for PeerHangsUpFirst {
    fn disk_encryption(&self) -> DiskEncryption {
        DiskEncryption::Unknown
    }

    fn caller(&self, _connection: BorrowedFd<'_>) -> Caller {
        let hung_up = self.hung_up.lock().expect("not poisoned");
        hung_up.recv().expect("the daemon hangs up");
        Caller::User(self.user)
    }

    fn account(&self, _user_id: u32) -> Account {
        Account::Unknown
    }

    fn open_protected_file(&self, _path: &Path) -> Result<File, ProtectionFault> {
        Err(ProtectionFault::Unavailable)
    }

    fn has_usable_network(&self) -> bool {
        true
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("sc-c{}-{name}", std::process::id()));
        fs::create_dir(&path).expect("a folder");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ignored = fs::remove_dir_all(&self.0);
    }
}

fn owner_of(path: &Path) -> u32 {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(path).expect("metadata").uid()
}

/// A listener that records what one client sends, and answers it.
fn daemon_that_records(socket: &Path, answer: &'static [u8]) -> thread::JoinHandle<Vec<u8>> {
    let listener = UnixListener::bind(socket).expect("bound");
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accepted");
        let mut received = vec![0; 1_024];
        let length = stream.read(&mut received).expect("read");
        received.truncate(length);
        let _closed_early = stream.write_all(answer);
        received
    })
}

const STATUS: Request = Request::Status {};

#[test]
fn sends_to_the_service_account_and_reads_its_answer() {
    let folder = Folder::new("ok");
    let socket = folder.0.join("s");
    let daemon = daemon_that_records(&socket, b"{\"answer\":\"ok\",\"result\":null}\n");
    let user = owner_of(&socket);

    let mut client =
        ControlClient::connect(&socket, user, &PeerIs(Caller::User(user))).expect("verified");
    assert_eq!(
        client.request(&STATUS),
        Ok(Answer::Ok {
            result: serde_json::Value::Null
        })
    );
    assert_eq!(
        daemon.join().expect("served"),
        b"{\"command\":\"status\"}\n"
    );
}

#[test]
fn sends_nothing_to_anyone_but_the_service_account() {
    let user = owner_of(&std::env::current_exe().expect("the test program"));
    for (name, expected_owner, peer) in [
        ("owner", user + 1, Caller::User(user + 1)),
        ("peer", user, Caller::User(user + 1)),
        ("unknown", user, Caller::Unknown),
    ] {
        let folder = Folder::new(name);
        let socket = folder.0.join("s");
        let daemon = daemon_that_records(&socket, b"");

        let outcome = ControlClient::connect(&socket, expected_owner, &PeerIs(peer));
        assert_eq!(outcome.err(), Some(ClientError::NotTheDaemon), "{name}");

        // Ends a listener that was never connected to. One that was has already finished.
        drop(std::os::unix::net::UnixStream::connect(&socket));
        assert_eq!(daemon.join().expect("served"), b"", "{name}");
    }
}

#[test]
fn tells_a_missing_daemon_from_a_socket_that_is_not_one() {
    let folder = Folder::new("missing");
    let user = owner_of(&folder.0);
    let peer = PeerIs(Caller::User(user));
    let absent = ControlClient::connect(&folder.0.join("none"), user, &peer);
    assert_eq!(absent.err(), Some(ClientError::Unreachable));
    fs::write(folder.0.join("plain"), "").expect("written");
    let plain = ControlClient::connect(&folder.0.join("plain"), user, &peer);
    assert_eq!(plain.err(), Some(ClientError::NotTheDaemon));
}

#[test]
fn refuses_an_answer_that_is_not_one() {
    for (name, answer) in [
        ("junk", &b"hello\n"[..]),
        ("closed", b""),
        ("cut", b"{\"answer\""),
    ] {
        let folder = Folder::new(name);
        let socket = folder.0.join("s");
        let daemon = daemon_that_records(&socket, answer);
        let user = owner_of(&socket);
        let mut client =
            ControlClient::connect(&socket, user, &PeerIs(Caller::User(user))).expect("verified");
        assert_eq!(
            client.request(&STATUS),
            Err(ClientError::BadAnswer),
            "{name}"
        );
        daemon.join().expect("served");
    }
}

#[test]
fn reports_no_answer_from_a_daemon_that_hangs_up_at_once() {
    let folder = Folder::new("hang-up");
    let socket = folder.0.join("s");
    let listener = UnixListener::bind(&socket).expect("bound");
    let (announce, hung_up) = mpsc::channel();
    let daemon = thread::spawn(move || {
        drop(listener.accept().expect("accepted"));
        announce.send(()).expect("the client waits");
    });
    let user = owner_of(&socket);
    let host = PeerHangsUpFirst {
        user,
        hung_up: Mutex::new(hung_up),
    };

    let outcome =
        ControlClient::connect(&socket, user, &host).and_then(|mut client| client.request(&STATUS));

    assert_eq!(outcome, Err(ClientError::BadAnswer));
    daemon.join().expect("served");
}

/// Linking sends further answers without being asked.
#[test]
fn reads_the_answers_that_follow_without_sending_anything() {
    let folder = Folder::new("more");
    let socket = folder.0.join("s");
    let daemon = daemon_that_records(
        &socket,
        b"{\"answer\":\"show\",\"details\":1}\n{\"answer\":\"show\",\"details\":2}\n",
    );
    let user = owner_of(&socket);
    let mut client =
        ControlClient::connect(&socket, user, &PeerIs(Caller::User(user))).expect("verified");

    let shown = |number: u8| {
        Ok(Answer::Show {
            details: serde_json::Value::from(number),
        })
    };
    assert_eq!(client.request(&STATUS), shown(1));
    assert_eq!(client.next_answer(), shown(2));
    assert_eq!(client.next_answer(), Err(ClientError::BadAnswer));
    assert_eq!(
        daemon.join().expect("served"),
        b"{\"command\":\"status\"}\n"
    );
}

#[test]
fn waits_for_an_answer_no_longer_than_it_was_told_to() {
    let folder = Folder::new("limit");
    let socket = folder.0.join("s");
    let listener = UnixListener::bind(&socket).expect("bound");
    let (finish, finished) = mpsc::channel::<()>();
    let daemon = thread::spawn(move || {
        let connection = listener.accept().expect("accepted");
        finished.recv().expect("told to finish");
        drop(connection);
    });
    let user = owner_of(&socket);
    let mut client =
        ControlClient::connect(&socket, user, &PeerIs(Caller::User(user))).expect("verified");
    client
        .set_answer_time_limit(std::time::Duration::from_millis(50))
        .expect("set");

    let waited = std::time::Instant::now();
    assert_eq!(client.next_answer(), Err(ClientError::BadAnswer));
    assert!(waited.elapsed() < std::time::Duration::from_secs(10));
    finish.send(()).expect("the daemon waits");
    daemon.join().expect("served");
}

/// The daemon may give up while the administrator is still typing.
#[test]
fn reads_what_the_daemon_said_before_it_hung_up() {
    let folder = Folder::new("late");
    let socket = folder.0.join("s");
    let listener = UnixListener::bind(&socket).expect("bound");
    let (announce, hung_up) = mpsc::channel();
    let daemon = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accepted");
        let _request = stream.read(&mut [0; 1_024]).expect("read");
        let question = b"{\"answer\":\"confirm\",\"token\":\"t\",\"details\":1}\n";
        let refusal = b"{\"answer\":\"refused\",\"reason\":\"late\",\"next_step\":\"again\"}\n";
        stream
            .write_all(&[question.as_slice(), refusal].concat())
            .expect("sent");
        drop(stream);
        announce.send(()).expect("the client waits");
    });
    let user = owner_of(&socket);
    let mut client =
        ControlClient::connect(&socket, user, &PeerIs(Caller::User(user))).expect("verified");
    assert!(matches!(
        client.request(&STATUS),
        Ok(Answer::Confirm { .. })
    ));
    hung_up.recv().expect("the daemon hangs up");

    let typed = Confirmation {
        token: "t".to_owned(),
        accepted: true,
    };
    assert_eq!(
        client.confirm(&typed),
        Ok(Answer::Refused {
            reason: "late".to_owned(),
            next_step: "again".to_owned(),
        })
    );
    daemon.join().expect("served");
}
