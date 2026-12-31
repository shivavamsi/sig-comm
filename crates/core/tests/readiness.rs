use std::time::Duration;

use sig_comm_core::host::{Caller, ROOT_USER};
use sig_comm_core::log_event::{LogEvent, Severity};
use sig_comm_core::readiness::{BlockReason, Readiness};
use sig_comm_core::settings::{Problem, SettingsProblem};

#[test]
fn only_the_root_user_may_administer() {
    assert!(Caller::User(ROOT_USER).is_administrator());
    for other in [
        Caller::User(1),
        Caller::User(501),
        Caller::User(u32::MAX),
        Caller::Unknown,
    ] {
        assert!(!other.is_administrator(), "{other:?}");
    }
}

#[test]
fn is_ready_only_without_a_reason_to_be_blocked() {
    assert!(Readiness::default().is_ready());
    let blocked = Readiness::from_iter([BlockReason::NotLinked]);
    assert!(!blocked.is_ready());
    assert_eq!(blocked.reasons(), [BlockReason::NotLinked]);
}

#[test]
fn explains_every_reason_with_a_step_to_take() {
    let problem = SettingsProblem {
        setting: "data_budget_mb".to_owned(),
        problem: Problem::OutOfRange,
    };
    for reason in [
        BlockReason::SettingsMissing,
        BlockReason::SettingsUnprotected,
        BlockReason::SettingsUnreadable,
        BlockReason::SettingsInvalid(problem),
        BlockReason::DataUnexpectedFile,
        BlockReason::DataUnprotected,
        BlockReason::DataDamaged,
        BlockReason::DataNewer,
        BlockReason::DataBudgetTooSmall,
        BlockReason::DataUnavailable,
        BlockReason::NotLinked,
        BlockReason::DeviceRemoved,
        BlockReason::SignalVersionExpired,
        BlockReason::DenialUnsaved,
        BlockReason::UpgradeHeld,
    ] {
        assert!(!reason.description().is_empty(), "{reason:?}");
        assert!(!reason.next_step().is_empty(), "{reason:?}");
    }
}

#[test]
fn logs_the_cause_of_a_block_without_its_details() {
    let reason = BlockReason::SettingsInvalid(SettingsProblem {
        setting: "apps.agent.user_id".to_owned(),
        problem: Problem::Missing,
    });
    assert_eq!(
        LogEvent::Blocked(reason.code()).to_string(),
        "blocked cause=settings-invalid"
    );
    assert_eq!(
        LogEvent::ReloadRefused(reason.code()).to_string(),
        "reload-refused cause=settings-invalid"
    );
    assert_eq!(LogEvent::Reloaded.to_string(), "settings-reloaded");
}

#[test]
fn tells_the_owner_to_upgrade_when_signal_no_longer_accepts_the_version() {
    let reason = BlockReason::SignalVersionExpired;
    assert!(reason.next_step().contains("Upgrade"), "{reason:?}");
    assert_eq!(
        LogEvent::Blocked(reason.code()).to_string(),
        "blocked cause=signal-version-expired"
    );
}

#[test]
fn logs_connection_events_with_durations_and_nothing_else() {
    let ninety = Duration::from_secs(90);
    for (event, line, severity) in [
        (LogEvent::Connected, "connected", Severity::Info),
        (
            LogEvent::Disconnected(ninety),
            "disconnected after_seconds=90",
            Severity::Info,
        ),
        (
            LogEvent::ConnectFailed(ninety),
            "connect-failed retry_in_seconds=90",
            Severity::Warning,
        ),
        (
            LogEvent::ConnectDelayed(ninety),
            "connect-delayed by_seconds=90",
            Severity::Warning,
        ),
        (
            LogEvent::ClockDoubted,
            "clock state=uncertain",
            Severity::Warning,
        ),
        (
            LogEvent::ClockTrusted,
            "clock state=certain",
            Severity::Info,
        ),
        (LogEvent::StopForced, "stop-forced", Severity::Warning),
        (LogEvent::Stalled, "stalled", Severity::Warning),
    ] {
        assert_eq!(event.to_string(), line);
        assert_eq!(event.severity(), severity, "{event}");
    }
}

#[test]
fn says_in_plain_words_how_to_link_when_nothing_is_linked() {
    let reason = BlockReason::NotLinked;
    assert!(!reason.description().contains("daemon"), "{reason:?}");
    assert!(reason.next_step().contains("sig-comm link"), "{reason:?}");
    assert!(reason.next_step().contains("Linked devices"), "{reason:?}");
}

#[test]
fn asks_for_a_new_link_once_the_phone_removed_the_device() {
    let reason = BlockReason::DeviceRemoved;
    assert!(reason.next_step().contains("sig-comm link"), "{reason:?}");
    for (event, line, severity) in [
        (
            LogEvent::DeviceRemoved,
            "blocked cause=device-removed",
            Severity::Warning,
        ),
        (LogEvent::LinkStarted, "linking-started", Severity::Info),
        (LogEvent::Linked, "linked", Severity::Info),
    ] {
        assert_eq!(event.to_string(), line);
        assert_eq!(event.severity(), severity, "{event}");
    }
}

#[test]
fn logs_trust_changes_without_saying_who() {
    for (event, line, severity) in [
        (
            LogEvent::ContactApproved,
            "contact-approved",
            Severity::Info,
        ),
        (LogEvent::ContactRemoved, "contact-removed", Severity::Info),
        (LogEvent::ContactRenamed, "contact-renamed", Severity::Info),
        (
            LogEvent::ContactSuspended,
            "contact-suspended",
            Severity::Warning,
        ),
        (
            LogEvent::ContactVerified,
            "contact-verified",
            Severity::Info,
        ),
        (
            LogEvent::Blocked(BlockReason::DenialUnsaved.code()),
            "blocked cause=denial-unsaved",
            Severity::Warning,
        ),
    ] {
        assert_eq!(event.to_string(), line);
        assert_eq!(event.severity(), severity, "{event}");
    }
}

#[test]
fn logs_what_became_of_a_message_it_could_not_read_without_saying_whose() {
    for (event, line) in [
        (LogEvent::ResendRequested, "message-unreadable repair=asked"),
        (
            LogEvent::RepairUsedUp,
            "message-unreadable repair=limit-reached",
        ),
    ] {
        assert_eq!(event.to_string(), line);
        assert_eq!(event.severity(), Severity::Warning, "{event}");
    }
}

#[test]
fn logs_what_delays_sending_without_saying_to_whom() {
    for (event, line) in [
        (
            LogEvent::SendDelayed(Duration::from_secs(90)),
            "send-delayed by_seconds=90",
        ),
        (
            LogEvent::SendChallenged,
            "send-held cause=verification-required",
        ),
        (LogEvent::SendNotSaved, "send-failed cause=data"),
        // The message itself was sent, so this says only that our other devices lack it.
        (LogEvent::SyncFailed, "sync-failed"),
        (LogEvent::ClearingPostponed, "clearing-postponed cause=data"),
    ] {
        assert_eq!(event.to_string(), line);
        assert_eq!(event.severity(), Severity::Warning, "{event}");
    }
}

#[test]
fn counts_refused_connections_without_saying_who_asked() {
    let event = LogEvent::ConnectionRefused(8);

    assert_eq!(event.to_string(), "connection-refused count=8");
    assert_eq!(event.severity(), Severity::Warning);
}
