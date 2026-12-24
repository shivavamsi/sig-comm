//! What a text becomes: the styles that Markdown asks for, and parts that Signal's apps show whole.

#![allow(clippy::panic, reason = "a test fails by panicking")]

use serde_json::Value;
use sig_comm_core::client_request::TextFormat;
use sig_comm_core::formatting::{FormatError, Part, Style, StyleRange, part_ends, parts_of};
use unicode_segmentation::UnicodeSegmentation as _;

const EXAMPLES: &str = include_str!("../examples-formatting/parts.json");
const FAMILY: &str = "\u{1F469}\u{200D}\u{1F469}\u{200D}\u{1F467}";

fn style_of(name: &str) -> Style {
    match name {
        "bold" => Style::Bold,
        "italic" => Style::Italic,
        "strikethrough" => Style::Strikethrough,
        "monospace" => Style::Monospace,
        "spoiler" => Style::Spoiler,
        other => panic!("no style {other}"),
    }
}

fn expected(part: &Value) -> (String, Vec<StyleRange>) {
    let styles = part["styles"]
        .as_array()
        .expect("styles")
        .iter()
        .map(|range| StyleRange {
            style: style_of(range[0].as_str().expect("a name")),
            start: u32::try_from(range[1].as_u64().expect("a start")).expect("small"),
            length: u32::try_from(range[2].as_u64().expect("a length")).expect("small"),
        })
        .collect();
    (part["text"].as_str().expect("text").to_owned(), styles)
}

fn written(parts: &[Part]) -> Vec<(String, Vec<StyleRange>)> {
    parts
        .iter()
        .map(|part| (part.text.as_str().to_owned(), part.styles.clone()))
        .collect()
}

fn lengths(text: &str, format: TextFormat) -> Vec<usize> {
    let parts = parts_of(text, format).expect("fits");
    parts.iter().map(|part| part.text.as_str().len()).collect()
}

#[test]
fn gives_the_shared_examples_their_text_and_styles() {
    let cases: Value = serde_json::from_str(EXAMPLES).expect("examples");
    for case in cases.as_array().expect("a list") {
        let format = match case["format"].as_str() {
            Some("markdown") => TextFormat::Markdown,
            _ => TextFormat::Plain,
        };
        let input = case["input"].as_str().expect("input");
        let parts = parts_of(input, format).expect("fits");
        let wanted: Vec<_> = case["parts"]
            .as_array()
            .expect("parts")
            .iter()
            .map(expected)
            .collect();
        assert_eq!(written(&parts), wanted, "{}", case["name"]);
    }
}

#[test]
fn sends_up_to_five_parts_and_refuses_what_needs_more() {
    let plain = TextFormat::Plain;
    let of = |bytes: usize| "a".repeat(bytes);

    assert_eq!(lengths(&of(2_048), plain), [2_048]);
    assert_eq!(lengths(&of(2_049), plain), [2_048, 1]);
    assert_eq!(lengths(&of(10_240), plain), [2_048; 5]);
    assert_eq!(parts_of(&of(10_241), plain), Err(FormatError::TooLong));
    assert_eq!(parts_of("", plain), Err(FormatError::Empty));
    assert_eq!(parts_of("", TextFormat::Markdown), Err(FormatError::Empty));
    // The marks are not sent, so they take no room in a part.
    let marked = format!("**{}**", of(10_240));
    assert_eq!(lengths(&marked, TextFormat::Markdown), [2_048; 5]);
    // However little would be left of it, a text is not read at any length.
    let marks = "**a**".repeat(13_108);
    assert_eq!(
        parts_of(&marks, TextFormat::Markdown),
        Err(FormatError::TooLong)
    );
}

#[test]
fn splits_after_the_last_break_in_the_final_quarter() {
    for separator in [" ", "\n"] {
        let late = format!("{}{separator}{}", "a".repeat(1_600), "b".repeat(600));
        assert_eq!(lengths(&late, TextFormat::Plain), [1_601, 600]);
        let early = format!("{}{separator}{}", "a".repeat(1_000), "b".repeat(1_500));
        assert_eq!(lengths(&early, TextFormat::Plain), [2_048, 453]);
    }
}

#[test]
fn never_splits_a_visible_character() {
    for character in ["\u{e9}", "e\u{301}", FAMILY, "\r\n", " \u{301}"] {
        // It would straddle the end of the first part.
        let text = format!("{}{character}b", "a".repeat(2_047));
        let parts = parts_of(&text, TextFormat::Plain).expect("fits");
        assert_eq!(parts[0].text.as_str(), "a".repeat(2_047), "{character:?}");
        assert_eq!(parts[1].text.as_str(), format!("{character}b"));
    }
}

#[test]
fn refuses_a_character_that_no_part_can_hold() {
    let endless = format!("e{}", "\u{301}".repeat(1_100));

    let refused = parts_of(&endless, TextFormat::Plain);

    assert_eq!(refused, Err(FormatError::TooLong));
}

#[test]
fn breaks_words_rather_than_refuse_a_text_that_fits_in_five_parts() {
    // Breaking only after its spaces would take seven parts.
    let mut text = format!("{} ", "a".repeat(1_599)).repeat(7);
    text.truncate(10_240);

    let parts = parts_of(&text, TextFormat::Plain).expect("fits");

    assert_eq!(parts.len(), 5);
    let joined: String = parts.iter().map(|part| part.text.as_str()).collect();
    assert_eq!(joined, text);
}

#[test]
fn carries_a_style_on_into_the_next_part() {
    let text = format!("**{}**_{}_", "a".repeat(3_000), "b".repeat(10));

    let parts = parts_of(&text, TextFormat::Markdown).expect("fits");

    let styles: Vec<_> = parts.iter().map(|part| part.styles.clone()).collect();
    let range = |style, start, length| StyleRange {
        style,
        start,
        length,
    };
    assert_eq!(
        styles,
        [
            vec![range(Style::Bold, 0, 2_048)],
            vec![range(Style::Bold, 0, 952), range(Style::Italic, 952, 10)],
        ]
    );
}

/// The same numbers on every run.
fn numbers(mut state: u64) -> impl FnMut(usize) -> usize {
    move |below| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % u64::try_from(below).expect("small")).expect("small")
    }
}

/// The limit is small here, so that 100,000 texts meet their boundaries quickly.
#[test]
fn breaks_no_visible_character_in_one_hundred_thousand_texts() {
    const ATOMS: [&str; 10] = [
        "a",
        " ",
        "\n",
        "\u{e9}",
        "\u{301}",
        FAMILY,
        "\u{1F1EE}",
        "\r",
        "\u{200D}",
        "**",
    ];
    const PART: usize = 24;
    let mut next = numbers(0x9E37_79B9_7F4A_7C15);
    let mut split = 0;
    for _ in 0..100_000 {
        let text: String = (0..next(40)).map(|_| ATOMS[next(ATOMS.len())]).collect();
        let Some(ends) = part_ends(&text, PART) else {
            let longest = text.graphemes(true).map(str::len).max();
            assert!(longest > Some(PART), "{text:?}");
            continue;
        };
        let boundaries: Vec<usize> = text
            .grapheme_indices(true)
            .map(|(at, grapheme)| at + grapheme.len())
            .collect();
        let mut start = 0;
        for &end in &ends {
            assert!(end > start && end - start <= PART, "{text:?} {ends:?}");
            assert!(boundaries.contains(&end), "{text:?} {ends:?}");
            start = end;
        }
        assert_eq!(start, text.len(), "{text:?}");
        split += usize::from(ends.len() > 1);
    }
    assert!(split > 10_000, "{split}");
}

/// Run by hand on a release build: the target is 5 ms for the largest text.
#[test]
#[ignore = "a measurement, run by hand"]
fn formats_the_largest_text_in_time() {
    let mut out = std::io::stdout();
    for mark in [
        "a",
        "**",
        "_",
        "`",
        "\\",
        "||a",
        "**a _b** c_ ",
        "`x` ",
        "\u{301}",
        FAMILY,
    ] {
        for bytes in [16_384, 65_536] {
            let text: String = mark.repeat(bytes / mark.len());
            let started = std::time::Instant::now();
            let outcome = parts_of(&text, TextFormat::Markdown).map(|parts| parts.len());
            let took = started.elapsed();
            std::io::Write::write_fmt(
                &mut out,
                format_args!("{mark:?} x {bytes}: {took:?} {outcome:?}\n"),
            )
            .expect("written");
        }
    }
}
