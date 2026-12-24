//! Our styles as Signal writes them beside a message's text.

use sig_comm_core::formatting::{Style, StyleRange};

use crate::proto::{BodyRange, body_range};

const fn as_signal(style: Style) -> body_range::Style {
    match style {
        Style::Bold => body_range::Style::Bold,
        Style::Italic => body_range::Style::Italic,
        Style::Strikethrough => body_range::Style::Strikethrough,
        Style::Monospace => body_range::Style::Monospace,
        Style::Spoiler => body_range::Style::Spoiler,
    }
}

pub(crate) fn body_ranges(styles: &[StyleRange]) -> Vec<BodyRange> {
    styles
        .iter()
        .map(|range| BodyRange {
            start: Some(range.start),
            length: Some(range.length),
            associated_value: Some(body_range::AssociatedValue::Style(
                as_signal(range.style).into(),
            )),
        })
        .collect()
}

/// The styles among `ranges`, as a reader takes them.
#[cfg(feature = "simulation")]
pub(crate) fn styles_among(ranges: &[BodyRange]) -> Vec<StyleRange> {
    let ours = [
        Style::Bold,
        Style::Italic,
        Style::Strikethrough,
        Style::Monospace,
        Style::Spoiler,
    ];
    ranges
        .iter()
        .filter_map(|range| {
            let Some(body_range::AssociatedValue::Style(written)) = range.associated_value else {
                return None;
            };
            Some(StyleRange {
                style: ours
                    .into_iter()
                    .find(|&style| i32::from(as_signal(style)) == written)?,
                start: range.start?,
                length: range.length?,
            })
        })
        .collect()
}
