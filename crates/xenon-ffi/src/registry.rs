//! App L C.3's FFI slot registry (API-REQ-24), in the shape that appendix's
//! own normative resolution code fixes: a fixed table of slots, each holding
//! `(generation, state, engine)`; an [`XnHandle`] is the opaque integer
//! `(slot:u32 << 32) | generation:u32`, never a pointer, so handle validation
//! never dereferences caller memory and a stale handle fails the generation
//! compare deterministically with `E_INVALID_HANDLE`.
//!
//! This module contains **no `unsafe`**: it is the safe half of the ABI
//! boundary, and `crate::abi` — the one module that does carry `unsafe` — is
//! deliberately thin on top of it, so the pointer-decoding code and the
//! lifecycle state machine can be read (and broken) independently. SPEC-02's
//! no-global-mutable-state rule (ARCH-REQ-3) names this registry as its
//! *single sanctioned exception*, scoped to handle validation; that is why
//! the `static` below exists here and nowhere else in the workspace.
//!
//! # Scope of this slice (honest narrowing, not a spec reinterpretation)
//! App L C.3 also specifies, and this module does **not** implement:
//! * **Growth.** The spec's table is "initial 64 slots, doubling growth,
//!   slots never freed". This one is a *fixed* [`SLOT_COUNT`]-slot table:
//!   exhausting it returns `E_RESOURCE` rather than doubling. The
//!   `max_open_handles` limits-profile row (default 1024) therefore has no
//!   subject yet either — the effective ceiling today is [`SLOT_COUNT`].
//! * **Cancellation.** The spec's `Slot` carries a `cancel_epoch: AtomicU64`
//!   that `xn_cancel` increments and every poll point compares. Neither
//!   `xn_cancel` nor any poll point exists yet (`xenon_core::engine::Engine`
//!   has no cancellation plumbing at all), so the field is *absent* rather
//!   than present-and-ignored: a dead epoch counter would read as implemented
//!   cancellation to the next person opening this file.
//! * **`CANCEL_REQUESTED`.** Four of the five spec states exist here
//!   ([`ST_IDLE`], [`ST_BUSY`], [`ST_POISONED`], [`ST_CLOSED`]); the fifth is
//!   part of the cancellation machinery above.
//! * **`close`'s bounded wait.** The spec's `xn_close` "cancels, waits <= the
//!   poll bound for `BUSY` to clear". Without cancellation there is nothing to
//!   cancel and nothing that would make a `BUSY` slot clear on a bound, so
//!   [`close_handle`] returns `E_BUSY` for a busy slot instead of blocking —
//!   which is also exactly what App L C.3's own signature comment already
//!   names as `xn_close`'s `E_BUSY` case ("if called from inside the op
//!   thread"). Waiting without a cancel would be an unbounded block, which is
//!   strictly worse than a defined error.
//! * **`xn_take_last_error`.** Not in this slice's symbol set, so the rich
//!   [`XnError`] record (API-REQ-27) built on every failure path below is
//!   *dropped* after its `i32` code is returned. That is a real loss of
//!   detail at the C boundary today and the single most valuable next symbol
//!   to add; the functions here return `Result<_, XnError>` (not `Result<_,
//!   i32>`) precisely so that adding the thread-local drain later is a change
//!   in `crate::abi`, not a rewrite of this module.

use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use xenon_core::engine::{Blob, Engine};
use xenon_core::error::{XnCode, XnError};

use crate::guard::call_guarded;

/// App L C.3's opaque handle: `(slot:u32 << 32) | generation:u32`, the C
/// header's `typedef uint64_t XnHandle`. Never a pointer — see the module
/// doc comment for why that distinction is the whole point.
pub type XnHandle = u64;

/// App L C.3's "initial 64 slots". Fixed, not initial, in this slice — see
/// the module doc comment's scope note on growth.
pub const SLOT_COUNT: usize = 64;

/// Slot is free and reusable. Also the state of a never-yet-used slot, which
/// is why it is the zero value: `Slot::new` needs no special first state.
const ST_CLOSED: u8 = 0;
/// Slot holds a live engine and no operation is running.
const ST_IDLE: u8 = 1;
/// An operation (or `open`'s own slot reservation, or `close`'s teardown)
/// owns the slot exclusively.
const ST_BUSY: u8 = 2;
/// API-REQ-24: "After `E_INTERNAL` the handle is poisoned: every subsequent
/// call returns `E_INTERNAL` until `close`."
const ST_POISONED: u8 = 3;

/// One registry slot. `generation` is what makes a stale handle *detectable*
/// rather than merely unlucky: it is bumped on every close, so every handle
/// value ever issued for this slot is retired at once.
#[derive(Debug)]
struct Slot {
    generation: AtomicU32,
    state: AtomicU8,
    engine: Mutex<Option<Engine>>,
}

impl Slot {
    /// Generation starts at 1, never 0. Two reasons, both load-bearing:
    /// `xn_take_last_error`'s `h_or_0` parameter reserves the handle value 0
    /// for "no handle", and slot 0 with generation 0 would pack to exactly
    /// `0u64` — so a caller passing an uninitialized `XnHandle` would
    /// otherwise address a real slot. [`close_handle`] preserves the
    /// invariant across `u32` wraparound.
    fn new() -> Self {
        Slot {
            generation: AtomicU32::new(1),
            state: AtomicU8::new(ST_CLOSED),
            engine: Mutex::new(None),
        }
    }
}

/// The single sanctioned piece of global mutable state (ARCH-REQ-3 note,
/// scope: FFI handle validation). `OnceLock` rather than a lazily-grown
/// structure because the table is fixed-size in this slice.
static REGISTRY: OnceLock<Vec<Slot>> = OnceLock::new();

fn registry() -> &'static [Slot] {
    REGISTRY.get_or_init(|| (0..SLOT_COUNT).map(|_| Slot::new()).collect())
}

/// `(slot, generation)` -> the packed handle. Inverse of [`split`].
fn pack(slot: usize, generation: u32) -> XnHandle {
    ((slot as u64) << 32) | u64::from(generation)
}

/// The packed handle -> `(slot, generation)`. Inverse of [`pack`]. Total: an
/// arbitrary caller-supplied `u64` always decodes, and an out-of-range slot
/// index is simply not found by [`resolve`] — no arithmetic here can trap.
fn split(h: XnHandle) -> (usize, u32) {
    ((h >> 32) as usize, h as u32)
}

/// The generation compare, verbatim from App L C.3's normative `resolve`:
/// bounds-check the slot index, then compare generations. State is
/// deliberately *not* checked here — the state machine's transitions live in
/// [`begin_op`]/[`close_handle`], and keeping resolution generation-only is
/// what makes "the generation check precedes any state transition (stale
/// handles cannot even observe state)" true, which SPEC-07's own dispatch
/// pseudocode calls out as a property made visible by the shape.
fn resolve(h: XnHandle, stage: &str) -> Result<&'static Slot, XnError> {
    let (index, generation) = split(h);
    let slot = registry().get(index).ok_or_else(|| invalid_handle(stage))?;
    if slot.generation.load(Ordering::SeqCst) != generation {
        return Err(invalid_handle(stage));
    }
    Ok(slot)
}

fn invalid_handle(stage: &str) -> XnError {
    XnError::new(
        XnCode::InvalidHandle,
        stage,
        "E_INVALID_HANDLE: no live engine for this handle (never opened, \
         already closed, or retired by a slot-generation bump)",
    )
}

/// App L C.3's normative `begin_op`: the `IDLE` -> `BUSY` compare-exchange
/// that makes reentrancy a defined `E_BUSY` rather than a race. The three
/// failure states each get their own catalog code, per API-REQ-24: `POISONED`
/// keeps returning `E_INTERNAL` until close, `BUSY` is `E_BUSY`, and `CLOSED`
/// is `E_INVALID_HANDLE` (reachable when a caller guesses a live generation
/// for a slot that is closed but not yet reopened).
fn begin_op(slot: &Slot, stage: &str) -> Result<(), XnError> {
    match slot
        .state
        .compare_exchange(ST_IDLE, ST_BUSY, Ordering::SeqCst, Ordering::SeqCst)
    {
        Ok(_) => Ok(()),
        Err(ST_POISONED) => Err(XnError::new(
            XnCode::Internal,
            stage,
            "E_INTERNAL: handle poisoned by an earlier E_INTERNAL; only close is permitted",
        )),
        Err(ST_BUSY) => Err(XnError::new(
            XnCode::Busy,
            stage,
            "E_BUSY: another operation is already running on this handle",
        )),
        Err(_) => Err(invalid_handle(stage)),
    }
}

/// Lock the slot's engine, recovering from a poisoned `Mutex` rather than
/// propagating it. The `Mutex` here is a data-race guard, not the API's
/// poison mechanism: API-REQ-24's poisoning is the slot's own [`ST_POISONED`]
/// state, which [`with_engine`] sets on exactly the condition the spec names
/// (an `E_INTERNAL` outcome). A panic inside an operation poisons *both*, and
/// treating the `Mutex`'s flag as a second, independent failure would make
/// `close` — which App L C.6.8 requires to work on a poisoned handle —
/// unable to reach the engine it must drop.
fn lock_engine(slot: &Slot) -> MutexGuard<'_, Option<Engine>> {
    match slot.engine.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// `xn_open`'s engine half: validate + build an [`Engine`] (through
/// [`call_guarded`], so ARCH-REQ-12 containment covers the open path too),
/// park it in a free slot, and return that slot's packed handle.
///
/// Slot reservation is the `CLOSED` -> `BUSY` compare-exchange: winning it is
/// what makes the slot ours, so two threads scanning the table concurrently
/// can never hand out two handles for one slot. The engine is only built
/// *after* a slot is reserved, and the slot is released back to `CLOSED` if
/// the build fails — an `open` that returns an error leaks no slot.
///
/// # Errors
/// Anything [`Engine::open`] itself returns (`E_INVALID_ARG` for the
/// API-REQ-28 blob grammar, `E_NOT_OPC`, `E_ENCRYPTED`,
/// `E_MALFORMED_REQUIRED`, ...), plus `E_RESOURCE` when every slot in the
/// fixed table is in use.
pub fn open_handle(blobs: &[Blob<'_>], opts_json: &str) -> Result<XnHandle, XnError> {
    for (index, slot) in registry().iter().enumerate() {
        if slot
            .state
            .compare_exchange(ST_CLOSED, ST_BUSY, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            continue;
        }
        // The slot is ours: nobody else can reserve it (they need CLOSED) and
        // nobody can operate on it (they need IDLE) until we publish it.
        let generation = slot.generation.load(Ordering::SeqCst);
        match call_guarded("open", || Engine::open(blobs, opts_json)) {
            Ok(engine) => {
                *lock_engine(slot) = Some(engine);
                slot.state.store(ST_IDLE, Ordering::SeqCst);
                return Ok(pack(index, generation));
            }
            Err(e) => {
                slot.state.store(ST_CLOSED, Ordering::SeqCst);
                return Err(e);
            }
        }
    }
    Err(XnError::new(
        XnCode::Resource,
        "open",
        format!("E_RESOURCE: all {SLOT_COUNT} handle slots are in use"),
    ))
}

/// The entry-point template App L C.3 fixes ("resolve -> begin_op ->
/// catch_unwind -> end"), for every symbol that operates on a live engine.
///
/// The `E_INTERNAL` -> `POISONED` transition is API-REQ-24's rule applied
/// exactly as written ("After `E_INTERNAL` the handle is poisoned"), which is
/// also SPEC-07's dispatch pseudocode's `Err(panic) => slot.state.store(
/// POISONED)` arm: [`call_guarded`] reports a contained panic *as* an
/// `E_INTERNAL` [`XnError`], so keying on the code covers both a panic and an
/// engine that returns `E_INTERNAL` on its own. Every other catalog code
/// leaves the handle valid and the slot `IDLE` — API-REQ-25's "all codes
/// except `E_INTERNAL` leave the handle valid", which is the property that
/// makes an `E_QUERY` on a bad query recoverable rather than fatal.
///
/// # Errors
/// `E_INVALID_HANDLE`/`E_BUSY`/`E_INTERNAL` from resolution and the state
/// transition, or whatever `f` itself returns.
pub fn with_engine<T>(
    h: XnHandle,
    stage: &str,
    f: impl FnOnce(&mut Engine) -> Result<T, XnError>,
) -> Result<T, XnError> {
    let slot = resolve(h, stage)?;
    begin_op(slot, stage)?;
    let outcome = call_guarded(stage, || {
        let mut guard = lock_engine(slot);
        match guard.as_mut() {
            Some(engine) => f(engine),
            // Unreachable through the public symbols (a slot is only ever
            // IDLE with an engine parked in it), but this is the ABI
            // boundary: an impossible state becomes a defined error record,
            // never an unwrap.
            None => Err(XnError::new(
                XnCode::Internal,
                stage,
                "E_INTERNAL: slot is IDLE with no engine parked in it",
            )),
        }
    });
    match outcome {
        Ok(value) => {
            slot.state.store(ST_IDLE, Ordering::SeqCst);
            Ok(value)
        }
        Err(e) if e.code() == XnCode::Internal.as_i32() => {
            slot.state.store(ST_POISONED, Ordering::SeqCst);
            Err(e)
        }
        Err(e) => {
            slot.state.store(ST_IDLE, Ordering::SeqCst);
            Err(e)
        }
    }
}

/// `xn_close`'s engine half (App L C.6.8): retire every outstanding handle
/// value, drop the engine, and mark the slot reusable.
///
/// Step order is the correctness-critical part and is *not* the order the
/// prose lists it in. The generation is bumped while the slot is still
/// `BUSY`, i.e. *before* the slot becomes reservable again: if `CLOSED` were
/// published first, [`open_handle`] could reserve the slot and read the old
/// generation between the two stores, and the handle it then handed out
/// would be retired by this function's own bump a moment later. Bumping under
/// `BUSY` makes "use-after-close, double-close, and slot-reuse ABA are all
/// *defined* failures" true for concurrent callers, not only sequential ones.
///
/// Closing a `POISONED` slot is permitted (API-REQ-24: poisoned handles
/// accept nothing *but* close), which is what makes "teardown code may call
/// it unconditionally" safe.
///
/// # Errors
/// `E_INVALID_HANDLE` on a handle that is already closed or was retired by an
/// earlier close (the double-close case App L C.6.8 calls harmless), and
/// `E_BUSY` when an operation is running — see the module doc comment on the
/// bounded wait this slice does not implement.
pub fn close_handle(h: XnHandle) -> Result<(), XnError> {
    let slot = resolve(h, "close")?;
    let claimed = slot
        .state
        .compare_exchange(ST_IDLE, ST_BUSY, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
        || slot
            .state
            .compare_exchange(ST_POISONED, ST_BUSY, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
    if !claimed {
        return Err(if slot.state.load(Ordering::SeqCst) == ST_BUSY {
            XnError::new(
                XnCode::Busy,
                "close",
                "E_BUSY: an operation is running on this handle; this slice does \
                 not implement close's cancel-and-bounded-wait",
            )
        } else {
            invalid_handle("close")
        });
    }
    // Retire every handle value ever issued for this slot, while it is still
    // BUSY and therefore un-reservable. Generation 0 is skipped on wrap so
    // `pack(0, gen)` can never produce the reserved handle value 0.
    let next = slot.generation.load(Ordering::SeqCst).wrapping_add(1);
    slot.generation
        .store(if next == 0 { 1 } else { next }, Ordering::SeqCst);
    let engine = lock_engine(slot).take();
    drop(engine);
    slot.state.store(ST_CLOSED, Ordering::SeqCst);
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Handle packing is App L C.3's exact layout: slot in the high 32 bits,
    /// generation in the low 32. Pinned as a round-trip *and* as concrete
    /// bit positions, so a future "simplification" to, say, an index-only
    /// handle fails here rather than silently disabling the generation check.
    #[test]
    fn handle_packing_is_slot_high_generation_low() {
        assert_eq!(pack(0, 1), 1);
        assert_eq!(pack(1, 1), 0x0000_0001_0000_0001);
        assert_eq!(pack(63, 7), 0x0000_003F_0000_0007);
        for (slot, generation) in [(0usize, 1u32), (5, 900), (63, u32::MAX)] {
            assert_eq!(split(pack(slot, generation)), (slot, generation));
        }
    }

    /// The reserved handle value 0 must never resolve, which is what lets
    /// `xn_take_last_error`'s `h_or_0` and an uninitialized caller variable
    /// both mean "no handle" rather than "slot 0".
    #[test]
    fn handle_zero_never_resolves() {
        let err = resolve(0, "test").expect_err("handle 0 must never resolve");
        assert_eq!(err.code(), XnCode::InvalidHandle.as_i32());
    }

    /// An out-of-range slot index resolves to `E_INVALID_HANDLE` rather than
    /// panicking on the bounds check — the registry is fed arbitrary `u64`s
    /// straight from C.
    #[test]
    fn out_of_range_slot_index_is_invalid_handle_not_a_panic() {
        let err = resolve(pack(SLOT_COUNT, 1), "test").expect_err("slot index past the table");
        assert_eq!(err.code(), XnCode::InvalidHandle.as_i32());
        let err = resolve(u64::MAX, "test").expect_err("u64::MAX slot index");
        assert_eq!(err.code(), XnCode::InvalidHandle.as_i32());
    }
}
