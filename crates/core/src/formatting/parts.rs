//! Where a long text is cut, and what of its styles each part keeps.

use unicode_segmentation::UnicodeSegmentation as _;

use super::markdown::Styled;
use super::{Part, Style, StyleRange};
use crate::limits::MAXIMUM_PARTS_PER_SEND;
use crate::text_message::TextMessage;

/// Where each part of `text` ends, preferring the last line break or space in the final quarter.
/// `None` when a visible character is longer than a part.
#[must_use]
pub fn part_ends(text: &str, part_bytes: usize) -> Option<Vec<usize>> {
    let preferred = ends(text, part_bytes, true)?;
    if preferred.len() <= usize::from(MAXIMUM_PARTS_PER_SEND) {
        return Some(preferred);
    }
    // A text that fits is not refused for the sake of its words.
    ends(text, part_bytes, false)
}

fn ends(text: &str, part_bytes: usize, keeps_words: bool) -> Option<Vec<usize>> {
    let final_quarter = part_bytes - part_bytes / 4;
    let mut ends = Vec::new();
    let mut start = 0;
    let mut after_break = None;
    for (at, grapheme) in text.grapheme_indices(true) {
        let end = at + grapheme.len();
        while end - start > part_bytes {
            // The character alone is longer than a part.
            if at == start {
                return None;
            }
            let cut = after_break
                .take()
                .filter(|&found| keeps_words && found - start > final_quarter)
                .unwrap_or(at);
            ends.push(cut);
            start = cut;
        }
        if matches!(grapheme, " " | "\n" | "\r\n") {
            after_break = Some(end);
        }
    }
    if start < text.len() {
        ends.push(text.len());
    }
    Some(ends)
}

/// The styles that reach into the bytes from `start` to `end`, as far as they do.
fn styles_within(
    text: &str,
    styles: &[(Style, usize, usize)],
    start: usize,
    end: usize,
) -> Option<Vec<StyleRange>> {
    // How many UTF-16 units stand before each byte of the part that begins a character.
    let part = text.get(start..end)?;
    let mut units = vec![0_u32; part.len() + 1];
    let mut counted = 0_u32;
    for (at, character) in part.char_indices() {
        *units.get_mut(at)? = counted;
        counted += u32::try_from(character.len_utf16()).ok()?;
    }
    *units.get_mut(part.len())? = counted;
    styles
        .iter()
        .map(|&(style, from, to)| (style, from.max(start), to.min(end)))
        .filter(|&(_, from, to)| from < to)
        .map(|(style, from, to)| {
            let first = *units.get(from - start)?;
            let last = *units.get(to - start)?;
            Some(StyleRange {
                style,
                start: first,
                length: last - first,
            })
        })
        .collect()
}

pub(super) fn cut(styled: &Styled, ends: &[usize]) -> Option<Vec<Part>> {
    let mut start = 0;
    ends.iter()
        .map(|&end| {
            let part = Part {
                text: TextMessage::new(styled.text.get(start..end)?.to_owned())?,
                styles: styles_within(&styled.text, &styled.styles, start, end)?,
            };
            start = end;
            Some(part)
        })
        .collect()
}
