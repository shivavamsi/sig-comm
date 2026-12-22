# Implementation Plan: Signal Connection

**Branch**: `feature/007-connect-to-signal` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/007-connect-to-signal/spec.md`

## Summary

Connect to Signal through libsignal with its built-in server verification. Reconnect with random growing
waits, react to wake and network changes, detect an unreliable clock and stop within five seconds. A
simulated service implements the same trait.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: libsignal-net, libsignal-net-chat, tokio, and nix for network interface
information

**Storage**: The delay requested by Signal and the last trusted time

**Testing**: `cargo test` with a controlled clock and the simulated service. libsignal's own
`FakeChatRemote` tests the real adapter

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: Connected within 30 seconds of launch or restoration. No busy waiting while offline

**Constraints**: One account connection, 64 received envelopes or 4 MB, and 30 seconds for each network wait

**Scale/Scope**: One connection

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Connection success grants nothing. Every received item is still untrusted |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: Only libsignal's production environment with its pinned certificate is used. No setting can change it |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: libsignal's own listener queue has no limit, so the adapter stops reading and disconnects when ours is full |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: Losing the connection changes no stored message. Submissions in progress are treated as uncertain by 012 |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Logs contain the event type and duration, without addresses. Records from libsignal are dropped |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: 200 restorations, sleep, clock jumps and refused certificates run in simulated time |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One 5-second timer covers sleep, network and progress checks. Its cost is measured in 012 |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: The core decides the wait and readiness. The adapter only connects |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: Real accounts are verified in 008, as the spec states |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PASS: Network and sleep detection are in `platform` |

**Requirements covered**: RS-2, SL-1, NF-4

**Threat model changes**: A false server, a flood that fills memory and a manipulated clock. Mitigations are
pinned verification, limited reading and the clock check. Each has a test.

## Project Structure

### Documentation (this feature)

```text
specs/007-connect-to-signal/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/
├── reconnect.rs               # Waits, resets and delays from Signal
├── clock.rs                   # Certain or uncertain time
└── signal_service.rs          # The trait that hides Signal
crates/signal/src/
├── connection.rs              # libsignal adapter
└── simulation.rs              # Test-only service with faults
crates/platform/src/
├── awake_time.rs              # Detects sleep
└── network.rs                 # Any usable interface
crates/daemon/src/
├── connection_task.rs
└── shutdown.rs
```

**Structure Decision**: Adds the only code that opens a network connection. The simulation is behind the
Cargo feature `simulation`, which only test dependencies enable, so `daemon` tests can use it and a release
cannot.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Waiting rules**: Test growth from 1 to 60 seconds, randomness, reset and a delay from Signal that
   survives restart
2. **Clock rules**: Test backward and forward jumps and disagreement with Signal's time
3. **Simulation**: Build the simulated service with delay, drop, reorder, lost answer and failure
4. **Connection**: Test the pinned adapter with a false certificate, unexpected close and a stalled consumer.
   Prove the combined count and byte limits under sustained input before enabling the connection
5. **Wake and network**: Test 200 simulated restorations, each connected within 30 seconds
6. **Stopping**: Test stop requests in every state, each finished within five seconds

## Complexity Tracking

No exceptions needed.
