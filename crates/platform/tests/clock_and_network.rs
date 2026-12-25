use std::net::IpAddr;
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use sig_comm_core::clock::Clock;
use sig_comm_platform::awake_time::{SystemClock, uptime_with_sleep};
use sig_comm_platform::network::is_routable;

#[test]
fn reads_the_time_of_day_and_how_long_the_computer_has_been_awake() {
    let clock = SystemClock::new();
    let before = SystemTime::now();
    assert!(clock.now() >= before);
    assert!(clock.now() <= SystemTime::now());

    let first = clock.awake();
    sleep(Duration::from_millis(20));
    assert!(clock.awake() >= first + Duration::from_millis(20));
}

/// What it adds through sleep cannot be shown here: a test cannot put the computer to sleep.
#[test]
fn reads_an_uptime_that_is_never_behind_the_time_awake() {
    let clock = SystemClock::new();
    let (first_awake, first) = (clock.awake(), uptime_with_sleep().expect("an uptime"));
    sleep(Duration::from_millis(20));
    let (awake, second) = (clock.awake(), uptime_with_sleep().expect("an uptime"));
    let awake = awake.saturating_sub(first_awake);
    let passed = second.saturating_sub(first);
    assert!(passed >= Duration::from_millis(20), "{passed:?}");
    // The two readings are not taken at one instant.
    assert!(
        passed + Duration::from_millis(5) >= awake,
        "{passed:?} {awake:?}"
    );
}

#[test]
fn counts_only_addresses_that_lead_beyond_this_computer_and_its_link() {
    for (address, expected) in [
        ("192.168.1.20", true),
        ("10.0.0.5", true),
        ("2001:db8::1", true),
        ("fd00::1", true),
        ("127.0.0.1", false),
        ("::1", false),
        ("169.254.10.10", false),
        ("fe80::1", false),
        ("0.0.0.0", false),
        ("::", false),
    ] {
        let address: IpAddr = address.parse().expect("an address");
        assert_eq!(is_routable(address), expected, "{address}");
    }
}
