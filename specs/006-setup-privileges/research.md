# Research: Administrator Control and Safe Startup

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Caller identity

- **Decision**: Use `getpeereid` through nix on macOS and the peer credentials option on Linux
- **Rationale**: Both return the effective identity recorded by the operating system, through a safe
  function
- **Alternatives considered**: A password or token file adds a secret to protect

## R2. Settings format

- **Decision**: TOML with unknown fields refused
- **Rationale**: It is readable, supports comments and is familiar to Rust users
- **Alternatives considered**: JSON has no comments. YAML has surprising conversions

## R3. Where trust is stored

- **Decision**: Contacts and groups are stored in the database. Apps, assignments and limits are in the
  settings file
- **Rationale**: Trust depends on identities confirmed interactively, while assignments are plain
  administrator choices
- **Alternatives considered**: One file for both would let an edited file replace a confirmation

## R4. Blocked state

- **Decision**: Open the control socket before the data and the account
- **Rationale**: Faults can then be inspected without a restart loop
- **Alternatives considered**: Exiting on a fault hides the reason and causes repeated restarts

## R5. Wrong ownership of settings

- **Decision**: Refuse the file unless root owns it and only root can write to it and its folders
- **Rationale**: Otherwise an ordinary account could change assignments
- **Alternatives considered**: Repairing the permissions silently could hide an attack
