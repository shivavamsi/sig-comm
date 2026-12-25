//! The little that is kept about the connection to Signal: delays Signal asked for, the last time
//! the clock was known to be right and whether it is in doubt.

use std::time::{Duration, SystemTime};

use sig_comm_core::limits::Collection;
use sig_comm_core::reconnect::RequestedDelay;

use crate::{Purpose, Store, StoreError, unavailable};

const REQUESTED_DELAY: &[u8] = b"requested-delay";
const LATEST_TRUSTED_TIME: &[u8] = b"trusted-time";
const REQUESTED_KEY_DELAY: &[u8] = b"requested-key-delay";
const CLOCK_DOUBTED: &[u8] = b"clock-doubted";

/// Times are stored as milliseconds, in eight bytes each.
fn milliseconds(duration: Duration) -> [u8; 8] {
    u64::try_from(duration.as_millis())
        .unwrap_or(u64::MAX)
        .to_be_bytes()
}

fn since_epoch(time: SystemTime) -> Duration {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
}

fn read_duration(bytes: &[u8]) -> Result<Duration, StoreError> {
    let bytes = bytes.try_into().map_err(unavailable)?;
    Ok(Duration::from_millis(u64::from_be_bytes(bytes)))
}

fn read_time(bytes: &[u8]) -> Result<SystemTime, StoreError> {
    SystemTime::UNIX_EPOCH
        .checked_add(read_duration(bytes)?)
        .ok_or(StoreError::Unavailable)
}

impl Store {
    /// The wait Signal asked for before another connection.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a delay.
    pub fn requested_delay(&self) -> Result<Option<RequestedDelay>, StoreError> {
        self.delay_under(REQUESTED_DELAY)
    }

    /// Saves the delay, or forgets it once it has passed.
    ///
    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_requested_delay(
        &mut self,
        delay: Option<RequestedDelay>,
    ) -> Result<(), StoreError> {
        self.save_delay_under(REQUESTED_DELAY, delay)
    }

    /// The wait Signal asked for before another request about keys.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a delay.
    pub fn requested_key_delay(&self) -> Result<Option<RequestedDelay>, StoreError> {
        self.delay_under(REQUESTED_KEY_DELAY)
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_requested_key_delay(
        &mut self,
        delay: Option<RequestedDelay>,
    ) -> Result<(), StoreError> {
        self.save_delay_under(REQUESTED_KEY_DELAY, delay)
    }

    fn delay_under(&self, key: &[u8]) -> Result<Option<RequestedDelay>, StoreError> {
        let Some(value) = self.connection_record(key)? else {
            return Ok(None);
        };
        let (until, length) = value.split_at_checked(8).ok_or(StoreError::Unavailable)?;
        Ok(Some(RequestedDelay::saved(
            read_time(until)?,
            read_duration(length)?,
        )))
    }

    fn save_delay_under(
        &mut self,
        key: &[u8],
        delay: Option<RequestedDelay>,
    ) -> Result<(), StoreError> {
        self.write(Purpose::Completion, |transaction| {
            let Some(delay) = delay else {
                return transaction.delete_record(Collection::ConnectionState, key);
            };
            let until = milliseconds(since_epoch(delay.until()));
            let value = [until, milliseconds(delay.length())].concat();
            transaction.put_record(Collection::ConnectionState, key, &value)
        })
    }

    /// # Errors
    /// Fails when the data cannot be read or is not a time.
    pub fn latest_trusted_time(&self) -> Result<Option<SystemTime>, StoreError> {
        self.connection_record(LATEST_TRUSTED_TIME)?
            .map(|value| read_time(&value))
            .transpose()
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_latest_trusted_time(&mut self, time: SystemTime) -> Result<(), StoreError> {
        let value = milliseconds(since_epoch(time));
        self.write(Purpose::Completion, |transaction| {
            transaction.put_record(Collection::ConnectionState, LATEST_TRUSTED_TIME, &value)
        })
    }

    /// Whether the time of day was in doubt when that was last written.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn is_clock_doubted(&self) -> Result<bool, StoreError> {
        Ok(self.connection_record(CLOCK_DOUBTED)?.is_some())
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_clock_doubt(&mut self, is_doubted: bool) -> Result<(), StoreError> {
        self.write(Purpose::Completion, |transaction| {
            if is_doubted {
                transaction.put_record(Collection::ConnectionState, CLOCK_DOUBTED, &[1])
            } else {
                transaction.delete_record(Collection::ConnectionState, CLOCK_DOUBTED)
            }
        })
    }

    fn connection_record(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        self.read(|transaction| transaction.record(Collection::ConnectionState, key))
    }
}
