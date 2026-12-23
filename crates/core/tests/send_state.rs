//! How a part of a send may change, and the one result a send ends with.

use sig_comm_core::send_state::{FailureReason, PartState, SendOutcome, SendResult};

use PartState::{Accepted, Attempting, Refused, Skipped, Uncertain, Waiting};

const STATES: [PartState; 6] = [Waiting, Attempting, Accepted, Refused, Uncertain, Skipped];
const FINISHED: [PartState; 4] = [Accepted, Refused, Uncertain, Skipped];

/// Every list of `length` states, in every order and with repeats.
fn all_lists(length: u32) -> Vec<Vec<PartState>> {
    (0..length).fold(vec![Vec::new()], |lists, _| {
        lists
            .iter()
            .flat_map(|list| STATES.map(|state| [list.as_slice(), &[state]].concat()))
            .collect()
    })
}

/// The states a waiting part passes through when each wished for change is made if allowed.
fn history(wished: &[PartState]) -> Vec<PartState> {
    wished.iter().fold(vec![Waiting], |mut passed, &next| {
        if passed.last().is_some_and(|last| last.can_become(next)) {
            passed.push(next);
        }
        passed
    })
}

#[test]
fn allows_exactly_these_changes() {
    for (from, allowed) in [
        (Waiting, [Attempting, Refused, Skipped].as_slice()),
        (Attempting, &[Waiting, Accepted, Refused, Uncertain]),
        (Accepted, &[]),
        (Refused, &[]),
        (Uncertain, &[]),
        (Skipped, &[]),
    ] {
        for to in STATES {
            assert_eq!(
                from.can_become(to),
                allowed.contains(&to),
                "{from:?} to {to:?}"
            );
        }
    }
}

#[test]
fn keeps_its_promises_over_every_history_of_five_changes() {
    for wished in all_lists(5) {
        let passed = history(&wished);
        for pair in passed.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            assert!(!FINISHED.contains(&from), "{passed:?}");
            // Only what was handed to Signal can have reached it, and it is never passed over.
            if matches!(to, Accepted | Uncertain) {
                assert_eq!(from, Attempting, "{passed:?}");
            }
            if to == Skipped {
                assert_eq!(from, Waiting, "{passed:?}");
            }
        }
    }
}

#[test]
fn ends_every_send_in_one_truthful_result() {
    for length in 1..=4 {
        for parts in all_lists(length) {
            let result = SendResult::ending(&parts, FailureReason::Expired);
            let accepted = parts.iter().filter(|&&part| part == Accepted).count();
            let is_in_doubt = parts
                .iter()
                .any(|part| matches!(part, Attempting | Uncertain));
            let (outcome, reason) = if is_in_doubt {
                (SendOutcome::Unknown, Some(FailureReason::Uncertain))
            } else if accepted == parts.len() {
                (SendOutcome::Sent, None)
            } else {
                (SendOutcome::Failed, Some(FailureReason::Expired))
            };

            assert_eq!(result.outcome, outcome, "{parts:?}");
            assert_eq!(result.reason, reason, "{parts:?}");
            assert_eq!(usize::from(result.confirmed_parts), accepted, "{parts:?}");
            assert_eq!(result.total_parts, u16::try_from(length).expect("small"));
        }
    }
}

#[test]
fn never_calls_a_send_without_parts_sent() {
    let result = SendResult::ending(&[], FailureReason::Expired);

    assert_eq!(result.outcome, SendOutcome::Failed);
}

#[test]
fn keeps_a_result_and_a_state_as_they_were_written() {
    let reasons = [
        FailureReason::Expired,
        FailureReason::AccessRemoved,
        FailureReason::IdentityChanged,
        FailureReason::TimerActive,
        FailureReason::TimerUnknown,
        FailureReason::AccountNotFound,
        FailureReason::Relinked,
        FailureReason::Uncertain,
    ];
    for reason in reasons {
        for parts in all_lists(2) {
            let result = SendResult::ending(&parts, reason);
            assert_eq!(SendResult::from_bytes(&result.to_bytes()), Some(result));
        }
    }
    for state in STATES {
        assert_eq!(PartState::from_code(state.code()), Some(state));
    }
    assert_eq!(PartState::from_code(6), None);
    assert_eq!(SendResult::from_bytes(&[0; 3]), None);
    assert_eq!(SendResult::from_bytes(&[9, 0, 0, 0, 0, 0]), None);
    assert_eq!(SendResult::from_bytes(&[1, 99, 0, 0, 0, 0]), None);
}

#[test]
fn names_each_reason_as_apps_are_told_it() {
    for (reason, name) in [
        (FailureReason::Expired, "expired"),
        (FailureReason::AccessRemoved, "access_removed"),
        (FailureReason::IdentityChanged, "identity_changed"),
        (FailureReason::TimerActive, "timer_active"),
        (FailureReason::TimerUnknown, "timer_unknown"),
        (FailureReason::AccountNotFound, "account_not_found"),
        (FailureReason::Relinked, "relinked"),
        (FailureReason::Uncertain, "uncertain"),
    ] {
        assert_eq!(reason.name(), name);
    }
}
