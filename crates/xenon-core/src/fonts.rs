//! The bundled, deterministic engine-only font(s) (SPEC-16 FONT-REQ-1's
//! own "engine-only bundled metric-compatible set — Carlito/Caladea-class
//! plus Noto coverage set"; `docs/decisions/font-intake-001-carlito.md`,
//! `docs/decisions/font-intake-002-carlito-weights.md`).
//!
//! **Deliberately narrow slice, stated plainly**: exactly one family is
//! bundled — Carlito, the Calibri-substitute half of FONT-REQ-1's own
//! named pair — now with all four of its own static weights (Regular/
//! Bold/Italic/BoldItalic). There is still no `FontSet` type, no
//! fingerprint (LR-REQ-26), no fsType licensing gate, no cmap union
//! index, no substitution-table lookup by an authored `a:latin`/`a:ea`/
//! `a:cs` typeface name (`xenon_layout::shape::resolve_font_bytes_stub`
//! stays unconditionally `None` — that is a *different*, still-open axis:
//! which font *family* to use for a given authored name, not which
//! *weight* of the one bundled family to use for a given run's own
//! resolved bold/italic) — every shape's text still uses this one family
//! regardless of what the source `.pptx` actually names, honestly, not
//! silently. See the intake notes' own "Not adopted this round" sections
//! for the full list of what SPEC-16's real FONT-A1 algorithm still
//! needs (Caladea, the Noto coverage set, the rest).
//!
//! [`carlito_face`] is the one weight-selection function: given a run's
//! own resolved bold/italic flags, it picks the matching real Carlito
//! weight file — no faux-bold stroke-dilation or faux-italic shear is
//! needed for this family anymore (`crate::render`/`xenon_raster` no
//! longer apply those transforms when a real matching weight was
//! selected; see [`carlito_face`]'s own doc comment).
//!
//! `include_bytes!` bakes the exact vendored bytes into the compiled
//! artifact — the same bytes on every build, verifiable against
//! `specs/assets.lock`'s own `bundled-font-carlito-*` SHA-256 pins.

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
}
