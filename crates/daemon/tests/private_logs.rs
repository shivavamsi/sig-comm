use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sig_comm_core::health::DiskEncryption;
use sig_comm_core::limits::{LOG_FILE_BYTES, LOG_FILE_COUNT};
use sig_comm_core::log_event::LogEvent;
use sig_comm_daemon::log_files::{LogFiles, install, record};
use sig_comm_platform::private_files::{
    PrivateFileError, effective_user_id, prepare_private_folder,
};

const SECRET: &str = "SECRET-body-+15550001111";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("sig-comm-logs-{}-{name}", std::process::id()));
        prepare_private_folder(&path, effective_user_id()).expect("prepared");
        Self(path)
    }

    fn files(&self) -> BTreeMap<String, String> {
        fs::read_dir(&self.0)
            .expect("readable")
            .map(|entry| {
                let path = entry.expect("an entry").path();
                let name = path
                    .file_name()
                    .expect("a name")
                    .to_string_lossy()
                    .into_owned();
                (name, fs::read_to_string(path).expect("text"))
            })
            .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ignored = fs::remove_dir_all(&self.0);
    }
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).expect("metadata").permissions().mode() & 0o777
}

/// The only test that installs the process-wide logger.
#[test]
fn writes_our_events_and_drops_what_libraries_log() {
    let folder = Folder::new("events");
    install(&folder.0, effective_user_id()).expect("installed");

    log::error!("{SECRET}");
    log::warn!(target: "libsignal_net::chat", "{SECRET}");
    log::info!(target: "sig-comm::event", "forged {SECRET}");
    record(LogEvent::Started);
    record(LogEvent::DiskEncryptionChecked(DiskEncryption::Off));
    record(LogEvent::Stopping);

    let files = folder.files();
    assert_eq!(files.keys().collect::<Vec<_>>(), ["sig-comm.log"]);
    let lines: Vec<&str> = files["sig-comm.log"].lines().collect();
    let events: Vec<&str> = lines
        .iter()
        .map(|line| line.split_once(' ').expect("a time, then the event").1)
        .collect();
    assert_eq!(
        events,
        [
            "INFO started",
            "WARN disk-encryption state=off",
            "INFO stopping"
        ]
    );
    for line in lines {
        let time = line.split_once(' ').expect("a time").0;
        assert!(
            time.parse::<u64>().expect("seconds") > 1_700_000_000,
            "{line}"
        );
    }
    assert_eq!(mode(&folder.0.join("sig-comm.log")), 0o600);
}

#[test]
fn keeps_five_files_of_two_megabytes_and_drops_the_oldest() {
    let folder = Folder::new("rotation");
    let mut logs = LogFiles::open(&folder.0, effective_user_id()).expect("opened");
    logs.write(LogEvent::Stopping).expect("written");
    let lines_to_overflow = LOG_FILE_BYTES * u64::from(LOG_FILE_COUNT) / 20;

    for _ in 0..lines_to_overflow {
        logs.write(LogEvent::Started).expect("written");
    }

    let files = folder.files();
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        [
            "sig-comm.1.log",
            "sig-comm.2.log",
            "sig-comm.3.log",
            "sig-comm.4.log",
            "sig-comm.log"
        ]
    );
    for (name, contents) in &files {
        assert!(contents.len() as u64 <= LOG_FILE_BYTES, "{name}");
        assert!(
            !contents.contains("stopping"),
            "the oldest line survived in {name}"
        );
        assert_eq!(mode(&folder.0.join(name)), 0o600, "{name}");
    }
    for older in ["sig-comm.1.log", "sig-comm.4.log"] {
        assert!(
            files[older].len() as u64 > LOG_FILE_BYTES - 100,
            "{older} rotated early"
        );
    }
}

#[test]
fn continues_the_current_file_after_a_restart() {
    let folder = Folder::new("restart");
    for _ in 0..2 {
        LogFiles::open(&folder.0, effective_user_id())
            .expect("opened")
            .write(LogEvent::Started)
            .expect("written");
    }
    assert_eq!(folder.files()["sig-comm.log"].lines().count(), 2);
}

#[test]
fn refuses_a_log_file_others_can_read() {
    let folder = Folder::new("weak");
    let path = folder.0.join("sig-comm.log");
    fs::write(&path, "").expect("written");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("mode");
    assert_eq!(
        LogFiles::open(&folder.0, effective_user_id()).err(),
        Some(PrivateFileError::WrongPermissions)
    );
}

#[test]
fn refuses_a_log_folder_others_can_enter_or_that_holds_something_else() {
    let folder = Folder::new("folder");
    let open = || LogFiles::open(&folder.0, effective_user_id()).err();

    fs::write(folder.0.join("notes.txt"), "").expect("written");
    assert_eq!(open(), Some(PrivateFileError::UnexpectedFile));
    fs::remove_file(folder.0.join("notes.txt")).expect("removed");

    fs::set_permissions(&folder.0, fs::Permissions::from_mode(0o755)).expect("mode");
    assert_eq!(open(), Some(PrivateFileError::WrongPermissions));
}
