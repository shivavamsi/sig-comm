mod support;

use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::process::Command;

use sig_comm_platform::private_files::{
    PrivateFileError, effective_user_id, open_private_file, prepare_private_folder,
    verify_private_files,
};
use support::{Folder, mode, owner, set_mode, write_file};

fn us() -> u32 {
    effective_user_id()
}

fn private_folder(parent: &Folder, name: &str) -> std::path::PathBuf {
    let folder = parent.file(name);
    prepare_private_folder(&folder, us()).expect("prepared");
    folder
}

#[test]
fn creates_a_missing_folder_for_the_owner_only() {
    let base = Folder::new("create");
    let folder = private_folder(&base, "data");
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(owner(&folder), us());
    assert_eq!(prepare_private_folder(&folder, us()), Ok(()));
}

#[test]
fn refuses_a_link_or_a_file_where_a_folder_belongs() {
    let base = Folder::new("folder-kind");
    let target = private_folder(&base, "elsewhere");
    set_mode(&target, 0o755);
    symlink(&target, base.file("data")).expect("a link");
    write_file(&base.file("logs"), "keep", 0o600);

    assert_eq!(
        prepare_private_folder(&base.file("data"), us()),
        Err(PrivateFileError::Link)
    );
    assert_eq!(
        prepare_private_folder(&base.file("logs"), us()),
        Err(PrivateFileError::NotAFolder)
    );

    assert_eq!(mode(&target), 0o755);
    assert_eq!(fs::read_to_string(base.file("logs")).expect("read"), "keep");
}

#[test]
fn refuses_another_owners_folder_and_does_not_create_one_for_them() {
    let base = Folder::new("owner");
    let folder = private_folder(&base, "data");
    let someone_else = us() + 1;

    assert_eq!(
        prepare_private_folder(&folder, someone_else),
        Err(PrivateFileError::WrongOwner)
    );
    assert_eq!(
        prepare_private_folder(&base.file("new"), someone_else),
        Err(PrivateFileError::WrongOwner)
    );
    assert!(!base.file("new").exists());
}

#[test]
fn refuses_a_folder_others_could_use_and_leaves_its_mode() {
    let base = Folder::new("weak-folder");
    let folder = private_folder(&base, "data");
    for weak in [0o755, 0o750, 0o770, 0o701, 0o500] {
        set_mode(&folder, weak);
        assert_eq!(
            prepare_private_folder(&folder, us()),
            Err(PrivateFileError::WrongPermissions),
            "{weak:o}"
        );
        assert_eq!(mode(&folder), weak);
    }
    set_mode(&folder, 0o700);
}

#[test]
fn accepts_only_the_expected_private_files() {
    let base = Folder::new("files");
    let folder = private_folder(&base, "data");
    let allowed = ["one.db", "one.db-wal"];
    write_file(&folder.join("one.db"), "", 0o600);
    assert_eq!(verify_private_files(&folder, us(), &allowed), Ok(()));
    assert_eq!(
        verify_private_files(&folder, us() + 1, &allowed),
        Err(PrivateFileError::WrongOwner)
    );

    write_file(&folder.join("surprise"), "", 0o600);
    assert_eq!(
        verify_private_files(&folder, us(), &allowed),
        Err(PrivateFileError::UnexpectedFile)
    );
    fs::remove_file(folder.join("surprise")).expect("removed");

    for weak in [0o644, 0o640, 0o604, 0o700] {
        set_mode(&folder.join("one.db"), weak);
        assert_eq!(
            verify_private_files(&folder, us(), &allowed),
            Err(PrivateFileError::WrongPermissions),
            "{weak:o}"
        );
        assert_eq!(mode(&folder.join("one.db")), weak);
    }
    set_mode(&folder.join("one.db"), 0o600);

    symlink(base.file("target"), folder.join("one.db-wal")).expect("a link");
    assert_eq!(
        verify_private_files(&folder, us(), &allowed),
        Err(PrivateFileError::Link)
    );
    fs::remove_file(folder.join("one.db-wal")).expect("removed");

    fs::create_dir(folder.join("one.db-wal")).expect("a folder in the way");
    assert_eq!(
        verify_private_files(&folder, us(), &allowed),
        Err(PrivateFileError::NotAFile)
    );
}

#[test]
fn opens_a_private_file_for_appending_and_nothing_else() {
    let base = Folder::new("open");
    let folder = private_folder(&base, "logs");
    let path = folder.join("events.log");

    open_private_file(&path, us())
        .expect("created")
        .write_all(b"one\n")
        .expect("written");
    open_private_file(&path, us())
        .expect("opened again")
        .write_all(b"two\n")
        .expect("appended");
    assert_eq!(fs::read_to_string(&path).expect("read"), "one\ntwo\n");
    assert_eq!(mode(&path), 0o600);

    assert_eq!(
        open_private_file(&path, us() + 1).err(),
        Some(PrivateFileError::WrongOwner)
    );
    set_mode(&path, 0o640);
    assert_eq!(
        open_private_file(&path, us()).err(),
        Some(PrivateFileError::WrongPermissions)
    );

    let link = folder.join("linked.log");
    write_file(&base.file("target"), "untouched", 0o600);
    symlink(base.file("target"), &link).expect("a link");
    assert_eq!(
        open_private_file(&link, us()).err(),
        Some(PrivateFileError::Link)
    );
    assert_eq!(
        fs::read_to_string(base.file("target")).expect("read"),
        "untouched"
    );
}

/// Needs a `sudo` ticket. The built-in `nobody` account serves as the other one:
/// `SIG_COMM_OTHER_ACCOUNT=nobody cargo test -p sig-comm-platform --test private_files -- --ignored`
#[test]
#[ignore = "needs sudo to run as another account"]
fn another_account_cannot_read_private_files() {
    let account = std::env::var("SIG_COMM_OTHER_ACCOUNT").expect("the other account's name");
    // Under /tmp the other account can reach the folder, so only the folder's mode stops it.
    let base = Folder::inside(std::path::Path::new("/tmp"), "other-account");
    set_mode(base.path(), 0o755);
    write_file(&base.file("public"), "readable", 0o644);
    let folder = private_folder(&base, "data");
    write_file(&folder.join("secret"), "private", 0o600);
    let read = |path: &std::path::Path| {
        Command::new("sudo")
            .args(["-n", "-u", &account, "cat"])
            .arg(path)
            .output()
            .expect("sudo runs")
    };

    let control = read(&base.file("public"));
    assert!(
        control.status.success(),
        "the control read failed, so nothing is proven: {}",
        String::from_utf8_lossy(&control.stderr)
    );
    assert!(!read(&folder.join("secret")).status.success());
}
