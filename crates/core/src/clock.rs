//! Whether the computer's clock can be trusted for expiry, rate limits and delivery.

use std::time::{Duration, SystemTime};

/// How far the computer's clock may differ from Signal's before it is doubted.
pub const MAXIMUM_CLOCK_DIFFERENCE: Duration = Duration::from_secs(60);
/// A longer unnoticed gap, usually sleep, has to be confirmed again.
pub const LONGEST_TRUSTED_GAP: Duration = Duration::from_secs(10);
/// Smaller differences between the two clocks are ordinary corrections.
const NOTICEABLE_DIFFERENCE: Duration = Duration::from_millis(500);

pub trait Clock: Send + Sync {
    /// The time of day, which keeps counting while the computer sleeps.
    fn now(&self) -> SystemTime;

    /// Time passed while the computer was awake, from some fixed start.
    fn awake(&self) -> Duration;
}

/// What happened to the time of day, compared with the time spent awake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Passage {
    Steady,
    /// The computer slept, or the clock was set forward.
    Slept(Duration),
    WentBack,
}

impl Passage {
    /// Whether the time of day has to be confirmed again.
    #[must_use]
    pub fn casts_doubt(self) -> bool {
        match self {
            Self::Steady => false,
            Self::Slept(gap) => gap > LONGEST_TRUSTED_GAP,
            Self::WentBack => true,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Stopwatch {
    now: SystemTime,
    awake: Duration,
}

impl Stopwatch {
    #[must_use]
    pub const fn started(now: SystemTime, awake: Duration) -> Self {
        Self { now, awake }
    }

    /// How long ago it was started, by whichever clock makes that longer, so that a clock set
    /// back takes nothing away.
    #[must_use]
    pub fn elapsed(&self, now: SystemTime, awake: Duration) -> Duration {
        let awake_passed = awake.saturating_sub(self.awake);
        now.duration_since(self.now)
            .map_or(awake_passed, |by_day| by_day.max(awake_passed))
    }

    /// Compares both clocks with the previous lap.
    pub fn lap(&mut self, now: SystemTime, awake: Duration) -> Passage {
        let awake_passed = awake.saturating_sub(self.awake);
        let expected = self.now.checked_add(awake_passed).unwrap_or(self.now);
        *self = Self::started(now, awake);
        match now.duration_since(expected) {
            Ok(ahead) if ahead > NOTICEABLE_DIFFERENCE => Passage::Slept(ahead),
            Err(behind) if behind.duration() > NOTICEABLE_DIFFERENCE => Passage::WentBack,
            _ => Passage::Steady,
        }
    }
}

/// Once in doubt, only agreement with Signal restores trust.
#[derive(Debug)]
pub struct ClockWatch {
    latest_trusted: Option<SystemTime>,
    is_certain: bool,
}

impl ClockWatch {
    /// A clock behind the last time it was trusted cannot be right.
    #[must_use]
    pub fn new(latest_trusted: Option<SystemTime>, now: SystemTime) -> Self {
        Self {
            latest_trusted,
            is_certain: latest_trusted.is_none_or(|trusted| now >= trusted),
        }
    }

    /// Takes up doubt from an earlier run.
    pub const fn doubt(&mut self) {
        self.is_certain = false;
    }

    pub fn observe(&mut self, passage: Passage) {
        self.is_certain &= !passage.casts_doubt();
    }

    pub fn compare_with_signal(&mut self, signal_time: SystemTime, now: SystemTime) {
        let difference = now
            .duration_since(signal_time)
            .unwrap_or_else(|earlier| earlier.duration());
        self.is_certain = difference <= MAXIMUM_CLOCK_DIFFERENCE;
        if self.is_certain {
            self.latest_trusted = Some(now);
        }
    }

    #[must_use]
    pub const fn is_certain(&self) -> bool {
        self.is_certain
    }

    #[must_use]
    pub const fn latest_trusted(&self) -> Option<SystemTime> {
        self.latest_trusted
    }
}
