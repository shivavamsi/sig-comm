//! Linking and relinking: the stages of one attempt, and what a new link retires.

use std::fmt;
use std::time::{Duration, SystemTime};

use crate::limits::LINK_ATTEMPT_TIME_LIMIT;

/// Which link a record belongs to. Each activation takes the next number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct LinkNumber(u64);

impl LinkNumber {
    #[must_use]
    pub const fn saved(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }

    #[must_use]
    pub fn following(previous: Option<Self>) -> Self {
        Self(previous.map_or(1, |link| link.0.saturating_add(1)))
    }

    /// A stored key that sorts before every key of a later link.
    #[must_use]
    pub fn key(self, rest: &[u8]) -> Vec<u8> {
        [&self.0.to_be_bytes(), rest].concat()
    }
}

/// Signal's permanent identifier of an account.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct AccountId([u8; 16]);

/// Where the hyphens stand in the written form.
const HYPHENS: [usize; 4] = [8, 13, 18, 23];

impl AccountId {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Reads the written form of a UUID, and nothing else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        if text.len() != 36 {
            return None;
        }
        let mut digits = String::with_capacity(32);
        for (place, character) in text.chars().enumerate() {
            match (HYPHENS.contains(&place), character) {
                (true, '-') => {}
                (false, digit) if digit.is_ascii_hexdigit() => digits.push(digit),
                _ => return None,
            }
        }
        u128::from_str_radix(&digits, 16)
            .ok()
            .filter(|_| digits.len() == 32)
            .map(|number| Self(number.to_be_bytes()))
    }

    /// Accepts only the form an ID is shown in, so that no two inputs mean one account.
    #[must_use]
    pub fn as_written(text: &str) -> Option<Self> {
        Self::parse(text).filter(|account| account.to_string() == text)
    }
}

impl fmt::Display for AccountId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, byte) in self.0.iter().enumerate() {
            if matches!(index, 4 | 6 | 8 | 10) {
                formatter.write_str("-")?;
            }
            write!(formatter, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// It identifies a person, so it is not shown by accident.
impl fmt::Debug for AccountId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccountId(..)")
    }
}

/// What a new link would retire. The administrator accepts exactly these.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RetirementSummary {
    pub approvals: usize,
    pub waiting_events: usize,
    pub unfinished_sends: usize,
}

/// A point in time on both clocks: the calendar, and the time spent awake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub now: SystemTime,
    pub awake: Duration,
}

impl Moment {
    /// Sleep shows only on the calendar, and a clock set back only on the other.
    #[must_use]
    pub fn passed_since(self, since: Self) -> Duration {
        let awake = self.awake.saturating_sub(since.awake);
        let calendar = self.now.duration_since(since.now).unwrap_or_default();
        awake.max(calendar)
    }

    fn has_passed(self, limit: Duration, since: Self) -> bool {
        self.passed_since(since) >= limit
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStage {
    ConfirmingRetirement,
    WaitingForScan,
    ConfirmingAccount,
    Registering,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkRefusal {
    OutOfOrder,
    Expired,
    /// What would be retired is no longer what was shown.
    CountsChanged,
}

/// One attempt to link, held only in memory.
#[derive(Debug, Clone)]
pub struct LinkAttempt {
    stage: LinkStage,
    shown: Option<RetirementSummary>,
    began: Moment,
}

impl LinkAttempt {
    /// `existing` is what an earlier link holds, or nothing when there was none.
    #[must_use]
    pub const fn begin(existing: Option<RetirementSummary>, at: Moment) -> Self {
        let stage = if existing.is_some() {
            LinkStage::ConfirmingRetirement
        } else {
            LinkStage::WaitingForScan
        };
        Self {
            stage,
            shown: existing,
            began: at,
        }
    }

    #[must_use]
    pub const fn stage(&self) -> LinkStage {
        self.stage
    }

    #[must_use]
    pub const fn shown(&self) -> Option<RetirementSummary> {
        self.shown
    }

    /// # Errors
    /// Refuses out of turn, too late, or when the counts are no longer those shown.
    pub fn accept_retirement(
        &mut self,
        current: RetirementSummary,
        at: Moment,
    ) -> Result<(), LinkRefusal> {
        self.require(LinkStage::ConfirmingRetirement, at)?;
        self.require_unchanged(Some(current))?;
        self.stage = LinkStage::WaitingForScan;
        Ok(())
    }

    /// The phone answered. `current` is shown again, together with the account.
    ///
    /// # Errors
    /// Refuses out of turn or too late.
    pub fn scanned(
        &mut self,
        current: Option<RetirementSummary>,
        at: Moment,
    ) -> Result<(), LinkRefusal> {
        self.require(LinkStage::WaitingForScan, at)?;
        self.shown = current;
        self.stage = LinkStage::ConfirmingAccount;
        Ok(())
    }

    /// # Errors
    /// Refuses out of turn, too late, or when the counts are no longer those shown.
    pub fn accept_account(
        &mut self,
        current: Option<RetirementSummary>,
        at: Moment,
    ) -> Result<(), LinkRefusal> {
        self.require(LinkStage::ConfirmingAccount, at)?;
        self.require_unchanged(current)?;
        self.stage = LinkStage::Registering;
        Ok(())
    }

    /// A confirmed attempt is not cut short by its age: the phone may already list the device.
    ///
    /// # Errors
    /// Refuses out of turn, or when the counts are no longer those confirmed.
    pub fn activate(&mut self, current: Option<RetirementSummary>) -> Result<(), LinkRefusal> {
        if self.stage != LinkStage::Registering {
            return Err(LinkRefusal::OutOfOrder);
        }
        self.require_unchanged(current)?;
        self.stage = LinkStage::Finished;
        Ok(())
    }

    /// How long is left before the attempt expires.
    #[must_use]
    pub fn remaining(&self, at: Moment) -> Duration {
        LINK_ATTEMPT_TIME_LIMIT.saturating_sub(at.passed_since(self.began))
    }

    /// Whether a new attempt may take this one's place, should its end never be reported.
    #[must_use]
    pub fn can_be_replaced(&self, at: Moment) -> bool {
        match self.stage {
            LinkStage::Finished => true,
            LinkStage::Registering => at.has_passed(LINK_ATTEMPT_TIME_LIMIT * 2, self.began),
            _ => at.has_passed(LINK_ATTEMPT_TIME_LIMIT, self.began),
        }
    }

    fn require(&self, stage: LinkStage, at: Moment) -> Result<(), LinkRefusal> {
        if self.stage != stage {
            Err(LinkRefusal::OutOfOrder)
        } else if at.has_passed(LINK_ATTEMPT_TIME_LIMIT, self.began) {
            Err(LinkRefusal::Expired)
        } else {
            Ok(())
        }
    }

    fn require_unchanged(&self, current: Option<RetirementSummary>) -> Result<(), LinkRefusal> {
        if current == self.shown {
            Ok(())
        } else {
            Err(LinkRefusal::CountsChanged)
        }
    }
}
