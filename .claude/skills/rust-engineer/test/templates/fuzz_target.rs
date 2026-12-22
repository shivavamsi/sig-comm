//! Fuzz target. After `cargo fuzz init` and `cargo fuzz add parse`, replace
//! `fuzz/fuzz_targets/parse.rs` with this and point it at your own parser.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Any panic, overflow, hang or runaway allocation is a finding.
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    // Replace with the function under test, then assert its invariants on success.
    if let Ok(value) = text.parse::<std::net::SocketAddr>() {
        // Round trip: what was accepted must print and parse to the same value.
        assert_eq!(value.to_string().parse(), Ok(value));
    }
});
