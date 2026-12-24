//! A folder the service writes to may be the service's or the administrator's, and nobody else's.

use std::env;
use std::fs::{self, Permissions};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::process;

use sig_comm_platform::macos::safe_paths::{Destination, check_destination};

#[test]
fn takes_a_service_folder_of_the_administrator_or_the_service_only() {
    let folder = env::temp_dir().join(format!("sc-safe-{}", process::id()));
    fs::create_dir(&folder).expect("made");
    fs::set_permissions(&folder, Permissions::from_mode(0o700)).expect("mode");
    let owner = fs::metadata(&folder).expect("there").uid();
    // Stands for an administrator who is not the owner of the folder.
    let other = owner + 1;
    let is_taken = |service_user, administrator| {
        let expected = Destination::ServiceFolder { service_user };
        check_destination(&folder, &folder, expected, administrator).is_ok()
    };

    assert!(is_taken(None, owner), "the administrator's");
    assert!(is_taken(Some(owner), other), "the service's");
    assert!(!is_taken(Some(other + 1), other), "another account's");
    assert!(!is_taken(None, other), "another account's, with no service");
    for mode in [0o770, 0o707] {
        fs::set_permissions(&folder, Permissions::from_mode(mode)).expect("mode");
        assert!(!is_taken(Some(owner), owner), "{mode:o}");
    }
    fs::remove_dir(&folder).expect("removed");
}
