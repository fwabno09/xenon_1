//! The bundled, deterministic engine-only font(s) (SPEC-16 FONT-REQ-1's
//! own "engine-only bundled metric-compatible set — Carlito/Caladea-class
//! plus Noto coverage set"; `docs/decisions/font-intake-001-carlito.md`,
//! `docs/decisions/font-intake-002-carlito-weights.md`,
//! `docs/decisions/font-intake-003-croscore-substitutes.md`).
//!
//! **Four families bundled, stated plainly**: Carlito (Calibri
//! substitute), Tinos (Times New Roman/Times substitute), Cousine
//! (Courier New/Courier substitute), and Caladea (Cambria substitute) —
//! FONT-REQ-1's own named Calibri pair plus three more of the same
//! Google-commissioned "Croscore" metric-compatible set, each with all
//! four of its own static weights (Regular/Bold/Italic/BoldItalic).
//! [`FontFamily`], [`resolve_face`], and [`family_for_typeface`]
//! (`font-intake-003`) close the *selection* half of the
//! substitution-table gap this module doc comment has always named:
//! given an authored `a:latin`/`a:ea`/`a:cs` typeface name,
//! [`family_for_typeface`] resolves which of these four bundled families
//! it substitutes to (five names — Calibri, Times New Roman, Times,
//! Courier New, Courier, Cambria — mapped across four families; anything
//! else, including the still-unvendored Arial/Arimo pair, falls back to
//! Carlito, honestly documented on [`family_for_typeface`] itself, not
//! silently).
//!
//! **Still not wired into rendering — a deliberately separate, later
//! step, not an oversight**: `xenon_core::render`'s and
//! `xenon_core::text`'s existing call sites still call [`carlito_face`]
//! directly and unconditionally (`xenon_layout::shape::
//! resolve_font_bytes_stub` also stays unconditionally `None`); nothing
//! in this crate yet reads a run's own authored typeface name and
//! threads a resolved [`FontFamily`] through to a [`resolve_face`] call.
//! Every shape's text still renders in Carlito regardless of what the
//! source `.pptx` actually names, the same honestly-stated posture this
//! module doc comment has always taken for whatever the current gap is,
//! until that follow-up lands (`font-intake-003`'s own "Consequences
//! retired / still open" section). There is still no `FontSet` type, no
//! fingerprint (LR-REQ-26), no fsType licensing gate, no cmap union
//! index, and still no Noto coverage set or Arimo (Arial's own Croscore
//! substitute is blocked on an upstream variable-font-only publication
//! this engine's font pipeline cannot instance yet — see
//! [`family_for_typeface`]'s own doc comment and `font-intake-003`'s
//! "Not adopted this round" section for the full account).
//!
//! [`carlito_face`] remains the one weight-selection function scoped to
//! Carlito alone, unchanged and still used exactly as before by its own
//! existing callers; [`resolve_face`] is the direct generalization across
//! all four families, delegating to [`carlito_face`] itself for the
//! `FontFamily::Carlito` case so there is exactly one source of truth for
//! Carlito's own selection. Given a run's own resolved bold/italic flags,
//! either function picks the matching real weight file — no faux-bold
//! stroke-dilation or faux-italic shear is needed for any of these four
//! families (`crate::render`/`xenon_raster` no longer apply those
//! transforms when a real matching weight was selected; see
//! [`carlito_face`]'s own doc comment).
//!
//! `include_bytes!` bakes the exact vendored bytes into the compiled
//! artifact — the same bytes on every build, verifiable against
//! `specs/assets.lock`'s own `bundled-font-{carlito,tinos,cousine,
//! caladea}-*` SHA-256 pins.

/// Carlito Regular — SPEC-16 FONT-REQ-1's bundled Calibri substitute.
/// Real OpenType/TrueType bytes, SIL OFL-1.1 licensed (`assets/fonts/
/// carlito/OFL.txt`, vendored alongside), suitable for
/// `xenon_layout::shape::RustybuzzShaper`/`xenon_raster::glyph` calls
/// exactly like any other font byte slice those seams already accept.
pub const CARLITO_REGULAR: &[u8] = include_bytes!("../assets/fonts/carlito/Carlito-Regular.ttf");

/// Carlito Bold — same family/licence as [`CARLITO_REGULAR`], vendored
/// `docs/decisions/font-intake-002-carlito-weights.md`.
pub const CARLITO_BOLD: &[u8] = include_bytes!("../assets/fonts/carlito/Carlito-Bold.ttf");

/// Carlito Italic — same family/licence as [`CARLITO_REGULAR`], vendored
/// `docs/decisions/font-intake-002-carlito-weights.md`.
pub const CARLITO_ITALIC: &[u8] = include_bytes!("../assets/fonts/carlito/Carlito-Italic.ttf");

/// Carlito Bold Italic — same family/licence as [`CARLITO_REGULAR`],
/// vendored `docs/decisions/font-intake-002-carlito-weights.md`.
pub const CARLITO_BOLD_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/carlito/Carlito-BoldItalic.ttf");

/// Select the real Carlito weight file matching a run's own resolved
/// `bold`/`italic` (`xenon_core::text::ResolvedRunStyle`, `a:rPr@b`/`@i`)
/// — always `Some`, never a faux-transform fallback, since all four
/// static weights are bundled (`font-intake-002`). Callers that
/// previously applied a faux-bold stroke-dilation or faux-italic shear
/// (`xenon_raster::glyph`'s own `FAUX_ITALIC_SKEW_KX`, `xenon_raster::
/// render`'s own `FAUX_BOLD_WIDTH_RATIO`) no longer need to for Carlito
/// text: the selected weight's own real, hinted outlines already carry
/// the correct bold/italic design, not a synthetic approximation of one.
/// Kept as a plain 2x2 match (not a lookup table) since exactly four
/// files exist — reconsider if this ever needs to generalize beyond one
/// bundled family.
#[must_use]
pub const fn carlito_face(bold: bool, italic: bool) -> &'static [u8] {
    match (bold, italic) {
        (false, false) => CARLITO_REGULAR,
        (true, false) => CARLITO_BOLD,
        (false, true) => CARLITO_ITALIC,
        (true, true) => CARLITO_BOLD_ITALIC,
    }
}

/// Tinos Regular — SPEC-16 FONT-REQ-1's bundled Times New Roman/Times
/// substitute (`docs/decisions/font-intake-003-croscore-substitutes.md`).
/// Real OpenType/TrueType bytes, SIL OFL-1.1 licensed (`assets/fonts/
/// tinos/OFL.txt`, vendored alongside), suitable for
/// `xenon_layout::shape::RustybuzzShaper`/`xenon_raster::glyph` calls
/// exactly like any other font byte slice those seams already accept.
pub const TINOS_REGULAR: &[u8] = include_bytes!("../assets/fonts/tinos/Tinos-Regular.ttf");

/// Tinos Bold — same family/licence as [`TINOS_REGULAR`], vendored
/// `docs/decisions/font-intake-003-croscore-substitutes.md`.
pub const TINOS_BOLD: &[u8] = include_bytes!("../assets/fonts/tinos/Tinos-Bold.ttf");

/// Tinos Italic — same family/licence as [`TINOS_REGULAR`], vendored
/// `docs/decisions/font-intake-003-croscore-substitutes.md`.
pub const TINOS_ITALIC: &[u8] = include_bytes!("../assets/fonts/tinos/Tinos-Italic.ttf");

/// Tinos Bold Italic — same family/licence as [`TINOS_REGULAR`],
/// vendored `docs/decisions/font-intake-003-croscore-substitutes.md`.
pub const TINOS_BOLD_ITALIC: &[u8] = include_bytes!("../assets/fonts/tinos/Tinos-BoldItalic.ttf");

/// Cousine Regular — SPEC-16 FONT-REQ-1's bundled Courier New/Courier
/// substitute (`docs/decisions/font-intake-003-croscore-substitutes.md`).
/// Real OpenType/TrueType bytes, SIL OFL-1.1 licensed (`assets/fonts/
/// cousine/OFL.txt`, vendored alongside), suitable for
/// `xenon_layout::shape::RustybuzzShaper`/`xenon_raster::glyph` calls
/// exactly like any other font byte slice those seams already accept.
pub const COUSINE_REGULAR: &[u8] = include_bytes!("../assets/fonts/cousine/Cousine-Regular.ttf");

/// Cousine Bold — same family/licence as [`COUSINE_REGULAR`], vendored
/// `docs/decisions/font-intake-003-croscore-substitutes.md`.
pub const COUSINE_BOLD: &[u8] = include_bytes!("../assets/fonts/cousine/Cousine-Bold.ttf");

/// Cousine Italic — same family/licence as [`COUSINE_REGULAR`], vendored
/// `docs/decisions/font-intake-003-croscore-substitutes.md`.
pub const COUSINE_ITALIC: &[u8] = include_bytes!("../assets/fonts/cousine/Cousine-Italic.ttf");

/// Cousine Bold Italic — same family/licence as [`COUSINE_REGULAR`],
/// vendored `docs/decisions/font-intake-003-croscore-substitutes.md`.
pub const COUSINE_BOLD_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/cousine/Cousine-BoldItalic.ttf");

/// Caladea Regular — SPEC-16 FONT-REQ-1's bundled Cambria substitute
/// (`docs/decisions/font-intake-003-croscore-substitutes.md`). Real
/// OpenType/TrueType bytes, SIL OFL-1.1 licensed (`assets/fonts/caladea/
/// OFL.txt`, vendored alongside), suitable for `xenon_layout::shape::
/// RustybuzzShaper`/`xenon_raster::glyph` calls exactly like any other
/// font byte slice those seams already accept.
pub const CALADEA_REGULAR: &[u8] = include_bytes!("../assets/fonts/caladea/Caladea-Regular.ttf");

/// Caladea Bold — same family/licence as [`CALADEA_REGULAR`], vendored
/// `docs/decisions/font-intake-003-croscore-substitutes.md`.
pub const CALADEA_BOLD: &[u8] = include_bytes!("../assets/fonts/caladea/Caladea-Bold.ttf");

/// Caladea Italic — same family/licence as [`CALADEA_REGULAR`], vendored
/// `docs/decisions/font-intake-003-croscore-substitutes.md`.
pub const CALADEA_ITALIC: &[u8] = include_bytes!("../assets/fonts/caladea/Caladea-Italic.ttf");

/// Caladea Bold Italic — same family/licence as [`CALADEA_REGULAR`],
/// vendored `docs/decisions/font-intake-003-croscore-substitutes.md`.
pub const CALADEA_BOLD_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/caladea/Caladea-BoldItalic.ttf");

/// The bundled-*family* selection axis — which of the four bundled font
/// families ([`CARLITO_REGULAR`] et al., plus the three families
/// `docs/decisions/font-intake-003-croscore-substitutes.md` added) a
/// run's own authored typeface name resolves to. This is a distinct axis
/// from [`carlito_face`]'s (and [`resolve_face`]'s own) *weight*-
/// selection axis: picking a family answers "which of Carlito/Tinos/
/// Cousine/Caladea", picking a weight (bold/italic) answers "which of
/// that one family's own four static files" — orthogonal questions, both
/// needed to fully resolve one run's own font bytes.
/// [`family_for_typeface`] is the function that actually performs
/// family resolution from an authored name; this enum is just its (and
/// [`resolve_face`]'s) shared vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontFamily {
    /// SPEC-16 FONT-REQ-1's bundled Calibri substitute — see
    /// [`CARLITO_REGULAR`] and [`carlito_face`].
    Carlito,
    /// Times New Roman/Times substitute — see [`TINOS_REGULAR`].
    Tinos,
    /// Courier New/Courier substitute — see [`COUSINE_REGULAR`].
    Cousine,
    /// Cambria substitute — see [`CALADEA_REGULAR`].
    Caladea,
}

/// Select the real bundled face for `family` matching a run's own
/// resolved `bold`/`italic` (`xenon_core::text::ResolvedRunStyle`,
/// `a:rPr@b`/`@i`) — the direct generalization of [`carlito_face`]
/// across all four bundled families (`docs/decisions/
/// font-intake-003-croscore-substitutes.md`). Always exact, never a
/// fallback-within-the-match: every one of the four families now has
/// complete four-weight coverage (Carlito since `font-intake-002`,
/// Tinos/Cousine/Caladea since `font-intake-003`), the same "always
/// `Some` in effect" posture [`carlito_face`]'s own doc comment already
/// establishes for its own one family.
///
/// `FontFamily::Carlito` delegates to [`carlito_face`] itself rather
/// than duplicating its match arms, so there remains exactly one source
/// of truth for Carlito's own selection; [`carlito_face`]'s own existing
/// callers and tests are unaffected by this function's existence. The
/// other three families are a plain 2x2 match against their own four
/// constants, mirroring [`carlito_face`]'s own structure exactly.
#[must_use]
pub const fn resolve_face(family: FontFamily, bold: bool, italic: bool) -> &'static [u8] {
    match family {
        FontFamily::Carlito => carlito_face(bold, italic),
        FontFamily::Tinos => match (bold, italic) {
            (false, false) => TINOS_REGULAR,
            (true, false) => TINOS_BOLD,
            (false, true) => TINOS_ITALIC,
            (true, true) => TINOS_BOLD_ITALIC,
        },
        FontFamily::Cousine => match (bold, italic) {
            (false, false) => COUSINE_REGULAR,
            (true, false) => COUSINE_BOLD,
            (false, true) => COUSINE_ITALIC,
            (true, true) => COUSINE_BOLD_ITALIC,
        },
        FontFamily::Caladea => match (bold, italic) {
            (false, false) => CALADEA_REGULAR,
            (true, false) => CALADEA_BOLD,
            (false, true) => CALADEA_ITALIC,
            (true, true) => CALADEA_BOLD_ITALIC,
        },
    }
}

/// Map an authored `a:latin`/`a:ea`/`a:cs` typeface name to the bundled
/// [`FontFamily`] this engine actually substitutes it with
/// (`docs/decisions/font-intake-003-croscore-substitutes.md`'s own
/// "Family → typeface-substitution mapping" table). The input is first
/// trimmed of leading/trailing ASCII whitespace, then matched
/// case-insensitively (ASCII case-insensitivity suffices — every name in
/// the match list below is itself plain ASCII) against exactly:
///
/// | Typeface name       | Resolves to              |
/// |----------------------|---------------------------|
/// | `Calibri`            | [`FontFamily::Carlito`]  |
/// | `Times New Roman`    | [`FontFamily::Tinos`]    |
/// | `Times`              | [`FontFamily::Tinos`]    |
/// | `Courier New`        | [`FontFamily::Cousine`]  |
/// | `Courier`            | [`FontFamily::Cousine`]  |
/// | `Cambria`            | [`FontFamily::Caladea`]  |
///
/// Anything else — empty, whitespace-only, `"Arial"`, `"Calibri Light"`,
/// any other unrecognized name — falls back to [`FontFamily::Carlito`],
/// this engine's existing default family. This function never panics
/// and never returns an error: REL-REQ-5's "never fabricate, never
/// crash on adversarial input" posture applied directly to typeface
/// lookup.
///
/// **`"Arial"` is a deliberate, named fallback, not a gap waiting to be
/// filled in casually.** Arimo, Arial's own Croscore substitute, ships
/// upstream only as a variable font (`Arimo[wght].ttf`), with no static
/// per-weight file to vendor, and this engine's font pipeline has no
/// variable-font axis-instancing support at all — see
/// `font-intake-003-croscore-substitutes.md`'s own "Not adopted this
/// round" section for the full account of that specific blocker. Do not
/// add an `"Arial" => FontFamily::Arimo`-shaped arm here without first
/// landing that separate, dedicated variable-font-instancing work.
///
/// **This is a flat, exact-name match only** — not fuzzy, not a prefix
/// match, not a CSS-font-stack-aware fallback chain (`"Arial, Helvetica,
/// sans-serif"` is not parsed as a list; the whole string either exactly
/// matches one of the six names above, post-trim and case-fold, or it
/// falls back whole). A real, honestly-scoped narrower-than-ideal
/// behavior, the same posture every other narrow-first-slice function in
/// this codebase already documents about itself; widen it deliberately,
/// in its own decision doc, not incidentally.
#[must_use]
pub fn family_for_typeface(typeface: &str) -> FontFamily {
    let trimmed = typeface.trim_ascii();
    if trimmed.eq_ignore_ascii_case("Calibri") {
        FontFamily::Carlito
    } else if trimmed.eq_ignore_ascii_case("Times New Roman")
        || trimmed.eq_ignore_ascii_case("Times")
    {
        FontFamily::Tinos
    } else if trimmed.eq_ignore_ascii_case("Courier New") || trimmed.eq_ignore_ascii_case("Courier")
    {
        FontFamily::Cousine
    } else if trimmed.eq_ignore_ascii_case("Cambria") {
        FontFamily::Caladea
    } else {
        FontFamily::Carlito
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Not a parse-correctness test (that's `xenon_layout::shape`'s and
    /// `xenon_raster::glyph`'s own job, proven against `font-test-data`)
    /// — this only proves the *specific vendored bytes* are what
    /// `specs/assets.lock` claims: real, non-empty, sfnt-magic-prefixed
    /// TrueType data, not an accidentally-truncated or corrupted fetch.
    #[test]
    fn carlito_regular_is_real_nonempty_truetype_data() {
        assert_eq!(CARLITO_REGULAR.len(), 628_032, "exact vendored byte count");
        // TrueType sfnt version tag: 0x00010000 (the classic TrueType
        // outline format Carlito actually uses, distinct from 'OTTO'
        // CFF-flavored OpenType).
        assert_eq!(&CARLITO_REGULAR[0..4], &[0x00, 0x01, 0x00, 0x00]);
    }

    #[test]
    fn carlito_regular_sha256_matches_the_assets_lock_pin() {
        // Independently recomputed here (not just trusted from the lock
        // file) -- a from-scratch SHA-256 over the embedded bytes,
        // compared against the exact pin specs/assets.lock records.
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(CARLITO_REGULAR);
        let digest = hasher.finalize();
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "f6418f708baede9789daef5d458c0f53d2a888af9820e8062934e504fedc6595"
        );
    }

    /// `(bytes, exact vendored length, sha256 pin)` for each of the three
    /// weights `font-intake-002` added, mirroring `CARLITO_REGULAR`'s own
    /// two tests above but table-driven since the assertions are
    /// otherwise identical across all three.
    fn other_weights() -> [(&'static [u8], usize, &'static str); 3] {
        [
            (
                CARLITO_BOLD,
                682_468,
                "bb5d20f79b82599ec72983597437373a80f2d2085fa91fc144fd74e876a594db",
            ),
            (
                CARLITO_ITALIC,
                615_236,
                "0b019225e58d702bfedcbd35c21696769f8ee115cb6343f84c2f240312450d1c",
            ),
            (
                CARLITO_BOLD_ITALIC,
                808_508,
                "b32928186c119599e03ca6a1ffc680fdcb7fac95772f4b95d989cf6cd3861517",
            ),
        ]
    }

    #[test]
    fn every_other_weight_is_real_nonempty_truetype_data_matching_its_own_pin() {
        use sha2::{Digest, Sha256};
        for (bytes, expected_len, expected_sha256) in other_weights() {
            assert_eq!(bytes.len(), expected_len, "exact vendored byte count");
            assert_eq!(&bytes[0..4], &[0x00, 0x01, 0x00, 0x00], "TrueType sfnt tag");
            let mut hasher = Sha256::new();
            hasher.update(bytes);
            let digest = hasher.finalize();
            let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, expected_sha256);
        }
    }

    /// The four weights are genuinely different files, not e.g. three
    /// accidental copies of Regular under different names (a real failure
    /// mode a byte-count/sha256-only check per file wouldn't necessarily
    /// catch if all four pins were transcribed from the same wrong file).
    #[test]
    fn all_four_weights_are_pairwise_distinct_byte_sequences() {
        let all = [
            CARLITO_REGULAR,
            CARLITO_BOLD,
            CARLITO_ITALIC,
            CARLITO_BOLD_ITALIC,
        ];
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                assert_ne!(
                    all[i], all[j],
                    "weights {i} and {j} must not be byte-identical"
                );
            }
        }
    }

    #[test]
    fn carlito_face_selects_the_matching_weight_for_every_bold_italic_combination() {
        assert_eq!(carlito_face(false, false), CARLITO_REGULAR);
        assert_eq!(carlito_face(true, false), CARLITO_BOLD);
        assert_eq!(carlito_face(false, true), CARLITO_ITALIC);
        assert_eq!(carlito_face(true, true), CARLITO_BOLD_ITALIC);
    }

    // -- resolve_face: one test per bundled family, 4 assertions each --

    #[test]
    fn resolve_face_selects_the_matching_carlito_weight_for_every_bold_italic_combination() {
        assert_eq!(
            resolve_face(FontFamily::Carlito, false, false),
            CARLITO_REGULAR
        );
        assert_eq!(resolve_face(FontFamily::Carlito, true, false), CARLITO_BOLD);
        assert_eq!(
            resolve_face(FontFamily::Carlito, false, true),
            CARLITO_ITALIC
        );
        assert_eq!(
            resolve_face(FontFamily::Carlito, true, true),
            CARLITO_BOLD_ITALIC
        );
    }

    #[test]
    fn resolve_face_selects_the_matching_tinos_weight_for_every_bold_italic_combination() {
        assert_eq!(resolve_face(FontFamily::Tinos, false, false), TINOS_REGULAR);
        assert_eq!(resolve_face(FontFamily::Tinos, true, false), TINOS_BOLD);
        assert_eq!(resolve_face(FontFamily::Tinos, false, true), TINOS_ITALIC);
        assert_eq!(
            resolve_face(FontFamily::Tinos, true, true),
            TINOS_BOLD_ITALIC
        );
    }

    #[test]
    fn resolve_face_selects_the_matching_cousine_weight_for_every_bold_italic_combination() {
        assert_eq!(
            resolve_face(FontFamily::Cousine, false, false),
            COUSINE_REGULAR
        );
        assert_eq!(resolve_face(FontFamily::Cousine, true, false), COUSINE_BOLD);
        assert_eq!(
            resolve_face(FontFamily::Cousine, false, true),
            COUSINE_ITALIC
        );
        assert_eq!(
            resolve_face(FontFamily::Cousine, true, true),
            COUSINE_BOLD_ITALIC
        );
    }

    #[test]
    fn resolve_face_selects_the_matching_caladea_weight_for_every_bold_italic_combination() {
        assert_eq!(
            resolve_face(FontFamily::Caladea, false, false),
            CALADEA_REGULAR
        );
        assert_eq!(resolve_face(FontFamily::Caladea, true, false), CALADEA_BOLD);
        assert_eq!(
            resolve_face(FontFamily::Caladea, false, true),
            CALADEA_ITALIC
        );
        assert_eq!(
            resolve_face(FontFamily::Caladea, true, true),
            CALADEA_BOLD_ITALIC
        );
    }

    /// Proves the delegation itself, not just a coincidental match: calls
    /// both functions side by side for all four bold/italic combinations
    /// and checks the returned slices are byte-identical, so a future
    /// edit that made `resolve_face`'s `FontFamily::Carlito` arm
    /// duplicate `carlito_face`'s match arms instead of calling it would
    /// still pass the two tests above but fail this one only if the
    /// duplicated arms ever drifted from `carlito_face`'s own.
    #[test]
    fn resolve_face_for_carlito_delegates_to_carlito_face_for_every_combination() {
        for &(bold, italic) in &[(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(
                resolve_face(FontFamily::Carlito, bold, italic),
                carlito_face(bold, italic)
            );
        }
    }

    // -- family_for_typeface --

    #[test]
    fn family_for_typeface_matches_all_six_mapped_aliases_exactly() {
        assert_eq!(family_for_typeface("Calibri"), FontFamily::Carlito);
        assert_eq!(family_for_typeface("Times New Roman"), FontFamily::Tinos);
        assert_eq!(family_for_typeface("Times"), FontFamily::Tinos);
        assert_eq!(family_for_typeface("Courier New"), FontFamily::Cousine);
        assert_eq!(family_for_typeface("Courier"), FontFamily::Cousine);
        assert_eq!(family_for_typeface("Cambria"), FontFamily::Caladea);
    }

    #[test]
    fn family_for_typeface_is_ascii_case_insensitive() {
        assert_eq!(family_for_typeface("CALIBRI"), FontFamily::Carlito);
        assert_eq!(family_for_typeface("times new roman"), FontFamily::Tinos);
        assert_eq!(family_for_typeface("CoUrIeR nEw"), FontFamily::Cousine);
    }

    #[test]
    fn family_for_typeface_trims_leading_and_trailing_ascii_whitespace() {
        assert_eq!(family_for_typeface("  Cambria  "), FontFamily::Caladea);
    }

    #[test]
    fn family_for_typeface_falls_back_to_carlito_for_an_unrecognized_name() {
        assert_eq!(family_for_typeface("Papyrus"), FontFamily::Carlito);
    }

    /// Pinned deliberately, not just folded into the general unrecognized-
    /// name case above: "Arial" is the one name most likely to silently
    /// break this fallback if Arimo is ever vendored carelessly later
    /// without updating this function's own doc comment and match (see
    /// that doc comment for the real, named reason Arimo isn't bundled
    /// yet).
    #[test]
    fn family_for_typeface_arial_falls_back_to_carlito_not_a_dedicated_substitute() {
        assert_eq!(family_for_typeface("Arial"), FontFamily::Carlito);
    }

    #[test]
    fn family_for_typeface_falls_back_to_carlito_for_an_empty_string() {
        assert_eq!(family_for_typeface(""), FontFamily::Carlito);
    }

    #[test]
    fn family_for_typeface_falls_back_to_carlito_for_a_whitespace_only_string() {
        assert_eq!(family_for_typeface("   "), FontFamily::Carlito);
    }

    // -- vendored byte sanity: the twelve new Tinos/Cousine/Caladea files --

    /// `(bytes, exact vendored length)` for each of the twelve weights
    /// `font-intake-003` added, one entry per file, mirroring the exact-
    /// byte-count-plus-sfnt-magic pattern the Carlito tests above already
    /// establish (`carlito_regular_is_real_nonempty_truetype_data`,
    /// `every_other_weight_is_real_nonempty_truetype_data_matching_its_own_pin`).
    fn croscore_weights() -> [(&'static [u8], usize); 12] {
        [
            (TINOS_REGULAR, 521_588),
            (TINOS_BOLD, 597_880),
            (TINOS_ITALIC, 565_016),
            (TINOS_BOLD_ITALIC, 578_976),
            (COUSINE_REGULAR, 296_856),
            (COUSINE_BOLD, 298_048),
            (COUSINE_ITALIC, 306_880),
            (COUSINE_BOLD_ITALIC, 308_292),
            (CALADEA_REGULAR, 81_600),
            (CALADEA_BOLD, 84_492),
            (CALADEA_ITALIC, 83_780),
            (CALADEA_BOLD_ITALIC, 83_356),
        ]
    }

    #[test]
    fn every_croscore_weight_is_real_nonempty_truetype_data_of_the_exact_vendored_length() {
        for (bytes, expected_len) in croscore_weights() {
            assert!(!bytes.is_empty(), "vendored font bytes must not be empty");
            assert_eq!(bytes.len(), expected_len, "exact vendored byte count");
            // TrueType sfnt version tag: 0x00010000, same classic
            // TrueType outline format Carlito's own weights use, distinct
            // from 'OTTO' CFF-flavored OpenType.
            assert_eq!(&bytes[0..4], &[0x00, 0x01, 0x00, 0x00], "TrueType sfnt tag");
        }
    }
}
