# Dependencies

Every direct dependency of sig-comm: where it comes from, why it is there and who checked it. The tests
in `crates/signal/tests` read the Releases, Vetting and Exceptions tables, so keep their columns. Times
are in UTC.

A release may be adopted seven days after publication. Only a reviewed security fix may come sooner,
with a row under [Exceptions](#exceptions).

## Releases

| Name | Version | Commit | Published | Adopted |
|------|---------|--------|-----------|---------|
| libsignal | 0.108.8 | `b248c7c0fff748b3a105cdd224e9205144996b6c` | 2026-12-02T03:28:14Z | 2026-12-23T01:01:29Z |
| Signal Desktop | 8.38.0 | `3a07c855faf1d584a012983462b6f7d50ac697ed` | 2026-12-10T22:15:17Z | 2026-12-23T01:01:29Z |
| boring | signal-v5.4.0 | `cf8e8093c66fc8b446a2d5bd64a485dc02053473` | 2026-11-12T01:30:30Z | 2026-12-23T02:18:43Z |
| proptest | 1.11.0 | - | 2026-03-24T11:01:38Z | 2026-12-23T01:01:29Z |
| prost | 0.14.4 | - | 2026-06-07T10:13:40Z | 2026-12-23T01:01:29Z |
| prost-build | 0.14.4 | - | 2026-06-07T10:14:03Z | 2026-12-23T01:01:29Z |
| rand | 0.9.4 | - | 2026-04-13T15:38:14Z | 2026-12-23T01:01:29Z |
| serde_json | 1.0.157 | - | 2026-12-07T03:08:15Z | 2026-12-23T02:58:31Z |
| toml_edit | 0.25.12 | - | 2026-05-27T15:34:17Z | 2026-12-23T02:58:31Z |

## Vetting

"Brings in" counts the packages each one adds on macOS, counted separately for each.

| Name | License | Maintenance | Purpose | Brings in | Reviewed by | Reviewed on |
|------|---------|-------------|---------|-----------|-------------|-------------|
| libsignal | AGPL-3.0-only | Signal's own. 0.110.0 on 2026-12-18 | Signal's cryptography, protocol and networking (SP-5): `libsignal-protocol`, `libsignal-net` and `libsignal-net-chat` | 310 together on macOS: RustCrypto, libcrux, SPQR, zkgroup, tokio, hyper, tonic, BoringSSL | Claude (AI), owner review pending | 2026-12-22 |
| Signal Desktop | AGPL-3.0-only | Signal's own. 8.39.3 on 2026-12-18 | Message definitions | Two `.proto` files, no code | Claude (AI), owner review pending | 2026-12-22 |
| boring | Apache-2.0 (`boring-sys` MIT, the bundled BoringSSL Apache-2.0) | Signal's fork of Cloudflare's. Tagged 2026-11-12 | TLS under libsignal's networking | `boring-sys` builds BoringSSL from C and C++ source with CMake, and its build runs git (constitution X) | Claude (AI), owner review pending | 2026-12-22 |
| proptest | MIT OR Apache-2.0 | Active. 1.12.0 on 2026-10-10 | Tests only: text round trips with generated input | 19: rand, regex-syntax | Claude (AI), owner review pending | 2026-12-22 |
| prost | Apache-2.0 | Active. 0.14.6 on 2026-11-12 | Reads and writes Signal's messages | 9: bytes, prost-derive | Claude (AI), owner review pending | 2026-12-22 |
| prost-build | Apache-2.0 | Active. 0.14.6 on 2026-11-12 | Build only: generates code from the definitions | 34: syn, regex, petgraph, tempfile | Claude (AI), owner review pending | 2026-12-22 |
| rand | MIT OR Apache-2.0 | Active. 0.10.5 on 2026-12-09 | Tests only: the random source libsignal's functions take | 12: rand_chacha, rand_core | Claude (AI), owner review pending | 2026-12-22 |
| serde_json | MIT OR Apache-2.0 | Active. 1.0.157 on 2026-12-07 | Tests only: reads the dependency list that Cargo reports | 4: itoa, memchr, serde_core, zmij | Claude (AI), owner review pending | 2026-12-22 |
| toml_edit | MIT OR Apache-2.0 | Active. 0.25.22 on 2026-12-17 | Tests only: reads the check settings | 8: winnow, toml_parser, indexmap | Claude (AI), owner review pending | 2026-12-22 |

## Exceptions

| Name | Release | Rule | Reason | Reviewed by | Revisit by |
|------|---------|------|--------|-------------|------------|

None.

Every exception needs a row with a reason, a reviewer and a time to revisit it, written like
`2027-01-31T00:00:00Z`. The rule is one of:

- `age`: a reviewed security fix younger than seven days. Release is its version, or its commit for code from
  a repository. The exception covers that release only, so the next one needs its own. Add the release to the
  Releases table too.
- `advisory`: an ID in an `ignore` list in `deny.toml` or `.cargo/audit.toml`.
- `license`: a crate in the `exceptions` list in `deny.toml`.

Write `-` as the release of an advisory.

The checks refuse an ignored advisory or a crate license without its row, and any row that has expired or
that nothing needs.

For an `age` exception, resolve that one crate with
`CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update -p <crate> --precise <version>`. Without the
override Cargo keeps the seven-day rule, also with `--precise`. The checks verify the age of recorded
releases only, so review every other change to `Cargo.lock`.

## Where the pins come from

- **libsignal**: the version that Signal Desktop 8.38.0 uses. That was the newest stable Desktop release at
  least seven days old on 2026-12-22.
- **Message definitions**: `SignalService.proto` and `DeviceMessages.proto`, copied unchanged from that
  Desktop commit. The checks compare them with `crates/signal/protos/SHA256SUMS`.
- **Registry versions**: the ones in libsignal's lock file at that commit. `rand` stays on 0.9 because
  libsignal's functions take 0.9's types. `serde_json` is newer than libsignal's 1.0.150, because our lock file
  already had 1.0.157.
- **`Cargo.lock`**: started from libsignal's lock file, so the packages we share with it are the versions
  Signal built.
- **`boring`**: Signal's fork, at the tag that libsignal names. `Cargo.toml` repeats libsignal's two
  `[patch.crates-io]` lines. No crate asks for the crates.io packages today, so they change nothing yet.

Cargo won't choose a release younger than seven days (`.cargo/config.toml`). It keeps versions already in
`Cargo.lock`, and the age test covers only direct dependencies, so review every lock file change.

## Foundation gate

Recorded 2026-12-22 on macOS 27.3, Apple Silicon. The gate stays open until the Linux run.

- **Build**: `scripts/check.sh --offline` passed from an empty `target/` in 142 seconds, including
  BoringSSL, with sources already downloaded. Linux and the hosted checks: not run.
- **Refusals**: `scripts/tests/dependencies-test.sh` made 29 prepared changes, and each was refused.
- **Records**: all nine direct dependencies, the message definitions and `boring` have a release and a
  vetting record.
- **Licenses**: `cargo deny` accepts every package against the list in `deny.toml`. It does not see the C
  and C++ code inside `boring-sys`: BoringSSL at this commit is Apache-2.0, checked by hand.
- **Lock file**: 381 packages. The 357 from crates.io were each at least 15 days old at adoption. Twenty
  come from Signal's repositories and four are ours.
- **Exceptions**: none.
- **Warnings left**:
  - Three unmaintained packages that Signal's crates bring in: `bincode` (RUSTSEC-2025-0141, through
    `zkgroup`), `chrono` (RUSTSEC-2026-0543, through `attest`) and `proc-macro-error2`
    (RUSTSEC-2026-0173, through `libcrux`).
  - Two `hashbrown` versions: 0.15 through `prost-build` and 0.17 through `indexmap`.
  - Six `unused-wrapper` notes, for boundary rules on crates or links that don't exist yet.

## Building BoringSSL

`libsignal-net` compiles Signal's `boring-sys`. Its build script runs `git init` and `git apply` on a copy
of BoringSSL in the build folder, and BoringSSL's CMake files ask git for a version. The project owner
allowed this on 2026-12-22 (constitution X). No other package built for macOS or Linux calls git.

## Functions later specs need

Checked against the libsignal 0.108.8 source on 2026-12-22. The tests compile against the ones for 007,
009, 011 and 012, so a release without them fails.

| Spec | Need | Found |
|------|------|-------|
| 007 | Production server and chat connection | `libsignal_net::env::PROD`, `chat::ChatConnection` |
| 007 | Expired app version, unlinked device | `ConnectError::AppExpired`, `ConnectError::DeviceDeregistered` |
| 008 | Linking by QR code | `libsignal-provisioning`, `ProvisioningEvent` |
| 009 | Safety numbers | `Fingerprint` |
| 010 | Session repair | `DecryptionErrorMessage` |
| 010 | Pre-key upload | Only in the gRPC interface, which libsignal's app bindings don't expose yet. Confirm that Signal's server accepts it, or send the request directly |
| 011 | Decryption and sealed sender | `message_decrypt`, `sealed_sender_decrypt` |
| 012 | Sending and device changes | `send_message`, `send_sync_message`, `MismatchedDeviceError` |
| 012 | Signature linking the two identities | `sign_alternate_identity` |
| 024 | Group state | `zkgroup` |
