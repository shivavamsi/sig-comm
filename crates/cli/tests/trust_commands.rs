#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use sig_comm_cli::commands::{Outcome, list, pending, reload, rename, trust, untrust, verify};
use sig_comm_contract::client::ClientError;
use sig_comm_contract::control::{Answer, Details};
use sig_comm_contract::reload::{OneAttempt, Removal, RemovedApp, Withdrawal};
use sig_comm_contract::status::{Facts, StatusReport};
use sig_comm_contract::trust::{
    ContactEntry, ContactList, GroupEntry, PendingCheck, PendingEntry, PendingList, SafetyCheck,
    Verified,
};
use support::admin::{ACCOUNT, Base, FakeTerminal, completed, converse, daemon, done};

const NUMBER: &str = "+14155550123";
const SAFETY_NUMBER: &str = "300354477692869396892869876765458257569162576843440918079131";
const GROUPED: &str =
    "30035 44776 92869 39689\n  28698 76765 45825 75691\n  62576 84344 09180 79131";

fn asking(is_suspended: bool) -> Answer {
    let check = SafetyCheck {
        alias: "alex".to_owned(),
        account_id: ACCOUNT.to_owned(),
        safety_number: Some(SAFETY_NUMBER.to_owned()),
        is_suspended,
        is_this_account: false,
    };
    Answer::Confirm {
        token: "t0ken".to_owned(),
        details: check.into_value(),
    }
}

fn contact(alias: &str, is_suspended: bool) -> ContactEntry {
    ContactEntry {
        alias: alias.to_owned(),
        account_id: ACCOUNT.to_owned(),
        is_suspended,
        is_this_account: false,
    }
}

fn verified(has_resumed: bool) -> Answer {
    let result = Verified {
        alias: "alex".to_owned(),
        safety_number: SAFETY_NUMBER.to_owned(),
        has_resumed,
    };
    done(result.into_value())
}

fn refused(outcome: Result<Outcome, ClientError>) -> String {
    match outcome {
        Ok(Outcome::Refused(text)) => text,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn shows_the_safety_number_and_trusts_only_after_yes() {
    let mut terminal = FakeTerminal::typing(&["yes"]);
    let answers = vec![asking(false), done(contact("alex", false).into_value())];

    let (outcome, received) = converse(answers, |client| {
        trust::contact(client, &mut terminal, ACCOUNT, "alex")
    });

    assert_eq!(
        received,
        [
            format!(r#"{{"command":"trust_contact","account_id":"{ACCOUNT}","alias":"alex"}}"#),
            r#"{"token":"t0ken","accepted":true}"#.to_owned(),
        ]
    );
    assert!(terminal.written.contains(ACCOUNT), "{}", terminal.written);
    assert!(terminal.written.contains(GROUPED), "{}", terminal.written);
    assert!(terminal.written.contains("Type yes"));
    let text = completed(outcome);
    assert!(text.contains("alex is trusted"), "{text}");
    assert!(!text.contains("verify"), "{text}");
}

#[test]
fn takes_anything_but_yes_as_no() {
    for typed in [&["y"][..], &["YES"], &[""], &["no"], &[]] {
        let mut terminal = FakeTerminal::typing(typed);
        let declined = Answer::Refused {
            reason: "The change was declined.".to_owned(),
            next_step: "Nothing was changed.".to_owned(),
        };

        let (outcome, received) = converse(vec![asking(false), declined], |client| {
            trust::contact(client, &mut terminal, ACCOUNT, "alex")
        });

        assert_eq!(received[1], r#"{"token":"t0ken","accepted":false}"#);
        assert!(refused(outcome).contains("declined"));
    }
}

#[test]
fn points_to_verify_when_the_new_contact_is_still_suspended() {
    let mut terminal = FakeTerminal::typing(&["yes"]);
    let answers = vec![asking(true), done(contact("alex", true).into_value())];

    let (outcome, _) = converse(answers, |client| {
        trust::contact(client, &mut terminal, ACCOUNT, "alex")
    });

    assert!(terminal.written.contains("suspended"));
    assert!(completed(outcome).contains("sudo sig-comm verify alex"));
}

#[test]
fn asks_for_trust_only_on_a_terminal() {
    for command in [true, false] {
        let mut terminal = FakeTerminal::typing(&["yes"]);
        terminal.is_interactive = false;

        let (outcome, received) = converse(vec![asking(false)], |client| {
            if command {
                trust::contact(client, &mut terminal, ACCOUNT, "alex")
            } else {
                verify::run(client, &mut terminal, "alex")
            }
        });

        assert_eq!(received, Vec::<String>::new());
        assert_eq!(terminal.written, "");
        assert!(refused(outcome).contains("terminal"));
    }
}

#[test]
fn explains_that_a_number_cannot_be_trusted_and_never_sends_it() {
    let mut terminal = FakeTerminal::typing(&[]);

    let (outcome, received) = converse(vec![ready()], |client| {
        trust::contact(client, &mut terminal, NUMBER, "alex")
    });

    // Asked only to learn that the caller may administer.
    assert_eq!(received, [r#"{"command":"status"}"#]);
    let text = completed(outcome);
    assert!(text.contains("Nothing was trusted"), "{text}");
    assert!(text.contains("write first"), "{text}");
    assert!(text.contains("sudo sig-comm pending"), "{text}");
    assert!(!text.contains("4155550123"), "{text}");
}

fn ready() -> Answer {
    StatusReport {
        ready: true,
        blocked: Vec::new(),
        warnings: Vec::new(),
        facts: Facts::default(),
    }
    .into_answer()
}

#[test]
fn refuses_a_number_in_any_other_form_with_an_example() {
    for written in [
        "4155550123",
        "0014155550123",
        "+1 415 555 0123",
        "+1-415-555-0123",
        "+1.415.555.0123",
        "+1(415)5550123",
        "+0155550123",
        "+1415555012a",
        "+\u{661}\u{664}\u{661}\u{665}",
        "+1234567890123456",
        "+",
        "alex",
    ] {
        let mut terminal = FakeTerminal::typing(&[]);
        let (outcome, received) = converse(Vec::new(), |client| {
            trust::contact(client, &mut terminal, written, "alex")
        });

        let text = refused(outcome);
        assert!(text.contains("+14155550123"), "{written}: {text}");
        assert_eq!(received, Vec::<String>::new(), "{written}");
    }
}

#[test]
fn shows_an_unchanged_identity_without_asking() {
    let mut terminal = FakeTerminal::typing(&[]);

    let (outcome, received) = converse(vec![verified(false)], |client| {
        verify::run(client, &mut terminal, "alex")
    });

    assert_eq!(received, [r#"{"command":"verify","alias":"alex"}"#]);
    let text = completed(outcome);
    assert!(text.contains("has not changed"), "{text}");
    assert!(text.contains(GROUPED), "{text}");
}

#[test]
fn resumes_a_contact_only_after_yes_to_the_new_safety_number() {
    let mut terminal = FakeTerminal::typing(&["yes"]);

    let (outcome, received) = converse(vec![asking(true), verified(true)], |client| {
        verify::run(client, &mut terminal, "alex")
    });

    assert_eq!(received[1], r#"{"token":"t0ken","accepted":true}"#);
    assert!(terminal.written.contains(GROUPED), "{}", terminal.written);
    assert!(
        terminal.written.contains("not over Signal"),
        "{}",
        terminal.written
    );
    assert!(completed(outcome).contains("alex is verified"));
}

#[test]
fn says_who_waits_and_what_to_do_about_it() {
    let waiting = |seconds_since_seen, count| PendingEntry {
        account_id: ACCOUNT.to_owned(),
        seconds_since_seen,
        count,
        is_this_account: false,
        phone_number: None,
    };
    let shared = PendingEntry {
        phone_number: Some("+14155550111".to_owned()),
        ..waiting(260_000, 9)
    };
    let answer = PendingList {
        pending: vec![waiting(5, 1), waiting(600, 3), waiting(7_200, 2), shared],
        groups: Vec::new(),
    };

    let (outcome, received) = converse(vec![done(answer.into_value())], pending::run);

    assert_eq!(received, [r#"{"command":"pending"}"#]);
    assert_eq!(
        completed(outcome),
        format!(
            "{ACCOUNT}  1 message, last 5 s ago, number not shared or unavailable\n\
             {ACCOUNT}  3 messages, last 10 min ago, number not shared or unavailable\n\
             {ACCOUNT}  2 messages, last 2 h ago, number not shared or unavailable\n\
             {ACCOUNT}  9 messages, last 3 days ago, +14155550111 (last checked message)\n\
             No names are shown, because sig-comm opens no stranger's message.\n\
             To check who one is: sudo sig-comm pending <account ID>\n\
             Next: sudo sig-comm trust contact <account ID> --as <name>\n"
        )
    );
}

#[test]
fn shows_a_waiting_senders_safety_number_and_how_to_compare_it() {
    let check = PendingCheck {
        account_id: ACCOUNT.to_owned(),
        safety_number: Some("123450".repeat(10)),
        is_this_account: false,
        phone_number: Some("+14155550111".to_owned()),
    };

    let (outcome, received) = converse(vec![done(check.into_value())], |client| {
        pending::inspect(client, ACCOUNT)
    });

    let asked = format!(r#"{{"command":"inspect_pending","account_id":"{ACCOUNT}"}}"#);
    assert_eq!(received, [asked]);
    let text = completed(outcome);
    assert!(text.starts_with(&format!(
        "Account ID: {ACCOUNT}\nNumber: +14155550111 (last checked message)\nSafety number:\n  12345 01234 "
    )));
    assert!(text.contains("View Safety Number"), "{text}");
    assert!(
        text.contains("If any digit differs, or you cannot check"),
        "{text}"
    );
    assert!(text.contains("Nothing was changed."), "{text}");
    assert!(
        text.contains(&format!("trust contact {ACCOUNT} --as <name>")),
        "{text}"
    );
}

#[test]
fn lists_only_contacts_and_marks_the_suspended() {
    let group = GroupEntry {
        alias: "crew".to_owned(),
        group_id: "A".repeat(43),
        member_count: 3,
        is_paused: false,
        has_left: false,
    };
    let answer = ContactList {
        contacts: vec![contact("alex", false), contact("sam", true)],
        groups: vec![group],
        suspended_members: vec!["9f8e7d6c-5b4a-3928-1706-f5e4d3c2b1a0".to_owned()],
    };

    let (outcome, received) = converse(vec![done(answer.into_value())], list::contacts);

    assert_eq!(received, [r#"{"command":"list"}"#]);
    assert_eq!(
        completed(outcome),
        format!(
            "alex  {ACCOUNT}\n\
             sam  {ACCOUNT}  suspended: run `sudo sig-comm verify sam`\n"
        )
    );
}

#[test]
fn says_when_there_is_nobody_to_show() {
    let nobody = PendingList {
        pending: Vec::new(),
        groups: Vec::new(),
    };
    let (outcome, _) = converse(vec![done(nobody.into_value())], pending::run);
    assert_eq!(completed(outcome), "Nobody is waiting for approval.\n");

    let none = ContactList::default().into_value();
    let (outcome, _) = converse(vec![done(none.clone())], list::contacts);
    assert_eq!(completed(outcome), "No contacts are trusted.\n");
    let (outcome, _) = converse(vec![done(none)], list::groups);
    assert_eq!(completed(outcome), "No groups are trusted.\n");
}

#[test]
fn removes_a_contact_without_asking() {
    let (outcome, received) = converse(vec![Answer::done()], |client| untrust::run(client, "alex"));

    assert_eq!(received, [r#"{"command":"untrust","alias":"alex"}"#]);
    assert_eq!(completed(outcome), "alex is no longer trusted.\n");
}

#[test]
fn renames_a_contact_and_says_what_has_to_follow() {
    let (outcome, received) = converse(vec![Answer::done()], |client| {
        rename::run(client, "alex", "alexa")
    });

    let sent = r#"{"command":"rename","alias":"alex","new_alias":"alexa"}"#;
    assert_eq!(received, [sent]);
    assert_eq!(
        completed(outcome),
        "alex is now alexa. Apps and scripts have to use the new name.\n\
         If the settings file has the old name, remove it there and run `sudo sig-comm reload`.\n"
    );
}

/// Two messages gone, two sends stopped, one of which Signal may have.
fn withdrawn() -> Details {
    Withdrawal {
        discarded_messages: 2,
        stopped_sends: 2,
        uncertain_sends: vec!["s-91c2".to_owned()],
    }
    .into_value()
}

const WITHDRAWN: &str = "Discarded 2 messages that no app had taken over.\n\
                         Stopped 2 sends.\n\
                         Signal may have taken s-91c2. It is not sent again.\n";

#[test]
fn says_what_removing_a_contact_took_back() {
    let (outcome, _) = converse(vec![done(withdrawn())], |client| {
        untrust::run(client, "alex")
    });

    let written = format!("alex is no longer trusted.\n{WITHDRAWN}");
    assert_eq!(completed(outcome), written);
}

#[test]
fn says_what_a_reload_took_back() {
    let mut terminal = FakeTerminal::typing(&[]);

    let (outcome, _) = converse(vec![done(withdrawn())], |client| {
        reload::run(client, &mut terminal)
    });

    let written = format!("Settings reloaded.\n{WITHDRAWN}");
    assert_eq!(completed(outcome), written);
}

#[test]
fn shows_control_characters_as_text() {
    let entry = ContactEntry {
        alias: "a\u{1b}[2J".to_owned(),
        account_id: "b\u{202e}c".to_owned(),
        is_suspended: false,
        is_this_account: false,
    };
    let answer = ContactList {
        contacts: vec![entry],
        ..ContactList::default()
    };

    let (outcome, _) = converse(vec![done(answer.into_value())], list::contacts);

    let text = completed(outcome);
    assert!(
        !text.contains('\u{1b}') && !text.contains('\u{202e}'),
        "{text:?}"
    );
}

#[test]
fn ends_without_an_answer_when_the_daemon_says_something_else() {
    for answer in [Answer::done(), done(Details::from("nothing known"))] {
        let (outcome, _) = converse(vec![answer.clone()], pending::run);
        assert!(
            matches!(outcome, Ok(Outcome::NoUsableAnswer)),
            "{outcome:?}"
        );
        for view in [list::contacts, list::groups] {
            let (outcome, _) = converse(vec![answer.clone()], view);
            assert!(
                matches!(outcome, Ok(Outcome::NoUsableAnswer)),
                "{outcome:?}"
            );
        }
        assert!(
            matches!(outcome, Ok(Outcome::NoUsableAnswer)),
            "{outcome:?}"
        );
    }
}

#[test]
fn runs_each_command_from_the_command_line() {
    let waiting = PendingList {
        pending: Vec::new(),
        groups: Vec::new(),
    };
    for (arguments, answer, sent, shown) in [
        (
            &["pending"][..],
            done(waiting.into_value()),
            r#"{"command":"pending"}"#,
            "Nobody is waiting",
        ),
        (
            &["list-contacts"],
            done(ContactList::default().into_value()),
            r#"{"command":"list"}"#,
            "No contacts",
        ),
        (
            &["list-groups"],
            done(ContactList::default().into_value()),
            r#"{"command":"list"}"#,
            "No groups",
        ),
        (
            &["untrust", "alex"],
            Answer::done(),
            r#"{"command":"untrust","alias":"alex"}"#,
            "no longer trusted",
        ),
        (
            &["trust", "contact", NUMBER, "--as", "alex"],
            ready(),
            r#"{"command":"status"}"#,
            "Nothing was trusted",
        ),
    ] {
        let base = Base::new();
        let served = daemon(&base.socket(), vec![answer]);
        let output = base.run(arguments);
        assert_eq!(output.status.code(), Some(0), "{arguments:?}");
        let text = String::from_utf8(output.stdout).expect("text");
        assert!(text.contains(shown), "{arguments:?}: {text}");
        assert_eq!(served.join().expect("served"), [sent]);
    }
}

#[test]
fn asks_nothing_when_output_is_not_a_terminal() {
    for arguments in [
        &["trust", "contact", ACCOUNT, "--as", "alex"][..],
        &["verify", "alex"],
    ] {
        let base = Base::new();
        let served = daemon(&base.socket(), vec![asking(false)]);
        let output = base.run(arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert_eq!(output.stdout, b"");
        assert_eq!(served.join().expect("served"), Vec::<String>::new());
    }
}

fn asking_to_remove() -> Answer {
    let app = |app: &str, waiting_events| RemovedApp {
        app: app.to_owned(),
        waiting_events,
    };
    let removal = Removal {
        apps: vec![app("agent", 2), app("terminal", 1)],
    };
    Answer::Confirm {
        token: "t0ken".to_owned(),
        details: removal.into_value(),
    }
}

#[test]
fn says_what_a_reload_would_discard_and_goes_on_only_after_yes() {
    for (typed, accepted) in [("yes", true), ("y", false)] {
        let mut terminal = FakeTerminal::typing(&[typed]);
        let answers = vec![asking_to_remove(), done(Details::Null)];

        let (outcome, received) = converse(answers, |client| reload::run(client, &mut terminal));

        assert_eq!(
            received,
            [
                r#"{"command":"reload"}"#.to_owned(),
                format!(r#"{{"token":"t0ken","accepted":{accepted}}}"#),
            ]
        );
        for line in [
            "agent: 2 waiting events",
            "terminal: 1 waiting event",
            "Type yes",
        ] {
            assert!(terminal.written.contains(line), "{}", terminal.written);
        }
        assert_eq!(completed(outcome), "Settings reloaded.\n");
    }
}

#[test]
fn asks_about_what_a_reload_discards_only_on_a_terminal() {
    let mut terminal = FakeTerminal::typing(&["yes"]);
    terminal.is_interactive = false;

    let (outcome, received) = converse(vec![asking_to_remove()], |client| {
        reload::run(client, &mut terminal)
    });

    assert!(refused(outcome).contains("terminal"));
    assert_eq!(received, [r#"{"command":"reload"}"#.to_owned()]);
}

fn asking_to_attempt() -> Answer {
    Answer::Confirm {
        token: "t0ken".to_owned(),
        details: OneAttempt {
            one_attempt: true,
            withdrawn: Withdrawal::default(),
        }
        .into_value(),
    }
}

#[test]
fn allows_one_attempt_after_a_reload_only_after_yes() {
    for (typed, accepted, said) in [
        ("yes", true, "Settings reloaded."),
        ("y", false, "Sending stays held."),
    ] {
        let mut terminal = FakeTerminal::typing(&[typed]);
        // A declined question is refused by the daemon, but the settings are reloaded all the same.
        let answer = if accepted {
            done(Details::Null)
        } else {
            Answer::Refused {
                reason: "Not confirmed.".to_owned(),
                next_step: "Run the command again.".to_owned(),
            }
        };
        let answers = vec![asking_to_attempt(), answer];

        let (outcome, received) = converse(answers, |client| reload::run(client, &mut terminal));

        assert_eq!(
            received,
            [
                r#"{"command":"reload"}"#.to_owned(),
                format!(r#"{{"token":"t0ken","accepted":{accepted}}}"#),
            ]
        );
        assert!(
            terminal.written.contains("verification"),
            "{}",
            terminal.written
        );
        assert!(completed(outcome).contains(said), "{said}");
    }
}

#[test]
fn says_that_sending_stays_held_when_nobody_can_be_asked() {
    let mut terminal = FakeTerminal::typing(&[]);
    terminal.is_interactive = false;

    let (outcome, received) = converse(vec![asking_to_attempt()], |client| {
        reload::run(client, &mut terminal)
    });

    assert!(completed(outcome).contains("Sending is held"));
    assert_eq!(received, [r#"{"command":"reload"}"#.to_owned()]);
}

#[test]
fn names_the_own_account_among_those_who_wait() {
    let own = PendingEntry {
        account_id: ACCOUNT.to_owned(),
        seconds_since_seen: 5,
        count: 1,
        is_this_account: true,
        phone_number: None,
    };
    let answer = PendingList {
        pending: vec![own],
        groups: Vec::new(),
    };

    let (outcome, _) = converse(vec![done(answer.into_value())], pending::run);

    assert_eq!(
        completed(outcome),
        format!(
            "{ACCOUNT}  your own account (Note to Self)  1 message, last 5 s ago\n\
             Next: sudo sig-comm trust contact <account ID> --as <name>\n"
        )
    );
}

#[test]
fn says_of_the_own_account_that_there_is_no_safety_number_to_compare() {
    let check = PendingCheck {
        account_id: ACCOUNT.to_owned(),
        safety_number: None,
        is_this_account: true,
        phone_number: None,
    };

    let (outcome, _) = converse(vec![done(check.into_value())], |client| {
        pending::inspect(client, ACCOUNT)
    });

    assert_eq!(
        completed(outcome),
        format!(
            "Account ID: {ACCOUNT}\n\
             This is your own account: its chat is Signal's Note to Self. There is no safety number to compare.\n\
             Nothing was changed. To trust it: sudo sig-comm trust contact {ACCOUNT} --as <name>\n"
        )
    );
}

#[test]
fn asks_to_trust_the_own_chat_without_a_safety_number() {
    let asking = Answer::Confirm {
        token: "t0ken".to_owned(),
        details: SafetyCheck {
            alias: "notes".to_owned(),
            account_id: ACCOUNT.to_owned(),
            safety_number: None,
            is_suspended: false,
            is_this_account: true,
        }
        .into_value(),
    };
    let approved = ContactEntry {
        is_this_account: true,
        ..contact("notes", false)
    };
    let mut terminal = FakeTerminal::typing(&["yes"]);

    let (outcome, _) = converse(vec![asking, done(approved.into_value())], |client| {
        trust::contact(client, &mut terminal, ACCOUNT, "notes")
    });

    assert_eq!(
        terminal.written,
        format!(
            "Account ID: {ACCOUNT}\n\
             Name:       notes\n\
             This is your own account: its chat is Signal's Note to Self. There is no safety number to compare.\n\
             Type yes to trust this account: "
        )
    );
    assert_eq!(completed(outcome), "notes is trusted.\n");
}

#[test]
fn marks_the_own_chat_in_the_contact_list() {
    let answer = ContactList {
        contacts: vec![ContactEntry {
            is_this_account: true,
            ..contact("notes", false)
        }],
        ..ContactList::default()
    };

    let (outcome, _) = converse(vec![done(answer.into_value())], list::contacts);

    assert_eq!(
        completed(outcome),
        format!("notes  {ACCOUNT}  Note to Self\n")
    );
}
