//! Which app a caller may be, what becomes of its admission when its account changes, and what a
//! slow app costs the others.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::fmt::Write as _;
use std::fs;
use std::os::unix::net::UnixListener;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime};

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::notification::Outcome;
use sig_comm_core::admission::DiscardReason;
use sig_comm_core::assignment::AccountIdentity;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::host::{Caller, ROOT_USER};
use sig_comm_core::limits::Collection;
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::ApprovalId;
use sig_comm_daemon::app_socket::AppLimits;
use sig_comm_signal::simulation::messages::Written;
use sig_comm_store::Store;
use support::apps::{
    AGENT, ALEX, App, Receiving, TERMINAL, TWO_APPS, alter, installed, introduced, link_of,
    refusal_of, status_of, wait_until,
};
use support::{
    Base, FakeHost, RunningDaemon, asks, decide, discarding, removal_of, set, surroundings,
};

fn reload(daemon: &RunningDaemon, host: &FakeHost) -> Answer {
    set(&host.caller, Caller::User(ROOT_USER));
    daemon.reload()
}

/// A text of alex's that waits for the agent, as receiving would have saved it.
fn leave_a_text_for_the_agent(base: &Base) {
    let mut store = base.store();
    let link = link_of(&store);
    let routes = store.routes(link).expect("read");
    let event = IncomingEvent {
        id: EventId::from_bytes([1; 16]),
        server_id: ServerId::from_bytes([1; 16]),
        sender: ALEX,
        chat: ALEX.into(),
        approval: ApprovalId::from_bytes([ALEX.bytes()[0]; 16]),
        assignment: Some(routes.assignment_of(ALEX.into()).expect("assigned").id),
        sent_at: Some(SystemTime::now()),
        received_at: SystemTime::now(),
        text: TextMessage::new("for the agent".to_owned()).expect("a text"),
    };
    store
        .take_in(link, |change| change.save_event(&event))
        .expect("stored")
        .expect("saved");
}

fn waiting(store: &Store) -> usize {
    store.waiting_events(link_of(store)).expect("read").len()
}

#[test]
fn refuses_an_app_that_claims_to_be_another() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut agent = App::connect(&base.layout(), &host, AGENT);

    assert_eq!(refusal_of(agent.hello("terminal")), "wrong_app");
    assert!(agent.is_closed());
}

#[test]
fn keeps_the_first_connection_when_an_app_connects_again() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let layout = base.layout();
    let mut first = App::connect(&layout, &host, AGENT);
    let _welcome = first.introduce("agent");

    let mut second = App::connect(&layout, &host, AGENT);

    assert_eq!(refusal_of(second.hello("agent")), "already_connected");
    assert!(second.is_closed());
    let _health = first.health();

    // Once the first is gone, the app may connect again.
    drop(first);
    wait_until("the first connection to end", || {
        let mut again = App::connect(&layout, &host, AGENT);
        matches!(
            again.hello("agent"),
            Some(sig_comm_contract::response::ServerLine::Result { .. })
        )
    });
}

#[test]
fn serves_sixteen_apps_and_refuses_a_seventeenth() {
    let apps = |count: u32| {
        (0..count).fold(String::new(), |mut settings, number| {
            let user_id = 600 + number;
            let added = writeln!(settings, "[apps.app-{number}]\nuser_id = {user_id}");
            added.expect("written");
            settings
        })
    };
    let (base, host) = installed(&apps(16));
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let layout = base.layout();

    let connected: Vec<App> = (0..16)
        .map(|number| {
            let mut app = App::connect(&layout, &host, 600 + number);
            let _welcome = app.introduce(&format!("app-{number}"));
            app
        })
        .collect();
    assert_eq!(connected.len(), 16);

    base.write_settings(&apps(17));
    assert!(matches!(reload(&daemon, &host), Answer::Refused { .. }));
}

#[test]
fn replaces_a_socket_that_was_left_behind() {
    let (base, host) = installed(TWO_APPS);
    let layout = base.layout();
    fs::create_dir_all(layout.run_folder()).expect("a run folder");
    fs::set_permissions(
        layout.run_folder(),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .expect("mode");
    drop(UnixListener::bind(layout.app_socket()).expect("bound"));

    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));

    let mut agent = App::connect(&layout, &host, AGENT);
    let _welcome = agent.introduce("agent");
}

#[test]
fn ends_a_connection_before_the_next_request_once_its_account_is_gone_or_reused() {
    for account_now in [None, Some("someone-else".to_owned())] {
        let (base, host) = installed(TWO_APPS);
        let _daemon = RunningDaemon::start(&base, Arc::clone(&host));
        let mut agent = App::connect(&base.layout(), &host, AGENT);
        let _welcome = agent.introduce("agent");

        host.account_names
            .lock()
            .expect("unpoisoned")
            .insert(AGENT, account_now.clone());
        agent.write(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"health\",\"params\":{}}\n");

        assert!(agent.is_closed(), "{account_now:?}");
    }
}

#[test]
fn admits_a_replaced_account_only_after_a_reload_and_gives_it_nothing_of_the_old_one() {
    let (base, host) = installed(TWO_APPS);
    let layout = base.layout();
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut agent = App::connect(&layout, &host, AGENT);
    let first_scope = agent.introduce("agent").scope_id;
    drop(agent);
    drop(daemon);
    leave_a_text_for_the_agent(&base);
    // The same name and user ID, but another account.
    let replacement = Some(AccountIdentity::from_bytes([9; 16]));
    host.identities
        .lock()
        .expect("unpoisoned")
        .insert(AGENT, replacement);
    set(&host.caller, Caller::User(ROOT_USER));
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));

    let mut refused = App::connect(&layout, &host, AGENT);
    assert!(refused.hello("agent").is_none());
    let mut terminal = App::connect(&layout, &host, TERMINAL);
    let _others_go_on = terminal.introduce("terminal");

    // What waits for the old account is discarded only once root has said so.
    let (client, question) = asks(&base, &host, &Request::Reload {});
    assert_eq!(removal_of(&question).apps[0].waiting_events, 1);
    assert_eq!(decide(client, &question, true), discarding(1));

    let mut agent = App::connect(&layout, &host, AGENT);
    let welcome = agent.introduce("agent");
    assert_ne!(welcome.scope_id, first_scope);
    assert_eq!(welcome.health.waiting_events, 0);
    drop(daemon);
    let store = base.store();
    assert_eq!(waiting(&store), 0);
    let discards = store.discards().expect("read");
    assert_eq!(discards[0].reason, DiscardReason::Withdrawn);
}

#[test]
fn gives_up_an_app_that_stops_reading_and_goes_on_with_the_others() {
    let (base, host) = installed(TWO_APPS);
    drop(RunningDaemon::start(&base, Arc::clone(&host)));
    leave_a_text_for_the_agent(&base);
    let limits = AppLimits {
        stall_time: Duration::from_millis(500),
        ..AppLimits::default()
    };
    let surroundings = surroundings(Arc::<FakeHost>::clone(&host));
    let daemon = RunningDaemon::start_within(&base, surroundings, limits);
    let layout = base.layout();
    let mut agent = App::connect(&layout, &host, AGENT);
    let _welcome = agent.introduce("agent");
    let mut terminal = App::connect(&layout, &host, TERMINAL);
    let _welcome = terminal.introduce("terminal");

    // It asks and asks and reads none of the answers.
    let stalled = thread::spawn(move || {
        while agent.write(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"health\",\"params\":{}}\n") {
        }
    });
    while !stalled.is_finished() {
        let _served = terminal.health();
    }
    stalled.join().expect("cut off");

    let mut agent = App::connect(&layout, &host, AGENT);
    let welcome = agent.introduce("agent");
    assert_eq!(welcome.health.waiting_events, 1, "what was saved stays");
    drop(daemon);
}

#[test]
fn holds_one_apps_messages_at_signal_while_its_share_is_full_and_goes_on_with_the_others() {
    let settings = format!("data_budget_mb = 8\nsender_messages_per_minute = 1000\n{TWO_APPS}");
    let mut receiving = Receiving::start(&settings);
    let signal = receiving.signal.clone();
    let _listener = receiving.introduced(AGENT, "agent", None);
    let terminal_listener = receiving.introduced(TERMINAL, "terminal", None);
    set(&receiving.host.caller, Caller::User(ROOT_USER));
    let long = "a".repeat(60_000);
    let delivers = |envelope: Vec<u8>| {
        let before = signal.acknowledged();
        signal.send(&envelope);
        let started = std::time::Instant::now();
        while signal.acknowledged() == before && started.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(10));
        }
        signal.acknowledged() > before
    };

    // Half of 1.5 MB is split between the two apps, and the agent may have the other half.
    let mut taken = 0;
    while delivers(receiving.alex.writes(&Written::text(&long))) {
        taken += 1;
        assert!(taken < 100, "never full");
    }
    assert_eq!(taken, 18);

    assert!(delivers(receiving.sam.writes(&Written::text("still here"))));
    // A short one of the agent's still fits, and the long one that waits is still warned of.
    assert!(delivers(receiving.alex.writes(&Written::text("short"))));
    let status = receiving.daemon().status();
    assert!(
        status
            .warnings
            .iter()
            .any(|warning| warning.contains("share of the waiting messages is full")),
        "{:?}",
        status.warnings
    );
    let layout = receiving.base.layout();
    drop(terminal_listener);
    let (terminal, hello) =
        support::apps::introduced(&layout, &receiving.host, TERMINAL, "terminal", None);
    let health = hello.health;
    assert_eq!((health.waiting_events, health.waiting_bytes), (1, 10));
    assert!(health.warnings.contains(&"incoming_paused".to_owned()));
    drop(terminal);

    // With more room the one that waited is taken and the warning goes.
    let before = signal.acknowledged();
    receiving
        .base
        .write_settings(&settings.replace("data_budget_mb = 8", "data_budget_mb = 50"));
    assert_eq!(reload(receiving.daemon(), &receiving.host), Answer::done());
    wait_until("the message that waited", || signal.acknowledged() > before);
    assert_eq!(receiving.daemon().status().warnings, Vec::<String>::new());
}

/// The login of the person who set the computer up, which may administer it.
const OWN_LOGIN: u32 = 501;
const BOTH_UNDER_OWN_LOGIN: &str = r#"
[apps.agent]
user_id = 501
chats = ["alex"]

[apps.terminal]
user_id = 501
chats = ["sam"]
"#;

#[test]
fn serves_each_app_of_ones_own_login_its_own_chats() {
    let mut receiving = Receiving::start(TWO_APPS);
    set(&receiving.host.administrators, vec![OWN_LOGIN]);
    receiving.base.write_settings(BOTH_UNDER_OWN_LOGIN);
    let (_client, reloaded) = asks(&receiving.base, &receiving.host, &Request::Reload {});
    assert!(matches!(reloaded, Answer::Ok { .. }), "{reloaded:?}");

    let mut agent = receiving.connect(OWN_LOGIN);
    let _welcome = agent.introduce("agent");
    assert_eq!(agent.replayed(), Vec::<String>::new());
    let mut terminal = receiving.connect(OWN_LOGIN);
    let _welcome = terminal.introduce("terminal");
    assert_eq!(terminal.replayed(), Vec::<String>::new());
    receiving.alex_writes("for the agent");
    receiving.sam_writes("for the terminal");
    assert_eq!(agent.message().text, "for the agent");
    assert_eq!(terminal.message().text, "for the terminal");
    assert_eq!(agent.health().health.waiting_events, 1);
    assert_eq!(terminal.health().health.waiting_events, 1);
    let mut stranger = receiving.connect(OWN_LOGIN);
    assert_eq!(refusal_of(stranger.hello("someone")), "wrong_app");

    let status = status_of(&receiving.base, &receiving.host, OWN_LOGIN).expect("answered");
    let own: Vec<&str> = status
        .facts
        .own
        .iter()
        .map(|used| used.app.as_str())
        .collect();
    assert_eq!(own, ["agent", "terminal"]);
    assert_eq!(status.facts.totals, None);
}

/// Both apps have alex.
const BOTH_APPS_ON_ALEX: &str = r#"
[apps.agent]
user_id = 502
chats = ["alex"]

[apps.terminal]
user_id = 503
chats = ["alex"]
"#;

fn without_own_for_agent() -> String {
    BOTH_APPS_ON_ALEX.replace(
        "user_id = 502\n",
        "user_id = 502\nreceive_own_messages = false\n",
    )
}

fn accepted(receiving: &Receiving, settings: &str) -> Answer {
    receiving.base.write_settings(settings);
    asks(&receiving.base, &receiving.host, &Request::Reload {}).1
}

/// A text of the owner's waits for each of the two apps.
fn owners_text_waits_for_both(receiving: &mut Receiving, text: &str) {
    let mut phone = receiving.phone();
    let agent = receiving.introduced(AGENT, "agent", None);
    let terminal = receiving.introduced(TERMINAL, "terminal", None);
    receiving.owner_writes(&mut phone, ALEX, &Written::text(text));
    drop((agent, terminal));
}

#[test]
fn takes_the_owners_waiting_texts_from_an_app_that_is_told_to_take_none() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    owners_text_waits_for_both(&mut receiving, "mine");
    receiving.leave_for_agent("theirs");

    let answer = accepted(&receiving, &without_own_for_agent());

    assert_eq!(answer, discarding(1));
    assert_eq!(receiving.discarded().get("withdrawn"), Some(&1));
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), ["theirs"]);
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    assert_eq!(terminal.replayed(), ["mine"]);
    drop((agent, terminal));

    // Turning it on again brings nothing back.
    let again = accepted(&receiving, BOTH_APPS_ON_ALEX);
    assert!(matches!(again, Answer::Ok { .. }), "{again:?}");
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), ["theirs"]);
}

#[test]
fn keeps_the_owners_waiting_texts_when_a_reload_is_refused() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    owners_text_waits_for_both(&mut receiving, "mine");
    let refused = format!("{}shell = \"sh\"\n", without_own_for_agent());

    let answer = accepted(&receiving, &refused);

    assert!(matches!(answer, Answer::Refused { .. }), "{answer:?}");
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), ["mine"]);
}

#[test]
fn takes_the_owners_waiting_texts_at_start_from_an_app_told_meanwhile() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    owners_text_waits_for_both(&mut receiving, "mine");
    receiving.stop();
    receiving.base.write_settings(&without_own_for_agent());

    receiving.restart();

    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
    assert_eq!(receiving.discarded().get("withdrawn"), Some(&1));
}

/// More of the owner's texts wait for both apps than are cleared in one change.
fn many_of_the_owners_texts_wait(receiving: &mut Receiving) -> Vec<String> {
    let mut phone = receiving.phone();
    let agent = receiving.introduced(AGENT, "agent", None);
    let terminal = receiving.introduced(TERMINAL, "terminal", None);
    let texts: Vec<String> = (1..=11).map(|number| format!("mine {number}")).collect();
    for text in &texts {
        receiving.owner_writes(&mut phone, ALEX, &Written::text(text));
    }
    drop((agent, terminal));
    texts
}

fn replayed_to(receiving: &Receiving, user_id: u32, app: &str) -> Vec<String> {
    receiving.introduced(user_id, app, None).replayed()
}

#[test]
fn keeps_every_waiting_text_when_the_change_that_takes_them_cannot_be_saved() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let texts = many_of_the_owners_texts_wait(&mut receiving);
    let layout = receiving.base.layout();
    let taken = Collection::AcknowledgedIds.stored_code();
    // Fails partway through the one change.
    alter(
        &layout,
        &format!(
            "CREATE TRIGGER refused BEFORE INSERT ON records WHEN NEW.collection = {taken} \
             AND (SELECT count(*) FROM records WHERE collection = {taken}) >= 10 \
             BEGIN SELECT RAISE(ABORT, 'injected'); END"
        ),
    );

    let answer = accepted(&receiving, &without_own_for_agent());

    assert!(matches!(answer, Answer::Refused { .. }), "{answer:?}");
    receiving.stop();
    alter(&layout, "DROP TRIGGER refused");
    receiving.base.write_settings(BOTH_APPS_ON_ALEX);
    receiving.restart();
    assert_eq!(replayed_to(&receiving, AGENT, "agent"), texts);
    assert_eq!(receiving.discarded().get("withdrawn"), None);
}

#[test]
fn takes_the_owners_texts_for_good_when_their_clearing_stops_partway() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let texts = many_of_the_owners_texts_wait(&mut receiving);
    let layout = receiving.base.layout();
    let records = Collection::IncomingIndex.stored_code();
    // Each of the 11 has a record for each app: the clearing fails at the eleventh it removes.
    alter(
        &layout,
        &format!(
            "CREATE TRIGGER refused BEFORE DELETE ON records WHEN OLD.collection = {records} \
             AND (SELECT count(*) FROM records WHERE collection = {records}) <= 12 \
             BEGIN SELECT RAISE(ABORT, 'injected'); END"
        ),
    );

    let answer = accepted(&receiving, &without_own_for_agent());

    // The change stands, although not all of their text could be cleared.
    assert_eq!(answer, discarding(11));
    receiving.stop();
    alter(&layout, "DROP TRIGGER refused");
    // Turned on again, and started again: nothing comes back and nothing is counted twice.
    receiving.base.write_settings(BOTH_APPS_ON_ALEX);
    receiving.restart();
    assert_eq!(
        replayed_to(&receiving, AGENT, "agent"),
        Vec::<String>::new()
    );
    assert_eq!(replayed_to(&receiving, TERMINAL, "terminal"), texts);
    assert_eq!(receiving.discarded().get("withdrawn"), Some(&11));
}

#[test]
fn accepts_the_late_acknowledgement_of_a_text_a_reload_took_back() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let mut phone = receiving.phone();
    let layout = receiving.base.layout();
    let (mut agent, hello) = introduced(&layout, &receiving.host, AGENT, "agent", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
    receiving.alex_writes("hi");
    let first = agent.message();
    assert_eq!(agent.ack(&first.event_id), Ok(()));
    receiving.owner_writes(&mut phone, ALEX, &Written::text("mine"));
    let own = agent.message();

    assert_eq!(
        accepted(&receiving, &without_own_for_agent()),
        discarding(1)
    );

    assert_eq!(agent.ack(&own.event_id), Ok(()));
    receiving.alex_writes("theirs");
    let theirs = agent.message();
    assert_eq!(theirs.text, "theirs");
    assert_eq!(agent.ack(&theirs.event_id), Ok(()));
    agent
        .send(&hello.scope_id, "c-1", "alex", "reply", "")
        .expect("accepted");
    assert_eq!(agent.result().outcome, Outcome::Sent);
}

/// Writes a text far longer than a socket takes at once, and waits until the agent, which does
/// not read on, has the start of its line.
fn owners_long_text_half_written(receiving: &mut Receiving) -> App {
    // So that the app is not given up for not reading.
    receiving.limits.stall_time = Duration::from_secs(120);
    receiving.restart();
    let mut phone = receiving.phone();
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
    // Six bytes each on the line, which is more than a socket holds on Linux too.
    let long = "\u{1}".repeat(60_000);
    receiving.owner_writes(&mut phone, ALEX, &Written::text(&long));
    agent.receive_some();
    agent
}

#[test]
fn cuts_off_a_half_written_text_of_the_owners_before_a_reload_ends() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let mut agent = owners_long_text_half_written(&mut receiving);

    assert_eq!(
        accepted(&receiving, &without_own_for_agent()),
        discarding(1)
    );

    assert_eq!(agent.next_bytes(), None, "the line was not finished");
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
}

#[test]
fn does_not_finish_the_line_when_the_setting_is_turned_off_and_on_again_at_once() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let mut agent = owners_long_text_half_written(&mut receiving);

    assert_eq!(
        accepted(&receiving, &without_own_for_agent()),
        discarding(1)
    );
    let again = accepted(&receiving, BOTH_APPS_ON_ALEX);
    assert!(matches!(again, Answer::Ok { .. }), "{again:?}");

    assert_eq!(agent.next_bytes(), None, "the line was not finished");
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
}
