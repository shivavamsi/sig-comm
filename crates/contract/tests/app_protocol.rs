#![allow(clippy::panic, reason = "a test fails by panicking")]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sig_comm_contract::notification::{
    BlockedReason, ChatKind, Connection, DeliveryNotice, Health, Notification, Outcome,
    notification_line,
};
use sig_comm_contract::rejection::Rejection;
use sig_comm_contract::request::{Request, read_request, request_line};
use sig_comm_contract::response::{
    Accepted, Empty, HealthResult, HelloResult, ServerLine, error_line, read_server_line,
    result_line,
};
use sig_comm_contract::session::Session;
use sig_comm_core::admission::DiscardReason;
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::client_request::TextFormat;

fn examples(kind: &str) -> Vec<(PathBuf, Vec<String>)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(kind);
    let mut files: Vec<PathBuf> = fs::read_dir(folder)
        .expect("the examples are there")
        .map(|entry| entry.expect("an example can be listed").path())
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no {kind} examples");
    files
        .into_iter()
        .map(|file| {
            let text = fs::read_to_string(&file).expect("an example is UTF-8 text");
            assert!(
                text.ends_with('\n'),
                "{}: every line ends with LF",
                file.display()
            );
            let lines = text.lines().map(str::to_owned).collect();
            (file, lines)
        })
        .collect()
}

fn with_newline(line: &str) -> Vec<u8> {
    [line.as_bytes(), b"\n"].concat()
}

/// Writes a result again from its typed form, which its request's method names.
fn written_again(method: &str, line: &str) -> Vec<u8> {
    let Ok(ServerLine::Result { id, result }) = read_server_line(line.as_bytes()) else {
        panic!("not a result: {line}");
    };
    match method {
        "hello" => result_line(
            &id,
            &serde_json::from_value::<HelloResult>(result).expect(line),
        ),
        "send" => result_line(
            &id,
            &serde_json::from_value::<Accepted>(result).expect(line),
        ),
        "ack" => result_line(&id, &serde_json::from_value::<Empty>(result).expect(line)),
        "health" => result_line(
            &id,
            &serde_json::from_value::<HealthResult>(result).expect(line),
        ),
        other => panic!("no result form for {other}"),
    }
}

#[test]
fn every_valid_example_is_read_and_written_back_unchanged() {
    for (file, lines) in examples("valid") {
        let mut method = String::new();
        for line in &lines {
            let shape: Value = serde_json::from_str(line).expect("valid JSON");
            let again = if shape.get("result").is_some() {
                written_again(&method, line)
            } else if shape.get("error").is_some() {
                let Ok(ServerLine::Error { id, rejection }) = read_server_line(line.as_bytes())
                else {
                    panic!("{}: not an error: {line}", file.display());
                };
                error_line(id.as_ref(), rejection)
            } else if shape.get("id").is_some() {
                let incoming = read_request(line.as_bytes())
                    .unwrap_or_else(|refusal| panic!("{}: {refusal:?}", file.display()));
                method = shape["method"].as_str().expect("a method").to_owned();
                request_line(&incoming)
            } else {
                let Ok(ServerLine::Notification(notification)) = read_server_line(line.as_bytes())
                else {
                    panic!("{}: not a notification: {line}", file.display());
                };
                notification_line(&notification)
            };
            assert_eq!(
                String::from_utf8_lossy(&again),
                String::from_utf8_lossy(&with_newline(line)),
                "{}",
                file.display()
            );
        }
    }
}

/// An invalid example is the refused line and the error for it, after an introduction when the
/// refusal is of an open connection.
#[test]
fn every_invalid_example_is_refused_with_the_listed_error() {
    for (file, lines) in examples("invalid") {
        let name = file.display();
        let mut session = Session::default();
        let (setup, exchange) = lines.split_at(lines.len() - 2);
        if let [hello, _welcome] = setup {
            session
                .accept(hello.as_bytes())
                .unwrap_or_else(|refusal| panic!("{name}: {refusal:?}"));
            session.opened(None);
        } else {
            assert!(setup.is_empty(), "{name}: an introduction is two lines");
        }
        let [offending, expected] = exchange else {
            panic!("{name}: a refused line and its error");
        };
        let was_open = session.is_open();
        let refusal = session
            .accept(offending.as_bytes())
            .expect_err("the line is refused");
        assert_eq!(
            String::from_utf8_lossy(&error_line(refusal.id.as_ref(), refusal.rejection)),
            String::from_utf8_lossy(&with_newline(expected)),
            "{name}"
        );
        assert_eq!(
            session.is_closed(),
            !was_open || refusal.rejection.closes(),
            "{name}"
        );
    }
}

fn request(line: &str) -> Request {
    read_request(line.as_bytes())
        .unwrap_or_else(|refusal| panic!("{line}: {refusal:?}"))
        .request
}

#[test]
fn reads_every_field_of_each_request() {
    let Request::Hello(hello) = request(
        r#"{"jsonrpc":"2.0","id":1,"method":"hello","params":{"app":"agent","version":1,"chat":"alex"}}"#,
    ) else {
        panic!("not a hello");
    };
    assert_eq!(hello.app.as_str(), "agent");
    assert_eq!(hello.version, 1);
    assert_eq!(hello.chat.expect("a chat").as_str(), "alex");

    let Request::Send(send) = request(
        r#"{"jsonrpc":"2.0","id":2,"method":"send","params":{"scope_id":"s1","client_id":"c1","chat":"alex","text":"hi","format":"markdown","quote_id":"e-1","ttl_ms":60000}}"#,
    ) else {
        panic!("not a send");
    };
    assert_eq!(send.scope_id.as_str(), "s1");
    assert_eq!(send.client_id.as_str(), "c1");
    assert_eq!(send.chat.as_str(), "alex");
    assert_eq!(send.text, "hi");
    assert_eq!(send.format, Some(TextFormat::Markdown));
    assert_eq!(send.quote_id.as_deref(), Some("e-1"));
    assert_eq!(send.ttl_ms, Some(60_000));

    let Request::Send(plain) = request(
        r#"{"jsonrpc":"2.0","id":3,"method":"send","params":{"scope_id":"s1","client_id":"c2","chat":"alex","text":""}}"#,
    ) else {
        panic!("not a send");
    };
    // An empty text is for the daemon to refuse as text_empty, not a malformed request.
    assert_eq!(
        (
            plain.text.as_str(),
            plain.format,
            plain.quote_id,
            plain.ttl_ms
        ),
        ("", None, None, None)
    );

    let Request::Ack(ack) =
        request(r#"{"jsonrpc":"2.0","id":4,"method":"ack","params":{"event_id":"e-7"}}"#)
    else {
        panic!("not an ack");
    };
    assert_eq!(ack.event_id, "e-7");
    assert_eq!(
        request(r#"{"jsonrpc":"2.0","id":5,"method":"health","params":{}}"#),
        Request::Health
    );
}

#[test]
fn refuses_a_missing_or_malformed_scope() {
    let send = |scope: &str| {
        format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"send","params":{{{scope}"client_id":"c","chat":"alex","text":"hi"}}}}"#
        )
    };
    for scope in [
        String::new(),
        r#""scope_id":"","#.to_owned(),
        r#""scope_id":"two words","#.to_owned(),
        r#""scope_id":"é","#.to_owned(),
        r#""scope_id":null,"#.to_owned(),
        r#""scope_id":7,"#.to_owned(),
        format!(r#""scope_id":"{}","#, "x".repeat(65)),
    ] {
        let refusal = read_request(send(&scope).as_bytes()).expect_err("refused");
        assert_eq!(refusal.rejection, Rejection::InvalidParams, "{scope}");
    }
    let longest = format!(r#""scope_id":"{}","#, "x".repeat(64));
    assert!(read_request(send(&longest).as_bytes()).is_ok());
}

#[test]
fn errors_have_the_published_codes_reasons_and_close_rules() {
    let table = [
        (Rejection::InvalidJson, -32_700, "invalid_json", true),
        (Rejection::InvalidRequest, -32_600, "invalid_request", false),
        (Rejection::UnknownMethod, -32_601, "unknown_method", false),
        (Rejection::InvalidParams, -32_602, "invalid_params", false),
        (Rejection::Internal, -32_603, "internal", false),
        (Rejection::DeniedChat, -32_000, "denied_chat", false),
        (Rejection::InvalidQuote, -32_000, "invalid_quote", false),
        (Rejection::UnknownEvent, -32_000, "unknown_event", false),
        (Rejection::Conflict, -32_000, "conflict", false),
        (Rejection::StaleScope, -32_000, "stale_scope", false),
        (Rejection::Unavailable, -32_000, "unavailable", false),
        (Rejection::Capacity, -32_000, "capacity", false),
        (Rejection::TextEmpty, -32_000, "text_empty", false),
        (Rejection::TextTooLong, -32_000, "text_too_long", false),
        (Rejection::TimerActive, -32_000, "timer_active", false),
        (Rejection::TimerUnknown, -32_000, "timer_unknown", false),
        (Rejection::WrongApp, -32_001, "wrong_app", true),
        (
            Rejection::AlreadyConnected,
            -32_001,
            "already_connected",
            true,
        ),
        (
            Rejection::UnsupportedVersion,
            -32_001,
            "unsupported_version",
            true,
        ),
        (Rejection::LineTooLong, -32_001, "line_too_long", true),
    ];
    assert_eq!(Rejection::ALL.len(), table.len());
    for (rejection, code, reason, closes) in table {
        assert_eq!(rejection.code(), code, "{reason}");
        assert_eq!(rejection.reason(), reason);
        assert_eq!(rejection.closes(), closes, "{reason}");
        assert!(Rejection::ALL.contains(&rejection), "{reason}");
        let line = error_line(None, rejection);
        assert_eq!(
            read_server_line(line.strip_suffix(b"\n").expect("a line")),
            Ok(ServerLine::Error {
                id: None,
                rejection
            })
        );
    }
}

fn full_health() -> Health {
    let blocked = [
        BlockedReason::Suspended,
        BlockedReason::TimerActive,
        BlockedReason::TimerUnknown,
        BlockedReason::MembershipUnconfirmed,
        BlockedReason::AudienceChanged,
        BlockedReason::LeftGroup,
    ];
    Health {
        ready: false,
        connection: Connection::Waiting,
        daemon_version: "0.1.0".to_owned(),
        libsignal_version: "0.108.8".to_owned(),
        waiting_events: 500,
        waiting_bytes: u64::MAX,
        unfinished_parts: 500,
        oldest_age_ms: None,
        blocked_chats: blocked
            .into_iter()
            .enumerate()
            .map(|(place, reason)| (format!("chat-{place}"), reason))
            .collect(),
        discarded: DiscardReason::ALL
            .into_iter()
            .map(|reason| (reason.name().to_owned(), 1))
            .collect::<BTreeMap<_, _>>(),
        recovery_failures: 3,
        warnings: vec!["clock_uncertain".to_owned()],
    }
}

fn depth(value: &Value) -> usize {
    match value {
        Value::Array(items) => 1 + items.iter().map(depth).max().unwrap_or(0),
        Value::Object(fields) => 1 + fields.values().map(depth).max().unwrap_or(0),
        _ => 0,
    }
}

#[test]
fn a_health_answer_has_every_field_within_four_levels() {
    let line = result_line(
        &sig_comm_contract::request::RequestId::Number(4),
        &HealthResult {
            health: full_health(),
        },
    );
    let value: Value = serde_json::from_slice(&line).expect("JSON");
    assert_eq!(depth(&value), 4);
    let health = value["result"]["health"].as_object().expect("an object");
    let mut fields: Vec<&str> = health.keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            "blocked_chats",
            "connection",
            "daemon_version",
            "discarded",
            "libsignal_version",
            "oldest_age_ms",
            "ready",
            "recovery_failures",
            "unfinished_parts",
            "waiting_bytes",
            "waiting_events",
            "warnings",
        ]
    );
    assert!(health["ready"].is_boolean() && health["oldest_age_ms"].is_null());
    assert_eq!(health["connection"], "waiting");
    let mut reasons: Vec<&str> = health["blocked_chats"]
        .as_object()
        .expect("an object")
        .values()
        .filter_map(Value::as_str)
        .collect();
    reasons.sort_unstable();
    assert_eq!(
        reasons,
        [
            "audience_changed",
            "left_group",
            "membership_unconfirmed",
            "suspended",
            "timer_active",
            "timer_unknown",
        ]
    );
    let names: Vec<&str> = DiscardReason::ALL
        .iter()
        .map(|reason| reason.name())
        .collect();
    assert_eq!(
        names,
        [
            "rate_limited",
            "text_too_large",
            "long_text",
            "disappearing",
            "unsupported",
            "unreadable",
            "withdrawn",
            "internal_fault",
            "unassigned",
            "no_listener",
            "group_not_approved",
            "not_a_member",
            "membership_unconfirmed",
            "not_a_contact",
        ]
    );
    for connection in [
        (Connection::Connected, "\"connected\""),
        (Connection::Connecting, "\"connecting\""),
        (Connection::Waiting, "\"waiting\""),
        (Connection::Blocked, "\"blocked\""),
    ] {
        assert_eq!(
            serde_json::to_string(&connection.0).expect("JSON"),
            connection.1
        );
    }
}

#[test]
fn notifications_keep_explicit_nulls_and_counts() {
    let delivery = Notification::Delivery(DeliveryNotice {
        event_id: "e-1".to_owned(),
        send_id: "s-1".to_owned(),
        client_id: "c".to_owned(),
        outcome: Outcome::Unknown,
        reason: None,
        confirmed_parts: 0,
        total_parts: 2,
        accepted_members: None,
        total_members: None,
    });
    assert_eq!(
        String::from_utf8_lossy(&notification_line(&delivery)),
        "{\"jsonrpc\":\"2.0\",\"method\":\"delivery\",\"params\":{\"event_id\":\"e-1\",\"send_id\":\"s-1\",\
         \"client_id\":\"c\",\"outcome\":\"unknown\",\"reason\":null,\"confirmed_parts\":0,\
         \"total_parts\":2,\"accepted_members\":null,\"total_members\":null}}\n"
    );
    assert_eq!(
        notification_line(&Notification::ReplayEnd {}),
        b"{\"jsonrpc\":\"2.0\",\"method\":\"replay_end\",\"params\":{}}\n"
    );
    assert_eq!(
        serde_json::to_string(&ChatKind::Group).expect("JSON"),
        "\"group\""
    );
}

#[test]
fn hello_comes_first_and_only_once() {
    let hello =
        br#"{"jsonrpc":"2.0","id":1,"method":"hello","params":{"app":"agent","version":1}}"#;
    let health = br#"{"jsonrpc":"2.0","id":2,"method":"health","params":{}}"#;

    let mut early = Session::default();
    assert_eq!(
        early.accept(health).map_err(|refusal| refusal.rejection),
        Err(Rejection::InvalidRequest)
    );
    assert!(early.is_closed());
    assert!(
        early.accept(hello).is_err(),
        "nothing is heard after closing"
    );

    let mut session = Session::default();
    assert!(session.accept(hello).is_ok());
    assert!(!session.is_open(), "open only once the caller was checked");
    session.opened(None);
    assert!(session.accept(health).is_ok());
    assert_eq!(
        session.accept(hello).map_err(|refusal| refusal.rejection),
        Err(Rejection::InvalidRequest)
    );
    assert!(
        session.is_open(),
        "a second hello is refused and nothing more"
    );

    for refused in [
        Rejection::WrongApp,
        Rejection::AlreadyConnected,
        Rejection::DeniedChat,
    ] {
        let mut session = Session::default();
        assert!(session.accept(hello).is_ok());
        assert!(session.refused(refused), "a refused introduction closes");
        assert!(session.is_closed());
    }
}

#[test]
fn a_chosen_chat_is_the_only_one_the_session_may_use() {
    let alex = ChatId::from_bytes([1; 16]);
    let other = ChatId::from_bytes([2; 16]);
    let hello = br#"{"jsonrpc":"2.0","id":1,"method":"hello","params":{"app":"agent","version":1,"chat":"alex"}}"#;

    let mut restricted = Session::default();
    assert!(restricted.accept(hello).is_ok());
    assert!(!restricted.may_use(alex), "nothing before it is open");
    restricted.opened(Some(alex));
    assert!(restricted.may_use(alex));
    // The alias naming another account later does not carry over.
    assert!(!restricted.may_use(other));
    assert!(
        !restricted.refused(Rejection::DeniedChat),
        "the session stays open"
    );

    let mut free = Session::default();
    assert!(free.accept(hello).is_ok());
    free.opened(None);
    assert!(free.may_use(alex) && free.may_use(other));
}
