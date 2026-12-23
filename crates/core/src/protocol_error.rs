//! Why a step of Signal's protocol failed, as far as it changes what to do next.

use crate::protocol_records::RecordsFailure;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolFailure {
    /// The message was processed before.
    Duplicate,
    /// The other side presents an identity that is not the trusted one.
    ChangedIdentity,
    /// The two sides no longer share a working session, which a new one can mend.
    Repairable,
    /// Unreadable, and no new session would change that.
    Malformed,
}

/// Why a step did not happen. Our own storage failing is never blamed on the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepFailure {
    Records(RecordsFailure),
    Protocol(ProtocolFailure),
}

impl From<RecordsFailure> for StepFailure {
    fn from(failure: RecordsFailure) -> Self {
        Self::Records(failure)
    }
}

impl From<ProtocolFailure> for StepFailure {
    fn from(failure: ProtocolFailure) -> Self {
        Self::Protocol(failure)
    }
}
