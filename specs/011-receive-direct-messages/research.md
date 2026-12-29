# Research: Receive Direct Messages

**Spec**: [spec.md](spec.md) | **Date**: 2026-12-21

## R1. Recognizing repeats

- **Decision**: Use the link number and Signal's own message ID
- **Rationale**: Signal assigns it to each delivery. Two messages with the same sender and time still
  differ. An envelope without it is malformed
- **Alternatives considered**: Sender and time can be the same for different messages

## R2. Duplicate window

- **Decision**: Keep 50,000 records for up to 45 days
- **Rationale**: 45 days matches the longest inactivity period in the baseline. The records take
  8.7 MB, measured 2026-12-23. Only trusted senders create them, so strangers cannot push them out.
  A message discarded unread, from a stranger or a suspended contact, leaves its own marker in a set
  of 1,000, so that approving or verifying the sender does not bring it back
- **Alternatives considered**: Unlimited records break NF-8. A shorter window saves little

## R3. No space

- **Decision**: Keep up to 64 envelopes or 4 MB unacknowledged in memory and try again when space returns.
  At capacity use the shared 007 limit, pause or disconnect and report a shared interruption
- **Rationale**: Other work continues for as long as possible, without depending on redelivery
- **Alternatives considered**: Discarding breaks IPC-6. Disconnecting at once stops everyone

## R4. Long texts

- **Decision**: Discard a text that has the rest attached as a file and count it as `long_text`
- **Rationale**: IN-6 excludes attachments. Signal's apps attach everything above 2,048 bytes
- **Alternatives considered**: Delivering the beginning would look like a complete message

## R5. Receipts

- **Decision**: Send no delivery or read receipts
- **Rationale**: No requirement asks for them, and an app has not acted when a message arrives. The sender's
  app therefore does not show the message as delivered when the sender hid who they are. Signal's server
  itself marks any other message delivered once it is acknowledged
- **Alternatives considered**: Automatic receipts could be mistaken for processing

## R6. Disappearing messages

- **Decision**: Discard the text and store the chat's timer and its version
- **Rationale**: 012 needs the timer to refuse sends
- **Alternatives considered**: Ignoring it could keep text that should disappear

## R7. Message forms

Read from the pinned message definitions on 2026-12-23, not observed with an official app.

- Signal's ID for a delivery is `serverGuidBinary` (16 bytes) or `serverGuid` (text). A delivery with
  neither is counted as unreadable
- The text is `DataMessage.body`. The rest of a long text is an attachment of type `text/x-signal-plain`,
  and a message with one is discarded as `long_text`
- A chat's timer is `expireTimer` with `expireTimerVersion`
- sig-comm takes envelopes up to 256 KiB. The size of a real one was not observed
