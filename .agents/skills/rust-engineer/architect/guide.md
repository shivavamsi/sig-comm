# Architect

Decide the things that are expensive to change: trust boundaries, crate boundaries, concurrency, failure behaviour and dependencies. Leave types and signatures to `design/`.

## 1. Pin down the forces

Ask, or infer and state your assumption:

- What does it do, who calls it, and over what channel?
- What data does it hold, and how sensitive is it?
- Expected load, latency budget, availability target.
- Where does it run: server, CLI on user machines, embedded, WASM, inside another process?
- **What must never happen?** For example "a forged webhook is accepted" or "one tenant reads another's rows". This list drives the security design and later becomes tests.

## 2. Draw trust boundaries

Read `threat-model.md` and do this before choosing crates. Boundaries decide where parsing, authentication and limits live, and that shapes the module layout.

## 3. Shape the crates

Default to a functional core with thin adapters:

```text
Cargo.toml              # workspace
crates/
  foo_core/             # domain types and rules: no I/O, no runtime, forbid(unsafe_code)
  foo_store/            # adapters: database, HTTP clients, queues
  foo_server/           # wiring, configuration, main
  foo_sys/, foo_ffi/    # only if you cross into C
```

The core holds the invariants, so it is the part you want testable without I/O, fuzzable and easy to review. Keep crates side by side under `crates/`, never nested (M-CRATES-FLAT-FOLDER). Split a crate when a piece is usable on its own or compile times hurt (M-SMALLER-CRATES). A small tool is one crate; don't build a workspace for a single binary on speculation.

## 4. Concurrency model

- Stay synchronous unless many requests wait on I/O at once. Async adds cancellation, `Send` bounds and blocking hazards.
- Async runtime: tokio. `async-std` is discontinued.
- CPU-bound work goes to a dedicated pool (rayon) or `spawn_blocking` behind a semaphore. Tokio's blocking pool allows hundreds of threads, so it is not a limit by itself.
- Prefer one task owning each piece of state, fed by a channel. Use shared locks for short critical sections that never cross an `.await`.
- Every queue is bounded. Say what happens when it is full: wait, shed or reject.
- Shutdown: who signals it, what drains, and by what deadline.

## 5. Failure model

- **Panic strategy.** A panic means a bug. `panic = "unwind"` lets a server finish other requests after one handler panics; `panic = "abort"` stops at once and relies on a supervisor to restart. Catching a panic and carrying on indefinitely risks running with broken state (M-PANIC-CONTINUATION).
- Timeouts on every outbound call and every inbound read.
- Retries only for idempotent operations, with backoff, jitter and a cap. Give non-idempotent operations an idempotency key.
- Decide whether each dependency failing means fail closed or degrade. Authentication and authorization fail closed.

## 6. Choose dependencies

Reasonable defaults. Check each one's current state (`cargo info <name>`, advisories) before adopting it.

| Need | Default | Watch for |
|---|---|---|
| HTTP server | axum with tower-http layers | set body limit and timeouts yourself |
| HTTP client | reqwest with rustls | set timeouts and redirect policy |
| Async runtime | tokio | enable only the features you use |
| Serialization | serde, serde_json | `serde_yaml` is deprecated |
| Errors | thiserror in libraries, anyhow in binaries | |
| Logs and traces | tracing | redaction is your job |
| CLI | clap | |
| SQL | sqlx | bind parameters, never format SQL |
| TLS | rustls | |
| Cryptography | aws-lc-rs, ring, or RustCrypto crates | never invent primitives |
| Secrets in memory | secrecy, zeroize | |
| Password hashing | argon2 | |
| Temporary files | tempfile | |

Prefer the standard library when it does the job. A crate that brings C code or a large dependency tree needs a stated reason. See `engineer/supply-chain.md` for vetting.

## 7. Notes by kind of system

- **Network service**: limits and timeouts are architecture, not configuration afterthoughts. Separate the public listener from admin and metrics endpoints.
- **CLI**: arguments, environment, config files and file contents are all input. Don't write secrets to shell history or world-readable files.
- **Library**: you don't know your caller's runtime or trust level. No global state that affects correctness (M-AVOID-STATICS), no printing, mockable I/O.
- **Embedded / `no_std`**: fixed capacities, no hidden allocation, decide what a panic does on the device.
- **WASM**: the host is the trust boundary; validate what crosses it in both directions.
- **FFI**: keep logic in a safe core crate and let the FFI crate only translate (M-FFI-TRANSLATES). See `develop/unsafe-ffi.md`.

## 8. Write it down

Use `templates/architecture.md` for the overview and `templates/adr.md` for each decision that would be costly to reverse, including the options you rejected. User-facing docs describe the end state; the reasoning journey belongs in the decision records.
