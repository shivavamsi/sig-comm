# Research: Accept Sends from Apps

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Order of checks

- **Decision**: Look for the client ID first, then resolve the short name
- **Rationale**: A repeated request still returns its ID after the chat was renamed or removed
- **Alternatives considered**: Resolving the name first could start a second send to another person

## R2. Quotes

- **Decision**: Allow a quote only while the message is waiting for acknowledgement
- **Rationale**: Its text is deleted afterwards and must not be recovered. The app guide tells apps to send
  a quote before acknowledging
- **Alternatives considered**: Keeping text longer breaks NF-7

## R3. Attempt times

- **Decision**: Save the time of each attempt with the attempt itself
- **Rationale**: The limit then also holds after a restart
- **Alternatives considered**: A counter in memory would reset

## R4. Turns

- **Decision**: Go around the apps, then around each app's chats, oldest send first
- **Rationale**: No app or chat can block another
- **Alternatives considered**: First come, first served lets one large queue delay everyone

## R5. Client ID period

- **Decision**: Keep it until 24 hours after the final result
- **Rationale**: This includes the 24 hours from the first attempt that the contract gives to apps
- **Alternatives considered**: Counting only from acceptance could end before the send does

## R6. Count limits for results and client IDs

- **Decision**: Keep at most 1,000 unfinished sends and unread results, and 50,000 client IDs
- **Rationale**: 30 attempts a minute allow 43,200 sends in the 24 hours a client ID is kept, so normal use
  never reaches the limit. An app that never reads its results is stopped before it fills the storage
- **Alternatives considered**: Deleting old unread results would lose outcomes without telling the app
