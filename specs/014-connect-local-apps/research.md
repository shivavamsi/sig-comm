# Research: App Connections and Chat Assignment

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Folder access

- **Decision**: Give each configured user search permission through a macOS access list, set by the service
  on its own folder with `/bin/chmod` and fixed arguments
- **Rationale**: It needs no shared group and no administrator rights. Names come only from existing
  accounts
- **Alternatives considered**: A shared group must be managed by the installer. Direct system calls need
  unsafe code

## R2. Administrator accounts as apps

- **Decision**: Refuse accounts in the `admin` group as well as root
- **Rationale**: Such an account could use `sudo` and reach administrator functions
- **Alternatives considered**: Refusing only root

## R3. Queue shares

- **Decision**: Divide half of the 500 places and bytes equally as guaranteed shares. The other half is open
  to all
- **Rationale**: A flood for one app cannot use another app's guaranteed places
- **Alternatives considered**: Equal shares only would waste space with one active app

## R4. Old sockets

- **Decision**: Remove an existing socket only after the owner lock from 005 is held
- **Rationale**: Another running daemon can then never lose its socket
- **Alternatives considered**: Removing it at start without a check

## R5. Reused accounts

- **Decision**: Bind work to the app scope and messages to their chat assignment as well
- **Rationale**: A new app with the same user ID receives nothing from the old one
- **Alternatives considered**: Comparing user IDs only
