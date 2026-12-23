//! What the daemon tells the administrator about itself. It names no contact and holds no content.

use serde::{Deserialize, Serialize};

use crate::control::{Answer, Details, Malformed};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusReport {
    pub ready: bool,
    pub blocked: Vec<Problem>,
    pub warnings: Vec<String>,
}

impl StatusReport {
    /// # Errors
    /// Refuses a result that is not a status report.
    pub fn from_result(result: Details) -> Result<Self, Malformed> {
        serde_json::from_value(result).map_err(|_cause| Malformed)
    }

    /// # Panics
    /// Never: a report is made of text and flags, which always have a JSON form.
    #[must_use]
    pub fn into_answer(self) -> Answer {
        let result = serde_json::to_value(self).expect("a report is valid JSON");
        Answer::Ok { result }
    }
}

/// One reason the daemon cannot work, and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Problem {
    pub reason: String,
    pub next_step: String,
}
