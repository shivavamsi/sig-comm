#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use sig_comm_platform::accounts::{account_identity, account_name, user_id_of};
use sig_comm_platform::private_files::effective_user_id;
#[cfg(target_os = "macos")]
use support::{Folder, mode, set_mode};

const NO_SUCH_USER: u32 = 3_999_999;

#[test]
fn names_an_account_by_its_user_id() {
    let name = account_name(effective_user_id()).expect("a name");

    assert_eq!(user_id_of(&name), Some(effective_user_id()));
    assert_eq!(account_name(NO_SUCH_USER), None);
}

#[test]
fn has_no_identity_for_a_user_that_does_not_exist() {
    assert_eq!(account_identity(NO_SUCH_USER), None);
}

#[cfg(target_os = "macos")]
#[test]
fn gives_each_account_a_permanent_identity() {
    let own = account_identity(effective_user_id()).expect("an identity");

    assert_eq!(account_identity(effective_user_id()), Some(own));
    assert_ne!(account_identity(0).expect("root has one"), own);
}

/// Elsewhere no identity can be had, so no app is admitted there.
#[cfg(not(target_os = "macos"))]
#[test]
fn has_no_permanent_identity_to_give() {
    assert_eq!(account_identity(effective_user_id()), None);
}

#[cfg(target_os = "macos")]
mod folder_access {
    use std::path::Path;
    use std::process::Command;

    use sig_comm_platform::socket_folder::admit;

    use super::{Folder, mode, set_mode};

    fn access_list(folder: &Path) -> String {
        let listing = Command::new("/bin/ls")
            .arg("-led")
            .arg(folder)
            .output()
            .expect("listed");
        String::from_utf8(listing.stdout).expect("text")
    }

    fn private(name: &str) -> Folder {
        let folder = Folder::new(name);
        set_mode(folder.path(), 0o700);
        folder
    }

    #[test]
    fn lets_exactly_the_named_accounts_and_administrators_enter() {
        let folder = private("admit");

        assert!(admit(folder.path(), &["nobody".to_owned()]));
        let listed = access_list(folder.path());
        assert!(listed.contains("user:nobody allow search"), "{listed}");
        assert!(listed.contains("group:admin allow search"), "{listed}");
        assert!(!listed.contains("write"), "{listed}");

        assert!(admit(folder.path(), &[]));
        let listed = access_list(folder.path());
        assert!(!listed.contains("nobody"), "{listed}");
        assert!(listed.contains("group:admin allow search"), "{listed}");
        assert_eq!(mode(folder.path()), 0o700);
    }

    #[test]
    fn refuses_a_name_that_could_be_read_as_anything_else() {
        let folder = private("odd-name");
        assert!(admit(folder.path(), &[]));
        let before = access_list(folder.path());

        for name in ["", "-N", "two words", "group:admin", "a,b"] {
            assert!(!admit(folder.path(), &[name.to_owned()]), "{name:?}");
        }
        assert_eq!(access_list(folder.path()), before);
    }

    #[test]
    fn says_when_it_cannot_be_done() {
        let folder = private("missing");

        assert!(!admit(&folder.file("not-there"), &[]));
        assert!(!admit(folder.path(), &["sig-comm-no-such-user".to_owned()]));
    }
}
