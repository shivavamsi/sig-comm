mod support;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES, MAXIMUM_STORED_VALUE_BYTES};
use sig_comm_store::{Purpose, Store, StoreError};
use support::{Folder, report, run_again};

const STOP_FOLDER: &str = "SIG_COMM_STOP_FOLDER";
const STOP_FIRST: &str = "SIG_COMM_STOP_FIRST";
const STOPS: u32 = 1_000;
const WORKERS: u32 = 8;
/// Large enough that each half of a change lands on its own pages.
const HALF_BYTES: usize = 6_000;

fn keys(number: u32) -> [Vec<u8>; 2] {
    [b"left", b"rite"].map(|side| [side.as_slice(), &number.to_be_bytes()].concat())
}

/// Runs only in the processes started by the next test, which stops it at any moment.
#[test]
fn child_saves_in_pairs_until_stopped() {
    let (Some(path), Ok(first)) = (std::env::var_os(STOP_FOLDER), std::env::var(STOP_FIRST)) else {
        return;
    };
    let first: u32 = first.parse().expect("a number");
    let mut store = Store::open(path.as_ref(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    for number in first..first + 100 {
        let [left, right] = keys(number);
        store
            .write(Purpose::NewWork, |transaction| {
                transaction.put_record(Collection::ClientIds, &left, &[1; HALF_BYTES])?;
                report(&format!("saving {number}"));
                transaction.put_record(Collection::ClientIds, &right, &[2; HALF_BYTES])
            })
            .expect("saved");
        report(&format!("saved {number}"));
    }
}

fn start_child(folder: &Path, first: u32) -> Child {
    run_again("child_saves_in_pairs_until_stopped")
        .env(STOP_FOLDER, folder)
        .env(STOP_FIRST, first.to_string())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the child starts")
}

/// Stops the child at a chosen moment and returns the numbers it confirmed and attempted.
fn stop_during_saves(folder: &Path, first: u32, stop: u32) -> (Vec<u32>, Option<u32>) {
    let mut child = start_child(folder, first);
    let output = BufReader::new(child.stdout.take().expect("piped"));
    let (wanted, delay) = if stop.is_multiple_of(2) {
        (
            format!("saving {}", first + stop % 3),
            Duration::from_micros(u64::from(stop * 37 % 9_000)),
        )
    } else {
        (format!("saved {}", first + stop % 3), Duration::ZERO)
    };
    let mut confirmed = Vec::new();
    let mut attempted = None;
    let mut record = |line: &str| {
        if let Some(number) = line.strip_prefix("saving ") {
            attempted = number.parse().ok();
        }
        if let Some(number) = line.strip_prefix("saved ") {
            confirmed.push(number.parse().expect("a number"));
        }
    };
    let mut lines = output.lines();
    let mut reached = false;
    for line in lines.by_ref() {
        let line = line.expect("readable");
        record(&line);
        if line == wanted {
            reached = true;
            break;
        }
    }
    assert!(reached, "the child ended before {wanted}");
    thread::sleep(delay);
    child.kill().expect("stopped");
    child.wait().expect("ended");
    for line in lines {
        record(&line.expect("readable"));
    }
    (confirmed, attempted)
}

fn assert_whole_changes(folder: &Path, confirmed: &[u32], attempted: Option<u32>) {
    let store = Store::open(folder, DEFAULT_DATA_BUDGET_BYTES).expect("opens after a stop");
    let halves = |number: u32| {
        keys(number).map(|key| {
            store
                .read(|transaction| transaction.record(Collection::ClientIds, &key))
                .expect("read")
                .is_some()
        })
    };
    for &number in confirmed {
        assert_eq!(halves(number), [true, true], "confirmed save {number}");
    }
    if let Some(number) = attempted {
        let [left, right] = halves(number);
        assert_eq!(left, right, "save {number} is only partly present");
    }
}

#[test]
fn loses_nothing_confirmed_in_one_thousand_forced_stops() {
    let workers: Vec<_> = (0..WORKERS)
        .map(|worker| {
            thread::spawn(move || {
                let folder = Folder::new("stops");
                let mut confirmed_saves = 0;
                for stop in 0..STOPS / WORKERS {
                    let first = stop * 100;
                    let (confirmed, attempted) =
                        stop_during_saves(folder.path(), first, stop + worker);
                    assert_whole_changes(folder.path(), &confirmed, attempted);
                    confirmed_saves += confirmed.len();
                    remove_pairs(folder.path(), first);
                }
                confirmed_saves
            })
        })
        .collect();
    let confirmed: usize = workers
        .into_iter()
        .map(|worker| worker.join().expect("passed"))
        .sum();
    assert!(
        confirmed > 500,
        "too few saves were confirmed to prove anything: {confirmed}"
    );
}

fn remove_pairs(folder: &Path, first: u32) {
    let mut store = Store::open(folder, DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    store
        .write(Purpose::Completion, |transaction| {
            for number in first..first + 4 {
                for key in keys(number) {
                    transaction.delete_record(Collection::ClientIds, &key)?;
                }
            }
            Ok(())
        })
        .expect("removed");
}

#[test]
fn lets_accepted_work_finish_while_new_work_floods_the_store() {
    let folder = Folder::new("flood");
    let budget = 14_000_000;
    let mut store = Store::open(folder.path(), budget).expect("opens");
    let value = vec![5_u8; MAXIMUM_STORED_VALUE_BYTES / 4];
    let mut accepted = Vec::new();
    let mut refused = 0;
    for number in 0..400_u32 {
        let outcome = store.write(Purpose::NewWork, |transaction| {
            transaction.put_record(Collection::ClientIds, &number.to_be_bytes(), &value)
        });
        match outcome {
            Ok(()) => accepted.push(number),
            Err(StoreError::Full) => refused += 1,
            Err(other) => panic!("unexpected failure {other:?}"),
        }
        assert!(folder.size_on_disk() <= budget, "{}", folder.size_on_disk());
    }
    assert!(refused > 100, "the store never filled: {refused}");

    for number in &accepted {
        store
            .write(Purpose::Completion, |transaction| {
                transaction.put_record(Collection::Results, &number.to_be_bytes(), &[1; 200])?;
                transaction.delete_record(Collection::ClientIds, &number.to_be_bytes())
            })
            .expect("accepted work completes");
        assert!(folder.size_on_disk() <= budget, "{}", folder.size_on_disk());
    }
}

/// Measured on the reference Mac: `cargo test --release -p sig-comm-store --test forced_stops -- --ignored`
#[test]
#[ignore = "timing depends on the computer and on what else it is doing"]
fn saves_within_fifteen_milliseconds_at_the_99th_percentile() {
    let folder = Folder::new("timing");
    let mut store = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    let value = [8_u8; 2_000];
    let mut durations: Vec<Duration> = (0..1_000_u32)
        .map(|number| {
            let started = Instant::now();
            store
                .write(Purpose::NewWork, |transaction| {
                    transaction.put_record(Collection::ClientIds, &number.to_be_bytes(), &value)
                })
                .expect("saved");
            started.elapsed()
        })
        .collect();
    durations.sort_unstable();
    let (median, high) = (durations[500], durations[990]);
    report(&format!(
        "saves: median {median:?}, 99th percentile {high:?}"
    ));
    assert!(high < Duration::from_millis(15), "{high:?}");
}
