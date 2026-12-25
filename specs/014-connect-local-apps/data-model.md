# Data Model: App Connections and Chat Assignment

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## App

- **In memory**: At most 16 unique app names and their UIDs, rebuilt from validated settings
- **Owner**: Keep the opaque `scope_id` and stable OS account identifier on the existing saved binding.
  Recheck the account before access. Deny access if it cannot be verified.
- **Lifetime**: Keep the scope across restarts and route edits. Replace it under FR-010.
  Keep no separate app history.

## Assignment

- **Fields**: Assignment ID, app, chat ID, when it began by Signal's time
- **Rules**: One per trusted chat and app pair. A message Signal took before it began is discarded as
  withdrawn, so that one still waiting at Signal does not pass to the chat's new app (TR-6). Assignments
  saved before the time was kept have none and discard nothing for it.
- **States and lifetime**: Unchanged assignments keep their ID and time on reload

## App connection

- **Fields**: App, optional chat, last progress
- **Rules**: One for each app
- **States and lifetime**: Waiting for `hello`, replaying, live, closed

## Share

- **Fields**: App, events used, bytes used, guaranteed amount
- **Rules**: Calculated from the number of apps
- **States and lifetime**: Updated with each saved event
