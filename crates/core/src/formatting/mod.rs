//! What an app's text becomes before it is saved: the styles that Markdown asks for, and at most
//! five parts that Signal's apps show whole.

mod markdown;
mod parts;

use crate::client_request::TextFormat;
use crate::limits::{MAXIMUM_PART_BYTES, MAXIMUM_PARTS_PER_SEND, MAXIMUM_TEXT_BYTES};
use crate::text_message::TextMessage;

pub use parts::part_ends;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
    Strikethrough,
    Monospace,
    Spoiler,
}

impl Style {
    /// The number under which a style is saved.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Bold => 1,
            Self::Italic => 2,
            Self::Strikethrough => 3,
            Self::Monospace => 4,
            Self::Spoiler => 5,
        }
    }

    #[must_use]
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Bold),
            2 => Some(Self::Italic),
            3 => Some(Self::Strikethrough),
            4 => Some(Self::Monospace),
            5 => Some(Self::Spoiler),
            _ => None,
        }
    }
}

/// Where a style applies in a part's text, counted in UTF-16 units as Signal counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyleRange {
    pub style: Style,
    pub start: u32,
    pub length: u32,
}

/// One message of a send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub text: TextMessage,
    pub styles: Vec<StyleRange>,
}

impl Part {
    /// A part without styles.
    #[must_use]
    pub const fn plain(text: TextMessage) -> Self {
        Self {
            text,
            styles: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatError {
    Empty,
    /// It needs more than five parts, or holds a character that no part can hold.
    TooLong,
}

/// The parts in which `text` is sent. Joined, they are the text, without the marks that became
/// styles when Markdown is asked for.
///
/// # Errors
/// Refuses an empty text, and one that does not fit in the parts of one send.
pub fn parts_of(text: &str, format: TextFormat) -> Result<Vec<Part>, FormatError> {
    if text.is_empty() {
        return Err(FormatError::Empty);
    }
    // Far more than the parts can hold, so that no request is read at any length.
    if text.len() > MAXIMUM_TEXT_BYTES {
        return Err(FormatError::TooLong);
    }
    let styled = match format {
        TextFormat::Plain => markdown::Styled {
            text: text.to_owned(),
            styles: Vec::new(),
        },
        TextFormat::Markdown => markdown::styled(text),
    };
    if styled.text.len() > MAXIMUM_PART_BYTES * usize::from(MAXIMUM_PARTS_PER_SEND) {
        return Err(FormatError::TooLong);
    }
    let ends = part_ends(&styled.text, MAXIMUM_PART_BYTES)
        .filter(|ends| ends.len() <= usize::from(MAXIMUM_PARTS_PER_SEND))
        .ok_or(FormatError::TooLong)?;
    parts::cut(&styled, &ends).ok_or(FormatError::TooLong)
}
