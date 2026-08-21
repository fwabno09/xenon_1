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
//! `POISONED`, `CLOSED`); this module tracks four of them as a slot
//! *state* ([`FREE`], [`IDLE`], [`BUSY`], [`POISONED`]). `CANCEL_REQUESTED`
//! stays unmodeled even though a real per-slot cancel epoch now exists
//! ([`Slot::cancel`], wired to [`crate::abi::xn_cancel`]): App L C.6.8
//! describes `xn_cancel` as an epoch increment, not a `state` transition
//! ("increments the slot epoch ... returns `XN_OK` even when idle"), so
//! [`cancel`] never touches [`Slot::state`] at all — a `BUSY` slot stays
//! `BUSY` after a cancel, observably identical to before except that its
//! next poll point (once `xenon-core` grows one on a single-slide path)
//! would see the bump. The poison transition IS implemented: a `body`
//! closure that reports [`BodyOutcome::Panicked`] (i.e. a panic
//! [`crate::guard::call_guarded`] caught, not an ordinary `Err`) moves the
//! slot to [`POISONED`] instead of back to [`IDLE`], and [`with_engine`]
//! refuses to enter `body` at all on a `POISONED` slot, returning
//! `E_INTERNAL` immediately — every subsequent call on that handle keeps
//! failing the same way until [`release`], which accepts `POISONED` as a
//! valid state to close from. `CLOSED` is not a resting state here either: `xn_close`
//! bumps the generation and returns the slot to [`FREE`], which is
//! observationally identical from a caller's side (every handle it held
//! reports `E_INVALID_HANDLE`) and avoids a table that fills up
//! permanently. The bounded close-wait for a `BUSY` slot (App L C.1's
//! 50 ms poll invariant) IS implemented: [`release`] on a busy slot bumps
//! the same [`Slot::cancel`] epoch [`cancel`] does, then polls for the
//! slot to leave `BUSY`, bounded by [`CLOSE_POLL_BOUND`]; a slot that
//! clears within that bound closes normally, one that does not reports
//! `E_BUSY` — see [`release`]'s own doc comment for the exact loop and
//! the reasoning behind reusing `E_BUSY` for the timed-out case. The
//! atomics below are
//! written for the multi-threaded contract, but the ASan/TSan
//! state-machine battery App L C.6.8 names is not part of this slice — the
//! tests that exist are single-threaded (aside from [`Slot::cancel`]'s own
//! cross-thread reachability, which is exactly what a real `Arc<AtomicU64>`
//! epoch buys for free and needs no registry-level thread test to prove —
//! `xenon_core::cancel`'s own test module already covers that at the
//! primitive's level).

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use xenon_core::cancel::CancelHandle;
use xenon_core::engine::Engine;
use xenon_core::error::{XnCode, XnError};

/// App L C.7's `typedef uint64_t XnHandle` — `(slot:u32 << 32) |
/// generation:u32`. A plain integer by design (see the module doc comment);
/// `0` is permanently invalid and is what every out-parameter is zeroed to
/// before an operation runs.
pub type XnHandle = u64;

/// Appendix D's documented stage-tree name for an argument-validation
/// failure (`appendix/appD.tex` "Per-code error-record examples": the
/// `E_INVALID_ARG` worked example's own `"stage":"api.validate"`). Every
/// raw precondition rejection in [`crate::abi`] — null pointer, non-UTF-8
/// `const char*`, `xn_open`'s blob grammar — builds its API-REQ-27 record
/// with this stage, so the stage string is App D's "stable documented
/// prefix (machine-matchable)", not a per-symbol invention; the record's
/// `message` is what names the symbol and argument.
pub const STAGE_API_VALIDATE: &str = "api.validate";

/// Appendix D's documented stage-tree name for a handle-dispatch failure
/// (the `E_BUSY` and `E_INVALID_HANDLE` worked examples both carry
/// `"stage":"api.dispatch"`). Used by [`with_engine`]'s own pre-`body`
/// rejections and by [`crate::abi`]'s `xn_close`/`xn_cancel`/
/// `xn_take_last_error` sites for the same reason
/// [`STAGE_API_VALIDATE`]'s doc comment gives.
pub const STAGE_API_DISPATCH: &str = "api.dispatch";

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
/// `body` panicked and [`crate::guard::call_guarded`] caught it — App L
/// C.3's `POISONED` state ("After `E_INTERNAL` the handle is poisoned:
/// every subsequent call returns `E_INTERNAL` until `close`"). Reachable
/// only from [`with_engine`] on a [`BodyOutcome::Panicked`] exit, never
/// from an ordinary `Err` the engine returned on purpose — see
/// [`BodyOutcome`]'s own doc comment for why the distinction has to be
/// structural rather than keyed off the numeric error code. [`release`]
/// accepts this state to close from, same as [`IDLE`]: C.3's "until close"
/// wording means a poisoned handle must still be closeable, not stuck.
const POISONED: u8 = 3;

/// Table size. App L C.3 specifies "a fixed slot table" without fixing the
/// count; 256 is this implementation's choice, sized so that exhausting it
/// means a caller is leaking handles (never closing) rather than doing
/// legitimate work — a condition worth reporting as `E_RESOURCE` rather
/// than papering over by growing. Growth would also break the "fixed"
/// property the ABA argument leans on (a reallocated table would move
/// slots), so this is deliberately not a `Vec` that pushes.
const SLOT_COUNT: usize = 256;

/// App L C.1's poll-interval invariant, restated at this call site because
/// it is what bounds [`release`]'s wait on a `BUSY` slot: "no stage may
/// run longer than 50 ms of work between polls; this bounds both
/// cancellation latency and `xn_close` wait time." A well-behaved
/// operation (one that actually polls a [`CancelHandle`]-derived token —
/// today `Engine::verify` and `Engine::serialize`; see `xenon_core::
/// cancel`'s own module doc comment for the current, narrower list) is
/// therefore guaranteed to observe [`release`]'s cancel bump and exit
/// within one interval of this length. An operation that polls nothing
/// (`render_png`, `compile_timeline`, `apply_transaction` as of that same
/// list) is not bounded by anything [`release`] does — it will not have
/// cleared `BUSY` when this deadline passes, and [`release`] reports
/// `E_BUSY` exactly as it did before this wait existed (App L C.7's own
/// `xn_close` comment: "`E_BUSY` if called from inside the op thread" is
/// the same outcome for the same reason — that caller's own thread is the
/// one that would have to clear `BUSY`, so it never can).
const CLOSE_POLL_BOUND: Duration = Duration::from_millis(50);

/// How often [`release`]'s wait loop re-checks a `BUSY` slot's state,
/// bounded overall by [`CLOSE_POLL_BOUND`]. Short enough that the loop's
/// own granularity is negligible against the 50 ms bound (worst case, one
/// missed interval's slop on top of it); a real sleep rather than a bare
/// spin so the wait does not hammer the atomic and contend with the
/// in-flight operation for CPU while it is trying to finish — the same
/// choice, for the same reason, `tests/cancel.rs`'s own busy-slot test
/// documents for its identical polling sleep. The exact interval is an
/// implementation choice the spec does not fix (only the overall 50 ms
/// bound is normative); 1 ms is short enough that the loop's own latency
/// is not observable against that bound while still being a real sleep,
/// not a spin.
const CLOSE_POLL_INTERVAL: Duration = Duration::from_millis(1);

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
    /// App L C.1/C.6.8's `xn_take_last_error` channel for THIS handle: the
    /// API-REQ-27 JSON `record()` of the most recent [`XnError`] a call
    /// through [`with_engine`] produced for this slot, or `None` if nothing
    /// has failed since the last [`take_last_error`] drained it (or since
    /// [`allocate`], whichever is more recent). `Mutex` rather than
    /// `AtomicPtr`/`UnsafeCell` for the same soundness-without-relying-on-
    /// the-protocol-being-bug-free reason [`inner`]'s own doc comment
    /// gives — this is not a hot path (one failing call per write, one
    /// `xn_take_last_error` call per read), so the lock cost is not worth
    /// buying back with `unsafe`.
    ///
    /// **Why per-slot and not one global.** Two live handles whose
    /// underlying operations fail around the same time must each be able
    /// to retrieve their OWN failure through their OWN handle — a shared
    /// global last-error cell is exactly the "two handles could interleave
    /// on it" hazard this field exists to avoid (see this module's own
    /// `E_INVALID_HANDLE`/generation-check argument for why a shared
    /// resource keyed by nothing is the wrong shape at this boundary).
    /// `tests/last_error.rs`'s
    /// `two_handles_do_not_clobber_each_others_last_error` test is what
    /// proves this on a single thread, with no interleaving required to
    /// observe it: each handle's record is a distinct `Mutex` cell, full
    /// stop.
    ///
    /// **What this does NOT cover** — the handle-less half of App L C.1's
    /// contract ("for failures where no usable handle exists (`xn_open`,
    /// `E_INVALID_HANDLE`, `E_BUSY`), the record is held in thread-local
    /// storage and drained by the same call with handle 0"). There is no
    /// slot to put a record in before a handle exists at all, so
    /// [`PENDING_ERROR`] is the separate channel for exactly that case.
    /// A previous revision of this comment named a real gap here — "the
    /// raw pointer/UTF-8/blob-grammar rejections in [`crate::abi::xn_open`]
    /// return a bare catalog `i32` today and do not yet build a record to
    /// store" — and that gap is now closed: every raw precondition
    /// rejection in [`crate::abi`] builds a real [`XnError`] and routes its
    /// record through [`store_error_record`] (argument-validation failures
    /// land in the passed handle's own cell when that handle resolves, in
    /// [`PENDING_ERROR`] otherwise — `xn_open`'s always do, since no handle
    /// exists yet), and [`with_engine`]'s own pre-`body` rejections store
    /// theirs too (see its doc comment for the per-code routing). API-REQ-27's
    /// "every failure also records a structured error" now holds across
    /// this boundary, not just for engine-level failures.
    last_error: Mutex<Option<String>>,
    /// App L C.3's normative sketch puts `cancel_epoch: AtomicU64` directly
    /// on the `Slot`; this module instead stores a clone of the SLOT'S
    /// ENGINE'S OWN [`CancelHandle`] (`Engine::cancel_handle`), so that
    /// bumping this cell increments the identical `Arc<AtomicU64>` counter
    /// any in-process Rust caller holding a second `Engine::cancel_handle()`
    /// clone would also observe — one epoch, never a second FFI-local one
    /// that could drift from it. [`allocate`] populates this with a fresh
    /// clone, taken from `engine` BEFORE `engine` itself is moved into
    /// [`Slot::inner`], every time a slot is (re)claimed; nothing needs to
    /// clear it on [`release`], because the next [`allocate`] of this slot
    /// always overwrites it before publishing a new handle for it, and a
    /// stale handle from a retired generation is rejected by [`resolve`]'s
    /// generation check before it could ever reach this field.
    ///
    /// **Why a separate `Mutex`, and not reached through [`Slot::inner`]'s
    /// existing one.** [`with_engine`] holds `inner`'s `MutexGuard` for the
    /// ENTIRE duration of the operation it runs — that is what makes a
    /// re-entrant call `E_BUSY` instead of a race, but it also means a
    /// `cancel` implementation that needed the SAME lock would block until
    /// that in-flight operation finished, which is exactly backwards for a
    /// function whose entire purpose is to interrupt one. A `CancelHandle`
    /// is cheap to clone (one `Arc` bump) and does not need `&Engine` to
    /// use once cloned out, so giving it its own uncontended cell — never
    /// locked by [`with_engine`], only ever locked for the instant
    /// [`allocate`] writes it or [`cancel`] reads-and-bumps it — is what
    /// lets `xn_cancel` return immediately regardless of whether the slot
    /// is `IDLE` or `BUSY`, matching App L C.6.8's "any thread, any time,
    /// lock-free (epoch increment)" characterization of the C symbol far
    /// more closely than routing through `inner` ever could.
    cancel: Mutex<CancelHandle>,
}

thread_local! {
    /// App L C.1's handle-less half of the `xn_take_last_error` channel: a
    /// failure that has no resolved [`Slot`] to record itself against —
    /// [`crate::abi::xn_open`]'s failures (nothing exists yet to store one
    /// against: precondition rejections, the `open_guarded` failure path,
    /// and slot-table exhaustion in [`allocate`] alike), every
    /// `E_INVALID_HANDLE` (the handle names no live slot by definition),
    /// and every `E_BUSY` (API-REQ-27 lists it with the handle-less
    /// failures explicitly, so it is parked here even though the busy
    /// handle itself is live) — is parked here instead, keyed by the
    /// calling OS thread rather than shared globally.
    /// `xn_take_last_error(0, ...)` drains this cell for the calling
    /// thread; a `RefCell` (not a `Mutex`) is correct and sufficient
    /// because a `thread_local!` cell is, by construction, never observed
    /// from a second thread.
    static PENDING_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Store `record` (an [`XnError::record`] JSON string) in the calling
/// thread's handle-less error channel, overwriting whatever was there —
/// App L C.1's "latest failure wins if two occur before retrieval" rule,
/// applied to the thread-local half of the channel the same way
/// [`with_engine`] applies it to a slot's [`Slot::last_error`].
pub fn set_pending_error(record: String) {
    PENDING_ERROR.with(|cell| *cell.borrow_mut() = Some(record));
}

/// Drain (take, not peek) the calling thread's handle-less error channel.
/// `None` if nothing is pending — [`crate::abi::xn_take_last_error`] turns
/// that into `XN_OK` with an empty buffer, never an error of its own.
pub fn take_pending_error() -> Option<String> {
    PENDING_ERROR.with(|cell| cell.borrow_mut().take())
}

/// Route one API-REQ-27 record (an [`XnError::record`] JSON string) to the
/// channel `xn_take_last_error` will later drain it from: the slot
/// `h_or_0` names when that handle resolves, the calling thread's
/// [`PENDING_ERROR`] cell when it does not (including `h_or_0 == 0`, which
/// [`resolve`] rejects by construction — see its doc comment).
///
/// This is the storage half of [`crate::abi`]'s raw precondition
/// rejections (null pointers, non-UTF-8 `const char*` arguments,
/// `xn_open`'s blob grammar). The routing rule follows API-REQ-27's own
/// channel split rather than inventing one: the spec's handle-less list is
/// exactly "(`open`, `E_INVALID_HANDLE`, `E_BUSY`)", so an `E_INVALID_ARG`
/// validation failure on a handle-taking symbol belongs to that handle —
/// the caller that passed a live handle and a bad argument drains the
/// record with that same handle, like any other failure of that handle's
/// operations. The fallback covers the corner the spec text leaves open
/// (a bad argument AND an unresolvable handle in the same call, where the
/// argument check fires first per App L C.3's precondition order): rather
/// than dropping the record on the floor because its would-be slot does
/// not exist, it is parked thread-locally, drainable with handle 0 — a
/// judgment call, recorded here, preferring "retrievable somewhere
/// defined" over "silently lost".
///
/// Overwrite semantics are App L C.1's "latest failure wins if two occur
/// before retrieval", identical on both channels.
pub fn store_error_record(h_or_0: XnHandle, record: String) {
    match resolve(h_or_0) {
        Ok(slot) => *lock_last_error(slot) = Some(record),
        Err(_) => set_pending_error(record),
    }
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
                // A placeholder handle for a slot that has never been
                // allocated; unobservable from any caller because
                // `resolve` rejects a `FREE` slot before anything reaches
                // `Slot::cancel` at all. `allocate` overwrites this with
                // the real engine's own handle on first use.
                cancel: Mutex::new(CancelHandle::new()),
            });
        }
        slots
    })
}

/// Recover the guard even from a *`std::sync::Mutex`-poisoned* lock — a
/// different, lower-level notion of "poisoned" than the App L C.3 slot
/// `state` [`POISONED`] this module now also implements. A panic inside
/// `body` never reaches here in the first place: [`crate::guard::
/// call_guarded`] catches it INSIDE the closure that is still holding this
/// guard, so the guard is dropped normally and `inner`'s `Mutex` itself
/// never actually poisons on that path. This recovery stays as defense in
/// depth for any panic this crate does not (or, by a future bug, fails to)
/// route through `call_guarded` first: the `Option<Engine>` behind the lock
/// is still a structurally valid Rust value (either `None` or a
/// fully-constructed `Engine`) either way, and refusing to serve every
/// later call on the slot would be a worse failure than recovering it.
fn lock_slot(slot: &'static Slot) -> MutexGuard<'static, Option<Engine>> {
    slot.inner
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Recover the guard even from a poisoned mutex, same rationale as
/// [`lock_slot`]: a panic elsewhere that poisoned this slot's `cancel`
/// mutex must not make [`crate::abi::xn_cancel`] permanently unusable for
/// it, and a [`CancelHandle`] is a structurally valid value regardless of
/// what the panicking call was doing with it.
fn lock_cancel(slot: &'static Slot) -> MutexGuard<'static, CancelHandle> {
    slot.cancel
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
        // Clone `engine`'s OWN cancel handle before `engine` itself moves
        // into `inner` below -- see `Slot::cancel`'s own doc comment for
        // why this lives in a separately locked cell rather than being
        // reached through `inner`'s mutex.
        *lock_cancel(slot) = engine.cancel_handle();
        *lock_slot(slot) = Some(engine);
        slot.state.store(IDLE, Ordering::SeqCst);
        return Ok(pack(index, generation));
    }
    Err(XnCode::Resource.as_i32())
}

/// What [`with_engine`]'s `body` closure reports on exit, on top of the
/// ordinary success/failure a plain `Result<(), XnError>` would carry:
/// whether a failure was an ordinary `Err` `body` produced itself, or the
/// result of a panic [`crate::guard::call_guarded`] caught underneath it.
///
/// **Why this has to be its own type, and not a code check.** By the time
/// [`with_engine`] would see a bare `Result`, a caught panic has already
/// been flattened by `call_guarded` into an ordinary-looking
/// `Err(XnError)` carrying `XnCode::Internal` — indistinguishable, as a
/// mere code, from an engine method that legitimately returns
/// `E_INTERNAL` for its own reasons. Keying the `POISONED` transition off
/// `code == E_INTERNAL` would over-poison a perfectly healthy slot the
/// moment its engine returned that code on purpose. `body` (built by
/// [`crate::abi::engine_bytes`] et al.) calls `call_guarded` itself and is
/// therefore the only place that still has the structural fact "this was
/// specifically a caught panic" — this enum is how it carries that fact
/// out through the closure boundary to [`with_engine`], which is the only
/// place with the authority to change [`Slot::state`].
pub enum BodyOutcome {
    /// `body` succeeded.
    Ok,
    /// `body` failed on its own account — no panic underneath it.
    Err(XnError),
    /// `body` failed because [`crate::guard::call_guarded`] caught a panic
    /// underneath it. Carries the already-built `E_INTERNAL` [`XnError`]
    /// exactly as `call_guarded` constructed it.
    Panicked(XnError),
}

/// Run `body` against the engine `handle` names, holding the slot in
/// [`BUSY`] for the duration — App L C.3's "`IDLE` to `BUSY` transition or
/// returns `E_BUSY`" rule, which is what makes a re-entrant call from
/// inside a callback a defined `E_BUSY` rather than a deadlock or a
/// double-borrow.
///
/// A [`POISONED`] slot is rejected up front: `body` is never invoked and
/// no `IDLE`-to-`BUSY` transition is attempted, so a poisoned handle
/// cannot be mistaken for one merely `BUSY` — see the `Err(actual)` arm
/// below, which inspects *why* the transition failed rather than
/// collapsing every non-`IDLE` state to `E_BUSY`.
///
/// Errors are the raw catalog `i32`s the C ABI returns: `E_INVALID_HANDLE`
/// for a stale/closed/invented handle, `E_BUSY` for a slot already in an
/// operation, `E_INTERNAL` for a slot already [`POISONED`] from a prior
/// call, and whatever `body` itself returns.
///
/// `body` returns a [`BodyOutcome`], not a bare `Result`, precisely so
/// this function can (a) park [`XnError::record`] in the resolved slot's
/// own [`Slot::last_error`] before collapsing it to the `i32` every caller
/// above this layer still deals in — this is the ONE choke point every
/// buffer-returning symbol's engine-level failure passes through
/// ([`crate::abi::engine_bytes`]) plus [`crate::abi::xn_slide_count`]'s own
/// direct call — and (b) decide `IDLE` vs `POISONED` on exit from the
/// structural tag [`BodyOutcome`] carries, never from the numeric code (see
/// [`BodyOutcome`]'s own doc comment for why that distinction matters).
///
/// **Registry-level rejections build API-REQ-27 records too** (this
/// closes the "handle-less/no-record gap" a previous revision of this
/// comment documented). `stage` — the same operation tag the caller hands
/// [`crate::guard::call_guarded_tagged`], e.g. `"render_png"` — exists as
/// a parameter for exactly these records' `message`s; the records' `stage`
/// field itself is App D's [`STAGE_API_DISPATCH`], since none of these
/// failures got past dispatch into the operation. Per-code routing:
///
/// * `E_INVALID_HANDLE` ([`resolve`] failure) and `E_BUSY` (the CAS below
///   losing to a non-poisoned state): thread-local via
///   [`set_pending_error`] — both are on API-REQ-27's own handle-less
///   list ("handle-less failures (`open`, `E_INVALID_HANDLE`, `E_BUSY`)
///   are held thread-locally and drained with handle 0"), `E_BUSY`
///   deliberately included even though its handle is live, because the
///   spec text puts it there explicitly.
/// * `E_INTERNAL` (the CAS below finding [`POISONED`]): the slot's own
///   [`Slot::last_error`] cell — the handle is live and resolvable, and
///   E_INTERNAL is NOT on the spec's handle-less list — but **only if
///   that cell is empty**. The cell usually still holds the original
///   contained-panic record (stored by the [`BodyOutcome::Panicked`] arm
///   the moment the slot was poisoned), which names the real stage and
///   panic message; overwriting that root cause with a generic
///   "slot is poisoned" record on every subsequent rejected call would
///   destroy exactly the information API-REQ-27 exists to preserve. This
///   is a deliberate, narrow exception to App L C.1's "latest failure
///   wins" — the poisoned-rejection failure is *derived from* the record
///   already in the cell, not independent of it — and the if-empty half
///   guarantees a caller that already drained the panic record still gets
///   a real record (naming the poisoned state) for every later rejection,
///   never an empty buffer for a call that genuinely failed.
///
/// The slot is restored to [`IDLE`] on every `Ok`/`Err` exit path,
/// including `body` returning an error, and moved to [`POISONED`] on a
/// [`BodyOutcome::Panicked`] exit; `body` is expected to have been wrapped
/// in [`crate::guard::call_guarded`] by its caller so a panic cannot skip
/// that transition by unwinding through here.
pub fn with_engine<F>(handle: XnHandle, stage: &str, body: F) -> Result<(), i32>
where
    F: FnOnce(&mut Engine) -> BodyOutcome,
{
    let slot = match resolve(handle) {
        Ok(slot) => slot,
        Err(code) => {
            // `resolve` fails only with E_INVALID_HANDLE (its own doc
            // comment); the record is built here rather than inside
            // `resolve` so it can carry the operation's name.
            set_pending_error(
                XnError::new(
                    XnCode::InvalidHandle,
                    STAGE_API_DISPATCH,
                    format!("{stage}: stale or unknown handle"),
                )
                .record()
                .to_string(),
            );
            return Err(code);
        }
    };
    match slot
        .state
        .compare_exchange(IDLE, BUSY, Ordering::SeqCst, Ordering::SeqCst)
    {
        Ok(_) => {}
        // Inspect *why* the IDLE->BUSY transition failed: a POISONED slot
        // reports E_INTERNAL (App L C.3: "every subsequent call returns
        // E_INTERNAL until close") and is not entered at all, rather than
        // falling into the generic E_BUSY arm every other non-IDLE state
        // gets. Record routing for both arms: this function's own doc
        // comment, "Registry-level rejections build API-REQ-27 records
        // too".
        Err(POISONED) => {
            let mut cell = lock_last_error(slot);
            if cell.is_none() {
                *cell = Some(
                    XnError::new(
                        XnCode::Internal,
                        STAGE_API_DISPATCH,
                        format!(
                            "{stage}: handle is poisoned by an earlier contained panic; \
                             only xn_close will succeed"
                        ),
                    )
                    .record()
                    .to_string(),
                );
            }
            return Err(XnCode::Internal.as_i32());
        }
        Err(_) => {
            set_pending_error(
                XnError::new(
                    XnCode::Busy,
                    STAGE_API_DISPATCH,
                    format!("{stage}: handle has an operation in flight"),
                )
                .record()
                .to_string(),
            );
            return Err(XnCode::Busy.as_i32());
        }
    }
    let outcome = {
        let mut guard = lock_slot(slot);
        match guard.as_mut() {
            Some(engine) => body(engine),
            // Unreachable through the public API (a slot is never IDLE
            // with an empty `inner`), but a registry bug must degrade to a
            // catalog error rather than a panic at the ABI boundary.
            None => BodyOutcome::Err(XnError::new(
                XnCode::InvalidHandle,
                "with_engine",
                "registry slot was IDLE with no engine inside it",
            )),
        }
    };
    match outcome {
        BodyOutcome::Ok => {
            slot.state.store(IDLE, Ordering::SeqCst);
            Ok(())
        }
        BodyOutcome::Err(err) => {
            slot.state.store(IDLE, Ordering::SeqCst);
            let code = err.code();
            *lock_last_error(slot) = Some(err.record().to_string());
            Err(code)
        }
        BodyOutcome::Panicked(err) => {
            slot.state.store(POISONED, Ordering::SeqCst);
            let code = err.code();
            *lock_last_error(slot) = Some(err.record().to_string());
            Err(code)
        }
    }
}

/// Recover the guard even from a poisoned mutex, same rationale as
/// [`lock_slot`]: a panic elsewhere that poisoned this slot's `last_error`
/// mutex must not make every later `xn_take_last_error` on that slot
/// unusable, and the `Option<String>` behind it is still a structurally
/// valid value either way.
fn lock_last_error(slot: &'static Slot) -> MutexGuard<'static, Option<String>> {
    slot.last_error
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// [`crate::abi::xn_take_last_error`]'s handle-having path: resolve `handle`
/// (the same `E_INVALID_HANDLE` rules [`resolve`] applies everywhere else —
/// an invented or stale handle is reported, not silently answered with
/// "nothing pending"), then drain (not peek) that slot's [`Slot::
/// last_error`]. `Ok(None)` means the handle is live and nothing has failed
/// on it since the last drain — [`crate::abi::xn_take_last_error`] turns
/// that into `XN_OK` with an empty buffer, per C.6.8's "empty record (len 0)
/// if none".
///
/// Deliberately does NOT require the slot to be `IDLE`: App L C.3 lists
/// `xn_take_last_error` as one of the three calls exempt from the
/// `IDLE`-to-`BUSY` transition, so a caller may retrieve a handle's last
/// error while a *different* operation on that same handle is genuinely
/// impossible (this crate has no re-entrant call path), but the exemption
/// is honored here by construction: no `BUSY` check gates this function at
/// all.
pub fn take_last_error(handle: XnHandle) -> Result<Option<String>, i32> {
    let slot = resolve(handle)?;
    Ok(lock_last_error(slot).take())
}

/// [`crate::abi::xn_cancel`]'s core: resolve `handle` (the same
/// `E_INVALID_HANDLE` rules [`resolve`] applies everywhere else — an
/// invented or stale handle is reported, never silently treated as a
/// no-op) and bump that slot's [`Slot::cancel`] epoch. App L C.6.8: "the
/// slot epoch; valid in every state except CLOSED (`E_INVALID_HANDLE`);
/// returns `XN_OK` even when idle (no-op by construction)" — the "even
/// when idle" half is `CancelHandle::cancel`'s own documented behavior
/// (`xenon_core::cancel`'s module doc comment), inherited here rather than
/// re-implemented: an idle bump simply moves the epoch for the *next*
/// operation's snapshot to observe as unchanged.
///
/// **Deliberately does NOT take the `IDLE`-to-`BUSY` transition.** App L
/// C.3 lists `xn_cancel` (with `xn_take_last_error` and `xn_close`) among
/// the three calls exempt from it, and this function is why the exemption
/// has to exist: [`with_engine`] holds a slot's `inner` mutex guard for
/// the entire duration of the operation it runs, so a `cancel` that took
/// the same path would block behind whatever operation it is trying to
/// interrupt. This function never calls [`lock_slot`] or touches
/// [`Slot::state`] at all — only [`lock_cancel`], a separate, always-
/// available cell — so it returns immediately whether the slot is `IDLE`
/// or `BUSY`.
pub fn cancel(handle: XnHandle) -> Result<(), i32> {
    let slot = resolve(handle)?;
    lock_cancel(slot).cancel();
    Ok(())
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
/// **A [`POISONED`] slot closes too, same as [`IDLE`].** App L C.3's own
/// wording for the poisoned handle is "every subsequent call returns
/// `E_INTERNAL` until `close`" — `close` is the one call that has to be
/// the exception, or a poisoned handle could never be freed at all. The
/// `fetch_update` below accepts either starting state and claims the slot
/// by moving it to `BUSY`; the only other reachable state is `BUSY` itself
/// (`FREE` is unreachable here — [`resolve`] already rejected it), which
/// is where the bounded wait below comes in.
///
/// **`BUSY`: cancel, then wait, bounded — App L C.6.8's "cancel + bounded
/// wait + generation bump + drop".** The immediate `fetch_update` above
/// fails when another operation currently owns the slot; rather than
/// reporting `E_BUSY` on the spot (this function's entire behavior before
/// this wait existed), `close` now does what API-REQ-24 specifies: bump
/// the slot's cancel epoch through the exact same [`Slot::cancel`] cell
/// [`cancel`] uses (so a caller does not have to call `xn_cancel` itself
/// first to get graceful teardown — see this module's own doc comment for
/// the previous gap this closes), then retry the `IDLE`/`POISONED`-to-
/// `BUSY` transition in a loop, sleeping [`CLOSE_POLL_INTERVAL`] between
/// attempts, until either it succeeds or [`CLOSE_POLL_BOUND`] has elapsed
/// — App L C.1's "no stage may run longer than 50 ms of work between
/// polls; this bounds both cancellation latency and `xn_close` wait time".
/// A well-behaved operation notices the epoch bump at its next poll point
/// and exits (`E_CANCELLED`, back to `IDLE`) well inside that bound; one
/// that never polls (see [`CLOSE_POLL_BOUND`]'s own doc comment for which
/// operations still do not) will not have cleared when the deadline
/// passes, and the bound being *exceeded* reports `E_BUSY` — the same
/// code this function has always reported for a busy slot, App L C.7's
/// own `xn_close` comment naming exactly this outcome ("`E_BUSY` if called
/// from inside the op thread", a slot that structurally can never clear
/// before the deadline). This is a judgment call the spec text does not
/// pin down explicitly by name (API-REQ-24 and C.6.8 both say a *bounded*
/// wait for `BUSY` to clear, but do not spell out the return code once
/// that bound is exceeded); reading `E_BUSY` off App L C.7's own
/// reentrant-close comment, rather than inventing a new code, keeps this
/// function's contract exactly what every existing caller of `xn_close`
/// already handles.
pub fn release(handle: XnHandle) -> Result<(), i32> {
    let slot = resolve(handle)?;
    let claim = |current: &u8| (*current == IDLE || *current == POISONED).then_some(BUSY);
    if slot
        .state
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |c| claim(&c))
        .is_err()
    {
        // Busy: cancel it, the same epoch bump `cancel` performs (App L
        // C.6.8: "cancel + bounded wait ..."), then wait — bounded — for
        // it to clear.
        lock_cancel(slot).cancel();
        let deadline = Instant::now() + CLOSE_POLL_BOUND;
        loop {
            if slot
                .state
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |c| claim(&c))
                .is_ok()
            {
                break;
            }
            if Instant::now() >= deadline {
                return Err(XnCode::Busy.as_i32());
            }
            std::thread::sleep(CLOSE_POLL_INTERVAL);
        }
    }
    let engine = lock_slot(slot).take();
    drop(engine);
    slot.generation.fetch_add(1, Ordering::SeqCst);
    slot.state.store(FREE, Ordering::SeqCst);
    Ok(())
}
