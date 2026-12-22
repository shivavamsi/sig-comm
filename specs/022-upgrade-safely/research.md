# Research: Safe Upgrades

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Checksum

- **Decision**: The administrator gives the SHA-256 value printed by the release build. Files are copied to
  a root-owned folder first, and that copy is checked
- **Rationale**: The files cannot be exchanged between check and use. sha2 is an established library
- **Alternatives considered**: Apple signing needs a paid account. Trusting the folder checks nothing

## R2. Point of no return

- **Decision**: The command saves `traffic allowed` before it tells the daemon to start traffic
- **Rationale**: If this record is missing, no traffic can have occurred. The rule needs no look into the
  database
- **Alternatives considered**: Asking the daemon fails if it has crashed

## R3. Recovery after a restart

- **Decision**: During the upgrade only, install a temporary start setting that runs `sig-comm upgrade
  --recover` as root
- **Rationale**: The daemon has no right to replace programs. The setting is removed at the end
- **Alternatives considered**: A permanent root service breaks least privilege

## R4. Way back

- **Decision**: Copy the database after the old version has stopped
- **Rationale**: The copy is complete and consistent. It is safe because no traffic occurs until the end
- **Alternatives considered**: Reverse changes for each layout are more code and less certain

## R5. Compatibility

- **Decision**: Each program states the oldest layout it can read. The check compares it before the old
  version stops
- **Rationale**: An upgrade without a safe way back can be refused early
- **Alternatives considered**: Finding out after stopping

## R6. Staying held after a restart

- **Decision**: Use a root-owned marker file that the daemon checks at every start
- **Rationale**: macOS restarts the daemon by itself, possibly before the recovery step runs. The upgrade record
  is readable only by root, and the database may be restored, so neither can tell the daemon to wait
- **Alternatives considered**: A command sent to the running daemon is lost when it restarts
