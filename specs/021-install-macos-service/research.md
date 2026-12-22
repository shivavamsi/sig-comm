# Research: macOS Service

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Installer

- **Decision**: `sudo sig-comm install`, run from the folder with both programs
- **Rationale**: The path checks and repeatable steps can be tested in Rust
- **Alternatives considered**: A shell script is hard to test safely. A macOS package adds signing and its
  own receipts

## R2. Service definition

- **Decision**: Run as `_sigcomm`, start at load, always keep alive, 10 seconds between starts and 10
  seconds to stop
- **Rationale**: macOS starts it without a login once the data volume is available, and restarts it after
  every exit
- **Alternatives considered**: A login item needs a user session

## R3. Service account

- **Decision**: Use a free ID from 450 to 499, hidden, without a valid password, with `/usr/bin/false` as
  shell and `/var/empty` as home
- **Rationale**: macOS reserves this range for role accounts. `/var/empty` always exists and is empty
- **Alternatives considered**: An ordinary account appears in the user list

## R4. Watchdog

- **Decision**: One thread reads progress counters every 5 seconds and ends the process after 60 awake
  seconds without a change
- **Rationale**: A blocked thread cannot stop it. Awake time does not advance during sleep
- **Alternatives considered**: macOS offers no general progress check for services

## R5. Processor priority

- **Decision**: Leave the process type at its default
- **Rationale**: Lower priority could break the 50 ms limit. 023 measures it
- **Alternatives considered**: Marking it as background or interactive without a measurement

## R6. Program locations

- **Decision**: `/usr/local/bin/sig-comm` and `bin/sig-commd` in the application folder
- **Rationale**: Administrators find the command on their path. On Apple Silicon, Homebrew does not own
  `/usr/local/bin`. Unsafe ownership is refused
- **Alternatives considered**: Changing the ownership of an existing folder
