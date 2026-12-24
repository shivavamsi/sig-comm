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

- **Decision**: Accept them. Refuse root and service accounts. Changed on 2026-12-23
- **Rationale**: The agreed design runs apps under the person's own login, which often administers the Mac
- **Trade-off**: Such an app reaches administrator functions if it can use `sudo`: with passwordless
  `sudo`, or in a terminal where a password was typed in the last 5 minutes (the macOS default)
- **Alternatives considered**: Refusing `admin` members, which needs another Mac account for every app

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
