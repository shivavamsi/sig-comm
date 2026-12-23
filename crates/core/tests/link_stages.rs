use std::time::{Duration, SystemTime};

use sig_comm_core::limits::LINK_ATTEMPT_TIME_LIMIT;
use sig_comm_core::link::{
    AccountId, LinkAttempt, LinkNumber, LinkRefusal, LinkStage, Moment, RetirementSummary,
};
use sig_comm_core::phone_number::PhoneNumber;

const NOTHING: Duration = Duration::ZERO;
const BARELY: Duration = Duration::from_millis(1);

fn at(now: Duration, awake: Duration) -> Moment {
    Moment {
        now: SystemTime::UNIX_EPOCH + Duration::from_hours(500_000) + now,
        awake,
    }
}

fn start() -> Moment {
    at(NOTHING, NOTHING)
}

fn after(elapsed: Duration) -> Moment {
    at(elapsed, elapsed)
}

fn counts(approvals: usize) -> RetirementSummary {
    RetirementSummary {
        approvals,
        waiting_events: 2,
        unfinished_sends: 1,
    }
}

fn scanned(existing: Option<RetirementSummary>) -> LinkAttempt {
    let mut attempt = LinkAttempt::begin(existing, start());
    if let Some(shown) = existing {
        attempt.accept_retirement(shown, start()).expect("accepted");
    }
    attempt.scanned(existing, start()).expect("scanned");
    attempt
}

#[test]
fn a_first_link_goes_from_the_scan_to_activation() {
    let mut attempt = LinkAttempt::begin(None, start());
    assert_eq!(attempt.stage(), LinkStage::WaitingForScan);
    attempt.scanned(None, start()).expect("scanned");
    assert_eq!(attempt.stage(), LinkStage::ConfirmingAccount);
    attempt.accept_account(None, start()).expect("confirmed");
    assert_eq!(attempt.stage(), LinkStage::Registering);
    attempt.activate(None).expect("activated");
    assert_eq!(attempt.stage(), LinkStage::Finished);
}

#[test]
fn a_relink_confirms_what_it_retires_before_showing_a_code() {
    let mut attempt = LinkAttempt::begin(Some(counts(3)), start());
    assert_eq!(attempt.stage(), LinkStage::ConfirmingRetirement);
    assert_eq!(attempt.shown(), Some(counts(3)));
    attempt
        .accept_retirement(counts(3), start())
        .expect("accepted");
    assert_eq!(attempt.stage(), LinkStage::WaitingForScan);
    // The counts may move while the phone is fetched; the account is confirmed with the new ones.
    attempt.scanned(Some(counts(4)), start()).expect("scanned");
    assert_eq!(attempt.shown(), Some(counts(4)));
    attempt
        .accept_account(Some(counts(4)), start())
        .expect("confirmed");
    attempt.activate(Some(counts(4))).expect("activated");
}

#[test]
fn refuses_every_step_out_of_order() {
    type Step = fn(&mut LinkAttempt) -> Result<(), LinkRefusal>;
    let steps: [Step; 4] = [
        |attempt| attempt.accept_retirement(counts(1), start()),
        |attempt| attempt.scanned(None, start()),
        |attempt| attempt.accept_account(None, start()),
        |attempt| attempt.activate(None),
    ];
    let waiting = || LinkAttempt::begin(None, start());
    let registering = || {
        let mut attempt = scanned(None);
        attempt.accept_account(None, start()).expect("confirmed");
        attempt
    };
    let finished = || {
        let mut attempt = registering();
        attempt.activate(None).expect("activated");
        attempt
    };
    // Each stage, with the one step it takes.
    let stages: [(&dyn Fn() -> LinkAttempt, Option<usize>); 5] = [
        (&|| LinkAttempt::begin(Some(counts(1)), start()), Some(0)),
        (&waiting, Some(1)),
        (&|| scanned(None), Some(2)),
        (&registering, Some(3)),
        (&finished, None),
    ];
    for (stage, (prepare, allowed)) in stages.into_iter().enumerate() {
        for (number, step) in steps.iter().enumerate() {
            let mut attempt = prepare();
            let before = attempt.stage();
            let outcome = step(&mut attempt);
            if Some(number) == allowed {
                assert_eq!(outcome, Ok(()), "stage {stage}, step {number}");
            } else {
                assert_eq!(
                    outcome,
                    Err(LinkRefusal::OutOfOrder),
                    "stage {stage}, step {number}"
                );
                assert_eq!(attempt.stage(), before);
            }
        }
    }
}

#[test]
fn expires_at_the_limit_however_the_time_passed() {
    let slept = at(LINK_ATTEMPT_TIME_LIMIT, NOTHING);
    let clock_set_back = at(NOTHING, LINK_ATTEMPT_TIME_LIMIT);
    for late in [after(LINK_ATTEMPT_TIME_LIMIT), slept, clock_set_back] {
        let mut attempt = LinkAttempt::begin(None, start());
        assert_eq!(attempt.scanned(None, late), Err(LinkRefusal::Expired));
        let mut attempt = LinkAttempt::begin(Some(counts(1)), start());
        assert_eq!(
            attempt.accept_retirement(counts(1), late),
            Err(LinkRefusal::Expired)
        );
        let mut attempt = scanned(None);
        assert_eq!(
            attempt.accept_account(None, late),
            Err(LinkRefusal::Expired)
        );
    }
    let just_in_time = after(LINK_ATTEMPT_TIME_LIMIT.saturating_sub(BARELY));
    let mut attempt = scanned(None);
    assert_eq!(attempt.accept_account(None, just_in_time), Ok(()));
}

#[test]
fn a_clock_set_before_the_start_neither_expires_nor_extends() {
    let mut attempt = LinkAttempt::begin(None, after(Duration::from_hours(1)));
    let set_back = at(NOTHING, Duration::from_hours(1) + BARELY);
    assert_eq!(attempt.scanned(None, set_back), Ok(()));
}

#[test]
fn an_abandoned_attempt_makes_way_for_a_new_one() {
    let almost = after(LINK_ATTEMPT_TIME_LIMIT.saturating_sub(BARELY));
    let expired = after(LINK_ATTEMPT_TIME_LIMIT);
    let waiting = LinkAttempt::begin(None, start());
    assert!(!waiting.can_be_replaced(almost));
    assert!(waiting.can_be_replaced(expired));

    // A confirmed attempt is left to finish its registration.
    let mut registering = scanned(None);
    registering.accept_account(None, almost).expect("confirmed");
    assert!(!registering.can_be_replaced(expired));
    assert!(registering.can_be_replaced(after(LINK_ATTEMPT_TIME_LIMIT * 2)));

    registering.activate(None).expect("activated");
    assert!(registering.can_be_replaced(start()));
}

#[test]
fn refuses_to_retire_what_was_not_shown() {
    let mut attempt = LinkAttempt::begin(Some(counts(3)), start());
    assert_eq!(
        attempt.accept_retirement(counts(4), start()),
        Err(LinkRefusal::CountsChanged)
    );

    let mut attempt = scanned(Some(counts(3)));
    assert_eq!(
        attempt.accept_account(Some(counts(4)), start()),
        Err(LinkRefusal::CountsChanged)
    );

    let mut attempt = scanned(Some(counts(3)));
    attempt
        .accept_account(Some(counts(3)), start())
        .expect("confirmed");
    assert_eq!(
        attempt.activate(Some(counts(4))),
        Err(LinkRefusal::CountsChanged)
    );
    assert_eq!(attempt.stage(), LinkStage::Registering);
}

#[test]
fn numbers_each_link_after_the_one_before() {
    let first = LinkNumber::following(None);
    let second = LinkNumber::following(Some(first));
    assert_eq!((first.value(), second.value()), (1, 2));
    assert_eq!(LinkNumber::saved(7).value(), 7);
    // Keys of an earlier link sort before those of a later one, whatever follows the number.
    assert!(first.key(&[0xff; 32]) < second.key(&[]));
    assert!(LinkNumber::saved(255).key(b"x") < LinkNumber::saved(256).key(b""));
    assert_eq!(first.key(b"ab").len(), 10);
}

#[test]
fn writes_and_reads_account_ids_as_uuids() {
    let written = "1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809";
    let account = AccountId::parse(written).expect("a UUID");
    assert_eq!(account.to_string(), written);
    assert_eq!(account.bytes()[0], 0x1a);
    assert_eq!(AccountId::from_bytes(*account.bytes()), account);
    for refused in [
        "",
        "1a2b3c4d5e6f708192a3b4c5d6e7f809",
        "1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f80",
        "1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f8099",
        "1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f80g",
        "1a2b3c4d+5e6f-7081-92a3-b4c5d6e7f809",
        "1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f8é",
        "PNI:1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809",
    ] {
        assert_eq!(AccountId::parse(refused), None, "{refused}");
    }
    assert!(!format!("{account:?}").contains("1a2b"));
}

#[test]
fn accepts_a_phone_number_only_with_country_code_and_digits() {
    let number = PhoneNumber::parse("+14155550123").expect("a number");
    assert_eq!(number.as_str(), "+14155550123");
    assert!(!format!("{number:?}").contains("555"));
    assert!(PhoneNumber::parse("+123456789012345").is_some());
    for refused in [
        "",
        "+",
        "14155550123",
        "+04155550123",
        "+1415555012a",
        "+1 415 555 0123",
        "+1-415-555-0123",
        "+1(415)5550123",
        "++14155550123",
        "+1415555012\u{663}",
        " +14155550123",
        "+14155550123 ",
        "+1234567890123456",
    ] {
        assert_eq!(PhoneNumber::parse(refused), None, "{refused:?}");
    }
}

#[test]
fn counts_down_on_whichever_clock_has_gone_further() {
    let attempt = LinkAttempt::begin(None, start());
    let limit = LINK_ATTEMPT_TIME_LIMIT;
    assert_eq!(attempt.remaining(start()), limit);
    let second = Duration::from_secs(1);
    assert_eq!(
        attempt.remaining(after(second)),
        limit.saturating_sub(second)
    );
    // Sleep shows only on the calendar, and a clock set back only on the other.
    assert_eq!(attempt.remaining(at(limit, second)), NOTHING);
    let almost = limit.saturating_sub(BARELY);
    assert_eq!(attempt.remaining(at(NOTHING, almost)), BARELY);
    assert_eq!(attempt.remaining(after(2 * limit)), NOTHING);
}
