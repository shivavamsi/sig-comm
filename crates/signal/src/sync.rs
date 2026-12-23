//! The copy of a sent message, written to the other devices of our account, which all hold our
//! identity.

use std::time::SystemTime;

use sig_comm_core::protocol_records::{ProtocolRecords, RecordKey};
use sig_comm_core::submission::DeviceMessage;

use crate::identity::public_identity;
use crate::sessions::{Unwritten, Us, write_to_devices};

/// `content` written to every other device of our account there is a session with.
///
/// # Errors
/// Fails when there is no session, one of them cannot be written in, or the records fail.
pub fn copy_for_our_devices(
    records: &mut dyn ProtocolRecords,
    us: Us,
    content: &[u8],
    now: SystemTime,
) -> Result<Vec<DeviceMessage>, Unwritten> {
    let identity = records
        .record(RecordKey::Identity(us.identity))?
        .and_then(|record| public_identity(&record))
        .ok_or(Unwritten::Records)?;
    write_to_devices(records, us, us.account, identity, content, now)
}
