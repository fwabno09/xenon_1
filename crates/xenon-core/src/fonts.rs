//! The bundled, deterministic engine-only font(s) (SPEC-16 FONT-REQ-1's
//! own "engine-only bundled metric-compatible set — Carlito/Caladea-class
//! + Noto coverage set"; `docs/decisions/font-intake-001-carlito.md`).
//!
//! **Deliberately narrow first slice, stated plainly**: exactly one file
//! is bundled — Carlito Regular, the Calibri-substitute half of
//! FONT-REQ-1's own named pair. There is no `FontSet` type, no
//! fingerprint (LR-REQ-26), no fsType licensing gate, no cmap union
//! index, no style/weight matching, no substitution-table lookup by an
//! authored `a:latin`/`a:ea`/`a:cs` typeface name — every shape's text
//! uses this one font regardless of what the source `.pptx` actually
//! names, honestly, not silently. See the intake note's own
//! "Not adopted this round" section for the full list of what SPEC-16's
//! real FONT-A1 algorithm still needs.
//!
//! `include_bytes!` bakes the exact vendored bytes into the compiled
//! artifact — the same bytes on every build, verifiable against
//! `specs/assets.lock`'s own `bundled-font-carlito-regular` SHA-256 pin.

/// Carlito Regular — SPEC-16 FONT-REQ-1's bundled Calibri substitute.
/// Real OpenType/TrueType bytes, SIL OFL-1.1 licensed (`assets/fonts/
/// carlito/OFL.txt`, vendored alongside), suitable for
/// `xenon_layout::shape::RustybuzzShaper`/`xenon_raster::glyph` calls
/// exactly like any other font byte slice those seams already accept.
pub const CARLITO_REGULAR: &[u8] = include_bytes!("../assets/fonts/carlito/Carlito-Regular.ttf");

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
}
