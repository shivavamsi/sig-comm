# Research: Message Formatting and Splitting

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Part size

- **Decision**: 2,048 bytes
- **Rationale**: Signal Desktop places at most this amount in a message and attaches the rest as a file. M1
  confirms it
- **Alternatives considered**: Larger parts would need attachments, which are excluded

## R2. Where to split

- **Decision**: After the last line break or space in the final quarter of the part, otherwise between
  visible characters
- **Rationale**: It avoids broken words and keeps all characters, including the space
- **Alternatives considered**: Splitting only at the limit breaks words

## R3. Style positions

- **Decision**: Count in UTF-16 units
- **Rationale**: Signal's definition requires it
- **Alternatives considered**: Counting bytes would shift styles after emoji

## R4. Markdown

- **Decision**: Write the five rules directly, with no nesting inside backticks
- **Rationale**: Full Markdown treats many other characters as marks and removes them
- **Alternatives considered**: A Markdown library with most features turned off
