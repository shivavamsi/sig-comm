//! Who the administrator approved to read what is sent to a group. Departures narrow the approval
//! without a question. Anything else that changed pauses it until it is given anew.

use crate::group::Membership;
use crate::link::AccountId;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Audience {
    /// The revision of the group at which it was approved, or to which departures alone have led.
    pub version: u32,
    pub members: Vec<AccountId>,
    /// Someone joined, or something changed that no departure explains.
    pub is_paused: bool,
}

impl Audience {
    /// Everyone in the group as the administrator was shown it.
    #[must_use]
    pub fn of(membership: &Membership) -> Self {
        Self {
            version: membership.version,
            members: membership
                .members
                .iter()
                .map(|member| member.account)
                .collect(),
            is_paused: false,
        }
    }

    #[must_use]
    pub fn has(&self, account: AccountId) -> bool {
        self.members.contains(&account)
    }

    /// Follows the group to what Signal now says of it.
    pub fn follow(&mut self, membership: &Membership) {
        if self.is_paused {
            return;
        }
        // A member who left and came back shows by the revision they joined at.
        let has_joined = membership
            .members
            .iter()
            .any(|member| !self.has(member.account) || member.joined_at > self.version);
        let departed = self
            .members
            .iter()
            .filter(|&&account| !membership.has(account))
            .count();
        // Each departure accounts for one revision. Any revision beyond that may hide a rejoin.
        let is_explained = membership
            .version
            .checked_sub(self.version)
            .is_some_and(|raised| usize::try_from(raised).is_ok_and(|raised| raised <= departed));
        if has_joined || !is_explained {
            self.is_paused = true;
        } else {
            self.version = membership.version;
            self.members.retain(|&account| membership.has(account));
        }
    }

    /// Who a message goes to: those approved who are still members, without the account that
    /// sends it.
    pub fn recipients<'a>(
        &'a self,
        membership: &'a Membership,
        ours: AccountId,
    ) -> impl Iterator<Item = AccountId> + 'a {
        self.members
            .iter()
            .copied()
            .filter(move |&account| account != ours && membership.has(account))
    }
}
