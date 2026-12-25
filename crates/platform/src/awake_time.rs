//! The computer's clocks. The awake one stops while the computer sleeps, on macOS and Linux,
//! which is how sleep is noticed. The uptime goes on through sleep.

use std::time::{Duration, Instant, SystemTime};

use nix::time::ClockId;
use sig_comm_core::clock::Clock;

/// macOS's clock of this kind that no one can set or slew.
#[cfg(target_os = "macos")]
const WITH_SLEEP: ClockId = ClockId::from_raw(nix::libc::CLOCK_MONOTONIC_RAW);
#[cfg(target_os = "linux")]
const WITH_SLEEP: ClockId = ClockId::CLOCK_BOOTTIME;

/// The time since the computer started, sleep included, whatever its clock is set to. Nothing
/// when the computer cannot tell.
#[must_use]
pub fn uptime_with_sleep() -> Option<Duration> {
    WITH_SLEEP.now().ok().map(Duration::from)
}

#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    started: Instant,
}

impl SystemClock {
    #[must_use]
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    fn awake(&self) -> Duration {
        self.started.elapsed()
    }
}
