//! Approved groups: who is in one, who may be heard through it and for how long Signal's word
//! for that holds.

use std::fmt::{self, Write as _};
use std::time::Duration;

use crate::audience::Audience;
use crate::chat_id::ChatId;
use crate::limits::{CONFIRMATION_LIFETIME, MAXIMUM_GROUP_MEMBERS, MAXIMUM_GROUPS};
use crate::link::{AccountId, Moment};
use crate::name::Name;
use crate::trust::{ApprovalId, Contact, Identity, Standing};

pub const GROUP_ID_BYTES: usize = 32;
pub const GROUP_KEY_BYTES: usize = 32;

/// Signal's permanent identifier of a group, which follows from the group's key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GroupId([u8; GROUP_ID_BYTES]);

impl GroupId {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; GROUP_ID_BYTES]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; GROUP_ID_BYTES] {
        &self.0
    }

    /// Accepts only the form an ID is shown in: 64 lowercase hexadecimal digits.
    #[must_use]
    pub fn as_written(text: &str) -> Option<Self> {
        let is_written = text.len() == 2 * GROUP_ID_BYTES
            && text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        if !is_written {
            return None;
        }
        let mut bytes = [0; GROUP_ID_BYTES];
        for (byte, pair) in bytes.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
            let pair = std::str::from_utf8(pair).ok()?;
            *byte = u8::from_str_radix(pair, 16).ok()?;
        }
        Some(Self(bytes))
    }

    /// What its chat is kept under.
    #[must_use]
    pub fn chat(self) -> ChatId {
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&self.0[..16]);
        ChatId::from_bytes(bytes)
    }
}

impl fmt::Display for GroupId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| {
            formatter.write_char(char::from(HEX[usize::from(byte >> 4)]))?;
            formatter.write_char(char::from(HEX[usize::from(byte & 0x0f)]))
        })
    }
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// It identifies a group, so it is not shown by accident.
impl fmt::Debug for GroupId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("GroupId(..)")
    }
}

/// The secret every member holds, with which the group is read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GroupKey([u8; GROUP_KEY_BYTES]);

impl GroupKey {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; GROUP_KEY_BYTES]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; GROUP_KEY_BYTES] {
        &self.0
    }
}

impl fmt::Debug for GroupKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("GroupKey(..)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Member {
    pub account: AccountId,
    pub is_administrator: bool,
    /// The revision of the group at which they last joined.
    pub joined_at: u32,
}

/// Who Signal says is in a group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Membership {
    /// The revision, which every change to the group raises.
    pub version: u32,
    /// Of the group's disappearing messages. Zero when messages stay.
    pub timer_seconds: u32,
    pub members: Vec<Member>,
}

impl Membership {
    #[must_use]
    pub fn member(&self, account: AccountId) -> Option<&Member> {
        self.members.iter().find(|member| member.account == account)
    }

    #[must_use]
    pub fn has(&self, account: AccountId) -> bool {
        self.member(account).is_some()
    }
}

/// A group the administrator approved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub approval: ApprovalId,
    pub id: GroupId,
    pub key: GroupKey,
    pub name: Name,
    /// As Signal last gave it.
    pub membership: Membership,
    /// Who the administrator approved to read what is sent to it.
    pub audience: Audience,
    /// Signal said the account is no member any more, or that the group has ended.
    pub has_left: bool,
}

/// Why a group cannot be approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupRefusal {
    /// No message of it has arrived from a contact or the account's own phone.
    NotPending,
    NameInUse,
    TooManyGroups,
    NotAMember,
    TooManyMembers,
    /// An administrator of the group ended it.
    Ended,
}

/// Approving a group that is already kept replaces it, so it takes neither a place nor a name.
///
/// # Errors
/// Refuses a group that does not wait, a taken name and more groups than are kept.
pub fn may_trust_group(
    contacts: &[Contact],
    groups: &[Group],
    group: GroupId,
    is_pending: bool,
    name: &Name,
) -> Result<(), GroupRefusal> {
    let others = || groups.iter().filter(|other| other.id != group);
    if !is_pending {
        Err(GroupRefusal::NotPending)
    } else if contacts.iter().any(|contact| contact.name == *name)
        || others().any(|other| other.name == *name)
    {
        Err(GroupRefusal::NameInUse)
    } else if others().count() >= MAXIMUM_GROUPS {
        Err(GroupRefusal::TooManyGroups)
    } else {
        Ok(())
    }
}

/// Whether what Signal answered lets the account `ours` act on the group.
///
/// # Errors
/// Refuses an ended group, one the account is not in and one with more members than are allowed.
pub fn may_rely_on(
    membership: &Membership,
    has_ended: bool,
    ours: AccountId,
) -> Result<(), GroupRefusal> {
    if has_ended {
        Err(GroupRefusal::Ended)
    } else if membership.members.len() > MAXIMUM_GROUP_MEMBERS {
        Err(GroupRefusal::TooManyMembers)
    } else if !membership.has(ours) {
        Err(GroupRefusal::NotAMember)
    } else {
        Ok(())
    }
}

/// What Signal was last asked about one group, and how that went. It is kept only while the
/// daemon runs, so that a restart confirms everything anew.
#[derive(Debug, Clone, Copy, Default)]
pub struct Confirmation {
    confirmed: Option<Moment>,
    asked: Option<Moment>,
    is_asking: bool,
}

impl Confirmation {
    /// Whether the members last confirmed may still be relied on.
    #[must_use]
    pub fn holds(&self, now: Moment) -> bool {
        self.confirmed
            .is_some_and(|confirmed| now.passed_since(confirmed) <= CONFIRMATION_LIFETIME)
    }

    #[must_use]
    pub fn may_ask(&self, now: Moment, pause: Duration) -> bool {
        !self.is_asking
            && self
                .asked
                .is_none_or(|asked| now.passed_since(asked) >= pause)
    }

    #[must_use]
    pub const fn is_asking(&self) -> bool {
        self.is_asking
    }

    pub fn asking(&mut self, now: Moment) {
        self.asked = Some(now);
        self.is_asking = true;
    }

    /// An answer tells how the group stood when it was asked for, or later. A question that fails
    /// ends reliance on what an earlier one was told.
    pub fn answered(&mut self, is_confirmed: bool) {
        self.is_asking = false;
        self.confirmed = self.asked.filter(|_| is_confirmed);
    }

    /// The question was never answered, so no pause starts with it.
    pub fn interrupted(&mut self) {
        self.is_asking = false;
        self.asked = None;
    }

    /// Drops all of it, after which Signal is asked before anything is relied on.
    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

/// What can be said about one sender of one group message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hearing {
    Member,
    /// Signal's word is current, and they or the account are not in the group.
    Outsider,
    /// Signal has to be asked first.
    Unconfirmed,
}

/// `revision` is the one the message was written at.
#[must_use]
pub fn hearing(
    group: &Group,
    confirmation: &Confirmation,
    sender: AccountId,
    ours: AccountId,
    revision: u32,
    now: Moment,
) -> Hearing {
    if group.has_left {
        Hearing::Outsider
    } else if !confirmation.holds(now) || revision > group.membership.version {
        Hearing::Unconfirmed
    } else if group.membership.has(ours) && group.membership.has(sender) {
        Hearing::Member
    } else {
        Hearing::Outsider
    }
}

/// Judges a member who is no contact by the identity `presented` with a message. The first one
/// seen is the one they are held to.
#[must_use]
pub fn member_standing(
    pinned: Option<Identity>,
    is_suspended: bool,
    presented: Option<Identity>,
) -> Standing {
    if is_suspended {
        return Standing::Suspended;
    }
    match (pinned, presented) {
        (Some(pinned), Some(presented)) if pinned != presented => Standing::Changed(presented),
        _ => Standing::Trusted,
    }
}
