//! The one result of a send to a group, from how it went with each member.

use PartState::{Accepted, Attempting, Refused, Skipped, Uncertain, Waiting};
use sig_comm_core::group_result::{member_counts, part_state};
use sig_comm_core::link::AccountId;
use sig_comm_core::send_state::{
    FailureReason, MemberAttempt, MemberCounts, PartState, SendResult,
};

fn attempts(states: &[PartState]) -> Vec<MemberAttempt> {
    states
        .iter()
        .zip(1..)
        .map(|(&state, number)| MemberAttempt {
            account: AccountId::from_bytes([number; 16]),
            state,
        })
        .collect()
}

#[test]
fn a_part_is_as_far_as_its_members_are() {
    let cases: [(&[PartState], PartState); 8] = [
        (&[Accepted, Accepted], Accepted),
        // Departed members are left out.
        (&[Accepted, Skipped], Accepted),
        (&[Accepted, Waiting, Refused], Waiting),
        (&[Accepted, Attempting, Waiting], Attempting),
        (&[Uncertain, Waiting], Uncertain),
        (&[Accepted, Refused], Refused),
        (&[Refused, Refused], Refused),
        // Nobody is left to send it to.
        (&[Skipped, Skipped], Refused),
    ];
    for (members, state) in cases {
        assert_eq!(part_state(&attempts(members)), state, "{members:?}");
    }
}

fn counted(parts: &[&[PartState]]) -> (u16, u16) {
    let parts: Vec<Vec<MemberAttempt>> = parts.iter().map(|states| attempts(states)).collect();
    let parts: Vec<&[MemberAttempt]> = parts.iter().map(Vec::as_slice).collect();
    let MemberCounts { accepted, total } = member_counts(&parts);
    (accepted, total)
}

#[test]
fn counts_a_member_as_accepted_only_with_every_part() {
    // FR-012: three recipients and two parts, and the last answer lost.
    let lost = counted(&[
        &[Accepted, Accepted, Accepted],
        &[Accepted, Accepted, Uncertain],
    ]);
    assert_eq!(lost, (2, 3));
    assert_eq!(
        counted(&[&[Accepted, Refused], &[Waiting, Waiting]]),
        (0, 2)
    );
    // Who left before their first part is no recipient, and who left between parts is not accepted.
    assert_eq!(counted(&[&[Accepted, Skipped]]), (1, 1));
    assert_eq!(
        counted(&[&[Accepted, Accepted], &[Accepted, Skipped]]),
        (1, 2)
    );
}

#[test]
fn keeps_a_group_result_as_it_was_written() {
    let mut result = SendResult::ending(&[Accepted, Waiting], FailureReason::AudienceChanged);
    result.members = Some(MemberCounts {
        accepted: 2,
        total: 300,
    });

    assert_eq!(SendResult::from_bytes(&result.to_bytes()), Some(result));
    for reason in [
        FailureReason::AudienceChanged,
        FailureReason::PartlyAccepted,
    ] {
        let result = SendResult::ending(&[Refused], reason);
        assert_eq!(SendResult::from_bytes(&result.to_bytes()), Some(result));
    }
    assert_eq!(FailureReason::AudienceChanged.name(), "audience_changed");
    assert_eq!(FailureReason::PartlyAccepted.name(), "partly_accepted");
}
