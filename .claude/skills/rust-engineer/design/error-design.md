# Error design

## Panic or `Result`?

| Situation | Use |
|---|---|
| Bad input, I/O, network, database, missing file | `Result` |
| A caller broke a documented precondition | panic, and document it under `# Panics` |
| Your own invariant is violated (a bug) | panic with `expect` or `assert!` and a message (M-PANIC-ON-BUG) |
| Anything derived from untrusted input | `Result`, always. A panic here is a denial of service |

A panic means "stop", not "throw" (M-PANIC-IS-STOP). Never use it to report an ordinary failure upward.

## Error types

Follow the codebase's existing convention. Otherwise:

- **Binaries**: `anyhow` (or similar), adding `.context("what we were doing")` at each layer. Don't mix several application error types (M-APP-ERROR).
- **Libraries**: one error type per family of operations, not one enum for the whole crate. If callers should match on the cases, a `#[non_exhaustive]` `thiserror` enum. If the set will change, a struct with a private kind and `is_timeout()`-style methods (M-ERRORS-CANONICAL-STRUCTS).
- Implement `std::error::Error`, `Send`, `Sync`. Keep the cause chain with `#[source]` or `#[from]`.
- Show a cause either in `Display` or through `source()`, not both, or reports print it twice.
- Messages are lowercase with no trailing period, so they compose.

## What crosses a boundary

Internal errors carry detail for operators. Outside callers get a small, stable set with no paths, queries, stack traces or "which half of the credentials was wrong". Log the detail with a correlation ID and return the ID.

```rust
#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    // One public case for "no such user" and "wrong password".
    #[error("invalid credentials")]
    InvalidCredentials,
    #[error("too many attempts")]
    RateLimited,
    #[error("internal error")]
    Storage(#[from] std::io::Error),
}

impl LoginError {
    /// Status and body safe to show to an outside caller.
    #[must_use]
    pub fn public_response(&self) -> (u16, &'static str) {
        match self {
            Self::InvalidCredentials => (401, "invalid credentials"),
            Self::RateLimited => (429, "too many attempts"),
            Self::Storage(_) => (500, "internal error"),
        }
    }
}
```

Keep the timing uniform too: if a missing user skips the password hash, response time reveals which accounts exist. Verify against a dummy hash.

Never put secrets or personal data in an error, including inside a wrapped source error or a `{:?}` of a request.
