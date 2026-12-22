# Research: Terminal Messaging

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Own account

- **Decision**: The operator runs `sudo -u <terminal account> sig-comm chat <alias>`
- **Rationale**: The operating system then identifies the terminal like any app
- **Alternatives considered**: Letting administrators act as the terminal breaks IPC-2

## R2. Lost answer to `send`

- **Decision**: Create the client ID once and retry once only if the original scope is still current
- **Rationale**: The daemon recognizes it, so no second message is sent
- **Alternatives considered**: Reporting an error leaves the operator unsure

## R3. Harmful characters

- **Decision**: Show control and direction-changing characters as visible codes. Keep line breaks
- **Rationale**: They could otherwise move the cursor or hide text
- **Alternatives considered**: Removing them silently hides what was received

## R4. Input and output

- **Decision**: One thread for input and one for the connection
- **Rationale**: No additional library is needed
- **Alternatives considered**: An asynchronous runtime adds no benefit for two activities
