# 0002 Serialize state changes on one thread

Adopted for the target design on 2026-12-22.

## Context

Two chats can update the same device's encryption session. If both read the old state before
either saves its update, one change can overwrite the other.

A SQLite call can also hold up its thread while the disk responds. Some Signal storage
operations can pause and resume, but Rust cannot guarantee that they can move safely to
another thread. In Rust terms, the objects that represent this unfinished work (futures)
need not implement `Send`.

## Decision

Use Tokio, a Rust library for asynchronous work, to handle connections and timers on one
thread. A dedicated state thread owns transactions and protocol work. A watchdog observes
both. Reserve a return slot before network work so saturation cannot lose its answer.

## Alternatives

Spreading session updates across worker threads costs memory and requires locks to prevent
conflicting updates. Doing disk work on the thread that handles connections can make every
app wait for one slow write.

## Consequences

One slow commit delays other state changes. Bound the command queue and monitor progress. A
transaction continues even if the caller disconnects. Measure throughput before revisiting
this choice.
