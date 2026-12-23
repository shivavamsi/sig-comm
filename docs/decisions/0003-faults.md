# 0003 Contain an envelope panic at its transaction boundary

Adopted for the target design on 2026-12-22.

## Context

A Rust **panic** interrupts normal execution when code encounters an unexpected failure,
such as a library assertion that fails. If one incoming Signal packet (an envelope) crashes
the daemon before acknowledgement, Signal can deliver it again after restart. The same
packet could keep crashing the service.

A panic does not end the process by itself. Tokio catches a panic in a task, and a panic in
a second thread ends only that thread. A socket listener or the watchdog could stop while
the service still looks healthy.

## Decision

Build with `panic = "unwind"`. This lets Rust run cleanup code as it exits interrupted
functions. Catch a panic only while processing one envelope.

At startup, install a panic hook, a function Rust calls before a panic unwinds. It aborts
the process unless the panicking thread is inside the envelope boundary, and the macOS
service manager (`launchd`) restarts the daemon. The hook prints nothing.

For a panic inside the boundary, undo the transaction and discard its temporary state. Save
a record of the discard without the message body. Acknowledge the envelope to Signal only if
that save succeeds.

## Alternatives

Aborting every time permits a redelivery loop. Catching every panic risks continuing with
corrupt state. Watching every task and thread for failure depends on never missing one.

## Consequences

A discarded envelope loses its content. Count it without recording panic text. An abort
saves no reason, so the next start reports the previous exit as `unknown` (RS-7). macOS may
write a crash report ([T10](../threat-model.md)). Faults that cannot unwind still require
process recovery.

[006 T003](../../specs/006-setup-privileges/tasks.md) tests that a stray panic ends the
process. [011 T005](../../specs/011-receive-direct-messages/tasks.md) tests the boundary
and that the next envelope succeeds.
