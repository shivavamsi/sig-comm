//! Which upgrades may start, and how one that stopped is finished or undone.

use sig_comm_core::upgrade::{
    Layouts, Recovery, Stage, UpgradeRefusal, check_upgrade, is_ready_after,
};

const STAGES: [Stage; 7] = [
    Stage::Prepared,
    Stage::Stopped,
    Stage::Installed,
    Stage::Held,
    Stage::TrafficAllowed,
    Stage::Finished,
    Stage::Returned,
];

#[test]
fn undoes_until_traffic_was_allowed_and_only_goes_on_afterwards() {
    let ways: Vec<Recovery> = STAGES.iter().map(|stage| stage.recovery()).collect();
    assert_eq!(
        ways,
        [
            Recovery::Discard,
            Recovery::StartOld,
            Recovery::Restore,
            Recovery::Restore,
            Recovery::Forward,
            Recovery::Forward,
            // The old version is back in place: restoring again would undo what it has done.
            Recovery::Resume,
        ]
    );
}

#[test]
fn takes_only_a_newer_version_that_reads_the_data_that_is_there() {
    let new = Layouts {
        writes: 3,
        reads_from: 2,
    };
    for (old_version, new_version, data, expected) in [
        ("0.1.0", "0.2.0", 2, Ok(())),
        ("0.9.0", "0.10.0", 3, Ok(())),
        ("0.2.0", "0.2.0", 2, Err(UpgradeRefusal::NotNewer)),
        ("0.2.0", "0.1.9", 2, Err(UpgradeRefusal::NotNewer)),
        ("0.1.0", "0.2", 2, Err(UpgradeRefusal::BadVersion)),
        ("0.1.0", "0.2.0-rc1", 2, Err(UpgradeRefusal::BadVersion)),
        ("0.1.0", "0.2.0", 1, Err(UpgradeRefusal::CannotReadData)),
        ("0.1.0", "0.2.0", 4, Err(UpgradeRefusal::CannotReadData)),
    ] {
        assert_eq!(
            check_upgrade(old_version, new_version, data, new),
            expected,
            "{old_version} to {new_version} with layout {data}"
        );
    }
}

#[test]
fn takes_a_held_version_for_ready_when_nothing_new_is_wrong_with_it() {
    let names = |reasons: &[&str]| {
        reasons
            .iter()
            .map(|&reason| reason.to_owned())
            .collect::<Vec<_>>()
    };
    for (before, after, is_ready) in [
        (Some(&[][..]), &["upgrade_held"][..], true),
        (Some(&["not_linked"]), &["not_linked", "upgrade_held"], true),
        // What stopped the old version from working is the reason to upgrade.
        (Some(&["app_expired"]), &["upgrade_held"], true),
        (Some(&[]), &["not_linked", "upgrade_held"], false),
        (
            Some(&["not_linked"]),
            &["data_unavailable", "upgrade_held"],
            false,
        ),
        // Nothing told that the old version was working: only what needs no data to be sound.
        (None, &["upgrade_held"], true),
        (
            None,
            &["not_linked", "unlinked_by_phone", "upgrade_held"],
            true,
        ),
        (None, &["data_unavailable", "upgrade_held"], false),
        (None, &["settings_invalid", "upgrade_held"], false),
        // A version that is not held was not asked to wait, so it is not the one expected.
        (Some(&[]), &[], false),
    ] {
        let was = before.map(names);
        assert_eq!(
            is_ready_after(was.as_deref(), &names(after)),
            is_ready,
            "{before:?} then {after:?}"
        );
    }
}
