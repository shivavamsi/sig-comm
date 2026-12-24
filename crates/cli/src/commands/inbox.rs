use std::io::Write;

use crate::messaging_session::{Failure, Session};

/// Shows what waits and ends with the replay, also when nothing waits.
///
/// # Errors
/// Fails when the connection closes or an event cannot be written.
pub fn run(mut session: Session, output: &mut dyn Write) -> Result<(), Failure> {
    session.replay(output)
}
