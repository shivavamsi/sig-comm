# Implementation Plan: Keep Terminal Chat Readable

**Branch**: `feature/031-improve-terminal-chat` (owner-created) | **Date**: 2026-12-30 | **Spec**: [spec.md](spec.md)

## Summary

After `chat` shows something, it asks macOS to show the unfinished line again. macOS holds that line, and `chat`
never receives it. Accepted lines are also shown with the time and `me`.

**Dependencies**: 020 is implemented. Build this before 030, which shows texts from your other devices as `me`.

## Technical Context

| Item | Decision |
| --- | --- |
| Language | Rust 1.100.1, edition 2024 |
| Dependencies | No new library. Tests turn on the `term` feature of `nix`, which the project already uses |
| Storage | None |
| Testing | The real program in a test terminal, with a simulated daemon |
| Platform | macOS first. On Linux the request may fail, and `chat` goes on |

## Constitution Check

These are design checks. The `stty` request was tried by itself (research R1). No project code was built or tested.

| Gate | Result | Evidence |
| --- | --- | --- |
| I. Security first | PASS | Received text is escaped as today |
| II. Official Signal only | PASS | No Signal code changes |
| III. Safe and bounded | PASS | No new input or queue. The system program has a time limit. No unsafe code |
| IV. Commit before ack | PASS | An event is still acknowledged only after it is written and flushed |
| V. Least privilege | PASS | `chat` sees no unfinished text. `stty` runs from its full path as the same user, with one fixed argument |
| VI. Test first | PASS | Each step starts with a failing test |
| VII. Minimal | PASS | One small function in `platform` and a small change to `chat` |
| VIII. Clear boundaries | PASS | `stty` is called in `platform` |
| IX. Clear scope | PASS | The project owner chose this design on 2026-12-30 |
| X. Owner controls Git | PASS | No git commands |

**Requirements covered**: CLI-2, CLI-3, CLI-4 and FR-001 to FR-007.

**Threat model changes**: Add to T17 in `docs/threat-model.md` that `chat` gets text only after Enter, and link the
test.

## Project Structure

| Path | Change |
| --- | --- |
| `crates/platform/src/terminal.rs` (new), `crates/platform/src/lib.rs` | Ask macOS to show the unfinished line again |
| `crates/platform/src/command.rs` | Let a program use the terminal as its input, within the existing time limit |
| `crates/cli/src/commands/chat.rs` | Clear the row before text and ask for the line after it. Show accepted lines |
| `crates/cli/src/display.rs` | Share the format of a received line |
| `crates/cli/src/lib.rs` | Tell `chat` whether input and output are both terminals |

`crates/cli/src/messaging_session.rs`, which the other commands also use, does not change.

Details are in [research](research.md), the [contract](contracts/terminal-chat.md) and the
[validation guide](quickstart.md).
