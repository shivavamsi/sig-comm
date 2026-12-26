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
| rusqlite | 0.44.0 | - | 2026-12-10T13:41:03Z | 2026-12-23T03:35:31Z |
| nix | 0.32.0 | - | 2026-11-14T19:28:01Z | 2026-12-23T03:35:31Z |
| log | 0.4.33 | - | 2026-06-20T22:08:55Z | 2026-12-23T03:35:31Z |
| tokio | 1.54.1 | - | 2026-10-21T21:05:43Z | 2026-12-23T03:58:46Z |
| serde | 1.0.228 | - | 2025-09-27T16:51:35Z | 2026-12-23T03:58:46Z |
| toml | 1.1.2 | - | 2026-04-01T21:24:09Z | 2026-12-23T03:58:46Z |
| clap | 4.6.1 | - | 2026-04-15T18:59:05Z | 2026-12-23T03:58:46Z |
| http | 1.4.2 | - | 2026-06-08T13:35:47Z | 2026-12-23T04:22:59Z |
| rustls | 0.23.46 | - | 2026-10-14T09:54:15Z | 2026-12-23T04:22:59Z |
| base64 | 0.22.1 | - | 2024-04-30T23:16:40Z | 2026-12-23T11:11:47Z |
| qrcode | 0.15.0 | - | 2026-11-19T09:44:43Z | 2026-12-23T11:35:28Z |
| async-trait | 0.1.89 | - | 2025-08-14T17:34:24Z | 2026-12-23T14:12:26Z |
| unicode-segmentation | 1.13.3 | - | 2026-06-01T15:58:43Z | 2026-12-24T01:36:42Z |
| sha2 | 0.11.0 | - | 2026-03-25T15:05:27Z | 2026-12-24T05:14:51Z |
| hyper | 1.10.1 | - | 2026-05-29T17:38:43Z | 2026-12-25T16:57:06Z |
| hyper-util | 0.1.20 | - | 2026-02-02T14:17:16Z | 2026-12-25T16:57:06Z |
| http-body-util | 0.1.3 | - | 2025-03-11T16:49:40Z | 2026-12-25T16:57:06Z |
| uuid | 1.23.4 | - | 2026-06-24T19:25:16Z | 2026-12-25T16:57:06Z |
| Signal storage service | - | `0073461a59b9db536ff8f9ff8e79e3bd866acef7` | 2026-12-16T20:06:18Z | 2026-12-25T16:57:06Z |

## Vetting

"Brings in" counts the packages each one adds on macOS, counted separately for each.

| Name | License | Maintenance | Purpose | Brings in | Reviewed by | Reviewed on |
|------|---------|-------------|---------|-----------|-------------|-------------|
| libsignal | AGPL-3.0-only | Signal's own. 0.110.0 on 2026-12-18 | Signal's cryptography, protocol and networking (SP-5): `libsignal-protocol`, `libsignal-net`, `libsignal-net-chat` and `libsignal-provisioning` | 310 together on macOS: RustCrypto, libcrux, SPQR, zkgroup, tokio, hyper, tonic, BoringSSL | Claude (AI), owner review pending | 2026-12-22 |
| Signal Desktop | AGPL-3.0-only | Signal's own. 8.39.3 on 2026-12-18 | Message definitions | Two `.proto` files, no code | Claude (AI), owner review pending | 2026-12-22 |
| boring | Apache-2.0 (`boring-sys` MIT, the bundled BoringSSL Apache-2.0) | Signal's fork of Cloudflare's. Tagged 2026-11-12 | TLS under libsignal's networking | `boring-sys` builds BoringSSL from C and C++ source with CMake, and its build runs git (constitution X) | Claude (AI), owner review pending | 2026-12-22 |
| proptest | MIT OR Apache-2.0 | Active. 1.12.0 on 2026-10-10 | Tests only: text round trips with generated input | 19: rand, regex-syntax | Claude (AI), owner review pending | 2026-12-22 |
| prost | Apache-2.0 | Active. 0.14.6 on 2026-11-12 | Reads and writes Signal's messages | 9: bytes, prost-derive | Claude (AI), owner review pending | 2026-12-22 |
| prost-build | Apache-2.0 | Active. 0.14.6 on 2026-11-12 | Build only: generates code from the definitions | 34: syn, regex, petgraph, tempfile | Claude (AI), owner review pending | 2026-12-22 |
| rand | MIT OR Apache-2.0 | Active. 0.10.5 on 2026-12-09 | The random source libsignal's functions take, for the keys and password made while linking | 12: rand_chacha, rand_core | Claude (AI), owner review pending | 2026-12-22 |
| serde_json | MIT OR Apache-2.0 | Active. 1.0.157 on 2026-12-07 | Writes and reads the control messages and the one request that links this daemon. In tests, reads the dependency list that Cargo reports | 4: itoa, memchr, serde_core, zmij | Claude (AI), owner review pending | 2026-12-22 |
| toml_edit | MIT OR Apache-2.0 | Active. 0.25.22 on 2026-12-17 | Tests only: reads the check settings | 8: winnow, toml_parser, indexmap | Claude (AI), owner review pending | 2026-12-22 |
| rusqlite | MIT (the SQLite it compiles in is public domain) | Active. 0.44.0 on 2026-12-10 | The daemon's database, with SQLite compiled in | 10: libsqlite3-sys, smallvec, bitflags; cc to build | Claude (AI), owner review pending | 2026-12-22 |
| nix | MIT | Active. 0.32.0 on 2026-11-14 | Safe system calls for users and groups, for who is on the other end of a local connection, for opening files without following links and for a clock that counts sleep | 6: libc, bitflags, cfg-if, memoffset | Claude (AI), owner review pending | 2026-12-22 |
| log | MIT OR Apache-2.0 | Active. 0.4.35 on 2026-10-30 | The one path for log lines, so the daemon can drop what libraries log. The version libsignal builds with | 0 | Claude (AI), owner review pending | 2026-12-22 |
| tokio | MIT | Active. 1.55.0 on 2026-12-20 | Sockets, timers and signals on the daemon's one network thread | 12: mio, libc, socket2, signal-hook-registry, tokio-macros | Claude (AI), owner review pending | 2026-12-22 |
| serde | MIT OR Apache-2.0 | Active. 1.0.230 on 2026-12-08 | Describes the control messages, so that unknown and repeated fields are refused | 6: serde_core, serde_derive, syn | Claude (AI), owner review pending | 2026-12-22 |
| toml | MIT OR Apache-2.0 | Active. 1.2.3 on 2026-11-25 | Reads the settings file. The newest release that accepts the parser versions already locked | 5: toml_parser, toml_datetime, serde_spanned, winnow | Claude (AI), owner review pending | 2026-12-22 |
| clap | MIT OR Apache-2.0 | Active. 4.6.10 on 2026-11-24 | The commands and options of `sig-comm` | 9: clap_builder, clap_derive, syn, heck | Claude (AI), owner review pending | 2026-12-22 |
| http | MIT OR Apache-2.0 | Active. 1.6.0 on 2026-12-01 | The request and status types that libsignal's connection takes. The version libsignal builds with | 2: bytes, itoa | Claude (AI), owner review pending | 2026-12-22 |
| rustls | Apache-2.0 OR ISC OR MIT | Active. 0.23.49 on 2026-12-11 | Tests only: a local server whose certificate Signal has not signed, which must be refused. The version already locked | 18: ring, rustls-webpki, rustls-pki-types | Claude (AI), owner review pending | 2026-12-22 |
| base64 | MIT OR Apache-2.0 | Stable, few releases. 0.22.1 on 2024-04-30 | The base64 in the linking code, the linking request and its authorization header. The version libsignal builds with | 0 | Claude (AI), owner review pending | 2026-12-23 |
| qrcode | MIT OR Apache-2.0 | Maintained at a slow pace. 0.15.0 on 2026-11-19 | Draws the linking code on the terminal. Built without its image features | 0 | Claude (AI), owner review pending | 2026-12-23 |
| async-trait | MIT OR Apache-2.0 | Active. 0.1.89 on 2025-08-14 | Writes the signatures of libsignal's storage traits, which are declared with it. A macro, so it runs only at build time. The version libsignal builds with | 0 | Claude (AI), owner review pending | 2026-12-23 |
| unicode-segmentation | MIT OR Apache-2.0 | Active. 1.14.0 on 2026-12-08 | Finds where each visible character ends, so that no part of a long text breaks one. The version already locked | 0 | Claude (AI), owner review pending | 2026-12-23 |
| sha2 | MIT OR Apache-2.0 | Active. 0.11.3 on 2026-11-30 | Tells whether installed programs are the ones on offer, and checks an upgrade's files. The version libsignal builds with | 0 | Claude (AI), owner review pending | 2026-12-24 |
| Signal storage service | AGPL-3.0-only | Signal's own. Commit of 2026-12-16; `Groups.proto` last changed 2026-11-19 | The group definitions, which say when a group has ended | One `.proto` file, no code | Claude (AI), owner review pending | 2026-12-25 |
| hyper | MIT | Active. 1.13.1 on 2026-12-07 | The one request to Signal's group storage, which libsignal's chat connection does not carry. HTTP/1.1 client only. The version libsignal builds with | 0 | Claude (AI), owner review pending | 2026-12-25 |
| hyper-util | MIT | Active. 0.1.22 on 2026-12-09 | Fits tokio's streams to `hyper` for that request. The version libsignal builds with | 0 | Claude (AI), owner review pending | 2026-12-25 |
| http-body-util | MIT | Active. 0.1.5 on 2026-08-12 | Reads that answer no further than its size limit. The version libsignal builds with | 0 | Claude (AI), owner review pending | 2026-12-25 |
| uuid | Apache-2.0 OR MIT | Active. 1.30.0 on 2026-12-22 | Names the type that libsignal's sender key store takes. The version libsignal builds with | 0 | Claude (AI), owner review pending | 2026-12-25 |

## Exceptions

| Name | Release | Rule | Reason | Reviewed by | Revisit by |
|------|---------|------|--------|-------------|------------|
| webpki-root-certs | 1.0.10 | license | Certificate data under CDLA-Permissive-2.0, a permissive data license. libsignal's network code lists it only for WebAssembly, so it is not built for macOS or Linux | Claude (AI), owner review pending | 2027-03-22T00:00:00Z |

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
  Desktop commit. `Groups.proto`, copied unchanged from the storage service commit above, which is what
  answers about groups. The checks compare all three with `crates/signal/protos/SHA256SUMS`.
- **Registry versions**: the ones in libsignal's lock file at that commit. `rand` stays on 0.9 because
  libsignal's functions take 0.9's types. `serde_json` is newer than libsignal's 1.0.150, because our lock file
  already had 1.0.157. libsignal does not use `toml`, so that pin is our own.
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
| 007 | A limit on what is read ahead of delivery | No setting exists: a message of 64 MiB is accepted. `infra::route::ConnectorFactory` lets sig-comm wrap each connection and pause reading |
| 008 | Linking by QR code | `libsignal-provisioning`, `ProvisioningEvent` |
| 009 | Safety numbers | `Fingerprint` |
| 010 | Session repair | `DecryptionErrorMessage` |
| 010 | Pre-key upload | Only in the gRPC interface, which libsignal's app bindings don't expose yet. Confirm that Signal's server accepts it, or send the request directly |
| 011 | Decryption and sealed sender | `message_decrypt`, `sealed_sender_decrypt` |
| 012 | Sending and device changes | `send_message`, `send_sync_message`, `MismatchedDeviceError` |
| 012 | Signature linking the two identities | `sign_alternate_identity` |
| 024 | Group state | `zkgroup`, in the libsignal release recorded above. It reads a group. The storage
request itself is not in libsignal's app interface, so sig-comm sends it over libsignal's connection rules |
