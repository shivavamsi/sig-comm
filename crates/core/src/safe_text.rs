//! Text from elsewhere must not be able to move a terminal's cursor, change its colors or reorder
//! what follows.

/// Shows control and direction characters as their codes.
#[must_use]
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() || rearranges_text(character) {
                character.escape_unicode().to_string()
            } else {
                character.to_string()
            }
        })
        .collect()
}

/// Line and paragraph separators, and the characters that change the direction of writing.
const fn rearranges_text(character: char) -> bool {
    matches!(
        character,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}
