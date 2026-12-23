//! Splits a stream into lines without ever holding more than one line's limit and one read.

/// A line, finished or not, has passed the limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineTooLong;

#[derive(Debug)]
pub struct LineBuffer {
    bytes: Vec<u8>,
    limit: usize,
}

impl LineBuffer {
    /// Lines may be `limit` bytes long, not counting the newline.
    #[must_use]
    pub const fn with_limit(limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            limit,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// The next complete line without its newline, if one has arrived.
    ///
    /// # Errors
    /// Fails once the line is longer than the limit, whether or not it has ended.
    pub fn take_line(&mut self) -> Result<Option<Vec<u8>>, LineTooLong> {
        let newline = self.bytes.iter().position(|&byte| byte == b'\n');
        if newline.unwrap_or(self.bytes.len()) > self.limit {
            return Err(LineTooLong);
        }
        Ok(newline.map(|end| {
            let mut line: Vec<u8> = self.bytes.drain(..=end).collect();
            line.pop();
            line
        }))
    }
}
