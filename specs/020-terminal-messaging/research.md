# Research: Terminal Messaging

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Which account

- **Decision**: The terminal runs under the account set for it, usually the person's own login. Changed on
  2026-12-23
- **Rationale**: The operating system names the caller either way, and no extra Mac account is needed
- **Alternatives considered**: An account for the terminal alone, run with `sudo -u`. Still possible, and
  keeps it apart from other apps

## R2. Lost answer to `send`

- **Decision**: Create the client ID once and retry once only if the original scope is still current and
  less than 24 hours have passed since the first attempt, sleep included. Where the time cannot be told,
  report the outcome as unknown
- **Rationale**: The daemon recognizes it for that long, so no second message is sent. The clock is the one
  that goes on through sleep and cannot be set: `CLOCK_MONOTONIC_RAW` on macOS, `CLOCK_BOOTTIME` on Linux
- **Alternatives considered**: Reporting an error leaves the operator unsure

## R3. Harmful characters

- **Decision**: Show control and direction-changing characters as visible codes. Keep line breaks
- **Rationale**: They could otherwise move the cursor or hide text
- **Alternatives considered**: Removing them silently hides what was received

## R4. Input and output

- **Decision**: One thread for input and one for the connection
- **Rationale**: No additional library is needed
- **Alternatives considered**: An asynchronous runtime adds no benefit for two activities
