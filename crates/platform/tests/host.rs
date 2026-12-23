mod support;

use std::fs;
use std::io::Read;
use std::os::fd::AsFd;
use std::os::unix::fs::symlink;
use std::os::unix::net::{UnixListener, UnixStream};

use sig_comm_core::host::{Account, Caller, ProtectionFault};
use sig_comm_platform::accounts::{AccountFacts, classify, groups_of, look_up, user_id_of};
use sig_comm_platform::caller::peer_user;
use sig_comm_platform::private_files::{effective_group_id, effective_user_id};
use sig_comm_platform::protected_file::{
    Ownership, is_protected_file, is_protected_folder, open_protected_file,
};
use support::{Folder, set_mode, write_file};

#[test]
fn reports_the_user_on_the_other_end_of_a_connection() {
    let folder = Folder::new("peer");
    let path = folder.file("s");
    let listener = UnixListener::bind(&path).expect("bound");
    let client = UnixStream::connect(&path).expect("connected");
    let (server, _) = listener.accept().expect("accepted");

    assert_eq!(peer_user(server.as_fd()), Caller::User(effective_user_id()));
    assert_eq!(peer_user(client.as_fd()), Caller::User(effective_user_id()));
}

#[test]
fn reports_an_unknown_caller_for_something_that_is_not_a_connection() {
    let folder = Folder::new("not-a-socket");
    write_file(&folder.file("plain"), "", 0o600);
    let file = fs::File::open(folder.file("plain")).expect("opened");
    assert_eq!(peer_user(file.as_fd()), Caller::Unknown);
}

fn facts<'a>(user_id: u32, name: &'a str, groups: &'a [u32]) -> AccountFacts<'a> {
    AccountFacts {
        user_id,
        name,
        groups,
        daemon_user: 450,
        administrator_groups: &[80],
        first_ordinary_user: 500,
    }
}

#[test]
fn sorts_accounts_into_ordinary_and_refused_kinds() {
    for (account, expected) in [
        (facts(502, "agent", &[20]), Account::Ordinary),
        (facts(0, "root", &[0, 80]), Account::Root),
        (facts(450, "_sigcomm", &[450]), Account::Service),
        (facts(601, "runner", &[20]), Account::Ordinary),
        (facts(89, "postfix", &[27]), Account::Service),
        (facts(602, "_hidden", &[20]), Account::Service),
        (facts(4_294_967_294, "nobody", &[20]), Account::Service),
        (facts(503, "alex", &[20, 80]), Account::Administrator),
        (facts(504, "sam", &[80]), Account::Administrator),
    ] {
        assert_eq!(classify(&account), expected, "{}", account.name);
    }
}

#[test]
fn looks_up_real_accounts() {
    assert_eq!(look_up(0), Account::Root);
    assert_eq!(look_up(1), Account::Service);
    assert_eq!(
        look_up(effective_user_id()),
        Account::Service,
        "the daemon's own account"
    );
    assert_eq!(look_up(3_999_999), Account::Missing);
    assert_eq!(user_id_of("root"), Some(0));
    assert_eq!(user_id_of("no-such-account-here"), None);
}

#[test]
fn finds_every_group_of_a_real_account() {
    let groups = groups_of("root", 0).expect("root has groups");
    assert!(groups.contains(&0), "{groups:?}");
    if cfg!(target_os = "macos") {
        assert!(groups.contains(&80), "root administers macOS: {groups:?}");
    }
    assert_eq!(groups_of("no-such-account-here", 20), None);
}

#[test]
fn opens_a_settings_file_that_only_its_owner_can_change() {
    let folder = Folder::new("protected");
    let path = folder.file("settings.toml");
    for mode in [0o640, 0o600, 0o440] {
        write_file(&path, "text", mode);
        let mut contents = String::new();
        open_protected_file(&path, effective_user_id(), effective_group_id())
            .unwrap_or_else(|fault| panic!("mode {mode:o}: {fault:?}"))
            .read_to_string(&mut contents)
            .expect("read");
        assert_eq!(contents, "text");
        fs::remove_file(&path).expect("removed");
    }
}

#[test]
fn refuses_a_settings_file_that_is_missing_or_weakly_protected() {
    let folder = Folder::new("weak");
    let path = folder.file("settings.toml");
    let (us, group) = (effective_user_id(), effective_group_id());
    let fault = |owner, group| open_protected_file(&path, owner, group).err();
    assert_eq!(fault(us, group), Some(ProtectionFault::Missing));

    for mode in [0o660, 0o642, 0o644, 0o700] {
        write_file(&path, "text", mode);
        assert_eq!(fault(us, group), Some(ProtectionFault::Weak), "{mode:o}");
    }
    set_mode(&path, 0o640);
    assert_eq!(
        fault(us + 1, group),
        Some(ProtectionFault::Weak),
        "another owner"
    );
    assert_eq!(
        fault(us, group + 1),
        Some(ProtectionFault::Weak),
        "another group"
    );

    for parent_mode in [0o770, 0o702, 0o1777] {
        set_mode(folder.path(), parent_mode);
        assert_eq!(
            fault(us, group),
            Some(ProtectionFault::Weak),
            "parent {parent_mode:o}"
        );
    }
    set_mode(folder.path(), 0o700);
    assert!(open_protected_file(&path, us, group).is_ok());

    fs::rename(&path, folder.file("real.toml")).expect("moved");
    symlink(folder.file("real.toml"), &path).expect("a link");
    assert_eq!(fault(us, group), Some(ProtectionFault::Weak), "a link");
}

fn found(user_id: u32, group_id: u32, mode: u32) -> Ownership {
    Ownership {
        user_id,
        group_id,
        mode,
    }
}

#[test]
fn trusts_a_file_only_from_its_owner_and_group_with_no_more_than_0640() {
    assert!(is_protected_file(found(0, 450, 0o640), 0, 450));
    for refused in [
        found(501, 450, 0o640),
        found(0, 20, 0o640),
        found(0, 450, 0o660),
        found(0, 450, 0o644),
        found(0, 450, 0o4640),
    ] {
        assert!(!is_protected_file(refused, 0, 450), "{refused:?}");
    }
}

#[test]
fn trusts_a_folder_that_nobody_else_can_change() {
    for (folder, is_direct_parent) in [
        (found(0, 0, 0o755), true),
        (found(450, 0, 0o700), true),
        (found(0, 0, 0o1777), false),
    ] {
        assert!(
            is_protected_folder(folder, 450, is_direct_parent),
            "{folder:?}"
        );
    }
    for (folder, is_direct_parent) in [
        (found(501, 0, 0o755), false),
        (found(0, 0, 0o775), false),
        (found(0, 0, 0o757), false),
        (found(0, 0, 0o1777), true),
        (found(450, 0, 0o1777), false),
    ] {
        assert!(
            !is_protected_folder(folder, 450, is_direct_parent),
            "{folder:?} {is_direct_parent}"
        );
    }
}
