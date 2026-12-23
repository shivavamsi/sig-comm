#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use sig_comm_core::limits::{
    Collection, DATA_RESERVE_BYTES, DEFAULT_DATA_BUDGET_BYTES, MAXIMUM_STORED_KEY_BYTES,
    MAXIMUM_STORED_VALUE_BYTES, MAXIMUM_TRANSACTION_CHANGES,
};
use sig_comm_store::{DATABASE_FILE, OpenError, Purpose, Store, StoreError};
use support::{Folder, fill, report, run_again_with_file_size_limit};

const SECRET: &[u8] = b"SECRET-message-text-7f3a";
const FULL_DISK_FOLDER: &str = "SIG_COMM_FULL_DISK_FOLDER";

fn open(folder: &Folder) -> Store {
    Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("the store opens")
}

fn save(store: &mut Store, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
    store.write(Purpose::NewWork, |transaction| {
        transaction.put_record(Collection::IncomingMessages, key, value)
    })
}

fn saved(store: &Store, key: &[u8]) -> Option<Vec<u8>> {
    store
        .read(|transaction| transaction.record(Collection::IncomingMessages, key))
        .expect("the record can be read")
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn keeps_a_saved_record_after_reopening() {
    let folder = Folder::new("reopen");
    save(&mut open(&folder), b"one", SECRET).expect("saved");
    assert_eq!(saved(&open(&folder), b"one").as_deref(), Some(SECRET));
}

#[test]
fn applies_all_of_a_change_or_none_of_it() {
    let folder = Folder::new("atomic");
    let mut store = open(&folder);
    let outcome = store.write(Purpose::NewWork, |transaction| {
        transaction.put_record(Collection::IncomingMessages, b"first", b"1")?;
        transaction.put_record(
            Collection::IncomingMessages,
            &[0; MAXIMUM_STORED_KEY_BYTES + 1],
            b"2",
        )
    });
    assert_eq!(outcome, Err(StoreError::TooLarge));
    assert_eq!(saved(&store, b"first"), None);
}

#[test]
fn refuses_a_second_owner_and_changes_nothing() {
    let folder = Folder::new("owner");
    let mut first = open(&folder);
    save(&mut first, b"one", b"1").expect("saved");
    let before = folder.contents();

    let second = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES);

    assert!(matches!(second, Err(OpenError::Locked)), "{second:?}");
    assert_eq!(folder.contents(), before);
    save(&mut first, b"two", b"2").expect("the first owner continues");
}

fn assert_refused_unchanged(folder: &Folder, expected: OpenError) {
    let before = folder.contents();
    let outcome = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES);
    match outcome {
        Err(error) => assert_eq!(error, expected),
        Ok(_) => panic!("the store opened, expected {expected:?}"),
    }
    let mut after = folder.contents();
    // The lock holds nothing, and the shared-memory index is rebuilt by any reader.
    let holds_data =
        |name: &String, _: &mut Vec<u8>| name != "owner.lock" && !name.ends_with("-shm");
    after.retain(holds_data);
    let mut before = before;
    before.retain(holds_data);
    assert_eq!(after, before);
}

fn overwrite(folder: &Folder, offset: u64, bytes: &[u8]) {
    use std::os::unix::fs::FileExt;
    let file = fs::OpenOptions::new()
        .write(true)
        .open(folder.file(DATABASE_FILE))
        .expect("the database file");
    file.write_all_at(bytes, offset).expect("written");
}

#[test]
fn refuses_a_damaged_header_without_changing_a_byte() {
    for offset in [0, 16] {
        let folder = Folder::new("header");
        save(&mut open(&folder), b"one", SECRET).expect("saved");
        overwrite(&folder, offset, b"\x07");
        assert_refused_unchanged(&folder, OpenError::Damaged);
    }
}

#[test]
fn refuses_damaged_pages_without_changing_a_byte() {
    let folder = Folder::new("pages");
    let mut store = open(&folder);
    for key in 0..40_u32 {
        save(&mut store, &key.to_be_bytes(), &[1_u8; 3_000]).expect("saved");
    }
    drop(store);
    let length = fs::metadata(folder.file(DATABASE_FILE))
        .expect("metadata")
        .len();
    for page in (1..length / 4_096).step_by(2) {
        overwrite(&folder, page * 4_096, &[0xff; 64]);
    }
    assert_refused_unchanged(&folder, OpenError::Damaged);
}

fn change_with_sqlite(folder: &Folder, statement: &str) {
    let connection =
        rusqlite::Connection::open(folder.file(DATABASE_FILE)).expect("SQLite opens the file");
    connection.execute_batch(statement).expect("changed");
}

#[test]
fn refuses_data_from_a_newer_version_without_changing_a_byte() {
    let folder = Folder::new("newer");
    save(&mut open(&folder), b"one", b"1").expect("saved");
    change_with_sqlite(&folder, "PRAGMA user_version = 999;");
    assert_refused_unchanged(&folder, OpenError::NewerVersion);
}

#[test]
fn refuses_another_programs_database() {
    let folder = Folder::new("foreign");
    change_with_sqlite(
        &folder,
        "CREATE TABLE theirs (value TEXT); PRAGMA application_id = 7;",
    );
    assert_refused_unchanged(&folder, OpenError::Damaged);
}

#[test]
fn never_follows_a_link_or_replaces_an_unexpected_file() {
    for name in [DATABASE_FILE, &format!("{DATABASE_FILE}-wal"), "owner.lock"] {
        let folder = Folder::new("link");
        let outside = Folder::new("outside");
        fs::write(outside.file("target"), b"untouched").expect("written");
        symlink(outside.file("target"), folder.file(name)).expect("a link");
        let outcome = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES);
        assert!(
            matches!(outcome, Err(OpenError::UnexpectedFile)),
            "{name}: {outcome:?}"
        );
        assert_eq!(
            fs::read(outside.file("target")).expect("read"),
            b"untouched",
            "{name}"
        );
    }
    let folder = Folder::new("directory");
    fs::create_dir(folder.file(DATABASE_FILE)).expect("a folder in the way");
    let outcome = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES);
    assert!(
        matches!(outcome, Err(OpenError::UnexpectedFile)),
        "{outcome:?}"
    );
}

#[test]
fn creates_files_only_the_owner_can_access() {
    let folder = Folder::new("modes");
    let mut store = open(&folder);
    save(&mut store, b"one", SECRET).expect("saved");
    let files = folder.contents();
    assert!(files.len() >= 3, "{:?}", files.keys());
    for name in files.keys() {
        let mode = fs::metadata(folder.file(name))
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{name}");
    }
}

#[test]
fn removes_deleted_content_from_the_files() {
    let folder = Folder::new("erase");
    let mut store = open(&folder);
    save(&mut store, b"one", SECRET).expect("saved");
    assert!(
        folder
            .contents()
            .values()
            .any(|bytes| contains(bytes, SECRET))
    );

    store
        .write(Purpose::Completion, |transaction| {
            transaction.delete_record(Collection::IncomingMessages, b"one")
        })
        .expect("deleted");

    for (name, bytes) in folder.contents() {
        assert!(!contains(&bytes, SECRET), "{name} still holds the content");
    }
}

#[test]
fn every_collection_stops_at_its_limit() {
    let folder = Folder::new("limits");
    let mut store = open(&folder);
    // The store keeps the one record of the data budget itself.
    let filled_by_others = Collection::ALL
        .into_iter()
        .filter(|&collection| collection != Collection::DataBudget);
    for collection in filled_by_others {
        let limit = u32::try_from(collection.limit()).expect("a small limit");
        for batch in (0..limit)
            .collect::<Vec<_>>()
            .chunks(MAXIMUM_TRANSACTION_CHANGES)
        {
            store
                .write(Purpose::NewWork, |transaction| {
                    for key in batch {
                        transaction.put_record(collection, &key.to_be_bytes(), b"")?;
                    }
                    Ok(())
                })
                .expect("up to the limit");
        }
        let beyond = store.write(Purpose::Completion, |transaction| {
            transaction.put_record(collection, b"one more", b"")
        });
        assert_eq!(beyond, Err(StoreError::LimitReached(collection)));
        store
            .write(Purpose::Completion, |transaction| {
                transaction.put_record(collection, &0_u32.to_be_bytes(), b"replaced")?;
                transaction.delete_record(collection, &0_u32.to_be_bytes())?;
                transaction.put_record(collection, b"one more", b"")?;
                assert_eq!(transaction.count_records(collection)?, collection.limit());
                Ok(())
            })
            .expect("a replacement and a freed place are accepted");
    }
}

#[test]
fn refuses_new_work_at_the_budget_and_finishes_accepted_work() {
    let folder = Folder::new("budget");
    let mut store = open(&folder);

    let next = fill(&mut store, 0);

    let usage = store.usage().expect("usage");
    let ceiling = DEFAULT_DATA_BUDGET_BYTES - DATA_RESERVE_BYTES;
    assert!(usage <= ceiling, "{usage}");
    assert!(
        usage > ceiling - 1_000_000,
        "refused far below the limit: {usage}"
    );
    assert!(folder.size_on_disk() <= DEFAULT_DATA_BUDGET_BYTES);
    store
        .write(Purpose::Completion, |transaction| {
            transaction.put_record(Collection::Results, b"result", &vec![1; 100_000])
        })
        .expect("accepted work completes from the reserve");
    let refused = store.write(Purpose::NewWork, |transaction| {
        transaction.put_record(Collection::ClientIds, &next.to_be_bytes(), b"")
    });
    assert_eq!(refused, Err(StoreError::Full));
}

#[test]
fn opens_again_after_accepted_work_has_used_part_of_the_reserve() {
    let folder = Folder::new("reserve-used");
    let mut store = open(&folder);
    let next = fill(&mut store, 0);
    store
        .write(Purpose::Completion, |transaction| {
            transaction.put_record(Collection::Results, b"result", &vec![1; 100_000])
        })
        .expect("completed");
    drop(store);

    let mut store = open(&folder);

    store
        .set_budget(DEFAULT_DATA_BUDGET_BYTES)
        .expect("the same budget still applies");
    let refused = store.write(Purpose::NewWork, |transaction| {
        transaction.put_record(Collection::ClientIds, &next.to_be_bytes(), b"")
    });
    assert_eq!(refused, Err(StoreError::Full));
    assert_eq!(
        store.set_budget(DEFAULT_DATA_BUDGET_BYTES - 1),
        Err(StoreError::BudgetTooSmall),
        "a smaller budget must still leave the reserve free"
    );
}

#[test]
fn never_grows_past_the_budget_even_for_completions() {
    let folder = Folder::new("hard-limit");
    let budget = 12_000_000;
    let mut store = Store::open(folder.path(), budget).expect("opens");
    fill(&mut store, 0);
    let value = vec![9_u8; MAXIMUM_STORED_VALUE_BYTES];
    let mut key = 0_u32;
    let outcome = loop {
        let outcome = store.write(Purpose::Completion, |transaction| {
            transaction.put_record(Collection::Results, &key.to_be_bytes(), &value)
        });
        assert!(folder.size_on_disk() <= budget, "{}", folder.size_on_disk());
        if outcome.is_err() {
            break outcome;
        }
        key += 1;
    };
    assert_eq!(outcome, Err(StoreError::Full));
}

#[test]
fn applies_a_larger_budget_and_refuses_one_below_use_and_reserve() {
    let folder = Folder::new("resize");
    let mut store = Store::open(folder.path(), 20_000_000).expect("opens");
    fill(&mut store, 0);
    let usage = store.usage().expect("usage");

    let too_small = usage + DATA_RESERVE_BYTES - 1;
    assert_eq!(store.set_budget(too_small), Err(StoreError::BudgetTooSmall));
    assert_eq!(store.budget(), 20_000_000);

    store
        .set_budget(30_000_000)
        .expect("a larger budget applies");
    assert_eq!(store.budget(), 30_000_000);
    let next = fill(&mut store, 10_000);
    assert!(next > 10_000, "nothing more fitted after the increase");
}

#[test]
fn releases_free_space_so_that_a_smaller_budget_holds() {
    let folder = Folder::new("shrink");
    let mut store = Store::open(folder.path(), 30_000_000).expect("opens");
    let last = fill(&mut store, 0);
    for key in 1..last {
        store
            .write(Purpose::Completion, |transaction| {
                transaction.delete_record(Collection::ClientIds, &key.to_be_bytes())
            })
            .expect("deleted");
    }
    store
        .set_budget(10_000_000)
        .expect("the smaller budget applies");
    assert!(
        folder.size_on_disk() <= 10_000_000,
        "{}",
        folder.size_on_disk()
    );
}

#[test]
fn does_not_open_with_a_budget_below_use_and_reserve() {
    let folder = Folder::new("low-start");
    fill(
        &mut Store::open(folder.path(), 20_000_000).expect("opens"),
        0,
    );
    let outcome = Store::open(folder.path(), 9_000_000);
    assert!(
        matches!(outcome, Err(OpenError::BudgetTooSmall)),
        "{outcome:?}"
    );
}

/// What is in use fits under the smaller budget, and the reserve does not fit beside it.
#[test]
fn does_not_open_with_a_smaller_budget_that_leaves_less_than_the_reserve() {
    let folder = Folder::new("lowered-while-stopped");
    let mut store = Store::open(folder.path(), 20_000_000).expect("opens");
    for key in 0..16_u32 {
        store
            .write(Purpose::NewWork, |transaction| {
                let value = vec![7; MAXIMUM_STORED_VALUE_BYTES];
                transaction.put_record(Collection::ClientIds, &key.to_be_bytes(), &value)
            })
            .expect("stored");
    }
    drop(store);

    let outcome = Store::open(folder.path(), 9_000_000);

    assert!(
        matches!(outcome, Err(OpenError::BudgetTooSmall)),
        "{outcome:?}"
    );
    Store::open(folder.path(), 20_000_000).expect("the old budget still opens it");
}

#[test]
fn refuses_more_changes_in_one_transaction_than_the_limit() {
    let folder = Folder::new("changes");
    let mut store = open(&folder);
    let mut put_many = |count: usize| {
        store.write(Purpose::NewWork, |transaction| {
            for key in 0..count {
                transaction.put_record(Collection::ClientIds, &key.to_be_bytes(), b"")?;
            }
            Ok(())
        })
    };
    assert_eq!(put_many(MAXIMUM_TRANSACTION_CHANGES), Ok(()));
    assert_eq!(
        put_many(MAXIMUM_TRANSACTION_CHANGES + 1),
        Err(StoreError::TooLarge)
    );
}

#[test]
fn never_initializes_over_an_emptied_or_missing_database() {
    let folder = Folder::new("emptied");
    save(&mut open(&folder), b"one", SECRET).expect("saved");
    fs::write(folder.file(DATABASE_FILE), b"").expect("emptied");
    assert_refused_unchanged(&folder, OpenError::Damaged);

    let folder = Folder::new("missing");
    save(&mut open(&folder), b"one", SECRET).expect("saved");
    fs::remove_file(folder.file(DATABASE_FILE)).expect("removed");
    fs::write(folder.file(&format!("{DATABASE_FILE}-wal")), SECRET).expect("a log without it");
    assert_refused_unchanged(&folder, OpenError::Damaged);
}

#[test]
fn starts_again_after_an_interrupted_first_setup() {
    let folder = Folder::new("first-setup");
    fs::write(
        folder.file(&format!("{DATABASE_FILE}.new")),
        b"half written",
    )
    .expect("left over");
    let mut store = open(&folder);
    save(&mut store, b"one", b"1").expect("saved");
    assert!(
        !folder
            .contents()
            .contains_key(&format!("{DATABASE_FILE}.new"))
    );
}

#[test]
fn refuses_a_value_or_a_transaction_beyond_its_size_limit() {
    let folder = Folder::new("sizes");
    let mut store = open(&folder);
    let largest = vec![0_u8; MAXIMUM_STORED_VALUE_BYTES];
    save(&mut store, b"largest", &largest).expect("the largest value");
    let too_large = vec![0_u8; MAXIMUM_STORED_VALUE_BYTES + 1];
    assert_eq!(
        save(&mut store, b"more", &too_large),
        Err(StoreError::TooLarge)
    );
    let longest_key = [1_u8; MAXIMUM_STORED_KEY_BYTES];
    save(&mut store, &longest_key, b"").expect("the longest key");

    let too_much_at_once = store.write(Purpose::NewWork, |transaction| {
        for key in 0..4_u8 {
            transaction.put_record(Collection::ClientIds, &[key], &largest)?;
        }
        Ok(())
    });

    assert_eq!(too_much_at_once, Err(StoreError::TooLarge));
}

/// Runs only in the process started by the next test.
#[test]
fn child_saves_until_the_disk_refuses() {
    let Some(path) = std::env::var_os(FULL_DISK_FOLDER) else {
        return;
    };
    let mut store = Store::open(path.as_ref(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    let value = vec![3_u8; 50_000];
    for key in 0..1_000_u32 {
        let outcome = store.write(Purpose::NewWork, |transaction| {
            transaction.put_record(Collection::ClientIds, &key.to_be_bytes(), &value)
        });
        let line = match outcome {
            Ok(()) => format!("saved {key}"),
            Err(error) => format!("failed {key} {error:?}"),
        };
        report(&line);
        if line.starts_with("failed") {
            return;
        }
    }
}

#[test]
fn reports_failure_when_the_disk_refuses_to_finish_a_save() {
    let folder = Folder::new("full-disk");
    let output = run_again_with_file_size_limit("child_saves_until_the_disk_refuses", 2_048)
        .env(FULL_DISK_FOLDER, folder.path())
        .output()
        .expect("the child runs");
    let lines = String::from_utf8_lossy(&output.stdout);
    let saved_keys: Vec<u32> = lines
        .lines()
        .filter_map(|line| line.strip_prefix("saved ")?.parse().ok())
        .collect();
    let failed = lines.lines().find_map(|line| line.strip_prefix("failed "));
    assert!(failed.is_some(), "no save failed: {lines}");

    let mut store = open(&folder);
    let present = store
        .read(|transaction| transaction.count_records(Collection::ClientIds))
        .expect("counted");
    assert_eq!(
        present,
        saved_keys.len(),
        "a refused save is present: {lines}"
    );
    for key in saved_keys {
        let value = store
            .read(|transaction| transaction.record(Collection::ClientIds, &key.to_be_bytes()))
            .expect("read");
        assert!(value.is_some(), "confirmed save {key} is lost");
    }
    store
        .write(Purpose::Completion, |transaction| {
            transaction.put_record(Collection::Results, b"result", b"sent")
        })
        .expect("accepted work finishes once the disk has room");
}

const SYNC_MARKER: &str = "SIG_COMM_FAIL_SYNC_MARKER";
const SYNC_FOLDER: &str = "SIG_COMM_FAIL_SYNC_FOLDER";

/// Builds a library that makes every disk sync fail while the marker file exists.
fn build_sync_failure_library(folder: &Folder) -> std::path::PathBuf {
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/fail_sync.c");
    let (library, options): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("fail_sync.dylib", &["-dynamiclib"])
    } else {
        ("fail_sync.so", &["-shared", "-fPIC", "-ldl"])
    };
    let library = folder.file(library);
    let built = std::process::Command::new("cc")
        .arg(source)
        .args(options)
        .arg("-o")
        .arg(&library)
        .status()
        .expect("the C compiler runs");
    assert!(built.success());
    library
}

/// Runs only in the process started by the next test.
#[test]
fn child_saves_while_syncing_fails() {
    let (Some(path), Some(marker)) = (std::env::var_os(SYNC_FOLDER), std::env::var_os(SYNC_MARKER))
    else {
        return;
    };
    let mut store = Store::open(path.as_ref(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    save(&mut store, b"before", b"1").expect("syncing works");
    fs::write(&marker, b"").expect("syncing now fails");

    let outcome = save(&mut store, b"during", SECRET);

    fs::remove_file(&marker).expect("syncing works again");
    assert_eq!(
        outcome,
        Err(StoreError::Unavailable),
        "a save was confirmed without a sync"
    );
    assert_eq!(
        save(&mut store, b"after", b"3"),
        Err(StoreError::Unavailable)
    );
    report("checked");
}

#[test]
fn never_confirms_a_save_that_could_not_be_synced() {
    let tools = Folder::new("sync-tools");
    let data = Folder::new("sync-data");
    let preload = if cfg!(target_os = "macos") {
        "DYLD_INSERT_LIBRARIES"
    } else {
        "LD_PRELOAD"
    };

    let output = support::run_again("child_saves_while_syncing_fails")
        .env(preload, build_sync_failure_library(&tools))
        .env(SYNC_MARKER, tools.file("marker"))
        .env(SYNC_FOLDER, data.path())
        .output()
        .expect("the child runs");

    let report = String::from_utf8_lossy(&output.stdout);
    assert!(report.contains("checked"), "{report}");
    let store = open(&data);
    assert_eq!(saved(&store, b"before").as_deref(), Some(&b"1"[..]));
    let interrupted = saved(&store, b"during");
    assert!(interrupted.is_none() || interrupted.as_deref() == Some(SECRET));
}
