# Research: Architecture and Threat Model

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Crates

- **Decision**: Use `core`, `contract`, `store`, `signal`, `platform`, `daemon` and `cli`. Each is created
  by the first spec that needs it
- **Rationale**: The compiler and `cargo deny` can then enforce boundaries. The root-run CLI never links
  libsignal or SQLite
- **Alternatives considered**: One crate with modules is simpler, but nothing would stop rules from calling
  Signal or the CLI from including the keys' code

## R2. Concurrency

- **Decision**: The main thread runs a single-threaded tokio runtime for connections and timers. One state
  thread owns the database and all protocol steps. A third thread is the watchdog
- **Rationale**: libsignal's storage interfaces are asynchronous but not `Send`, and SQLite is synchronous.
  One owner makes operations on a session run one at a time (SP-1) and needs no locks
- **Alternatives considered**: A multi-threaded runtime uses more memory and needs locks around sessions

## R3. Storage

- **Decision**: SQLite through `rusqlite` with the bundled library, write-ahead logging, `synchronous=FULL`
  and `fullfsync=ON`
- **Rationale**: Transactions join session changes with queue changes. On the owner's Mac, 600 fully synced
  2 KiB saves took 4.0 ms (median) and 9.1 ms (99th percentile)
- **Alternatives considered**: Plain files cannot update several records at once. `redb` avoids C code but
  has less crash history and no size limit setting

## R4. Internal faults

- **Decision**: Build with `panic = "unwind"`. A panic while processing one envelope rolls back, records
  that envelope as discarded and continues. A panic hook aborts the process on any other panic so that
  macOS restarts it
- **Rationale**: libsignal contains assertions. If a hostile message caused a panic and an exit, Signal
  could deliver it again and cause an endless restart loop. Without the hook, a panic in a Tokio 1.55.0
  task or a second thread left the process running (tested with Rust 1.100.1)
- **Alternatives considered**: `panic = "abort"` everywhere is simpler but allows that loop. Catching every
  panic could continue with broken state

## R5. Administrator path

- **Decision**: Use a separate control socket. The operating system must report the caller's effective user
  ID as 0
- **Rationale**: Apps never hold a connection that can reach administrator functions
- **Alternatives considered**: One socket with roles puts both behind one parser. Files or signals cannot
  return confirmations

## R6. Status path

- **Decision**: Use a third, read-only socket that answers once and closes
- **Rationale**: An app may have only one connection (IPC-2). A configured user must be able to run `status`
  while `listen` is connected
- **Alternatives considered**: Reusing the app socket would refuse `status` whenever an app is connected

## R7. Message formats

- **Decision**: Vendor `SignalService.proto`, `DeviceMessages.proto` and later `Groups.proto` from one
  Signal Desktop release, and generate code with `prost`
- **Rationale**: libsignal does not contain the message schema. `prost` is already one of its dependencies
- **Alternatives considered**: Handwritten decoding is risky. A second protobuf library adds code

## R8. Logging

- **Decision**: Use the `log` interface with our own small rotating writer. The core defines a fixed set of
  log events. Drop all records from libsignal
- **Rationale**: libsignal logs message timestamps at info level, and free text could leak private data. The
  `log` crate is already included through libsignal
- **Alternatives considered**: `tracing` adds dependencies and accepts free text

## R9. Group sending

- **Decision**: Send a group message to each member separately with the normal one-to-one encryption
- **Rationale**: Recipients are exactly the approved list, and partial acceptance is known for each member.
  It needs no sealed sender or group send tokens
- **Alternatives considered**: One multi-recipient send is more efficient, but needs more protocol code and
  hides which members accepted

## R10. Finding: long texts

- **Decision**: Treat a text over 2,048 bytes from an official app as unsupported content
- **Rationale**: Signal apps put at most 2,048 bytes in the message and attach the rest as a file. IN-6
  excludes attachments, so the full text cannot be read. The 65,536-byte limit still applies to message
  bodies
- **Alternatives considered**: Delivering only the first part would mislead the app. Downloading the file
  needs a changed requirement

## R11. Finding: phone lookup

- **Decision**: Plan for approval through `pending`
- **Rationale**: libsignal can ask Signal's directory for a number. Signal Desktop's own code expects
  account IDs only for contacts whose ID and access key it already holds
- **Alternatives considered**: See [009 research](../009-setup-trust/research.md)

## R12. Finding: linking and groups

- **Decision**: Send the device-link request and the group requests ourselves over official libsignal
  connections
- **Rationale**: libsignal v0.110.0 has no ready function for either. Both use official definitions, so they
  stay within Principle II
- **Alternatives considered**: Third-party libraries offer both but are prohibited
