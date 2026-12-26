//! The protocol records of one link, changed as part of one change of the stored data.
//!
//! A record's key is the link's number, the record's kind, and then the number of the key or the
//! account and device of the session.

use std::cell::Cell;
use std::fmt;
use std::time::{Duration, SystemTime};

use sig_comm_core::account::{DeviceId, RecordKind};
use sig_comm_core::key_supply::{KeyNumbers, UpkeepProgress};
use sig_comm_core::limits::{Collection, MAXIMUM_GROUPS};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::protocol_records::{
    KeyKind, OurIdentity, PeerDevice, ProtocolRecords, RecordKey, RecordsFailure,
};
use sig_comm_core::repair::RepairHistory;

use crate::account::milliseconds_since_1970;
use crate::{Purpose, Store, StoreError, Transaction};

const RECORD_VERSION: u8 = 1;
const RECORDS: Collection = Collection::ProtocolRecords;

const fn key_kind(identity: OurIdentity, kind: KeyKind) -> RecordKind {
    match (identity, kind) {
        (OurIdentity::Account, KeyKind::OneTime) => RecordKind::AccountOneTimeKey,
        (OurIdentity::Account, KeyKind::Signed) => RecordKind::AccountSignedPreKey,
        (OurIdentity::Account, KeyKind::OneTimePostQuantum) => {
            RecordKind::AccountOneTimePostQuantumKey
        }
        (OurIdentity::Account, KeyKind::LastResort) => RecordKind::AccountLastResortKey,
        (OurIdentity::Phone, KeyKind::OneTime) => RecordKind::PhoneOneTimeKey,
        (OurIdentity::Phone, KeyKind::Signed) => RecordKind::PhoneSignedPreKey,
        (OurIdentity::Phone, KeyKind::OneTimePostQuantum) => RecordKind::PhoneOneTimePostQuantumKey,
        (OurIdentity::Phone, KeyKind::LastResort) => RecordKind::PhoneLastResortKey,
    }
}

const fn session_kind(identity: OurIdentity) -> RecordKind {
    match identity {
        OurIdentity::Account => RecordKind::AccountSession,
        OurIdentity::Phone => RecordKind::PhoneSession,
    }
}

const fn upkeep_kind(identity: OurIdentity) -> RecordKind {
    match identity {
        OurIdentity::Account => RecordKind::AccountUpkeep,
        OurIdentity::Phone => RecordKind::PhoneUpkeep,
    }
}

fn stored_key(link: LinkNumber, kind: RecordKind, rest: &[u8]) -> Vec<u8> {
    link.key(&[&[kind.stored_code()], rest].concat())
}

pub(crate) fn record_key(link: LinkNumber, key: RecordKey) -> Vec<u8> {
    let numbered = |kind, number: u32| stored_key(link, kind, &number.to_be_bytes());
    match key {
        RecordKey::Identity(OurIdentity::Account) => numbered(RecordKind::AccountIdentity, 0),
        RecordKey::Identity(OurIdentity::Phone) => numbered(RecordKind::PhoneIdentity, 0),
        RecordKey::RegistrationId(OurIdentity::Account) => {
            numbered(RecordKind::AccountRegistrationId, 0)
        }
        RecordKey::RegistrationId(OurIdentity::Phone) => {
            numbered(RecordKind::PhoneRegistrationId, 0)
        }
        RecordKey::Key(identity, kind, number) => numbered(key_kind(identity, kind), number),
        RecordKey::SeenBaseKeys(OurIdentity::Account, number) => {
            numbered(RecordKind::AccountSeenBaseKeys, number)
        }
        RecordKey::SeenBaseKeys(OurIdentity::Phone, number) => {
            numbered(RecordKind::PhoneSeenBaseKeys, number)
        }
        RecordKey::Session(identity, peer) => {
            let rest = [peer.account.bytes().as_slice(), &[peer.device.number()]].concat();
            stored_key(link, session_kind(identity), &rest)
        }
        RecordKey::WritesToPhoneNumber(account) => {
            stored_key(link, RecordKind::WritesToPhoneNumber, account.bytes())
        }
        RecordKey::SenderKey(peer, distribution) => {
            let rest = [sender_keys_of(peer).as_slice(), &distribution].concat();
            stored_key(link, RecordKind::SenderKey, &rest)
        }
    }
}

fn sender_keys_of(peer: PeerDevice) -> Vec<u8> {
    [peer.account.bytes().as_slice(), &[peer.device.number()]].concat()
}

/// Removes every session with `account`, under either of our identities, and what it writes to
/// groups with.
pub(crate) fn forget_sessions(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    account: AccountId,
) -> Result<(), StoreError> {
    let kinds = OurIdentity::ALL
        .into_iter()
        .map(session_kind)
        .chain([RecordKind::SenderKey]);
    for kind in kinds {
        let prefix = stored_key(link, kind, account.bytes());
        for (key, _) in transaction.records_with_prefix(RECORDS, &prefix)? {
            transaction.delete_record(RECORDS, &key)?;
        }
    }
    Ok(())
}

fn upkeep_bytes(progress: &UpkeepProgress) -> Vec<u8> {
    let mut bytes = vec![RECORD_VERSION];
    for time in [progress.last_done, progress.signed_made] {
        bytes.extend(milliseconds_since_1970(time).to_be_bytes());
    }
    for number in [
        progress.last_one_time,
        progress.last_post_quantum,
        progress.last_signed,
    ] {
        bytes.extend(number.to_be_bytes());
    }
    if let Some(pending) = &progress.pending {
        for numbers in [&pending.one_time, &pending.one_time_post_quantum] {
            let count = u32::try_from(numbers.len()).unwrap_or(u32::MAX);
            bytes.extend(count.to_be_bytes());
            bytes.extend(numbers.iter().flat_map(|number| number.to_be_bytes()));
        }
        // Key numbers start at 1, so 0 stands for none.
        for number in [pending.signed, pending.last_resort] {
            bytes.extend(number.unwrap_or(0).to_be_bytes());
        }
    }
    bytes
}

/// Reads fixed-size numbers off the front of a record.
pub(crate) struct Reader<'record>(pub(crate) &'record [u8]);

impl Reader<'_> {
    pub(crate) fn take<const COUNT: usize>(&mut self) -> Result<[u8; COUNT], StoreError> {
        let (taken, rest) = self.0.split_first_chunk().ok_or(StoreError::Unavailable)?;
        self.0 = rest;
        Ok(*taken)
    }

    pub(crate) fn number(&mut self) -> Result<u32, StoreError> {
        Ok(u32::from_be_bytes(self.take()?))
    }

    pub(crate) fn time(&mut self) -> Result<SystemTime, StoreError> {
        let milliseconds = u64::from_be_bytes(self.take()?);
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_millis(milliseconds))
            .ok_or(StoreError::Unavailable)
    }

    fn numbers(&mut self) -> Result<Vec<u32>, StoreError> {
        let count = self.number()?;
        (0..count).map(|_| self.number()).collect()
    }
}

fn upkeep_from(bytes: &[u8]) -> Result<UpkeepProgress, StoreError> {
    let mut reader = Reader(bytes);
    if reader.take::<1>()? != [RECORD_VERSION] {
        return Err(StoreError::Unavailable);
    }
    let last_done = reader.time()?;
    let signed_made = reader.time()?;
    let last_one_time = reader.number()?;
    let last_post_quantum = reader.number()?;
    let last_signed = reader.number()?;
    let pending = if reader.0.is_empty() {
        None
    } else {
        let one_time = reader.numbers()?;
        let one_time_post_quantum = reader.numbers()?;
        let signed = Some(reader.number()?).filter(|&number| number != 0);
        let last_resort = Some(reader.number()?).filter(|&number| number != 0);
        Some(KeyNumbers {
            one_time,
            one_time_post_quantum,
            signed,
            last_resort,
        })
    };
    if !reader.0.is_empty() {
        return Err(StoreError::Unavailable);
    }
    Ok(UpkeepProgress {
        last_done,
        signed_made,
        pending,
        last_one_time,
        last_post_quantum,
        last_signed,
    })
}

fn repair_bytes(history: &RepairHistory) -> Vec<u8> {
    let entries = history.made().iter().flat_map(|&(device, at)| {
        let milliseconds = milliseconds_since_1970(at).to_be_bytes();
        std::iter::once(device.number()).chain(milliseconds)
    });
    std::iter::once(RECORD_VERSION).chain(entries).collect()
}

fn repairs_from(bytes: &[u8]) -> Result<RepairHistory, StoreError> {
    let mut reader = Reader(bytes);
    if reader.take::<1>()? != [RECORD_VERSION] {
        return Err(StoreError::Unavailable);
    }
    let mut made = Vec::new();
    while !reader.0.is_empty() {
        let [device] = reader.take()?;
        let device = DeviceId::new(device).ok_or(StoreError::Unavailable)?;
        made.push((device, reader.time()?));
    }
    Ok(RepairHistory::of(made))
}

/// The records of one link while one change is open. When any of them cannot be read or written
/// the whole change is dropped.
pub struct LinkChange<'change, 'store> {
    pub(crate) transaction: &'change mut Transaction<'store>,
    pub(crate) link: LinkNumber,
    failure: Cell<Option<StoreError>>,
}

/// It shows nothing of the data.
impl fmt::Debug for LinkChange<'_, '_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("LinkChange").finish_non_exhaustive()
    }
}

impl LinkChange<'_, '_> {
    pub(crate) fn noted<T>(&self, outcome: Result<T, StoreError>) -> Result<T, StoreError> {
        if let Err(failure) = &outcome {
            self.failure.set(Some(*failure));
        }
        outcome
    }

    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        self.noted(self.transaction.record(RECORDS, key))
    }

    /// A device chooses its distribution IDs, so only so many of one device are kept. Past that,
    /// all of them go: the device is asked again for what it still uses.
    fn make_room_for_sender_key(&mut self, peer: PeerDevice, new: &[u8]) -> Result<(), StoreError> {
        let prefix = stored_key(self.link, RecordKind::SenderKey, &sender_keys_of(peer));
        let held = self.noted(self.transaction.records_with_prefix(RECORDS, &prefix))?;
        if held.len() < MAXIMUM_GROUPS || held.iter().any(|(key, _)| key == new) {
            return Ok(());
        }
        for (key, _) in held {
            let outcome = self.transaction.delete_record(RECORDS, &key);
            self.noted(outcome)?;
        }
        Ok(())
    }

    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        let outcome = self.transaction.put_record(RECORDS, key, value);
        self.noted(outcome)
    }

    /// What follows each record key that starts with `prefix`.
    fn endings(&self, prefix: &[u8]) -> Result<Vec<Vec<u8>>, StoreError> {
        let records = self.noted(self.transaction.records_with_prefix(RECORDS, prefix))?;
        Ok(records
            .into_iter()
            .filter_map(|(key, _)| key.get(prefix.len()..).map(<[u8]>::to_vec))
            .collect())
    }

    /// # Errors
    /// Fails when the data cannot be read or is not such a record.
    pub fn upkeep(&self, identity: OurIdentity) -> Result<Option<UpkeepProgress>, StoreError> {
        let key = stored_key(self.link, upkeep_kind(identity), &[]);
        let Some(bytes) = self.get(&key)? else {
            return Ok(None);
        };
        self.noted(upkeep_from(&bytes)).map(Some)
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_upkeep(
        &mut self,
        identity: OurIdentity,
        progress: &UpkeepProgress,
    ) -> Result<(), StoreError> {
        let key = stored_key(self.link, upkeep_kind(identity), &[]);
        self.put(&key, &upkeep_bytes(progress))
    }

    /// # Errors
    /// Fails when the data cannot be read or is not such a record.
    pub fn repair_history(&self, account: AccountId) -> Result<RepairHistory, StoreError> {
        let key = stored_key(self.link, RecordKind::RepairHistory, account.bytes());
        match self.get(&key)? {
            Some(bytes) => self.noted(repairs_from(&bytes)),
            None => Ok(RepairHistory::default()),
        }
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_repair_history(
        &mut self,
        account: AccountId,
        history: &RepairHistory,
    ) -> Result<(), StoreError> {
        let key = stored_key(self.link, RecordKind::RepairHistory, account.bytes());
        self.put(&key, &repair_bytes(history))
    }
}

impl ProtocolRecords for LinkChange<'_, '_> {
    fn record(&self, key: RecordKey) -> Result<Option<Vec<u8>>, RecordsFailure> {
        self.get(&record_key(self.link, key))
            .map_err(|_noted| RecordsFailure)
    }

    fn save(&mut self, key: RecordKey, content: &[u8]) -> Result<(), RecordsFailure> {
        if let RecordKey::SenderKey(peer, _) = key {
            self.make_room_for_sender_key(peer, &record_key(self.link, key))
                .map_err(|_noted| RecordsFailure)?;
        }
        self.put(&record_key(self.link, key), content)
            .map_err(|_noted| RecordsFailure)
    }

    fn remove(&mut self, key: RecordKey) -> Result<(), RecordsFailure> {
        let key = record_key(self.link, key);
        let outcome = self.transaction.delete_record(RECORDS, &key);
        self.noted(outcome).map_err(|_noted| RecordsFailure)
    }

    fn key_numbers(
        &self,
        identity: OurIdentity,
        kind: KeyKind,
    ) -> Result<Vec<u32>, RecordsFailure> {
        let prefix = stored_key(self.link, key_kind(identity, kind), &[]);
        let endings = self.endings(&prefix).map_err(|_noted| RecordsFailure)?;
        endings
            .iter()
            .map(|ending| {
                let number = Reader(ending).number();
                self.noted(number).map_err(|_noted| RecordsFailure)
            })
            .collect()
    }

    fn session_devices(
        &self,
        identity: OurIdentity,
        account: AccountId,
    ) -> Result<Vec<DeviceId>, RecordsFailure> {
        let prefix = stored_key(self.link, session_kind(identity), account.bytes());
        let endings = self.endings(&prefix).map_err(|_noted| RecordsFailure)?;
        endings
            .iter()
            .map(|ending| {
                let device = ending
                    .first()
                    .and_then(|&number| DeviceId::new(number))
                    .ok_or(StoreError::Unavailable);
                self.noted(device).map_err(|_noted| RecordsFailure)
            })
            .collect()
    }
}

impl Store {
    /// Runs `step` on the records of `link` in one change, which is kept only when the step
    /// succeeds and every record it touched could be read and written.
    ///
    /// # Errors
    /// Fails, keeping nothing, when the data cannot be read or written.
    pub fn attempt<T, E>(
        &mut self,
        link: LinkNumber,
        step: impl FnOnce(&mut LinkChange<'_, '_>) -> Result<T, E>,
    ) -> Result<Result<T, E>, StoreError> {
        self.change_link(Purpose::Completion, link, step)
    }

    /// Like [`Self::attempt`] for work that is new, which is refused once the budget is reached.
    ///
    /// # Errors
    /// Fails, keeping nothing, when there is no room or the data cannot be read or written.
    pub fn take_in<T, E>(
        &mut self,
        link: LinkNumber,
        step: impl FnOnce(&mut LinkChange<'_, '_>) -> Result<T, E>,
    ) -> Result<Result<T, E>, StoreError> {
        self.change_link(Purpose::NewWork, link, step)
    }

    fn change_link<T, E>(
        &mut self,
        purpose: Purpose,
        link: LinkNumber,
        step: impl FnOnce(&mut LinkChange<'_, '_>) -> Result<T, E>,
    ) -> Result<Result<T, E>, StoreError> {
        self.write_unless_refused(purpose, |transaction| {
            let mut change = LinkChange {
                transaction,
                link,
                failure: Cell::new(None),
            };
            let outcome = step(&mut change);
            match change.failure.get() {
                Some(failure) => Err(failure),
                None => Ok(outcome),
            }
        })
    }

    /// How far the upkeep of `identity` has come, when any was done.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn upkeep(
        &self,
        link: LinkNumber,
        identity: OurIdentity,
    ) -> Result<Option<UpkeepProgress>, StoreError> {
        let key = stored_key(link, upkeep_kind(identity), &[]);
        self.read(|transaction| transaction.record(RECORDS, &key))?
            .map(|bytes| upkeep_from(&bytes))
            .transpose()
    }
}
