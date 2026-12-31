//! What the administrator sees of groups: the question before one is trusted or sent to again,
//! and the lists.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use sig_comm_cli::commands::{Outcome, confirm_group, list, pending, trust, verify};
use sig_comm_contract::control::Answer;
use sig_comm_contract::trust::{
    AudienceCheck, ContactEntry, ContactList, GroupCheck, GroupEntry, MemberEntry,
    PendingGroupEntry, PendingList,
};
use support::admin::{ACCOUNT, Base, FakeTerminal, completed, converse, daemon, done};

const GROUP: &str = "0909090909090909090909090909090909090909090909090909090909090909";
const OTHER: &str = "2b2b3c4d-5e6f-7081-92a3-b4c5d6e7f809";

fn member(account_id: &str, alias: Option<&str>) -> MemberEntry {
    MemberEntry {
        account_id: account_id.to_owned(),
        alias: alias.map(str::to_owned),
        is_this_account: false,
        is_administrator: false,
        is_suspended: false,
        is_revoked: false,
    }
}

fn entry() -> Answer {
    let entry = GroupEntry {
        alias: "crew".to_owned(),
        group_id: GROUP.to_owned(),
        member_count: 2,
        is_paused: false,
        has_left: false,
    };
    done(entry.into_value())
}

fn asking_to_trust(title: &str, members: Vec<MemberEntry>) -> Answer {
    let check = GroupCheck {
        alias: "crew".to_owned(),
        group_id: GROUP.to_owned(),
        title: title.to_owned(),
        members,
    };
    Answer::Confirm {
        token: "t0ken".to_owned(),
        details: check.into_value(),
    }
}

#[test]
fn shows_a_group_and_every_member_and_trusts_it_only_after_yes() {
    let members = vec![
        MemberEntry {
            is_this_account: true,
            is_administrator: true,
            ..member(ACCOUNT, None)
        },
        member(OTHER, Some("alex")),
    ];
    for (typed, accepted) in [("yes", true), ("y", false)] {
        let mut terminal = FakeTerminal::typing(&[typed]);
        let answers = vec![asking_to_trust("The crew", members.clone()), entry()];

        let (outcome, received) = converse(answers, |client| {
            trust::group(client, &mut terminal, GROUP, "crew")
        });

        assert_eq!(
            received,
            [
                format!(r#"{{"command":"trust_group","group_id":"{GROUP}","alias":"crew"}}"#),
                format!(r#"{{"token":"t0ken","accepted":{accepted}}}"#),
            ]
        );
        assert_eq!(completed(outcome), "crew is trusted, with 2 members.\n");
        let shown = &terminal.written;
        for part in [GROUP, "The crew", ACCOUNT, OTHER, "alex", "this account"] {
            assert!(shown.contains(part), "{part} is not in: {shown}");
        }
        assert!(shown.contains("administrator"), "{shown}");
        assert!(!shown.contains("removed contact"), "{shown}");
    }
}

#[test]
fn marks_who_was_removed_or_suspended_and_cleans_the_title() {
    let members = vec![
        MemberEntry {
            is_revoked: true,
            ..member(ACCOUNT, None)
        },
        MemberEntry {
            is_suspended: true,
            ..member(OTHER, None)
        },
    ];
    let mut terminal = FakeTerminal::typing(&["no"]);
    let answers = vec![
        asking_to_trust("\u{1b}[2Jcrew\u{202e}", members),
        Answer::Refused {
            reason: "The change was declined.".to_owned(),
            next_step: "Nothing was changed.".to_owned(),
        },
    ];

    let (outcome, _) = converse(answers, |client| {
        trust::group(client, &mut terminal, GROUP, "crew")
    });

    assert!(matches!(outcome, Ok(Outcome::Refused(_))), "{outcome:?}");
    let shown = &terminal.written;
    assert!(
        !shown.contains('\u{1b}') && !shown.contains('\u{202e}'),
        "{shown:?}"
    );
    assert!(shown.contains("removed contact"), "{shown}");
    assert!(shown.contains("cannot reach an app"), "{shown}");
    assert!(shown.contains("suspended"), "{shown}");
}

#[test]
fn shows_what_changed_before_messages_go_to_a_group_again() {
    let check = AudienceCheck {
        alias: "crew".to_owned(),
        group_id: GROUP.to_owned(),
        members: vec![member(ACCOUNT, None), member(OTHER, Some("alex"))],
        joined: vec![OTHER.to_owned()],
        left: vec!["3c3c3c4d-5e6f-7081-92a3-b4c5d6e7f809".to_owned()],
        has_unexplained_revision: true,
    };
    let asking = Answer::Confirm {
        token: "t0ken".to_owned(),
        details: check.into_value(),
    };
    let mut terminal = FakeTerminal::typing(&["yes"]);

    let (outcome, received) = converse(vec![asking, entry()], |client| {
        confirm_group::run(client, &mut terminal, "crew")
    });

    assert_eq!(
        received,
        [
            r#"{"command":"confirm_group","alias":"crew"}"#,
            r#"{"token":"t0ken","accepted":true}"#,
        ]
    );
    let told = completed(outcome);
    assert!(told.contains("not sent again"), "{told}");
    let shown = &terminal.written;
    for part in ["Joined", "Left", "3c3c3c4d", "do not explain"] {
        assert!(shown.contains(part), "{part} is not in: {shown}");
    }
}

#[test]
fn takes_nothing_but_yes_for_the_new_audience() {
    let check = AudienceCheck {
        alias: "crew".to_owned(),
        group_id: GROUP.to_owned(),
        members: vec![member(ACCOUNT, None)],
        joined: vec![ACCOUNT.to_owned()],
        left: Vec::new(),
        has_unexplained_revision: false,
    };
    let asking = Answer::Confirm {
        token: "t0ken".to_owned(),
        details: check.into_value(),
    };
    let mut terminal = FakeTerminal::typing(&["y"]);

    let (_outcome, received) = converse(vec![asking, entry()], |client| {
        confirm_group::run(client, &mut terminal, "crew")
    });

    assert_eq!(
        received.last().map(String::as_str),
        Some(r#"{"token":"t0ken","accepted":false}"#)
    );
}

#[test]
fn says_nothing_of_changes_when_there_are_none() {
    let check = AudienceCheck {
        alias: "crew".to_owned(),
        group_id: GROUP.to_owned(),
        members: vec![member(ACCOUNT, None)],
        joined: Vec::new(),
        left: Vec::new(),
        has_unexplained_revision: false,
    };
    let asking = Answer::Confirm {
        token: "t0ken".to_owned(),
        details: check.into_value(),
    };
    let mut terminal = FakeTerminal::typing(&["yes"]);

    let _ignored = converse(vec![asking, entry()], |client| {
        confirm_group::run(client, &mut terminal, "crew")
    });

    let shown = &terminal.written;
    for part in ["Joined", "Left", "do not explain"] {
        assert!(!shown.contains(part), "{part} is in: {shown}");
    }
}

#[test]
fn lists_groups_and_suspended_members_and_those_waiting() {
    let group = |alias: &str, is_paused, has_left| GroupEntry {
        alias: alias.to_owned(),
        group_id: GROUP.to_owned(),
        member_count: 3,
        is_paused,
        has_left,
    };
    let trusted = ContactList {
        contacts: vec![ContactEntry {
            is_this_account: false,
            alias: "alex".to_owned(),
            account_id: ACCOUNT.to_owned(),
            is_suspended: true,
        }],
        groups: vec![
            group("crew", true, false),
            group("old", false, true),
            group("team", false, false),
        ],
        suspended_members: vec![OTHER.to_owned()],
    };
    let (outcome, _) = converse(vec![done(trusted.into_value())], list::groups);
    let text = completed(outcome);
    assert!(!text.contains("alex"), "{text}");
    assert!(text.contains(GROUP), "{text}");
    for part in [
        "crew",
        "3 members",
        "sudo sig-comm confirm-group crew",
        "left",
        &format!("sudo sig-comm verify {OTHER}"),
    ] {
        assert!(text.contains(part), "{part} is not in: {text}");
    }
    assert!(!text.contains("confirm-group team"), "{text}");

    let waiting = PendingList {
        pending: Vec::new(),
        groups: vec![PendingGroupEntry {
            group_id: GROUP.to_owned(),
            seconds_since_seen: 120,
            count: 4,
        }],
    };
    let (outcome, _) = converse(vec![done(waiting.into_value())], pending::run);
    assert_eq!(
        completed(outcome),
        format!(
            "group {GROUP}  4 messages, last 2 min ago\n\
             Next: sudo sig-comm trust group <group ID> --as <name>\n"
        )
    );
}

#[test]
fn shows_a_suspended_member_when_no_group_is_trusted() {
    let trusted = ContactList {
        suspended_members: vec![OTHER.to_owned()],
        ..ContactList::default()
    };
    let (outcome, _) = converse(vec![done(trusted.into_value())], list::groups);
    assert_eq!(
        completed(outcome),
        format!(
            "No groups are trusted.\n\
             {OTHER}  suspended group member: run `sudo sig-comm verify {OTHER}`\n"
        )
    );
}

#[test]
fn asks_nothing_about_groups_when_output_is_not_a_terminal() {
    for arguments in [
        &["trust", "group", GROUP, "--as", "crew"][..],
        &["confirm-group", "crew"],
    ] {
        let base = Base::new();
        let served = daemon(&base.socket(), Vec::new());
        let output = base.run(arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert_eq!(output.stdout, b"");
        assert_eq!(served.join().expect("served"), Vec::<String>::new());
    }
}

#[test]
fn refuses_a_group_id_in_any_other_form_before_asking() {
    let mut terminal = FakeTerminal::typing(&[]);
    for written in ["family", "09090909", &"AB".repeat(32)] {
        let (outcome, received) = converse(Vec::new(), |client| {
            trust::group(client, &mut terminal, written, "crew")
        });
        assert!(matches!(outcome, Ok(Outcome::Refused(_))), "{written}");
        assert_eq!(received, Vec::<String>::new(), "{written}");
    }
}

#[test]
fn verifies_a_member_by_account_id() {
    let answer = done(
        sig_comm_contract::trust::Verified {
            alias: OTHER.to_owned(),
            safety_number: "1".repeat(60),
            has_resumed: true,
        }
        .into_value(),
    );
    let mut terminal = FakeTerminal::typing(&[]);
    let (outcome, received) = converse(vec![answer], |client| {
        verify::run(client, &mut terminal, OTHER)
    });
    assert_eq!(
        received,
        [format!(r#"{{"command":"verify","alias":"{OTHER}"}}"#)]
    );
    assert_eq!(
        completed(outcome),
        format!("{OTHER} is verified and no longer suspended.\n")
    );
}
