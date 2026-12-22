# Design

Turn requirements into types and signatures that are hard to misuse. Output: `templates/design.md` filled in, with signatures that would compile.

## 1. Start from invariants and misuse

List what must always be true ("a payload is never processed before its signature is checked") and how a caller could get it wrong. Each invariant should end up enforced by a type where possible, by a runtime check where not, and by a test either way.

## 2. Make illegal states unrepresentable

**Parse, don't validate.** Turn raw input into a type with private fields and a fallible constructor (M-STRONG-TYPES-GUARD). Code that receives the type never has to re-check it.

```rust
use serde::Deserialize;

/// A user name: 3 to 32 ASCII letters, digits or underscores.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Username(String);

#[derive(Debug, thiserror::Error)]
#[error("user name must be 3-32 characters of a-z, A-Z, 0-9 or _")]
pub struct InvalidUsername;

impl TryFrom<String> for Username {
    type Error = InvalidUsername;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        let valid = (3..=32).contains(&raw.len())
            && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if valid {
            Ok(Self(raw))
        } else {
            Err(InvalidUsername)
        }
    }
}

impl Username {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
```

Watch the side doors: a plain `#[derive(Deserialize)]` builds the value without running your check, as do a `pub` field, a derived `Default`, an infallible `From`, and database row mapping.

**Encode order of operations in the type.** When a step must not be skipped, give each stage its own type:

```rust
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use std::marker::PhantomData;

#[derive(Debug)]
pub struct Unverified;
#[derive(Debug)]
pub struct Verified;

pub struct Payload<State> {
    bytes: Vec<u8>,
    _state: PhantomData<State>,
}

#[derive(Debug, thiserror::Error)]
#[error("signature check failed")]
pub struct BadSignature;

impl Payload<Unverified> {
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            _state: PhantomData,
        }
    }

    /// Consumes the payload; only a valid HMAC-SHA256 tag yields a verified one.
    ///
    /// # Errors
    /// Returns [`BadSignature`] when `tag` does not match the bytes under `key`.
    pub fn verify(self, key: &[u8], tag: &[u8]) -> Result<Payload<Verified>, BadSignature> {
        let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(key) else {
            return Err(BadSignature);
        };
        mac.update(&self.bytes);
        if mac.verify_slice(tag).is_err() {
            return Err(BadSignature);
        }
        Ok(Payload {
            bytes: self.bytes,
            _state: PhantomData,
        })
    }
}

impl<State> std::fmt::Debug for Payload<State> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Show the size, never the body: it may hold personal data.
        f.debug_struct("Payload")
            .field("len", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

impl Payload<Verified> {
    /// Only verified payloads expose their contents.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}
```

`verify` does the real check itself. Don't let the caller pass in the check or its result: `|_| true` would produce a `Verified` payload. The key comes from trusted configuration, never from the request. Typestate enforces the sequence only when the transition itself is trusted.

The same idea gives capability types: if `Admin` can only be constructed by the authentication module, a function taking `&Admin` cannot be called without authentication.

Use enums instead of combinations of booleans and `Option`s that allow nonsense.

## 3. Shape the public API

| Guideline | Source |
|---|---|
| Accept borrows (`&str`, `&[T]`, `impl AsRef<Path>`); take ownership only when you keep the value | M-IMPL-ASREF |
| Use the most specific std type (`PathBuf`, `Duration`, `NonZeroU32`), not `String` or `u64` | M-STRONG-TYPES |
| No `Arc`, `Box`, `RefCell` or `Mutex` in signatures unless that is the point of the API | M-AVOID-WRAPPERS |
| Don't expose third-party types in public signatures without a clear benefit | M-DONT-LEAK-TYPES |
| Four or more optional settings: use a builder that validates in `build()` | M-INIT-BUILDER, M-BUILD-RESULT |
| `#[non_exhaustive]` on public enums and structs likely to grow | |
| Derive the common traits; every public type is `Debug`, secret holders redact | M-PUBLIC-DEBUG, C-COMMON-TRAITS |
| Futures and service types are `Send` | M-TYPES-SEND |
| Name things for what they do; avoid `Manager`, `Service`, `Factory` | M-WEASEL-WORDS |
| Seal a trait that outside code must not implement | C-SEALED |
| Each item is reachable by one path; no preludes or glob re-exports | M-SINGLE-ITEM-PATH |

## 4. Choose the level of abstraction

Climb only as far as you need: **concrete type, then enum, then generic, then `dyn Trait`** (M-DI-HIERARCHY). Add a trait when a second implementation exists or users must supply one. For test doubles alone, an enum with a test-only variant is often enough (M-MOCKABLE-SYSCALLS). `async fn` in traits is not `dyn`-compatible; if you need both, return a boxed future or keep it generic.

## 5. Assign ownership

For each piece of state: who owns it, who may mutate it, how others reach it (borrow, message, clone of a handle), and when it is dropped. If the answer is "everything holds an `Arc<Mutex<_>>`", revisit the design.

## 6. Design failures

Read `error-design.md`.
