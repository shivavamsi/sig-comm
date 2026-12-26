#![forbid(unsafe_code)]

//! The daemon's durable data: whole changes only, synced before they are confirmed, inside a budget.

mod account;
mod assignments;
mod budget;
mod connection;
mod copies;
mod delivery;
mod duplicates;
mod groups;
mod history;
mod incoming;
mod outgoing;
mod owner_lock;
mod protocol;
mod schema;
mod send_requests;
mod transaction;
mod trust;
mod withdrawal;

use std::convert::Infallible;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, ErrorCode, TransactionBehavior};
use sig_comm_core::limits::Collection;

pub use crate::account::LinkRecord;
pub use crate::delivery::{AppResult, Owed, Owner};
pub use crate::incoming::{DiscardCount, WaitingText};
pub use crate::outgoing::{NewSend, PartOutcome, SendHold};
use crate::owner_lock::OwnerLock;
pub use crate::protocol::LinkChange;
pub use crate::send_requests::AppSend;
pub use crate::transaction::Transaction;

pub const DATABASE_FILE: &str = "sig-comm.db";
const LOCK_FILE: &str = "owner.lock";
const APPLIED_BUDGET: &[u8] = b"applied";

/// Whether a change takes on new work, or finishes work that was already accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    NewWork,
    Completion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    Locked,
    UnexpectedFile,
    Damaged,
    NewerVersion,
    BudgetTooSmall,
    Unavailable,
}

impl fmt::Display for OpenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Locked => "another daemon is using the data folder",
            Self::UnexpectedFile => "the data folder holds a link or another unexpected file",
            Self::Damaged => "the stored data is damaged or is not sig-comm data",
            Self::NewerVersion => "the stored data was written by a newer version",
            Self::BudgetTooSmall => {
                "the data budget is smaller than the data in use and its reserve"
            }
            Self::Unavailable => "the data folder cannot be used",
        })
    }
}

impl std::error::Error for OpenError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    Full,
    LimitReached(Collection),
    TooLarge,
    BudgetTooSmall,
    Unavailable,
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Full => "the data budget is used up",
            Self::LimitReached(_) => "a stored collection is full",
            Self::TooLarge => "the change is too large",
            Self::BudgetTooSmall => {
                "the data budget is smaller than the data in use and its reserve"
            }
            Self::Unavailable => "the store cannot be used",
        })
    }
}

impl std::error::Error for StoreError {}

#[expect(clippy::needless_pass_by_value, reason = "passed to map_err")]
fn storage_failure(error: rusqlite::Error) -> StoreError {
    match error.sqlite_error_code() {
        Some(ErrorCode::DiskFull) => StoreError::Full,
        _ => StoreError::Unavailable,
    }
}

/// The cause is dropped: callers can only learn that the data cannot be used.
fn unavailable<Cause>(_cause: Cause) -> StoreError {
    StoreError::Unavailable
}

fn unopenable<Cause>(_cause: Cause) -> OpenError {
    OpenError::Unavailable
}

fn applied_budget(connection: &Connection) -> Result<Option<u64>, StoreError> {
    Transaction::new(connection)
        .record(Collection::DataBudget, APPLIED_BUDGET)?
        .map(|value| {
            value
                .try_into()
                .map(u64::from_be_bytes)
                .map_err(unavailable)
        })
        .transpose()
}

/// Only a smaller budget has to leave the reserve free, since accepted work may be using it.
fn refuse_without_reserve(
    connection: &Connection,
    budget: u64,
    applied: Option<u64>,
) -> Result<(), StoreError> {
    let is_smaller = applied.is_some_and(|applied| budget < applied);
    if is_smaller && !budget::has_room_for_reserve(connection, budget)? {
        return Err(StoreError::BudgetTooSmall);
    }
    Ok(())
}

pub struct Store {
    connection: Connection,
    write_ahead_log: PathBuf,
    budget: u64,
    has_failed: bool,
    // Declared last, so that the database is closed before another daemon may open it.
    _owner: OwnerLock,
}

impl fmt::Debug for Store {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Store")
            .field("budget", &self.budget)
            .finish_non_exhaustive()
    }
}

impl Store {
    /// Opens the data in `folder`, creating it on first use.
    ///
    /// # Errors
    /// Refuses, without changing stored data, when another owner holds the folder, when it holds
    /// something unexpected, when the data is damaged or newer, or when `budget` is too small.
    pub fn open(folder: &Path, budget: u64) -> Result<Self, OpenError> {
        let folder = resolve_folder(folder)?;
        refuse_unexpected_files(&folder)?;
        let owner = OwnerLock::acquire(&folder.join(LOCK_FILE))?;
        let database = folder.join(DATABASE_FILE);
        let write_ahead_log = sibling(&database, "-wal");
        create_when_absent(&folder, &database, &write_ahead_log)?;
        let connection = schema::open_existing(&database, &write_ahead_log)?;
        let refusal = |error| match error {
            StoreError::BudgetTooSmall => OpenError::BudgetTooSmall,
            _ => OpenError::Unavailable,
        };
        let applied = applied_budget(&connection).map_err(refusal)?;
        refuse_without_reserve(&connection, budget, applied).map_err(refusal)?;
        budget::apply(&connection, budget).map_err(refusal)?;
        let mut store = Self {
            connection,
            write_ahead_log,
            budget,
            has_failed: false,
            _owner: owner,
        };
        store.keep_budget().map_err(refusal)?;
        Ok(store)
    }

    /// Applies all of `change` or none of it, and returns only after it is synced to the disk.
    ///
    /// # Errors
    /// Nothing is stored on any error. After a storage failure every later change is refused.
    pub fn write<T>(
        &mut self,
        purpose: Purpose,
        change: impl FnOnce(&mut Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let kept: Result<Result<T, Infallible>, StoreError> =
            self.write_unless_refused(purpose, |transaction| change(transaction).map(Ok));
        kept.map(|outcome| match outcome {
            Ok(value) => value,
        })
    }

    /// Like [`Self::write`], but `change` may also refuse, which keeps nothing and leaves the
    /// store usable.
    fn write_unless_refused<T, E>(
        &mut self,
        purpose: Purpose,
        change: impl FnOnce(&mut Transaction<'_>) -> Result<Result<T, E>, StoreError>,
    ) -> Result<Result<T, E>, StoreError> {
        self.ensure_usable()?;
        let outcome = self
            .keep_log_short()
            .and_then(|()| self.commit(purpose, change));
        self.has_failed = matches!(outcome, Err(StoreError::Unavailable));
        outcome
    }

    /// # Errors
    /// Fails when the data cannot be read.
    pub fn read<T>(
        &self,
        query: impl FnOnce(&Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        query(&Transaction::new(&self.connection))
    }

    /// The bytes of the database that hold data, which is what the budget admits work against.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn usage(&self) -> Result<u64, StoreError> {
        budget::live_bytes(&self.connection)
    }

    #[must_use]
    pub const fn budget(&self) -> u64 {
        self.budget
    }

    /// # Errors
    /// Keeps the old budget when the new one cannot hold the data in use and the reserve.
    pub fn set_budget(&mut self, budget: u64) -> Result<(), StoreError> {
        self.ensure_usable()?;
        refuse_without_reserve(&self.connection, budget, Some(self.budget))?;
        budget::apply(&self.connection, budget)?;
        self.budget = budget;
        self.keep_budget()
    }

    fn keep_budget(&mut self) -> Result<(), StoreError> {
        let budget = self.budget;
        if applied_budget(&self.connection)? == Some(budget) {
            return Ok(());
        }
        let saved = self.write(Purpose::Completion, |transaction| {
            let value = budget.to_be_bytes();
            transaction.put_record(Collection::DataBudget, APPLIED_BUDGET, &value)
        });
        // With no page left the older one stays, which only makes the next check stricter.
        match saved {
            Err(StoreError::Full) => Ok(()),
            saved => saved,
        }
    }

    /// Set once a change failed on the storage itself, after which only opening anew helps.
    #[must_use]
    pub const fn has_failed(&self) -> bool {
        self.has_failed
    }

    fn ensure_usable(&self) -> Result<(), StoreError> {
        if self.has_failed {
            Err(StoreError::Unavailable)
        } else {
            Ok(())
        }
    }

    fn commit<T, E>(
        &mut self,
        purpose: Purpose,
        change: impl FnOnce(&mut Transaction<'_>) -> Result<Result<T, E>, StoreError>,
    ) -> Result<Result<T, E>, StoreError> {
        let sqlite = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage_failure)?;
        let mut transaction = Transaction::new(&sqlite);
        let value = match change(&mut transaction)? {
            Ok(value) => value,
            // Dropping the transaction undoes it.
            Err(refusal) => return Ok(Err(refusal)),
        };
        let removed_content = transaction.has_removed_content();
        if purpose == Purpose::NewWork
            && budget::live_bytes(&sqlite)? > budget::new_work_ceiling(self.budget)
        {
            return Err(StoreError::Full);
        }
        sqlite.commit().map_err(storage_failure)?;
        if removed_content {
            // The change is already durable. A failure here only delays the erasure, and the next
            // change finds a log it cannot shorten and reports that.
            let _delayed = budget::checkpoint(&self.connection);
        }
        Ok(Ok(value))
    }

    fn keep_log_short(&self) -> Result<(), StoreError> {
        if length_of(&self.write_ahead_log).map_err(unavailable)? <= Some(budget::KEPT_LOG_BYTES) {
            return Ok(());
        }
        budget::checkpoint(&self.connection)
    }
}

fn sibling(database: &Path, suffix: &str) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// The length of the file at `path`, or nothing when there is none. Links are not followed.
fn length_of(path: &Path) -> std::io::Result<Option<u64>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata.len())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The folder with links in its parents resolved, which SQLite needs to refuse links itself.
fn resolve_folder(folder: &Path) -> Result<PathBuf, OpenError> {
    let metadata = fs::symlink_metadata(folder).map_err(unopenable)?;
    if !metadata.is_dir() {
        return Err(OpenError::UnexpectedFile);
    }
    fs::canonicalize(folder).map_err(unopenable)
}

/// Every file the store may keep in its folder. Anything else there is not its own.
#[must_use]
pub fn file_names() -> Vec<String> {
    [DATABASE_FILE, schema::UNFINISHED_DATABASE_FILE]
        .iter()
        .flat_map(|database| {
            ["", "-wal", "-shm", "-journal"].map(|suffix| [*database, suffix].concat())
        })
        .chain([LOCK_FILE.to_owned()])
        .collect()
}

fn refuse_unexpected_files(folder: &Path) -> Result<(), OpenError> {
    for name in file_names() {
        match fs::symlink_metadata(folder.join(name)) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Err(OpenError::UnexpectedFile),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err(OpenError::Unavailable),
        }
    }
    Ok(())
}

/// Creates the database when there is none. SQLite would discard a log left beside a missing or
/// empty database, so such a folder counts as damaged and stays as it is.
fn create_when_absent(folder: &Path, database: &Path, log: &Path) -> Result<(), OpenError> {
    let length = |path: &Path| length_of(path).map_err(unopenable);
    let has_content = |path: &Path| length(path).map(|bytes| bytes.is_some_and(|bytes| bytes > 0));
    if has_content(&sibling(database, "-journal"))? {
        return Err(OpenError::Damaged);
    }
    match length(database)? {
        Some(0) => Err(OpenError::Damaged),
        Some(_) => Ok(()),
        None if has_content(log)? => Err(OpenError::Damaged),
        None => schema::create(folder),
    }
}
