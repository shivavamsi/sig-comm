use prost::Message;

use crate::proto::{Content, DataMessage, content};

#[must_use]
pub fn encode_text(text: &str, timestamp: u64) -> Vec<u8> {
    let message = DataMessage {
        body: Some(text.to_owned()),
        timestamp: Some(timestamp),
        ..DataMessage::default()
    };
    let content = Content {
        content: Some(content::Content::DataMessage(message)),
        ..Content::default()
    };
    content.encode_to_vec()
}

/// The text of a message, or `None` for any other or unreadable content.
#[must_use]
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    match Content::decode(bytes).ok()?.content? {
        content::Content::DataMessage(message) => message.body,
        _ => None,
    }
}
