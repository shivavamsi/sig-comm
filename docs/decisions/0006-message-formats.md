# 0006 Generate official message types at the Signal boundary

Adopted for the target design on 2026-12-22.

## Context

Signal uses Protocol Buffers, a binary format whose field definitions live in `.proto`
files. The encryption library alone does not define all message fields. Local apps need a
stable interface when Signal changes those fields.

## Decision

Take fixed copies of `SignalService.proto` and `DeviceMessages.proto` from one compatible Signal
Desktop release, and for M4 of `Groups.proto` from Signal's storage service, which answers about
groups. Use `prost`, the same Protocol
Buffers library that libsignal uses, to generate Rust data structures from those files. Keep
them inside `signal`. Map validated text to the [local
contract](../../specs/013-define-message-contract/contracts/app-protocol.md).

## Alternatives

Hand decoding can miss fields that change the meaning of a message. A second protobuf
runtime duplicates machinery. Exposing upstream types couples every app to Signal releases.

## Consequences

Review the message definitions and library versions together. Ignore unsupported content in
full. Apply only requested styles. When splitting text, keep each visible character
(grapheme) intact, including emoji made of several symbols. Count style positions in UTF-16
units as [Signal expects](../../specs/017-format-messages/research.md).
