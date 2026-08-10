//! SPEC-07 §"Handle lifecycle \& cancellation (normative state machine)" —
//! API-REQ-24's cancellation primitive, and the first one this workspace
//! has ever had (before this run there was no cancellation token, no epoch
//! counter, and no `E_CANCELLED`-producing code path anywhere in the
//! workspace: `XnCode::Cancelled` existed in the frozen catalog and was
//! reachable only from `crate::error`'s own catalog-table test).
//!
//! **Why an epoch counter and not a `bool`.** API-REQ-24 is explicit:
//! "Cancellation is an epoch counter outside the engine
//! (`CancelHandle(Arc<AtomicU64>)` ...): an operation snapshots
//! `start_epoch` at entry; `cancel()` increments; every poll point compares
//! and returns `E_CANCELLED` on mismatch; idle cancellation is a no-op by
//! construction." The v1.9 FFI-dispatch section restates the reason from
//! the other side: "the cancel token snapshots `epoch0` so a cancel issued
//! *before* the call cannot spuriously cancel it (epoch inequality, not
//! flag)". A sticky `AtomicBool` would fail exactly that requirement — the
//! first `cancel()` would poison every later operation on the same handle
//! until somebody remembered to clear it, and "remembered to clear it" is
//! the race API-REQ-24 is written to avoid. [`CancelHandle::cancel`]
//! therefore *increments* and nothing ever resets: a token only ever
//! compares against the value it captured at its own creation, so a cancel
//! that lands while no operation is running is silently absorbed by the
//! next token's snapshot.
//!
//! **The two types mirror the spec's own two roles.** [`CancelHandle`] is
//! the caller-side, `Clone + Send + Sync` token the Rust surface listing
//! hands back from `Engine::cancel_handle()` — the only `Sync` piece of
//! the API, precisely because `Engine` itself is `Send` and *not* `Sync`.
//! [`CancelToken`] is the operation-side snapshot: the v1.9 FFI dispatch
//! pseudocode builds one per call (`let epoch0 = slot.epoch.load(); ...
//! CancelToken{slot.epoch, epoch0}`) and passes it *into* the operation,
//! which is why every cancellable engine function in this crate takes
//! `&CancelToken` rather than reaching for a handle itself. Splitting the
//! two is what makes the snapshot semantics enforceable: an operation
//! holding only a `CancelToken` cannot accidentally re-read "is cancelled
//! right now" against a fresh baseline.
//!
//! **Poll density.** API-REQ-24 requires a poll "at least once per part
//! parsed, paragraph laid out, shape rastered; no stage may run >50 ms
//! between polls". Density is not something a type can enforce, so
//! [`CancelToken`] counts its own polls ([`CancelToken::polls`]) and the
//! wired call sites' tests assert the count *scales with the deck* (a
//! 3-slide deck must poll strictly more often than a 1-slide deck) rather
//! than merely asserting "a poll happened somewhere". That is the closest
//! a unit test can get to the spec's wall-clock bound without a clock,
//! which ARCH-REQ-11 bans from engine crates anyway.
//!
//! **What is wired to this today** (honest scope line): the two deck-wide,
//! per-part loops this crate owns —
//! [`crate::render::render_all_slides`] (every slide of the deck
//! rasterized; `xenon render --all`'s engine half) and
//! [`crate::verify::verify_document`] (every slide parsed, lifted and
//! geometry-resolved; [`crate::engine::Engine::verify`]'s engine half).
//! Single-slide entry points (`render_slide_png_with_theme` and friends),
//! `Package::open` itself, and every per-shape/per-paragraph poll point
//! API-REQ-24 also names are **not** polled yet — a deliberately narrow
//! first slice, not a claim of full coverage.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::error::{XnCode, XnError};

/// API-REQ-24's `CancelHandle(Arc<AtomicU64>)`: the caller-side cancel
/// epoch. `Clone` (every clone shares one epoch), `Send + Sync` (the only
/// `Sync` piece of SPEC-07's Rust surface — an `Engine` is `Send` and not
/// `Sync`, so cancelling from a second thread is the *only* way a
/// cancellation can reach a running operation).
///
/// Obtained from [`crate::engine::Engine::cancel_handle`]. Constructing one
/// directly ([`CancelHandle::new`]) is what a caller does when it drives one
/// of this crate's deck-wide free functions
/// ([`crate::render::render_all_slides`],
/// [`crate::verify::verify_document`]) without an `Engine` — the same thing
/// the v1.9 FFI dispatch pseudocode's registry slot does on the C side.
#[derive(Debug, Clone, Default)]
pub struct CancelHandle {
    /// Monotonically increasing; never reset. See this module's own doc
    /// comment for why increment-and-never-reset is the requirement rather
    /// than an implementation taste.
    epoch: Arc<AtomicU64>,
}

impl CancelHandle {
    /// A fresh handle at epoch 0 with no outstanding cancellation.
    #[must_use]
    pub fn new() -> Self {
        CancelHandle {
            epoch: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Request cancellation of whatever operation is currently in flight
    /// against this handle (API-REQ-24's `cancel()` — "increments").
    ///
    /// Callable from any thread at any time, including when nothing is
    /// running: "idle cancellation is a no-op by construction", because the
    /// *next* [`CancelHandle::token`] snapshot captures the already-bumped
    /// epoch and therefore compares equal. It is likewise a no-op against a
    /// token that was created *after* this call.
    ///
    /// `SeqCst` rather than `Release`/`Relaxed`: cancellation is a
    /// cross-thread control signal whose whole value is that the polling
    /// side observes it promptly, and this is a once-per-user-gesture
    /// operation whose cost is irrelevant — the matching load in
    /// [`CancelToken::is_cancelled`] is `SeqCst` for the same reason.
    pub fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }

    /// Snapshot the current epoch into an operation-side [`CancelToken`]
    /// (the v1.9 FFI dispatch pseudocode's `let epoch0 = slot.epoch.load();
    /// ... CancelToken{slot.epoch, epoch0}`, one per call).
    ///
    /// Every cancellation requested *before* this call is absorbed by the
    /// snapshot and can never trip the returned token; every cancellation
    /// requested *after* it trips the token at its next poll point.
    #[must_use]
    pub fn token(&self) -> CancelToken {
        CancelToken {
            start_epoch: self.epoch.load(Ordering::SeqCst),
            epoch: Arc::clone(&self.epoch),
            polls: AtomicU64::new(0),
        }
    }

    /// The handle's current epoch value. Exposed for diagnostics and for
    /// tests that need to assert the counter genuinely *counts* (two
    /// cancels are two increments, not one saturating flag flip) — no
    /// engine code compares raw epochs itself; that is
    /// [`CancelToken::is_cancelled`]'s job.
    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }
}

/// The operation-side half of API-REQ-24's epoch model: a shared epoch plus
/// the baseline captured when the operation started. Created by
/// [`CancelHandle::token`], never constructed by an operation itself (see
/// this module's own doc comment for why that split is load-bearing).
///
/// `Send + Sync` by construction (`Arc<AtomicU64>` + `u64` + `AtomicU64`),
/// so an operation may hand `&CancelToken` down through as many pipeline
/// stages as it likes, including across a scoped thread boundary.
#[derive(Debug)]
pub struct CancelToken {
    epoch: Arc<AtomicU64>,
    start_epoch: u64,
    /// How many times [`CancelToken::is_cancelled`] has been asked. A
    /// diagnostic counter for poll *density* (API-REQ-24's "no stage may
    /// run >50 ms between polls"), not part of the cancellation decision —
    /// hence `Relaxed`: no other memory is published or acquired through it.
    polls: AtomicU64,
}

impl CancelToken {
    /// One poll point (API-REQ-24: "every poll point compares and returns
    /// `E_CANCELLED` on mismatch"). Returns `true` iff a
    /// [`CancelHandle::cancel`] landed after this token's own snapshot.
    ///
    /// Counts the poll (see [`CancelToken::polls`]) whether or not it
    /// trips, so poll density is measurable on the successful path too —
    /// which is the only path where density actually matters.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.polls.fetch_add(1, Ordering::Relaxed);
        self.epoch.load(Ordering::SeqCst) != self.start_epoch
    }

    /// [`CancelToken::is_cancelled`] in the shape every cancellable engine
    /// function actually wants: `Ok(())` to continue, or the frozen-catalog
    /// `E_CANCELLED` (code 5) error with `stage` naming the poll point that
    /// tripped (API-REQ-27's `stage` field — e.g.
    /// `"render_all.slide2"`, so a caller can tell *where* a long deck-wide
    /// loop stopped without any additional instrumentation).
    ///
    /// # Errors
    /// `E_CANCELLED` when this token's epoch no longer matches the value it
    /// snapshotted at creation.
    pub fn check(&self, stage: &str) -> Result<(), XnError> {
        if self.is_cancelled() {
            return Err(XnError::new(
                XnCode::Cancelled,
                stage,
                "E_CANCELLED: cancellation requested after this operation started",
            ));
        }
        Ok(())
    }

    /// How many poll points this token has been asked at so far. The
    /// observable this crate's wired call sites' tests use to prove polls
    /// are *inside* the per-slide loop rather than a single entry check —
    /// see this module's own doc comment on poll density.
    #[must_use]
    pub fn polls(&self) -> u64 {
        self.polls.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The baseline: a token from an untouched handle never trips, no
    /// matter how many times it is polled.
    #[test]
    fn a_token_from_an_uncancelled_handle_never_trips() {
        let handle = CancelHandle::new();
        let token = handle.token();
        for i in 0..5 {
            assert!(!token.is_cancelled(), "poll {i} must not trip");
            token.check("test.stage").expect("no cancel was requested");
        }
        assert_eq!(token.polls(), 10, "5 is_cancelled + 5 check polls");
    }

    /// The core cancellation semantic, and the exact shape a mid-operation
    /// cancel takes: the *same* token polls clean, a cancel lands between
    /// two polls, and the next poll trips with the frozen-catalog
    /// `E_CANCELLED`. This is the "between two poll points" proof that,
    /// composed with the per-slide poll-count tests at
    /// [`crate::render::render_all_slides`]/[`crate::verify::
    /// verify_document`], is what makes mid-deck cancellation real.
    #[test]
    fn a_cancel_landing_between_two_polls_trips_the_second_one() {
        let handle = CancelHandle::new();
        let token = handle.token();
        token.check("op.before").expect("clean before the cancel");

        handle.cancel();

        let err = token.check("op.after").expect_err("must trip after cancel");
        assert_eq!(err.code(), 5);
        assert_eq!(err.name(), "E_CANCELLED");
        assert_eq!(err.stage(), "op.after");
    }

    /// API-REQ-24's "idle cancellation is a no-op by construction" and the
    /// v1.9 dispatch note's "a cancel issued *before* the call cannot
    /// spuriously cancel it (epoch inequality, not flag)". This is the test
    /// a sticky `AtomicBool` implementation cannot pass, which is exactly
    /// why it is here.
    #[test]
    fn a_cancel_before_the_snapshot_is_absorbed_and_never_trips() {
        let handle = CancelHandle::new();
        handle.cancel();
        handle.cancel();
        handle.cancel();
        assert_eq!(handle.epoch(), 3, "cancel() counts, it does not saturate");

        let token = handle.token();
        assert!(
            !token.is_cancelled(),
            "cancellations that predate the snapshot must be absorbed"
        );
        token
            .check("op.after_idle_cancels")
            .expect("idle cancellation must be a no-op for the next operation");
    }

    /// The generational property the epoch buys, stated as behavior:
    /// after a cancel, the *old* token stays tripped forever while a
    /// *newly* snapshotted token is clean. A shared reset-on-read flag
    /// would get exactly one of these two right.
    #[test]
    fn one_cancel_trips_the_old_token_and_leaves_a_new_token_clean() {
        let handle = CancelHandle::new();
        let before = handle.token();
        handle.cancel();
        let after = handle.token();

        assert!(before.is_cancelled(), "the in-flight token must trip");
        assert!(
            !after.is_cancelled(),
            "the next operation's token must start clean"
        );
        // And the old one does not un-trip on a later poll.
        assert!(before.is_cancelled(), "cancellation is not edge-triggered");
    }

    /// Clones share one epoch: cancelling through a clone cancels an
    /// operation whose token came from the original (this is how a caller
    /// that moved a clone onto another thread actually cancels).
    #[test]
    fn a_clone_cancels_a_token_snapshotted_from_the_original() {
        let handle = CancelHandle::new();
        let token = handle.token();
        let remote = handle.clone();
        assert!(!token.is_cancelled());
        remote.cancel();
        assert!(
            token.is_cancelled(),
            "a clone must share the original's epoch, not own a copy"
        );
        assert_eq!(handle.epoch(), 1, "the original observes the clone's bump");
    }

    /// `CancelHandle` is genuinely usable across threads (the whole point:
    /// `Engine` is `Send`-not-`Sync`, so the cancel must arrive from
    /// somewhere else). Deterministic by construction — the cancelling
    /// thread is joined before the token is polled, so there is no timing
    /// window to be flaky about.
    #[test]
    fn a_cancel_from_another_thread_trips_a_token_snapshotted_on_this_one() {
        let handle = CancelHandle::new();
        let token = handle.token();
        let remote = handle.clone();
        std::thread::spawn(move || remote.cancel())
            .join()
            .expect("cancelling thread must not panic");
        let err = token
            .check("op.cross_thread")
            .expect_err("a cross-thread cancel must trip the token");
        assert_eq!(err.name(), "E_CANCELLED");
    }

    /// The same cross-thread path with the ordering reversed: the cancel
    /// happens (and is joined) *before* the token is snapshotted, so it is
    /// absorbed. Together with the test above this pins the direction of
    /// the epoch comparison — an implementation that compared the wrong way
    /// round would pass one and fail the other.
    #[test]
    fn a_cross_thread_cancel_before_the_snapshot_is_still_absorbed() {
        let handle = CancelHandle::new();
        let remote = handle.clone();
        std::thread::spawn(move || remote.cancel())
            .join()
            .expect("cancelling thread must not panic");
        let token = handle.token();
        token
            .check("op.cross_thread_idle")
            .expect("a cancel that predates the snapshot must be absorbed");
    }

    /// `check`'s error is a real API-REQ-27 record with the poll point's
    /// own stage, not a bare code — pinned exactly, so a future refactor
    /// cannot quietly drop the stage or change the schema version.
    #[test]
    fn the_cancelled_error_record_has_the_exact_api_req_27_shape() {
        let handle = CancelHandle::new();
        let token = handle.token();
        handle.cancel();
        let err = token.check("render_all.slide2").expect_err("must trip");
        assert_eq!(
            err.record(),
            r#"{"error_version":"0.1","code":5,"message":"E_CANCELLED: cancellation requested after this operation started","stage":"render_all.slide2","details":{}}"#
        );
    }
}
