//! ARCH-REQ-12 panic containment (SPEC-02 build-target matrix, "Native
//! cdylib" row: "panic=unwind + catch_unwind (ARCH-REQ-12)"; test plan:
//! "panic containment per target (native fuzz-panic => error code ...)").
//!
//! This crate is the ABI boundary (App L C.7's fourteen `xn_*` entry
//! points are the only `extern "C"` surface the workspace will ever have —
//! `lib.rs`'s own doc comment; ARCH-REQ-16, and `crates/` contains no other
//! `extern "C"` item). An unwind that crosses an `extern "C"` frame is
//! undefined behavior, so this module landed BEFORE any symbol existed:
//! containment is independent of the symbols themselves and it would have
//! been the worst possible thing to bolt on afterwards.
//!
//! **Status update.** The "no `extern "C"` symbol is declared anywhere in
//! this crate today" this comment used to carry is now false:
//! [`crate::abi`] declares `xn_open`, `xn_close`, `xn_cancel`,
//! `xn_model_view`, `xn_slide_count`, `xn_render_png`, `xn_verify`,
//! `xn_take_last_error`, `xn_compile_timeline`, `xn_apply_transaction`,
//! `xn_last_changeset`, `xn_serialize`, `xn_version`, and
//! `xn_get_library_info`, and [`crate::buf`] declares `xn_free_buf`. Every
//! one of them that can run engine code does so through [`call_guarded`] —
//! `xn_open` by way of [`crate::open_guarded`], `xn_slide_count` directly,
//! six of the buffer-returning symbols by way of `abi`'s own `engine_bytes`
//! helper, and `xn_serialize` (the one two-buffer symbol) by way of its
//! sibling `engine_two_outputs` — which exist precisely so that seam cannot
//! be forgotten in one of several near-identical function bodies.
//! `xn_cancel` and `xn_take_last_error` run no engine code at all (they
//! read or bump [`crate::registry`] state directly), so containment does
//! not apply to them. The one symbol still missing, `xn_capabilities`,
//! must keep that property once it exists.
//!
//! **What containment buys at this boundary.** A contained panic returns
//! `E_INTERNAL` and [`crate::registry::with_engine`] moves the slot to its
//! `POISONED` state instead of back to `IDLE` — App L C.3's "`POISONED`"
//! state, closing the gap this comment used to describe as unimplemented.
//! [`call_guarded`] itself only ever hands back a plain `Result`, which is
//! enough for callers (like [`crate::open_guarded`]) that run before any
//! slot exists to poison; [`call_guarded_tagged`] is the variant
//! [`crate::registry::with_engine`]'s callers use instead, because by the
//! time a bare `Result<T, XnError>` reaches `with_engine` a caught panic
//! has already been flattened into an ordinary-looking `Err` carrying
//! `XnCode::Internal` — indistinguishable, as a mere code, from an engine
//! method that legitimately returns `E_INTERNAL` on its own account. See
//! [`crate::registry::BodyOutcome`]'s own doc comment for the rest of that
//! argument; this module's half of it is just: carry the "was this
//! specifically a caught panic" fact out as a tag, not as a number.
//!
//! [`call_guarded`] never changes the *result* of a call that returns
//! normally (`Ok`/`Err(XnError)` both pass through byte-for-byte) --- it
//! only replaces "the closure panicked" with a catalog [`XnError`]
//! (`XnCode::Internal`, i.e. `E_INTERNAL`) so a caller on the other side of
//! the ABI boundary always gets a well-formed error record, never an
//! aborted process or an unwind into foreign-language stack frames it
//! cannot interpret.

use xenon_core::error::{XnCode, XnError};

/// [`call_guarded_tagged`]'s outcome: the same normal-vs-panic distinction
/// [`call_guarded`] itself collapses away, kept structurally intact for a
/// caller (namely [`crate::registry::with_engine`]'s callers) that needs
/// to act differently on a caught panic than on an ordinary `Err`.
pub enum Guarded<T> {
    /// `f` ran to completion; `Ok` and an ordinary `Err` both land here —
    /// no panic occurred.
    Ran(Result<T, XnError>),
    /// `f` panicked; caught and converted to the carried [`XnError`]
    /// (`XnCode::Internal`), identical construction to what
    /// [`call_guarded`] itself would have returned.
    Panicked(XnError),
}

impl<T> Guarded<T> {
    /// Collapse to the plain `Result<T, XnError>` [`call_guarded`] itself
    /// returns, for a caller that has no need to distinguish.
    fn into_result(self) -> Result<T, XnError> {
        match self {
            Guarded::Ran(result) => result,
            Guarded::Panicked(err) => Err(err),
        }
    }
}

/// [`call_guarded`]'s tagged sibling: identical containment behavior
/// (same `catch_unwind`, same `stage`-labeled `E_INTERNAL` construction on
/// a caught panic), but returned as a [`Guarded`] so a caller can tell a
/// caught panic apart from an ordinary `Err` `f` returned on its own
/// account — the structural fact [`crate::registry::with_engine`] needs to
/// decide `POISONED` vs `IDLE` on exit. [`call_guarded`] is implemented in
/// terms of this function, not the other way around, so the two can never
/// disagree about what counts as a panic.
pub fn call_guarded_tagged<F, T>(stage: &str, f: F) -> Guarded<T>
where
    F: FnOnce() -> Result<T, XnError>,
{
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => Guarded::Ran(result),
        Err(payload) => Guarded::Panicked(XnError::new(
            XnCode::Internal,
            stage,
            format!(
                "E_INTERNAL: panic contained at the FFI boundary: {}",
                panic_message(payload.as_ref())
            ),
        )),
    }
}

/// Run `f` with its panics contained: a normal `Ok`/`Err` return passes
/// through unchanged; a panic inside `f` (including one from a transitive
/// dependency this crate does not control) is caught and converted to
/// `XnError::new(XnCode::Internal, stage, ...)` instead of unwinding past
/// this call --- the mechanism ARCH-REQ-12 names for the native-cdylib
/// target. `stage` is the same caller-supplied context
/// [`xenon_core::error::XnError::stage`] already uses elsewhere (e.g.
/// `"open"`), so a contained panic reports exactly where it was contained,
/// not just that one happened somewhere.
pub fn call_guarded<F, T>(stage: &str, f: F) -> Result<T, XnError>
where
    F: FnOnce() -> Result<T, XnError>,
{
    call_guarded_tagged(stage, f).into_result()
}

/// Best-effort human-readable text for a `catch_unwind` payload. `panic!`
/// with a `&str` or `String` argument (by far the common case, including
/// every panic macro/`unwrap`/`expect`-style message) is recovered exactly;
/// anything else (a panic with a non-string payload, e.g. `panic_any` with
/// a custom type) falls back to a fixed, honest placeholder rather than
/// guessing at a `Debug`/`Display` impl the payload's `dyn Any` erases.
fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Runs `body` with the global panic hook silenced (deliberately
    /// inducing a panic in a test is noisy on stderr otherwise) and always
    /// restores the previous hook afterward, even if `body` itself panics
    /// (e.g. if `call_guarded` regresses and stops containing the panic --
    /// see the sabotage note on the test below).
    fn with_silenced_panic_hook<R>(body: impl FnOnce() -> R + std::panic::UnwindSafe) -> R {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let result = std::panic::catch_unwind(body);
        std::panic::set_hook(prev);
        match result {
            Ok(r) => r,
            Err(e) => std::panic::resume_unwind(e),
        }
    }

    /// The core ARCH-REQ-12 contract: a panicking closure must convert to
    /// `E_INTERNAL`, not unwind past `call_guarded`. This is the test that
    /// sabotage-then-revert was run against (temporarily replacing
    /// `call_guarded`'s body with a direct `f()` call, no `catch_unwind`):
    /// with the guard removed, this exact test function itself panics
    /// instead of observing an `Err`, which the test harness reports as a
    /// failed test ("test panicked ... synthetic boundary-crossing bug"),
    /// not a silent pass -- proving the assertions below are load-bearing.
    #[test]
    fn call_guarded_converts_a_panic_into_e_internal_instead_of_unwinding() {
        let result: Result<u32, XnError> = with_silenced_panic_hook(|| {
            call_guarded("test_stage", || {
                panic!("synthetic boundary-crossing bug for ARCH-REQ-12 containment test");
            })
        });

        let err = result.expect_err("a panicking closure must convert to XnError, not unwind");
        assert_eq!(err.code(), XnCode::Internal.as_i32());
        assert_eq!(err.name(), "E_INTERNAL");
        assert_eq!(err.stage(), "test_stage");
        assert!(
            err.message()
                .contains("synthetic boundary-crossing bug for ARCH-REQ-12 containment test"),
            "contained-panic message should carry the original panic text, got: {}",
            err.message()
        );
    }

    /// A panic carrying an owned `String` payload (e.g. `panic!("{}", x)`
    /// formats into a `String`, not a `&'static str`) must be recovered
    /// too -- the two-armed `downcast_ref` in `panic_message`, not just the
    /// `&str` arm.
    #[test]
    fn call_guarded_recovers_an_owned_string_panic_payload() {
        let result: Result<u32, XnError> = with_silenced_panic_hook(|| {
            call_guarded("test_stage", || {
                let n = 42;
                panic!("owned message with a value: {n}");
            })
        });
        let err = result.expect_err("panic must convert to an error");
        assert!(err.message().contains("owned message with a value: 42"));
    }

    /// A non-string panic payload (`panic_any`) must not crash
    /// `panic_message` itself -- falls back to the fixed placeholder
    /// instead of failing to downcast and propagating that failure.
    #[test]
    fn call_guarded_falls_back_to_a_placeholder_for_a_non_string_panic_payload() {
        let result: Result<u32, XnError> = with_silenced_panic_hook(|| {
            call_guarded("test_stage", || {
                std::panic::panic_any(404u32);
            })
        });
        let err = result.expect_err("panic must convert to an error");
        assert_eq!(err.code(), XnCode::Internal.as_i32());
        assert!(err.message().contains("non-string panic payload"));
    }

    /// Overwriting-an-already-populated-value guard: a closure that
    /// returns a normal `Err(XnError)` (no panic at all) must pass through
    /// with its ORIGINAL code untouched, never remapped to `E_INTERNAL`.
    /// A buggy `call_guarded` that mapped every non-success path
    /// (panic OR ordinary `Err`) to `Internal` would pass the panic test
    /// above yet silently corrupt every real validation error already
    /// flowing through this seam -- this test is the one that would catch
    /// exactly that regression.
    #[test]
    fn call_guarded_passes_through_a_normal_err_without_overwriting_its_code() {
        let result: Result<u32, XnError> = call_guarded("test_stage", || {
            Err(XnError::new(
                XnCode::InvalidArg,
                "test_stage",
                "not a panic, a real caller-input error",
            ))
        });
        let err = result.expect_err("a normal Err must propagate");
        assert_eq!(
            err.code(),
            XnCode::InvalidArg.as_i32(),
            "must not be overwritten to E_INTERNAL"
        );
        assert_eq!(err.name(), "E_INVALID_ARG");
        assert_eq!(err.message(), "not a panic, a real caller-input error");
    }

    /// The `Ok` path: a normal successful return must pass through
    /// unchanged (the value itself, not just "no error").
    #[test]
    fn call_guarded_passes_through_a_normal_ok_value_unchanged() {
        let result: Result<u32, XnError> = call_guarded("test_stage", || Ok(12345));
        assert_eq!(result.expect("must succeed"), 12345);
    }
}
