use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, OpenFlags};

use crate::{DATABASE_FILE, OpenError, unopenable};

pub(crate) const UNFINISHED_DATABASE_FILE: &str = "sig-comm.db.new";

/// "SIGC", which tells sig-comm data from any other SQLite database.
const APPLICATION_ID: i64 = 0x5349_4743;
const LAYOUT_VERSION: i64 = sig_comm_core::upgrade::DATA_LAYOUTS.writes;

const DURABILITY: &str = "
    PRAGMA trusted_schema = OFF;
    PRAGMA synchronous = FULL;
    PRAGMA fullfsync = ON;
    PRAGMA checkpoint_fullfsync = ON;
    PRAGMA secure_delete = ON;
    PRAGMA temp_store = MEMORY;
    PRAGMA cache_size = -2000;
    PRAGMA wal_autocheckpoint = 0;
";

const LAYOUT: &str = "
    PRAGMA page_size = 4096;
    PRAGMA auto_vacuum = INCREMENTAL;
    PRAGMA journal_mode = WAL;
    BEGIN;
    CREATE TABLE written_by (program_version TEXT NOT NULL);
    CREATE TABLE records (
        collection INTEGER NOT NULL,
        key BLOB NOT NULL,
        value BLOB NOT NULL,
        UNIQUE (collection, key)
    );
    CREATE TABLE record_counts (collection INTEGER PRIMARY KEY, records INTEGER NOT NULL);
    CREATE TRIGGER count_added AFTER INSERT ON records BEGIN
        INSERT INTO record_counts VALUES (new.collection, 1)
        ON CONFLICT (collection) DO UPDATE SET records = records + 1;
    END;
    CREATE TRIGGER count_removed AFTER DELETE ON records BEGIN
        UPDATE record_counts SET records = records - 1 WHERE collection = old.collection;
    END;
";

fn open_failure(error: &rusqlite::Error) -> OpenError {
    match error.sqlite_error_code() {
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => OpenError::Damaged,
        _ => OpenError::Unavailable,
    }
}

fn connect(database: &Path) -> Result<Connection, OpenError> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_NOFOLLOW
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(database, flags).map_err(|error| open_failure(&error))
}

/// Builds the database under another name, so that an interrupted first run leaves nothing that
/// could be mistaken for stored data.
pub(crate) fn create(folder: &Path) -> Result<(), OpenError> {
    let unfinished = folder.join(UNFINISHED_DATABASE_FILE);
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let leftover = folder.join([UNFINISHED_DATABASE_FILE, suffix].concat());
        match fs::remove_file(leftover) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(OpenError::Unavailable);
            }
            _ => {}
        }
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&unfinished)
        .map_err(unopenable)?;
    write_layout(&unfinished)?;
    File::open(&unfinished)
        .and_then(|file| file.sync_all())
        .and_then(|()| fs::rename(&unfinished, folder.join(DATABASE_FILE)))
        .and_then(|()| File::open(folder)?.sync_all())
        .map_err(unopenable)
}

fn write_layout(database: &Path) -> Result<(), OpenError> {
    let connection = connect(database)?;
    let version = env!("CARGO_PKG_VERSION");
    connection
        .execute_batch(DURABILITY)
        .and_then(|()| connection.execute_batch(LAYOUT))
        .and_then(|()| connection.execute("INSERT INTO written_by VALUES (?1)", [version]))
        .and_then(|_| connection.pragma_update(None, "application_id", APPLICATION_ID))
        .and_then(|()| connection.pragma_update(None, "user_version", LAYOUT_VERSION))
        .and_then(|()| connection.execute_batch("COMMIT"))
        .map_err(|error| open_failure(&error))?;
    // Closing moves the log into the database and removes it.
    connection
        .close()
        .map_err(|(_, error)| open_failure(&error))
}

/// Checks the database before anything may write to it, so that a refused one stays as it was.
pub(crate) fn open_existing(database: &Path, log: &Path) -> Result<Connection, OpenError> {
    let had_log = log.try_exists().map_err(unopenable)?;
    let connection = connect(database)?;
    let keep_log = |keep| {
        connection
            .set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, keep)
            .map_err(|error| open_failure(&error))
    };
    keep_log(had_log)?;
    check(&connection)?;
    keep_log(false)?;
    connection
        .execute_batch(DURABILITY)
        .map_err(|error| open_failure(&error))?;
    Ok(connection)
}

fn check(connection: &Connection) -> Result<(), OpenError> {
    let number = |pragma| {
        connection
            .pragma_query_value(None, pragma, |row| row.get::<_, i64>(0))
            .map_err(|error| open_failure(&error))
    };
    if number("application_id")? != APPLICATION_ID {
        return Err(OpenError::Damaged);
    }
    let version = number("user_version")?;
    if version > LAYOUT_VERSION {
        return Err(OpenError::NewerVersion);
    }
    let health: String = connection
        .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
        .map_err(|error| open_failure(&error))?;
    if version < LAYOUT_VERSION || health != "ok" {
        return Err(OpenError::Damaged);
    }
    Ok(())
}
