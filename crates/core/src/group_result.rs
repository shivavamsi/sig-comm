//! One result for a send to a group, from how it went with each member.

use std::collections::BTreeMap;

use crate::link::AccountId;
use crate::send_state::{MemberAttempt, MemberCounts, PartState};

/// How far a part has got, from how far it has got with each member. A part that nobody is left
/// to receive counts as refused.
#[must_use]
pub fn part_state(members: &[MemberAttempt]) -> PartState {
    let has = |state| members.iter().any(|member| member.state == state);
    [
        PartState::Attempting,
        PartState::Uncertain,
        PartState::Waiting,
        PartState::Refused,
    ]
    .into_iter()
    .find(|&state| has(state))
    .unwrap_or(if has(PartState::Accepted) {
        PartState::Accepted
    } else {
        PartState::Refused
    })
}

/// Who the parts were for, and how many of them have every part. Someone who left before their
/// first part was never one of them.
#[must_use]
pub fn member_counts(parts: &[&[MemberAttempt]]) -> MemberCounts {
    let mut members: BTreeMap<AccountId, (bool, bool)> = BTreeMap::new();
    for member in parts.iter().copied().flatten() {
        let (is_recipient, has_all) = members.entry(member.account).or_insert((false, true));
        *is_recipient |= member.state != PartState::Skipped;
        *has_all &= member.state == PartState::Accepted;
    }
    let count = |wanted: fn(&(bool, bool)) -> bool| {
        let found = members.values().filter(|&member| wanted(member)).count();
        u16::try_from(found).unwrap_or(u16::MAX)
    };
    MemberCounts {
        accepted: count(|&(is_recipient, has_all)| is_recipient && has_all),
        total: count(|&(is_recipient, _)| is_recipient),
    }
}
