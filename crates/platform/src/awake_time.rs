//! The computer's two clocks. The awake one stops while the computer sleeps, on macOS and Linux,
//! which is how sleep is noticed.

use std::time::{Duration, Instant, SystemTime};

use sig_comm_core::clock::Clock;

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
