//! App L C.3's handle registry: the fixed slot table behind [`XnHandle`],
//! recorded by SPEC-02 §"Requirements register" as *the* single sanctioned
//! exception to ARCH-REQ-3's no-global-mutable-state rule ("scope: handle
//! validation only; App. L C.3").
//!
//! **Why integer handles and not pointers.** App L C.3 is explicit, and the
//! reasoning is worth restating here because it is what every function in
//! this module exists to enforce: "Handles are opaque integers, not
//! pointers: ... a pointer-based registry cannot detect stale-pointer reuse,
//! because the caller never holds the generation to compare." An
//! [`XnHandle`] packs `(slot:u32 << 32) | generation:u32`, so the library
//! never dereferences caller-supplied memory to decide whether a handle is
//! alive — it compares two integers against its own table. A handle that
//! outlived its `xn_close`, a handle for a slot that has since been reused
//! by a later `xn_open`, and a handle the caller simply invented all fail
//! the same deterministic compare and produce `E_INVALID_HANDLE`.
//!
//! **The generation parity invariant.** A slot's generation counter starts
//! at 0 and is bumped once on allocation and once on release, so a
//! *live* slot always has an ODD generation and a free slot always has an
//! EVEN one. Two consequences this module depends on: the all-zero handle
//! `0` (slot 0, generation 0) can never name a live engine even before any
//! slot has ever been used, and because the bump happens on release —
//! before the slot is marked reusable — every handle value issued for a
//! slot is already retired by the time that slot can be handed to a new
//! `xn_open`. App L C.3's ABA concern therefore needs the counter to wrap,
//! not a lucky interleaving: two bumps per open/close cycle against a `u32`
//! means 2^31 cycles on ONE slot before a retired handle value could come
//! back around. That is a real bound, not an impossible one, and this slice
//! does not detect the wrap — App L C.6.8 names an "ABA regression
//! (open x 2^32 simulation via generation-forcing test hook)" for exactly
//! this, and neither the hook nor that test exists here.
//!
//! **Scope limits of this slice, stated plainly.** App L C.3's state
//! machine names five states (`IDLE`, `BUSY`, `CANCEL_REQUESTED`,
//! `POISONED`, `CLOSED`); this module implements three ([`FREE`],
//! [`IDLE`], [`BUSY`]) because the two it omits have no producer yet —
//! there is no cancel epoch (no `xn_cancel`, and no operation long enough
//! to poll one), and there is no poison transition (nothing here promotes a
//! contained panic to a permanently-dead slot; [`crate::guard::
//! call_guarded`] returns `E_INTERNAL` and the slot goes back to `IDLE`).
//! `CLOSED` is not a resting state here either: `xn_close` bumps the
//! generation and returns the slot to [`FREE`], which is observationally
//! identical from a caller's side (every handle it held reports
//! `E_INVALID_HANDLE`) and avoids a table that fills up permanently. The
//! bounded close-wait for a `BUSY` slot (App L C.1's 50 ms poll invariant)
//! is NOT implemented: `xn_close` on a busy slot returns `E_BUSY`
//! immediately. The atomics below are written for the multi-threaded
//! contract, but the ASan/TSan state-machine battery App L C.6.8 names is
//! not part of this slice — the tests that exist are single-threaded.

use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use xenon_core::engine::Engine;
use xenon_core::error::XnCode;

/// App L C.7's `typedef uint64_t XnHandle` — `(slot:u32 << 32) |
/// generation:u32`. A plain integer by design (see the module doc comment);
/// `0` is permanently invalid and is what every out-parameter is zeroed to
/// before an operation runs.
pub type XnHandle = u64;

/// Slot is unallocated and may be claimed by [`allocate`]. Generation is
/// even in this state.
const FREE: u8 = 0;
/// Slot holds a live [`Engine`] and no operation is in flight.
const IDLE: u8 = 1;
/// An operation owns the slot exclusively (App L C.3: "Every call other
/// than `xn_cancel`, `xn_take_last_error`, and `xn_close` makes the `IDLE`
/// to `BUSY` transition or returns `E_BUSY`" — `xn_close` also takes the
/// slot exclusively in this slice, see the module doc comment).
const BUSY: u8 = 2;

/// Table size. App L C.3 specifies "a fixed slot table" without fixing the
/// count; 256 is this implementation's choice, sized so that exhausting it
/// means a caller is leaking handles (never closing) rather than doing
/// legitimate work — a condition worth reporting as `E_RESOURCE` rather
/// than papering over by growing. Growth would also break the "fixed"
/// property the ABA argument leans on (a reallocated table would move
/// slots), so this is deliberately not a `Vec` that pushes.
const SLOT_COUNT: usize = 256;

struct Slot {
    /// Bumped on allocate and on release; odd = live, even = free.
    generation: AtomicU32,
    /// [`FREE`] / [`IDLE`] / [`BUSY`].
    state: AtomicU8,
    /// The engine itself. `Mutex` rather than `UnsafeCell` even though
    /// `state` already serializes access: the `Mutex` is what makes this
    /// module sound *without* relying on the atomic protocol being
    /// bug-free, which matters because this is the crate where `unsafe`
    /// lives and a registry bug here would be the worst possible place for
    /// one. It costs an uncontended lock per call.
    inner: Mutex<Option<Engine>>,
    /// This handle's own API-REQ-27 error record, waiting to be drained by
    /// `xn_take_last_error(h, ...)` — see [`crate::lasterr`] for why the
    /// storage is per-handle rather than one process-wide `static`.
    ///
    /// **A separate `Mutex` from `inner`, on purpose.** App L C.3 exempts
    /// `xn_take_last_error` from the `IDLE` to `BUSY` transition, so it
    /// must be callable while an operation owns the slot. Parking the
    /// record behind `inner`'s lock would make the drain block until a
    /// long render finished — turning the one call a caller reaches for
    /// *because* something went wrong into the call most likely to hang.
    last_error: Mutex<Option<String>>,
}

fn registry() -> &'static [Slot] {
    static REG: OnceLock<Vec<Slot>> = OnceLock::new();
    REG.get_or_init(|| {
        let mut slots = Vec::with_capacity(SLOT_COUNT);
        for _ in 0..SLOT_COUNT {
            slots.push(Slot {
                generation: AtomicU32::new(0),
                state: AtomicU8::new(FREE),
                inner: Mutex::new(None),
                last_error: Mutex::new(None),
            });
        }
        slots
    })
}

/// Recover the guard even from a poisoned mutex. A poisoned `inner` means
/// some earlier call panicked while holding the slot lock; the `Option<
/// Engine>` behind it is still a structurally valid Rust value (either
/// `None` or a fully-constructed `Engine`), and refusing to serve every
/// later call on that slot would be a *worse* failure than the App L C.3
/// `POISONED` state's own contract, which this slice does not implement.
/// Documented here rather than silently: promoting poisoning to a real
/// `POISONED` slot state is the honest future fix.
fn lock_slot(slot: &'static Slot) -> MutexGuard<'static, Option<Engine>> {
    slot.inner
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// [`lock_slot`]'s counterpart for the error channel, poison-tolerant for
/// the same reason and with more force: the whole point of this storage is
/// to be readable *after* something went wrong, so a panic that poisoned it
/// must not be the thing that makes the diagnostic unreachable.
fn lock_last_error(slot: &'static Slot) -> MutexGuard<'static, Option<String>> {
    slot.last_error
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Compose a handle from its two halves.
fn pack(slot_index: usize, generation: u32) -> XnHandle {
    ((slot_index as u64) << 32) | u64::from(generation)
}

/// App L C.3's `resolve`, with the addition its own normative sketch elides:
/// a slot whose generation happens to match but which is not currently
/// allocated is still invalid. That case is reachable with the all-zero
/// handle against a never-used slot 0 (generation 0 == handle generation 0),
/// which is exactly the `h_or_0 == 0` value App L C.6.8 gives a *different*
/// meaning to for `xn_take_last_error`, so it must not be allowed to
/// resolve to a live engine here.
fn resolve(handle: XnHandle) -> Result<&'static Slot, i32> {
    let slot_index = (handle >> 32) as usize;
    let generation = handle as u32;
    let slot = registry()
        .get(slot_index)
        .ok_or(XnCode::InvalidHandle.as_i32())?;
    if slot.generation.load(Ordering::SeqCst) != generation {
        return Err(XnCode::InvalidHandle.as_i32());
    }
    if slot.state.load(Ordering::SeqCst) == FREE {
        return Err(XnCode::InvalidHandle.as_i32());
    }
    Ok(slot)
}

/// Claim the lowest free slot for `engine` and return the handle naming it.
/// `E_RESOURCE` when all [`SLOT_COUNT`] slots are live — see that constant's
/// doc comment for why exhaustion is reported rather than absorbed.
///
/// Ordering note: the generation is bumped to its new (odd) value *before*
/// the slot is published as [`IDLE`], so no handle value is ever observable
/// while its generation is still the previous one.
pub fn allocate(engine: Engine) -> Result<XnHandle, i32> {
    for (index, slot) in registry().iter().enumerate() {
        if slot
            .state
            .compare_exchange(FREE, BUSY, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            continue;
        }
        // This thread now owns the slot exclusively: no other `allocate`
        // can win the same CAS, and `resolve` rejects a non-IDLE slot for
        // every operation below.
        let generation = slot
            .generation
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        *lock_slot(slot) = Some(engine);
        slot.state.store(IDLE, Ordering::SeqCst);
        return Ok(pack(index, generation));
    }
    Err(XnCode::Resource.as_i32())
}

/// Run `body` against the engine `handle` names, holding the slot in
/// [`BUSY`] for the duration — App L C.3's "`IDLE` to `BUSY` transition or
/// returns `E_BUSY`" rule, which is what makes a re-entrant call from
/// inside a callback a defined `E_BUSY` rather than a deadlock or a
/// double-borrow.
///
/// Errors are the raw catalog `i32`s the C ABI returns: `E_INVALID_HANDLE`
/// for a stale/closed/invented handle, `E_BUSY` for a slot already in an
/// operation, and whatever `body` itself returns.
///
/// The slot is restored to [`IDLE`] on every exit path including `body`
/// returning an error; `body` is expected to have been wrapped in
/// [`crate::guard::call_guarded`] by its caller so a panic cannot skip that
/// restore by unwinding through here.
pub fn with_engine<F>(handle: XnHandle, body: F) -> Result<(), i32>
where
    F: FnOnce(&mut Engine) -> Result<(), i32>,
{
    let slot = resolve(handle)?;
    slot.state
        .compare_exchange(IDLE, BUSY, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| XnCode::Busy.as_i32())?;
    let result = {
        let mut guard = lock_slot(slot);
        match guard.as_mut() {
            Some(engine) => body(engine),
            // Unreachable through the public API (a slot is never IDLE
            // with an empty `inner`), but a registry bug must degrade to a
            // catalog error rather than a panic at the ABI boundary.
            None => Err(XnCode::InvalidHandle.as_i32()),
        }
    };
    slot.state.store(IDLE, Ordering::SeqCst);
    result
}

/// Park `record` (an API-REQ-27 JSON error record) as `handle`'s last
/// error, replacing whatever was there.
///
/// Silently does nothing if `handle` no longer resolves. That is not
/// laziness: the only way to get here with a dead handle is for another
/// thread to have closed it between the operation failing and this call,
/// and a record parked into a slot that has since been handed to a
/// *different* document would be a diagnostic that lies. Dropping it is
/// the conservative outcome, and the caller still receives the catalog
/// code as the return value of its own call.
///
/// Returns nothing for the same reason: there is no useful action a caller
/// could take on "your error record could not be filed".
pub fn park_error(handle: XnHandle, record: String) {
    if let Ok(slot) = resolve(handle) {
        *lock_last_error(slot) = Some(record);
    }
}

/// Drain `handle`'s last error record, leaving the slot's channel empty.
///
/// `Ok(None)` is the "no error waiting" case App L C.6.8 reports as an
/// empty record, and is distinct from `Err(E_INVALID_HANDLE)`, which means
/// the handle itself is not live. Deliberately does NOT take the slot
/// `BUSY` (App L C.3 exempts `xn_take_last_error` from that transition),
/// so this is callable while an operation is in flight on the same handle.
pub fn take_error(handle: XnHandle) -> Result<Option<String>, i32> {
    let slot = resolve(handle)?;
    Ok(lock_last_error(slot).take())
}

/// How many slots currently hold a live engine — the `open_handles` field
/// SPEC-07's `version()` field reference calls "the one mutable field, the
/// handle-leak observable" (`specs/spec07.tex:138`), surfaced through
/// [`crate::info::xn_get_library_info`].
///
/// A snapshot, not a synchronization point: with other threads opening and
/// closing concurrently the number is already historical by the time it is
/// returned. It is a leak *observable* — a number that should come back
/// down — not a value to branch on.
pub fn open_handle_count() -> u32 {
    let live = registry()
        .iter()
        .filter(|slot| slot.state.load(Ordering::SeqCst) != FREE)
        .count();
    // `SLOT_COUNT` is 256, so this cannot truncate; written as a saturating
    // conversion anyway because a silent wrap in a diagnostic field would
    // be exactly the kind of lie this whole module is trying to avoid.
    u32::try_from(live).unwrap_or(u32::MAX)
}

/// App L C.3's `xn_close` core: retire every outstanding handle for this
/// slot, drop the engine, and mark the slot reusable.
///
/// Order matters and is the point of this function: the engine is dropped
/// while the slot is still [`BUSY`] (so nothing can resolve into it
/// mid-drop), the generation is bumped *next* (retiring the handle the
/// caller just used, and every copy of it), and only then is the slot
/// published as [`FREE`] for reuse. A caller that closes twice sees
/// `E_INVALID_HANDLE` on the second call — App L C.6.8's "returns `XN_OK`
/// on first close, `E_INVALID_HANDLE` after — teardown code may call it
/// unconditionally".
///
/// **The error channel is cleared here, and that clear is load-bearing.**
/// A slot outlives the engines that pass through it, so a record left
/// behind by document A would still be sitting there when a later
/// `xn_open` claims the same slot for document B — and B's caller,
/// draining after some unrelated failure, would read A's `stage` and
/// `message` and debug the wrong document. Clearing on release (while the
/// slot is still held exclusively, before it is published as [`FREE`]) is
/// what keeps a reused slot from leaking one document's diagnostics into
/// the next one's.
pub fn release(handle: XnHandle) -> Result<(), i32> {
    let slot = resolve(handle)?;
    slot.state
        .compare_exchange(IDLE, BUSY, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| XnCode::Busy.as_i32())?;
    let engine = lock_slot(slot).take();
    drop(engine);
    *lock_last_error(slot) = None;
    slot.generation.fetch_add(1, Ordering::SeqCst);
    slot.state.store(FREE, Ordering::SeqCst);
    Ok(())
}
