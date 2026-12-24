//! What a release says about itself, and what an upgrade writes down as it goes.

use serde::{Deserialize, Serialize};
use sig_comm_core::upgrade::Stage;

use crate::control::Malformed;

/// `release.json`. The installed version reads it, so what later versions add is passed over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseManifest {
    pub version: String,
    /// The data layout this release writes.
    pub data_layout: i64,
    /// The oldest layout it can take over.
    pub oldest_readable_layout: i64,
    pub daemon_sha256: String,
    pub command_sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Stage", rename_all = "snake_case")]
enum StageName {
    Prepared,
    Stopped,
    Installed,
    Held,
    TrafficAllowed,
    Finished,
    Returned,
}

/// An upgrade that is under way. Only the administrator can read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpgradeRecord {
    #[serde(with = "StageName")]
    pub stage: Stage,
    pub old_version: String,
    pub new_version: String,
    pub data_layout: i64,
    pub daemon_sha256: String,
    pub command_sha256: String,
    /// Why the old daemon could not work, or nothing when it could not be asked.
    pub blocked_before: Option<Vec<String>>,
    /// Of the data and settings of the stopped service, from before they were copied.
    pub copy_sha256: Option<String>,
}

macro_rules! stored {
    ($record:ty) => {
        impl $record {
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
    };
}

stored!(ReleaseManifest);
stored!(UpgradeRecord);
