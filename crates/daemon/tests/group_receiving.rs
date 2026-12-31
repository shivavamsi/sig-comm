//! Approving a group, and which of what is written in it reaches an app.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::notification::{BlockedReason, ChatKind, MessageNotice, Notification};
use sig_comm_contract::status::StatusReport;
use sig_comm_contract::trust::{GroupCheck, PendingList, SafetyCheck, Verified};
use sig_comm_core::group::GroupKey;
use sig_comm_core::limits::Collection;
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::signal_service::GroupFailure;
use sig_comm_signal::simulation::messages::{Odd, Written, odd_copy_by_phone, sent_by_phone};
use support::apps::{ALEX, App, Receiving, SAM, wait_until};
use support::groups::{BLAKE, Crew, DANA, KEY, WITH_CREW, in_crew, other_member};
use support::{FIRST_ACCOUNT, asks, decide};

/// The next message, which every test sends last so that all before it has been looked at.
fn next_of(app: &mut App) -> MessageNotice {
    loop {
        match app.notification() {
            Notification::Message(message) => return message,
            Notification::ReplayEnd {} | Notification::Health { .. } => {}
            other @ Notification::Delivery(_) => panic!("no message: {other:?}"),
        }
    }
}

fn refusal(answer: Answer) -> String {
    match answer {
        Answer::Refused { reason, .. } => reason,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn delivers_what_members_write_once_the_group_is_trusted() {
    let mut crew = Crew::trusted();
    let mut agent = crew.agent();
    // Nothing that was written before the approval is kept.
    assert_eq!(agent.replayed(), Vec::<String>::new());

    crew.alex_writes("from alex");
    let message = agent.message();
    assert_eq!(message.chat_kind, ChatKind::Group);
    assert_eq!(message.chat, "crew");
    assert_eq!(message.chat_id, crew.id.to_string());
    assert_eq!(message.sender_id, ALEX.to_string());
    assert_eq!(message.sender_alias.as_deref(), Some("alex"));
    assert_eq!(message.text, "from alex");

    crew.blake_writes("from blake");
    let message = agent.message();
    assert_eq!(message.chat, "crew");
    assert_eq!(message.sender_id, BLAKE.to_string());
    assert_eq!(message.sender_alias, None);
}

#[test]
fn keeps_a_group_waiting_until_it_is_trusted() {
    let crew = Crew::waiting();
    assert_eq!(crew.agent().replayed(), Vec::<String>::new());
    let waiting = crew.pending().groups;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].group_id, crew.id.to_string());
    assert_eq!(crew.list().groups, Vec::new());

    let answer = crew.trust("crew");

    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    assert_eq!(crew.pending().groups, Vec::new());
    let groups = crew.list().groups;
    assert_eq!(groups.len(), 1);
    assert_eq!(
        (groups[0].alias.as_str(), groups[0].member_count),
        ("crew", 4)
    );
    assert!(!groups[0].is_paused && !groups[0].has_left);
}

/// Runs one statement on the daemon's database from outside, to make a write of the daemon's fail.
fn alter(database: &Path, statement: &str) {
    let status = Command::new("sqlite3")
        .arg(database)
        .arg(statement)
        .status()
        .expect("sqlite3 runs");
    assert!(status.success(), "{statement}");
}

#[test]
fn a_group_whose_waiting_entry_could_not_be_saved_is_noted_when_it_comes_again() {
    let mut crew = Crew::waiting();
    let key = GroupKey::from_bytes([9; 32]);
    let signal = crew.receiving.signal.clone();
    let id = signal.create_group(key, "Other", &[FIRST_ACCOUNT, ALEX]);
    let database = crew
        .receiving
        .base
        .layout()
        .data_folder()
        .join("sig-comm.db");
    let waiting_list = Collection::PendingSenders.stored_code();
    alter(
        &database,
        &format!(
            "CREATE TRIGGER refused BEFORE INSERT ON records WHEN NEW.collection = {waiting_list} \
             BEGIN SELECT RAISE(ABORT, 'injected'); END"
        ),
    );
    let hello = Written::text("elsewhere").in_group(key, 0);
    let hello = crew.receiving.alex.writes_in_group(&hello);
    let handed_over = signal.delivered();
    signal.send(&hello);
    wait_until("the message to be tried", || {
        signal.delivered() > handed_over
    });
    std::thread::sleep(Duration::from_millis(500));

    crew.receiving.stop();
    alter(&database, "DROP TRIGGER refused");
    crew.receiving.restart();

    wait_until("the group to be noted", || {
        let waiting = crew.pending().groups;
        waiting.iter().any(|group| group.group_id == id.to_string())
    });
}

/// A message is kept only for an app that listens when it arrives.
fn leave_for_agent(crew: &mut Crew, text: &str) {
    let _listener = crew.agent();
    crew.alex_writes(text);
}

#[test]
fn ends_the_replay_only_after_a_message_that_waits_for_its_group() {
    let mut crew = Crew::trusted();
    leave_for_agent(&mut crew, "kept");
    // After a restart Signal has to be asked again, and it takes a while to answer.
    let signal = crew.receiving.signal.clone();
    signal.delay_group_lookups(Duration::from_secs(1));
    crew.receiving.restart();

    assert_eq!(crew.agent().replayed(), ["kept"]);
}

#[test]
fn ends_the_replay_without_a_message_that_signal_will_not_release() {
    let mut crew = Crew::trusted();
    leave_for_agent(&mut crew, "kept");
    let signal = crew.receiving.signal.clone();
    signal.fail_group_lookups(Some(GroupFailure::Refused));
    crew.receiving.limits.replay_wait = Duration::from_millis(500);
    crew.receiving.restart();

    assert_eq!(crew.agent().replayed(), Vec::<String>::new());
}

#[test]
fn shows_every_member_and_saves_nothing_on_no() {
    let crew = Crew::waiting();

    let (client, question) = crew.asks(&Request::TrustGroup {
        group_id: crew.id.to_string(),
        alias: "crew".to_owned(),
    });

    let Answer::Confirm { details, .. } = &question else {
        panic!("nothing to confirm: {question:?}");
    };
    let check = GroupCheck::from_value(details.clone()).expect("a group");
    assert_eq!(check.title, "The crew");
    let shown: Vec<(String, Option<&str>, bool)> = check
        .members
        .iter()
        .map(|member| {
            let alias = member.alias.as_deref();
            (member.account_id.clone(), alias, member.is_this_account)
        })
        .collect();
    assert_eq!(
        shown,
        [
            (FIRST_ACCOUNT.to_string(), None, true),
            (ALEX.to_string(), Some("alex"), false),
            (SAM.to_string(), Some("sam"), false),
            (BLAKE.to_string(), None, false),
        ]
    );
    assert!(matches!(
        decide(client, &question, false),
        Answer::Refused { .. }
    ));
    assert_eq!(crew.list().groups, Vec::new());
}

#[test]
fn saves_nothing_when_the_members_change_while_they_are_shown() {
    let crew = Crew::waiting();
    let (client, question) = crew.asks(&Request::TrustGroup {
        group_id: crew.id.to_string(),
        alias: "crew".to_owned(),
    });
    let _dana = crew.receiving.signal.contact(DANA);
    crew.receiving.signal.add_to_group(crew.id, DANA);

    let answer = decide(client, &question, true);

    assert_eq!(
        refusal(answer),
        "The members changed while they were shown. Nothing was changed."
    );
    assert_eq!(crew.list().groups, Vec::new());
}

#[test]
fn refuses_what_cannot_be_trusted() {
    let crew = Crew::waiting();
    let signal = crew.receiving.signal.clone();
    let trust = |alias: &str| refusal(crew.trust(alias));
    assert_eq!(trust("alex"), "That name is already used.");

    signal.fail_next_group_lookup(GroupFailure::Unreachable);
    assert_eq!(trust("crew"), "Signal could not be reached.");
    signal.fail_next_group_lookup(GroupFailure::Refused);
    assert_eq!(trust("crew"), "Signal refused to say who is in the group.");

    let unknown = refusal(crew.accept(&Request::TrustGroup {
        group_id: "ab".repeat(32),
        alias: "other".to_owned(),
    }));
    assert_eq!(
        unknown,
        "No message from that group has arrived from a contact or your phone."
    );

    for number in 0..97 {
        signal.add_to_group(crew.id, other_member(number));
    }
    assert_eq!(trust("crew"), "The group has more than 100 members.");

    signal.end_group(crew.id);
    assert_eq!(trust("crew"), "The group has ended.");

    signal.remove_from_group(crew.id, FIRST_ACCOUNT);
    assert_eq!(trust("crew"), "This account is not a member of that group.");
    assert_eq!(crew.list().groups, Vec::new());
}

#[test]
fn trusts_a_group_of_exactly_100_members() {
    let crew = Crew::waiting();
    for number in 0..96 {
        crew.receiving
            .signal
            .add_to_group(crew.id, other_member(number));
    }

    let answer = crew.trust("crew");

    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    assert_eq!(crew.list().groups[0].member_count, 100);
}

#[test]
fn hears_nothing_of_whoever_left_the_group() {
    let mut crew = Crew::trusted();
    crew.receiving.signal.remove_from_group(crew.id, BLAKE);
    // A daemon just started asks anew before it relies on anyone.
    crew.receiving.restart();
    let mut agent = crew.agent();

    crew.blake_writes("after leaving");
    crew.alex_writes("still here");

    assert_eq!(next_of(&mut agent).text, "still here");
    assert_eq!(crew.list().groups[0].member_count, 3);
}

#[test]
fn holds_a_group_message_back_until_signal_says_who_is_in_the_group() {
    let mut crew = Crew::trusted();
    let mut agent = crew.agent();
    crew.alex_writes("waits");
    assert_eq!(next_of(&mut agent).text, "waits");
    crew.receiving
        .signal
        .fail_group_lookups(Some(GroupFailure::Unreachable));
    crew.receiving.limits.replay_wait = Duration::from_millis(500);
    crew.receiving.restart();

    // Not acknowledged, so it is owed still, and is not given while the members are unknown.
    let mut agent = crew.agent();
    assert_eq!(agent.replayed(), Vec::<String>::new());

    crew.receiving.signal.fail_group_lookups(None);
    crew.receiving.restart();
    assert_eq!(next_of(&mut crew.agent()).text, "waits");
}

#[test]
fn gives_a_member_who_is_no_contact_no_direct_chat() {
    let mut crew = Crew::trusted();
    let mut agent = crew.agent();
    let direct = crew.blake.writes(&Written::text("just to you"));
    crew.receiving.delivers(&direct);
    crew.blake_writes("to the group");

    assert_eq!(next_of(&mut agent).text, "to the group");
    let (_, Answer::Ok { result }) = crew.asks(&Request::Status {}) else {
        panic!("no status");
    };
    let totals = StatusReport::from_result(result)
        .expect("a status")
        .facts
        .totals;
    let discarded = totals
        .and_then(|totals| totals.queue)
        .expect("counts")
        .discarded;
    assert_eq!(discarded.get("not_a_contact"), Some(&1));
}

#[test]
fn hears_a_removed_contact_through_no_group() {
    let mut crew = Crew::trusted();
    let answer = crew.accept(&Request::Untrust {
        alias: "alex".to_owned(),
    });
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    let mut agent = crew.agent();
    // Not even in a session begun afresh.
    crew.receiving
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    let key = crew.receiving.alex.gives_its_group_key();
    crew.receiving.delivers(&key);

    crew.alex_writes("from someone removed");
    crew.blake_writes("from a member");

    assert_eq!(next_of(&mut agent).text, "from a member");
    // Nor was it stored, to be withheld later.
    assert_eq!(agent.health().health.waiting_events, 1);
}

#[test]
fn stops_with_the_group_once_it_is_removed() {
    let mut crew = Crew::trusted();
    let mut agent = crew.agent();
    crew.alex_writes("waits for the agent");
    assert_eq!(next_of(&mut agent).text, "waits for the agent");
    drop(agent);
    let answer = crew.accept(&Request::Untrust {
        alias: "crew".to_owned(),
    });
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");

    assert_eq!(crew.list().groups, Vec::new());
    assert_eq!(crew.agent().replayed(), Vec::<String>::new());
}

#[test]
fn closes_the_chat_of_a_group_the_account_is_no_longer_in() {
    let mut crew = Crew::trusted();
    crew.receiving
        .signal
        .remove_from_group(crew.id, FIRST_ACCOUNT);
    crew.receiving.restart();

    crew.alex_writes("to those who stayed");
    wait_until("the departure to be noted", || {
        crew.list().groups[0].has_left
    });

    assert_eq!(
        crew.health().blocked_chats.get("crew"),
        Some(&BlockedReason::LeftGroup)
    );
    assert_eq!(crew.agent().replayed(), Vec::<String>::new());
}

#[test]
fn suspends_a_member_whose_identity_changed_until_they_are_verified() {
    let mut crew = Crew::trusted();
    crew.blake_writes("as before");
    crew.blake.change_identity();
    crew.blake
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    crew.blake_gives_key();

    wait_until("the suspension", || {
        crew.list().suspended_members == [BLAKE.to_string()]
    });
    let request = Request::Verify {
        alias: BLAKE.to_string(),
    };
    let (client, question) = crew.asks(&request);
    let Answer::Confirm { details, .. } = &question else {
        panic!("nothing to confirm: {question:?}");
    };
    let check = SafetyCheck::from_value(details.clone()).expect("a check");
    assert_eq!(check.account_id, BLAKE.to_string());
    let Answer::Ok { result } = decide(client, &question, true) else {
        panic!("not verified");
    };
    assert!(Verified::from_value(result).expect("verified").has_resumed);
    assert_eq!(crew.list().suspended_members, Vec::<String>::new());
    // It makes them no contact.
    assert_eq!(crew.list().contacts.len(), 2);

    assert_eq!(
        refusal(crew.accept(&request)),
        "That account is not suspended."
    );
}

#[test]
fn verifies_a_contact_by_name_only() {
    let crew = Crew::trusted();

    let answer = crew.accept(&Request::Verify {
        alias: ALEX.to_string(),
    });

    assert_eq!(refusal(answer), "That account ID is a contact's.");
    // DANA is in no group and no list: there is nothing to verify.
    let answer = crew.accept(&Request::Verify {
        alias: DANA.to_string(),
    });
    assert_eq!(refusal(answer), "That account is not suspended.");
}

#[test]
fn takes_in_no_group_that_only_a_stranger_wrote_in() {
    let mut crew = Crew::waiting();
    let other = GroupKey::from_bytes([9; 32]);
    let id = crew
        .receiving
        .signal
        .create_group(other, "Theirs", &[FIRST_ACCOUNT, BLAKE]);

    let key = crew.blake.gives_its_group_key();
    crew.receiving.delivers(&key);
    let envelope = crew
        .blake
        .writes_in_group(&Written::text("join us").in_group(other, 0));
    crew.receiving.delivers(&envelope);

    let waiting = crew.pending().groups;
    assert!(
        waiting.iter().all(|group| group.group_id != id.to_string()),
        "{waiting:?}"
    );
}

#[test]
fn gives_what_was_held_back_even_if_the_connection_ends_while_signal_is_asked() {
    let mut crew = Crew::trusted();
    let mut agent = crew.agent();
    crew.alex_writes("waits");
    assert_eq!(next_of(&mut agent).text, "waits");
    let signal = crew.receiving.signal.clone();
    signal.delay_group_lookups(Duration::from_secs(2));
    let asked = signal.group_lookups();
    crew.receiving.restart();

    // Owed still, and held back until Signal has said who is in the group.
    let mut agent = crew.agent();
    wait_until("Signal to be asked", || signal.group_lookups() > asked);
    signal.drop_connection();
    signal.delay_group_lookups(Duration::ZERO);

    assert_eq!(next_of(&mut agent).text, "waits");
}

#[test]
fn asks_a_member_to_send_again_what_was_written_with_a_key_it_never_got() {
    let mut crew = Crew::waiting();
    assert!(matches!(crew.trust("crew"), Answer::Ok { .. }));
    // Made, and lost on the way.
    let _lost = crew.blake.gives_its_group_key();

    crew.blake_writes("cannot be read");

    wait_until("the request to send again", || {
        !crew.blake.asked_again().is_empty()
    });
}

#[test]
fn delivers_nothing_that_was_encrypted_for_a_group_and_names_none() {
    let mut crew = Crew::trusted();
    let mut agent = crew.agent();
    let unnamed = crew.blake.writes_in_group(&Written::text("which group?"));
    crew.receiving.delivers(&unnamed);

    crew.blake_writes("this group");

    assert_eq!(next_of(&mut agent).text, "this group");
}

#[test]
fn reads_nothing_from_a_member_until_signal_says_that_they_still_are_one() {
    let mut crew = Crew::trusted();
    let signal = crew.receiving.signal.clone();
    signal.fail_group_lookups(Some(GroupFailure::Unreachable));
    crew.receiving.restart();
    let (taken, asked) = (signal.acknowledged(), signal.group_lookups());
    // A direct message, which would be taken and counted if it were read.
    let direct = crew.blake.writes(&Written::text("just to you"));

    signal.send(&direct);

    wait_until("Signal to be asked", || signal.group_lookups() > asked);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(signal.acknowledged(), taken);
}

#[test]
fn delivers_nothing_from_a_group_whose_messages_disappear() {
    let mut crew = Crew::trusted();
    crew.receiving.signal.set_group_timer(crew.id, 60);
    // A daemon just started asks anew, and so learns of the timer.
    crew.receiving.restart();
    let mut agent = crew.agent();

    crew.alex_writes("would vanish");

    assert_eq!(
        agent.health().health.discarded.get("disappearing"),
        Some(&1)
    );
}

#[test]
fn takes_no_answer_older_than_the_last_for_who_is_in_a_group() {
    let mut crew = Crew::trusted();
    let signal = crew.receiving.signal.clone();
    signal.remove_from_group(crew.id, SAM);
    // A command of the administrator has Signal asked, and the answer saved.
    let _shown = crew.asks(&Request::ConfirmGroup {
        alias: "crew".to_owned(),
    });
    // An answer from before sam left, as a replayed one would be.
    let id = signal.create_group(KEY, "The crew", &[FIRST_ACCOUNT, ALEX, SAM, BLAKE]);
    assert_eq!(id, crew.id, "the same group, not another");
    crew.receiving.restart();
    let asked = signal.group_lookups();
    let mut agent = crew.agent();

    let stale = crew
        .receiving
        .sam
        .writes_in_group(&in_crew("after leaving"));
    signal.send(&stale);
    wait_until("Signal to be asked", || signal.group_lookups() > asked);
    std::thread::sleep(Duration::from_millis(200));
    // What comes next has the held message looked at again first.
    let direct = crew.receiving.alex.writes(&Written::text("direct"));
    crew.receiving.delivers(&direct);

    assert_eq!(next_of(&mut agent).text, "direct");
}

#[test]
fn goes_on_delivering_newcomers_included_while_sending_is_paused() {
    let mut crew = Crew::trusted();
    let mut dana = crew.receiving.signal.contact(DANA);
    crew.receiving.signal.add_to_group(crew.id, DANA);
    dana.start_session(FIRST_ACCOUNT, OurIdentity::Account);
    // A daemon just started asks anew, and so learns of the newcomer.
    crew.receiving.restart();
    let mut agent = crew.agent();
    crew.alex_writes("still heard");
    assert_eq!(next_of(&mut agent).text, "still heard");
    assert!(crew.list().groups[0].is_paused);

    let key = dana.gives_its_group_key();
    crew.receiving.delivers(&key);
    let hello = dana.writes_in_group(&Written::text("newly here").in_group(KEY, 1));
    crew.receiving.delivers(&hello);

    assert_eq!(next_of(&mut agent).text, "newly here");
}

#[test]
fn learns_of_a_group_from_what_the_accounts_own_phone_wrote_in_it() {
    let receiving = Receiving::start(WITH_CREW);
    let signal = receiving.signal.clone();
    let id = signal.create_group(KEY, "The crew", &[FIRST_ACCOUNT, ALEX]);
    let mut phone = signal.own_phone(FIRST_ACCOUNT);
    phone.start_session(FIRST_ACCOUNT, OurIdentity::Account);

    let copy = phone.seals(|sent| sent_by_phone(ALEX, &in_crew("from my phone"), sent));
    receiving.delivers(&copy);

    let request = Request::Pending {};
    let (_, Answer::Ok { result }) = asks(&receiving.base, &receiving.host, &request) else {
        panic!("no list");
    };
    let waiting = PendingList::from_value(result).expect("a list").groups;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].group_id, id.to_string());
    assert!(receiving.discarded().is_empty(), "the owner's own words");
}

#[test]
fn shows_what_the_owner_wrote_in_an_approved_group_as_theirs() {
    let mut crew = Crew::trusted();
    crew.phone
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    let mut agent = crew.agent();
    let written = in_crew("from my phone");

    let copy = crew
        .phone
        .seals(|sent| odd_copy_by_phone(Odd::Unaddressed, ALEX, &written, sent));
    crew.receiving.delivers(&copy);

    let message = next_of(&mut agent);
    assert_eq!(message.text, "from my phone");
    assert_eq!(message.chat_kind, ChatKind::Group);
    assert_eq!(message.chat, "crew");
    assert_eq!(message.chat_id, crew.id.to_string());
    assert_eq!(message.sender_id, FIRST_ACCOUNT.to_string());
    assert_eq!(message.sender_alias, None);
    assert!(message.is_own);
}

#[test]
fn counts_a_members_group_and_direct_messages_against_one_limit() {
    let mut crew = Crew::trusted();
    let settings = format!("sender_messages_per_minute = 3\n{WITH_CREW}");
    crew.receiving.base.write_settings(&settings);
    crew.reload();
    let mut agent = crew.agent();
    let direct = crew.receiving.alex.writes(&Written::text("one"));
    crew.receiving.delivers(&direct);
    for text in ["two", "three", "four"] {
        crew.alex_writes(text);
    }
    crew.blake_writes("another sender");

    for text in ["one", "two", "three", "another sender"] {
        assert_eq!(next_of(&mut agent).text, text);
    }
    assert_eq!(
        agent.health().health.discarded.get("rate_limited"),
        Some(&1)
    );
}

#[test]
fn asks_about_a_group_once_however_much_strangers_write() {
    let mut crew = Crew::trusted();
    let signal = crew.receiving.signal.clone();
    // Without an answer to rely on, only the pause keeps a stranger from having Signal asked.
    signal.fail_group_lookups(Some(GroupFailure::Refused));
    crew.receiving.restart();
    let asked = signal.group_lookups();

    for number in 0..10 {
        let stranger = signal.contact(AccountId::from_bytes([200 + number; 16]));
        crew.receiving.delivers(&stranger.first_message());
    }

    wait_until("Signal to be asked", || signal.group_lookups() > asked);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(signal.group_lookups(), asked + 1);
}

#[test]
fn verifies_no_member_whose_identity_changed_again_while_it_was_shown() {
    let mut crew = Crew::trusted();
    crew.blake_writes("as before");
    crew.blake.change_identity();
    crew.blake
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    crew.blake_gives_key();
    wait_until("the suspension", || {
        crew.list().suspended_members == [BLAKE.to_string()]
    });
    let (client, question) = crew.asks(&Request::Verify {
        alias: BLAKE.to_string(),
    });
    crew.blake.change_identity();

    let answer = decide(client, &question, true);

    assert_eq!(
        refusal(answer),
        "The identity changed while it was shown. Nothing was changed."
    );
    assert_eq!(crew.list().suspended_members, [BLAKE.to_string()]);
}

#[test]
fn neither_reads_nor_asks_anyone_who_was_removed() {
    // Blake's key never arrived, so what blake writes to the group cannot be read.
    let mut crew = Crew::waiting();
    assert!(matches!(crew.trust("crew"), Answer::Ok { .. }));
    let answer = crew.accept(&Request::Untrust {
        alias: "alex".to_owned(),
    });
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    let _lost = crew.blake.gives_its_group_key();

    let damaged = crew
        .receiving
        .alex
        .writes_damaged(&Written::text("garbled"));
    crew.receiving.delivers(&damaged);
    crew.blake_writes("cannot be read either");

    wait_until("the member to be asked", || {
        !crew.blake.asked_again().is_empty()
    });
    assert_eq!(crew.receiving.alex.asked_again().len(), 0);
    let (_, Answer::Ok { result }) = crew.asks(&Request::Status {}) else {
        panic!("no status");
    };
    let totals = StatusReport::from_result(result)
        .expect("a status")
        .facts
        .totals;
    let discarded = totals
        .and_then(|totals| totals.queue)
        .expect("counts")
        .discarded;
    // Refused unread: had it been decrypted, it would count as unreadable.
    assert_eq!(discarded.get("withdrawn"), Some(&1));
    assert_eq!(discarded.get("unreadable"), Some(&1));
}
