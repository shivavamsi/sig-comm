# Implementation Plan: Message Formatting and Splitting

**Branch**: `feature/017-format-messages` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/017-format-messages/spec.md`

## Summary

Turn optional Markdown into Signal styles and split long texts into at most five parts without breaking
visible characters.

## Technical Context

**Language/Version**: Rust 1.100.1, edition 2024

**Primary Dependencies**: unicode-segmentation. Test only: proptest

**Storage**: Parts and style ranges, saved with the send

**Testing**: Shared examples, 100,000 generated texts and a visual check in an official app

**Target Platform**: macOS 27 or newer on Apple Silicon. Builds and network-free tests also run on Linux

**Project Type**: Background service with a command-line client

**Performance Goals**: The largest text is processed in under 5 ms

**Constraints**: 2,048 bytes for each part and five parts, so 10,240 bytes at most

**Scale/Scope**: Five inline styles

## Constitution Check

Source: `.specify/memory/constitution.md`, version 1.3.0. PENDING means the design passes but coding must
wait for the stated evidence.

| Gate | Question | Before research | After design |
|------|----------|-----------------|--------------|
| I. Security first | Is every new path denied by default, authorized by authenticated ID and rechecked before delivery, submission and retry? | PASS | PASS: Text is only data. No links, files or commands are followed |
| II. Official Signal only | Does it use only pinned libsignal and official schemas, with no third-party Signal code or custom cryptography? | PASS | PASS: Styles use Signal's own message definition |
| III. Safe, bounded Rust | Is unsafe code forbidden, input parsed at the edge, and every limit listed with its behavior when reached? | PASS | PASS: Text size is checked first. Work grows in proportion to its length |
| IV. Commit first, never guess | Are commit points before acknowledgements identified, with crash, cancellation and `unknown` outcomes defined? | PASS | PASS: All parts are saved together before acceptance |
| V. Least privilege, private | Do the right OS users own each part, and do logs, errors and stored data exclude prohibited content? | PASS | PASS: Text is deleted with the send |
| VI. Test first | Is there a failing-first test for each behavior, refusal, limit and crash point, runnable without a live account? | PASS | PASS: Shared examples and generated texts are written first |
| VII. Lightweight, minimal | Is this the smallest design that works, with each new dependency justified and budget impact estimated? | PASS | PASS: One small library for visible characters. The Markdown rules need no library |
| VIII. Reads like prose | Do domain rules stay free of I/O, with dependencies pointing inward and names that explain themselves? | PASS | PASS: Formatting is a pure function from text to parts |
| IX. Clear scope | Is every requirement unambiguous, every key assumption confirmed, and the spec small enough to review in one sitting? | PASS | PASS: The five styles and the treatment of unmatched marks are fixed |
| X. Owner controls git | Does the plan leave every git step to the project owner? | PASS | PASS: No git step |
| Constraints | Are platform, toolchain, upgrade and licensing constraints met, and the prior milestone's evidence complete? | PASS | PENDING: depends on 016 |

**Requirements covered**: OUT-6

**Threat model changes**: A text that uses excessive processing time. Mitigations are the size check and one
pass over the text. Test: time grows in proportion for hostile patterns.

## Project Structure

### Documentation (this feature)

```text
specs/017-format-messages/
├── plan.md                            # This file
├── research.md                        # Decisions, reasons and rejected options
├── data-model.md                      # Entities, rules and states
├── quickstart.md                      # Steps that prove it works
└── tasks.md                           # Created later by /speckit-tasks
```

### Source Code (repository root)

```text
crates/core/src/formatting/
├── markdown.rs                # Marks to style ranges
├── parts.rs                   # Splits text and styles
└── mod.rs
crates/core/examples-formatting/ # Input and expected parts
crates/signal/src/styles.rs    # Core styles to Signal's definition
```

**Structure Decision**: Adds pure functions to the core. Acceptance in 016 calls them before reserving
space.

## Implementation Outline

Each step starts with its failing tests and ends with all checks passing.

1. **Plain text**: Test that joined parts equal the input for 100,000 generated texts
2. **Splitting**: Test long emoji, combined characters, line breaks and exact limits
3. **Styles**: Test each style, combinations, unmatched marks and marks inside backticks
4. **Styles across parts**: Test that a style continues in the next part
5. **Refusals**: Test empty, unsplittable and oversized texts
6. **Official app**: Send each shared example and record the appearance

## Complexity Tracking

No exceptions needed.
