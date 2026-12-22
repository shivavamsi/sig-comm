# Develop

Write and fix Rust code.

Read as needed:
- `secure-coding.md` whenever the code handles anything from outside the process.
- `async-concurrency.md` for async, threads, locks or channels.
- `unsafe-ffi.md` before writing or changing `unsafe` or anything that crosses into C.

## The loop

1. Read the code around the change and its callers. Match its error type, logging, naming and test style.
2. Write the test that fails. For a bug, reproduce it first.
3. Make the smallest change that solves the problem. Fix the root cause: if the bug is in a shared function, fix it there and check every caller.
4. Run the gates (`shared/gates.sh`).
5. Re-read your diff as a reviewer: a new way to panic, a new unbounded input, a swallowed error, a secret in a log, a lock held across `.await`.
6. Report what changed, how you checked it, and what you could not check.

## Compiler errors

Understand what the borrow checker is protecting before working around it.

| Error | Meaning | Usual fix |
|---|---|---|
| E0382 use after move | ownership went elsewhere | borrow instead; clone only if two owners are really needed |
| E0499, E0502 conflicting borrows | a `&mut` overlaps another borrow | end the first borrow sooner; borrow separate fields; `entry` API; `mem::take` |
| E0505 moved while borrowed | a reference outlives the move | reorder, or pass ownership through |
| E0506 assigned while borrowed | writing under a reader | compute first, assign after |
| E0597, E0716 does not live long enough | reference to a local or temporary | bind it to a variable in the outer scope, or return an owned value |
| E0521 borrowed data escapes | `spawn` needs `'static` | move owned data or an `Arc` in; or `thread::scope` |
| future is not `Send` | a `!Send` value lives across `.await` | drop it before the `.await` (narrow its scope) |

Reflexes to resist: cloning until it compiles, `Rc<RefCell<_>>` as a default, adding `'static`, or reaching for `unsafe`. Each hides a design question about who owns the data.

## Idioms that prevent bugs

- Borrow in parameters (`&str`, `&[T]`, `&Path`); return owned values.
- `?` and `let ... else` for early exits.
- Match your own enums exhaustively. A `_` arm means a new variant compiles silently, which is how an authorization case gets missed.
- `#[must_use]` on results that matter.
- `std::sync::LazyLock` and `OnceLock` cover most former uses of `lazy_static` and `once_cell`.
- Iterators over manual indexing.

## Edition 2024 changes that bite

- `extern` blocks are written `unsafe extern`; `no_mangle`, `export_name` and `link_section` are written `#[unsafe(...)]`.
- `std::env::set_var` and `remove_var` are `unsafe`: they are not thread-safe.
- Unsafe operations inside an `unsafe fn` need their own `unsafe` block (warned).
- `gen` is a reserved word.
- `impl Trait` in return position captures all in-scope lifetimes; narrow with `use<...>`.
- Temporaries in `if let` scrutinees and block tail expressions drop earlier, which changes when lock guards are released.
