//! Property tests. Copy to `tests/properties.rs` and replace `encode`/`decode`
//! with the crate's own functions. Needs `proptest` in dev-dependencies.

use proptest::prelude::*;

const MAX_LEN: usize = 1024;

// Stand-ins for the code under test: a one-byte-tag, length-prefixed record.
fn encode(tag: u8, body: &[u8]) -> Option<Vec<u8>> {
    let len = u16::try_from(body.len())
        .ok()
        .filter(|&n| usize::from(n) <= MAX_LEN)?;
    let mut out = vec![tag];
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(body);
    Some(out)
}

fn decode(input: &[u8]) -> Option<(u8, &[u8])> {
    let (&tag, rest) = input.split_first()?;
    let (len, body) = rest.split_first_chunk::<2>()?;
    let len = usize::from(u16::from_be_bytes(*len));
    (len <= MAX_LEN && body.len() == len).then_some((tag, body))
}

proptest! {
    /// What we write, we read back.
    #[test]
    fn round_trips(tag: u8, body in prop::collection::vec(any::<u8>(), 0..=MAX_LEN)) {
        let wire = encode(tag, &body).expect("body is within the limit");
        prop_assert_eq!(decode(&wire), Some((tag, body.as_slice())));
    }

    /// Hostile bytes never panic, and anything accepted respects the limit.
    #[test]
    fn arbitrary_input_is_handled(input in prop::collection::vec(any::<u8>(), 0..4096)) {
        if let Some((_, body)) = decode(&input) {
            prop_assert!(body.len() <= MAX_LEN);
        }
    }

    /// Cutting a valid record short always rejects it.
    #[test]
    fn truncation_is_rejected(
        body in prop::collection::vec(any::<u8>(), 1..64),
        cut in any::<prop::sample::Index>(),
    ) {
        let wire = encode(1, &body).expect("body is within the limit");
        let end = cut.index(wire.len());
        prop_assert_eq!(decode(&wire[..end]), None);
    }
}
