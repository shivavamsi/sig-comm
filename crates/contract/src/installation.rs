//! What an installation writes down about itself, so that it can be finished, upgraded or
//! removed. Only the administrator can read it.

use serde::{Deserialize, Serialize};
use sig_comm_core::installation::InstallState;

use crate::control::Malformed;

#[derive(Serialize, Deserialize)]
#[serde(remote = "InstallState", rename_all = "snake_case")]
enum State {
    Installing,
    Installed,
    Removing,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstallationRecord {
    #[serde(with = "State")]
    pub state: InstallState,
    pub version: String,
    /// The data layout the installed version writes.
    pub data_layout: i64,
    pub service_user_id: u32,
    pub daemon_sha256: String,
    pub command_sha256: String,
}

impl InstallationRecord {
    /// # Errors
    /// Refuses what is not such a record.
    pub fn parse(bytes: &[u8]) -> Result<Self, Malformed> {
        serde_json::from_slice(bytes).map_err(|_cause| Malformed)
    }

    /// # Panics
    /// Never: a record is made of text and numbers, which always have a JSON form.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec_pretty(self).expect("a record is valid JSON")
    }
}
