# Deeper verification

| Risk | Tool | Template |
|---|---|---|
| Parsers, decoders, anything taking bytes | cargo-fuzz | `templates/fuzz_target.rs` |
| Invariants over many inputs, round trips | proptest | `templates/property_tests.rs` |
| Undefined behaviour in `unsafe` | Miri | |
| Ordering bugs in hand-written synchronization | loom | `templates/loom_test.rs` |
| Memory errors in FFI or native code | sanitizers | |
| A property that must hold for all inputs in a small core | Kani (model checking) | |

Several of these need tools or a nightly toolchain that may be missing. Ask before installing. `RUSTUP_AUTO_INSTALL=0` turns a missing toolchain into an error instead of a silent download; if it is not there, say the check was not run.

## Property tests

State what is true for every input: decode(encode(x)) == x; parsing never panics; output never exceeds the limit; a validated value stays valid. proptest shrinks failures to a minimal case and saves it under `proptest-regressions/`; commit those files.

## Fuzzing

```bash
cargo install cargo-fuzz
cargo fuzz init
cargo fuzz add parse   # registers fuzz/fuzz_targets/parse.rs
# Replace that file with templates/fuzz_target.rs and adapt it.
cargo +nightly fuzz run parse -- -max_total_time=300 -max_len=65536 -rss_limit_mb=2048
```

The target must not panic, hang or balloon memory on any input. Seed the corpus with real samples. When the input has structure, derive `arbitrary::Arbitrary` so the fuzzer gets past the first check. Turn each crash into an ordinary regression test. Run briefly in CI and longer on a schedule. Fuzz builds enable overflow checks, so wrapping arithmetic shows up here.

## Miri

```bash
rustup toolchain install nightly -c miri
cargo +nightly miri test
MIRIFLAGS="-Zmiri-many-seeds" cargo +nightly miri test   # explores thread schedules
```

Miri interprets your tests and reports undefined behaviour on the paths they execute. It can't run most foreign code and is slow, so give `unsafe` modules small focused tests.

## loom

loom runs a test under every relevant thread interleaving. Code under test must use loom's types, switched by `cfg`:

```bash
RUSTFLAGS="--cfg loom" cargo test --release --test loom_test
```

Keep models tiny (two or three threads). Declare the cfg so the compiler doesn't warn:

```toml
[lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ['cfg(loom)'] }

[target.'cfg(loom)'.dev-dependencies]
loom = "0.7"
```

## Sanitizers

Nightly, with an explicit target:

```bash
RUSTFLAGS="-Zsanitizer=address" cargo +nightly test --target aarch64-apple-darwin
```

Use `thread` in place of `address` for data races, or `memory` (Linux only) for uninitialized reads; both also need `-Zbuild-std`.

## Report honestly

Say which tools ran, for how long, over what. "Fuzzed for five minutes without a crash" is a fact; "this parser is safe" is not.
