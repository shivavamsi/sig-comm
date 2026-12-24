//! What the state decides about trust: what the administrator may see and change, and when a
//! contact is suspended.

use sig_comm_contract::trust::{ContactEntry, ContactList, PendingEntry, PendingList};
use sig_comm_core::account::RecordKind;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::name::Name;
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::trust::{
    ApprovalId, ApprovalRefusal, Contact, Identity, Standing, may_approve, may_rename, standing,
};
use sig_comm_core::withdrawal::Withdrawn;
use sig_comm_platform::random::random_bytes;
use sig_comm_signal::identity::public_identity;
use sig_comm_store::{LinkRecord, Store, StoreError};
use tokio::sync::oneshot;

use super::{DaemonState, Operation};
use crate::log_files::record;
use crate::settings_file;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustDenial {
    Blocked(BlockReason),
    Refused(ApprovalRefusal),
    UnknownName,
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

type Reply<Done> = oneshot::Sender<Result<Done, TrustDenial>>;

#[derive(Debug)]
pub enum TrustCommand {
    ProposeApproval(AccountId, Name, Reply<Subject>),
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
        let waiting = store.pending_senders(link.number).map_err(unavailable)?;
        let is_pending = waiting.iter().any(|entry| entry.account == account);
        may_approve(&contacts, is_pending, name).map_err(TrustDenial::Refused)
    }

    fn propose_approval(&self, account: AccountId, name: &Name) -> Result<Subject, TrustDenial> {
        self.check_approval(account, name)?;
        self.subject(account)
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

    fn untrust(&mut self, name: &Name) -> Result<Withdrawn, TrustDenial> {
        let now = self.clock.now();
        let (store, link) = self.linked()?;
        let number = link.number;
        let account = contact_named(store, number, name)?.account;
        let Operation::Running { store, .. } = &mut self.operation else {
            return Err(TrustDenial::Unavailable);
        };
        let withdrawn = store
            .remove_contact(number, account, now)
            .map_err(refusal)?;
        self.awaited_by_change.extend(&withdrawn.awaited);
        record(LogEvent::ContactRemoved);
        Ok(withdrawn)
    }

    /// Only the name changes: the approval, the identity, the sessions and each app's chats go by
    /// the account.
    fn rename(&mut self, name: &Name, new_name: Name) -> Result<(), TrustDenial> {
        let (store, link) = self.linked()?;
        let number = link.number;
        let contacts = store.contacts(number).map_err(unavailable)?;
        let contact = may_rename(&contacts, name, &new_name).map_err(TrustDenial::Refused)?;
        // A start reads the file again, and takes a chat from an app that names no contact for it.
        // So an app with the old name needs the new one next to it before the name changes.
        let settings = settings_file::load(&self.layout.settings_file(), self.host.as_ref())
            .map_err(TrustDenial::Blocked)?;
        let mut apps = settings.apps().iter();
        if let Some(app) =
            apps.find(|app| app.chats().contains(name) && !app.chats().contains(&new_name))
        {
            return Err(TrustDenial::NamedInSettings(app.name().clone()));
        }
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

    /// Those who wrote last come first.
    fn pending_list(&self) -> Result<PendingList, TrustDenial> {
        let store = self.data()?;
        let Ok((_, link)) = self.linked() else {
            return Ok(PendingList {
                pending: Vec::new(),
            });
        };
        let mut waiting = store.pending_senders(link.number).map_err(unavailable)?;
        waiting.sort_by_key(|entry| std::cmp::Reverse(entry.recency));
        let now = self.clock.now();
        let pending = waiting
            .into_iter()
            .map(|entry| PendingEntry {
                account_id: entry.account.to_string(),
                seconds_since_seen: now
                    .duration_since(entry.last_seen)
                    .unwrap_or_default()
                    .as_secs(),
                count: entry.count,
            })
            .collect();
        Ok(PendingList { pending })
    }

    fn contact_list(&self) -> Result<ContactList, TrustDenial> {
        let store = self.data()?;
        let Ok((_, link)) = self.linked() else {
            return Ok(ContactList {
                contacts: Vec::new(),
            });
        };
        let ours = link.credentials.account;
        let mut known = store.contacts(link.number).map_err(unavailable)?;
        known.sort_by(|left, right| left.name.cmp(&right.name));
        let contacts = known
            .into_iter()
            .map(|contact| {
                Ok(ContactEntry {
                    alias: contact.name.to_string(),
                    account_id: contact.account.to_string(),
                    is_suspended: self.is_suspended(ours, contact.account)?,
                })
            })
            .collect::<Result<_, TrustDenial>>()?;
        Ok(ContactList { contacts })
    }
}
