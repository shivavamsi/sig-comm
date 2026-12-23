use std::fs::File;
use std::io::{self, Read};

/// Bytes nobody can predict, from the operating system.
///
/// # Errors
/// Fails when the system's source of randomness cannot be read.
pub fn random_bytes<const LENGTH: usize>() -> io::Result<[u8; LENGTH]> {
    let mut bytes = [0; LENGTH];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes)
}
