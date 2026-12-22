# Review checklist

In priority order. IDs: `M-` Microsoft Pragmatic Rust Guidelines; upper-case prefixes such as `LANG-`, `FFI-`, `MEM-`, `LIBS-` ANSSI secure Rust guide.

## 1. Soundness
- [ ] Every `unsafe` block has a SAFETY argument that is true for all callers of the safe wrapper (M-UNSOUND, LANG-UNSAFE-ENCP)
- [ ] Safe code outside the block cannot break the invariant it relies on (field visibility, later mutation)
- [ ] Hostile `Deref`, `Clone`, `Drop`, iterator or panicking closure cannot break it (M-UNSAFE)
- [ ] No manual `Send`/`Sync` without an argument (LANG-SYNC-TRAITS)
- [ ] `transmute`, `from_raw*`, `set_len`, `get_unchecked`, `assume_init` individually justified
- [ ] FFI: null and length checks, matching layouts, no incoming enums, clear ownership, no unwinding (FFI-*)
- [ ] Miri covers the unsafe paths

## 2. Access control
- [ ] Every entry point authenticates, or is deliberately public
- [ ] Every object access checks that this caller may touch this object
- [ ] Denial is the default; errors and timing don't reveal which part failed
- [ ] Signed or token-bearing messages cannot be replayed

## 3. Untrusted input
- [ ] No reachable panic: indexing, slicing, `unwrap`, division, `assert!` (LANG-LIMIT-PANIC, LANG-ARRINDEXING)
- [ ] Arithmetic checked; no truncating `as`; release has `overflow-checks` (LANG-ARITH)
- [ ] Parsed once into validated types; deserialization cannot bypass the constructor
- [ ] Paths cannot escape their root; archives extracted safely
- [ ] No shell strings; option injection considered; SQL bound
- [ ] Outbound URLs from users restricted (SSRF)

## 4. Resource exhaustion
- [ ] Sizes bounded before allocation; reads capped
- [ ] Bounded queues, connections, spawned tasks
- [ ] Timeouts on inbound reads and outbound calls
- [ ] Recursion depth and loop counts bounded
- [ ] Expensive unauthenticated operations rate limited

## 5. Secrets and crypto
- [ ] None in source, logs, errors, `Debug`, `#[instrument]` fields or command lines (M-PUBLIC-DEBUG)
- [ ] Constant-time comparison of secrets and MACs
- [ ] OS randomness for tokens; password hashing with a slow hash
- [ ] Certificate verification on; no home-made cryptography

## 6. Concurrency and async
- [ ] No lock held across `.await`; consistent lock order
- [ ] Cancellation at any `.await` leaves state consistent
- [ ] No blocking calls on runtime threads
- [ ] Check-then-act sequences are atomic (in memory, database and filesystem)
- [ ] Task failures observed; shutdown drains or safely retries

## 7. Errors and logging
- [ ] Errors not discarded (`let _ =`, `.ok()`, `map_err(|_|`)
- [ ] Outside responses carry no internal detail
- [ ] Security events are logged with who and what, without payloads
- [ ] `catch_unwind` does not resume with possibly broken state (M-PANIC-CONTINUATION)
- [ ] `Drop` cannot panic; security cleanup doesn't depend on it (LANG-DROP-SEC)

## 8. Dependencies and build
- [ ] New crates justified; names exact; features minimal (LIBS-VETTING-DIRECT)
- [ ] `Cargo.lock` changes read; advisories clear (LIBS-AUDIT)
- [ ] `build.rs`, proc macros, `.cargo/config` changes read line by line
- [ ] CI: pinned actions, least privilege, no secrets to fork code

## 9. Tests
- [ ] Each new rejection path and limit has a test that would fail without it
- [ ] Tests assert outcomes, not implementation (M-TAUTOLOGICAL-TESTS)
- [ ] Parsers have a fuzz or property test

## 10. Design and upkeep
- [ ] Invariants live in types where they could (M-STRONG-TYPES-GUARD)
- [ ] Public API minimal; no leaked third-party or wrapper types
- [ ] Docs list `# Errors`, `# Panics`, `# Safety` (M-CANONICAL-DOCS)
- [ ] Lint suppressions have reasons (M-LINT-OVERRIDE-EXPECT)
- [ ] No needless complexity: less code is less to get wrong
