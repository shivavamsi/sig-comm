use proptest::prelude::*;
use sig_comm_core::link::AccountId;
use sig_comm_core::name::Name;
use sig_comm_core::phone_number::PhoneNumber;
use sig_comm_core::safe_text::printable;

fn is_alias_character(character: char) -> bool {
    character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
}

fn controls_a_terminal(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

proptest! {
    #[test]
    fn an_alias_is_one_to_32_allowed_characters(text in "([a-z0-9-]{0,40}|\\PC{0,40}|.{0,6})") {
        let is_alias = (1..=32).contains(&text.chars().count())
            && text.chars().all(is_alias_character);
        prop_assert_eq!(Name::parse(&text).is_some(), is_alias);
    }

    #[test]
    fn an_account_id_is_read_back_from_its_written_form_alone(bytes in any::<[u8; 16]>()) {
        let written = AccountId::from_bytes(bytes).to_string();
        prop_assert_eq!(
            AccountId::as_written(&written),
            Some(AccountId::from_bytes(bytes))
        );
        let upper = written.to_ascii_uppercase();
        if upper != written {
            prop_assert_eq!(AccountId::as_written(&upper), None);
        }
        prop_assert_eq!(AccountId::as_written(&written.replace('-', "")), None);
        prop_assert_eq!(AccountId::as_written(&format!("{written} ")), None);
    }

    #[test]
    fn other_text_is_not_an_account_id(text in "\\PC{0,40}") {
        if let Some(account) = AccountId::as_written(&text) {
            prop_assert_eq!(account.to_string(), text);
        }
    }

    #[test]
    fn printable_text_cannot_control_a_terminal(text in "(.|[\\x00-\\x1f\\u{7f}-\\u{9f}\\u{200e}-\\u{202e}]){0,40}") {
        let shown = printable(&text);
        prop_assert!(!shown.chars().any(controls_a_terminal), "{shown:?}");
        if !text.chars().any(controls_a_terminal) {
            prop_assert_eq!(shown, text);
        }
    }

    #[test]
    fn a_phone_number_is_a_plus_and_up_to_15_digits(text in "(\\+[0-9]{0,17}|\\+?[0-9 ().-]{0,17}|\\PC{0,18})") {
        let digits = text.strip_prefix('+');
        let is_number = digits.is_some_and(|digits| {
            (1..=15).contains(&digits.len())
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && !digits.starts_with('0')
        });
        prop_assert_eq!(PhoneNumber::parse(&text).is_some(), is_number);
    }
}

#[test]
fn shows_each_control_character_as_its_code() {
    assert_eq!(printable("Alex é 🙂"), "Alex é 🙂");
    for (character, code) in [
        ('\n', "\\u{a}"),
        ('\u{1b}', "\\u{1b}"),
        ('\u{9b}', "\\u{9b}"),
        ('\u{61c}', "\\u{61c}"),
        ('\u{200f}', "\\u{200f}"),
        ('\u{2028}', "\\u{2028}"),
        ('\u{202e}', "\\u{202e}"),
        ('\u{2066}', "\\u{2066}"),
    ] {
        assert_eq!(printable(&format!("a{character}b")), format!("a{code}b"));
    }
}

#[test]
fn refuses_numbers_written_in_other_ways() {
    for text in [
        "4155550123",
        "+1 415 555 0123",
        "+1-415-555-0123",
        "+1.415.555.0123",
        "+1(415)5550123",
        "+0155550123",
        "0014155550123",
        "+",
        "+1415555012a",
        "+١٤١٥٥٥٥٠١٢٣",
        "+1234567890123456",
    ] {
        assert!(PhoneNumber::parse(text).is_none(), "{text}");
    }
    assert!(PhoneNumber::parse("+14155550123").is_some());
    assert!(PhoneNumber::parse("+123456789012345").is_some());
}
