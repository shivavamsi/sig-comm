//! Installing and removing may stop anywhere. Running the command again finishes it, and neither
//! touches what sig-comm did not make.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod mac;

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use mac::{Entry, FakeMac, completed, refusal};

const APPLICATION: &str = "Library/Application Support/sig-comm";

fn inside(mac: &FakeMac, name: &str) -> std::path::PathBuf {
    mac.on_disk(&format!("{APPLICATION}/{name}"))
}

/// The disk without what differs from one temporary folder to the next.
fn outline(mac: &FakeMac) -> (Vec<Entry>, Option<u32>, Option<u32>, bool) {
    let state = mac.state.borrow();
    (
        mac.tree(),
        state.user_account,
        state.group_account,
        state.is_running,
    )
}

#[test]
fn finishes_an_install_that_stopped_at_any_step() {
    let whole = FakeMac::new();
    completed(&whole.install());
    let steps = whole.state.borrow().steps;
    let expected = outline(&whole);
    assert!(steps > 10, "{steps}");

    for failing in 1..=steps {
        let mac = FakeMac::new();
        mac.state.borrow_mut().fails_at = Some(failing);
        let told = mac.install();
        assert!(refusal(&told).contains("again"), "step {failing}: {told:?}");

        mac.state.borrow_mut().fails_at = None;
        completed(&mac.install());
        assert_eq!(outline(&mac), expected, "after stopping at step {failing}");
    }
}

#[test]
fn finishes_a_removal_that_stopped_at_any_step() {
    for choice in ["keep", "delete"] {
        let installed = || {
            let mac = FakeMac::new();
            completed(&mac.install());
            fs::write(inside(&mac, "data/sig-comm.db"), "keys").expect("written");
            mac.state.borrow_mut().steps = 0;
            mac
        };
        let whole = installed();
        completed(&whole.uninstall(&[choice]).0);
        let steps = whole.state.borrow().steps;
        let expected = outline(&whole);
        assert!(steps >= 2, "{choice}: {steps}");

        for failing in 1..=steps {
            let mac = installed();
            mac.state.borrow_mut().fails_at = Some(failing);
            let (told, _) = mac.uninstall(&[choice]);
            assert!(
                refusal(&told).contains("again"),
                "{choice} {failing}: {told:?}"
            );
            // What it says to run again has to be there to run.
            assert!(mac.paths().command().exists(), "{choice} {failing}");

            mac.state.borrow_mut().fails_at = None;
            completed(&mac.uninstall(&[choice]).0);
            assert_eq!(
                outline(&mac),
                expected,
                "{choice}, stopped at step {failing}"
            );
        }
    }
}

#[test]
fn keeps_the_settings_that_are_there() {
    let mac = FakeMac::new();
    completed(&mac.install());
    fs::write(inside(&mac, "settings.toml"), "# mine\n").expect("written");
    completed(&mac.install());
    let kept = fs::read_to_string(inside(&mac, "settings.toml")).expect("there");
    assert_eq!(kept, "# mine\n");
}

#[test]
fn leaves_another_version_to_upgrade() {
    let mac = FakeMac::new();
    completed(&mac.install());
    let installed = mac.tree();
    mac.offer("second");
    let outcome = mac.install();
    assert!(refusal(&outcome).contains("upgrade"), "{outcome:?}");
    assert_eq!(mac.tree(), installed);
    assert!(mac.state.borrow().is_running);
}

#[test]
fn waits_thirty_seconds_for_the_service_and_no_longer() {
    let mac = FakeMac::new();
    mac.state.borrow_mut().answers = false;
    let outcome = mac.install();
    assert!(refusal(&outcome).contains("30 seconds"), "{outcome:?}");
    assert_eq!(mac.state.borrow().paused, Duration::from_secs(30));

    // The time spent asking a silent service counts too.
    let slow = FakeMac::new();
    slow.state.borrow_mut().answers = false;
    slow.state.borrow_mut().answer_takes = Duration::from_secs(10);
    let outcome = slow.install();
    assert!(refusal(&outcome).contains("30 seconds"), "{outcome:?}");
    assert_eq!(slow.state.borrow().paused, Duration::from_secs(30));
}

#[test]
fn takes_over_data_that_was_kept() {
    let mac = FakeMac::new();
    completed(&mac.install());
    fs::write(inside(&mac, "data/sig-comm.db"), "keys").expect("written");
    completed(&mac.uninstall(&["keep"]).0);

    completed(&mac.install());
    let data = inside(&mac, "data/sig-comm.db");
    // The daemon that started again has added to what was there.
    assert!(fs::read(&data).expect("kept").starts_with(b"keys"));
    assert_eq!(mac.owner(&data), Some((450, 450)));
}

/// Kept data is root's alone. A folder that others can write is not what was kept.
#[test]
fn takes_over_no_data_that_others_could_have_changed() {
    for mode in [0o770, 0o707] {
        let mac = FakeMac::new();
        completed(&mac.install());
        completed(&mac.uninstall(&["keep"]).0);
        fs::set_permissions(inside(&mac, "data"), Permissions::from_mode(mode)).expect("mode");
        let before = outline(&mac);
        let told = mac.install();
        assert!(
            refusal(&told).contains("another user"),
            "{mode:o}: {told:?}"
        );
        assert_eq!(outline(&mac), before, "{mode:o}");
    }
}

#[test]
fn takes_the_first_free_account_id() {
    let mac = FakeMac::new();
    // A user or a group alone is enough to take a number.
    mac.state.borrow_mut().taken_user_ids.insert(450);
    mac.state.borrow_mut().taken_group_ids.insert(451);
    completed(&mac.install());
    assert_eq!(mac.state.borrow().user_account, Some(452));

    let full = FakeMac::new();
    full.state.borrow_mut().taken_user_ids.extend(450..=499);
    let before = full.tree();
    let outcome = full.install();
    assert!(refusal(&outcome).contains("450"), "{outcome:?}");
    assert_eq!(full.tree(), before);
}

/// A repair makes the missing half anew, so no one else may have its number by then.
#[test]
fn repairs_half_an_account_only_while_the_missing_number_is_free() {
    for is_user_missing in [true, false] {
        let half = |mac: &FakeMac| {
            completed(&mac.install());
            let mut state = mac.state.borrow_mut();
            if is_user_missing {
                state.user_account = None;
            } else {
                state.group_account = None;
            }
        };

        let free = FakeMac::new();
        half(&free);
        completed(&free.install());
        assert_eq!(free.state.borrow().user_account, Some(450));
        assert_eq!(free.state.borrow().group_account, Some(450));

        let taken = FakeMac::new();
        half(&taken);
        {
            let mut state = taken.state.borrow_mut();
            if is_user_missing {
                state.taken_user_ids.insert(450);
            } else {
                state.taken_group_ids.insert(450);
            }
            state.steps = 0;
        }
        let before = taken.tree();

        let outcome = taken.install();

        assert!(refusal(&outcome).contains("450"), "{outcome:?}");
        assert_eq!(taken.state.borrow().steps, 0, "something was changed");
        assert_eq!(taken.tree(), before);

        // The way out that the refusal names: the kept data moves to a number that is free.
        assert!(refusal(&outcome).contains("uninstall"), "{outcome:?}");
        completed(&taken.uninstall(&["keep"]).0);
        completed(&taken.install());
        assert_eq!(taken.state.borrow().user_account, Some(451));
        assert_eq!(taken.state.borrow().group_account, Some(451));
    }
}

#[test]
fn removes_nothing_it_did_not_make() {
    let mac = FakeMac::new();
    completed(&mac.install());
    let neighbours = [
        "usr/local/bin/another-program",
        "Library/LaunchDaemons/com.another.plist",
        "Library/Application Support/another",
    ];
    for neighbour in neighbours {
        fs::write(mac.on_disk(neighbour), "theirs").expect("written");
    }
    // The account was replaced by someone else's of the same name.
    mac.state.borrow_mut().user_account = Some(601);
    completed(&mac.uninstall(&["delete"]).0);
    for neighbour in neighbours {
        assert!(mac.on_disk(neighbour).exists(), "{neighbour}");
    }
    assert_eq!(mac.state.borrow().user_account, Some(601));
}

#[test]
fn removes_a_link_planted_in_the_data_without_touching_its_target() {
    for choice in ["keep", "delete"] {
        let mac = FakeMac::new();
        completed(&mac.install());
        let target = mac.on_disk("theirs");
        fs::write(&target, "theirs").expect("written");
        mac.forget_owner(&target);
        std::os::unix::fs::symlink(&target, inside(&mac, "data/planted")).expect("linked");
        fs::hard_link(&target, inside(&mac, "data/twin")).expect("linked");

        completed(&mac.uninstall(&[choice]).0);
        assert_eq!(fs::read(&target).expect("untouched"), b"theirs", "{choice}");
        assert_eq!(mac.owner(&target), None, "{choice}");
        assert!(!inside(&mac, "data/planted").exists(), "{choice}");
        assert!(!inside(&mac, "data/twin").exists(), "{choice}");
    }
}
