//! What passes between the two sides while the daemon is linked. The code is a secret for as long
//! as it is offered, so neither side keeps it.

use serde::{Deserialize, Serialize};

use crate::control::{Details, Malformed};

/// What a new link would retire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retirement {
    pub approvals: usize,
    pub waiting_events: usize,
    pub unfinished_sends: usize,
}

/// What the administrator is shown, or asked to confirm, at each stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum LinkDetails {
    Retirement(Retirement),
    Scan {
        code: String,
        /// Until the attempt ends, not until the code is replaced.
        seconds_left: u64,
    },
    Account {
        phone_number: String,
        account_id: String,
        retirement: Option<Retirement>,
    },
    Registering,
}

/// The account that is linked now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkResult {
    pub phone_number: String,
    pub account_id: String,
}

impl LinkDetails {
    /// # Errors
    /// Refuses what is not a stage of linking.
    pub fn from_value(details: Details) -> Result<Self, Malformed> {
        serde_json::from_value(details).map_err(|_cause| Malformed)
    }

    /// # Panics
    /// Never: the stages are made of text and numbers, which always have a JSON form.
    #[must_use]
    pub fn into_value(self) -> Details {
        serde_json::to_value(self).expect("a stage is valid JSON")
    }
}

impl LinkResult {
    /// # Errors
    /// Refuses a result that does not name an account.
    pub fn from_value(result: Details) -> Result<Self, Malformed> {
        serde_json::from_value(result).map_err(|_cause| Malformed)
    }

    /// # Panics
    /// Never: an account is named by text, which always has a JSON form.
    #[must_use]
    pub fn into_value(self) -> Details {
        serde_json::to_value(self).expect("a result is valid JSON")
    }
}
