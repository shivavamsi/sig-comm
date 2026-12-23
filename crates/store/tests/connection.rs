mod support;

use std::time::{Duration, SystemTime};

use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES};
use sig_comm_core::reconnect::RequestedDelay;
use sig_comm_store::{Purpose, Store, StoreError};
use support::{Folder, fill};

fn open(folder: &Folder) -> Store {
    Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("the store opens")
}

fn time(milliseconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(milliseconds)
}

#[test]
fn has_nothing_saved_at_first() {
    let folder = Folder::new("fresh");
    let store = open(&folder);
    assert_eq!(store.requested_delay(), Ok(None));
    assert_eq!(store.latest_trusted_time(), Ok(None));
}

#[test]
fn keeps_the_delay_signal_asked_for_until_it_is_removed() {
    let folder = Folder::new("delay");
    let first = RequestedDelay::saved(time(1_700_000_060_500), Duration::from_secs(60));
    let second = RequestedDelay::saved(time(1_700_000_120_000), Duration::from_secs(90));
    for delay in [first, second] {
        open(&folder)
            .save_requested_delay(Some(delay))
            .expect("saved");
        assert_eq!(open(&folder).requested_delay(), Ok(Some(delay)));
    }
    open(&folder).save_requested_delay(None).expect("removed");
    assert_eq!(open(&folder).requested_delay(), Ok(None));
}

#[test]
fn keeps_the_last_trusted_time() {
    let folder = Folder::new("trusted");
    open(&folder)
        .save_latest_trusted_time(time(1_700_000_000_123))
        .expect("saved");
    assert_eq!(
        open(&folder).latest_trusted_time(),
        Ok(Some(time(1_700_000_000_123)))
    );
}

/// A full store must not make sig-comm forget to stay away from Signal.
#[test]
fn saves_both_when_no_new_work_fits() {
    let folder = Folder::new("full");
    let mut store = open(&folder);
    fill(&mut store, 0);
    let delay = RequestedDelay::saved(time(5_000), Duration::from_secs(5));
    assert_eq!(store.save_requested_delay(Some(delay)), Ok(()));
    assert_eq!(store.save_latest_trusted_time(time(5_000)), Ok(()));
}

#[test]
fn reports_a_damaged_value_instead_of_guessing() {
    let folder = Folder::new("damaged");
    let mut store = open(&folder);
    for key in [&b"requested-delay"[..], b"trusted-time"] {
        store
            .write(Purpose::Completion, |transaction| {
                transaction.put_record(Collection::ConnectionState, key, b"short")
            })
            .expect("written");
    }
    assert_eq!(store.requested_delay(), Err(StoreError::Unavailable));
    assert_eq!(store.latest_trusted_time(), Err(StoreError::Unavailable));
}
