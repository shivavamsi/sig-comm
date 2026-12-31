//! The terminal's line, which the system holds until Enter.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use crate::command::exit_code_with_input;

/// Longer than `stty` ever takes. It waits this long only where the system has stopped it, as it
/// stops a program in the background.
const TIME_LIMIT: Duration = Duration::from_secs(1);

/// Has the system show the unfinished line of the terminal at `input` again, before the next key.
/// The line stays with the system: this program never receives it. False where `input` is no
/// terminal or the system cannot.
#[must_use]
pub fn show_typed_line_again(input: Stdio) -> bool {
    exit_code_with_input(Path::new("/bin/stty"), &["pendin"], input, TIME_LIMIT) == Some(0)
}
