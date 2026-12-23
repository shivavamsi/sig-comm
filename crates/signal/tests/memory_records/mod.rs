//! Protocol records held in memory, which can be told to fail.

use sig_comm_core::account::DeviceId;
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_records::{
    KeyKind, OurIdentity, ProtocolRecords, RecordKey, RecordsFailure,
};

#[derive(Default)]
pub struct MemoryRecords {
    records: Vec<(RecordKey, Vec<u8>)>,
    pub fails_to_save: bool,
}

impl ProtocolRecords for MemoryRecords {
    fn record(&self, key: RecordKey) -> Result<Option<Vec<u8>>, RecordsFailure> {
        Ok(self
            .records
            .iter()
            .find(|(held, _)| *held == key)
            .map(|(_, content)| content.clone()))
    }

    fn save(&mut self, key: RecordKey, content: &[u8]) -> Result<(), RecordsFailure> {
        if self.fails_to_save {
            return Err(RecordsFailure);
        }
        self.remove(key)?;
        self.records.push((key, content.to_vec()));
        Ok(())
    }

    fn remove(&mut self, key: RecordKey) -> Result<(), RecordsFailure> {
        self.records.retain(|(held, _)| *held != key);
        Ok(())
    }

    fn key_numbers(
        &self,
        identity: OurIdentity,
        kind: KeyKind,
    ) -> Result<Vec<u32>, RecordsFailure> {
        let mut numbers: Vec<u32> = self
            .records
            .iter()
            .filter_map(|(key, _)| match *key {
                RecordKey::Key(held, held_kind, number)
                    if (held, held_kind) == (identity, kind) =>
                {
                    Some(number)
                }
                _ => None,
            })
            .collect();
        numbers.sort_unstable();
        Ok(numbers)
    }

    fn session_devices(
        &self,
        identity: OurIdentity,
        account: AccountId,
    ) -> Result<Vec<DeviceId>, RecordsFailure> {
        Ok(self
            .records
            .iter()
            .filter_map(|(key, _)| match *key {
                RecordKey::Session(held, peer) if held == identity && peer.account == account => {
                    Some(peer.device)
                }
                _ => None,
            })
            .collect())
    }
}
