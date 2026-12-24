//! How much room a volume has left.

use std::io;
use std::path::Path;

use nix::sys::statvfs::statvfs;

/// The bytes that a new file on the volume of `folder` could take.
///
/// # Errors
/// Fails when the volume cannot be asked.
pub fn free_bytes(folder: &Path) -> io::Result<u64> {
    let volume = statvfs(folder)?;
    #[allow(
        clippy::useless_conversion,
        reason = "the block count is narrower on macOS than on Linux"
    )]
    let blocks = u64::from(volume.blocks_available());
    #[allow(clippy::useless_conversion, reason = "the same for the block size")]
    let block_bytes = u64::from(volume.fragment_size());
    Ok(blocks.saturating_mul(block_bytes))
}
