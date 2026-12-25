//! The read-only calls of the installer against the Mac the tests run on. Creating the account
//! and loading the service need root, and are tried by hand.

#![cfg(target_os = "macos")]

use sig_comm_platform::macos::{launch_service, service_account, system_version};

#[test]
fn tells_the_version_of_this_mac() {
    let system = system_version::system().expect("a version");
    assert!(system.major >= 11, "{system:?}");
}

#[test]
fn tells_an_account_that_is_there_from_one_that_is_not() {
    let root = service_account::find("root").expect("looked");
    assert_eq!(root.user_id, Some(0));
    let missing = service_account::find("_sig-comm-no-such-account").expect("looked");
    assert_eq!((missing.user_id, missing.group_id), (None, None));
    assert!(!service_account::is_free_user_id(0).expect("looked"));
    assert!(!service_account::is_free_group_id(0).expect("looked"));
}

#[test]
fn has_nothing_to_stop_for_a_service_that_is_not_loaded() {
    launch_service::stop("com.sig-comm.no-such-service").expect("nothing to do");
}
