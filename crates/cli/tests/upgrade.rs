//! An upgrade replaces the installed version with a newer one, or leaves the installed one as it
//! was, and never puts old data back once the new version may have met the network.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod mac;

use std::fs::{self, File};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::Duration;

use mac::{FakeMac, completed, refusal};
use sig_comm_cli::commands::Outcome;
use sig_comm_contract::installation::InstallationRecord;
use sig_comm_contract::upgrade::ReleaseManifest;
use sig_comm_core::VERSION;

const APPLICATION: &str = "Library/Application Support/sig-comm";

fn inside(mac: &FakeMac, name: &str) -> PathBuf {
    mac.on_disk(&format!("{APPLICATION}/{name}"))
}

/// An installation with a contact and a message waiting, as the data would hold them.
fn installed() -> FakeMac {
    let mac = FakeMac::new();
    completed(&mac.install());
    fs::write(inside(&mac, "data/sig-comm.db"), "keys\ncontact\nwaiting\n").expect("written");
    fs::write(inside(&mac, "settings.toml"), "data_budget_mb = 64\n").expect("written");
    mac.state.borrow_mut().traffic.clear();
    mac
}

fn data(mac: &FakeMac) -> String {
    fs::read_to_string(inside(mac, "data/sig-comm.db")).expect("data")
}

fn record(mac: &FakeMac) -> InstallationRecord {
    InstallationRecord::parse(&fs::read(mac.paths().record()).expect("a record")).expect("readable")
}

/// Nothing of an upgrade is left behind.
fn is_cleared(mac: &FakeMac) -> bool {
    !mac.paths().upgrade_folder().exists()
        && !mac.paths().recovery_settings().exists()
        && !mac.paths().layout().hold_marker().exists()
}

/// Refused, with the service left running and nothing on the disk different.
fn refused_without_a_trace(mac: &FakeMac, release: &(PathBuf, String), why: &str) {
    let (tree, steps) = (mac.tree(), mac.state.borrow().steps);
    let outcome = mac.upgrade(release);
    let told = refusal(&outcome);
    assert!(told.starts_with("refused: "), "{told}");
    assert!(told.contains(why), "{why}: {told}");
    assert_eq!(mac.tree(), tree, "{why}");
    assert_eq!(mac.state.borrow().steps, steps, "{why}");
    assert!(mac.state.borrow().is_running, "{why}");
}

#[test]
fn replaces_the_version_and_keeps_what_was_waiting() {
    let mac = installed();
    let release = mac.release("9.0.0");

    let outcome = mac.upgrade(&release);

    let told = completed(&outcome);
    assert_eq!(
        told.lines().next(),
        Some(&*format!("upgraded: {VERSION} -> 9.0.0"))
    );
    assert_eq!(mac.installed_version(), "9.0.0");
    assert_eq!(
        fs::read_to_string(mac.paths().command()).expect("command"),
        "sig-comm 9.0.0"
    );
    let now = record(&mac);
    assert_eq!(now.version, "9.0.0");
    assert_eq!(now.data_layout, 1);
    assert_eq!(now.daemon_sha256, mac::sha256(b"sig-commd 9.0.0"));
    assert_eq!(now.command_sha256, mac::sha256(b"sig-comm 9.0.0"));
    // The new version opened the data, and took its first message only after it was allowed.
    assert_eq!(
        data(&mac),
        "keys\ncontact\nwaiting\nopened by 9.0.0\nmessage to 9.0.0\n"
    );
    assert_eq!(mac.state.borrow().traffic, ["9.0.0"]);
    assert!(mac.state.borrow().is_running);
    assert!(!mac.state.borrow().is_held);
    assert!(is_cleared(&mac));
}

#[test]
fn takes_an_account_that_was_already_blocked_for_ready() {
    let mac = installed();
    mac.state.borrow_mut().blocked = vec!["not_linked".to_owned()];
    completed(&mac.upgrade(&mac.release("9.0.0")));
    assert_eq!(mac.installed_version(), "9.0.0");
}

#[test]
fn returns_the_previous_version_when_the_new_one_is_not_ready_in_a_minute() {
    let mac = installed();
    mac.state
        .borrow_mut()
        .never_ready
        .insert("9.0.0".to_owned());
    let before = data(&mac);

    let outcome = mac.upgrade(&mac.release("9.0.0"));

    let told = refusal(&outcome);
    assert_eq!(
        told.lines().next(),
        Some(&*format!("returned: {VERSION} -> 9.0.0"))
    );
    assert!(told.contains("60 seconds"), "{told}");
    assert_eq!(mac.state.borrow().paused, Duration::from_secs(60));
    assert_eq!(mac.installed_version(), VERSION);
    assert_eq!(record(&mac).version, VERSION);
    // What the new version wrote when it opened the data is gone, and the old one took traffic.
    assert_eq!(data(&mac), format!("{before}message to {VERSION}\n"));
    assert_eq!(mac.state.borrow().traffic, [VERSION]);
    assert!(mac.state.borrow().is_running);
    assert!(is_cleared(&mac));
}

#[test]
fn reports_unfinished_when_the_previous_version_does_not_answer_after_rollback() {
    let mac = installed();
    let release = mac.release("9.0.0");
    mac.state
        .borrow_mut()
        .never_ready
        .insert("9.0.0".to_owned());
    mac.state
        .borrow_mut()
        .cannot_serve
        .insert(VERSION.to_owned());

    let outcome = mac.upgrade(&release);
    let told = refusal(&outcome);
    assert!(told.starts_with("unfinished: "), "{told}");
    assert!(told.contains("upgrade --recover"), "{told}");
    assert!(mac.paths().upgrade_folder().join("record.json").exists());

    mac.state.borrow_mut().cannot_serve.clear();
    assert!(completed(&mac.recover()).starts_with("returned: "));
}

/// The readiness asked while traffic is held says nothing about what is opened afterwards.
#[test]
fn reports_an_unfinished_upgrade_while_the_new_version_does_not_serve() {
    let mac = installed();
    let release = mac.release("9.0.0");
    mac.state
        .borrow_mut()
        .cannot_serve
        .insert("9.0.0".to_owned());

    for outcome in [mac.upgrade(&release), mac.recover()] {
        let told = refusal(&outcome);
        assert!(told.contains("upgrade --recover"), "{told}");
        assert!(told.contains("did not"), "{told}");
        // Traffic was allowed, so there is no way back, and the way forward is kept.
        assert_eq!(mac.installed_version(), "9.0.0");
        assert_eq!(record(&mac).version, VERSION);
        assert!(mac.paths().upgrade_folder().join("record.json").exists());
        assert!(mac.paths().recovery_settings().exists());
        assert!(!mac.state.borrow().is_running);
    }

    mac.state.borrow_mut().cannot_serve.clear();
    let told = mac.recover();

    assert!(completed(&told).starts_with("upgraded: "), "{told:?}");
    assert_eq!(record(&mac).version, "9.0.0");
    assert!(mac.state.borrow().is_running);
    assert!(!mac.state.borrow().is_held);
    assert!(is_cleared(&mac));
}

/// A question asked in time may be answered too late. Such an answer must not commit the upgrade.
#[test]
fn takes_no_answer_that_comes_after_the_minute() {
    let mac = installed();
    let release = mac.release("9.0.0");
    mac.state.borrow_mut().answer_takes = Duration::from_secs(61);

    let told = mac.upgrade(&release);

    assert!(refusal(&told).contains("60 seconds"), "{told:?}");
    assert_eq!(mac.installed_version(), VERSION);
}

#[test]
fn gives_each_question_only_what_is_left_of_the_minute() {
    let mac = installed();
    let release = mac.release("9.0.0");
    mac.state
        .borrow_mut()
        .never_ready
        .insert("9.0.0".to_owned());
    mac.state.borrow_mut().answer_takes = Duration::from_secs(35);

    let told = mac.upgrade(&release);

    assert!(refusal(&told).contains("60 seconds"), "{told:?}");
    // One question before the upgrade, two for the new service and one after rollback.
    let waits = mac.state.borrow().readiness_waits.clone();
    let minute = Duration::from_secs(60);
    assert_eq!(
        waits,
        [minute, minute, Duration::from_millis(24_500), minute]
    );
}

#[test]
fn refuses_a_release_that_is_not_the_one_expected() {
    let mac = installed();
    let (folder, sha256) = mac.release("9.0.0");

    let other = "0".repeat(64);
    refused_without_a_trace(&mac, &(folder.clone(), other), "release.json does not have");

    fs::write(folder.join("sig-commd"), "sig-commd swapped").expect("written");
    refused_without_a_trace(
        &mac,
        &(folder.clone(), sha256.clone()),
        "sig-commd does not match",
    );

    fs::remove_file(folder.join("sig-commd")).expect("removed");
    std::os::unix::fs::symlink(mac.paths().daemon(), folder.join("sig-commd")).expect("linked");
    refused_without_a_trace(&mac, &(folder, sha256), "ordinary file");
}

#[test]
fn refuses_a_version_or_computer_it_cannot_return_from() {
    let mac = installed();
    for older in [VERSION, "0.0.9"] {
        refused_without_a_trace(&mac, &mac.release(older), "not newer");
    }

    let (folder, _) = mac.release("9.0.0");
    let mut manifest =
        ReleaseManifest::parse(&fs::read(folder.join("release.json")).expect("read"))
            .expect("a manifest");
    (manifest.data_layout, manifest.oldest_readable_layout) = (3, 2);
    fs::write(folder.join("release.json"), manifest.to_bytes()).expect("written");
    let newer_layout = (folder, mac::sha256(&manifest.to_bytes()));
    refused_without_a_trace(&mac, &newer_layout, "cannot read the stored data");

    let release = mac.release("9.0.0");
    mac.state.borrow_mut().system = None;
    refused_without_a_trace(&mac, &release, "macOS 27.0");
}

#[test]
fn refuses_without_administrator_rights_or_an_installation_of_its_own() {
    let mac = installed();
    let release = mac.release("9.0.0");
    mac.state.borrow_mut().is_root = false;
    refused_without_a_trace(&mac, &release, "administrator rights");
    mac.state.borrow_mut().is_root = true;

    fs::write(mac.paths().daemon(), "sig-commd put there by hand").expect("written");
    refused_without_a_trace(&mac, &release, "not the one that was installed");

    let empty = FakeMac::new();
    let told = empty.upgrade(&empty.release("9.0.0"));
    assert!(refusal(&told).contains("not installed"), "{told:?}");
}

/// The command that writes an upgrade down is the one that reads it again after a restart.
#[test]
fn refuses_to_upgrade_with_another_version_than_the_installed_one() {
    let mac = installed();
    completed(&mac.upgrade(&mac.release("9.0.0")));
    refused_without_a_trace(&mac, &mac.release("9.1.0"), "installed command");
}

#[test]
fn needs_room_for_one_more_copy_of_the_data_and_programs() {
    let mac = installed();
    fs::write(inside(&mac, "data/sig-comm.db"), "x".repeat(100_000)).expect("written");
    let release = mac.release("9.0.0");
    mac.state.borrow_mut().free_bytes = 99_999;
    let told = mac.upgrade(&release);
    let needed: u64 = refusal(&told)
        .split_once("needs ")
        .and_then(|(_, rest)| rest.split_once(" bytes"))
        .and_then(|(number, _)| number.parse().ok())
        .expect("the room needed");
    assert!(needed > 100_000, "{needed}");

    mac.state.borrow_mut().free_bytes = needed - 1;
    refused_without_a_trace(&mac, &release, "bytes free");
    mac.state.borrow_mut().free_bytes = needed;
    completed(&mac.upgrade(&release));
}

type Run = fn(&FakeMac) -> Outcome;

/// One command at a time: none changes the installation while another does.
#[test]
fn changes_nothing_while_another_command_is_at_work() {
    let mac = installed();
    let release = mac.release("9.0.0");
    let other = File::open(mac.paths().lock_file()).expect("open");
    other.try_lock().expect("locked");
    refused_without_a_trace(&mac, &release, "is running");

    let (tree, steps) = (mac.tree(), mac.state.borrow().steps);
    let commands: [(&str, Run); 4] = [
        ("recover", FakeMac::recover),
        ("install", FakeMac::install),
        ("uninstall, keeping", |mac| mac.uninstall(&["keep"]).0),
        ("uninstall, deleting", |mac| mac.uninstall(&["delete"]).0),
    ];
    for (command, run) in commands {
        let told = run(&mac);
        assert!(refusal(&told).contains("is running"), "{command}: {told:?}");
        assert_eq!(mac.tree(), tree, "{command}");
        assert_eq!(mac.state.borrow().steps, steps, "{command}");
    }
}

fn program(arguments: &[&str]) -> Output {
    mac::output_alone(Command::new(env!("CARGO_BIN_EXE_sig-comm")).args(arguments))
}

#[test]
fn describes_a_release_and_prints_the_checksum_an_upgrade_asks_for() {
    let mac = FakeMac::new();
    let (folder, _) = mac.release("9.0.0");
    let folder_name = folder.to_str().expect("a path");

    let output = program(&["describe-release", folder_name]);

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let written = fs::read(folder.join("release.json")).expect("written");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{}\n", mac::sha256(&written))
    );
    let manifest = ReleaseManifest::parse(&written).expect("a manifest");
    assert_eq!(manifest.version, VERSION);
    assert_eq!(manifest.daemon_sha256, mac::sha256(b"sig-commd 9.0.0"));
    assert_eq!(manifest.command_sha256, mac::sha256(b"sig-comm 9.0.0"));
}

/// Only what the administrator asks for, with the checksum, starts anything.
#[test]
fn takes_no_upgrade_without_both_the_folder_and_the_checksum() {
    for arguments in [
        &["upgrade"][..],
        &["upgrade", "release"],
        &["upgrade", "--sha256", "00"],
        &["upgrade", "release", "--recover"],
        &["upgrade", "--sha256", "00", "--recover"],
    ] {
        let output = program(arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}: {output:?}");
    }
}
