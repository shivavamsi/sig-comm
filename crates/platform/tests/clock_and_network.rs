use std::net::IpAddr;
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use sig_comm_core::clock::Clock;
use sig_comm_platform::awake_time::SystemClock;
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
