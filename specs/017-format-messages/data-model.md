# Data Model: Message Formatting and Splitting

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## Styled text

- **Fields**: Text, list of styles with start and length
- **Rules**: Ranges stay inside the text
- **States and lifetime**: Exists only while a request is checked

## Part

- **Fields**: Number, text, styles
- **Rules**: At most 2,048 bytes and never empty
- **States and lifetime**: Saved with the send
