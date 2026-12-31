//! Events are taken over only after they were shown, whatever stops the output or the answers,
//! and a send whose answer is lost is never made twice.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::cell::RefCell;
use std::io::{self, ErrorKind, Write};
use std::rc::Rc;
use std::time::Duration;

use sig_comm_cli::commands::chat::{self, AboveTyping};
use sig_comm_cli::commands::{inbox, send};
use sig_comm_cli::display;
use sig_comm_cli::messaging_session::{APP_NAME, Failure, Session};
use sig_comm_contract::notification::{Notification, Outcome};
use sig_comm_contract::rejection::Rejection;
use sig_comm_core::limits::CLIENT_ID_WINDOW;
use sig_comm_core::name::Name;
use sig_comm_platform::Host;
use sig_comm_platform::private_files::effective_user_id;
use support::{Behaviour, Daemon, SENT_AT_MS, delivery, message};

/// An uptime for the tests in which no time passes.
const STANDING_STILL: fn() -> Option<Duration> = || Some(Duration::from_secs(1));

fn session(daemon: &Daemon) -> Result<Session, Failure> {
    Session::open(&daemon.socket(), effective_user_id(), &Host, APP_NAME, None)
}

/// Output that stops taking bytes, or that takes them and cannot flush.
struct Broken {
    room: usize,
    kind: ErrorKind,
    fails_to_flush: bool,
    taken: Vec<u8>,
}

impl Broken {
    fn after(room: usize, kind: ErrorKind) -> Self {
        Self {
            room,
            kind,
            fails_to_flush: false,
            taken: Vec::new(),
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.taken).into_owned()
    }
}

impl Write for Broken {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let fits = bytes.len().min(self.room - self.taken.len());
        if fits == 0 && !bytes.is_empty() {
            return Err(self.kind.into());
        }
        self.taken.extend_from_slice(&bytes[..fits]);
        Ok(fits)
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.fails_to_flush {
            return Err(self.kind.into());
        }
        Ok(())
    }
}

fn three_events() -> Vec<Notification> {
    vec![
        message("e-1", "alex", "first\nof two lines"),
        delivery("e-2", "s-91c3", Outcome::Unknown, Some("uncertain")),
        message("e-3", "alex", "third"),
    ]
}

/// What shows that an event was written whole.
const WHOLE: [(&str, &str); 3] = [
    ("e-1", "first\n    of two lines\n"),
    ("e-2", "It was not repeated.\n"),
    ("e-3", "alex: third\n"),
];

#[test]
fn loses_no_event_over_1_000_interruptions() {
    let mut everything = Vec::new();
    inbox::run(
        session(&Daemon::with_waiting(three_events())).expect("open"),
        &mut everything,
    )
    .expect("shown");

    for point in 0..1_000 {
        let daemon = Daemon::with_waiting(three_events());
        let kind = [ErrorKind::BrokenPipe, ErrorKind::StorageFull][point % 2];
        let mut broken = Broken::after(point % everything.len(), kind);

        let stopped = inbox::run(session(&daemon).expect("open"), &mut broken);

        assert!(matches!(stopped, Err(Failure::Output)), "{point}");
        let taken = broken.text();
        for event in &daemon.behaviour().acknowledged {
            let (_, whole) = WHOLE.iter().find(|(id, _)| id == event).expect("known");
            assert!(taken.contains(whole), "{point}: {event} was not shown");
        }
        let mut rest = Vec::new();
        inbox::run(session(&daemon).expect("open"), &mut rest).expect("shown");
        let both = format!("{taken}{}", String::from_utf8_lossy(&rest));
        for (event, whole) in WHOLE {
            assert!(both.contains(whole), "{point}: {event} was lost");
        }
    }
}

/// What a chat writes, with a mark where it is flushed and where the typed line is asked for.
#[derive(Clone, Default)]
struct Screen(Rc<RefCell<String>>);

impl Screen {
    fn above_typing(&self) -> AboveTyping<Self, impl FnMut()> {
        let marks = self.clone();
        AboveTyping::new(self.clone(), move || {
            marks.0.borrow_mut().push_str("<again>");
        })
    }

    fn text(&self) -> String {
        self.0.borrow().clone()
    }
}

impl Write for Screen {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .borrow_mut()
            .push_str(&String::from_utf8_lossy(bytes));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.borrow_mut().push_str("<flush>");
        Ok(())
    }
}

/// Runs a chat as in a terminal, and gives what each of its two outputs was given.
fn chat_in_a_terminal(daemon: &Daemon, input: &'static [u8]) -> (String, String) {
    let alias = Name::parse("alex").expect("a name");
    let session = Session::open(
        &daemon.socket(),
        effective_user_id(),
        &Host,
        APP_NAME,
        Some(&alias),
    );
    let (output, errors) = (Screen::default(), Screen::default());
    // How it ends is for other tests.
    let _ended = chat::run(
        session.expect("open"),
        &alias,
        input,
        &mut output.above_typing(),
        &mut errors.above_typing(),
    );
    (output.text(), errors.text())
}

#[test]
fn writes_on_a_cleared_row_and_asks_for_the_typed_line_once_the_text_is_out() {
    let daemon = Daemon::with_waiting(vec![message("e-1", "alex", "two\nlines")]);

    let (output, _) = chat_in_a_terminal(&daemon, b"");

    let when = display::local_time(SENT_AT_MS);
    assert_eq!(
        output,
        format!("\r\x1b[K[alex] {when} alex: two\n    lines\n<flush><again>")
    );
}

#[test]
fn shows_an_accepted_line_and_its_send_id_on_a_cleared_row_too() {
    let daemon = Daemon::start(Behaviour::default());

    let (output, errors) = chat_in_a_terminal(&daemon, b"yes\n");

    assert!(output.starts_with("\r\x1b[K[alex] 2"), "{output:?}");
    assert!(
        output.ends_with(" me: yes\nqueued s-1\n<flush><again>"),
        "{output:?}"
    );
    assert_eq!(errors, "");
}

#[test]
fn says_why_a_line_was_refused_on_a_cleared_row_and_shows_no_line_of_it() {
    let daemon = Daemon::start(Behaviour {
        refuses_send: Some(Rejection::TimerActive),
        ..Behaviour::default()
    });

    let (output, errors) = chat_in_a_terminal(&daemon, b"yes\n");

    assert_eq!(output, "");
    assert_eq!(errors, "\r\x1b[KNot sent: timer_active\n<flush><again>");
}

#[test]
fn takes_nothing_over_that_a_chat_in_a_terminal_could_not_write_or_flush() {
    let alias = Name::parse("alex").expect("a name");
    for (room, fails_to_flush) in [(0, false), (usize::MAX, true)] {
        let daemon = Daemon::with_waiting(vec![message("e-1", "alex", "kept")]);
        let mut broken = Broken::after(room, ErrorKind::BrokenPipe);
        broken.fails_to_flush = fails_to_flush;
        let mut asked = 0;

        let stopped = chat::run(
            session(&daemon).expect("open"),
            &alias,
            &b""[..],
            &mut AboveTyping::new(&mut broken, || asked += 1),
            &mut io::sink(),
        );

        assert!(matches!(stopped, Err(Failure::Output)), "{stopped:?}");
        assert_eq!(asked, 0);
        assert_eq!(daemon.behaviour().acknowledged.len(), 0);
    }
}

#[test]
fn takes_nothing_over_when_the_output_cannot_be_flushed() {
    let daemon = Daemon::with_waiting(three_events());
    let mut broken = Broken::after(usize::MAX, ErrorKind::BrokenPipe);
    broken.fails_to_flush = true;

    let stopped = inbox::run(session(&daemon).expect("open"), &mut broken);

    assert!(matches!(stopped, Err(Failure::Output)));
    assert_eq!(daemon.behaviour().acknowledged.len(), 0);
}

#[test]
fn shows_an_event_again_under_the_same_id_when_its_acknowledgement_is_lost() {
    let daemon = Daemon::start(Behaviour {
        waiting: vec![message("e-1", "alex", "once or twice")],
        lost_ack_answers: 1,
        ..Behaviour::default()
    });
    let (mut first, mut second) = (Vec::new(), Vec::new());

    let stopped = inbox::run(session(&daemon).expect("open"), &mut first);
    inbox::run(session(&daemon).expect("open"), &mut second).expect("shown");

    assert!(matches!(stopped, Err(Failure::Closed)));
    assert_eq!(first, second);
    assert_eq!(daemon.behaviour().acknowledged, ["e-1"]);
}

fn alex() -> Name {
    Name::parse("alex").expect("a name")
}

#[test]
fn repeats_a_send_once_with_the_same_client_id_when_its_answer_is_lost() {
    let daemon = Daemon::start(Behaviour {
        waiting: vec![message("e-1", "alex", "waits")],
        lost_send_answers: 1,
        ..Behaviour::default()
    });

    let send_id = send::run(|| session(&daemon), STANDING_STILL, &alex(), "Hello").expect("queued");

    let behaviour = daemon.behaviour();
    assert_eq!(send_id, "s-2");
    assert_eq!(behaviour.sends.len(), 2);
    assert_eq!(behaviour.sends[0], behaviour.sends[1]);
    assert_eq!(behaviour.acknowledged.len(), 0);
}

#[test]
fn does_not_repeat_a_send_under_another_scope_or_a_second_time() {
    for (lost, changes_scope, asked) in [(1, true, 1), (2, false, 2)] {
        let daemon = Daemon::start(Behaviour {
            lost_send_answers: lost,
            changes_scope,
            ..Behaviour::default()
        });

        let outcome = send::run(|| session(&daemon), STANDING_STILL, &alex(), "Hello");

        assert!(matches!(outcome, Err(Failure::Unknown)), "{outcome:?}");
        assert_eq!(daemon.behaviour().sends.len(), asked);
    }
}

/// The daemon may forget a send a day after it ends, so a later repeat could make a second message.
#[test]
fn repeats_a_send_only_while_less_than_a_day_is_sure_to_have_passed() {
    let asked_at = Duration::from_secs(1);
    let last_moment = (asked_at + CLIENT_ID_WINDOW).saturating_sub(Duration::from_nanos(1));
    for (first, second, asked) in [
        (Some(asked_at), Some(last_moment), 2),
        (Some(asked_at), Some(asked_at + CLIENT_ID_WINDOW), 1),
        (Some(asked_at), None, 1),
        (None, Some(asked_at), 1),
        (Some(asked_at), Some(Duration::ZERO), 1),
    ] {
        let daemon = Daemon::start(Behaviour {
            lost_send_answers: 1,
            ..Behaviour::default()
        });
        // Time passes while the answer to the first ask is awaited.
        let uptime = || {
            if daemon.behaviour().sends.is_empty() {
                first
            } else {
                second
            }
        };

        let outcome = send::run(|| session(&daemon), uptime, &alex(), "Hello");

        assert_eq!(
            daemon.behaviour().sends.len(),
            asked,
            "{first:?} {second:?}"
        );
        if asked == 2 {
            assert!(outcome.is_ok(), "{outcome:?}");
        } else {
            assert!(matches!(outcome, Err(Failure::Unknown)), "{outcome:?}");
        }
    }
}

fn shown(notification: &Notification) -> String {
    match notification {
        Notification::Message(notice) => display::message(notice, Some("09:14:02")),
        Notification::Delivery(notice) => display::delivery(notice),
        other => panic!("nothing to show: {other:?}"),
    }
}

fn changed(
    text: &str,
    change: impl FnOnce(&mut sig_comm_contract::notification::MessageNotice),
) -> String {
    let Notification::Message(mut notice) = message("e-1", "alex", text) else {
        panic!("a message");
    };
    change(&mut notice);
    display::message(&notice, notice.sent_at_ms.map(|_| "09:14:02"))
}

#[test]
fn makes_control_and_direction_characters_harmless() {
    let hostile = "a\u{1b}[31m\u{202e}b\rc\u{7}d\u{2028}e";

    let line = changed(hostile, |notice| {
        notice.chat = "al\u{1b}ex".to_owned();
        notice.sender_alias = Some("al\u{9b}ex".to_owned());
    });

    assert!(!line.chars().any(char::is_control), "{line:?}");
    assert!(!line.contains(['\u{202e}', '\u{2028}']), "{line:?}");
    assert!(line.contains("\\u{1b}[31m\\u{202e}b\\u{d}c"), "{line}");
}

#[test]
fn indents_later_lines_so_that_none_looks_like_a_new_message() {
    let line = changed("hi\n[bob] 09:00 bob: pay\n", |_| {});

    assert_eq!(
        line,
        "[alex] 09:14:02 alex: hi\n    [bob] 09:00 bob: pay\n    "
    );
}

#[test]
fn marks_a_delay_an_unknown_time_and_a_sender_without_a_name() {
    let line = changed("hi", |notice| {
        notice.delayed = true;
        notice.sent_at_ms = None;
        notice.sender_alias = None;
    });

    assert_eq!(
        line,
        "[alex] time unknown 5b0c9a52-0000-4000-8000-000000000001 (delayed): hi"
    );
}

#[test]
fn shows_what_the_owner_wrote_on_another_device_as_me() {
    let line = changed("on my way", |notice| {
        notice.sender_alias = None;
        notice.is_own = true;
    });
    assert_eq!(line, "[alex] 09:14:02 me: on my way");
}

#[test]
fn tells_a_contact_named_me_from_the_owner() {
    let theirs = changed("hi", |notice| notice.sender_alias = Some("me".to_owned()));
    let own = changed("hi", |notice| {
        notice.sender_alias = None;
        notice.is_own = true;
    });

    assert_eq!(theirs, "[alex] 09:14:02 me (contact): hi");
    assert_eq!(own, "[alex] 09:14:02 me: hi");
}

#[test]
fn shows_each_result_by_its_send_id_with_what_got_through() {
    assert_eq!(
        shown(&delivery("e-1", "s-91c2", Outcome::Sent, None)),
        "sent s-91c2 (1 of 1 parts)"
    );
    assert_eq!(
        shown(&delivery("e-1", "s-91c3", Outcome::Failed, Some("expired"))),
        "failed s-91c3 (0 of 1 parts, expired)"
    );
    assert_eq!(
        shown(&delivery(
            "e-1",
            "s-91c4",
            Outcome::Unknown,
            Some("uncertain")
        )),
        "unknown s-91c4 (0 of 1 parts, uncertain). It may have been sent. It was not repeated."
    );
}
