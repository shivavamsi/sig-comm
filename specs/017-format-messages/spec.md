# Feature Specification: Message Formatting and Splitting

**Feature Branch**: `feature/017-format-messages` (created by the project owner)

**Created**: 2026-12-21

**Status**: Draft

**Input**: Let apps style text with simple Markdown and send longer texts as a few ordered parts.

**Scope check**: Part 17 of 25 in the [implementation order](../README.md). Milestone: M2 Apps and terminal.
Depends on: [016-accept-app-sends](../016-accept-app-sends/spec.md).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Send styled text (Priority: P2)

An app sends text with simple markup and the recipient sees Signal's own styles.

**Why this priority**: Styled output is easier to read.

**Independent Test**: Send every style and compare it on an official Signal app.

**Acceptance Scenarios**:

1. **Given** a request that chooses Markdown, **When** the text contains bold, italic, strikethrough, code
   or spoiler marks, **Then** the recipient sees the matching styles
2. **Given** a request that does not choose Markdown, **When** the text contains the same marks, **Then**
   the text appears exactly as written
3. **Given** unmatched or unsupported marks, **When** the app sends them, **Then** they appear as ordinary
   text

---

### User Story 2 - Send longer text (Priority: P1)

The daemon submits a longer text in order as up to five readable parts.

**Why this priority**: App output often exceeds one message.

**Independent Test**: Send texts needing one, five and six parts.

**Acceptance Scenarios**:

1. **Given** a text that needs five parts, **When** the app sends it, **Then** the daemon submits five parts
   in sequence with characters and styles intact
2. **Given** a text that needs six parts, **When** the app sends it, **Then** the whole request is refused
   and nothing is sent

### Edge Cases

- A split falls inside an emoji, a combined character or a styled section.
- Styles overlap or are nested.
- The text is empty or contains only markup.
- One unbreakable character sequence exceeds a part's limit.

### Markdown examples

| Input | Output | Styles |
| --- | --- | --- |
| `**a _b_**` | `a b` | Bold throughout, italic on b |
| `**a _b** c_` | `**a _b** c_` | None |
| `\**x\**` | `**x**` | None |
| `****` | `****` | None |
| `` `_x_` `` | `_x_` | Code only |

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Plain text MUST be the default. Joining the submitted parts MUST reproduce the input
  exactly. Report Signal acceptance separately from recipient delivery under 012.
- **FR-002**: Markdown MUST be applied only when requested.
- **FR-003**: `**bold**`, `_italic_`, `~~strike~~`, inline backticks and `||spoiler||` MUST become the
  matching Signal styles.
- **FR-004**: Unsupported or unmatched markup MUST remain ordinary text. Allow properly nested styles.
  Keep crossing or empty pairs literal. Backticks disable styling inside code. Outside code a
  backslash before a delimiter or another backslash quotes it and is removed. Preserve other backslashes.
- **FR-005**: Text MUST be split into at most five ordered parts within verified Signal limits.
- **FR-006**: Splits MUST NOT break a visible character, and styles MUST continue correctly in the next
  part.
- **FR-007**: Empty, unsplittable or oversized requests MUST be refused before any part is queued.
- **FR-008**: Space for every part MUST be reserved before acceptance.

### Security and Failure Behavior *(mandatory)*

- **Requirements covered**: OUT-6
- **Trust boundaries**: Text from apps is untrusted input and is never executed or interpreted beyond the
  listed styles.
- **Denied cases**: Empty, unsplittable and oversized texts are refused completely.
- **Limits**: Five parts for each send. Processing time and memory grow in proportion to the text size.
- **Failure and restart**: Parts are saved with the send. An uncertain part stops the remaining parts under
  012.
- **Data handling**: Text and styles are stored only as part of the send and deleted with it.
- **Tests**: Automated tests are explicitly requested for every requirement and denied case above
  (Constitution VI).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of shared formatting examples appear correctly in an official Signal app.
- **SC-002**: No visible character is broken in 100,000 generated texts.
- **SC-003**: Every text needing more than five parts is refused without sending any part.

## Assumptions

- The part size is based on limits verified during M1 (section 10).
