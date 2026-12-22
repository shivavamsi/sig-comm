# Research: Development Environment

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Rust version

- **Decision**: Pin 1.100.1, which is installed on the owner's Mac
- **Rationale**: It is newer than the 1.93.1 minimum that libsignal v0.110.0 declares, and it supports the
  dependency waiting period needed in 004
- **Alternatives considered**: libsignal's own 1.98.1 pin lacks nothing we need but is older. An unpinned
  `stable` would change without review

## R2. Build tools

- **Decision**: Require clang with libclang, cmake, make and protoc
- **Rationale**: libsignal's README lists them. BoringSSL needs a C compiler and cmake, and the message
  definitions need protoc
- **Open point**: The README also lists Python 3.11+ and git for building its repository. Neither is required
  here. The first libsignal build in 004 decides whether this list changes
- **Alternatives considered**: Prebuilt Signal libraries exist only for Java, Swift and Node

## R3. Version rules

- **Decision**: Use Rust 1.100.1, [cargo-deny 0.22.3](https://docs.rs/crate/cargo-deny/latest)
  and [cargo-audit 0.23.0](https://docs.rs/crate/cargo-audit/0.23.0). Accept these inclusive major
  versions on both targets: clang and matching libclang 14–22, CMake 3–4, Make 3–4,
  protoc 3–35. Verify the selected tools on both targets before adopting the rules
- **Rationale**: Homebrew and apt cannot reliably install an exact older version. A recorded range is still
  an agreed version
- **Alternatives considered**: Exact versions everywhere would fail on most computers. No rule at all would
  hide problems

## R4. Preventing silent installs

- **Decision**: Run Rust tools with `RUSTUP_AUTO_INSTALL=0`
- **Rationale**: `rustup` can otherwise download a missing toolchain during a check, which breaks the
  read-only rule
- **Alternatives considered**: Asking contributors to check by hand

## R5. Time limit without extra tools

- **Decision**: Start each check in the background and stop it after 5 seconds
- **Rationale**: macOS has no `timeout` command by default
- **Alternatives considered**: Installing GNU coreutils only for this script
