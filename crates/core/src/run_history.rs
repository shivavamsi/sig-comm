//! When the daemon started and how each run ended, so that restarts can be told.

use std::time::{Duration, SystemTime};

pub const MAXIMUM_RUNS: usize = 100;
const DAY: Duration = Duration::from_hours(24);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub started: SystemTime,
    pub stopped: Option<SystemTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// It was asked to stop, and did.
    Stopped,
    /// Nothing was recorded: a crash, a forced stop or a loss of power.
    Unknown,
}

impl Exit {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Unknown => "unknown",
        }
    }
}

/// The newest runs, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunHistory {
    runs: Vec<Run>,
    /// When the newest run that is no longer kept started.
    evicted_start: Option<SystemTime>,
}

impl RunHistory {
    #[must_use]
    pub const fn restored(runs: Vec<Run>, evicted_start: Option<SystemTime>) -> Self {
        Self {
            runs,
            evicted_start,
        }
    }

    #[must_use]
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    #[must_use]
    pub const fn evicted_start(&self) -> Option<SystemTime> {
        self.evicted_start
    }

    pub fn start(&mut self, now: SystemTime) {
        self.runs.push(Run {
            started: now,
            stopped: None,
        });
        if self.runs.len() > MAXIMUM_RUNS {
            self.evicted_start = Some(self.runs.remove(0).started);
        }
    }

    /// Records that the newest run ended as asked.
    pub fn stop(&mut self, now: SystemTime) {
        if let Some(run) = self.runs.last_mut() {
            run.stopped = Some(now);
        }
    }

    /// How the run before the newest one ended. Nothing when there was none.
    #[must_use]
    pub fn previous_exit(&self) -> Option<Exit> {
        let before = self.runs.iter().rev().nth(1)?;
        Some(match before.stopped {
            Some(_) => Exit::Stopped,
            None => Exit::Unknown,
        })
    }

    /// How many starts of the last 24 hours followed an earlier run. Nothing when one of the
    /// starts of that time is no longer kept, so that the count cannot be known.
    #[must_use]
    pub fn restarts_in_last_day(&self, now: SystemTime) -> Option<u32> {
        // A time after now, which a clock set back gives, counts as just passed.
        let is_recent = |at: SystemTime| now.duration_since(at).map_or(true, |age| age < DAY);
        if self.evicted_start.is_some_and(is_recent) {
            return None;
        }
        // The first start of all is no restart.
        let first_of_all = usize::from(self.evicted_start.is_none());
        let restarts = self.runs.iter().skip(first_of_all);
        u32::try_from(restarts.filter(|run| is_recent(run.started)).count()).ok()
    }
}
