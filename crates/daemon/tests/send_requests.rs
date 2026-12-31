//! What an app may ask to have sent, what it is told of it and what is refused before anything is
//! queued.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime};

use sig_comm_contract::notification::Outcome;
use sig_comm_core::assignment::AccountIdentity;
use sig_comm_signal::simulation::SimulatedContact;
use sig_comm_signal::simulation::messages::Written;
use support::FIRST_ACCOUNT;
use support::apps::{AGENT, ALEX, App, Moving, Receiving, TERMINAL, TWO_APPS, link_of, wait_until};

/// The agent's connection once Alex has written, so that the chat is known to have no timer, with
/// the agent's scope and the ID of what Alex wrote.
fn agent(receiving: &mut Receiving) -> (App, String, String) {
    let mut app = receiving.connect(AGENT);
    let scope = app.introduce("agent").scope_id;
    app.replayed();
    receiving.alex_writes("hello agent");
    let written = app.message().event_id;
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
    receiving.leave_for_terminal("for the terminal");
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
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

/// A send taken by a wrong time of day would still be alive long after its lifetime.
#[test]
fn takes_no_send_while_the_time_of_day_is_in_doubt_and_sends_nothing_late() {
    let a_minute = r#","ttl_ms":60000"#;
    for restarts in [false, true] {
        let clock = Moving::new();
        let mut receiving = Receiving::start_at(TWO_APPS, Arc::<Moving>::clone(&clock));
        let (mut app, scope, _) = agent(&mut receiving);
        receiving.signal.set_reachable(false);
        // Being offline alone holds nothing back.
        let queued = app.send(&scope, "c-0", "alex", "queued", a_minute);
        assert!(queued.is_ok(), "{queued:?}");
        // The time of day leaps a day ahead, as a wrong correction would make it.
        clock.sleep_through(Duration::from_hours(25));
        if restarts {
            wait_until("the doubt to be noticed", || {
                let health = app.health().health;
                health.warnings.iter().any(|one| one == "clock_uncertain")
            });
            drop(app);
            receiving.restart();
            app = receiving.introduced(AGENT, "agent", None);
        }

        let refused = app.send(&scope, "c-1", "alex", "taken too late", a_minute);

        assert_eq!(refused, Err("unavailable"), "restarted: {restarts}");

        clock.set_right();
        clock.move_on(Duration::from_hours(25));
        receiving.signal.set_reachable(true);
        // Once Signal has confirmed the time, sends are taken again.
        wait_until("a send to be taken", || {
            app.send(&scope, "c-2", "alex", "in time", "").is_ok()
        });
        // The first one, a minute long, is long over and was older: it would have gone first.
        let mut read = Vec::new();
        wait_until("it to be sent", || {
            read.extend(texts(&receiving));
            !read.is_empty()
        });
        assert_eq!(read, ["in time"], "restarted: {restarts}");
    }
}

/// A text of the agent's and then one of the terminal's, both queued while Signal is out of
/// reach. The terminal's shows afterwards that sending went on.
fn one_queued_by_each(receiving: &mut Receiving) {
    let (mut app, scope, _) = agent(receiving);
    receiving.sam_writes("hello terminal");
    let mut terminal = receiving.connect(TERMINAL);
    let terminal_scope = terminal.introduce("terminal").scope_id;
    terminal.replayed();
    receiving.signal.set_reachable(false);
    assert!(app.send(&scope, "c-1", "alex", "queued", "").is_ok());
    let other = terminal.send(&terminal_scope, "c-1", "sam", "to sam", "");
    assert!(other.is_ok(), "{other:?}");
}

/// What an app asked to have sent goes out only while its account is the one that asked.
#[test]
fn stops_a_queued_send_once_its_apps_account_is_replaced_or_removed() {
    for is_replaced in [true, false] {
        let mut receiving = Receiving::start(TWO_APPS);
        one_queued_by_each(&mut receiving);
        if is_replaced {
            // The same name and user ID, but another account, found at the next start.
            receiving.stop();
            set_identity(&receiving, Some(AccountIdentity::from_bytes([9; 16])));
            receiving.restart();
        } else {
            let names = &receiving.host.account_names;
            names.lock().expect("unpoisoned").insert(AGENT, None);
        }

        receiving.signal.set_reachable(true);

        let other = receiving.introduced(TERMINAL, "terminal", None).result();
        assert_eq!(other.outcome, Outcome::Sent, "replaced: {is_replaced}");
        // The app that asked is told, once it is there again.
        receiving
            .host
            .account_names
            .lock()
            .expect("unpoisoned")
            .clear();
        receiving
            .host
            .identities
            .lock()
            .expect("unpoisoned")
            .clear();
        receiving.restart();
        let result = receiving.introduced(AGENT, "agent", None).result();
        assert_eq!(result.outcome, Outcome::Failed, "replaced: {is_replaced}");
        assert_eq!(result.reason.as_deref(), Some("access_removed"));
        assert_eq!(receiving.signal.submissions(), 1);
        assert_eq!(texts(&receiving), [""; 0]);
    }
}

/// A look-up that fails for a while costs no send, and lets none out.
#[test]
fn holds_a_queued_send_while_its_apps_account_cannot_be_checked() {
    let mut receiving = Receiving::start(TWO_APPS);
    one_queued_by_each(&mut receiving);
    set_identity(&receiving, None);

    receiving.signal.set_reachable(true);

    let other = receiving.introduced(TERMINAL, "terminal", None).result();
    assert_eq!(other.outcome, Outcome::Sent);
    assert_eq!(receiving.signal.submissions(), 1);
    assert_eq!(texts(&receiving), [""; 0]);
    receiving
        .host
        .identities
        .lock()
        .expect("unpoisoned")
        .clear();
    wait_until("the held send", || receiving.signal.submissions() == 2);
    assert_eq!(texts(&receiving), ["queued"]);
}

#[test]
fn a_slow_account_check_does_not_block_another_apps_health() {
    let mut receiving = Receiving::start(TWO_APPS);
    one_queued_by_each(&mut receiving);
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    terminal.replayed();
    set_identity(&receiving, None);
    *receiving.host.account_delay.lock().expect("unpoisoned") = Duration::from_secs(3);
    receiving.host.account_checks.store(0, Ordering::SeqCst);
    receiving.signal.set_reachable(true);
    wait_until("the account check", || {
        receiving.host.account_checks.load(Ordering::SeqCst) > 0
    });

    let started = std::time::Instant::now();
    let _health = terminal.health();
    assert!(started.elapsed() < Duration::from_secs(2));
    *receiving.host.account_delay.lock().expect("unpoisoned") = Duration::ZERO;
}

fn set_identity(receiving: &Receiving, identity: Option<AccountIdentity>) {
    let identities = &receiving.host.identities;
    identities
        .lock()
        .expect("unpoisoned")
        .insert(AGENT, identity);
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

    assert_eq!(another, Err("unavailable"));
    assert_eq!(repeated, first);
}

const AGENT_ON_NOTES: &str = r#"
[apps.agent]
user_id = 502
chats = ["notes"]
"#;

/// The agent's connection to the approved own chat, its scope and the phone that writes there.
fn on_notes() -> (Receiving, App, String, SimulatedContact) {
    let mut receiving = Receiving::start(AGENT_ON_NOTES);
    let phone = receiving.approve_notes();
    let mut app = receiving.connect(AGENT);
    let scope = app.introduce("agent").scope_id;
    app.replayed();
    (receiving, app, scope, phone)
}

/// The owner writes a note, and the agent is given it.
fn noted(receiving: &Receiving, app: &mut App, phone: &mut SimulatedContact, written: &Written) {
    receiving.owner_writes(phone, FIRST_ACCOUNT, written);
    let note = app.message().event_id;
    assert_eq!(app.ack(&note), Ok(()));
}

#[test]
fn sends_a_note_to_the_owners_devices_once_after_learning_the_timer() {
    let (receiving, mut app, scope, mut phone) = on_notes();
    let early = app.send(&scope, "c-0", "notes", "too soon", "");
    assert_eq!(early, Err("timer_unknown"));
    noted(&receiving, &mut app, &mut phone, &Written::text("ping"));
    // Longer than one part holds.
    let long = "y".repeat(5_000);

    app.send(&scope, "c-1", "notes", &long, "")
        .expect("accepted");
    let result = app.delivery();

    assert_eq!(result.outcome, Outcome::Sent);
    let parts = usize::from(result.total_parts);
    assert!(parts > 1, "{result:?}");
    let read: Vec<String> = phone.reads().into_iter().map(|read| read.text).collect();
    assert_eq!((read.len(), read.concat()), (parts, long));
    // Each part went out once, as the copy that it is, with nothing else after it.
    assert_eq!(receiving.signal.copies(), parts);
    assert_eq!(receiving.signal.submissions(), 0);
}

#[test]
fn refuses_to_send_a_note_that_would_disappear() {
    let (receiving, mut app, scope, mut phone) = on_notes();
    let timed = Written::text("soon gone").timer(60, 2);

    receiving.owner_writes(&mut phone, FIRST_ACCOUNT, &timed);

    let refused = app.send(&scope, "c-1", "notes", "hi", "");
    assert_eq!(refused, Err("timer_active"));
    assert_eq!(receiving.signal.copies(), 0);
}

#[test]
fn looks_the_owners_devices_up_again_once_when_signal_says_they_changed() {
    let (receiving, mut app, scope, mut phone) = on_notes();
    noted(&receiving, &mut app, &mut phone, &Written::text("ping"));
    app.send(&scope, "c-1", "notes", "first", "")
        .expect("accepted");
    let first = app.delivery();
    assert_eq!(app.ack(&first.event_id), Ok(()));
    let lookups = receiving.signal.device_lookups();
    phone.registers_device(3, 93);

    app.send(&scope, "c-2", "notes", "second", "")
        .expect("accepted");

    assert_eq!(app.delivery().outcome, Outcome::Sent);
    assert_eq!(receiving.signal.device_lookups(), lookups + 1);
}
