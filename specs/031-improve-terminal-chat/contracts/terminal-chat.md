# Contract: Interactive Chat

`sig-comm chat <alias>` keeps its command, permissions, limits, exit statuses and Ctrl-C behavior. The row
clearing and redisplay below apply only when input and output are both terminals. Otherwise `chat` prints plain lines.

## Input

`chat` receives a line only after Enter. It does not change the terminal's line editing or echo, and it never
receives an unfinished line.

## Output

For each message or result, `chat`:

1. clears the row that the cursor is on
2. writes the escaped text and flushes it
3. runs `/bin/stty pendin`, so that macOS shows the unfinished line at the next key
4. acknowledges the event

If step 3 fails or takes too long, `chat` goes on without a message.

After a line is accepted, `chat` writes it in the form of a received line and then its send ID:

```text
[alex] 2027-01-01 10:00:20 me: yes
queued s-91c3
```

The time is when sig-comm accepted the line. `queued` does not mean that Signal has it. A refused line prints
`Not sent: <reason>` as today.

`send`, `inbox`, `listen` and the example app do not change.
