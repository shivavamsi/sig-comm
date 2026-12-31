# Validate Interactive Terminal Chat

Run from the repository root. The tests need no Signal account.

```sh
mkdir -p target/tmp
export TMPDIR="$PWD/target/tmp"
cargo test --locked --offline -p sig-comm-platform --test terminal
cargo test --locked --offline -p sig-comm-cli
cargo test --locked --offline -p sig-comm-daemon --all-features --test terminal_program
bash scripts/check.sh --offline --all
```

They must cover:

- half a line typed, a message arriving, one more key, then Enter: the line is shown whole and sent whole
- the same with accents and emoji, with several messages and with nothing typed
- no typed text reaching `chat` before Enter
- an accepted and a refused line
- a failing `stty`: the chat goes on
- no acknowledgement when the output or its flush fails
- input or output piped: no cursor control characters

Then try it in each terminal app used for the release:

```sh
sig-comm chat alex
```

Type half a sentence, receive a text from the phone and press the next key. Check that the whole line is back, then
send it. Record the terminal app and the result in `docs/validation.md`.
