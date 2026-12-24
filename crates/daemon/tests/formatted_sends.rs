//! Long texts that go out in parts, and Markdown that reaches the reader as Signal's styles.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use sig_comm_contract::notification::Outcome;
use sig_comm_core::formatting::{Style, StyleRange};
use support::apps::{AGENT, App, Receiving, TWO_APPS, leave_room_for};

const MARKDOWN: &str = r#","format":"markdown""#;

/// The agent's connection once Alex has written, with the agent's scope.
fn agent(receiving: &mut Receiving) -> (App, String) {
    receiving.alex_writes("hello agent");
    let mut app = receiving.connect(AGENT);
    let scope = app.introduce("agent").scope_id;
    app.replayed();
    (app, scope)
}

fn texts(receiving: &Receiving) -> Vec<String> {
    let read = receiving.alex.reads();
    read.into_iter().map(|read| read.text).collect()
}

const fn range(style: Style, start: u32, length: u32) -> StyleRange {
    StyleRange {
        style,
        start,
        length,
    }
}

#[test]
fn sends_a_long_text_in_order_and_reports_it_once() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);

    for (number, (bytes, parts)) in [(2_048, 1), (2_049, 2), (10_240, 5)].iter().enumerate() {
        let text = "a".repeat(*bytes);
        let client_id = format!("c-{number}");
        assert!(app.send(&scope, &client_id, "alex", &text, "").is_ok());

        let result = app.delivery();
        assert_eq!(result.outcome, Outcome::Sent, "{bytes}");
        assert_eq!(
            (result.confirmed_parts, result.total_parts),
            (*parts, *parts)
        );
    }

    let read = texts(&receiving);
    assert_eq!(read.len(), 8);
    assert_eq!(read[..1].concat(), "a".repeat(2_048));
    assert_eq!(read[1..3].concat(), "a".repeat(2_049));
    assert_eq!(read[3..].concat(), "a".repeat(10_240));
}

#[test]
fn refuses_whole_what_needs_more_than_five_parts() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);

    for (text, refusal) in [
        ("a".repeat(10_241), "text_too_long"),
        ("a".repeat(65_537), "text_too_long"),
        (String::new(), "text_empty"),
    ] {
        for more in ["", MARKDOWN] {
            let refused = app.send(&scope, "c-1", "alex", &text, more);
            assert_eq!(refused, Err(refusal), "{}", text.len());
        }
    }

    assert_eq!(receiving.signal.submissions(), 0);
}

#[test]
fn takes_no_part_of_a_send_without_room_for_all_of_them() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (app, scope) = agent(&mut receiving);
    drop(app);
    receiving.stop();
    receiving.signal.set_reachable(false);
    leave_room_for(&receiving, 2);
    receiving.restart();
    let mut app = receiving.introduced(AGENT, "agent", None);
    let three = "a".repeat(4_097);

    let refused = app.send(&scope, "c-1", "alex", &three, "");
    let taken = app.send(&scope, "c-2", "alex", &"a".repeat(4_096), "");

    assert_eq!(refused, Err("capacity"));
    assert!(taken.is_ok(), "{taken:?}");
    assert_eq!(
        app.send(&scope, "c-3", "alex", "one more", ""),
        Err("capacity")
    );
}

#[test]
fn stops_the_later_parts_once_one_is_uncertain() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);
    receiving.signal.lose_next_submission_answer();

    assert!(
        app.send(&scope, "c-1", "alex", &"a".repeat(6_000), "")
            .is_ok()
    );

    let result = app.delivery();
    assert_eq!(result.outcome, Outcome::Unknown);
    assert_eq!((result.confirmed_parts, result.total_parts), (0, 3));
    assert_eq!(receiving.signal.submissions(), 1);
}

#[test]
fn leaves_the_marks_of_a_text_that_does_not_ask_for_markdown() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);

    assert!(app.send(&scope, "c-1", "alex", "**x** and _y_", "").is_ok());

    assert_eq!(app.delivery().outcome, Outcome::Sent);
    let read = receiving.alex.reads();
    assert_eq!(read[0].text, "**x** and _y_");
    assert_eq!(read[0].styles, []);
}

#[test]
fn styles_each_part_where_the_markdown_asked_also_after_a_restart() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);
    receiving.signal.set_reachable(false);
    // An emoji counts as two units where Signal counts.
    let text = format!("\u{1F600} _hi_\\n**{}**", "a".repeat(3_000));
    assert!(app.send(&scope, "c-1", "alex", &text, MARKDOWN).is_ok());
    drop(app);
    receiving.restart();
    receiving.signal.set_reachable(true);

    let mut app = receiving.introduced(AGENT, "agent", None);
    assert_eq!(app.result().outcome, Outcome::Sent);

    let read = receiving.alex.reads();
    let first = "\u{1F600} hi\n";
    // The first part ends with the line break only when that falls in its final quarter.
    assert_eq!(read[0].text.len(), 2_048);
    assert!(read[0].text.starts_with(first));
    assert_eq!(
        read[0].styles,
        [range(Style::Italic, 3, 2), range(Style::Bold, 6, 2_040)]
    );
    assert_eq!(read[1].text, "a".repeat(960));
    assert_eq!(read[1].styles, [range(Style::Bold, 0, 960)]);
}
