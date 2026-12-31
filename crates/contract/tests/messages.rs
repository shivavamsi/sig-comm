use sig_comm_contract::control::{Answer, Confirmation, Request, parse, to_line};
use sig_comm_contract::lines::{LineBuffer, LineTooLong};
use sig_comm_contract::link::{LinkDetails, LinkResult, Retirement};
use sig_comm_contract::status::{Facts, Problem, StatusReport};
use sig_comm_contract::trust::{
    AudienceCheck, ContactEntry, ContactList, GroupCheck, GroupEntry, MemberEntry, PendingCheck,
    PendingEntry, PendingGroupEntry, PendingList, SafetyCheck, Verified,
};

#[test]
fn accepts_a_line_up_to_the_limit_and_refuses_a_longer_one() {
    let mut buffer = LineBuffer::with_limit(4);
    buffer.push(b"ab");
    assert_eq!(buffer.take_line(), Ok(None));
    buffer.push(b"cd\nefgh\n");
    assert_eq!(buffer.take_line(), Ok(Some(b"abcd".to_vec())));
    assert_eq!(buffer.take_line(), Ok(Some(b"efgh".to_vec())));
    assert_eq!(buffer.take_line(), Ok(None));

    for too_long in [&b"abcde\n"[..], b"abcde"] {
        let mut buffer = LineBuffer::with_limit(4);
        buffer.push(too_long);
        assert_eq!(buffer.take_line(), Err(LineTooLong));
    }
}

#[test]
fn reads_the_requests_this_version_knows() {
    let account_id = || "1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809".to_owned();
    let alias = || "alex".to_owned();
    for (line, request) in [
        (r#"{"command":"status"}"#, Request::Status {}),
        (r#"{"command":"reload"}"#, Request::Reload {}),
        (r#"{"command":"link"}"#, Request::Link {}),
        (r#"{"command":"pending"}"#, Request::Pending {}),
        (r#"{"command":"list"}"#, Request::List {}),
        (
            r#"{"command":"trust_contact","account_id":"1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809","alias":"alex"}"#,
            Request::TrustContact {
                account_id: account_id(),
                alias: alias(),
            },
        ),
        (
            r#"{"command":"untrust","alias":"alex"}"#,
            Request::Untrust { alias: alias() },
        ),
        (
            r#"{"command":"rename","alias":"alex","new_alias":"sam"}"#,
            Request::Rename {
                alias: alias(),
                new_alias: "sam".to_owned(),
            },
        ),
        (
            r#"{"alias":"alex","command":"verify"}"#,
            Request::Verify { alias: alias() },
        ),
    ] {
        assert_eq!(
            parse::<Request>(line.as_bytes()).as_ref(),
            Ok(&request),
            "{line}"
        );
        assert_eq!(parse::<Request>(&to_line(&request)), Ok(request));
    }
    assert_eq!(
        parse::<Confirmation>(br#"{"token":"ab12","accepted":true}"#),
        Ok(Confirmation {
            token: "ab12".to_owned(),
            accepted: true
        })
    );
}

#[test]
fn refuses_unknown_repeated_and_malformed_fields() {
    for line in [
        r#"{"command":"status","extra":1}"#,
        r#"{"command":"status","command":"reload"}"#,
        r#"{"command":"pending","alias":"alex"}"#,
        r#"{"command":"list","account_id":null}"#,
        r#"{"command":"untrust"}"#,
        r#"{"command":"untrust","alias":"alex","alias":"sam"}"#,
        r#"{"command":"untrust","alias":"alex","account_id":"x"}"#,
        r#"{"command":"untrust","alias":7}"#,
        r#"{"command":"trust_contact","account_id":"x"}"#,
        r#"{"command":"trust_contact","account_id":"x","alias":"a","number":"+1"}"#,
        r#"{"command":"unlink"}"#,
        r#"[{"command":"status"}]"#,
        r#"["status"]"#,
        r#""status""#,
        r#"{"command":"status"} {"command":"reload"}"#,
        "{}",
        "",
    ] {
        assert!(parse::<Request>(line.as_bytes()).is_err(), "{line}");
    }
    assert!(parse::<Confirmation>(br#"{"token":"a","accepted":true,"accepted":false}"#).is_err());
    assert!(parse::<Confirmation>(br#"["a",true]"#).is_err());
}

#[test]
fn writes_one_line_for_each_answer() {
    let refused = Answer::Refused {
        reason: "busy".to_owned(),
        next_step: "Try again.".to_owned(),
    };
    assert_eq!(
        to_line(&refused),
        b"{\"answer\":\"refused\",\"reason\":\"busy\",\"next_step\":\"Try again.\"}\n"
    );
    let report = StatusReport {
        ready: false,
        blocked: vec![Problem {
            reason: "The daemon is not linked.".to_owned(),
            next_step: "Link it.".to_owned(),
        }],
        warnings: vec!["Disk encryption is off.".to_owned()],
        facts: Facts::default(),
    };
    let line = to_line(&report);
    assert_eq!(line.split(|&byte| byte == b'\n').count(), 2);
    assert_eq!(line.last(), Some(&b'\n'));
    assert_eq!(parse::<StatusReport>(&line[..line.len() - 1]), Ok(report));
}

#[test]
fn shows_each_stage_of_linking() {
    let retirement = Retirement {
        approvals: 1,
        waiting_events: 2,
        unfinished_sends: 3,
    };
    for (details, line) in [
        (
            LinkDetails::Retirement(retirement),
            r#"{"stage":"retirement","approvals":1,"waiting_events":2,"unfinished_sends":3}"#,
        ),
        (
            LinkDetails::Scan {
                code: "sgnl://x".to_owned(),
                seconds_left: 300,
            },
            r#"{"stage":"scan","code":"sgnl://x","seconds_left":300}"#,
        ),
        (
            LinkDetails::Account {
                phone_number: "+14155550123".to_owned(),
                account_id: "1a2b".to_owned(),
                retirement: None,
            },
            r#"{"stage":"account","phone_number":"+14155550123","account_id":"1a2b","retirement":null}"#,
        ),
        (LinkDetails::Registering, r#"{"stage":"registering"}"#),
    ] {
        let value = details.clone().into_value();
        assert_eq!(
            value,
            serde_json::from_str::<serde_json::Value>(line).expect("JSON")
        );
        assert_eq!(LinkDetails::from_value(value), Ok(details));
    }
    assert!(LinkDetails::from_value(serde_json::json!({ "stage": "other" })).is_err());

    let shown = Answer::Show {
        details: LinkDetails::Registering.into_value(),
    };
    assert_eq!(
        to_line(&shown),
        b"{\"answer\":\"show\",\"details\":{\"stage\":\"registering\"}}\n"
    );

    let linked = LinkResult {
        phone_number: "+14155550123".to_owned(),
        account_id: "1a2b".to_owned(),
    };
    let value = linked.clone().into_value();
    assert_eq!(LinkResult::from_value(value), Ok(linked));
}

#[test]
#[expect(clippy::too_many_lines, reason = "one of each message, in turn")]
fn carries_what_the_trust_commands_show() {
    let entry = ContactEntry {
        alias: "alex".to_owned(),
        account_id: "an ID".to_owned(),
        is_suspended: true,
        is_this_account: false,
    };
    let group = GroupEntry {
        alias: "crew".to_owned(),
        group_id: "a group ID".to_owned(),
        member_count: 3,
        is_paused: true,
        has_left: false,
    };
    assert_eq!(
        GroupEntry::from_value(group.clone().into_value()),
        Ok(group.clone())
    );
    let contacts = ContactList {
        contacts: vec![entry],
        groups: vec![group],
        suspended_members: vec!["another ID".to_owned()],
    };
    assert_eq!(
        ContactList::from_value(contacts.clone().into_value()),
        Ok(contacts)
    );
    let pending = PendingList {
        pending: vec![PendingEntry {
            account_id: "an ID".to_owned(),
            seconds_since_seen: 5,
            count: 2,
            is_this_account: false,
            phone_number: Some("+14155550111".to_owned()),
        }],
        groups: vec![PendingGroupEntry {
            group_id: "a group ID".to_owned(),
            seconds_since_seen: 7,
            count: 1,
        }],
    };
    assert_eq!(
        PendingList::from_value(pending.clone().into_value()),
        Ok(pending)
    );
    let check = SafetyCheck {
        alias: "alex".to_owned(),
        account_id: "an ID".to_owned(),
        safety_number: Some("digits".to_owned()),
        is_suspended: false,
        is_this_account: false,
    };
    assert_eq!(
        SafetyCheck::from_value(check.clone().into_value()),
        Ok(check.clone())
    );
    // Both ends of the own chat are one account, so there is nothing to compare.
    let own = SafetyCheck {
        safety_number: None,
        is_this_account: true,
        ..check
    };
    let value = own.clone().into_value();
    assert!(value["safety_number"].is_null(), "{value}");
    assert_eq!(SafetyCheck::from_value(value), Ok(own));
    let verified = Verified {
        alias: "alex".to_owned(),
        safety_number: "digits".to_owned(),
        has_resumed: true,
    };
    assert_eq!(
        Verified::from_value(verified.clone().into_value()),
        Ok(verified)
    );
    let member = MemberEntry {
        account_id: "an ID".to_owned(),
        alias: Some("alex".to_owned()),
        is_this_account: false,
        is_administrator: true,
        is_suspended: false,
        is_revoked: true,
    };
    let check = GroupCheck {
        alias: "crew".to_owned(),
        group_id: "a group ID".to_owned(),
        title: "Crew".to_owned(),
        members: vec![member.clone()],
    };
    assert_eq!(
        GroupCheck::from_value(check.clone().into_value()),
        Ok(check)
    );
    let check = AudienceCheck {
        alias: "crew".to_owned(),
        group_id: "a group ID".to_owned(),
        members: vec![member],
        joined: vec!["an ID".to_owned()],
        left: Vec::new(),
        has_unexplained_revision: true,
    };
    assert_eq!(
        AudienceCheck::from_value(check.clone().into_value()),
        Ok(check)
    );
    for details in [serde_json::json!({}), serde_json::json!("alex")] {
        assert!(ContactList::from_value(details.clone()).is_err());
        assert!(PendingList::from_value(details.clone()).is_err());
        assert!(SafetyCheck::from_value(details.clone()).is_err());
        assert!(Verified::from_value(details).is_err());
    }
}

#[test]
fn reads_a_pending_answer_without_a_number_as_no_number() {
    let value = serde_json::json!({
        "account_id": "an ID",
        "safety_number": "digits",
        "is_this_account": false,
    });

    let check = PendingCheck::from_value(value).expect("a check");

    assert_eq!(check.phone_number, None);
}

/// Who reads a log may learn nobody's ID or number from it (Constitution V).
#[test]
fn keeps_identifiers_and_numbers_out_of_debug_output() {
    let account = "5b0c9a52-0000-4000-8000-000000000001";
    let entry = PendingEntry {
        account_id: account.to_owned(),
        seconds_since_seen: 1,
        count: 1,
        is_this_account: false,
        phone_number: Some("+14155550111".to_owned()),
    };
    let check = PendingCheck {
        account_id: account.to_owned(),
        safety_number: Some("123450".repeat(10)),
        is_this_account: false,
        phone_number: Some("+14155550111".to_owned()),
    };

    let shown = format!("{entry:?} {check:?}");

    for private in [account, "123450", "4155550111"] {
        assert!(!shown.contains(private), "{shown}");
    }
}
