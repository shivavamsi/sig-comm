# Research: Vetted Dependencies

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Which releases to pin

- **Decision**: Use the newest stable Signal Desktop release that is at least seven days old, and the
  libsignal version that it uses
- **Rationale**: Signal has already shipped that pair together. On 2026-12-21 this is Desktop v8.38.0 with
  libsignal v0.108.8. Desktop v8.39.3 with v0.109.3 qualifies on 2026-12-25. Repeat the lookup when 004
  starts
- **Alternatives considered**: libsignal v0.110.0 was published on 2026-12-18 and is still too new. It
  remains the baseline for review only

## R2. Differences between versions

- **Decision**: Check that every function named in these plans exists in the chosen version before coding
- **Rationale**: The research read v0.110.0. The chosen version may be older and Signal may change functions
  without notice
- **Alternatives considered**: Assuming that they are the same

## R3. Patched libraries

- **Decision**: Repeat Signal's `boring` and `boring-sys` replacements in our root `Cargo.toml`, by the tag
  that libsignal names. `Cargo.lock` holds the commit, and a test compares it with the record
- **Rationale**: Cargo applies replacements only from the root project. Today no crate asks for the
  crates.io packages, so they change nothing until one does
- **Alternatives considered**: Writing the commit instead of the tag, which Cargo silently ignores

## R4. Git source rule

- **Decision**: Allow the `signalapp` organization and set `required-git-spec` to `tag`. A test checks that
  our own entries use an exact commit
- **Rationale**: libsignal itself refers to its forks by tag, so the stricter `rev` setting would refuse it.
  `Cargo.lock` still fixes every commit
- **Alternatives considered**: The `rev` setting fails. Allowing all git sources is unsafe

## R5. Licenses

- **Decision**: Start from the list that libsignal accepts for its own releases, then add AGPL-3.0-only.
  Review anything else individually
- **Rationale**: These licenses are already used together in Signal's AGPL releases
- **Alternatives considered**: Allowing every open-source license

## R6. Overflow checks

- **Decision**: Keep them on for every library
- **Rationale**: Signal turns them off for three cryptographic libraries to gain speed, which this workload
  does not need
- **Alternatives considered**: Copying Signal's exceptions
