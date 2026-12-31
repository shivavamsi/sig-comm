#![allow(clippy::panic, reason = "a test fails by panicking")]

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use sig_comm_contract::lines::{LineBuffer, LineTooLong};
use sig_comm_contract::notification::{ChatKind, MessageNotice, Notification, notification_line};
use sig_comm_contract::rejection::Rejection;
use sig_comm_contract::request::{LARGEST_ID, Request, read_request};
use sig_comm_contract::response::{ServerLine, error_line, read_server_line};
use sig_comm_contract::session::Session;
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::limits::APP_LINE_BYTES;

const HELLO: &[u8] =
    br#"{"jsonrpc":"2.0","id":1,"method":"hello","params":{"app":"agent","version":1}}"#;

fn refusal_of(line: &[u8]) -> Option<Rejection> {
    read_request(line).err().map(|refusal| refusal.rejection)
}

fn send(id: &str, client_id: &str, text: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"send","params":{{"scope_id":"s","client_id":"{client_id}","chat":"alex","text":"{text}"}}}}"#
    )
}

#[test]
fn text_comes_back_byte_for_byte_with_its_sender() {
    let text =
        "> sam wrote:\n> e\u{301}ven this\n\nstill alex \u{1F469}\u{200D}\u{1F4BB}\u{202E}\t\"\\";
    let notice = Notification::Message(MessageNotice {
        event_id: "e-1".to_owned(),
        chat_kind: ChatKind::Direct,
        chat_id: "a".to_owned(),
        chat: "alex".to_owned(),
        sender_id: "a".to_owned(),
        sender_alias: Some("alex".to_owned()),
        text: text.to_owned(),
        sent_at_ms: None,
        received_at_ms: 7,
        delayed: true,
        is_own: false,
    });
    let line = notification_line(&notice);
    assert_eq!(line.split(|&byte| byte == b'\n').count(), 2, "one line");
    let read = read_server_line(line.strip_suffix(b"\n").expect("one line"));
    let Ok(ServerLine::Notification(Notification::Message(message))) = read else {
        panic!("not a message: {read:?}");
    };
    assert_eq!(message.text.as_bytes(), text.as_bytes());
    assert_eq!(message.sender_alias.as_deref(), Some("alex"));
}

#[test]
fn an_app_cannot_say_who_it_sends_as() {
    for field in ["sender", "sender_id", "sender_alias", "app"] {
        let line = send("2", "c", "hi").replace(
            r#""chat":"alex""#,
            &format!(r#""chat":"alex","{field}":"sam""#),
        );
        assert_eq!(
            refusal_of(line.as_bytes()),
            Some(Rejection::InvalidParams),
            "{field}"
        );
    }
}

#[test]
fn a_value_of_the_wrong_kind_is_a_fault_of_the_field_alone() {
    for field in [
        "scope_id",
        "client_id",
        "chat",
        "text",
        "format",
        "quote_id",
        "ttl_ms",
    ] {
        for value in ["null", "true", "-7", "1.5", "[]", "{}"] {
            let line = format!(
                r#"{{"jsonrpc":"2.0","id":2,"method":"send","params":{{"{field}":{value}}}}}"#
            );
            assert_eq!(
                refusal_of(line.as_bytes()),
                Some(Rejection::InvalidParams),
                "{field} {value}"
            );
        }
    }
}

/// Feeds `stream` in pieces and takes each line out as soon as it is there.
fn lines_of(stream: &[u8], piece: usize) -> Result<Vec<Vec<u8>>, LineTooLong> {
    let mut buffer = LineBuffer::with_limit(APP_LINE_BYTES);
    let mut lines = Vec::new();
    for chunk in stream.chunks(piece) {
        buffer.push(chunk);
        while let Some(line) = buffer.take_line()? {
            lines.push(line);
        }
    }
    Ok(lines)
}

#[test]
fn takes_lines_up_to_one_megabyte_however_they_arrive() {
    let longest = vec![b'x'; APP_LINE_BYTES];
    let stream = [&longest[..], b"\nshort\n", &longest[..], b"\n"].concat();
    for piece in [1_000_003, 4_096, stream.len()] {
        let lines = lines_of(&stream, piece).expect("within the limit");
        assert_eq!(lines.len(), 3, "pieces of {piece}");
        assert_eq!(lines[1], b"short");
        assert_eq!(
            (lines[0].len(), lines[2].len()),
            (APP_LINE_BYTES, APP_LINE_BYTES)
        );
    }
    let too_long = vec![b'x'; APP_LINE_BYTES + 1];
    assert_eq!(lines_of(&too_long, 4_096), Err(LineTooLong), "never ending");
    let ended = [&too_long[..], b"\n"].concat();
    assert_eq!(lines_of(&ended, 4_096), Err(LineTooLong));
}

#[test]
fn holds_ids_to_their_bounds() {
    for (id, is_taken) in [
        (format!("\"{}\"", "i".repeat(64)), true),
        (format!("\"{}\"", "i".repeat(65)), false),
        ("\"\"".to_owned(), false),
        ("0".to_owned(), true),
        (LARGEST_ID.to_string(), true),
        ((LARGEST_ID + 1).to_string(), false),
        ("-1".to_owned(), false),
        ("1.0".to_owned(), false),
        ("true".to_owned(), false),
    ] {
        let line = send(&id, "c", "hi");
        let expected = (!is_taken).then_some(Rejection::InvalidRequest);
        assert_eq!(refusal_of(line.as_bytes()), expected, "{id}");
    }
    for (length, is_taken) in [(1, true), (128, true), (129, false), (0, false)] {
        let line = send("2", &"c".repeat(length), "hi");
        let expected = (!is_taken).then_some(Rejection::InvalidParams);
        assert_eq!(refusal_of(line.as_bytes()), expected, "{length}");
    }
}

#[test]
fn refuses_what_is_not_utf8_or_not_json() {
    let valid = send("2", "c", "hi").into_bytes();
    let mut broken = valid.clone();
    let place = broken.len() - 4;
    broken[place] = 0xff;
    for line in [
        &broken[..],
        b"",
        b"   ",
        b"{",
        b"{}{}",
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"\\ud800\",\"params\":{}}",
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ack\",\"params\":{\"event_id\":\"\\udc00\"}}",
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"a\x01\",\"params\":{}}",
    ] {
        assert_eq!(
            refusal_of(line),
            Some(Rejection::InvalidJson),
            "{}",
            String::from_utf8_lossy(line)
        );
    }
}

#[test]
fn counts_nesting_only_outside_text() {
    let braces = send("2", "c", r#"{{{{{{[[[[[[ \" } ] \\"#);
    assert!(read_request(braces.as_bytes()).is_ok());
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert_eq!(refusal_of(deep.as_bytes()), Some(Rejection::InvalidJson));
    // Four levels are read, and refused only for what they say.
    let four = r#"{"jsonrpc":"2.0","id":1,"method":"ack","params":{"event_id":{"a":{}}}}"#;
    assert_eq!(refusal_of(four.as_bytes()), Some(Rejection::InvalidParams));
}

#[test]
fn an_error_never_repeats_what_was_sent() {
    let secret = "s3cr3t-do-not-echo";
    let lines = [
        send("2", secret, "hi").replace("\"client_id\"", "\"wrong\""),
        send("2", "c", secret).replace("\"chat\":\"alex\"", "\"chat\":\"*\""),
        send("2", "c", "hi").replace("\"chat\"", &format!("\"{secret}\"")),
        format!(r#"{{"jsonrpc":"2.0","id":2,"method":"{secret}","params":{{}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":2,"method":"health","params":{{}},"{secret}":1}}"#),
        format!(r#"{{"jsonrpc":"{secret}","id":2,"method":"health","params":{{}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":2,"method":"health","params":"{secret}"}}"#),
        format!("{{\"text\": {secret}"),
    ];
    for line in lines {
        let refusal = read_request(line.as_bytes()).expect_err("refused");
        let answer = error_line(refusal.id.as_ref(), refusal.rejection);
        assert!(!String::from_utf8_lossy(&answer).contains(secret), "{line}");
        assert!(!format!("{refusal:?}").contains(secret), "{line}");
    }
}

#[test]
fn a_refused_chat_is_heard_no_further_and_a_chosen_one_cannot_be_left() {
    let chosen = br#"{"jsonrpc":"2.0","id":1,"method":"hello","params":{"app":"agent","version":1,"chat":"alex"}}"#;
    let mut unauthorized = Session::default();
    assert!(unauthorized.accept(chosen).is_ok());
    assert!(unauthorized.refused(Rejection::DeniedChat));
    assert!(
        unauthorized.accept(HELLO).is_err(),
        "no second try on the connection"
    );

    let alex = ChatId::from_bytes([1; 16]);
    let mut session = Session::default();
    assert!(session.accept(chosen).is_ok());
    session.opened(Some(alex));
    for wider in [HELLO, &chosen[..]] {
        assert!(session.accept(wider).is_err());
    }
    // Another account under the same alias is another chat.
    assert!(session.may_use(alex) && !session.may_use(ChatId::from_bytes([2; 16])));
}

/// The published examples are the tested ones.
#[test]
fn every_published_example_is_one_of_the_test_files() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let document = fs::read_to_string(manifest.join("../../docs/app-protocol.md"))
        .expect("the protocol is published");
    let mut known = String::new();
    for kind in ["valid", "invalid"] {
        for file in fs::read_dir(manifest.join("examples").join(kind)).expect("examples") {
            known.push_str(&fs::read_to_string(file.expect("listed").path()).expect("text"));
        }
    }
    let mut published = 0;
    let mut is_example = false;
    for line in document.lines() {
        match line {
            "```jsonl" => is_example = true,
            "```" => is_example = false,
            _ if is_example => {
                assert!(known.lines().any(|example| example == line), "{line}");
                published += 1;
            }
            _ => {}
        }
    }
    assert!(
        published >= 8,
        "the document shows exchanges, found {published}"
    );
}

/// Lines made to come close to being requests.
fn hostile_line() -> impl Strategy<Value = Vec<u8>> {
    let valid = send("7", "client", "hello there").into_bytes();
    let length = valid.len();
    prop_oneof![
        proptest::collection::vec(any::<u8>(), 0..300),
        "[{}\\[\\]\",:\\\\ a-z0-9.eE+-]{0,200}".prop_map(String::into_bytes),
        (proptest::collection::vec((0..length, any::<u8>()), 1..6)).prop_map(move |changes| {
            let mut line = valid.clone();
            for (place, byte) in changes {
                line[place] = byte;
            }
            line
        }),
    ]
}

fn survives(line: &[u8]) {
    let mut session = Session::default();
    if session.accept(HELLO).is_ok() {
        session.opened(None);
    }
    if let Err(refusal) = session.accept(line) {
        let answer = error_line(refusal.id.as_ref(), refusal.rejection);
        assert!(answer.len() < 256, "an error stays short");
    }
    let _refused_or_read = read_server_line(line);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    #[test]
    fn hostile_lines_are_refused_or_read_and_never_more(line in hostile_line()) {
        survives(&line);
    }
}

/// Spec 013 SC-003: one hour, or `SIG_COMM_FUZZ_SECONDS`.
#[test]
#[ignore = "runs for an hour; see specs/013-define-message-contract/quickstart.md"]
fn survives_an_hour_of_malformed_input() {
    let seconds = std::env::var("SIG_COMM_FUZZ_SECONDS")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
        .unwrap_or(3_600);
    let until = Instant::now() + Duration::from_secs(seconds);
    let mut lines = 0_u64;
    while Instant::now() < until {
        let mut runner = TestRunner::new(ProptestConfig::with_cases(10_000));
        runner
            .run(&hostile_line(), |line| {
                survives(&line);
                Ok(())
            })
            .expect("no line breaks the reader");
        lines += 10_000;
    }
    assert!(lines > 0);
    #[allow(clippy::print_stdout, reason = "the run reports its size")]
    {
        println!("{lines} lines in {seconds} seconds");
    }
}

/// Spec 013: reading the largest line takes under 5 ms. Run with `--release`.
#[test]
#[ignore = "a timing, to be run with --release"]
fn reads_the_largest_line_within_5_ms() {
    let framing = send("2", "c", "").len();
    // Escapes make the text as costly to read as it can be.
    let text = "\\n".repeat((APP_LINE_BYTES - framing) / 2);
    let line = send("2", "c", &text).into_bytes();
    assert!(line.len() <= APP_LINE_BYTES && line.len() > APP_LINE_BYTES - 2);
    let mut slowest = Duration::ZERO;
    for _ in 0..50 {
        let started = Instant::now();
        let mut buffer = LineBuffer::with_limit(APP_LINE_BYTES);
        let mut read = None;
        for chunk in line.chunks(4_096).chain([&b"\n"[..]]) {
            buffer.push(chunk);
            if let Ok(Some(complete)) = buffer.take_line() {
                read = Some(read_request(&complete));
            }
        }
        slowest = slowest.max(started.elapsed());
        assert!(matches!(read, Some(Ok(incoming)) if matches!(incoming.request, Request::Send(_))));
    }
    #[allow(clippy::print_stdout, reason = "the run reports its timing")]
    {
        println!("slowest of 50: {slowest:?}");
    }
    assert!(slowest < Duration::from_millis(5), "{slowest:?}");
}
