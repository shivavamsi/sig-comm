# Unsafe and FFI

`unsafe` moves responsibility for memory safety from the compiler to you and every future editor.

## Is it needed?

Valid reasons: FFI and platform calls, a genuinely new abstraction, or a measured performance gain (M-UNSAFE). Look for a safe route first: std APIs, `bytemuck` or `zerocopy` for reinterpreting bytes, `chunks_exact`, an existing audited crate. Never use it to get around lifetimes, `Send`/`Sync`, or to shorten a cast.

## Rules

- Smallest possible block, one unsafe operation where practical.
- Each block has `// SAFETY:` saying why the requirements hold **here**. Each `unsafe fn` has a `# Safety` doc section saying what the caller must guarantee.
- A safe function must be sound for every input and every safe trait implementation, including a misbehaving `Clone`, `Deref` or iterator, and a closure that panics halfway (M-UNSOUND). No exceptions.
- Mark something `unsafe` only when misuse can cause undefined behaviour, not because it is merely dangerous (M-UNSAFE-IMPLIES-UB).
- Keep the invariant inside one module with private fields, so the audit has a boundary.
- `unsafe impl Send` or `Sync` needs a written argument.
- Uninitialized memory: `MaybeUninit`, never `mem::zeroed` for types where zero is invalid.
- Test with Miri, including hostile cases: `cargo +nightly miri test`. A clean run covers only the paths your tests take.

## Calling C

Generate bindings with `bindgen` where you can, keep them in a `-sys` crate, and wrap them in a safe API that is the only thing others use.

```rust
use std::ffi::{CStr, c_char};

unsafe extern "C" {
    /// # Safety
    /// `text` must point to a NUL-terminated string.
    pub unsafe fn strlen(text: *const c_char) -> usize;
}

#[must_use]
pub fn c_length(text: &CStr) -> usize {
    // SAFETY: `CStr` guarantees a valid, NUL-terminated pointer for this borrow.
    unsafe { strlen(text.as_ptr()) }
}
```

## Being called from C

```rust
const MAX_INPUT: usize = 1 << 20;
pub const FOO_OK: i32 = 0;
pub const FOO_INVALID_ARGUMENT: i32 = 1;
pub const FOO_PANICKED: i32 = 2;

/// Writes the wrapping byte sum of `data` to `out`.
///
/// # Safety
/// If non-null, `data` must point to `len` initialized bytes in one allocation,
/// which are not mutated during the read. If non-null, `out` must be aligned and
/// valid for one `u32` write. Both pointers must remain valid for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn foo_checksum(data: *const u8, len: usize, out: *mut u32) -> i32 {
    if data.is_null() || out.is_null() || len > MAX_INPUT {
        return FOO_INVALID_ARGUMENT;
    }
    // A panic must not reach C: unwinding out of `extern "C"` aborts the process.
    let result = std::panic::catch_unwind(|| {
        // SAFETY: the caller guarantees the slice requirements; len is bounded.
        let bytes = unsafe { std::slice::from_raw_parts(data, len) };
        bytes
            .iter()
            .fold(0_u32, |sum, &b| sum.wrapping_add(u32::from(b)))
    });
    match result {
        Ok(sum) => {
            // SAFETY: the caller guarantees out is aligned and writable.
            unsafe { out.write(sum) };
            FOO_OK
        }
        Err(_) => FOO_PANICKED,
    }
}
```

## Boundary checklist

- Only C-compatible types (`#[repr(C)]`, `c_int` and friends, raw pointers).
- Check every pointer for null and every length against a limit. A null check does not prove a pointer is valid: the contract must say who guarantees that.
- Don't accept a Rust `enum` from C: take an integer and convert with `TryFrom` (ANSSI FFI-NOENUM). The same care applies to `bool` and `char`.
- One side allocates **and** frees. Export a `_free` function for anything you hand out.
- Strings: `CStr`/`CString`; don't assume UTF-8.
- No panics out; return status codes.
- Keep business logic in a safe core crate; the FFI crate only translates (M-FFI-TRANSLATES). Name crates `-sys` for imports, `-ffi` for exports.
- Multiple Rust dynamic libraries don't share statics, type IDs or `repr(Rust)` layouts (M-ISOLATE-DLL-STATE).
