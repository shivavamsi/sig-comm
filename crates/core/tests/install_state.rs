//! What installing and removing may do, given what is already there.

use sig_comm_core::installation::{
    FoundAccount, InstallRefusal, InstallState, Known, Removal, System, plan_install, plan_removal,
};

const NOTHING: FoundAccount = FoundAccount {
    user_id: None,
    group_id: None,
};

fn ours(user_id: u32) -> FoundAccount {
    FoundAccount {
        user_id: Some(user_id),
        group_id: Some(user_id),
    }
}

fn known(state: InstallState, user_id: u32) -> Known {
    Known {
        state,
        service_user_id: user_id,
        is_same_program: true,
    }
}

#[test]
fn accepts_only_apple_silicon_with_macos_27_or_newer() {
    for (major, is_apple_silicon, is_supported) in [
        (27, true, true),
        (28, true, true),
        (26, true, false),
        (27, false, false),
        (26, false, false),
    ] {
        let system = System {
            major,
            is_apple_silicon,
        };
        assert_eq!(system.is_supported(), is_supported, "{system:?}");
    }
}

#[test]
fn installs_on_a_clean_computer_and_carries_on_where_it_stopped() {
    // Nothing there: a new account ID is wanted.
    assert_eq!(plan_install(None, NOTHING), Ok(None));
    // Stopped halfway: the recorded ID is used again, whether or not the account got made.
    let halfway = known(InstallState::Installing, 450);
    assert_eq!(plan_install(Some(halfway), NOTHING), Ok(Some(450)));
    assert_eq!(plan_install(Some(halfway), ours(450)), Ok(Some(450)));
    let group_only = FoundAccount {
        user_id: None,
        group_id: Some(450),
    };
    assert_eq!(plan_install(Some(halfway), group_only), Ok(Some(450)));
    // Run again once installed, with the same program.
    let installed = known(InstallState::Installed, 450);
    assert_eq!(plan_install(Some(installed), ours(450)), Ok(Some(450)));
}

#[test]
fn refuses_an_account_of_that_name_that_it_did_not_make() {
    assert_eq!(
        plan_install(None, ours(501)),
        Err(InstallRefusal::UnrelatedAccount)
    );
    let halfway = known(InstallState::Installing, 450);
    for found in [
        ours(451),
        FoundAccount {
            user_id: Some(450),
            group_id: Some(20),
        },
    ] {
        assert_eq!(
            plan_install(Some(halfway), found),
            Err(InstallRefusal::UnrelatedAccount),
            "{found:?}"
        );
    }
}

#[test]
fn leaves_a_change_of_version_to_upgrade_and_a_started_removal_to_uninstall() {
    let other_program = Known {
        is_same_program: false,
        ..known(InstallState::Installed, 450)
    };
    assert_eq!(
        plan_install(Some(other_program), ours(450)),
        Err(InstallRefusal::Installed)
    );
    assert_eq!(
        plan_install(Some(known(InstallState::Removing, 450)), ours(450)),
        Err(InstallRefusal::Removing)
    );
    // After a removal that kept the data, a new account is made for it.
    assert_eq!(
        plan_install(Some(known(InstallState::Removed, 450)), NOTHING),
        Ok(None)
    );
}

#[test]
fn removes_only_the_account_it_made() {
    let installed = known(InstallState::Installed, 450);
    assert_eq!(
        plan_removal(Some(installed), ours(450)),
        Ok(Removal { account: true })
    );
    // Gone already, as after a removal that stopped near its end.
    assert_eq!(
        plan_removal(Some(installed), NOTHING),
        Ok(Removal { account: false })
    );
    assert_eq!(
        plan_removal(Some(installed), ours(451)),
        Ok(Removal { account: false })
    );
    assert_eq!(
        plan_removal(None, ours(450)),
        Err(InstallRefusal::NotInstalled)
    );
    assert_eq!(
        plan_removal(Some(known(InstallState::Removed, 450)), NOTHING),
        Err(InstallRefusal::NotInstalled)
    );
}
