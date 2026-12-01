//! The slide size the engine reports.

use super::*;

/// App L C.2's `slide_size_emu`, called as a real method on a real
/// `.pptx`: `three-slides.pptx` authors `<p:sldSz cx="12192000"
/// cy="6858000"/>` in `ppt/presentation.xml`, and that is what the
/// method must report.
///
/// **What this test alone does NOT prove**, stated plainly because
/// every fixture in `corpus/00_smoke/` and `corpus/07_i18n/` authors
/// that exact 16:9 size: it cannot distinguish "read the authored
/// `p:sldSz`" from "fell back to [`crate::presentation::
/// DEFAULT_SLIDE_W_EMU`]/`DEFAULT_SLIDE_H_EMU`", which are the same two
/// numbers. That gap is closed by
/// [`engine_slide_size_emu_reads_a_perturbed_sldsz_not_the_fallback_default`]
/// below, which derives a deck with a genuinely different authored size.
#[test]
fn engine_slide_size_emu_reports_the_authored_size_of_a_real_fixture() {
    let engine = open_real_fixture("three-slides.pptx");
    assert_eq!(engine.slide_size_emu(), (12_192_000, 6_858_000));
}

/// The proof that [`Engine::slide_size_emu`] genuinely *reads*
/// `p:sldSz` rather than handing back the fallback default: a real,
/// still-valid deck derived from `three-slides.pptx` whose only
/// difference is an authored [`PERTURBED_SLDSZ`] reports exactly that
/// size, and reports something different from the default in both
/// components. The `slide_count` assertion is a guard, not the subject
/// — it fails first and loudly if the container round-trip produced a
/// deck that no longer opens/resolves properly, so a broken derivation
/// can never masquerade as a size result.
#[test]
fn engine_slide_size_emu_reads_a_perturbed_sldsz_not_the_fallback_default() {
    let bytes = three_slides_with_perturbed_slide_size();
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let engine = Engine::open(&blobs, "{}").expect("the derived deck must still open");
    assert_eq!(engine.slide_count(), 3, "derived deck must still be intact");
    assert_eq!(engine.slide_size_emu(), PERTURBED_SLDSZ);
    assert_ne!(
        engine.slide_size_emu(),
        (
            crate::presentation::DEFAULT_SLIDE_W_EMU,
            crate::presentation::DEFAULT_SLIDE_H_EMU
        ),
        "a fallback-to-default here would mean p:sldSz was never read"
    );
}

/// The anti-divergence pin the shared computation exists for: whatever
/// [`Engine::slide_size_emu`] answers, `model_view("meta")`'s
/// `"slide_size_emu"` object must carry the identical two numbers on a
/// real `.pptx`. Built from the method's own return value rather than
/// from a literal, so this test keeps holding (and keeps being
/// meaningful) if the fixture's authored size ever changes — it fails
/// only on genuine *disagreement* between the two surfaces.
#[test]
fn engine_slide_size_emu_agrees_with_model_view_meta_on_a_real_fixture() {
    let mut engine = open_real_fixture("three-slides.pptx");
    let (cx, cy) = engine.slide_size_emu();
    let json = engine
        .model_view(r#"{"kind":"meta"}"#)
        .expect("meta query must succeed");
    assert!(
        json.contains(&format!(r#""slide_size_emu":{{"cx":{cx},"cy":{cy}}}"#)),
        "model_view(\"meta\") must report the same size Engine::slide_size_emu() does \
             ({cx},{cy}); got {json}"
    );
}

/// Same agreement check on the perturbed deck, where the authored size
/// is *not* the fallback default. This is the case that actually
/// catches a future re-derivation inside `model_view_meta`: an inline
/// copy that lost the `p:sldSz` read (or kept a stale default) would
/// still agree with the method on every checked-in fixture, since all of
/// them author exactly the 16:9 default — but not here.
#[test]
fn engine_slide_size_emu_agrees_with_model_view_meta_on_a_perturbed_deck() {
    let bytes = three_slides_with_perturbed_slide_size();
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the derived deck must still open");
    let (cx, cy) = engine.slide_size_emu();
    assert_eq!((cx, cy), PERTURBED_SLDSZ);
    let json = engine
        .model_view(r#"{"kind":"meta"}"#)
        .expect("meta query must succeed");
    assert_eq!(
        json,
        format!(
            r#"{{"modelview_version":"0.1","kind":"meta","slide_count":3,"slide_size_emu":{{"cx":{cx},"cy":{cy}}}}}"#
        )
    );
}
