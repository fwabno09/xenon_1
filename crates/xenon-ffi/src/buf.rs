//! App L C.7's `XnBuf` — the engine-owned output buffer every JSON- or
//! bytes-returning symbol hands back, and [`xn_free_buf`], the one symbol
//! that reclaims it.
//!
//! **Ownership rule (App L C.7's own header comment, and C.0's zero-copy
//! ban).** The buffer is allocated by the engine, handed to the caller, and
//! freed by the caller calling [`xn_free_buf`] *exactly once*. The caller
//! never frees it with its own allocator: this crate's allocation and the
//! caller's `free()` are not the same allocator, which is the entire reason
//! a dedicated free symbol exists instead of documenting `free(buf.ptr)`.
//! A zeroed buffer is a no-op to free, verbatim from the header ("`{0}` buf
//! is a no-op"), so caller cleanup paths can be unconditional — the same
//! ergonomic App F's C example leans on (`else if (rc == 5) {
//! xn_free_buf(png); break; }` runs on a buffer no successful call ever
//! filled).
//!
//! **Why `cap` exists and why it always equals `len` here.** The header
//! calls `cap` "opaque to callers", which is exactly right: it is the
//! number this crate needs to hand back to the Rust allocator, not
//! information the caller can act on. [`alloc`] builds every buffer from a
//! `Box<[u8]>`, whose allocation is exactly its length, so `cap == len`
//! today. [`xn_free_buf`] still reads `cap` rather than assuming the
//! equality, because a future symbol that hands out a spare-capacity `Vec`
//! must not silently leak the tail.

use crate::abi::XnBuf;

/// A zeroed [`XnBuf`]: what every out-parameter is written with *before*
/// an operation runs (App L C.3's precondition order: "... zeroing of
/// out-buffers, *then* `catch_unwind`"), and what a failing operation
/// leaves behind. A caller therefore never observes a stale pointer from a
/// previous call in an out-parameter it reused, and a cleanup path that
/// frees unconditionally frees nothing.
#[must_use]
pub const fn empty() -> XnBuf {
    XnBuf {
        ptr: core::ptr::null_mut(),
        len: 0,
        cap: 0,
    }
}

/// Move `bytes` into a fresh engine-owned [`XnBuf`].
///
/// An empty input produces [`empty`] rather than a dangling non-null
/// pointer: the header's "`{0}` buf is a no-op" contract is stated in terms
/// of the whole struct being zero, so an empty-but-non-null buffer would be
/// a shape the documented caller-side idiom does not cover.
///
/// This function is safe (it only *creates* a raw pointer, and creating one
/// is not an unsafe operation); the obligation it establishes lands on
/// whoever eventually calls [`xn_free_buf`], which is the caller.
pub fn alloc(bytes: Vec<u8>) -> XnBuf {
    if bytes.is_empty() {
        return empty();
    }
    // `into_boxed_slice` shrinks the allocation to exactly `len`, which is
    // what makes `cap == len` true and the reconstruction in `xn_free_buf`
    // exact.
    let boxed: Box<[u8]> = bytes.into_boxed_slice();
    let len = boxed.len();
    let ptr = Box::into_raw(boxed).cast::<u8>();
    XnBuf { ptr, len, cap: len }
}

/// App L C.7 `void xn_free_buf(XnBuf buf)` — release a buffer this library
/// produced.
///
/// # Safety
///
/// The caller must uphold ALL of the following. Violating any one of them
/// is undefined behavior; this function cannot detect them, which is why it
/// is `unsafe` rather than merely documented:
///
/// * `buf` is either all-zero (`ptr == NULL`, `len == 0`, `cap == 0`), in
///   which case this call is a no-op and every other clause is vacuous, or
///   it is a buffer returned by value from one of this library's own
///   out-parameters, **unmodified** — `ptr`, `len`, and `cap` must all be
///   exactly the values the library wrote.
/// * The buffer has not already been freed. Freeing twice is a double free.
///   The header's no-op rule does NOT make double-free safe: this function
///   does not and cannot write back through the caller's copy of the
///   struct (it takes `XnBuf` **by value**, per the header), so the
///   caller's variable still holds the old pointer afterwards and must not
///   be reused. Callers that free in a loop should zero their own variable.
/// * No other pointer into the buffer is used after this call.
/// * `buf.ptr` was not allocated by the caller (e.g. by `malloc`) and is
///   not a pointer into caller-owned memory: only this library's allocator
///   can release it.
///
/// A NULL `ptr` with a non-zero `len`/`cap` — a struct that could only come
/// from caller corruption — is treated as the no-op case rather than
/// dereferenced, on the same defensive principle as every null check at
/// this boundary.
#[allow(unsafe_code)] // App L C.3: this crate is the workspace's only `unsafe`; contract above.
#[no_mangle]
pub unsafe extern "C" fn xn_free_buf(buf: XnBuf) {
    if buf.ptr.is_null() {
        return;
    }
    // SAFETY: by this function's documented contract `buf.ptr`/`buf.cap`
    // are exactly what `alloc` wrote, i.e. the raw parts of a `Box<[u8]>`
    // of length `cap` allocated by this crate's global allocator, not yet
    // freed. Reconstructing the same `Box<[u8]>` and dropping it therefore
    // deallocates with the identical layout it was allocated with.
    let boxed = unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(buf.ptr, buf.cap)) };
    drop(boxed);
}
