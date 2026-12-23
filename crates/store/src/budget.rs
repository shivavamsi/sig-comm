use rusqlite::Connection;
use sig_comm_core::limits::DATA_RESERVE_BYTES;

use crate::{StoreError, storage_failure, unavailable};

/// The write-ahead log is shortened before a change once it has grown past this.
pub(crate) const KEPT_LOG_BYTES: u64 = 1_000_000;
/// Room for the write-ahead log during one change and for its index. The database may grow into
/// the rest of the reserve.
const LOG_ALLOWANCE_BYTES: u64 = 3_500_000;
const PAGE_BYTES: u64 = 4_096;
const LARGEST_PAGE_COUNT: u64 = 4_294_967_294;
const PAGES_RELEASED_AT_ONCE: u32 = 200;

pub(crate) const fn new_work_ceiling(budget: u64) -> u64 {
    budget.saturating_sub(DATA_RESERVE_BYTES)
}

fn maximum_pages(budget: u64) -> u64 {
    (budget.saturating_sub(LOG_ALLOWANCE_BYTES) / PAGE_BYTES).min(LARGEST_PAGE_COUNT)
}

fn page_number(connection: &Connection, pragma: &str) -> Result<u64, StoreError> {
    let number = connection
        .pragma_query_value(None, pragma, |row| row.get::<_, i64>(0))
        .map_err(storage_failure)?;
    u64::try_from(number).map_err(unavailable)
}

pub(crate) fn live_bytes(connection: &Connection) -> Result<u64, StoreError> {
    let pages = page_number(connection, "page_count")?;
    let free = page_number(connection, "freelist_count")?;
    Ok(pages.saturating_sub(free).saturating_mul(PAGE_BYTES))
}

/// Moves the write-ahead log into the database and empties it.
pub(crate) fn checkpoint(connection: &Connection) -> Result<(), StoreError> {
    let blocked: i64 = connection
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
        .map_err(storage_failure)?;
    if blocked == 0 {
        Ok(())
    } else {
        Err(StoreError::Unavailable)
    }
}

/// Whether `budget` holds what is in use and leaves the whole reserve free.
pub(crate) fn has_room_for_reserve(
    connection: &Connection,
    budget: u64,
) -> Result<bool, StoreError> {
    Ok(live_bytes(connection)?.saturating_add(DATA_RESERVE_BYTES) <= budget)
}

/// Makes the database refuse to outgrow `budget`, after releasing free space if that is needed.
/// Accepted work may have used part of the reserve, so what is in use may reach into it.
pub(crate) fn apply(connection: &Connection, budget: u64) -> Result<(), StoreError> {
    if budget < DATA_RESERVE_BYTES {
        return Err(StoreError::BudgetTooSmall);
    }
    let maximum = maximum_pages(budget);
    while page_number(connection, "page_count")? > maximum {
        if page_number(connection, "freelist_count")? == 0 {
            return Err(StoreError::BudgetTooSmall);
        }
        release_free_pages(connection)?;
    }
    connection
        .query_row(
            &format!("PRAGMA max_page_count = {maximum}"),
            [],
            |_| Ok(()),
        )
        .map_err(storage_failure)
}

fn release_free_pages(connection: &Connection) -> Result<(), StoreError> {
    let release = format!("PRAGMA incremental_vacuum({PAGES_RELEASED_AT_ONCE})");
    let mut statement = connection.prepare(&release).map_err(storage_failure)?;
    let mut released = statement.query([]).map_err(storage_failure)?;
    // Each row releases one page, so every row has to be read.
    while released.next().map_err(storage_failure)?.is_some() {}
    checkpoint(connection)
}
