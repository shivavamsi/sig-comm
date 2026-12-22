# Engineer: project foundations

The machinery that keeps a project correct and safe without anyone remembering to. For an existing project, add what is missing and don't replace working conventions unasked.

Related: `supply-chain.md` (dependencies, CI trust, publishing), `performance.md`.

## New project checklist

1. `cargo new`, or a workspace if `architect/` calls for one.
2. `edition = "2024"` and a `rust-version` (M-LATEST-EDITION, M-MSRV). Test the MSRV in CI if you publish a library. Set `publish = false` on anything not meant for crates.io, and a `license` on anything that is: `deny.toml` rejects a crate with neither.
3. Pin the toolchain: `config/rust-toolchain.toml`. Production builds use stable; nightly only for tools like Miri and fuzzing, invoked with `cargo +nightly`.
4. Commit `Cargo.lock`.
5. Copy what you need from `config/`:

| File | Goes to | Purpose |
|---|---|---|
| `lints.toml` | append to `Cargo.toml` | compiler and Clippy lints |
| `clippy.toml` | repo root | allow unwrap and friends in tests |
| `rustfmt.toml` | repo root | formatting |
| `profile.toml` | append to root `Cargo.toml` | release hardening |
| `cargo-config.toml` | `.cargo/config.toml` | dependency cooldown |
| `deny.toml` | repo root | advisories, licences, sources, bans |
| `ci.yml` | `.github/workflows/ci.yml` | the gates, on every change and weekly |

6. Run `shared/gates.sh` and fix what it reports.

## Lints

`config/lints.toml` turns on the standard groups plus lints that catch security-relevant habits. In a workspace, put them under `[workspace.lints]` and add `[lints] workspace = true` to each member. Raise `unwrap_used`, `indexing_slicing` and `arithmetic_side_effects` to `deny` in crates that parse untrusted input.

Silence a lint where it is wrong, narrowly, with a reason, using `#[expect]` so it complains once it is no longer needed (M-LINT-OVERRIDE-EXPECT):

```rust
#[expect(
    clippy::unused_async,
    reason = "callers already await it; I/O comes later"
)]
pub async fn ping() {}
```

On an existing codebase, adopt lints in steps. Hundreds of new warnings get ignored.

## Build profiles

`config/profile.toml` explains each setting. The one that matters most: release builds wrap integer overflow silently unless `overflow-checks = true`. Leave `debug-assertions` and `overflow-checks` at their defaults in dev and test.

## Features

Features are additive: enabling one never removes or changes an item (M-FEATURES-ADDITIVE). Test relevant combinations with `cargo hack --feature-powerset`. Put shared test helpers behind a `test-util` feature (M-TEST-UTIL); never make security checks bypassable through a production feature.

## Operability

- Structured `tracing` events with named fields, not formatted strings (M-LOG-STRUCTURED). Libraries never `println!`.
- Redact before logging; never log request bodies or headers wholesale.
- Health check, graceful shutdown with a deadline, and metrics for queue depth, rejections and timeouts.

## Release

- `cargo build --locked --release`; `cargo auditable build --release` embeds the dependency list so a shipped binary can be audited later.
- Libraries: `cargo semver-checks` before publishing.
- Containers: multi-stage build, minimal runtime image, non-root user, no toolchain or secrets in the final layer.
- Keep the toolchain current. Cargo had security fixes in 1.94.1 and 1.96.
