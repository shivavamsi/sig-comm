//! What the state decides about trust: what the administrator may see and change, and when a
//! contact is suspended.

use sig_comm_contract::trust::{
    AudienceCheck, ContactEntry, ContactList, GroupCheck, GroupEntry, MemberEntry, PendingEntry,
    PendingGroupEntry, PendingList,
};
use sig_comm_core::account::RecordKind;
use sig_comm_core::audience::Audience;
use sig_comm_core::group::{
    Group, GroupId, GroupKey, GroupRefusal, Membership, may_rely_on, may_trust_group,
};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::name::Name;
use sig_comm_core::phone_number::PhoneNumber;
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::signal_service::GroupFailure;
use sig_comm_core::trust::{
    ApprovalId, ApprovalRefusal, Contact, Identity, Standing, may_approve, may_rename, standing,
};
use sig_comm_core::withdrawal::Withdrawn;
use sig_comm_platform::random::random_bytes;
use sig_comm_signal::identity::public_identity;
use sig_comm_store::{LinkRecord, Store, StoreError};
use tokio::sync::oneshot;

use super::groups::Asker;
use super::{DaemonState, Operation};
use crate::log_files::record;
use crate::settings_file;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustDenial {
    Blocked(BlockReason),
    Refused(ApprovalRefusal),
    Group(GroupRefusal),
    UnknownName,
    /// The account ID is a contact's, who is verified by their name.
    IsContact(Name),
    NotSuspended,
    /// Someone in the group is under a suspension. The name or account ID to verify them by.
    MemberSuspended(String),
    /// The settings file gives this app the chat under the old name and not the new one.
    NamedInSettings(Name),
    /// The link or the contact is no longer what was shown.
    Changed,
    Full,
    /// The data could not be read or written.
    Unavailable,
}

/// Someone about whose identity the administrator is to decide.
#[derive(Debug, Clone, Copy)]
pub struct Subject {
    pub link: LinkNumber,
    pub account: AccountId,
    pub ours: AccountId,
    pub our_identity: Identity,
    pub is_suspended: bool,
}

/// A contact whose identity is to be verified.
#[derive(Debug, Clone, Copy)]
pub struct Verification {
    pub subject: Subject,
    pub approval: ApprovalId,
}

/// A group about which the administrator is to decide.
#[derive(Debug, Clone)]
pub struct GroupProposal {
    pub link: LinkNumber,
    pub ours: AccountId,
    pub group: GroupId,
    pub key: GroupKey,
    pub name: Name,
}

type Reply<Done> = oneshot::Sender<Result<Done, TrustDenial>>;

#[derive(Debug)]
pub enum TrustCommand {
    ProposeApproval(AccountId, Name, Reply<Subject>),
    ProposeInspection(AccountId, Reply<(Subject, Option<PhoneNumber>)>),
    /// Approves what was proposed, with the identity that was shown.
    Approve(Subject, Name, Identity, Reply<ContactEntry>),
    ProposeVerification(Name, Reply<Verification>),
    /// Signal gives this identity for a contact now, and a change suspends them. The reply is
    /// whether they are suspended.
    Judge(Subject, Identity, Reply<bool>),
    Verify(Verification, Identity, Reply<()>),
    Untrust(Name, Reply<Withdrawn>),
    /// The contact's name, and the one it is to have.
    Rename(Name, Name, Reply<()>),
    Pending(Reply<PendingList>),
    List(Reply<ContactList>),
    ProposeGroup(GroupId, Name, Reply<GroupProposal>),
    /// The approved group of this name, to approve its members anew.
    ProposeConfirmation(Name, Reply<GroupProposal>),
    /// Asks Signal who is in the group. The asker is answered once it has said.
    AskGroup(GroupId, GroupKey, Asker),
    /// What to show of these members, with the title the group gives itself.
    ShowGroup(GroupProposal, Membership, String, Reply<GroupCheck>),
    /// Approves the group with the members that were shown.
    ApproveGroup(GroupProposal, Membership, Reply<GroupEntry>),
    ShowAudience(GroupProposal, Membership, Reply<AudienceCheck>),
    ConfirmAudience(GroupProposal, Membership, Reply<GroupEntry>),
    ProposeMemberVerification(AccountId, Reply<Subject>),
    VerifyMember(Subject, Identity, Reply<()>),
}

/// A suspension that is in force although it could not be saved.
#[derive(Debug, Clone, Copy)]
pub(super) struct Denial {
    ours: AccountId,
    contact: AccountId,
    seen: Identity,
}

fn unavailable(_cause: StoreError) -> TrustDenial {
    TrustDenial::Unavailable
}

fn refusal(error: StoreError) -> TrustDenial {
    match error {
        StoreError::Full | StoreError::LimitReached(_) => TrustDenial::Full,
        _ => TrustDenial::Unavailable,
    }
}

fn contact_named(store: &Store, link: LinkNumber, name: &Name) -> Result<Contact, TrustDenial> {
    store
        .contacts(link)
        .map_err(unavailable)?
        .into_iter()
        .find(|contact| contact.name == *name)
        .ok_or(TrustDenial::UnknownName)
}

fn group_named(store: &Store, link: LinkNumber, name: &Name) -> Result<Group, TrustDenial> {
    store
        .groups(link)
        .map_err(unavailable)?
        .into_iter()
        .find(|group| group.name == *name)
        .ok_or(TrustDenial::UnknownName)
}

fn group_names(store: &Store, link: LinkNumber) -> Result<Vec<Name>, TrustDenial> {
    let groups = store.groups(link).map_err(unavailable)?;
    Ok(groups.into_iter().map(|group| group.name).collect())
}

fn group_entry(group: &Group) -> GroupEntry {
    GroupEntry {
        alias: group.name.to_string(),
        group_id: group.id.to_string(),
        member_count: u64::try_from(group.membership.members.len()).unwrap_or(u64::MAX),
        is_paused: group.audience.is_paused,
        has_left: group.has_left,
    }
}

fn our_identity(store: &Store, link: LinkNumber) -> Result<Identity, TrustDenial> {
    store
        .protocol_record(link, RecordKind::AccountIdentity, 0)
        .map_err(unavailable)?
        .and_then(|record| public_identity(&record))
        .ok_or(TrustDenial::Unavailable)
}

impl DaemonState {
    pub(super) fn handle_trust(&mut self, command: TrustCommand) {
        // A reply that nobody waits for any more is dropped.
        match command {
            TrustCommand::ProposeApproval(account, name, reply) => {
                let _nobody_waits = reply.send(self.propose_approval(account, &name));
            }
            TrustCommand::ProposeInspection(account, reply) => {
                let _nobody_waits = reply.send(self.propose_inspection(account));
            }
            TrustCommand::Approve(subject, name, identity, reply) => {
                let _nobody_waits = reply.send(self.approve(subject, name, identity));
            }
            TrustCommand::ProposeVerification(name, reply) => {
                let _nobody_waits = reply.send(self.propose_verification(&name));
            }
            TrustCommand::Judge(subject, identity, reply) => {
                let _nobody_waits = reply.send(self.judge(subject, identity));
            }
            TrustCommand::Verify(verification, identity, reply) => {
                let _nobody_waits = reply.send(self.verify(verification, identity));
            }
            TrustCommand::Untrust(name, reply) => {
                let outcome = self.untrust(&name);
                // Before the answer, so that no app can use the chat once removal is reported.
                self.prune_routes();
                let _nobody_waits = reply.send(outcome);
            }
            TrustCommand::Rename(name, new_name, reply) => {
                let _nobody_waits = reply.send(self.rename(&name, new_name));
            }
            TrustCommand::Pending(reply) => {
                let _nobody_waits = reply.send(self.pending_list());
            }
            TrustCommand::List(reply) => {
                let _nobody_waits = reply.send(self.contact_list());
            }
            TrustCommand::ProposeGroup(group, name, reply) => {
                let _nobody_waits = reply.send(self.propose_group(group, name));
            }
            TrustCommand::ProposeConfirmation(name, reply) => {
                let _nobody_waits = reply.send(self.propose_confirmation(&name));
            }
            TrustCommand::AskGroup(group, key, asker) => {
                match self.memberships.asked_to_wait(self.clock.now()) {
                    Some(left) => {
                        let _nobody_waits = asker.send(Err(GroupFailure::DelayRequested(left)));
                    }
                    None => self.memberships.ask(group, key, asker),
                }
            }
            TrustCommand::ShowGroup(proposal, membership, title, reply) => {
                let _nobody_waits = reply.send(self.group_check(&proposal, &membership, title));
            }
            TrustCommand::ApproveGroup(proposal, membership, reply) => {
                let _nobody_waits = reply.send(self.approve_group(&proposal, membership));
            }
            TrustCommand::ShowAudience(proposal, membership, reply) => {
                let _nobody_waits = reply.send(self.audience_check(&proposal, &membership));
            }
            TrustCommand::ConfirmAudience(proposal, membership, reply) => {
                let _nobody_waits = reply.send(self.confirm_audience(&proposal, membership));
            }
            TrustCommand::ProposeMemberVerification(account, reply) => {
                let _nobody_waits = reply.send(self.propose_member_verification(account));
            }
            TrustCommand::VerifyMember(subject, identity, reply) => {
                let _nobody_waits = reply.send(self.verify_member(subject, identity));
            }
        }
    }

    /// Suspends a contact, and reports whether that could be saved.
    pub(super) fn deny(&mut self, ours: AccountId, contact: AccountId, seen: Identity) -> bool {
        self.unsaved_denials
            .retain(|denial| (denial.ours, denial.contact) != (ours, contact));
        self.unsaved_denials.push(Denial {
            ours,
            contact,
            seen,
        });
        self.save_denials();
        let is_saved = self.unsaved_denials.is_empty();
        if !is_saved {
            record(LogEvent::Blocked(BlockReason::DenialUnsaved.code()));
        }
        is_saved
    }

    pub(super) fn save_denials(&mut self) {
        let now = self.clock.now();
        let Operation::Running {
            store,
            link: Some(active),
            ..
        } = &mut self.operation
        else {
            return;
        };
        let link = active.number;
        self.unsaved_denials.retain(|denial| {
            let saved = store.suspend(link, denial.ours, denial.contact, denial.seen, now);
            if saved.is_ok() {
                record(LogEvent::ContactSuspended);
            }
            saved.is_err()
        });
    }

    /// Whether a suspension of `contact` has yet to be saved, so that the data does not show it.
    pub(super) fn is_denial_unsaved(&self, ours: AccountId, contact: AccountId) -> bool {
        self.unsaved_denials
            .iter()
            .any(|denial| (denial.ours, denial.contact) == (ours, contact))
    }

    fn is_suspended(&self, ours: AccountId, contact: AccountId) -> Result<bool, TrustDenial> {
        Ok(self.is_denial_unsaved(ours, contact)
            || self
                .data()?
                .is_suspended(ours, contact)
                .map_err(unavailable)?)
    }

    fn data(&self) -> Result<&Store, TrustDenial> {
        match &self.operation {
            Operation::Running { store, .. } => Ok(store),
            Operation::Blocked(reason) => Err(TrustDenial::Blocked(reason.clone())),
        }
    }

    fn linked(&self) -> Result<(&Store, &LinkRecord), TrustDenial> {
        match &self.operation {
            Operation::Running {
                store,
                link: Some(link),
                ..
            } => Ok((store, link)),
            Operation::Running { link: None, .. } => {
                Err(TrustDenial::Blocked(BlockReason::NotLinked))
            }
            Operation::Blocked(reason) => Err(TrustDenial::Blocked(reason.clone())),
        }
    }

    /// The link that was shown must still be the one in force.
    fn still_linked(&self, shown: LinkNumber) -> Result<(), TrustDenial> {
        let (_, link) = self.linked()?;
        (link.number == shown)
            .then_some(())
            .ok_or(TrustDenial::Changed)
    }

    fn subject(&self, account: AccountId) -> Result<Subject, TrustDenial> {
        let (store, link) = self.linked()?;
        let ours = link.credentials.account;
        Ok(Subject {
            link: link.number,
            account,
            ours,
            our_identity: our_identity(store, link.number)?,
            is_suspended: self.is_suspended(ours, account)?,
        })
    }

    fn check_approval(&self, account: AccountId, name: &Name) -> Result<(), TrustDenial> {
        let (store, link) = self.linked()?;
        let contacts = store.contacts(link.number).map_err(unavailable)?;
        let groups = group_names(store, link.number)?;
        let waiting = store.pending_senders(link.number).map_err(unavailable)?;
        let is_pending = waiting.iter().any(|entry| entry.account == account);
        may_approve(&contacts, &groups, is_pending, name).map_err(TrustDenial::Refused)
    }

    fn propose_approval(&self, account: AccountId, name: &Name) -> Result<Subject, TrustDenial> {
        self.check_approval(account, name)?;
        self.subject(account)
    }

    /// Whom a safety number may be shown of, to someone who has not decided to trust them, and
    /// the number they last wrote with.
    fn propose_inspection(
        &self,
        account: AccountId,
    ) -> Result<(Subject, Option<PhoneNumber>), TrustDenial> {
        let (store, link) = self.linked()?;
        let waiting = store.pending_senders(link.number).map_err(unavailable)?;
        let entry = waiting.into_iter().find(|entry| entry.account == account);
        let Some(entry) = entry else {
            return Err(TrustDenial::Refused(ApprovalRefusal::NotPending));
        };
        Ok((self.subject(account)?, entry.phone_number))
    }

    fn approve(
        &mut self,
        subject: Subject,
        name: Name,
        identity: Identity,
    ) -> Result<ContactEntry, TrustDenial> {
        self.still_linked(subject.link)?;
        self.check_approval(subject.account, &name)?;
        let is_suspended = self.is_suspended(subject.ours, subject.account)?;
        let approval = random_bytes().map_err(|_cause| TrustDenial::Unavailable)?;
        let contact = Contact {
            approval: ApprovalId::from_bytes(approval),
            account: subject.account,
            name,
            identity,
        };
        let Operation::Running { store, .. } = &mut self.operation else {
            return Err(TrustDenial::Unavailable);
        };
        store.approve(subject.link, &contact).map_err(refusal)?;
        record(LogEvent::ContactApproved);
        Ok(ContactEntry {
            alias: contact.name.to_string(),
            account_id: contact.account.to_string(),
            is_suspended,
            is_this_account: contact.account == subject.ours,
        })
    }

    fn propose_verification(&self, name: &Name) -> Result<Verification, TrustDenial> {
        let (store, link) = self.linked()?;
        let contact = contact_named(store, link.number, name)?;
        Ok(Verification {
            subject: self.subject(contact.account)?,
            approval: contact.approval,
        })
    }

    fn contact_shown(&self, link: LinkNumber, account: AccountId) -> Result<Contact, TrustDenial> {
        self.still_linked(link)?;
        self.data()?
            .contact(link, account)
            .map_err(unavailable)?
            .ok_or(TrustDenial::Changed)
    }

    fn judge(&mut self, subject: Subject, identity: Identity) -> Result<bool, TrustDenial> {
        let contact = self.contact_shown(subject.link, subject.account)?;
        let is_suspended = self.is_suspended(subject.ours, subject.account)?;
        match standing(&contact, is_suspended, Some(identity)) {
            Standing::Trusted => Ok(false),
            Standing::Suspended => Ok(true),
            Standing::Changed(seen) => {
                if self.deny(subject.ours, subject.account, seen) {
                    Ok(true)
                } else {
                    Err(TrustDenial::Blocked(BlockReason::DenialUnsaved))
                }
            }
        }
    }

    fn verify(
        &mut self,
        verification: Verification,
        identity: Identity,
    ) -> Result<(), TrustDenial> {
        let now = self.clock.now();
        let Subject {
            link,
            account,
            ours,
            ..
        } = verification.subject;
        let contact = self.contact_shown(link, account)?;
        if contact.approval != verification.approval {
            return Err(TrustDenial::Changed);
        }
        let Operation::Running { store, .. } = &mut self.operation else {
            return Err(TrustDenial::Unavailable);
        };
        let verified = Contact {
            identity,
            ..contact
        };
        store.verify(link, ours, &verified, now).map_err(refusal)?;
        self.unsaved_denials
            .retain(|denial| (denial.ours, denial.contact) != (ours, account));
        record(LogEvent::ContactVerified);
        // The room this made may be what another denial was waiting for.
        self.save_denials();
        Ok(())
    }

    /// Removes the contact or the group of this name.
    fn untrust(&mut self, name: &Name) -> Result<Withdrawn, TrustDenial> {
        let now = self.clock.now();
        let (store, link) = self.linked()?;
        let number = link.number;
        let ours = link.credentials.account;
        let contact = match contact_named(store, number, name) {
            Ok(contact) => Some(contact.account),
            Err(TrustDenial::UnknownName) => None,
            Err(denial) => return Err(denial),
        };
        let group = match contact {
            Some(_) => None,
            None => Some(group_named(store, number, name)?.id),
        };
        let Operation::Running { store, .. } = &mut self.operation else {
            return Err(TrustDenial::Unavailable);
        };
        let withdrawn = if let Some(account) = contact {
            let withdrawn = store
                .remove_contact(number, ours, account, now)
                .map_err(refusal)?;
            record(LogEvent::ContactRemoved);
            withdrawn
        } else {
            let group = group.ok_or(TrustDenial::UnknownName)?;
            let withdrawn = store.remove_group(number, group, now).map_err(refusal)?;
            self.memberships.forget(group);
            record(LogEvent::GroupRemoved);
            withdrawn
        };
        self.awaited_by_change.extend(&withdrawn.awaited);
        Ok(withdrawn)
    }

    /// Only the name changes: the approval, the identity, the sessions and each app's chats go by
    /// the account.
    fn rename(&mut self, name: &Name, new_name: Name) -> Result<(), TrustDenial> {
        let (store, link) = self.linked()?;
        let number = link.number;
        let contacts = store.contacts(number).map_err(unavailable)?;
        let groups = group_names(store, number)?;
        let contact =
            may_rename(&contacts, &groups, name, &new_name).map_err(TrustDenial::Refused)?;
        self.check_settings_allow(name, &new_name)?;
        let Operation::Running { store, .. } = &mut self.operation else {
            return Err(TrustDenial::Unavailable);
        };
        let renamed = Contact {
            name: new_name,
            ..contact.clone()
        };
        // A contact is on no waiting list, so this saves the new name and nothing else.
        store.approve(number, &renamed).map_err(refusal)?;
        record(LogEvent::ContactRenamed);
        Ok(())
    }

    /// A start reads the file again, and takes a chat from an app that names no contact or group
    /// for it. So an app with the old name needs the new one next to it before a name changes.
    fn check_settings_allow(&self, name: &Name, new_name: &Name) -> Result<(), TrustDenial> {
        let settings = settings_file::load(&self.layout.settings_file(), self.host.as_ref())
            .map_err(TrustDenial::Blocked)?;
        let mut apps = settings.apps().iter();
        apps.find(|app| app.chats().contains(name) && !app.chats().contains(new_name))
            .map_or(Ok(()), |app| {
                Err(TrustDenial::NamedInSettings(app.name().clone()))
            })
    }

    /// A group waits to be approved, or is approved already and is approved again.
    fn propose_group(&self, id: GroupId, name: Name) -> Result<GroupProposal, TrustDenial> {
        let (store, link) = self.linked()?;
        let number = link.number;
        let contacts = store.contacts(number).map_err(unavailable)?;
        let groups = store.groups(number).map_err(unavailable)?;
        let approved = groups.iter().find(|group| group.id == id);
        let waiting = store.pending_groups(number).map_err(unavailable)?;
        let key = approved.map(|group| group.key).or_else(|| {
            let entry = waiting.iter().find(|entry| entry.group == id);
            entry.map(|entry| entry.key)
        });
        may_trust_group(&contacts, &groups, id, key.is_some(), &name)
            .map_err(TrustDenial::Group)?;
        if let Some(approved) = approved.filter(|group| group.name != name) {
            self.check_settings_allow(&approved.name, &name)?;
        }
        Ok(GroupProposal {
            link: number,
            ours: link.credentials.account,
            group: id,
            key: key.ok_or(TrustDenial::Group(GroupRefusal::NotPending))?,
            name,
        })
    }

    fn propose_confirmation(&self, name: &Name) -> Result<GroupProposal, TrustDenial> {
        let (store, link) = self.linked()?;
        let group = group_named(store, link.number, name)?;
        if group.has_left {
            return Err(TrustDenial::Group(GroupRefusal::NotAMember));
        }
        Ok(GroupProposal {
            link: link.number,
            ours: link.credentials.account,
            group: group.id,
            key: group.key,
            name: group.name,
        })
    }

    /// The approved group that the proposal is about, which must still have its name.
    fn group_shown(&self, proposal: &GroupProposal) -> Result<Group, TrustDenial> {
        self.still_linked(proposal.link)?;
        self.data()?
            .group(proposal.link, proposal.group)
            .map_err(unavailable)?
            .filter(|group| group.name == proposal.name)
            .ok_or(TrustDenial::Changed)
    }

    fn members_shown(
        &self,
        proposal: &GroupProposal,
        membership: &Membership,
    ) -> Result<Vec<MemberEntry>, TrustDenial> {
        let store = self.data()?;
        let ours = proposal.ours;
        let contacts = store.contacts(proposal.link).map_err(unavailable)?;
        membership
            .members
            .iter()
            .map(|member| {
                let account = member.account;
                let contact = contacts.iter().find(|contact| contact.account == account);
                let is_revoked =
                    contact.is_none() && store.is_revoked(ours, account).map_err(unavailable)?;
                Ok(MemberEntry {
                    account_id: account.to_string(),
                    alias: contact.map(|contact| contact.name.to_string()),
                    is_this_account: account == ours,
                    is_administrator: member.is_administrator,
                    is_suspended: self.is_suspended(ours, account)?,
                    is_revoked,
                })
            })
            .collect()
    }

    fn group_check(
        &self,
        proposal: &GroupProposal,
        membership: &Membership,
        title: String,
    ) -> Result<GroupCheck, TrustDenial> {
        self.still_linked(proposal.link)?;
        may_rely_on(membership, false, proposal.ours).map_err(TrustDenial::Group)?;
        Ok(GroupCheck {
            alias: proposal.name.to_string(),
            group_id: proposal.group.to_string(),
            title,
            members: self.members_shown(proposal, membership)?,
        })
    }

    fn approve_group(
        &mut self,
        proposal: &GroupProposal,
        membership: Membership,
    ) -> Result<GroupEntry, TrustDenial> {
        self.still_linked(proposal.link)?;
        // What made it approvable may have changed while it was shown.
        self.propose_group(proposal.group, proposal.name.clone())?;
        may_rely_on(&membership, false, proposal.ours).map_err(TrustDenial::Group)?;
        let approved = self
            .data()?
            .group(proposal.link, proposal.group)
            .map_err(unavailable)?;
        let approval = match approved {
            // What waits to be sent was accepted under it.
            Some(group) => group.approval,
            None => {
                ApprovalId::from_bytes(random_bytes().map_err(|_cause| TrustDenial::Unavailable)?)
            }
        };
        self.keep_group(
            proposal.link,
            &Group {
                approval,
                id: proposal.group,
                key: proposal.key,
                name: proposal.name.clone(),
                audience: Audience::of(&membership),
                membership,
                has_left: false,
            },
        )
    }

    /// Saves a group whose members the administrator has just seen.
    fn keep_group(&mut self, link: LinkNumber, group: &Group) -> Result<GroupEntry, TrustDenial> {
        let now = self.moment();
        let Operation::Running { store, .. } = &mut self.operation else {
            return Err(TrustDenial::Unavailable);
        };
        // Signal does not go back, so what was shown may be older than what it has said since.
        let saved = store.group(link, group.id).map_err(unavailable)?;
        if saved.is_some_and(|saved| group.membership.version < saved.membership.version) {
            return Err(TrustDenial::Changed);
        }
        store.approve_group(link, group).map_err(refusal)?;
        self.memberships.approved(group.id, now);
        record(LogEvent::GroupApproved);
        // Apps may now be owed what was held back, or may write to it.
        self.delivery_changes.send_replace(());
        self.send_changes.send_replace(());
        Ok(group_entry(group))
    }

    /// What the administrator sees before messages go to a group again.
    fn audience_check(
        &self,
        proposal: &GroupProposal,
        membership: &Membership,
    ) -> Result<AudienceCheck, TrustDenial> {
        let group = self.group_shown(proposal)?;
        may_rely_on(membership, false, proposal.ours).map_err(TrustDenial::Group)?;
        let members = self.members_shown(proposal, membership)?;
        if let Some(member) = members.iter().find(|member| member.is_suspended) {
            let by = member.alias.as_ref().unwrap_or(&member.account_id);
            return Err(TrustDenial::MemberSuspended(by.clone()));
        }
        let audience = &group.audience;
        let joined: Vec<String> = membership
            .members
            .iter()
            .filter(|member| !audience.has(member.account) || member.joined_at > audience.version)
            .map(|member| member.account.to_string())
            .collect();
        let left: Vec<String> = audience
            .members
            .iter()
            .filter(|&&account| !membership.has(account))
            .map(ToString::to_string)
            .collect();
        let explained = u32::try_from(joined.len().saturating_add(left.len())).unwrap_or(u32::MAX);
        Ok(AudienceCheck {
            alias: group.name.to_string(),
            group_id: group.id.to_string(),
            members,
            has_unexplained_revision: membership.version.saturating_sub(audience.version)
                > explained,
            joined,
            left,
        })
    }

    fn confirm_audience(
        &mut self,
        proposal: &GroupProposal,
        membership: Membership,
    ) -> Result<GroupEntry, TrustDenial> {
        // Refuses whatever would not have been shown.
        self.audience_check(proposal, &membership)?;
        let group = self.group_shown(proposal)?;
        self.keep_group(
            proposal.link,
            &Group {
                audience: Audience::of(&membership),
                membership,
                has_left: false,
                ..group
            },
        )
    }

    fn propose_member_verification(&self, account: AccountId) -> Result<Subject, TrustDenial> {
        let (store, link) = self.linked()?;
        if let Some(contact) = store.contact(link.number, account).map_err(unavailable)? {
            return Err(TrustDenial::IsContact(contact.name));
        }
        let subject = self.subject(account)?;
        subject
            .is_suspended
            .then_some(subject)
            .ok_or(TrustDenial::NotSuspended)
    }

    /// Ends the suspension of a group member who is no contact. It makes them nothing more.
    fn verify_member(&mut self, subject: Subject, identity: Identity) -> Result<(), TrustDenial> {
        let now = self.clock.now();
        let current = self.propose_member_verification(subject.account)?;
        if current.link != subject.link {
            return Err(TrustDenial::Changed);
        }
        let Operation::Running { store, .. } = &mut self.operation else {
            return Err(TrustDenial::Unavailable);
        };
        store
            .verify_member(subject.link, subject.ours, subject.account, identity, now)
            .map_err(refusal)?;
        self.unsaved_denials
            .retain(|denial| (denial.ours, denial.contact) != (subject.ours, subject.account));
        record(LogEvent::ContactVerified);
        // The room this made may be what another denial was waiting for.
        self.save_denials();
        Ok(())
    }

    /// Those who wrote last come first.
    fn pending_list(&self) -> Result<PendingList, TrustDenial> {
        let store = self.data()?;
        let Ok((_, link)) = self.linked() else {
            return Ok(PendingList::default());
        };
        let mut waiting = store.pending_senders(link.number).map_err(unavailable)?;
        waiting.sort_by_key(|entry| std::cmp::Reverse(entry.recency));
        let now = self.clock.now();
        let seconds_since = |seen| now.duration_since(seen).unwrap_or_default().as_secs();
        let ours = link.credentials.account;
        let pending = waiting
            .into_iter()
            .map(|entry| PendingEntry {
                is_this_account: entry.account == ours,
                phone_number: entry.phone_number.map(|number| number.as_str().to_owned()),
                account_id: entry.account.to_string(),
                seconds_since_seen: seconds_since(entry.last_seen),
                count: entry.count,
            })
            .collect();
        let mut waiting = store.pending_groups(link.number).map_err(unavailable)?;
        waiting.sort_by_key(|entry| std::cmp::Reverse(entry.recency));
        let groups = waiting
            .into_iter()
            .map(|entry| PendingGroupEntry {
                group_id: entry.group.to_string(),
                seconds_since_seen: seconds_since(entry.last_seen),
                count: entry.count,
            })
            .collect();
        Ok(PendingList { pending, groups })
    }

    fn contact_list(&self) -> Result<ContactList, TrustDenial> {
        let store = self.data()?;
        let Ok((_, link)) = self.linked() else {
            return Ok(ContactList::default());
        };
        let ours = link.credentials.account;
        let mut known = store.contacts(link.number).map_err(unavailable)?;
        known.sort_by(|left, right| left.name.cmp(&right.name));
        let mut suspended = store.suspended_accounts(ours).map_err(unavailable)?;
        suspended.extend(
            self.unsaved_denials
                .iter()
                .filter(|denial| denial.ours == ours)
                .map(|denial| denial.contact),
        );
        let mut suspended_members: Vec<String> = suspended
            .into_iter()
            .filter(|&account| !known.iter().any(|contact| contact.account == account))
            .map(|account| account.to_string())
            .collect();
        suspended_members.sort();
        suspended_members.dedup();
        let mut groups = store.groups(link.number).map_err(unavailable)?;
        groups.sort_by(|left, right| left.name.cmp(&right.name));
        let groups = groups.iter().map(group_entry).collect();
        let contacts = known
            .into_iter()
            .map(|contact| {
                Ok(ContactEntry {
                    alias: contact.name.to_string(),
                    account_id: contact.account.to_string(),
                    is_suspended: self.is_suspended(ours, contact.account)?,
                    is_this_account: contact.account == ours,
                })
            })
            .collect::<Result<_, TrustDenial>>()?;
        Ok(ContactList {
            contacts,
            groups,
            suspended_members,
        })
    }
}
