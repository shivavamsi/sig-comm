#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use sig_comm_contract::client::ClientError;
use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::status::StatusReport;
use sig_comm_core::health::DiskEncryption;
use sig_comm_core::host::{Caller, ProtectionFault};
use sig_comm_core::limits::SETTINGS_FILE_BYTES;
use support::{Base, FakeHost, RunningDaemon, set};

const APPS: &str = "[apps.agent]\nuser_id = 502\nchats = [\"alex\"]\n";
const NOT_LINKED: &str = "not linked";

fn daemon_with(settings: &str) -> (Base, Arc<FakeHost>, RunningDaemon) {
    let base = Base::new();
    base.write_settings(settings);
    let host = Arc::new(FakeHost::default());
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    (base, host, daemon)
}

fn reasons(status: &StatusReport) -> Vec<&str> {
    status
        .blocked
        .iter()
        .map(|problem| problem.reason.as_str())
        .collect()
}

/// The status holds exactly one reason besides not being linked, and it contains `expected`.
fn assert_blocked_by(status: &StatusReport, expected: &str) {
    assert!(!status.ready);
    let others: Vec<_> = reasons(status)
        .into_iter()
        .filter(|reason| !reason.contains(NOT_LINKED))
        .collect();
    assert_eq!(others.len(), 1, "{others:?}");
    assert!(
        others[0].contains(expected),
        "{others:?} lacks {expected:?}"
    );
    for problem in &status.blocked {
        assert!(!problem.next_step.is_empty(), "{problem:?}");
    }
}

fn assert_only_not_linked(status: &StatusReport) {
    let reasons = reasons(status);
    assert!(
        reasons.len() == 1 && reasons[0].contains(NOT_LINKED),
        "{reasons:?}"
    );
}

#[test]
fn listens_on_a_socket_only_its_owner_can_reach() {
    let (base, _host, _daemon) = daemon_with("");
    let layout = base.layout();
    for (path, mode) in [
        (layout.run_folder(), 0o700),
        (layout.control_socket(), 0o600),
        (layout.data_folder(), 0o700),
    ] {
        let metadata = fs::metadata(&path).expect("metadata");
        assert_eq!(
            metadata.permissions().mode() & 0o777,
            mode,
            "{}",
            path.display()
        );
    }
}

#[test]
fn answers_root_with_the_reason_it_cannot_work() {
    let (_base, _host, daemon) = daemon_with(APPS);
    let status = daemon.status();
    assert!(!status.ready);
    assert_only_not_linked(&status);
    assert_eq!(status.warnings, Vec::<String>::new());
    let text = format!("{status:?}");
    for identity in ["alex", "agent", "502"] {
        assert!(!text.contains(identity), "{text}");
    }
}

#[test]
fn closes_on_anyone_else_before_reading_and_changes_nothing() {
    let base = Base::new();
    let host = Arc::new(FakeHost::default());
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    assert_blocked_by(&daemon.status(), "no settings file");
    base.write_settings("");

    for caller in [Caller::User(501), Caller::User(1), Caller::Unknown] {
        set(&host.caller, caller);
        for command in [Request::Status {}, Request::Reload {}, Request::Link {}] {
            assert_eq!(
                daemon.ask(command),
                Err(ClientError::BadAnswer),
                "{caller:?}"
            );
        }
    }

    set(&host.caller, Caller::User(0));
    assert_blocked_by(&daemon.status(), "no settings file");
}

#[test]
fn explains_each_fault_in_the_settings_and_recovers_after_reload() {
    let (base, host, daemon) = daemon_with("data_budget_mbb = 50\n");
    assert_blocked_by(&daemon.status(), "data_budget_mbb");

    set(&host.settings_fault, Some(ProtectionFault::Weak));
    assert!(matches!(daemon.reload(), Answer::Refused { .. }));
    assert_blocked_by(&daemon.status(), "protected");
    set(&host.settings_fault, None);

    for (text, expected) in [
        ("data_budget_mb = 1\ndata_budget_mb = 2\n", "line 2"),
        ("status_max_connections = 17\n", "status_max_connections"),
        (
            "sender_messages_per_minute = \"many\"\n",
            "sender_messages_per_minute",
        ),
        (
            "[apps.agent]\nuser_id = 502\nshell = \"sh\"\n",
            "apps.agent.shell",
        ),
        (
            "[apps.agent]\nuser_id = 502\nreceive_own_messages = \"no\"\n",
            "apps.agent.receive_own_messages",
        ),
        (
            "[apps.agent]\nuser_id = 502\nreceive_own_messages = 0\n",
            "apps.agent.receive_own_messages",
        ),
        ("data_budget_mb = 4\n", "data budget"),
    ] {
        base.write_settings(text);
        let Answer::Refused { reason, next_step } = daemon.reload() else {
            panic!("{text:?} was accepted");
        };
        assert!(reason.contains(expected), "{reason:?} lacks {expected:?}");
        assert_ne!(next_step, "");
    }

    base.write_settings(APPS);
    assert!(matches!(daemon.reload(), Answer::Ok { .. }));
    assert_only_not_linked(&daemon.status());
}

#[test]
fn accepts_a_settings_file_of_exactly_the_size_limit_and_no_larger() {
    let comment = |length: u64| {
        format!(
            "#{}\n",
            "x".repeat(usize::try_from(length).expect("small") - 2)
        )
    };
    let (base, _host, daemon) = daemon_with(&comment(SETTINGS_FILE_BYTES));
    assert_only_not_linked(&daemon.status());

    base.write_settings(&comment(SETTINGS_FILE_BYTES + 1));
    assert!(matches!(daemon.reload(), Answer::Refused { .. }));
    assert_only_not_linked(&daemon.status());
}

#[test]
fn stays_up_without_erasing_data_it_cannot_use() {
    for (file, contents, expected) in [
        (
            "sig-comm.db",
            &b"not a database, but the only copy"[..],
            "damaged",
        ),
        ("surprise.txt", b"kept", "unexpected"),
    ] {
        let base = Base::new();
        base.write_settings("");
        fs::create_dir_all(base.layout().data_folder()).expect("folder");
        fs::set_permissions(
            base.layout().data_folder(),
            fs::Permissions::from_mode(0o700),
        )
        .expect("mode");
        let path = base.layout().data_folder().join(file);
        fs::write(&path, contents).expect("written");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("mode");

        let daemon = RunningDaemon::start(&base, Arc::new(FakeHost::default()));
        assert_blocked_by(&daemon.status(), expected);
        let Answer::Refused { reason, .. } = daemon.reload() else {
            panic!("settings cannot take effect over {file}");
        };
        assert!(reason.contains(expected), "{reason:?} lacks {expected:?}");
        assert_blocked_by(&daemon.status(), expected);
        assert_eq!(fs::read(&path).expect("still there"), contents);

        fs::remove_file(&path).expect("repaired by hand");
        assert!(matches!(daemon.reload(), Answer::Ok { .. }));
        assert_only_not_linked(&daemon.status());
    }
}

#[test]
fn warns_about_disk_encryption_without_stopping() {
    let base = Base::new();
    base.write_settings("");
    let host = Arc::new(FakeHost::default());
    set(&host.disk_encryption, DiskEncryption::Off);
    let daemon = RunningDaemon::start(&base, host);
    let warned = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        daemon
            .status()
            .warnings
            .iter()
            .any(|warning| warning.contains("encryption is off"))
    });
    assert!(warned);
}

#[test]
fn starts_ready_although_disk_encryption_cannot_be_determined() {
    let base = Base::new();
    base.write_settings("");
    base.link();
    let host = Arc::new(FakeHost::default());
    set(&host.disk_encryption, DiskEncryption::Unknown);
    let daemon = RunningDaemon::start(&base, host);
    let warned = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        daemon
            .status()
            .warnings
            .iter()
            .any(|warning| warning.contains("cannot be determined"))
    });
    assert!(warned, "{:?}", daemon.status());
    assert!(daemon.status().ready);
}

#[test]
fn refuses_to_start_a_second_daemon_and_keeps_the_first_working() {
    let (base, host, daemon) = daemon_with("");
    let second = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(sig_comm_daemon::serve::serve(
            base.layout(),
            support::surroundings(host),
            sig_comm_core::health::Warnings::default(),
            || {},
            async {},
        ));
    assert_eq!(
        second,
        Err(sig_comm_daemon::serve::StartError::AlreadyRunning)
    );
    assert_only_not_linked(&daemon.status());
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("mode");
}

/// Repairs made by hand take effect with one reload.
fn assert_recovers(daemon: &RunningDaemon) {
    assert!(matches!(daemon.reload(), Answer::Ok { .. }));
    assert_only_not_linked(&daemon.status());
}

#[test]
fn says_when_the_settings_file_cannot_be_read() {
    let base = Base::new();
    base.write_settings("");
    let host = Arc::new(FakeHost::default());
    set(&host.settings_fault, Some(ProtectionFault::Unavailable));
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    assert_blocked_by(&daemon.status(), "cannot be read");

    set(&host.settings_fault, None);
    assert_recovers(&daemon);
}

#[test]
fn waits_until_the_data_folder_is_closed_to_others() {
    let base = Base::new();
    base.write_settings("");
    let data = base.layout().data_folder();
    fs::create_dir(&data).expect("folder");
    set_mode(&data, 0o755);
    let daemon = RunningDaemon::start(&base, Arc::new(FakeHost::default()));
    assert_blocked_by(&daemon.status(), "open to other users");

    set_mode(&data, 0o700);
    assert_recovers(&daemon);
}

#[test]
fn leaves_data_of_a_newer_version_untouched() {
    const VERSION_POSITION: usize = 60;
    let (base, _host, daemon) = daemon_with("");
    drop(daemon);
    let database = base.layout().data_folder().join("sig-comm.db");
    let mut bytes = fs::read(&database).expect("a database");
    bytes[VERSION_POSITION..VERSION_POSITION + 4].copy_from_slice(&99_u32.to_be_bytes());
    fs::write(&database, &bytes).expect("a newer version");

    let daemon = RunningDaemon::start(&base, Arc::new(FakeHost::default()));

    assert_blocked_by(&daemon.status(), "newer version");
    assert_eq!(fs::read(&database).expect("still there"), bytes);
}

#[test]
fn says_when_the_data_folder_cannot_be_made() {
    let base = Base::new();
    base.write_settings("");
    fs::create_dir(base.layout().run_folder()).expect("folder");
    set_mode(&base.layout().run_folder(), 0o700);
    set_mode(base.path(), 0o500);
    let daemon = RunningDaemon::start(&base, Arc::new(FakeHost::default()));
    let status = daemon.status();
    set_mode(base.path(), 0o700);

    assert_blocked_by(&status, "data folder cannot be used");
    assert_recovers(&daemon);
}
