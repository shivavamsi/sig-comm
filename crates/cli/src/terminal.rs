//! The administrator's terminal.

use std::io::{self, BufRead, IsTerminal, Write};

/// The one answer that lets a change go ahead.
pub const YES: &str = "yes";

/// Where a command writes and the questions are answered.
pub trait Terminal {
    /// Whether a person both reads what is written and types the answers.
    fn is_interactive(&self) -> bool;

    /// # Errors
    /// Fails when nothing can be written.
    fn write(&mut self, text: &str) -> io::Result<()>;

    /// The line typed in answer, or nothing once input has ended.
    fn read_line(&mut self) -> Option<String>;
}

/// The process's own input and output.
#[derive(Debug, Default)]
pub struct StandardTerminal;

impl Terminal for StandardTerminal {
    fn is_interactive(&self) -> bool {
        io::stdin().is_terminal() && io::stdout().is_terminal()
    }

    fn write(&mut self, text: &str) -> io::Result<()> {
        let mut output = io::stdout();
        output.write_all(text.as_bytes())?;
        output.flush()
    }

    fn read_line(&mut self) -> Option<String> {
        let mut line = String::new();
        let length = io::stdin().lock().read_line(&mut line).ok()?;
        (length > 0).then_some(line)
    }
}
