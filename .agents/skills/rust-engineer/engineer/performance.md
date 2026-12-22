# Performance

Measure, then change one thing, then measure again. Performance work never justifies unsoundness or removing a limit.

## Method

1. State the target (p99 latency, items per second, memory ceiling).
2. Find the hot path early and benchmark it (M-HOTPATH): `criterion` or `divan`. Measure with release settings.
3. Profile (`samply`, `cargo flamegraph`, `perf`). Set `debug = 1` in the bench profile for symbols.
4. Fix the largest cost. Keep the benchmark as a regression guard.

## Usual costs, cheapest fix first

- Algorithm and data structure.
- Cloning and `format!` in loops: borrow, or `write!` into a reused buffer.
- Repeated allocation: reuse buffers; `with_capacity` for sizes **you** computed and bounded.
- Per-item work that could be batched (M-THROUGHPUT).
- Immutable owned data: `Box<str>`, `Box<[T]>`.
- Lock contention: shorten critical sections, shard, or give one task ownership.
- Large futures: keep big values out of scope across `.await`; check with `size_of_val` (M-ASYNC-STACK-SIZE).
- Long CPU stretches in async code: yield or move off the runtime (M-YIELD-POINTS).

## Options with a price

| Option | Gain | Price |
|---|---|---|
| Faster hasher (`foldhash`, `FxHash`) | cheaper hashing | loses hash-flooding resistance; trusted keys only (M-FAST-HASHER) |
| `mimalloc` as global allocator (M-MIMALLOC-APPS) | faster allocation | native code in the build; measure first |
| `target-cpu=x86-64-v3` (M-TARGET-CPU) | vectorisation | crashes on older CPUs; only for hardware you control |
| `get_unchecked` and friends | removes bounds checks | `unsafe`; needs a benchmark proving the gain, a safety argument and Miri |
| LTO, one codegen unit | smaller, faster binary | slower builds |

Before reaching for `unsafe`, try iterators, `chunks_exact`, or one `assert!` ahead of a loop; the compiler often removes the checks itself.
