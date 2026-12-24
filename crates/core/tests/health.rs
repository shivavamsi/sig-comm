use sig_comm_core::health::{DiskEncryption, Warning, Warnings};

fn active(warnings: &Warnings) -> Vec<Warning> {
    warnings.active().collect()
}

#[test]
fn warns_while_disk_encryption_is_off_or_unknown_and_clears_when_it_is_on() {
    let mut warnings = Warnings::default();
    assert_eq!(active(&warnings), []);

    warnings.record_disk_encryption(DiskEncryption::Off);
    assert_eq!(active(&warnings), [Warning::DiskEncryptionOff]);

    warnings.record_disk_encryption(DiskEncryption::Unknown);
    assert_eq!(active(&warnings), [Warning::DiskEncryptionUnknown]);

    warnings.record_disk_encryption(DiskEncryption::On);
    assert_eq!(active(&warnings), []);
}

#[test]
fn warns_while_the_clock_is_in_doubt() {
    let mut warnings = Warnings::default();
    warnings.record_clock(false);
    assert_eq!(active(&warnings), [Warning::ClockUncertain]);
    assert!(Warning::ClockUncertain.description().contains("clock"));
    warnings.record_clock(true);
    assert_eq!(active(&warnings), []);
}

#[test]
fn warns_while_receiving_is_paused_and_no_longer() {
    let mut warnings = Warnings::default();

    warnings.record_receiving_paused(true);
    let while_paused = active(&warnings);
    warnings.record_receiving_paused(false);

    assert_eq!(while_paused, [Warning::ReceivingPaused]);
    assert_eq!(active(&warnings), []);
    assert!(
        Warning::ReceivingPaused
            .description()
            .starts_with("Receiving is paused for all apps")
    );
}

#[test]
fn says_why_nothing_is_sent_while_signal_asks_for_a_verification() {
    let description = Warning::SendingChallenged.description();

    assert!(description.contains("verification"), "{description}");
    assert!(description.contains("sending is held"), "{description}");
    // What lifts the hold.
    assert!(description.contains("sig-comm reload"), "{description}");
}
