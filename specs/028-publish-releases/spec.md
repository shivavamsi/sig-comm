# Feature Specification: Publish downloadable GitHub Releases

**Feature Branch**: `feature/028-publish-releases` (created by the project owner)

**Created**: 2026-12-24

**Status**: Draft

**Input**: The owner wants one command to create a release and attach ready-to-use packages.

**Scope check**: Publish the Mac package built under [021](../021-install-macos-service/spec.md)
and [022](../022-upgrade-safely/spec.md) after [023](../023-verify-service-release/spec.md).
Linux compatibility is planned for later releases. Windows is deferred.

## User Scenarios & Testing

### User Story 1 - Install from a release (Priority: P1)

I want to download both Mac programs together without cloning or compiling the project.

**Why this priority** — A source archive alone leaves a new user without a program to run.

**Independent Test** — Start with a reviewed commit and an unused version.
Run the owner command against a simulated publisher. Inspect the assets as a user would.

**Acceptance Scenarios**

1. **Given** a reviewed commit and approved evidence, **when** the owner publishes,
   **then** the command creates the tag on that commit and publishes one release with
   an Apple Silicon ZIP and checksums for the ZIP and upgrade manifest.
   The ZIP includes both executable programs, the manifest, license and example app.
2. **Given** a preview tag, **when** the owner publishes it, **then** it is visibly a prerelease,
   discloses signing and verification limits and does not replace the latest stable release.
3. **Given** a missing commit, version mismatch, invalid archive, failed build or unapproved stable
   release, **when** the command runs, **then** it stops before creating a tag or publishing.
4. **Given** an existing tag, **when** the owner repeats the command, **then** the owner sees
   an error and the tag and any existing release assets remain intact.

### Edge Cases

- A failed upload may leave a tag and a draft. Inspect both before retrying.
- The default branch advances during the build. Keep the originally selected commit.
- The created tag points to a different commit. Stop before uploading.

## Requirements

### Functional Requirements

- **FR-001**: Build the exact GitHub commit selected by the owner. Default to the latest
  commit on the default branch at startup. Exclude local edits, account data and development artifacts.
- **FR-002**: Verify the platform, package contents and versions before publication.
  Name the package by version and platform. Include the installation link and checksums.
- **FR-003**: Require the release evidence check for stable versions. Mark previews explicitly.
- **FR-004**: Publish only on an explicit owner invocation. Report the release location or
  the failed step. Never replace a release or change the working files.
- **FR-005**: After all required checks pass, create the version tag on the built commit.
  Verify the tag before publication. Refuse an existing tag.

### Security and Failure Behavior

- **Requirements covered** — PF-1, RS-1 and RS-8 in the [baseline](../../docs/requirements.md).
- **Trust boundaries** — The owner reviews the source and authenticates to GitHub.
  Never print credentials. Only run trusted source from the project repository.
- **Denied cases** — Refuse malformed versions, wrong hardware, missing access and tag changes.
- **Limits** — One version, one supported platform and one upload attempt per invocation.
- **Failure and restart** — Never report success on partial upload. Check GitHub before retrying
  an interrupted operation. Clean up local staging files on ordinary failures.
- **Data handling** — Package only listed files. Keep release assets out of source history.
- **Tests** — Use a simulated publisher for success, refusals and interruptions.
  Exercise the package on a supported Mac before claiming installation success.

### Key Entities

- **Release** — A version tag, release notes, a built package and checksums.
- **Preview** — A test release with a visible warning about incomplete verification.

## Success Criteria

### Measurable Outcomes

- **SC-001**: One invocation creates one tag and publishes exactly two assets. Both executables match the tag’s
  version, both checksums match and a new user needs zero build steps.
- **SC-002**: No negative test produces a published release or overwrites an existing asset.

## Assumptions

- The owner controls tag creation and publication by running the command under constitution X.
- A preview remains distinct from approval for production use.
