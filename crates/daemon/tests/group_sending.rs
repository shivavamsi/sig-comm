//! Who reads what an app sends to a group, what stops such a send and what the app is told of it.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::notification::{BlockedReason, DeliveryNotice, Outcome};
use sig_comm_contract::trust::{AudienceCheck, MemberEntry};
use sig_comm_core::group::GroupKey;
use sig_comm_core::health::Warnings;
use sig_comm_core::link::LinkNumber;
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::signal_service::GroupFailure;
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_daemon::state::{DaemonState, StateCommand, TrustCommand, TrustDenial};
use sig_comm_daemon::state_thread::Worker as _;
use sig_comm_platform::awake_time::SystemClock;
use sig_comm_signal::simulation::messages::Written;
use sig_comm_signal::simulation::{SimulatedContact, our_identity};
use support::apps::{AGENT, ALEX, SAM, TERMINAL, wait_until};
use support::groups::{BLAKE, Crew, DANA, KEY, other_member};
use support::{FIRST_ACCOUNT, decide};
use tokio::sync::oneshot;

const CONFIRM: fn() -> Request = || Request::ConfirmGroup {
    alias: "crew".to_owned(),
};

fn texts(member: &SimulatedContact) -> Vec<String> {
    member.reads().into_iter().map(|read| read.text).collect()
}

/// How the send ended, the reason, the confirmed parts and the members who have them all.
fn ending(result: &DeliveryNotice) -> (Outcome, Option<&str>, (u16, u16), (u32, u32)) {
    (
        result.outcome,
        result.reason.as_deref(),
        (result.confirmed_parts, result.total_parts),
        (
            result.accepted_members.expect("a group send"),
            result.total_members.expect("a group send"),
        ),
    )
}

fn audience_check(crew: &Crew) -> AudienceCheck {
    match crew.asks(&CONFIRM()).1 {
        Answer::Confirm { details, .. } => AudienceCheck::from_value(details).expect("an audience"),
        other => panic!("nothing to confirm: {other:?}"),
    }
}

/// Sends, and waits for the result of having been cancelled by what changed.
fn cancelled_by_the_change(crew: &Crew) {
    let (mut agent, scope) = crew.sending_agent();
    agent
        .send(&scope, "cancelled", "crew", "for the old audience", "")
        .expect("accepted before Signal is asked");
    let result = agent.result();
    assert_eq!(result.reason.as_deref(), Some("audience_changed"));
    assert_eq!(result.outcome, Outcome::Failed);
    assert_eq!(agent.ack(&result.event_id), Ok(()));
    assert_eq!(crew.receiving.signal.submissions(), 0);
    assert_eq!(
        agent.send(&scope, "paused", "crew", "while paused", ""),
        Err("unavailable")
    );
    assert_eq!(
        agent.health().health.blocked_chats.get("crew"),
        Some(&BlockedReason::AudienceChanged)
    );
}

#[test]
fn sends_to_every_member_and_says_how_many_took_it() {
    let crew = Crew::trusted();
    let (mut agent, scope) = crew.sending_agent();

    agent
        .send(&scope, "c-1", "crew", "All checks passed.", "")
        .expect("accepted");

    let result = agent.result();
    assert_eq!(ending(&result), (Outcome::Sent, None, (1, 1), (3, 3)));
    for member in [&crew.receiving.alex, &crew.receiving.sam, &crew.blake] {
        let read = member.reads();
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].text, "All checks passed.");
        assert_eq!(read[0].group, Some((KEY.bytes().to_vec(), 0)));
    }
    wait_until("the copy", || crew.receiving.signal.copies() == 1);
    let copy = crew.phone.reads();
    assert_eq!(copy.len(), 1);
    assert_eq!(copy[0].text, "All checks passed.");
    assert_eq!(copy[0].copy_of_message_to, None);
    assert_eq!(copy[0].group, Some((KEY.bytes().to_vec(), 0)));
}

#[test]
fn gives_the_group_only_to_apps_that_have_it() {
    let crew = Crew::trusted();
    let mut terminal = crew.receiving.connect(TERMINAL);
    let scope = terminal.introduce("terminal").scope_id;

    let refused = terminal.send(&scope, "c-1", "crew", "hi", "");

    assert_eq!(refused, Err("denied_chat"));
    assert_eq!(crew.receiving.signal.submissions(), 0);
}

#[test]
fn leaves_out_whoever_left() {
    let crew = Crew::trusted();
    crew.receiving.signal.remove_from_group(crew.id, BLAKE);
    let (mut agent, scope) = crew.sending_agent();

    agent
        .send(&scope, "c-1", "crew", "to those who stayed", "")
        .expect("accepted");

    let result = agent.result();
    assert_eq!(ending(&result), (Outcome::Sent, None, (1, 1), (2, 2)));
    assert_eq!(texts(&crew.blake), Vec::<String>::new());
    assert_eq!(texts(&crew.receiving.sam), ["to those who stayed"]);
    assert_eq!(crew.list().groups[0].member_count, 3);
    assert!(!crew.list().groups[0].is_paused);
}

#[test]
fn cancels_what_waits_once_someone_joins_and_resumes_when_confirmed() {
    let crew = Crew::trusted();
    let dana = crew.receiving.signal.contact(DANA);
    crew.receiving.signal.add_to_group(crew.id, DANA);

    cancelled_by_the_change(&crew);

    assert!(crew.list().groups[0].is_paused);
    let check = audience_check(&crew);
    assert_eq!(check.joined, [DANA.to_string()]);
    assert_eq!(check.left, Vec::<String>::new());
    assert!(!check.has_unexplained_revision);
    let answer = crew.accept(&CONFIRM());
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    let (mut agent, scope) = crew.sending_agent();
    agent
        .send(&scope, "c-2", "crew", "welcome", "")
        .expect("accepted");
    let result = agent.result();
    assert_eq!(ending(&result), (Outcome::Sent, None, (1, 1), (4, 4)));
    assert_eq!(texts(&dana), ["welcome"]);
    assert_eq!(texts(&crew.receiving.alex), ["welcome"]);
}

#[test]
fn takes_an_unexplained_revision_for_a_possible_rejoin() {
    let crew = Crew::trusted();
    crew.receiving.signal.retitle_group(crew.id, "Renamed");

    cancelled_by_the_change(&crew);

    let check = audience_check(&crew);
    assert!(check.has_unexplained_revision);
    assert_eq!(check.joined, Vec::<String>::new());
}

#[test]
fn refuses_a_confirmation_of_members_that_have_since_changed() {
    let crew = Crew::trusted();
    crew.receiving.signal.retitle_group(crew.id, "Renamed");
    cancelled_by_the_change(&crew);
    let (client, question) = crew.asks(&CONFIRM());
    let _dana = crew.receiving.signal.contact(DANA);
    crew.receiving.signal.add_to_group(crew.id, DANA);

    let answer = decide(client, &question, true);

    let Answer::Refused { reason, .. } = answer else {
        panic!("not refused: {answer:?}");
    };
    assert_eq!(
        reason,
        "The members changed while they were shown. Nothing was changed."
    );
    assert!(crew.list().groups[0].is_paused);
}

#[test]
fn stops_at_a_disappearing_message_timer() {
    let crew = Crew::trusted();
    crew.receiving.signal.set_group_timer(crew.id, 60);
    let (mut agent, scope) = crew.sending_agent();

    agent
        .send(&scope, "c-1", "crew", "would vanish", "")
        .expect("accepted before Signal is asked");

    let result = agent.result();
    assert_eq!(result.reason.as_deref(), Some("timer_active"));
    assert_eq!(crew.receiving.signal.submissions(), 0);
    assert_eq!(
        agent.send(&scope, "c-2", "crew", "would vanish", ""),
        Err("timer_active")
    );
}

#[test]
fn sends_nothing_while_signal_will_not_say_who_is_in_the_group() {
    let mut crew = Crew::trusted();
    crew.receiving
        .signal
        .fail_group_lookups(Some(GroupFailure::Unreachable));
    crew.receiving.restart();
    let asked = crew.receiving.signal.group_lookups();
    let (mut agent, scope) = crew.sending_agent();
    // Accepted or refused, depending on whether Signal has already been asked and said nothing.
    let sent = agent.send(&scope, "c-1", "crew", "waits", "");

    wait_until("Signal to be asked", || {
        crew.receiving.signal.group_lookups() > asked
    });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(crew.receiving.signal.submissions(), 0);
    assert_eq!(
        agent.health().health.blocked_chats.get("crew"),
        Some(&BlockedReason::MembershipUnconfirmed)
    );

    crew.receiving.signal.fail_group_lookups(None);
    if sent.is_ok() {
        assert_eq!(agent.result().outcome, Outcome::Sent);
        assert_eq!(texts(&crew.receiving.alex), ["waits"]);
    }
}

#[test]
fn sends_nothing_to_a_group_with_a_suspended_member_until_they_are_verified() {
    let mut crew = Crew::trusted();
    crew.blake.change_identity();
    crew.blake
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    crew.blake_gives_key();
    wait_until("the suspension", || {
        crew.list().suspended_members == [BLAKE.to_string()]
    });
    let (mut agent, scope) = crew.sending_agent();

    // The protocol has no word of its own for this; the health report says why.
    assert_eq!(
        agent.send(&scope, "c-1", "crew", "not yet", ""),
        Err("denied_chat")
    );
    assert_eq!(
        agent.health().health.blocked_chats.get("crew"),
        Some(&BlockedReason::Suspended)
    );
    let Answer::Refused { next_step, .. } = crew.asks(&CONFIRM()).1 else {
        panic!("a suspension is not cleared by approving an audience");
    };
    assert!(
        next_step.contains(&format!("verify {BLAKE}")),
        "{next_step}"
    );

    let answer = crew.accept(&Request::Verify {
        alias: BLAKE.to_string(),
    });
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    agent
        .send(&scope, "c-2", "crew", "verified", "")
        .expect("accepted");
    assert_eq!(ending(&agent.result()).3, (3, 3));
    assert_eq!(texts(&crew.blake), ["verified"]);
}

#[test]
fn holds_a_suspension_against_every_group_the_member_is_in() {
    let mut crew = Crew::trusted();
    let other = GroupKey::from_bytes([9; 32]);
    let members = [FIRST_ACCOUNT, ALEX, BLAKE];
    let id = crew.receiving.signal.create_group(other, "Other", &members);
    let hello = Written::text("elsewhere").in_group(other, 0);
    let hello = crew.receiving.alex.writes_in_group(&hello);
    crew.receiving.delivers(&hello);
    let answer = crew.accept(&Request::TrustGroup {
        group_id: id.to_string(),
        alias: "second".to_owned(),
    });
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");

    // Seen in the first group only.
    crew.blake.change_identity();
    crew.blake
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    crew.blake_gives_key();
    wait_until("the suspension", || {
        crew.list().suspended_members == [BLAKE.to_string()]
    });

    for alias in ["crew", "second"] {
        let request = Request::ConfirmGroup {
            alias: alias.to_owned(),
        };
        let Answer::Refused { next_step, .. } = crew.asks(&request).1 else {
            panic!("messages go to {alias} despite the suspension");
        };
        assert!(
            next_step.contains(&format!("verify {BLAKE}")),
            "{next_step}"
        );
    }
}

#[test]
fn says_that_only_some_members_took_it() {
    let crew = Crew::trusted();
    let signal = &crew.receiving.signal;
    signal.answer_next_submission(SubmissionAnswer::NoSuchAccount);
    let (mut agent, scope) = crew.sending_agent();

    agent
        .send(&scope, "c-1", "crew", "to some", "")
        .expect("accepted");

    let result = agent.result();
    assert_eq!(
        ending(&result),
        (Outcome::Failed, Some("partly_accepted"), (0, 1), (2, 3))
    );
    // Nobody is sent it twice, and the one refused is not tried again.
    std::thread::sleep(Duration::from_millis(1_200));
    assert_eq!(signal.submissions(), 3);
}

#[test]
fn waits_as_long_as_signal_asks_and_sends_each_member_the_text_once() {
    let crew = Crew::trusted();
    let signal = &crew.receiving.signal;
    signal.answer_next_submission(SubmissionAnswer::WaitRequested(Duration::from_secs(2)));
    let (mut agent, scope) = crew.sending_agent();
    let started = Instant::now();

    agent
        .send(&scope, "c-1", "crew", "patiently", "")
        .expect("accepted");

    assert_eq!(
        ending(&agent.result()),
        (Outcome::Sent, None, (1, 1), (3, 3))
    );
    assert!(started.elapsed() >= Duration::from_secs(2));
    for member in [&crew.receiving.alex, &crew.receiving.sam, &crew.blake] {
        assert_eq!(texts(member), ["patiently"]);
    }
}

#[test]
fn asks_again_who_is_in_the_group_before_a_retry() {
    let crew = Crew::trusted();
    let signal = &crew.receiving.signal;
    signal.answer_next_submission(SubmissionAnswer::WaitRequested(Duration::from_secs(2)));
    let (mut agent, scope) = crew.sending_agent();
    agent
        .send(&scope, "c-1", "crew", "would vanish", "")
        .expect("accepted");
    wait_until("the refused attempt", || signal.submissions() == 1);

    signal.set_group_timer(crew.id, 60);

    let result = agent.result();
    assert_eq!(
        ending(&result),
        (Outcome::Failed, Some("timer_active"), (0, 1), (0, 3))
    );
    assert_eq!(signal.submissions(), 1);
}

#[test]
fn leaves_out_whoever_is_found_to_have_left_while_it_is_being_sent() {
    let crew = Crew::trusted();
    let signal = crew.receiving.signal.clone();
    signal.delay_submission_answers(Duration::from_millis(500));
    let (mut agent, scope) = crew.sending_agent();
    agent
        .send(&scope, "c-1", "crew", "to whoever is left", "")
        .expect("accepted");
    wait_until("the first member", || signal.submissions() == 1);

    signal.remove_from_group(crew.id, SAM);
    // A command of the administrator has Signal asked at once, while the send is under way.
    let _shown = audience_check(&crew);

    assert_eq!(
        ending(&agent.result()),
        (Outcome::Sent, None, (1, 1), (2, 2))
    );
    assert_eq!(texts(&crew.receiving.sam), Vec::<String>::new());
    assert_eq!(texts(&crew.blake), ["to whoever is left"]);
}

#[test]
fn stops_a_send_under_way_once_a_member_is_suspended() {
    let mut crew = Crew::trusted();
    let signal = crew.receiving.signal.clone();
    signal.delay_submission_answers(Duration::from_millis(500));
    let (mut agent, scope) = crew.sending_agent();
    agent
        .send(&scope, "c-1", "crew", "before the change", "")
        .expect("accepted");
    wait_until("the first member", || signal.submissions() == 1);

    crew.blake.change_identity();
    crew.blake
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    crew.blake_gives_key();

    assert_eq!(
        ending(&agent.result()),
        (Outcome::Failed, Some("identity_changed"), (0, 1), (1, 3))
    );
    assert_eq!(signal.submissions(), 1);
    assert_eq!(texts(&crew.blake), Vec::<String>::new());
}

#[test]
fn sends_to_a_removed_contact_once_confirmed_and_hears_nothing_from_them() {
    let mut crew = Crew::trusted();
    let answer = crew.accept(&Request::Untrust {
        alias: "alex".to_owned(),
    });
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    assert!(crew.list().groups[0].is_paused);
    let check = audience_check(&crew);
    let is_marked = |member: &&MemberEntry| member.account_id == ALEX.to_string();
    assert!(
        check
            .members
            .iter()
            .find(is_marked)
            .expect("shown")
            .is_revoked
    );
    let answer = crew.accept(&CONFIRM());
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    let (mut agent, scope) = crew.sending_agent();

    agent
        .send(&scope, "c-1", "crew", "for all of you", "")
        .expect("accepted");

    assert_eq!(
        ending(&agent.result()),
        (Outcome::Sent, None, (1, 1), (3, 3))
    );
    assert_eq!(texts(&crew.receiving.alex), ["for all of you"]);
    crew.alex_writes("from someone removed");
    crew.blake_writes("from a member");
    assert_eq!(agent.message().text, "from a member");
}

#[test]
fn sends_nothing_when_the_check_fails_although_an_earlier_answer_is_recent() {
    // No restart: what Signal said at the approval is still recent.
    let crew = Crew::trusted();
    let signal = crew.receiving.signal.clone();
    signal.fail_group_lookups(Some(GroupFailure::Unreachable));
    let asked = signal.group_lookups();
    let (mut agent, scope) = crew.sending_agent();

    agent
        .send(&scope, "c-1", "crew", "waits", "")
        .expect("accepted");

    wait_until("Signal to be asked", || signal.group_lookups() > asked);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(signal.submissions(), 0);
}

#[test]
fn approves_no_members_older_than_those_signal_has_named_since() {
    let mut crew = Crew::trusted();
    crew.receiving.stop();
    let link = LinkNumber::saved(1);
    let mut store = crew.receiving.base.store();
    let mut group = store.group(link, crew.id).expect("read").expect("approved");
    let shown = group.membership.clone();
    group.membership.version += 1;
    store
        .save_group(link, FIRST_ACCOUNT, &group, SystemTime::now())
        .expect("saved");
    drop(store);
    let mut state = DaemonState::start(
        crew.receiving.base.layout(),
        Arc::clone(&crew.receiving.host) as _,
        Arc::new(SystemClock::default()),
        Warnings::default(),
        Vec::new(),
    );
    let name = Name::parse("crew").expect("a name");

    let (reply, mut proposed) = oneshot::channel();
    let ask = TrustCommand::ProposeConfirmation(name.clone(), reply);
    state.handle(StateCommand::Trust(ask));
    let proposal = proposed.try_recv().expect("answered").expect("proposed");
    let (reply, mut confirmed) = oneshot::channel();
    let confirm = TrustCommand::ConfirmAudience(proposal, shown.clone(), reply);
    state.handle(StateCommand::Trust(confirm));
    let (reply, mut proposed) = oneshot::channel();
    let ask = TrustCommand::ProposeGroup(crew.id, name, reply);
    state.handle(StateCommand::Trust(ask));
    let proposal = proposed.try_recv().expect("answered").expect("proposed");
    let (reply, mut approved) = oneshot::channel();
    let approve = TrustCommand::ApproveGroup(proposal, shown, reply);
    state.handle(StateCommand::Trust(approve));

    let confirmed = confirmed.try_recv().expect("answered");
    assert_eq!(confirmed.map(|_entry| ()), Err(TrustDenial::Changed));
    let approved = approved.try_recv().expect("answered");
    assert_eq!(approved.map(|_entry| ()), Err(TrustDenial::Changed));
}

#[test]
fn sends_one_part_to_100_members_within_a_minute() {
    let crew = Crew::waiting();
    let signal = &crew.receiving.signal;
    let others: Vec<SimulatedContact> = (0..96)
        .map(|number| {
            signal.add_to_group(crew.id, other_member(number));
            signal.contact(other_member(number))
        })
        .collect();
    let answer = crew.trust("crew");
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    crew.reload();
    let (mut agent, scope) = crew.sending_agent();
    // Unoptimized and on a busy machine, 99 members take longer than one answer is waited for.
    agent.waits_up_to(Duration::from_secs(60));
    let started = Instant::now();

    agent
        .send(&scope, "c-1", "crew", "to all of you", "")
        .expect("accepted");

    assert_eq!(
        ending(&agent.result()),
        (Outcome::Sent, None, (1, 1), (99, 99))
    );
    assert!(started.elapsed() < Duration::from_secs(60));
    assert_eq!(others.len(), 96);
    assert_eq!(signal.submissions(), 99);
}

#[test]
fn says_unknown_when_the_last_answer_is_lost_and_sends_nothing_again() {
    let crew = Crew::trusted();
    let signal = &crew.receiving.signal;
    signal.delay_submission_answers(Duration::from_millis(300));
    let (mut agent, scope) = crew.sending_agent();
    let two_parts = "a".repeat(3_000);

    agent
        .send(&scope, "c-1", "crew", &two_parts, "")
        .expect("accepted");
    wait_until("the last but one", || signal.submissions() == 5);
    signal.lose_next_submission_answer();

    let result = agent.result();
    assert_eq!(
        ending(&result),
        (Outcome::Unknown, Some("uncertain"), (1, 2), (2, 3))
    );
    std::thread::sleep(Duration::from_millis(1_200));
    assert_eq!(signal.submissions(), 6);
    for member in [&crew.receiving.alex, &crew.receiving.sam, &crew.blake] {
        assert_eq!(member.reads().len(), 2);
    }
}

#[test]
fn sends_no_later_part_once_an_answer_is_lost() {
    let crew = Crew::trusted();
    let signal = &crew.receiving.signal;
    signal.delay_submission_answers(Duration::from_millis(300));
    let (mut agent, scope) = crew.sending_agent();
    let two_parts = "a".repeat(3_000);

    agent
        .send(&scope, "c-1", "crew", &two_parts, "")
        .expect("accepted");
    wait_until("the first member", || signal.submissions() == 1);
    signal.lose_next_submission_answer();

    assert_eq!(
        ending(&agent.result()),
        (Outcome::Unknown, Some("uncertain"), (0, 2), (0, 3))
    );
    std::thread::sleep(Duration::from_millis(1_200));
    assert_eq!(signal.submissions(), 2);
}

#[test]
fn sends_nobody_the_same_part_again_after_a_restart() {
    let mut crew = Crew::trusted();
    crew.receiving
        .signal
        .delay_submission_answers(Duration::from_secs(2));
    let (mut agent, scope) = crew.sending_agent();
    agent
        .send(&scope, "c-1", "crew", "once", "")
        .expect("accepted");
    wait_until("the first member", || {
        crew.receiving.signal.submissions() == 1
    });

    drop(agent);
    crew.receiving.restart();

    let mut agent = crew.receiving.connect(AGENT);
    agent.introduce("agent");
    let result = agent.result();
    assert_eq!(result.outcome, Outcome::Unknown);
    std::thread::sleep(Duration::from_millis(1_200));
    let read: usize = [&crew.receiving.alex, &crew.receiving.sam, &crew.blake]
        .iter()
        .map(|member| member.reads().len())
        .sum();
    assert_eq!(crew.receiving.signal.submissions(), read);
}

/// Drops the connection while Signal is being asked about the group.
fn drop_while_asking(crew: &Crew, asked_before: usize) -> std::thread::JoinHandle<()> {
    let signal = crew.receiving.signal.clone();
    std::thread::spawn(move || {
        wait_until("Signal to be asked", || {
            signal.group_lookups() > asked_before
        });
        signal.drop_connection();
        signal.delay_group_lookups(Duration::ZERO);
    })
}

#[test]
fn sends_after_all_when_the_connection_ends_while_signal_is_asked() {
    let crew = Crew::trusted();
    let signal = &crew.receiving.signal;
    signal.delay_group_lookups(Duration::from_secs(2));
    let (mut agent, scope) = crew.sending_agent();
    let dropped = drop_while_asking(&crew, signal.group_lookups());

    agent
        .send(&scope, "c-1", "crew", "still on its way", "")
        .expect("accepted");

    assert_eq!(agent.result().outcome, Outcome::Sent);
    dropped.join().expect("dropped");
    assert_eq!(texts(&crew.receiving.alex), ["still on its way"]);
}

#[test]
fn tells_the_administrator_to_try_again_when_the_connection_ends_while_signal_is_asked() {
    let crew = Crew::waiting();
    let signal = &crew.receiving.signal;
    signal.delay_group_lookups(Duration::from_secs(2));
    let dropped = drop_while_asking(&crew, signal.group_lookups());

    let answer = crew.trust("crew");

    dropped.join().expect("dropped");
    let Answer::Refused { reason, .. } = answer else {
        panic!("not refused: {answer:?}");
    };
    assert_eq!(reason, "Signal did not say who is in the group.");
}

#[test]
fn ends_what_waits_when_the_group_is_removed() {
    let crew = Crew::trusted();
    crew.receiving
        .signal
        .delay_group_lookups(Duration::from_secs(2));
    let (mut agent, scope) = crew.sending_agent();
    agent
        .send(&scope, "c-1", "crew", "never", "")
        .expect("accepted");

    let answer = crew.accept(&Request::Untrust {
        alias: "crew".to_owned(),
    });

    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    std::thread::sleep(Duration::from_millis(2_500));
    assert_eq!(crew.receiving.signal.submissions(), 0);
}

#[test]
fn leaves_groups_sending_and_copying_when_the_own_chat_is_removed() {
    let mut crew = Crew::trusted();
    crew.receiving.stop();
    support::apps::approve(
        &crew.receiving.base,
        &[(FIRST_ACCOUNT, "notes", our_identity())],
    );
    crew.receiving.restart();
    let removal = Request::Untrust {
        alias: "notes".to_owned(),
    };
    assert!(matches!(crew.asks(&removal).1, Answer::Ok { .. }));
    let (mut agent, scope) = crew.sending_agent();

    agent
        .send(&scope, "c-1", "crew", "still here", "")
        .expect("accepted");

    assert_eq!(agent.result().outcome, Outcome::Sent);
    wait_until("the copy", || crew.receiving.signal.copies() == 1);
    assert_eq!(texts(&crew.phone), ["still here"]);
}
