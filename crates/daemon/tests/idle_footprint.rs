//! What the idle daemon uses: memory and processor time while linked, connected and with nothing
//! queued. Signal is simulated, so the network stack of a real connection is missing and the
//! simulation is counted instead. The computer's own network and disk-encryption checks are used.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::os::fd::BorrowedFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use sig_comm_core::health::{DiskEncryption, Warnings};
use sig_comm_core::host::{Account, Caller, HostSystem, ProtectionFault};
use sig_comm_daemon::serve::Surroundings;
use sig_comm_daemon::shutdown::run_until_stopped;
use sig_comm_platform::Host;
use sig_comm_platform::awake_time::SystemClock;
use sig_comm_signal::simulation::SimulatedSignal;
use support::{Base, FakeHost, report, run_again};

const CHILD_FOLDER: &str = "SIG_COMM_FOOTPRINT_FOLDER";
const CONNECTED: &str = "connected";
/// Long enough for the first keys to be made and uploaded.
const WARM_UP: Duration = Duration::from_mins(1);
const MEASURED: Duration = Duration::from_mins(10);
const BETWEEN_SAMPLES: Duration = Duration::from_secs(1);

/// The test's answers about who owns what, and the computer's own about the rest.
#[derive(Default)]
struct MeasuredHost(FakeHost);

impl HostSystem for MeasuredHost {
    fn disk_encryption(&self) -> DiskEncryption {
        Host.disk_encryption()
    }

    fn caller(&self, connection: BorrowedFd<'_>) -> Caller {
        self.0.caller(connection)
    }

    fn account(&self, user_id: u32) -> Account {
        self.0.account(user_id)
    }

    fn open_protected_file(&self, path: &Path) -> Result<File, ProtectionFault> {
        self.0.open_protected_file(path)
    }

    fn has_usable_network(&self) -> bool {
        Host.has_usable_network()
    }
}

fn serve_as_child() -> bool {
    let Ok(folder) = std::env::var(CHILD_FOLDER) else {
        return false;
    };
    let base = Base::existing(PathBuf::from(folder));
    let signal = SimulatedSignal::new(SystemTime::now);
    let watched = signal.clone();
    let surroundings = move || Surroundings {
        signal,
        host: Arc::new(MeasuredHost::default()),
        clock: Arc::new(SystemClock::new()),
    };
    let announce = move || {
        // Ends with the process, so that the daemon is not kept waiting for it.
        thread::spawn(move || {
            while !watched.is_connected() {
                thread::sleep(Duration::from_millis(100));
            }
            report(CONNECTED);
        });
    };
    run_until_stopped(base.layout(), surroundings, Warnings::default(), announce).expect("served");
    true
}

/// The resident memory in kibibytes and the processor time used so far, as `ps` gives them.
fn sample(process: u32) -> (u64, Duration) {
    let listed = Command::new("/bin/ps")
        .args(["-o", "rss=,time=", "-p", &process.to_string()])
        .output()
        .expect("listed");
    let line = String::from_utf8(listed.stdout).expect("text");
    let mut fields = line.split_whitespace();
    let resident = fields
        .next()
        .and_then(|field| field.parse().ok())
        .expect("memory");
    let used = fields.next().expect("processor time");
    let seconds = used.split(':').fold(0.0, |total, part| {
        total * 60.0 + part.parse::<f64>().expect("a number")
    });
    (resident, Duration::from_secs_f64(seconds))
}

#[test]
#[ignore = "takes eleven minutes and depends on the computer"]
fn measures_what_the_idle_daemon_uses() {
    if serve_as_child() {
        return;
    }
    let base = Base::new();
    base.write_settings("");
    base.link_at(SystemTime::now());
    let mut child = run_again("measures_what_the_idle_daemon_uses")
        .arg("--ignored")
        .env(CHILD_FOLDER, base.path())
        .stdout(Stdio::piped())
        .spawn()
        .expect("started");
    let output = BufReader::new(child.stdout.take().expect("piped"));
    assert!(
        output.lines().any(|line| line.expect("read") == CONNECTED),
        "never connected"
    );

    thread::sleep(WARM_UP);
    let started = Instant::now();
    let (mut peak, used_before) = sample(child.id());
    let mut used_after = used_before;
    while started.elapsed() < MEASURED {
        thread::sleep(BETWEEN_SAMPLES);
        let (resident, used) = sample(child.id());
        peak = peak.max(resident);
        used_after = used;
    }
    let elapsed = started.elapsed();
    child.kill().expect("ended");
    child.wait().expect("gone");

    let tenths_of_a_megabyte = peak * 1_024 / 100_000;
    let processor = used_after.saturating_sub(used_before);
    report(&format!(
        "peak resident memory {}.{} MB, processor time {processor:?} in {elapsed:?}, {:.4}% of one core",
        tenths_of_a_megabyte / 10,
        tenths_of_a_megabyte % 10,
        100.0 * processor.as_secs_f64() / elapsed.as_secs_f64()
    ));
}
