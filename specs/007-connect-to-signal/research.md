# Research: Signal Connection

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Server verification

- **Decision**: Use libsignal's production environment without any override
- **Rationale**: It contains Signal's own certificate and verifies every connection
- **Alternatives considered**: Our own certificate handling would repeat security code

## R2. Receive limit

- **Decision**: Enforce 64 envelopes or 4 MB across all receive queues. Pause the producer or disconnect
  before overflow. If the pinned adapter cannot enforce this, block activation and report the gap.
- **Rationale**: libsignal's internal queue is unlimited, so waiting alone does not bound memory
- **Alternatives considered**: Relying on Signal to send slowly

## R3. Sleep detection

- **Decision**: Check connection health every 5 awake seconds, even after short sleeps. Compare calendar
  and awake time for expiry. Revalidate time after a gap over 10 seconds
- **Rationale**: Rust's `Instant` stops during sleep on macOS while calendar time continues. No system
  interface with unsafe code is needed
- **Alternatives considered**: Power notifications need a macOS framework and unsafe code

## R4. Network return

- **Decision**: Check for a usable network interface on the same 5-second timer
- **Rationale**: It resets the wait quickly and works on both systems
- **Alternatives considered**: macOS's network monitor needs a framework binding

## R5. Uncertain clock

- **Decision**: Treat time as uncertain if it is earlier than the last saved time or differs from Signal's
  time by more than 60 seconds
- **Rationale**: Signal sends its time on each connection. 60 seconds is small compared with the five-minute
  delay rule
- **Alternatives considered**: Trusting the computer clock alone

## R6. Expired version

- **Decision**: If Signal reports that the app version has expired, block with the step to upgrade
- **Rationale**: Retrying cannot succeed
- **Alternatives considered**: Normal retry would hide the cause
