# Monthly Signal review

Old Signal clients can stop working, so check Signal's releases once a month and record the result here,
newest first. The project owner decides what to adopt.

## Steps

1. Find the newest stable [Signal Desktop release](https://github.com/signalapp/Signal-Desktop/releases)
   and the `@signalapp/libsignal-client` version in its `package.json`.
2. Check both ages. A release is eligible seven days after publication.
3. Compare its `protos/SignalService.proto` and `protos/DeviceMessages.proto` with `crates/signal/protos`.
4. Compare libsignal's public functions, its license, its accepted licenses and its `[patch]` entries.
5. Try the newer pair in a copy of the project. Change the commit in `Cargo.toml`, copy the newer
   definitions and run `cargo update -p libsignal-protocol`. An agent then checks new build scripts for
   `git` calls, which only `boring-sys` may make (constitution X). Run `cargo test -p sig-comm-signal --test official_components`, where the
   two record tests fail by design, then `cargo deny check` and `cargo audit`.
6. Decide to adopt or keep. To adopt, change `Cargo.toml`, `crates/signal/src/release.rs`, the definitions,
   their `SHA256SUMS` and [dependencies.md](dependencies.md) together, then run `scripts/check.sh`.
7. Add an entry below with the same lines as the last one.

## Reviews

### 2026-12-22

- **Release pair**: Signal Desktop 8.39.3 with libsignal 0.109.3 (commit `ed4fb2a9f2d5b531db2bc16ecf047533aad185f1`)
- **Age**: Desktop 4 days, libsignal 12 days. The pair qualifies from 2026-12-25T22:57:11Z
- **Compatibility**: a trial build passed 16 encryption, network, text and schema tests. The definitions add
  only `DeleteData` for group changes. libsignal's protocol functions are unchanged. Its network code loads
  root certificates differently (check in spec 007) and adds `check_identity_keys` and
  `change_device_password`
- **Licenses**: libsignal's license and accepted list are unchanged. `cargo deny` passed. `cargo audit`
  reports only the known `proc-macro-error2` notice
- **Decision**: keep the current pins, because the pair is too new
- **Pins after this review**: libsignal 0.108.8, Signal Desktop 8.38.0
- **Reviewed by**: Claude (AI), owner review pending
- **Next review**: 2027-01-22
