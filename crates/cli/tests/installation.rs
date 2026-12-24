//! The installation contract: what is put where, who owns it, and what is refused with nothing
//! changed.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod mac;

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use mac::{ANSWER, FakeMac, completed, refusal};
use sig_comm_cli::commands::uninstall;
use sig_comm_cli::machine::Waiting;
use sig_comm_core::installation::System;
use sig_comm_platform::private_files::effective_user_id;

const APPLICATION: &str = "Library/Application Support/sig-comm";
const COMMAND: &str = "usr/local/bin/sig-comm";
const START_SETTINGS: &str = "Library/LaunchDaemons/com.sig-comm.daemon.plist";
const WHEEL: u32 = 0;
const SERVICE_ID: u32 = 450;

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path)
        .expect("there")
        .permissions()
        .mode()
        & 0o7777
}

fn inside(name: &str) -> String {
    format!("{APPLICATION}/{name}")
}

#[test]
fn puts_each_item_where_the_contract_says_with_its_owner_and_mode() {
    let mac = FakeMac::new();
    let outcome = mac.install();
    assert!(completed(&outcome).ends_with(ANSWER), "{outcome:?}");

    let root = effective_user_id();
    let administrators = (root, WHEEL);
    let service = (SERVICE_ID, SERVICE_ID);
    for (path, owner, permissions) in [
        (COMMAND.to_owned(), administrators, 0o755),
        (START_SETTINGS.to_owned(), administrators, 0o644),
        (APPLICATION.to_owned(), administrators, 0o755),
        (inside("bin/sig-commd"), administrators, 0o755),
        (inside("settings.toml"), (root, SERVICE_ID), 0o640),
        (inside("installation.json"), administrators, 0o600),
        (inside("data"), service, 0o700),
        (inside("logs"), service, 0o700),
        (inside("run"), service, 0o700),
    ] {
        let at = mac.on_disk(&path);
        assert_eq!(mac.owner(&at), Some(owner), "{path}");
        assert_eq!(mode(&at), permissions, "{path}");
    }
    // Made by root and open to no one else, who could otherwise hold the lock against root.
    assert_eq!(mode(&mac.paths().lock_file()), 0o600);
    let installed = |path: &str| fs::read(mac.on_disk(path)).expect("installed");
    assert_eq!(installed(COMMAND), b"sig-comm first");
    assert_eq!(installed(&inside("bin/sig-commd")), b"sig-commd first");
    assert_eq!(installed(&inside("settings.toml")), b"");
    let state = mac.state.borrow();
    assert_eq!(state.user_account, Some(SERVICE_ID));
    assert!(state.is_running);
}

#[test]
fn starts_the_service_at_every_start_and_at_most_once_in_ten_seconds() {
    let mac = FakeMac::new();
    completed(&mac.install());
    let settings = fs::read_to_string(mac.on_disk(START_SETTINGS)).expect("installed");
    let daemon = format!("/{}", inside("bin/sig-commd"));
    for entry in [
        "<key>Label</key><string>com.sig-comm.daemon</string>".to_owned(),
        format!("<key>ProgramArguments</key><array><string>{daemon}</string></array>"),
        "<key>UserName</key><string>_sigcomm</string>".to_owned(),
        "<key>GroupName</key><string>_sigcomm</string>".to_owned(),
        "<key>RunAtLoad</key><true/>".to_owned(),
        "<key>KeepAlive</key><true/>".to_owned(),
        "<key>ThrottleInterval</key><integer>10</integer>".to_owned(),
        "<key>ExitTimeOut</key><integer>10</integer>".to_owned(),
    ] {
        assert!(settings.contains(&entry), "{entry} is missing");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn gives_macos_start_settings_it_can_read() {
    let mac = FakeMac::new();
    completed(&mac.install());
    let checked = std::process::Command::new("/usr/bin/plutil")
        .arg("-lint")
        .arg(mac.on_disk(START_SETTINGS))
        .output()
        .expect("plutil runs");
    assert!(checked.status.success(), "{checked:?}");
}

/// Something that makes installing refuse, set up on a fresh computer.
type Obstacle = (&'static str, fn(&FakeMac));

#[test]
fn refuses_before_anything_is_changed() {
    let obstacles: [Obstacle; 14] = [
        ("no administrator rights", |mac| {
            mac.state.borrow_mut().is_root = false;
        }),
        ("macOS 26", |mac| {
            mac.state.borrow_mut().system = Some(System {
                major: 26,
                is_apple_silicon: true,
            });
        }),
        ("an Intel Mac", |mac| {
            mac.state.borrow_mut().system = Some(System {
                major: 27,
                is_apple_silicon: false,
            });
        }),
        ("a system that cannot be told", |mac| {
            mac.state.borrow_mut().system = None;
        }),
        ("an account it did not make", |mac| {
            mac.state.borrow_mut().user_account = Some(501);
        }),
        ("a folder above that others can write", |mac| {
            let folder = mac.on_disk("Library");
            fs::set_permissions(folder, Permissions::from_mode(0o775)).expect("mode");
        }),
        ("a link for the application folder", |mac| {
            fs::create_dir_all(mac.on_disk("Library/Application Support")).expect("made");
            fs::create_dir(mac.on_disk("elsewhere")).expect("made");
            symlink(mac.on_disk("elsewhere"), mac.on_disk(APPLICATION)).expect("linked");
        }),
        ("a data folder that no installation made", |mac| {
            fs::create_dir_all(mac.on_disk(&inside("data"))).expect("made");
            fs::write(mac.on_disk(&inside("data/theirs")), "theirs").expect("written");
        }),
        ("a log folder that no installation made", |mac| {
            fs::create_dir_all(mac.on_disk(&inside("logs"))).expect("made");
        }),
        ("a socket folder that no installation made", |mac| {
            fs::create_dir_all(mac.on_disk(&inside("run"))).expect("made");
        }),
        ("a link for the command", |mac| {
            fs::create_dir(mac.on_disk("usr/local/bin")).expect("made");
            symlink("/bin/ls", mac.on_disk(COMMAND)).expect("linked");
        }),
        ("another program where the command goes", |mac| {
            fs::create_dir(mac.on_disk("usr/local/bin")).expect("made");
            fs::write(mac.on_disk(COMMAND), "someone else's").expect("written");
        }),
        ("a missing daemon program", |mac| {
            fs::remove_file(mac.source().join("sig-commd")).expect("removed");
        }),
        ("a link for a program on offer", |mac| {
            fs::remove_file(mac.source().join("sig-commd")).expect("removed");
            symlink("/bin/ls", mac.source().join("sig-commd")).expect("linked");
        }),
    ];
    for (name, obstruct) in obstacles {
        let mac = FakeMac::new();
        obstruct(&mac);
        let before = mac.tree();
        let outcome = mac.install();
        let told = refusal(&outcome);
        assert!(told.contains("Next:"), "{name}: {told}");
        assert_eq!(mac.tree(), before, "{name}");
        assert_eq!(mac.state.borrow().steps, 0, "{name}");
    }
}

#[test]
fn asks_before_removing_and_deletes_only_on_the_typed_word() {
    let mac = FakeMac::new();
    completed(&mac.install());
    mac.state.borrow_mut().waiting = Some(Waiting {
        events: 3,
        unfinished_parts: 2,
    });
    let installed = mac.tree();
    for typed in [&[][..], &["yes"], &["Delete"], &["n"]] {
        let (outcome, shown) = mac.uninstall(typed);
        assert!(
            refusal(&outcome).contains("Nothing was removed"),
            "{typed:?}"
        );
        assert!(shown.contains("waiting for an app: 3."), "{shown}");
        assert!(shown.contains("not sent yet: 2."), "{shown}");
        assert!(shown.contains("`delete`"), "{shown}");
        assert_eq!(mac.tree(), installed, "{typed:?}");
        assert!(mac.state.borrow().is_running);
    }
}

#[test]
fn says_so_when_what_waits_cannot_be_told() {
    let mac = FakeMac::new();
    completed(&mac.install());
    let (_outcome, shown) = mac.uninstall(&[]);
    assert!(shown.contains("cannot be told"), "{shown}");
}

#[test]
fn removes_only_for_an_administrator_at_a_terminal() {
    let mac = FakeMac::new();
    completed(&mac.install());
    let installed = mac.tree();

    mac.state.borrow_mut().is_root = false;
    let (outcome, _) = mac.uninstall(&["delete"]);
    assert!(refusal(&outcome).contains("administrator"), "{outcome:?}");

    mac.state.borrow_mut().is_root = true;
    let mut piped = mac::Typed::new(&["delete"]);
    piped.is_interactive = false;
    let outcome = uninstall::run(&mac.paths(), &mac, &mut piped);
    assert!(refusal(&outcome).contains("terminal"), "{outcome:?}");
    assert_eq!(mac.tree(), installed);
}

#[test]
fn keeps_data_for_root_alone_and_takes_the_rest_away() {
    let mac = FakeMac::new();
    completed(&mac.install());
    fs::write(mac.on_disk(&inside("data/sig-comm.db")), "keys").expect("written");
    fs::write(mac.on_disk(&inside("logs/sig-comm.log")), "a log").expect("written");

    let (outcome, _) = mac.uninstall(&["keep"]);
    assert!(
        completed(&outcome).contains("Linked devices"),
        "{outcome:?}"
    );

    let root = (effective_user_id(), WHEEL);
    for (path, permissions) in [
        (inside("data"), 0o700),
        (inside("data/sig-comm.db"), 0o600),
        (inside("settings.toml"), 0o600),
        (inside("installation.json"), 0o600),
    ] {
        let at = mac.on_disk(&path);
        assert_eq!(mac.owner(&at), Some(root), "{path}");
        assert_eq!(mode(&at), permissions, "{path}");
    }
    for gone in [
        COMMAND.to_owned(),
        START_SETTINGS.to_owned(),
        inside("bin"),
        inside("logs"),
        inside("run"),
    ] {
        assert!(!mac.on_disk(&gone).exists(), "{gone}");
    }
    let state = mac.state.borrow();
    assert_eq!(state.user_account, None);
    assert_eq!(state.group_account, None);
    assert!(!state.is_running);
}

#[test]
fn leaves_nothing_of_its_own_after_deleting() {
    let mac = FakeMac::new();
    completed(&mac.install());
    fs::write(mac.on_disk(&inside("data/sig-comm.db")), "keys").expect("written");

    let (outcome, _) = mac.uninstall(&["delete"]);
    assert!(
        completed(&outcome).contains("Linked devices"),
        "{outcome:?}"
    );
    assert!(!mac.on_disk(APPLICATION).exists());
    assert!(!mac.on_disk(COMMAND).exists());
    assert!(!mac.on_disk(START_SETTINGS).exists());
    assert_eq!(mac.state.borrow().user_account, None);
}

#[test]
fn has_nothing_to_remove_where_nothing_was_installed() {
    let mac = FakeMac::new();
    let before = mac.tree();
    let (outcome, _) = mac.uninstall(&["delete"]);
    assert!(refusal(&outcome).contains("not installed"), "{outcome:?}");
    assert_eq!(mac.tree(), before);
    assert_eq!(mac.state.borrow().steps, 0);
}
