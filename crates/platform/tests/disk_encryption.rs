mod support;

use std::time::{Duration, Instant};

use sig_comm_core::health::DiskEncryption;
use sig_comm_platform::disk_encryption::check;
use support::{Folder, write_file};

const LIMIT: Duration = Duration::from_secs(5);

fn answer_of(script: &str, limit: Duration) -> (DiskEncryption, Duration) {
    let folder = Folder::new("fdesetup");
    let program = folder.file("fdesetup");
    write_file(&program, &format!("#!/bin/sh\n{script}\n"), 0o700);
    let started = Instant::now();
    (check(&program, limit), started.elapsed())
}

#[test]
fn reads_on_and_off_from_the_status_command() {
    for (script, expected) in [
        (
            r#"[ "$1" = status ] && echo "FileVault is On.""#,
            DiskEncryption::On,
        ),
        (r#"echo "FileVault is Off.""#, DiskEncryption::Off),
    ] {
        assert_eq!(answer_of(script, LIMIT).0, expected, "{script}");
    }
}

#[test]
fn calls_everything_else_unknown() {
    for script in [
        "echo FileVault is On.; echo Decryption in progress: Percent completed = 40",
        "echo FileVault is On.; exit 1",
        "echo SECRET-unexpected-output",
        "true",
        "echo FileVault is Off. >&2",
        "yes FileVault is On.",
    ] {
        assert_eq!(
            answer_of(script, LIMIT).0,
            DiskEncryption::Unknown,
            "{script}"
        );
    }
}

#[test]
fn calls_a_missing_command_unknown() {
    let missing = std::path::Path::new("/nonexistent/fdesetup");
    assert_eq!(check(missing, LIMIT), DiskEncryption::Unknown);
}

#[test]
fn gives_up_on_a_command_that_does_not_answer() {
    let limit = Duration::from_millis(500);
    for script in [
        "exec sleep 20",
        "sleep 20; echo FileVault is On.",
        "echo FileVault is On.; exec 1>&-; exec sleep 20",
    ] {
        let (answer, waited) = answer_of(script, limit);
        assert_eq!(answer, DiskEncryption::Unknown, "{script}");
        assert!(
            waited < Duration::from_secs(3),
            "{script}: waited {waited:?}"
        );
    }
}

/// Unknown is a supported answer, so this is for a computer known to report its status.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs a Mac whose FileVault status can be read"]
fn gets_an_answer_from_this_computer() {
    use sig_comm_core::host::HostSystem;

    let answer = sig_comm_platform::Host.disk_encryption();
    assert_ne!(answer, DiskEncryption::Unknown);
}
