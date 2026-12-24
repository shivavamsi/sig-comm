use std::io::Write;

use crate::messaging_session::{Failure, Session};

/// Shows what waits and then what arrives. It ends only by failing, or when interrupted.
///
/// # Errors
/// Fails when the connection closes or an event cannot be written.
pub fn run(mut session: Session, output: &mut dyn Write) -> Result<(), Failure> {
    loop {
        session.follow(output)?;
    }
}
