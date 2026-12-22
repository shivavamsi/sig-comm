# Supply chain

Every dependency can run code on your build machine (`build.rs`, proc macros) and in your product.

## What an attack looks like

On 20 August 2026, new versions of `arrayref`, `internment` and `append-only-vec` were published from a compromised account. They depended on `proc-macro1`, a lookalike of `proc-macro2`, whose build script downloaded and ran a payload. They were live for under two hours (RUSTSEC-2026-0260 covers `arrayref`).

What follows from that:

1. Compiling is executing. Building, testing, or opening a project in an IDE runs dependency code.
2. A patch release of a trusted crate can be hostile. Don't take brand-new versions by reflex.
3. Read `Cargo.lock` diffs. A new crate with a familiar-looking name is the signal.

## Before adding a dependency

- Can std or an existing dependency do it?
- Exact name, checked character by character; the repository link matches the crate.
- Maintained, widely used, licence acceptable, no open advisories.
- What it pulls in: `cargo tree -p <name>`; which of those have build scripts or are proc macros.
- Turn off default features you don't need.
- Record why, for direct dependencies (ANSSI LIBS-VETTING-DIRECT). `cargo vet` records audits if you need that rigour.

## Cooldown

Cargo 1.100 can ignore versions younger than a set age (`config/cargo-config.toml`):

```toml
[registry]
global-min-publish-age = "7 days"
```

Versions already in `Cargo.lock` are unaffected. Older toolchains ignore the setting. When a security fix is newer than the cooldown, take it deliberately, after reading the diff:

```bash
cargo update -p <crate> --config 'resolver.incompatible-publish-age="allow"'
```

## Automated checks

- `cargo deny check`: advisories, banned or duplicate crates, licences, and where crates come from (`config/deny.toml`).
- `cargo audit`: advisories against `Cargo.lock`. Running it beside deny is optional.
- Run on a schedule too. Advisories appear after you merge.
- An ignored advisory needs a reason and a date to revisit.

These find *known* problems. They would not have flagged the August releases in their first minutes; the cooldown and lockfile review are what cover that window.

## Lockfile and sources

- Commit `Cargo.lock`; build with `--locked` in CI so what was reviewed is what builds. (`cargo install` uses the packaged lockfile by default since 1.100.)
- Git dependencies are pinned by `rev`, not a branch.
- Limit registries and git hosts in `deny.toml`.

## CI that builds other people's code

- Pin actions to a commit SHA; a tag can be moved.
- `permissions: contents: read` by default.
- Pull requests from forks run without secrets. Don't check out and build fork code under `pull_request_target`.
- Don't share a writable build cache between untrusted pull requests and release builds.

## Publishing

Use crates.io Trusted Publishing (short-lived tokens from CI via OIDC) instead of a stored API token. Check `cargo package --list` for files that should not ship.

## If a malicious crate reached a build

Treat every machine that compiled it as compromised: isolate it, rotate every credential it could read (registry tokens, cloud keys, SSH keys, CI secrets), rebuild from a clean machine, and check `~/.cargo/registry/cache` to see which machines fetched it. Removing the line from `Cargo.lock` does not undo a build script that already ran.
