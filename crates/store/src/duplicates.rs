//! Deliveries that were handled, known again for a while without their content.
//!
//! Each is kept twice: under Signal's ID, to be found, and under its arrival, so that the oldest
//! can be let go without looking through all of them.

use std::time::SystemTime;

use sig_comm_core::delivery_identity::{DeliveryIdentity, ServerId};
use sig_comm_core::limits::{Collection, DUPLICATE_WINDOW};
use sig_comm_core::link::LinkNumber;

use crate::account::milliseconds_since_1970;
use crate::protocol::{LinkChange, Reader};
use crate::{Purpose, Store, StoreError, Transaction};

/// Markers found by Signal's ID in `known`, and listed by arrival in `order`.
#[derive(Clone, Copy)]
struct Markers {
    known: Collection,
    order: Collection,
}

const HANDLED: Markers = Markers {
    known: Collection::DuplicateRecords,
    order: Collection::DuplicateOrder,
};
const DISCARDED: Markers = Markers {
    known: Collection::DiscardedDeliveries,
    order: Collection::DiscardedOrder,
};
const WAITING: Collection = Collection::IncomingIndex;
/// More than come in with each one, so that what has grown too old is cleared as fast as it ages.
const CLEARED_AT_ONCE: usize = 4;
/// Sorts after the key of every delivery.
const AFTER_EVERY_KEY: [u8; 40] = [0xff; 40];
const ARRIVAL_BYTES: usize = 8;

fn key_of(link: LinkNumber, id: ServerId) -> Vec<u8> {
    DeliveryIdentity {
        link,
        server_id: id,
    }
    .key()
}

fn order_key(link: LinkNumber, arrival: &[u8], id: &[u8]) -> Vec<u8> {
    link.key(&[arrival, id].concat())
}

/// Removes the delivery that an entry of the order stands for.
fn forget(
    transaction: &mut Transaction<'_>,
    markers: Markers,
    entry: &[u8],
) -> Result<(), StoreError> {
    let (link, rest) = entry
        .split_first_chunk::<8>()
        .ok_or(StoreError::Unavailable)?;
    let id = rest.get(ARRIVAL_BYTES..).ok_or(StoreError::Unavailable)?;
    transaction.delete_record(markers.known, &[link.as_slice(), id].concat())?;
    transaction.delete_record(markers.order, entry)
}

/// A delivery seen again takes a new place in the order, and a new one may need the oldest gone.
fn make_place(
    transaction: &mut Transaction<'_>,
    markers: Markers,
    link: LinkNumber,
    id: ServerId,
    key: &[u8],
) -> Result<(), StoreError> {
    if let Some(arrival) = transaction.record(markers.known, key)? {
        return transaction.delete_record(markers.order, &order_key(link, &arrival, id.bytes()));
    }
    if transaction.count_records(markers.known)? >= markers.known.limit() {
        for (entry, _) in transaction.records_below(markers.order, &AFTER_EVERY_KEY, 1)? {
            forget(transaction, markers, &entry)?;
        }
    }
    Ok(())
}

/// Whether the delivery was handled within the window, or its event still waits.
fn is_known(
    transaction: &Transaction<'_>,
    link: LinkNumber,
    id: ServerId,
    now: SystemTime,
) -> Result<bool, StoreError> {
    let key = key_of(link, id);
    if !transaction.records_with_prefix(WAITING, &key)?.is_empty() {
        return Ok(true);
    }
    for markers in [HANDLED, DISCARDED] {
        let Some(value) = transaction.record(markers.known, &key)? else {
            continue;
        };
        let arrived = Reader(&value).time()?;
        // A clock set back makes a delivery look new, which must not make it unknown.
        let is_recent = now
            .duration_since(arrived)
            .map_or(true, |age| age < DUPLICATE_WINDOW);
        if is_recent {
            return Ok(true);
        }
    }
    Ok(false)
}

fn remember(
    transaction: &mut Transaction<'_>,
    markers: Markers,
    link: LinkNumber,
    id: ServerId,
    now: SystemTime,
) -> Result<(), StoreError> {
    if let Some(cutoff) = now.checked_sub(DUPLICATE_WINDOW) {
        let bound = link.key(&(milliseconds_since_1970(cutoff) + 1).to_be_bytes());
        for (entry, _) in transaction.records_below(markers.order, &bound, CLEARED_AT_ONCE)? {
            forget(transaction, markers, &entry)?;
        }
    }
    let key = key_of(link, id);
    make_place(transaction, markers, link, id, &key)?;
    let arrival = milliseconds_since_1970(now).to_be_bytes();
    transaction.put_record(markers.known, &key, &arrival)?;
    transaction.put_record(markers.order, &order_key(link, &arrival, id.bytes()), &[])
}

impl LinkChange<'_, '_> {
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn is_duplicate(&self, id: ServerId, now: SystemTime) -> Result<bool, StoreError> {
        self.noted(is_known(self.transaction, self.link, id, now))
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn remember(&mut self, id: ServerId, now: SystemTime) -> Result<(), StoreError> {
        let outcome = remember(self.transaction, HANDLED, self.link, id, now);
        self.noted(outcome)
    }
}

impl Store {
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn has_delivery(
        &self,
        link: LinkNumber,
        id: ServerId,
        now: SystemTime,
    ) -> Result<bool, StoreError> {
        self.read(|transaction| is_known(transaction, link, id, now))
    }

    /// Remembers a delivery thrown away unread, so that a later change of trust cannot bring it
    /// back. It may use the reserve, as these are few and small.
    ///
    /// # Errors
    /// Fails when the data cannot be written.
    pub fn remember_discarded(
        &mut self,
        link: LinkNumber,
        id: ServerId,
        now: SystemTime,
    ) -> Result<(), StoreError> {
        self.write(Purpose::Completion, |transaction| {
            remember(transaction, DISCARDED, link, id, now)
        })
    }
}
