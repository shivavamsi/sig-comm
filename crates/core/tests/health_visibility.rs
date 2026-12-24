//! What is warned about and when, and under which names apps know it.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use sig_comm_core::health::{
    Warning, Warnings, is_long_disconnected, is_release_old, is_storage_nearly_full,
};
use sig_comm_core::readiness::BlockReason;

const DAY: Duration = Duration::from_hours(24);

#[test]
fn warns_after_five_awake_minutes_without_a_connection() {
    let lost = Duration::from_secs(1_000);

    assert!(!is_long_disconnected(lost, lost + Duration::from_secs(299)));
    assert!(is_long_disconnected(lost, lost + Duration::from_secs(300)));
}

#[test]
fn warns_once_the_pinned_release_is_more_than_30_days_old() {
    let published = SystemTime::UNIX_EPOCH + DAY * 20_000;

    assert!(!is_release_old(published, published + DAY * 30));
    assert!(is_release_old(
        published,
        published + DAY * 30 + Duration::from_secs(1)
    ));
    // A clock that is behind says nothing about the release.
    assert!(!is_release_old(published, published - DAY * 40));
}

#[test]
fn warns_when_four_fifths_of_the_room_for_new_work_is_used() {
    assert!(!is_storage_nearly_full(799, 1_000));
    assert!(is_storage_nearly_full(800, 1_000));
    assert!(is_storage_nearly_full(1, 0));
}

#[test]
fn names_each_warning_once_and_describes_it() {
    let warnings = [
        Warning::DiskEncryptionOff,
        Warning::DiskEncryptionUnknown,
        Warning::LogsUnavailable,
        Warning::ClockUncertain,
        Warning::KeyUpkeepOverdue,
        Warning::ReceivingPaused,
        Warning::SendingChallenged,
        Warning::AppQueueFull,
        Warning::AppAccessUnavailable,
        Warning::Disconnected,
        Warning::ReleaseOld,
        Warning::StorageNearlyFull,
    ];

    let names: BTreeSet<&str> = warnings.iter().map(|warning| warning.name()).collect();

    assert_eq!(names.len(), warnings.len());
    assert!(names.contains("disconnected_5_minutes"));
    assert!(names.contains("libsignal_over_30_days"));
    assert!(names.contains("storage_nearly_full"));
    for warning in warnings {
        assert!(warning.description().ends_with('.'), "{}", warning.name());
    }
}

#[test]
fn names_each_fault_that_blocks_and_says_what_to_do() {
    let named = [
        (BlockReason::NotLinked, "not_linked"),
        (BlockReason::DeviceRemoved, "unlinked_by_phone"),
        (BlockReason::SettingsUnreadable, "settings_invalid"),
        (BlockReason::DataDamaged, "data_unavailable"),
        (BlockReason::SignalVersionExpired, "app_expired"),
        (BlockReason::DenialUnsaved, "denial_unsaved"),
    ];

    for (fault, name) in named {
        assert_eq!(fault.warning_name(), name);
        assert_ne!(fault.next_step(), "");
    }
}

#[test]
fn shows_a_warning_only_while_its_fact_holds() {
    let mut warnings = Warnings::default();
    warnings.record_clock(false);
    assert_eq!(
        warnings.active().collect::<Vec<_>>(),
        [Warning::ClockUncertain]
    );

    warnings.record_clock(true);

    assert_eq!(warnings.active().count(), 0);
}
