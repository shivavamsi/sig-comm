# Research: Readable Terminal Chat

Checked on 2026-12-30 on macOS 27, with made-up text in a throwaway terminal and a small program that reads whole
lines. `chat` itself was not changed or run.

## R1. Ask macOS to show the line again

**Decision**: After writing a message, run `/bin/stty pendin` with the terminal as its input.

**Rationale**: macOS keeps the unfinished line until Enter. `pendin` tells it to process that line again, so it
prints it before the next key. In the trial:

| Typed before the message | At the next keys | Received after Enter |
| --- | --- | --- |
| Plain text | The whole line came back | The whole line |
| Accents and emoji | The whole line came back | The whole line |
| Nothing | Nothing extra was shown | The new text only |

The setting was off again after the next key. Until then it stays set, so a `chat` that ends at once can leave it
for one key. It changes no setting of the terminal.

**Rejected**:

- Reading each key and redrawing the line. The project owner refused it as a privacy concern.
- Only documenting Ctrl-R, which also shows the line again. It works today but has to be known and pressed. It stays
  in the guide for when the request fails.
- Holding messages back during typing. `chat` cannot tell that someone is typing.

## R2. Clear the row first

**Decision**: In a terminal, start each message on a cleared row. Without this it would follow the typed text on the
same row.

**Rationale**: `chat` does not know how long the unfinished line is, so it clears only the row that the cursor is on.
Earlier rows of a long line may stay above.

## R3. Leave the typed line in place

**Decision**: Show the accepted line with `me` below the line as it was typed.

**Rationale**: Removing the typed line means moving the cursor up. If a message arrived in between, that would erase
the message.
