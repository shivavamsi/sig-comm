//! What the group service says about a group, read by the adapter's own code: the credential, the
//! proof of membership and the decryption are real, and only the server is simulated.

mod tls_server;

use std::time::{Duration, SystemTime};

use libsignal_net::chat::ResponseProto;
use libsignal_net::chat::fake::FakeChatOptions;
use sig_comm_core::account::{Credentials, DeviceId};
use sig_comm_core::group::{GroupKey, Member};
use sig_comm_core::limits::MAXIMUM_GROUP_ANSWER_BYTES;
use sig_comm_core::link::AccountId;
use sig_comm_core::signal_service::{
    GroupFailure, GroupState, SignalConnection, SignalRequests, SignalService,
};
use sig_comm_signal::connection::SignalNetwork;
use sig_comm_signal::groups::{group_id, request_group_at};
use sig_comm_signal::simulation::{SimulatedRequests, SimulatedSignal};
use tls_server::TestCertificate;

const OURS: AccountId = AccountId::from_bytes([0x0a; 16]);
const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const BLAKE: AccountId = AccountId::from_bytes([0x2b; 16]);
const TEAM: GroupKey = GroupKey::from_bytes([0x77; 32]);
const OTHER: GroupKey = GroupKey::from_bytes([0x88; 32]);
const SERVICE: &str = "storage.signal.org";

async fn connected() -> (SimulatedSignal, SimulatedRequests, impl SignalConnection) {
    let signal = SimulatedSignal::new(SystemTime::now);
    let credentials = Credentials {
        account: OURS,
        device: DeviceId::new(2).expect("a device"),
        password: "password".to_owned(),
    };
    let link = signal.connect(&credentials).await.expect("connected");
    let requests = link.requests();
    (signal, requests, link)
}

fn accounts(state: &GroupState) -> Vec<AccountId> {
    state
        .membership
        .members
        .iter()
        .map(|member| member.account)
        .collect()
}

#[tokio::test]
async fn reads_the_members_title_timer_and_revision() {
    let (signal, requests, _link) = connected().await;
    let id = signal.create_group(TEAM, "Team 🦀", &[ALEX, OURS]);
    assert_eq!(id, group_id(TEAM));

    let state = requests.group(OURS, TEAM).await.expect("read");

    let member = |account, is_administrator| Member {
        account,
        is_administrator,
        joined_at: 0,
    };
    assert_eq!(state.title, "Team 🦀");
    assert_eq!(state.membership.version, 0);
    assert_eq!(state.membership.timer_seconds, 0);
    assert_eq!(
        state.membership.members,
        [member(ALEX, true), member(OURS, false)]
    );
    assert!(!state.has_ended);
}

#[tokio::test]
async fn each_change_shows_in_the_next_answer() {
    let (signal, requests, _link) = connected().await;
    let id = signal.create_group(TEAM, "Team", &[OURS, ALEX]);

    signal.add_to_group(id, BLAKE);
    let joined = requests.group(OURS, TEAM).await.expect("read");
    assert_eq!(joined.membership.version, 1);
    assert_eq!(accounts(&joined), [OURS, ALEX, BLAKE]);
    assert_eq!(
        joined.membership.member(BLAKE).map(|m| m.joined_at),
        Some(1)
    );

    signal.remove_from_group(id, BLAKE);
    signal.set_group_timer(id, 3_600);
    signal.end_group(id);
    let after = requests.group(OURS, TEAM).await.expect("read");
    assert_eq!(after.membership.version, 4);
    assert_eq!(accounts(&after), [OURS, ALEX]);
    assert_eq!(after.membership.timer_seconds, 3_600);
    assert!(after.has_ended);
}

/// Signal shows a group to people who were invited, so membership is read from the members.
#[tokio::test]
async fn an_invited_account_is_not_among_the_members() {
    let (signal, requests, _link) = connected().await;
    let id = signal.create_group(TEAM, "Team", &[ALEX]);
    signal.invite_to_group(id, OURS);

    let state = requests.group(OURS, TEAM).await.expect("shown");

    assert_eq!(accounts(&state), [ALEX]);
}

#[tokio::test]
async fn an_account_outside_a_group_and_an_unknown_group_are_refused() {
    let (signal, requests, _link) = connected().await;
    let id = signal.create_group(TEAM, "Team", &[OURS, ALEX]);
    signal.remove_from_group(id, OURS);

    assert_eq!(
        requests.group(OURS, TEAM).await,
        Err(GroupFailure::NotAMember)
    );
    assert_eq!(
        requests.group(OURS, OTHER).await,
        Err(GroupFailure::NoSuchGroup)
    );
}

#[tokio::test]
async fn a_credential_for_another_account_is_not_used() {
    let (signal, requests, _link) = connected().await;
    let _id = signal.create_group(TEAM, "Team", &[OURS, ALEX]);

    assert_eq!(
        requests.group(ALEX, TEAM).await,
        Err(GroupFailure::BadAnswer)
    );
}

#[tokio::test]
async fn an_ended_connection_answers_nothing() {
    let (signal, requests, _link) = connected().await;
    let _id = signal.create_group(TEAM, "Team", &[OURS]);
    signal.drop_connection();

    assert_eq!(
        requests.group(OURS, TEAM).await,
        Err(GroupFailure::Unreachable)
    );
}

/// The one request the real adapter makes over the account's connection.
#[tokio::test]
async fn asks_the_account_connection_for_the_days_credentials() {
    let (link, remote) = SignalNetwork::new().connect_to_fake(FakeChatOptions::default());
    let requests = link.requests();
    let asking = requests.group(OURS, TEAM);
    let answering = async {
        let request = remote
            .receive_request()
            .await
            .expect("received")
            .expect("a request");
        let path = request.path.expect("a path");
        let response = ResponseProto {
            id: request.id,
            status: Some(429),
            message: None,
            headers: vec!["retry-after:30".to_owned()],
            body: None,
        };
        remote.send_response(response).expect("sent");
        path
    };

    let (outcome, path) = tokio::join!(asking, answering);

    assert_eq!(
        outcome,
        Err(GroupFailure::DelayRequested(Duration::from_secs(30)))
    );
    let today = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after 1970")
        .as_secs()
        / 86_400
        * 86_400;
    assert_eq!(
        path,
        format!(
            "/v1/certificate/auth/group?redemptionStartSeconds={today}&redemptionEndSeconds={}",
            today + 6 * 86_400
        )
    );
}

fn http(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body);
    response
}

#[tokio::test]
async fn asks_the_group_service_for_the_group_with_the_proof_of_membership() {
    let certificate = TestCertificate::generate_for(SERVICE);
    let (address, serving) = certificate.answer_one(http("200 OK", "", b"the group"));
    let root = certificate.certificate.to_vec();

    let reply = request_group_at(address, Some(root), "Basic cHJvb2Y=").await;

    assert_eq!(reply, Ok((200, None, b"the group".to_vec())));
    let head = serving.join().expect("served").to_lowercase();
    assert!(head.starts_with("get /v2/groups http/1.1\r\n"), "{head}");
    for line in [
        "host: storage.signal.org",
        "authorization: basic chjvb2y=",
        "accept: application/x-protobuf",
        "user-agent: sig-comm/",
    ] {
        assert!(head.contains(line), "{line}: {head}");
    }
}

#[tokio::test]
async fn an_answer_larger_than_any_group_is_not_read() {
    let certificate = TestCertificate::generate_for(SERVICE);
    let body = vec![0; MAXIMUM_GROUP_ANSWER_BYTES + 1];
    let (address, serving) = certificate.answer_one(http("200 OK", "", &body));
    let root = certificate.certificate.to_vec();

    let reply = request_group_at(address, Some(root), "Basic cHJvb2Y=").await;

    assert_eq!(reply, Err(GroupFailure::Unreachable));
    serving.join().expect("served");
}

#[tokio::test]
async fn a_group_service_that_signal_has_not_signed_is_refused() {
    let certificate = TestCertificate::generate_for(SERVICE);
    let (address, serving) = certificate.serve_one(0);

    let reply = request_group_at(address, None, "Basic cHJvb2Y=").await;

    assert_eq!(reply, Err(GroupFailure::Unreachable));
    let handshake = serving.join().expect("served");
    assert!(
        matches!(handshake, Err(rustls::Error::AlertReceived(_))),
        "{handshake:?}"
    );
}
