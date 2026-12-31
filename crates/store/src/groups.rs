//! Approved groups, the groups waiting to be approved and what is kept of members who are no
//! contacts. Groups belong to one link. Member identities, like suspensions and revocations,
//! belong to the two accounts, and outlive links and approvals.

use std::time::{Duration, SystemTime};

use sig_comm_core::audience::Audience;
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::group::{Group, GroupId, GroupKey, Member, Membership};
use sig_comm_core::limits::Collection;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::pending::{PendingGroup, Waiting, noted};
use sig_comm_core::send_state::FailureReason;
use sig_comm_core::trust::{ApprovalId, Identity};
use sig_comm_core::withdrawal::Withdrawn;

use crate::account::milliseconds_since_1970;
use crate::protocol::{LinkChange, Reader, forget_sessions};
use crate::transaction::KeyAndValue;
use crate::trust::{senders_waiting, waiting_key};
use crate::{Purpose, Store, StoreError, Transaction};

const RECORD_VERSION: u8 = 1;
const GROUPS: Collection = Collection::Groups;
const IDENTITIES: Collection = Collection::MemberIdentities;
const REVOCATIONS: Collection = Collection::Revocations;

fn group_record(group: &Group) -> Vec<u8> {
    let name = group.name.as_str().as_bytes();
    let membership = &group.membership;
    let mut record = vec![RECORD_VERSION];
    record.extend(group.approval.bytes());
    record.extend(group.key.bytes());
    record.extend(membership.version.to_be_bytes());
    record.extend(membership.timer_seconds.to_be_bytes());
    record.push(u8::from(group.has_left));
    let audience = &group.audience;
    record.extend(audience.version.to_be_bytes());
    record.push(u8::from(audience.is_paused));
    // A group never has more members than 65,535.
    let count = u16::try_from(audience.members.len()).unwrap_or(u16::MAX);
    record.extend(count.to_be_bytes());
    for account in audience.members.iter().take(usize::from(count)) {
        record.extend(account.bytes());
    }
    record.push(u8::try_from(name.len()).unwrap_or(u8::MAX));
    record.extend(name);
    for member in &membership.members {
        record.extend(member.account.bytes());
        record.push(u8::from(member.is_administrator));
        record.extend(member.joined_at.to_be_bytes());
    }
    record
}

fn group_from(id: GroupId, value: &[u8]) -> Result<Group, StoreError> {
    let damaged = StoreError::Unavailable;
    let mut reader = Reader(value);
    if reader.take::<1>()? != [RECORD_VERSION] {
        return Err(damaged);
    }
    let approval = ApprovalId::from_bytes(reader.take()?);
    let key = GroupKey::from_bytes(reader.take()?);
    let version = reader.number()?;
    let timer_seconds = reader.number()?;
    let [has_left] = reader.take()?;
    let audience_version = reader.number()?;
    let [is_paused] = reader.take()?;
    let mut audience = Vec::new();
    for _ in 0..u16::from_be_bytes(reader.take()?) {
        audience.push(AccountId::from_bytes(reader.take()?));
    }
    let [length] = reader.take()?;
    let (name, rest) = reader
        .0
        .split_at_checked(usize::from(length))
        .ok_or(damaged)?;
    let name = std::str::from_utf8(name)
        .ok()
        .and_then(Name::parse)
        .ok_or(damaged)?;
    reader.0 = rest;
    let mut members = Vec::new();
    while !reader.0.is_empty() {
        members.push(Member {
            account: AccountId::from_bytes(reader.take()?),
            is_administrator: reader.take::<1>()? != [0],
            joined_at: reader.number()?,
        });
    }
    Ok(Group {
        approval,
        id,
        key,
        name,
        membership: Membership {
            version,
            timer_seconds,
            members,
        },
        audience: Audience {
            version: audience_version,
            members: audience,
            is_paused: is_paused != 0,
        },
        has_left: has_left != 0,
    })
}

pub(crate) fn pending_group_record(entry: &PendingGroup) -> Vec<u8> {
    [
        &[RECORD_VERSION],
        entry.recency.to_be_bytes().as_slice(),
        &milliseconds_since_1970(entry.last_seen).to_be_bytes(),
        &entry.count.to_be_bytes(),
        entry.key.bytes(),
    ]
    .concat()
}

fn pending_group_from(group: GroupId, value: &[u8]) -> Result<PendingGroup, StoreError> {
    let mut reader = Reader(value);
    if reader.take::<1>()? != [RECORD_VERSION] {
        return Err(StoreError::Unavailable);
    }
    let recency = u64::from_be_bytes(reader.take()?);
    let last_seen = Duration::from_millis(u64::from_be_bytes(reader.take()?));
    let count = u64::from_be_bytes(reader.take()?);
    Ok(PendingGroup {
        group,
        key: GroupKey::from_bytes(reader.take()?),
        last_seen: SystemTime::UNIX_EPOCH
            .checked_add(last_seen)
            .ok_or(StoreError::Unavailable)?,
        count,
        recency,
    })
}

/// The group ID that ends a key of `link`.
fn group_id_in(link: LinkNumber, key: &[u8]) -> Option<GroupId> {
    let prefix = link.key(&[]);
    Some(GroupId::from_bytes(
        key.get(prefix.len()..)?.try_into().ok()?,
    ))
}

impl Store {
    /// # Errors
    /// Fails when the data cannot be read or is not a list of groups.
    pub fn groups(&self, link: LinkNumber) -> Result<Vec<Group>, StoreError> {
        self.read(|transaction| transaction.records_with_prefix(GROUPS, &link.key(&[])))?
            .iter()
            .map(|(key, value): &KeyAndValue| {
                let id = group_id_in(link, key).ok_or(StoreError::Unavailable)?;
                group_from(id, value)
            })
            .collect()
    }

    /// # Errors
    /// Fails when the data cannot be read or is not a group.
    pub fn group(&self, link: LinkNumber, id: GroupId) -> Result<Option<Group>, StoreError> {
        let key = link.key(id.bytes());
        self.read(|transaction| transaction.record(GROUPS, &key))?
            .map(|value| group_from(id, &value))
            .transpose()
    }

    /// The approved group whose chat `chat` is.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a list of groups.
    pub fn group_in_chat(
        &self,
        link: LinkNumber,
        chat: ChatId,
    ) -> Result<Option<Group>, StoreError> {
        let groups = self.groups(link)?;
        Ok(groups.into_iter().find(|group| group.id.chat() == chat))
    }

    /// # Errors
    /// Fails when the data cannot be read or is not a list of waiting groups.
    pub fn pending_groups(&self, link: LinkNumber) -> Result<Vec<PendingGroup>, StoreError> {
        self.read(|transaction| groups_waiting(transaction, link))
    }

    /// Saves the approval and takes the group off the waiting list, in one change.
    ///
    /// # Errors
    /// Stores nothing when there is no room for it.
    pub fn approve_group(&mut self, link: LinkNumber, group: &Group) -> Result<(), StoreError> {
        let key = link.key(group.id.bytes());
        self.write(Purpose::NewWork, |transaction| {
            transaction.put_record(GROUPS, &key, &group_record(group))?;
            transaction.delete_record(Collection::PendingSenders, &key)
        })
    }

    /// Keeps what Signal answered about an approved group, and then discards what still waits from
    /// anyone who is not in it any more: everything, once the account has left. The sends to a
    /// group that may no longer be written to end with it.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn save_group(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
        group: &Group,
        now: SystemTime,
    ) -> Result<u64, StoreError> {
        let key = link.key(group.id.bytes());
        self.write(Purpose::Completion, |transaction| {
            transaction.put_record(GROUPS, &key, &group_record(group))
        })?;
        self.make_room_for_identities(link, ours)?;
        let chat = group.id.chat();
        let stopped = if group.has_left {
            Some(FailureReason::AccessRemoved)
        } else if group.membership.timer_seconds > 0 {
            Some(FailureReason::TimerActive)
        } else {
            group
                .audience
                .is_paused
                .then_some(FailureReason::AudienceChanged)
        };
        if let Some(reason) = stopped {
            self.stop_chat_sends(link, chat, reason)?;
        }
        self.withdraw_where(link, now, |entry| {
            entry.chat == chat && (group.has_left || !group.membership.has(entry.sender))
        })
    }

    /// Whether someone in the group is under a suspension while `ours` is linked.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn has_suspended_member(&self, ours: AccountId, group: &Group) -> Result<bool, StoreError> {
        Ok(self
            .suspended_accounts(ours)?
            .into_iter()
            .any(|account| group.membership.has(account)))
    }

    /// Pauses the sends to every group whose approved audience has `account`, which the
    /// administrator has to see again, and ends those that wait.
    pub(crate) fn pause_audiences_with(
        &mut self,
        link: LinkNumber,
        account: AccountId,
    ) -> Result<Withdrawn, StoreError> {
        let mut withdrawn = Withdrawn::default();
        for mut group in self.groups(link)? {
            if !group.audience.has(account) {
                continue;
            }
            group.audience.is_paused = true;
            let key = link.key(group.id.bytes());
            self.write(Purpose::Completion, |transaction| {
                transaction.put_record(GROUPS, &key, &group_record(&group))
            })?;
            let chat = group.id.chat();
            withdrawn.add(self.stop_chat_sends(link, chat, FailureReason::AudienceChanged)?);
        }
        Ok(withdrawn)
    }

    /// Ends the sends to every group that `account` is in.
    pub(crate) fn stop_sends_to_groups_with(
        &mut self,
        link: LinkNumber,
        account: AccountId,
        reason: FailureReason,
    ) -> Result<(), StoreError> {
        for group in self.groups(link)? {
            if group.membership.has(account) {
                self.stop_chat_sends(link, group.id.chat(), reason)?;
            }
        }
        Ok(())
    }

    /// Takes the approval back, with what still waits from the group and for it.
    ///
    /// # Errors
    /// Fails when the data cannot be written.
    pub fn remove_group(
        &mut self,
        link: LinkNumber,
        id: GroupId,
        now: SystemTime,
    ) -> Result<Withdrawn, StoreError> {
        let chat = id.chat();
        self.write(Purpose::Completion, |transaction| {
            transaction.delete_record(GROUPS, &link.key(id.bytes()))
        })?;
        let mut withdrawn = Withdrawn {
            discarded_messages: self.withdraw_chat(link, chat, now)?,
            ..Withdrawn::default()
        };
        withdrawn.add(self.stop_chat_sends(link, chat, FailureReason::AccessRemoved)?);
        Ok(withdrawn)
    }

    /// Discards and counts what waits in `chat`, whoever wrote it.
    pub(crate) fn withdraw_chat(
        &mut self,
        link: LinkNumber,
        chat: ChatId,
        now: SystemTime,
    ) -> Result<u64, StoreError> {
        self.withdraw_where(link, now, |entry| entry.chat == chat)
    }

    /// Identities are kept also of those who left, so that a new one shows when they return.
    /// Only when space runs short do those of accounts in no group and not suspended go.
    fn make_room_for_identities(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
    ) -> Result<(), StoreError> {
        let kept = self.read(|transaction| transaction.count_records(IDENTITIES))?;
        if kept <= IDENTITIES.limit() / 2 {
            return Ok(());
        }
        let groups = self.groups(link)?;
        let suspended = self.suspended_accounts(ours)?;
        let gone: Vec<Vec<u8>> = self
            .read(|transaction| transaction.records_with_prefix(IDENTITIES, ours.bytes()))?
            .into_iter()
            .map(|(key, _)| key)
            .filter(|key| {
                account_at_the_end(key).is_some_and(|account| {
                    !suspended.contains(&account)
                        && !groups.iter().any(|group| group.membership.has(account))
                })
            })
            .take(IDENTITIES.limit() / 4)
            .collect();
        for chunk in gone.chunks(100) {
            self.write(Purpose::Completion, |transaction| {
                chunk
                    .iter()
                    .try_for_each(|key| transaction.delete_record(IDENTITIES, key))
            })?;
        }
        Ok(())
    }

    /// Whether the administrator once took back the approval of `account` as a contact.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn is_revoked(&self, ours: AccountId, account: AccountId) -> Result<bool, StoreError> {
        self.read(|transaction| is_revoked(transaction, ours, account))
    }

    /// The identity a member who is no contact is held to.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not an identity.
    pub fn member_identity(
        &self,
        ours: AccountId,
        account: AccountId,
    ) -> Result<Option<Identity>, StoreError> {
        self.read(|transaction| member_identity(transaction, ours, account))
    }

    /// Everyone under an unresolved suspension while `ours` is linked.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn suspended_accounts(&self, ours: AccountId) -> Result<Vec<AccountId>, StoreError> {
        self.read(|transaction| {
            transaction.records_with_prefix(Collection::Suspensions, ours.bytes())
        })?
        .iter()
        .map(|(key, _)| account_at_the_end(key).ok_or(StoreError::Unavailable))
        .collect()
    }

    /// Takes the identity of a member who is no contact as verified and ends their suspension.
    ///
    /// # Errors
    /// Fails when the data cannot be written, leaving the suspension in force.
    pub fn verify_member(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
        account: AccountId,
        identity: Identity,
        now: SystemTime,
    ) -> Result<(), StoreError> {
        // What waits belongs to the identity that is no longer trusted.
        self.withdraw(link, account, now)?;
        let key = Self::suspension_key(ours, account);
        self.write(Purpose::Completion, |transaction| {
            forget_sessions(transaction, link, account)?;
            transaction.put_record(IDENTITIES, &key, identity.bytes())?;
            transaction.delete_record(Collection::Suspensions, &key)
        })
    }
}

fn account_at_the_end(key: &[u8]) -> Option<AccountId> {
    let (_, account) = key.split_last_chunk::<16>()?;
    Some(AccountId::from_bytes(*account))
}

fn is_revoked(
    transaction: &Transaction<'_>,
    ours: AccountId,
    account: AccountId,
) -> Result<bool, StoreError> {
    let key = Store::suspension_key(ours, account);
    Ok(transaction.record(REVOCATIONS, &key)?.is_some())
}

/// Notes that `account` may not speak through a group, as its approval was taken back.
pub(crate) fn revoke(
    transaction: &mut Transaction<'_>,
    ours: AccountId,
    account: AccountId,
) -> Result<(), StoreError> {
    let key = Store::suspension_key(ours, account);
    transaction.put_record(REVOCATIONS, &key, &[RECORD_VERSION])
}

fn member_identity(
    transaction: &Transaction<'_>,
    ours: AccountId,
    account: AccountId,
) -> Result<Option<Identity>, StoreError> {
    transaction
        .record(IDENTITIES, &Store::suspension_key(ours, account))?
        .map(|bytes| Identity::from_bytes(&bytes).ok_or(StoreError::Unavailable))
        .transpose()
}

pub(crate) fn groups_waiting(
    transaction: &Transaction<'_>,
    link: LinkNumber,
) -> Result<Vec<PendingGroup>, StoreError> {
    let prefix = link.key(&[]);
    transaction
        .records_with_prefix(Collection::PendingSenders, &prefix)?
        .iter()
        // Waiting senders share the collection, under keys that end with an account.
        .filter_map(|(key, value)| group_id_in(link, key).map(|id| (id, value)))
        .map(|(id, value)| pending_group_from(id, value))
        .collect()
}

fn note_group(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    group: GroupId,
    key: GroupKey,
    seen: SystemTime,
) -> Result<(), StoreError> {
    let senders = senders_waiting(transaction, link)?;
    let groups = groups_waiting(transaction, link)?;
    let change = noted(&senders, &groups, Waiting::Group(group), seen);
    let entry = PendingGroup {
        group,
        key,
        last_seen: change.last_seen,
        count: change.count,
        recency: change.recency,
    };
    if let Some(evicted) = change.evicted {
        transaction.delete_record(Collection::PendingSenders, &waiting_key(link, evicted))?;
    }
    transaction.put_record(
        Collection::PendingSenders,
        &link.key(group.bytes()),
        &pending_group_record(&entry),
    )
}

impl LinkChange<'_, '_> {
    /// Counts one more message in a group that is not approved. It is part of the change that takes
    /// the message, so that no message is taken and leaves its group unlisted.
    ///
    /// # Errors
    /// Fails when the waiting list cannot be read or written.
    pub fn note_pending_group(
        &mut self,
        group: GroupId,
        key: GroupKey,
        seen: SystemTime,
    ) -> Result<(), StoreError> {
        let outcome = note_group(self.transaction, self.link, group, key, seen);
        self.noted(outcome)
    }

    /// The approved group with this ID.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a group.
    pub fn group(&self, id: GroupId) -> Result<Option<Group>, StoreError> {
        let outcome = self
            .transaction
            .record(GROUPS, &self.link.key(id.bytes()))
            .and_then(|value| value.map(|value| group_from(id, &value)).transpose());
        self.noted(outcome)
    }

    /// # Errors
    /// Fails when the data cannot be read.
    pub fn is_revoked(&self, ours: AccountId, account: AccountId) -> Result<bool, StoreError> {
        self.noted(is_revoked(self.transaction, ours, account))
    }

    /// # Errors
    /// Fails when the data cannot be read or is not an identity.
    pub fn member_identity(
        &self,
        ours: AccountId,
        account: AccountId,
    ) -> Result<Option<Identity>, StoreError> {
        self.noted(member_identity(self.transaction, ours, account))
    }

    /// # Errors
    /// Fails when there is no room or the data cannot be written.
    pub fn save_member_identity(
        &mut self,
        ours: AccountId,
        account: AccountId,
        identity: Identity,
    ) -> Result<(), StoreError> {
        let key = Store::suspension_key(ours, account);
        let outcome = self
            .transaction
            .put_record(IDENTITIES, &key, identity.bytes());
        self.noted(outcome)
    }
}
