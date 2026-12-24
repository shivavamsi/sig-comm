//! What one request to send asks for.

use std::fmt;
use std::time::Duration;

use crate::client_request::TextFormat;
use crate::name::Name;

/// As asked, by which a repeat is told from a conflict.
#[derive(Clone, PartialEq, Eq)]
pub struct Asked {
    pub chat: Name,
    /// Before any formatting.
    pub text: String,
    pub format: TextFormat,
    pub quote_id: Option<String>,
    /// How long the send is tried for.
    pub lifetime: Duration,
}

/// The text is never shown.
impl fmt::Debug for Asked {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Asked")
            .field("text_bytes", &self.text.len())
            .finish_non_exhaustive()
    }
}
