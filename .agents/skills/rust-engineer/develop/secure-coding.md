# Secure coding

Traps that compile cleanly and pass happy-path tests.

Contents: [Panics](#panics-from-input) · [Numbers](#numbers) · [Allocation and reads](#allocation-and-reads) · [Paths and files](#paths-and-files) · [Processes and queries](#processes-and-queries) · [Parsing](#parsing) · [Network](#network) · [Secrets and crypto](#secrets-and-crypto) · [Authorization](#authorization) · [Logging](#logging) · [Cleanup](#cleanup)

## Panics from input

Indexing, range slicing, `unwrap`, `expect`, `assert!`, division or remainder by zero, and `copy_from_slice` with unequal lengths all panic.

```rust
/// The first eight bytes of `line`, if it has them on a character boundary.
#[must_use]
pub fn prefix(line: &str) -> Option<&str> {
    // `&line[..8]` panics on short input and on a cut inside a multi-byte character.
    line.get(..8)
}
```

## Numbers

Release builds wrap on overflow unless configured otherwise, and `as` truncates silently.

```rust
#[derive(Debug, thiserror::Error)]
pub enum SizeError {
    #[error("size overflows")]
    Overflow,
    #[error("size exceeds the limit")]
    TooLarge,
}

pub const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;

/// Bytes needed for an RGBA image whose dimensions came from a file header.
///
/// # Errors
/// Fails when the size overflows or exceeds [`MAX_IMAGE_BYTES`].
pub fn image_len(width: u32, height: u32) -> Result<usize, SizeError> {
    // `(width * height * 4) as usize` can wrap and allocate far too little.
    let bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(SizeError::Overflow)?;
    usize::try_from(bytes)
        .ok()
        .filter(|&n| n <= MAX_IMAGE_BYTES)
        .ok_or(SizeError::TooLarge)
}
```

`saturating_*` is right for counters and metrics, wrong for sizes and money, where a silently clamped value is still wrong.

## Allocation and reads

A length in a header is a claim by the sender. Check it before allocating, and cap any read whose end the sender controls.

```rust
use std::io::{self, Read};

pub const MAX_FRAME: usize = 64 * 1024;

/// Reads a 4-byte big-endian length, then that many bytes.
///
/// # Errors
/// Fails on I/O errors, truncation, or a length above [`MAX_FRAME`].
pub fn read_frame(reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut header = [0_u8; 4];
    reader.read_exact(&mut header)?;
    let len = usize::try_from(u32::from_be_bytes(header))
        .ok()
        .filter(|&n| n <= MAX_FRAME)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "frame too large"))?;
    let mut body = vec![0; len];
    reader.read_exact(&mut body)?;
    Ok(body)
}

/// Reads to the end, refusing more than `limit` bytes.
///
/// # Errors
/// Fails on I/O errors or when the source is longer than `limit`.
pub fn read_limited(reader: impl Read, limit: u64) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    reader
        .take(limit.saturating_add(1))
        .read_to_end(&mut body)?;
    if u64::try_from(body.len()).is_ok_and(|n| n <= limit) {
        Ok(body)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "input too large",
        ))
    }
}
```

Bounding one message is not enough if a peer can send millions, or one byte a minute: also limit counts, concurrency and time.

## Paths and files

`root.join(name)` is not containment. An absolute `name` replaces `root` entirely, and `..` climbs out.

```rust
use std::path::{Component, Path, PathBuf};

/// Joins an untrusted file name to `root`, accepting exactly one plain component.
#[must_use]
pub fn join_file_name(root: &Path, name: &str) -> Option<PathBuf> {
    let mut parts = Path::new(name).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(part)), None) => Some(root.join(part)),
        _ => None,
    }
}
```

That does not stop a symlink already inside `root`. If others can write there, use a capability-based API (`cap-std`), and don't rely on check-then-open: the file can change in between. Generating your own file names (an ID) is better than sanitizing theirs. Archive entries are untrusted paths too.

```rust
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;

/// Creates a new file, with owner-only permissions on Unix.
///
/// # Errors
/// Fails if anything, including a symlink, already exists at `path`.
pub fn write_new_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(contents)
}
```

Temporary files: `tempfile`, never a predictable name in a shared directory.
On Windows, configure an appropriate ACL if the file must be private; this example does not set one.

## Processes and queries

Never build a shell command from input. Passing arguments separately stops shell injection but not option injection: a value like `--output=x` is still read as a flag.

```rust
use std::io;
use std::process::{Command, Output};

/// # Errors
/// Fails for a revision that looks like an option, or if git cannot run.
pub fn show_commit(revision: &str) -> io::Result<Output> {
    if revision.starts_with('-') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid revision",
        ));
    }
    Command::new("git")
        .args(["log", "-1", "--end-of-options", revision])
        .output()
}
```

SQL: bind every value (`query("... WHERE email = $1").bind(email)`). Column names and sort directions cannot be bound, so map them from an enum to fixed strings. The same applies to LDAP, templates and HTML.

## Parsing

Limit the size before parsing, reject unknown fields where silently ignoring them would mislead, and validate into domain types (`design/guide.md`).

```rust
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateUser {
    pub name: String,
}

pub const MAX_BODY: usize = 16 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("body too large")]
    TooLarge,
    #[error("invalid body")]
    Invalid(#[from] serde_json::Error),
}

/// # Errors
/// Fails for oversized or malformed bodies.
pub fn parse_create_user(body: &[u8]) -> Result<CreateUser, ParseError> {
    if body.len() > MAX_BODY {
        return Err(ParseError::TooLarge);
    }
    Ok(serde_json::from_slice(body)?)
}
```

Keep `serde_json`'s recursion limit on. `deny_unknown_fields` does not combine with `flatten`. For hand-written binary or text parsers, add a fuzz target.

## Network

- Inbound: body and header limits, read timeouts, a cap on concurrent connections and requests, rate limits on expensive or guessable operations.
- Outbound: connect and total timeouts (most clients have no total timeout by default), a redirect policy, a response size cap.
- A URL from a user is server-side request forgery waiting to happen. Allow-list hosts. If arbitrary hosts are a requirement, check the resolved addresses, connect to the address you checked (DNS can change between the two), re-check on redirect, and enforce egress rules outside the process.
- Never turn off certificate verification.

## Secrets and crypto

```rust
use secrecy::{ExposeSecret, SecretString};

#[derive(Debug)]
pub struct ApiConfig {
    pub host: String,
    pub key: SecretString, // `Debug` shows a redaction marker
}

#[must_use]
pub fn bearer(config: &ApiConfig) -> String {
    format!("Bearer {}", config.key.expose_secret())
}
```

Keep secrets out of command-line arguments, source, and `derive(Serialize)` types. `secrecy` and `zeroize` wipe what they own, not copies you made.

Compare secrets and MACs in constant time:

```rust
use hmac::{Hmac, KeyInit, Mac}; // hmac 0.13; on 0.12 leave out `KeyInit`
use sha2::Sha256;

/// True when `signature` is the HMAC-SHA256 of `message` under `key`.
#[must_use]
pub fn verify_mac(key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(key) else {
        return false;
    };
    mac.update(message);
    mac.verify_slice(signature).is_ok() // constant time; `==` on digests is not
}
```

A valid signature does not stop replay: include a timestamp or nonce in the signed data and reject old or repeated ones. For other comparisons use `subtle`. Tokens come from the operating system's randomness (`getrandom`), at least 128 bits. Passwords are hashed with `argon2`, never a plain digest. Use a library's authenticated encryption; don't assemble modes yourself.

## Authorization

Check on every access to every object, not only at login: `invoice(id)` that ignores who is asking is the commonest serious flaw, and no type system notices. Make the principal a required parameter of data access, and put the ownership filter in the query. Deny by default.

## Logging

`#[tracing::instrument]` records arguments unless told otherwise; use `skip_all` and name the fields you want. Log identifiers, not payloads. Ensure the log formatter escapes untrusted fields, including newlines.

## Cleanup

`Drop` must not panic. It is also not guaranteed to run (`process::exit`, abort, leaks, `Rc` cycles), so security-critical cleanup such as releasing a lease or revoking a token needs an explicit call as well (ANSSI LANG-DROP-SEC).

Keep the default `HashMap` hasher for keys an outsider chooses. If users supply regex patterns, set the builder's size limit.
