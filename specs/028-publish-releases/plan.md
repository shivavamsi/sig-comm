# Implementation Plan: Publish Downloadable GitHub Releases

**Branch**: `feature/028-publish-releases` (created by the project owner) | **Date**: 2026-12-25 |
**Spec**: [spec.md](spec.md)

## Summary

`scripts/publish-release.sh <tag> [commit]` builds one commit fetched from GitHub, checks what it built,
creates the tag on that commit and publishes the ZIP and `SHA256SUMS`.

## Design

- **Source**: the commit's archive from GitHub, unpacked into a staging folder under `target/` that is
  removed on exit.
- **Package**: the two programs, their manifest, the licence and the example client of
  `crates/cli/examples/agent.rs`, ready-built as `examples/agent`.
- **Order**: build, check both versions and the archive, then create the tag, read it back and publish. Nothing
  is uploaded before the tag is known to name the built commit.
- **Stable**: the fetched commit's `scripts/check-evidence.sh` has to approve it, which needs the M3 cases
  and the M4 cases with a real group. A preview skips that and is marked as a pre-release that does not become
  the latest.
- **Tests**: `scripts/tests/publish-release-test.sh` replaces GitHub, the build and the platform with fakes.

## Known limit

Cargo also reads configuration from the folders above the one it builds in, so the project's
`.cargo/config.toml` reaches a release build. It holds only the seven-day release age rule, and a `--locked`
build keeps the recorded versions. Publish from a checkout where that file, and any above it, is as expected.

## Validate

Publish a preview, then install it on a supported Mac as [the guide](../../docs/install.md) says.
