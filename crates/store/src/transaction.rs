use std::fmt;

use rusqlite::{Connection, OptionalExtension, params};
use sig_comm_core::limits::{
    Collection, MAXIMUM_STORED_KEY_BYTES, MAXIMUM_STORED_VALUE_BYTES, MAXIMUM_TRANSACTION_BYTES,
    MAXIMUM_TRANSACTION_CHANGES,
};

use crate::{StoreError, storage_failure, unavailable};

/// A stored record's key and value.
pub(crate) type KeyAndValue = (Vec<u8>, Vec<u8>);

/// One change to the store, or one view of it.
pub struct Transaction<'store> {
    connection: &'store Connection,
    changes: usize,
    changed_bytes: usize,
    has_removed_content: bool,
}

impl fmt::Debug for Transaction<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Transaction")
            .field("changes", &self.changes)
            .finish_non_exhaustive()
    }
}

impl<'store> Transaction<'store> {
    pub(crate) const fn new(connection: &'store Connection) -> Self {
        Self {
            connection,
            changes: 0,
            changed_bytes: 0,
            has_removed_content: false,
        }
    }

    pub(crate) const fn has_removed_content(&self) -> bool {
        self.has_removed_content
    }

    /// # Errors
    /// Fails when the data cannot be read.
    pub fn record(
        &self,
        collection: Collection,
        key: &[u8],
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.connection
            .query_row(
                "SELECT value FROM records WHERE collection = ?1 AND key = ?2",
                params![collection.stored_code(), key],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_failure)
    }

    /// # Errors
    /// Fails when the data cannot be read.
    pub fn count_records(&self, collection: Collection) -> Result<usize, StoreError> {
        let count: Option<i64> = self
            .connection
            .query_row(
                "SELECT records FROM record_counts WHERE collection = ?1",
                params![collection.stored_code()],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_failure)?;
        usize::try_from(count.unwrap_or(0)).map_err(unavailable)
    }

    /// Adds the record, or replaces the one with the same key.
    ///
    /// # Errors
    /// Refuses a key, value or change beyond its size limit, and a new record beyond the
    /// collection's limit.
    pub fn put_record(
        &mut self,
        collection: Collection,
        key: &[u8],
        value: &[u8],
    ) -> Result<(), StoreError> {
        if key.len() > MAXIMUM_STORED_KEY_BYTES || value.len() > MAXIMUM_STORED_VALUE_BYTES {
            return Err(StoreError::TooLarge);
        }
        let replaced = self.stored_length(collection, key)?;
        if replaced.is_none() && self.count_records(collection)? >= collection.limit() {
            return Err(StoreError::LimitReached(collection));
        }
        self.count_change(key.len() + value.len() + replaced.unwrap_or(0))?;
        self.connection
            .execute(
                "INSERT INTO records (collection, key, value) VALUES (?1, ?2, ?3)
                 ON CONFLICT (collection, key) DO UPDATE SET value = excluded.value",
                params![collection.stored_code(), key, value],
            )
            .map_err(storage_failure)?;
        self.has_removed_content |= replaced.is_some() && collection.holds_sensitive_content();
        Ok(())
    }

    /// Removes the record if there is one.
    ///
    /// # Errors
    /// Refuses a change beyond its size limit.
    pub fn delete_record(&mut self, collection: Collection, key: &[u8]) -> Result<(), StoreError> {
        let Some(length) = self.stored_length(collection, key)? else {
            return Ok(());
        };
        self.count_change(key.len() + length)?;
        self.connection
            .execute(
                "DELETE FROM records WHERE collection = ?1 AND key = ?2",
                params![collection.stored_code(), key],
            )
            .map_err(storage_failure)?;
        self.has_removed_content |= collection.holds_sensitive_content();
        Ok(())
    }

    /// Keys and value lengths of the records whose key sorts before `bound`, in order.
    pub(crate) fn records_below(
        &self,
        collection: Collection,
        bound: &[u8],
        limit: usize,
    ) -> Result<Vec<(Vec<u8>, usize)>, StoreError> {
        let mut query = self
            .connection
            .prepare(
                "SELECT key, length(value) FROM records
                 WHERE collection = ?1 AND key < ?2 ORDER BY key LIMIT ?3",
            )
            .map_err(storage_failure)?;
        let limit = i64::try_from(limit).map_err(unavailable)?;
        let rows = query
            .query_map(params![collection.stored_code(), bound, limit], |row| {
                Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(storage_failure)?;
        rows.map(|row| {
            let (key, length) = row.map_err(storage_failure)?;
            Ok((key, usize::try_from(length).map_err(unavailable)?))
        })
        .collect()
    }

    /// The records whose key starts with `prefix`, in key order.
    pub(crate) fn records_with_prefix(
        &self,
        collection: Collection,
        prefix: &[u8],
    ) -> Result<Vec<KeyAndValue>, StoreError> {
        let mut query = self
            .connection
            .prepare(
                "SELECT key, value FROM records
                 WHERE collection = ?1 AND key >= ?2 AND substr(key, 1, ?3) = ?2
                 ORDER BY key LIMIT ?4",
            )
            .map_err(storage_failure)?;
        let length = i64::try_from(prefix.len()).map_err(unavailable)?;
        let limit = i64::try_from(collection.limit()).map_err(unavailable)?;
        let rows = query
            .query_map(
                params![collection.stored_code(), prefix, length, limit],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(storage_failure)?;
        rows.map(|row| row.map_err(storage_failure)).collect()
    }

    /// How many records have a key that starts with `prefix`, which ends in visible ASCII.
    pub(crate) fn count_with_prefix(
        &self,
        collection: Collection,
        prefix: &[u8],
    ) -> Result<usize, StoreError> {
        // One more in the last byte is just past all that start with the prefix.
        let mut past = prefix.to_vec();
        if let Some(last) = past.last_mut() {
            *last = last.saturating_add(1);
        }
        let count: i64 = self
            .connection
            .query_row(
                "SELECT COUNT(*) FROM records WHERE collection = ?1 AND key >= ?2 AND key < ?3",
                params![collection.stored_code(), prefix, past],
                |row| row.get(0),
            )
            .map_err(storage_failure)?;
        usize::try_from(count).map_err(unavailable)
    }

    /// Whether this many more changes of this many bytes still fit.
    pub(crate) const fn has_room(&self, changes: usize, bytes: usize) -> bool {
        self.changes.saturating_add(changes) <= MAXIMUM_TRANSACTION_CHANGES
            && self.changed_bytes.saturating_add(bytes) <= MAXIMUM_TRANSACTION_BYTES
    }

    fn stored_length(
        &self,
        collection: Collection,
        key: &[u8],
    ) -> Result<Option<usize>, StoreError> {
        let length: Option<i64> = self
            .connection
            .query_row(
                "SELECT length(value) FROM records WHERE collection = ?1 AND key = ?2",
                params![collection.stored_code(), key],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage_failure)?;
        length
            .map(|bytes| usize::try_from(bytes).map_err(unavailable))
            .transpose()
    }

    fn count_change(&mut self, bytes: usize) -> Result<(), StoreError> {
        self.changes += 1;
        self.changed_bytes = self.changed_bytes.saturating_add(bytes);
        if self.changes > MAXIMUM_TRANSACTION_CHANGES
            || self.changed_bytes > MAXIMUM_TRANSACTION_BYTES
        {
            return Err(StoreError::TooLarge);
        }
        Ok(())
    }
}
