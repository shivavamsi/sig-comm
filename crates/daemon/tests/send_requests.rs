//! What an app may ask to have sent, what it is told of it and what is refused before anything is
//! queued.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sig_comm_contract::notification::Outcome;
use sig_comm_signal::simulation::messages::Written;
use support::apps::{AGENT, ALEX, App, Moving, Receiving, TERMINAL, TWO_APPS, link_of};

/// The agent's connection once Alex has written, so that the chat is known to have no timer, with
/// the agent's scope and the ID of what Alex wrote.
fn agent(receiving: &mut Receiving) -> (App, String, String) {
    receiving.alex_writes("hello agent");
    let mut app = receiving.connect(AGENT);
    let scope = app.introduce("agent").scope_id;
    let written = app.message().event_id;
    app.replayed();
    (app, scope, written)
}

fn texts(receiving: &Receiving) -> Vec<String> {
    let read = receiving.alex.reads();
    read.into_iter().map(|read| read.text).collect()
}

#[test]
fn sends_a_text_and_tells_the_app_once_that_it_was_sent() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope, written) = agent(&mut receiving);

    let send_id = app.send(&scope, "reply-1", "alex", "All checks passed.", "");

    let result = app.delivery();
    assert_eq!(Ok(&result.send_id), send_id.as_ref());
    assert_eq!(result.client_id, "reply-1");
    assert_eq!(result.outcome, Outcome::Sent);
    assert_eq!(result.reason, None);
    assert_eq!((result.confirmed_parts, result.total_parts), (1, 1));
    assert_eq!(texts(&receiving), ["All checks passed."]);
    // Until it is taken over it comes again, after the message that still waits.
    drop(app);
    let mut again = receiving.introduced(AGENT, "agent", None);
    assert_eq!(again.message().event_id, written);
    assert_eq!(again.delivery(), result);
    assert_eq!(again.ack(&result.event_id), Ok(()));
    drop(again);
    let mut last = receiving.introduced(AGENT, "agent", None);
    assert_eq!(last.replayed(), ["hello agent"]);
}

#[test]
fn says_the_same_of_another_apps_chat_and_of_a_name_nobody_has() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope, _) = agent(&mut receiving);

    for chat in ["sam", "nobody"] {
        let refused = app.send(&scope, "c-1", chat, "hi", "");
        assert_eq!(refused, Err("denied_chat"), "{chat}");
    }
    assert_eq!(receiving.signal.submissions(), 0);
}

#[test]
fn refuses_before_queuing_what_may_not_be_sent() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope, _) = agent(&mut receiving);
    // One byte more than five parts hold.
    let long = "a".repeat(10_241);
    let unknown = r#","quote_id":"e-00000000000000000000000000000000""#;

    for (text, more, refusal) in [
        ("", "", "text_empty"),
        (long.as_str(), "", "text_too_long"),
        ("hi", r#","ttl_ms":0"#, "invalid_params"),
        ("hi", r#","ttl_ms":86400001"#, "invalid_params"),
        ("hi", unknown, "invalid_quote"),
        ("hi", r#","quote_id":"something""#, "invalid_quote"),
    ] {
        assert_eq!(app.send(&scope, "c-1", "alex", text, more), Err(refusal));
    }
    let stale = app.send("another-scope", "c-1", "alex", "hi", "");
    assert_eq!(stale, Err("stale_scope"));
    // Nothing of those was kept under the client ID.
    assert!(app.send(&scope, "c-1", "alex", "hi", "").is_ok());
    assert_eq!(app.delivery().outcome, Outcome::Sent);
    assert_eq!(receiving.signal.submissions(), 1);
}

#[test]
fn refuses_at_once_a_chat_whose_timer_is_unknown_or_active() {
    let mut receiving = Receiving::start(TWO_APPS);
    let mut terminal = receiving.connect(TERMINAL);
    let scope = terminal.introduce("terminal").scope_id;

    let unknown = terminal.send(&scope, "c-1", "sam", "hi", "");
    assert_eq!(unknown, Err("timer_unknown"));
    let timed = receiving
        .sam
        .writes(&Written::text("soon gone").timer(60, 2));
    receiving.delivers(&timed);

    let active = terminal.send(&scope, "c-1", "sam", "hi", "");
    assert_eq!(active, Err("timer_active"));
    assert_eq!(receiving.signal.submissions(), 0);
}

#[test]
fn refuses_a_suspended_chat_as_it_refuses_one_that_is_not_the_apps() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (app, scope, _) = agent(&mut receiving);
    drop(app);
    receiving.stop();
    let mut store = receiving.base.store();
    let link = link_of(&store);
    let ours = store.link().expect("read").expect("linked");
    let seen = receiving.sam.identity();
    store
        .suspend(
            link,
            ours.credentials.account,
            ALEX,
            seen,
            SystemTime::now(),
        )
        .expect("suspended");
    drop(store);
    receiving.restart();
    let mut app = receiving.introduced(AGENT, "agent", None);

    let refused = app.send(&scope, "c-1", "alex", "hi", "");

    assert_eq!(refused, Err("denied_chat"));
    assert_eq!(receiving.signal.submissions(), 0);
}

#[test]
fn quotes_a_waiting_message_by_its_author_and_time() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope, written) = agent(&mut receiving);
    let quote = format!(r#","quote_id":"{written}""#);

    assert!(app.send(&scope, "c-1", "alex", "Yes.", &quote).is_ok());

    assert_eq!(app.delivery().outcome, Outcome::Sent);
    let read = receiving.alex.reads();
    assert_eq!(read[0].text, "Yes.");
    assert_eq!(read[0].quoted.map(|quoted| quoted.author), Some(ALEX));
}

#[test]
fn quotes_nothing_taken_over_and_nothing_of_another_chat() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope, written) = agent(&mut receiving);
    receiving.sam_writes("for the terminal");
    let mut terminal = receiving.connect(TERMINAL);
    let _welcome = terminal.introduce("terminal");
    let foreign = terminal.message().event_id;
    let foreign = format!(r#","quote_id":"{foreign}""#);

    let refused = app.send(&scope, "c-1", "alex", "Yes.", &foreign);
    assert_eq!(refused, Err("invalid_quote"));
    assert_eq!(app.ack(&written), Ok(()));
    let taken = format!(r#","quote_id":"{written}""#);
    let refused = app.send(&scope, "c-1", "alex", "Yes.", &taken);

    assert_eq!(refused, Err("invalid_quote"));
    assert_eq!(receiving.signal.submissions(), 0);
}

#[test]
fn keeps_the_quote_and_no_quoted_text_once_the_source_is_taken_over() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope, written) = agent(&mut receiving);
    receiving.signal.set_reachable(false);
    let quote = format!(r#","quote_id":"{written}""#);
    assert!(app.send(&scope, "c-1", "alex", "Yes.", &quote).is_ok());
    assert_eq!(app.ack(&written), Ok(()));
    drop(app);
    receiving.restart();

    receiving.signal.set_reachable(true);
    let mut app = receiving.introduced(AGENT, "agent", None);

    // The simulated recipient fails on a quote that carries any text.
    assert_eq!(app.result().outcome, Outcome::Sent);
    let read = receiving.alex.reads();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].quoted.map(|quoted| quoted.author), Some(ALEX));
}

#[test]
fn forgets_no_client_id_while_the_time_is_in_doubt() {
    let clock = Moving::new();
    let mut receiving = Receiving::start_at(TWO_APPS, Arc::<Moving>::clone(&clock));
    let (mut app, scope, _) = agent(&mut receiving);
    let first = app.send(&scope, "reply-1", "alex", "once", "");
    app.delivery();
    receiving.signal.set_reachable(false);
    // The time of day leaps a day ahead, as a wrong correction would make it.
    clock.sleep_through(Duration::from_hours(25));

    // Accepting another send is what clears out the old IDs.
    let another = app.send(&scope, "reply-2", "alex", "another", "");
    let repeated = app.send(&scope, "reply-1", "alex", "once", "");

    assert!(another.is_ok(), "{another:?}");
    assert_eq!(repeated, first);
}
