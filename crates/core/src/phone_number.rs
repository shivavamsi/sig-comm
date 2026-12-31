//! A phone number in the one form sig-comm accepts. It grants nothing, and is kept only to show
//! who waits for approval.

use std::fmt;

/// `+`, a country code and digits, at most fifteen of them.
#[derive(Clone, PartialEq, Eq)]
pub struct PhoneNumber(String);

const MOST_PHONE_DIGITS: usize = 15;

impl PhoneNumber {
    /// Refuses anything else and corrects nothing.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('+')?;
        let is_number = digits.len() <= MOST_PHONE_DIGITS
            && digits.bytes().all(|byte| byte.is_ascii_digit())
            && digits.starts_with(|first| first != '0');
        is_number.then(|| Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PhoneNumber {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PhoneNumber(..)")
    }
}
