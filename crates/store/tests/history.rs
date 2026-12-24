//! What the daemon keeps about its own runs, and how much of its room is in use.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::time::{Duration, SystemTime};

use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES, MAXIMUM_STORED_VALUE_BYTES};
use sig_comm_core::run_history::RunHistory;
use sig_comm_store::{Purpose, Store};
use support::Folder;

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000 + seconds)
}

fn open(folder: &Folder) -> Store {
    Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens")
}

#[test]
fn keeps_the_run_history_over_a_reopen() {
    let folder = Folder::new("runs");
    let mut store = open(&folder);
    assert_eq!(store.run_history(), Ok(RunHistory::default()));
    let mut history = RunHistory::default();
    history.start(at(1));
    history.stop(at(2));
    history.start(at(3));

    store.save_run_history(&history).expect("saved");
    drop(store);

    assert_eq!(open(&folder).run_history(), Ok(history));
}

#[test]
fn tells_how_much_room_is_in_use() {
    let folder = Folder::new("usage");
    let mut store = open(&folder);
    let before = store.used_bytes().expect("read");

    store
        .write(Purpose::NewWork, |transaction| {
            let value = vec![7_u8; MAXIMUM_STORED_VALUE_BYTES];
            transaction.put_record(Collection::ClientIds, b"one", &value)
        })
        .expect("saved");

    let after = store.used_bytes().expect("read");
    assert!(
        before < after && after <= DEFAULT_DATA_BUDGET_BYTES,
        "{before} {after}"
    );
}
