//! An upgrade may fail or stop at any step, a power cut included. Exactly one version then runs
//! with its own data, and old data never comes back once the new version has taken a message.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod mac;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use mac::{FakeMac, completed, refusal};
use sig_comm_core::VERSION;

const APPLICATION: &str = "Library/Application Support/sig-comm";
const OFFERED: &str = "9.0.0";

fn inside(mac: &FakeMac, name: &str) -> PathBuf {
    mac.on_disk(&format!("{APPLICATION}/{name}"))
}

/// An installation, a release to upgrade it with, and the steps the upgrade takes.
fn ready_to_upgrade() -> (FakeMac, (PathBuf, String)) {
    let mac = FakeMac::new();
    completed(&mac.install());
    fs::write(inside(&mac, "data/sig-comm.db"), "keys\n").expect("written");
    let release = mac.release(OFFERED);
    let mut state = mac.state.borrow_mut();
    state.steps = 0;
    state.traffic.clear();
    drop(state);
    (mac, release)
}

fn steps_of_a_whole_upgrade() -> u32 {
    let (mac, release) = ready_to_upgrade();
    completed(&mac.upgrade(&release));
    let steps = mac.state.borrow().steps;
    assert!(steps > 10, "{steps}");
    steps
}

/// One version runs, from its own programs and data, with nothing of the upgrade left over.
fn assert_settled(mac: &FakeMac, when: &str) {
    let version = mac.installed_version();
    let state = mac.state.borrow();
    assert!(state.is_running, "{when}");
    assert!(!state.is_held, "{when}");
    assert!(!mac.paths().upgrade_folder().exists(), "{when}");
    assert!(!mac.paths().recovery_settings().exists(), "{when}");
    assert!(!mac.paths().layout().hold_marker().exists(), "{when}");
    let command = fs::read_to_string(mac.paths().command()).expect("command");
    let installed = if version == OFFERED { OFFERED } else { "first" };
    assert_eq!(command, format!("sig-comm {installed}"), "{when}");
    let data = fs::read_to_string(inside(mac, "data/sig-comm.db")).expect("data");
    assert!(data.starts_with("keys\n"), "{when}: {data}");
    // Whatever either version took is still there: no copy from before it came back.
    for taken in &state.traffic {
        assert!(
            data.contains(&format!("message to {taken}\n")),
            "{when}: {data}"
        );
    }
    let has_met_new = state.traffic.iter().any(|taken| taken == OFFERED);
    assert!(
        !has_met_new || version == OFFERED,
        "{when}: {:?}",
        state.traffic
    );
    if version == VERSION {
        assert!(!data.contains(OFFERED), "{when}: {data}");
    }
}

#[test]
fn settles_an_upgrade_that_fails_at_any_step() {
    let mut told_of = [false; 2];
    for failing in 1..=steps_of_a_whole_upgrade() {
        let (mac, release) = ready_to_upgrade();
        mac.state.borrow_mut().fails_at = Some(failing);
        let outcome = mac.upgrade(&release);
        mac.state.borrow_mut().fails_at = None;
        let when = format!("failed at step {failing}: {outcome:?}");
        // A single failure is dealt with at once, without anyone asking.
        assert_settled(&mac, &when);
        let is_new = mac.installed_version() == OFFERED;
        told_of[usize::from(is_new)] = true;
        if is_new {
            assert!(completed(&outcome).starts_with("upgraded: "), "{when}");
        } else {
            let told = refusal(&outcome);
            assert!(
                told.starts_with("returned: ") || told.starts_with("refused: "),
                "{when}"
            );
        }
    }
    assert_eq!(told_of, [true, true], "both ends were reached");
}

/// The process stops at the step, as when the power is cut. Then the Mac starts again.
fn stop_at(mac: &FakeMac, release: &(PathBuf, String), step: u32) {
    mac.state.borrow_mut().dies_at = Some(step);
    let stopped = catch_unwind(AssertUnwindSafe(|| mac.upgrade(release)));
    assert!(stopped.is_err(), "step {step} was not reached");
    mac.state.borrow_mut().dies_at = None;
    mac.reboot();
}

#[test]
fn settles_an_upgrade_that_the_power_cut_at_any_step() {
    for stopping in 1..=steps_of_a_whole_upgrade() {
        let (mac, release) = ready_to_upgrade();
        stop_at(&mac, &release, stopping);
        let when = format!("stopped at step {stopping}");

        completed(&mac.recover());
        assert_settled(&mac, &when);
        // Asking again finds nothing left to do.
        let taken = mac.state.borrow().traffic.len();
        completed(&mac.recover());
        assert_eq!(mac.state.borrow().traffic.len(), taken, "{when}");
        assert_settled(&mac, &when);
    }
}

#[test]
fn settles_a_recovery_that_the_power_cut_too() {
    for stopping in 1..=steps_of_a_whole_upgrade() {
        for cut_again in 1.. {
            let (mac, release) = ready_to_upgrade();
            stop_at(&mac, &release, stopping);
            {
                let mut state = mac.state.borrow_mut();
                state.steps = 0;
                state.dies_at = Some(cut_again);
            }
            let stopped = catch_unwind(AssertUnwindSafe(|| mac.recover()));
            mac.state.borrow_mut().dies_at = None;
            if stopped.is_ok() {
                break;
            }
            mac.reboot();
            completed(&mac.recover());
            assert_settled(&mac, &format!("cut at {stopping}, then at {cut_again}"));
        }
    }
}

#[test]
fn says_how_to_recover_and_refuses_other_changes_meanwhile() {
    let (mac, release) = ready_to_upgrade();
    // Far enough for the upgrade to be written down and under way.
    stop_at(&mac, &release, steps_of_a_whole_upgrade() / 2);

    for told in [
        mac.upgrade(&release),
        mac.install(),
        mac.uninstall(&["keep"]).0,
    ] {
        assert!(
            refusal(&told).contains("sudo sig-comm upgrade --recover"),
            "{told:?}"
        );
    }
    completed(&mac.recover());
    completed(&mac.uninstall(&["keep"]).0);
    assert!(!mac.paths().upgrade_folder().exists());
}

#[test]
fn removes_a_hold_that_no_upgrade_accounts_for() {
    let (mac, _) = ready_to_upgrade();
    fs::write(mac.paths().layout().hold_marker(), "").expect("left behind");
    mac.reboot();
    assert!(mac.state.borrow().is_held);
    completed(&mac.recover());
    assert!(!mac.state.borrow().is_held);
}

/// launchd runs the old program, from where the upgrade keeps it, after a restart.
#[test]
fn leaves_macos_the_way_to_finish_after_a_restart() {
    let (mac, release) = ready_to_upgrade();
    stop_at(&mac, &release, steps_of_a_whole_upgrade() / 2);

    let settings = fs::read_to_string(mac.paths().recovery_settings()).expect("there");
    let program = sig_comm_core::layout::InstallPaths::new("/")
        .upgrade_folder()
        .join("old/sig-comm");
    let arguments = format!(
        "<array><string>{}</string><string>upgrade</string><string>--recover</string></array>",
        program.display()
    );
    assert!(settings.contains(&arguments), "{settings}");
    assert!(
        settings.contains("<key>RunAtLoad</key><true/>"),
        "{settings}"
    );
    let kept = mac.paths().upgrade_folder().join("old/sig-comm");
    assert_eq!(fs::read_to_string(kept).expect("kept"), "sig-comm first");
}

/// An upgrade that the power cut with the new version in place, so that recovering has to restore.
fn stopped_with_the_new_version_in_place() -> FakeMac {
    (1..)
        .find_map(|step| {
            let (mac, release) = ready_to_upgrade();
            mac.state
                .borrow_mut()
                .never_ready
                .insert(OFFERED.to_owned());
            stop_at(&mac, &release, step);
            (mac.installed_version() == OFFERED).then_some(mac)
        })
        .expect("a step with the new version in place")
}

/// What cannot be returned to whole is not returned to at all: the data stays as it is.
#[test]
fn restores_nothing_from_a_copy_that_is_gone_or_damaged() {
    let removed: fn(&Path) = |copy| {
        if copy.is_dir() {
            fs::remove_dir_all(copy).expect("removed");
        } else {
            fs::remove_file(copy).expect("removed");
        }
    };
    let emptied: fn(&Path) = |copy| fs::write(copy, "").expect("written");
    let written: fn(&Path) = |copy| fs::write(copy, "damaged").expect("written");
    for (damaged, harm, why) in [
        ("data", removed, "copy of the data is missing"),
        ("data/sig-comm.db", removed, "copy of the data is damaged"),
        ("data/sig-comm.db", emptied, "copy of the data is damaged"),
        ("data/sig-comm.db", written, "copy of the data is damaged"),
        (
            "data/sig-comm.db-wal",
            written,
            "copy of the data is damaged",
        ),
        ("settings.toml", removed, "copy of the data is damaged"),
        (
            "old/sig-commd",
            written,
            "kept copy of sig-commd is damaged",
        ),
    ] {
        let mac = stopped_with_the_new_version_in_place();
        harm(&mac.paths().upgrade_folder().join(damaged));
        let data = fs::read_to_string(inside(&mac, "data/sig-comm.db")).expect("data");

        let told = mac.recover();

        assert!(refusal(&told).contains(why), "{damaged}: {told:?}");
        let kept = fs::read_to_string(inside(&mac, "data/sig-comm.db")).expect("data");
        assert_eq!(kept, data, "{damaged}");
        assert_eq!(mac.installed_version(), OFFERED, "{damaged}");
        assert!(!mac.state.borrow().is_running, "{damaged}");
    }
}

#[test]
fn does_not_start_when_the_data_cannot_be_copied_whole() {
    let (mac, release) = ready_to_upgrade();
    let unreadable = inside(&mac, "data/sig-comm.db-wal");
    fs::write(&unreadable, "more keys").expect("written");
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).expect("mode");

    let told = mac.upgrade(&release);

    assert!(refusal(&told).starts_with("returned: "), "{told:?}");
    assert_eq!(mac.installed_version(), VERSION);
    assert!(unreadable.exists());
    assert_settled(&mac, "with a file that cannot be read");
}
