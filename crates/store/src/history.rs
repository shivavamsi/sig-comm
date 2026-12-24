//! What the daemon keeps about its own runs, and how much of its room is in use.

use std::time::SystemTime;

use sig_comm_core::limits::Collection;
use sig_comm_core::run_history::{Run, RunHistory};

use crate::account::milliseconds_since_1970;
use crate::protocol::Reader;
use crate::{Purpose, Store, StoreError, budget};

const RUNS: Collection = Collection::RunHistory;
const RECORD_VERSION: u8 = 1;

fn time_record(time: Option<SystemTime>) -> Vec<u8> {
    time.map_or_else(
        || vec![0],
        |time| {
            let mut record = vec![1];
            record.extend(milliseconds_since_1970(time).to_be_bytes());
            record
        },
    )
}

fn history_from(value: &[u8]) -> Result<RunHistory, StoreError> {
    let mut reader = Reader(value);
    let [version] = reader.take()?;
    if version != RECORD_VERSION {
        return Err(StoreError::Unavailable);
    }
    let evicted_start = optional_time(&mut reader)?;
    let mut runs = Vec::new();
    while !reader.0.is_empty() {
        runs.push(Run {
            started: reader.time()?,
            stopped: optional_time(&mut reader)?,
        });
    }
    Ok(RunHistory::restored(runs, evicted_start))
}

fn optional_time(reader: &mut Reader<'_>) -> Result<Option<SystemTime>, StoreError> {
    match reader.take()? {
        [0] => Ok(None),
        [1] => reader.time().map(Some),
        _ => Err(StoreError::Unavailable),
    }
}

impl Store {
    /// The runs of the daemon that are kept.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a history.
    pub fn run_history(&self) -> Result<RunHistory, StoreError> {
        self.read(|transaction| transaction.record(RUNS, b""))?
            .map_or(Ok(RunHistory::default()), |value| history_from(&value))
    }

    /// Replaces the history. It may use the reserve: it takes no more room once it is full.
    ///
    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_run_history(&mut self, history: &RunHistory) -> Result<(), StoreError> {
        let mut record = vec![RECORD_VERSION];
        record.extend(time_record(history.evicted_start()));
        for run in history.runs() {
            record.extend(milliseconds_since_1970(run.started).to_be_bytes());
            record.extend(time_record(run.stopped));
        }
        self.write(Purpose::Completion, |transaction| {
            transaction.put_record(RUNS, b"", &record)
        })
    }

    /// The bytes of the database that are in use.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn used_bytes(&self) -> Result<u64, StoreError> {
        budget::live_bytes(&self.connection)
    }
}
