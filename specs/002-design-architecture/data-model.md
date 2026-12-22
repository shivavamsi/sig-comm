# Data Model: Architecture and Threat Model

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

This is the catalog of everything the daemon stores. The named spec owns the details. All of it is private
to the service account.

## Operating records (005, 007, 019)

- **Fields**: Schema version, data budget, waits requested by Signal, run history, counters
- **Rules**: No text and no identities
- **States and lifetime**: Kept until replaced. History and counters have fixed limits

## Account (008)

- **Fields**: Link number, account IDs, device ID, credentials, identity keys
- **Rules**: One active link
- **States and lifetime**: Survives restarts. Retired only after confirmation

## Protocol records (008, 010)

- **Fields**: Sessions, prekeys, signed keys, sender keys, known identities
- **Rules**: Changed only together with the related queue change
- **States and lifetime**: Belong to one link. Limited for each peer

## Trust (009, 024, 025)

- **Fields**: Contacts, groups, members, suspensions, approved audiences, pending entries
- **Rules**: Keyed by authenticated ID. Pending holds at most 100 entries
- **States and lifetime**: Survives restarts. Only suspensions survive link changes and apply solely to the matching account

## Incoming events (011, 015)

- **Fields**: Event ID, app, chat, sender, text, times
- **Rules**: At most 500 with text
- **States and lifetime**: Text is deleted on acknowledgement or discard

## Duplicate records (011)

- **Fields**: Link, server message ID, arrival time
- **Rules**: No content. At most 50,000
- **States and lifetime**: Follow the bounded duplicate window in 011

## Sends (012, 016, 025)

- **Fields**: Send ID, client ID, chat, parts, attempts, result
- **Rules**: At most 500 unfinished parts, 1,000 results and 50,000 client IDs
- **States and lifetime**: Text is deleted with the final result. IDs remain for 24 hours

## Assignments (014)

- **Fields**: App name, user ID, chat ID
- **Rules**: One app for each chat
- **States and lifetime**: Replaced as a whole on reload
