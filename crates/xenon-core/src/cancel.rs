//! SPEC-07 §"Handle lifecycle & cancellation (normative state machine)"
//! (API-REQ-24): the cancellation **epoch** primitive, and the only
//! cancellation mechanism in this workspace.
//!
//! The spec text is unusually prescriptive here, so this module implements
//! exactly what it says rather than the obvious `AtomicBool`:
//!
//! > **Cancellation is an epoch counter outside the engine**
//! > (`CancelHandle(Arc<AtomicU64>)`; in FFI the atomics live in the
//! > registry slot): an operation snapshots `start_epoch` at entry;
//! > `cancel()` increments; every poll point (at least once per part
//! > parsed, paragraph laid out, shape rastered; no stage may run >50 ms
//! > between polls) compares and returns `E_CANCELLED` on mismatch; idle
//! > cancellation is a no-op by construction.
//!
//! and, from the FFI dispatch pseudocode section's own reading of the same
//! shape: "the cancel token snapshots `epoch0` so a cancel issued
//! *before* the call cannot spuriously cancel it (epoch inequality, not
//! flag)".
//!
//! **Why the counter is not a boolean, restated because it is the whole
//! design.** With a flag, a `cancel()` that lands while no operation is
//! running is remembered forever: the next operation the caller starts
//! dies instantly, having done nothing, for a cancel the user pressed
//! before it existed — and the only fix is a "reset" call that races the
//! next `cancel()` in the other direction. With a counter, "cancelled"
//! is not a state of the handle at all, it is a *relation* between the
//! epoch an operation snapshotted at entry ([`CancelToken::start_epoch`])
//! and the epoch currently in the shared cell. An idle cancel bumps the
//! counter, no token is comparing against it, and the next operation
//! snapshots the already-bumped value — a no-op "by construction", with
//! no reset call and therefore no reset race. [`CancelToken`] is exactly
//! that snapshot, and it is the only thing a long-running operation is
//! ever handed; nothing inside the engine can see, let alone clear, the
//! handle's own counter.
//!
//! **Scope of this slice, stated honestly.** The two types below are
//! real and complete; the *wiring* is deliberately narrow but wider than
//! it first landed. Four operations poll a token today: [`crate::render::
//! render_all_slides_cancellable`], the whole-deck render behind SPEC-11's
//! `xenon render --all` (once per slide boundary); and, on this `Engine`
//! itself, [`crate::engine::Engine::verify`] (via [`crate::verify::
//! verify_package_cancellable`], once per slide) and
//! [`crate::engine::Engine::serialize`] (via `xenon_opc::writer::
//! reserialize_unedited_cancellable`, once per still-clean member) —
//! both of the latter two snapshot their token from
//! [`crate::engine::Engine::cancel_handle`] at entry, the same handle the
//! caller of `render_all_slides_cancellable` is handed explicitly.
//! **`render_png`, `thumbnail_png`, `compile_timeline`, and
//! `apply_transaction` still take no token and poll nothing** — they run
//! to completion uninterruptibly, so `E_CANCELLED` is not reachable from
//! any of them today. The spec's finer-grained poll points ("at least once
//! per part parsed, paragraph laid out, shape rastered") and its 50 ms
//! inter-poll bound are **not** implemented and not measured on any path
//! that does poll: a single slide's render, a single slide's verify pass,
//! and a single member's raw-byte copy are each one uninterruptible unit
//! here, so a deck of very heavy slides (or one pathologically large
//! member) is cancellable only at slide/member granularity. Threading a
//! token through `xenon-model`'s lift, `xenon-layout`'s layout, and
//! `xenon-raster`'s backend is what finer granularity would take, and none
//! of those crates has a cancellation parameter yet. [`CancelHandle`] is
//! the Rust-surface half of API-REQ-24; the FFI-side half, SPEC-07's slot
//! registry (generations, `IDLE`/`BUSY`/`POISONED`/`FREE`, `close`'s
//! bounded wait), lives in `crates/xenon-ffi/src/registry.rs`, not in this
//! crate — see that module's own doc comment for its own honest scope
//! note (`CANCEL_REQUESTED` specifically is still unmodeled as a slot
//! *state* there, even though the epoch it would name is real). That
//! registry holds one real per-slot `CancelHandle` clone, and `xn_cancel`
//! bumps the identical epoch [`crate::engine::Engine::cancel_handle`]
//! hands out, so an `xn_verify` or `xn_serialize` call racing an
//! `xn_cancel` on the same handle can come back `E_CANCELLED` end to end
//! through the C ABI, not just from Rust; `xn_close` bumps the same epoch
//! on a `BUSY` slot too, before its own bounded wait for `BUSY` to clear.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::error::{XnCode, XnError};

/// The caller-side half of API-REQ-24's epoch model: a clonable, `Send +
/// Sync` token whose [`CancelHandle::cancel`] increments the shared epoch
/// counter. This is SPEC-07's "Rust surface listing" `pub struct
/// CancelHandle(/* epoch Arc */)` with its documented `impl CancelHandle
/// { pub fn cancel(&self); }`, plus the [`CancelHandle::token`]
/// constructor an operation needs to take its entry snapshot.
///
/// `Clone` shares one counter (that is the point — a UI thread and a
/// worker thread hold clones of the same handle); two *separately
/// constructed* handles never share one, so cancellation is scoped to
/// whoever was handed the handle and there is no process-global cancel
/// flag anywhere in this workspace. `Engine::cancel_handle` hands out
/// clones of the engine's own handle, so cancelling through any of them
/// cancels that engine's in-flight operation and no other engine's.
#[derive(Debug, Clone)]
pub struct CancelHandle {
    epoch: Arc<AtomicU64>,
}

impl CancelHandle {
    /// A fresh, independent cancellation epoch starting at 0.
    #[must_use]
    pub fn new() -> Self {
        CancelHandle {
            epoch: Arc::new(AtomicU64::new(0)),
        }
    }

    /// API-REQ-24's `cancel()`: "increments". Every token snapshotted
    /// *before* this call now compares unequal and will return
    /// `E_CANCELLED` at its next poll point; every token snapshotted
    /// *after* it is unaffected (idle cancellation is a no-op by
    /// construction).
    ///
    /// Ordering is [`Ordering::SeqCst`] throughout this module. The epoch
    /// publishes no other memory — a poll point reads the counter and
    /// nothing else — so [`Ordering::Relaxed`] would be sufficient for
    /// correctness; polls happen at most once per slide, which is far too
    /// rare for the difference to be measurable, and the strongest
    /// ordering means no future reader of this module has to re-derive
    /// that argument before adding a poll point somewhere hotter.
    ///
    /// Wrapping past `u64::MAX` back onto a token's `start_epoch` would
    /// take 2^64 cancels against one live handle; at one cancel per
    /// nanosecond that is ~584 years, so no wrap guard is written here
    /// (a saturating counter would be *worse*: it would eventually stick
    /// at `u64::MAX` and make every later cancel a silent no-op).
    pub fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }

    /// Take an operation's entry snapshot — API-REQ-24's "an operation
    /// snapshots `start_epoch` at entry". The returned [`CancelToken`]
    /// observes every `cancel()` that happens *after* this call and none
    /// that happened before it.
    #[must_use]
    pub fn token(&self) -> CancelToken {
        CancelToken {
            start_epoch: self.epoch.load(Ordering::SeqCst),
            epoch: Arc::clone(&self.epoch),
        }
    }

    /// The current epoch value. Exposed for tests and diagnostics (it is
    /// the one number that explains why a token did or did not fire);
    /// no cancellation decision is ever made from this value directly —
    /// that comparison belongs to [`CancelToken::is_cancelled`], which is
    /// the only place that knows an operation's own baseline.
    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }
}

impl Default for CancelHandle {
    fn default() -> Self {
        CancelHandle::new()
    }
}

/// The operation-side half: an entry snapshot of a [`CancelHandle`]'s
/// epoch plus a shared reference to the live counter. Handed to a
/// long-running operation, polled at that operation's poll points, and
/// dropped when the operation ends.
///
/// Cheap to clone (one `Arc` bump) so an operation can hand the same
/// baseline to a helper it calls; a clone deliberately keeps the
/// *original* `start_epoch` rather than re-snapshotting, because a
/// re-snapshot would silently swallow a cancel that landed between the
/// operation's entry and the helper's — the exact bug the epoch model
/// exists to prevent.
#[derive(Debug, Clone)]
pub struct CancelToken {
    epoch: Arc<AtomicU64>,
    start_epoch: u64,
}

impl CancelToken {
    /// A token that can never be cancelled: its counter is allocated here
    /// and no [`CancelHandle`] to it ever escapes, so nothing in the
    /// process can increment it. For call sites that are structurally
    /// uncancellable rather than merely uncancelled — today,
    /// [`crate::render::render_all_slides`], the non-cancellable wrapper
    /// that keeps SPEC-11's existing `--all` behavior byte-identical.
    #[must_use]
    pub fn never() -> Self {
        CancelToken {
            epoch: Arc::new(AtomicU64::new(0)),
            start_epoch: 0,
        }
    }

    /// API-REQ-24's poll comparison: "compares and returns `E_CANCELLED`
    /// on mismatch". Epoch *inequality*, never a truthiness test — see
    /// this module's doc comment for why that distinction is the whole
    /// design.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.epoch.load(Ordering::SeqCst) != self.start_epoch
    }

    /// This operation's entry baseline (API-REQ-24's `start_epoch`).
    #[must_use]
    pub fn start_epoch(&self) -> u64 {
        self.start_epoch
    }

    /// The poll point itself: `Ok(())` to keep going, or the catalog's
    /// `E_CANCELLED` (API-REQ-25 code 5) to stop. `stage` is API-REQ-27's
    /// stage string, supplied by the polling operation because one token
    /// is polled from many places over one operation's life (the batch
    /// render's own poll passes `"render_all_slides.slide_boundary"`).
    ///
    /// The error record's `details` carry both epochs — the baseline this
    /// operation snapshotted and the value that made them differ — because
    /// "cancelled" with no numbers is exactly the unactionable status code
    /// API-REQ-27 exists to reject, and the two numbers also say *how
    /// many* cancels landed (a UI that cancels on every keystroke reads
    /// its own storm back out of the record).
    ///
    /// # Errors
    /// `E_CANCELLED` when the shared epoch no longer equals this token's
    /// `start_epoch`.
    pub fn check(&self, stage: &str) -> Result<(), XnError> {
        let observed = self.epoch.load(Ordering::SeqCst);
        if observed == self.start_epoch {
            return Ok(());
        }
        Err(XnError::with_details(
            XnCode::Cancelled,
            stage,
            format!(
                "E_CANCELLED: cancel epoch moved from {} to {} during this operation",
                self.start_epoch, observed
            ),
            &format!(
                "{{\"start_epoch\":{},\"observed_epoch\":{}}}",
                self.start_epoch, observed
            ),
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// SPEC-07's Rust surface listing calls `CancelHandle` "the only
    /// `Sync` piece" of the API (`Engine` itself is `Send` and *not*
    /// `Sync`), because the whole point is that a UI thread cancels an
    /// operation running on a worker thread. A compile-time assertion,
    /// so a future field that is not `Sync` (a `Cell`, an `Rc`) breaks
    /// the build here instead of silently downgrading the contract.
    #[test]
    fn handle_is_send_and_sync_and_token_is_send() {
        const fn assert_send_sync<T: Send + Sync>() {}
        const fn assert_send<T: Send>() {}
        assert_send_sync::<CancelHandle>();
        assert_send::<CancelToken>();
        assert_send_sync::<CancelToken>();
    }

    #[test]
    fn a_fresh_token_is_not_cancelled() {
        let h = CancelHandle::new();
        let t = h.token();
        assert!(!t.is_cancelled());
        assert!(t.check("test").is_ok());
        assert_eq!(t.start_epoch(), 0);
        assert_eq!(h.epoch(), 0);
    }

    /// A cancel that lands *after* the snapshot fires, with the catalog's
    /// own code 5 / `E_CANCELLED` name.
    #[test]
    fn a_cancel_after_the_snapshot_is_observed_by_the_token() {
        let h = CancelHandle::new();
        let t = h.token();
        h.cancel();
        assert!(t.is_cancelled());
        let err = t.check("render_all_slides.slide_boundary").unwrap_err();
        assert_eq!(err.code(), 5);
        assert_eq!(err.name(), "E_CANCELLED");
        assert_eq!(err.stage(), "render_all_slides.slide_boundary");
    }

    /// **The epoch model's defining property** (API-REQ-24: "idle
    /// cancellation is a no-op by construction"; the FFI pseudocode
    /// section: "a cancel issued *before* the call cannot spuriously
    /// cancel it — epoch inequality, not flag"). An `AtomicBool`
    /// implementation passes every other test in this module and fails
    /// this one.
    #[test]
    fn a_cancel_before_the_snapshot_does_not_cancel_that_token() {
        let h = CancelHandle::new();
        h.cancel();
        h.cancel();
        h.cancel();
        let t = h.token();
        assert_eq!(h.epoch(), 3);
        assert_eq!(t.start_epoch(), 3, "the snapshot must be taken at entry");
        assert!(
            !t.is_cancelled(),
            "three idle cancels must not cancel an operation that started afterwards"
        );
        assert!(t.check("test").is_ok());
    }

    /// ...and that same token is still cancellable afterwards: the
    /// no-op-for-idle-cancels property must not be implemented as "this
    /// handle is now permanently spent".
    #[test]
    fn a_token_snapshotted_after_idle_cancels_is_still_cancellable() {
        let h = CancelHandle::new();
        h.cancel();
        let t = h.token();
        assert!(!t.is_cancelled());
        h.cancel();
        assert!(t.is_cancelled());
        assert_eq!(h.epoch(), 2);
    }

    /// One cancel is seen by every outstanding token of that handle, and
    /// a clone of the handle shares the same counter (the UI-thread /
    /// worker-thread split the type exists for).
    #[test]
    fn clones_share_one_epoch_and_one_cancel_reaches_every_token() {
        let h = CancelHandle::new();
        let t1 = h.token();
        let t2 = h.token();
        let clone = h.clone();
        clone.cancel();
        assert!(t1.is_cancelled());
        assert!(t2.is_cancelled());
        assert_eq!(h.epoch(), 1, "the clone must not have its own counter");
        assert_eq!(clone.epoch(), 1);
    }

    /// Two separately constructed handles are independent — there is no
    /// process-global cancel flag. (A `static` implementation passes the
    /// tests above and fails this one.)
    #[test]
    fn two_separately_constructed_handles_are_independent() {
        let a = CancelHandle::new();
        let b = CancelHandle::new();
        let ta = a.token();
        let tb = b.token();
        a.cancel();
        assert!(ta.is_cancelled());
        assert!(
            !tb.is_cancelled(),
            "cancelling one handle must not cancel an unrelated one"
        );
        assert_eq!(a.epoch(), 1);
        assert_eq!(b.epoch(), 0);
    }

    /// A cloned token keeps the original's baseline rather than
    /// re-snapshotting — a re-snapshotting clone would swallow a cancel
    /// that landed between the operation's entry and the clone.
    #[test]
    fn cloning_a_token_keeps_the_original_baseline_and_stays_cancelled() {
        let h = CancelHandle::new();
        let t = h.token();
        h.cancel();
        let cloned = t.clone();
        assert_eq!(cloned.start_epoch(), t.start_epoch());
        assert!(
            cloned.is_cancelled(),
            "a clone must not re-snapshot away an already-observed cancel"
        );
    }

    /// [`CancelToken::never`] has no reachable handle, so it is
    /// permanently `Ok` — including after unrelated handles are cancelled.
    #[test]
    fn a_never_token_is_never_cancelled() {
        let t = CancelToken::never();
        let other = CancelHandle::new();
        other.cancel();
        assert!(!t.is_cancelled());
        assert!(t.check("render_all_slides.slide_boundary").is_ok());
    }

    /// The "value reflects this call, not a constant" class: two
    /// different epoch pairs must produce two different records, so the
    /// numbers in `details` cannot be a hardcoded literal.
    #[test]
    fn cancelled_record_details_carry_the_real_epoch_pair_not_a_constant() {
        let h = CancelHandle::new();
        let first = h.token();
        h.cancel();
        let first_err = first.check("stage.one").unwrap_err();
        assert!(first_err
            .record()
            .contains(r#""details":{"start_epoch":0,"observed_epoch":1}"#));

        let second = h.token();
        h.cancel();
        h.cancel();
        let second_err = second.check("stage.two").unwrap_err();
        assert!(second_err
            .record()
            .contains(r#""details":{"start_epoch":1,"observed_epoch":3}"#));
        assert_ne!(first_err.record(), second_err.record());
    }

    /// A cancel really does cross a thread boundary (the `Arc<AtomicU64>`
    /// is doing what the type says). Deterministic: the spawned thread is
    /// joined before the token is polled, so there is no timing race in
    /// the assertion.
    #[test]
    fn a_cancel_from_another_thread_is_observed_after_the_join() {
        let h = CancelHandle::new();
        let t = h.token();
        let moved = h.clone();
        let joiner = std::thread::spawn(move || moved.cancel());
        joiner.join().expect("cancelling thread must not panic");
        assert!(t.is_cancelled());
        assert_eq!(h.epoch(), 1);
    }
}
