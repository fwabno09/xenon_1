//! The bundled, deterministic engine-only font(s) (SPEC-16 FONT-REQ-1's
//! own "engine-only bundled metric-compatible set — Carlito/Caladea-class
//! plus Noto coverage set"; `docs/decisions/font-intake-001-carlito.md`,
//! `docs/decisions/font-intake-002-carlito-weights.md`,
//! `docs/decisions/font-intake-003-croscore-substitutes.md`,
//! `docs/decisions/font-intake-004-liberation-sans.md`).
//!
//! **Five families bundled, stated plainly**: Carlito (Calibri
//! substitute), Tinos (Times New Roman/Times substitute), Cousine
//! (Courier New/Courier substitute), Caladea (Cambria substitute), and
//! Liberation Sans (Arial/Helvetica substitute) — FONT-REQ-1's own named
//! Calibri pair, three more of the same Google-commissioned "Croscore"
//! metric-compatible set, and the Arial-metric family `font-intake-004`
//! added once Arimo's own variable-font-only upstream made it
//! unvendorable; each with all four of its own static weights
//! (Regular/Bold/Italic/BoldItalic).
//! [`FontFamily`], [`resolve_face`], and [`family_for_typeface`]
//! (`font-intake-003`) close the *selection* half of the
//! substitution-table gap this module doc comment has always named:
//! given an authored `a:latin`/`a:ea`/`a:cs` typeface name,
//! [`family_for_typeface`] resolves which of these six bundled families
//! it substitutes to — twenty-one names mapped across six families,
//! with anything else falling back to Carlito, honestly documented on
//! [`family_for_typeface`] itself, not silently. That function's own doc
//! comment carries the table. A second copy of the name list used to
//! stand here and was one arm behind reality twice over, so this is a
//! pointer now rather than a duplicate. The sixth family is DejaVu Sans
//! (`docs/decisions/font-intake-005-dejavu-sans.md`), which `Lucida Sans
//! Unicode`, `Arial Black` and `Verdana` have each moved to from
//! Liberation Sans on their own measurement.
//!
//! **Wired into rendering, as of `font-intake-003`'s own follow-up
//! landing**: `xenon_core::render`'s `run_font_bytes` and
//! `xenon_core::text`'s `resolve_shape_run_styles`/
//! `resolve_slide_run_styles` close the gap this module doc comment used
//! to describe here — each run's own authored `a:latin` typeface (or,
//! absent that, its shape's inherited theme major/minor font-scheme
//! slot) is resolved through [`family_for_typeface`] into a real
//! [`FontFamily`], threaded through `ResolvedRunStyle`, and rendered via
//! [`resolve_face`] (after an optional host-font lookup, off by default
//! per LR-REQ-24 — see [`host_face`]). A shape naming, say, `Times New
//! Roman` genuinely renders in Tinos today, not [`carlito_face`]
//! unconditionally. **Narrower, still-open remainder**:
//! `xenon_layout::shape::resolve_font_bytes_stub` — a separate,
//! lower-level seam in the `xenon-layout` crate, not on the call path
//! either function above uses — still stays unconditionally `None`;
//! nothing there resolves a typeface name to bytes on its own
//! (`font-intake-003`'s own "Consequences retired / still open" section
//! named this wiring as its immediate next step; this is that step,
//! landed). There is still no cmap union index, and still no Noto
//! coverage set or Arimo (Arial's own Croscore substitute is blocked on
//! an upstream variable-font-only publication this engine's font
//! pipeline cannot instance yet — see [`family_for_typeface`]'s own doc
//! comment and `font-intake-003`'s "Not adopted this round" section for
//! the full account).
//!
//! **[`FontSet`] (SPEC-04 §"FontSet and font resolution", LR-REQ-24..30;
//! SPEC-16's FONT-A1/"Resolution & fallback"/fsType matrices) — added,
//! deliberately partial, honestly scoped below.** [`FontSet::build`]
//! implements LR-REQ-24's precedence (embedded candidates first, the
//! four bundled Croscore families next, host candidates last and only
//! when explicitly requested), LR-REQ-25/LR-REQ-30's embedding-rights
//! gating ([`classify_fs_type`] — restricted (`0x0002`) faces are never
//! activated), and LR-REQ-26's ordered SHA-256 fingerprint
//! ([`FontSet::fingerprint`], ordered per FONT-A1 step 5: sorted-by-
//! content, so candidate *input* order never perturbs it even though
//! *resolution* order still does).
//!
//! **Round 2 (SPEC-04-r2) closes the "does not parse a face's own `OS/2`
//! table itself" half of the LR-REQ-25 gap the previous paragraph used to
//! name in full**: [`read_fs_type_from_font_bytes`] does real font-byte
//! parsing (`skrifa`/`read-fonts`, the same vetted stack `dep-intake-004`
//! already sanctioned, promoted from a dev-only to a real dependency of
//! this crate this round) to read a candidate's actual `OS/2.fsType`
//! field directly from its own bytes — under SEC-REQ-8's containment,
//! never panicking on adversarial/truncated/non-font bytes — and
//! [`FontCandidate::embedded_with_parsed_fs_type`] is the real
//! constructor a future `p:embeddedFont`-ingestion caller should use
//! instead of asserting a caller-supplied `fs_type`. The plain
//! `FontCandidate { fs_type, .. }` struct-literal path (used by this
//! module's own precedence/gating tests, and available to any caller
//! that already has bits from elsewhere) is unchanged and still valid —
//! this is an additive closing of the *byte-parsing* half of the gap,
//! not a narrowing of the existing gating contract. **Still open**: no
//! real `p:embeddedFont` ingestion call site exists yet anywhere in the
//! engine (nothing yet extracts embedded font parts from a `.pptx` and
//! hands their bytes to this module at all), so this closes the parsing
//! primitive, not the end-to-end pipeline; FONT-A1's own 32MB/face size
//! ceiling is likewise not enforced here yet, with no real ingestion
//! caller to enforce it in front of.
//!
//! [`FontSet::resolve`] implements three of LR-REQ-28's six resolution
//! steps (exact family match; fontmap substitution via the existing
//! [`family_for_typeface`]; last-resort fallback) reusing LR-REQ-27's
//! table-driven substitution directly — **explicitly not implemented**:
//! step 2 (alias table from a face's own `name`-table PostScript/full
//! names — needs real font-byte parsing this module still doesn't do),
//! step 4 (theme font slot — needs `xenon_core::theme`, out of this
//! slice's scope), step 5 (script-ranked fallback) and LR-REQ-29's
//! weighted ranking scorer in full (needs per-face cmap/script-coverage
//! data this module has no way to compute without real font parsing).
//! Host-font *discovery* itself (SPEC-16 "Host font discovery") is also
//! not implemented — [`FontSet::build`] only orders and gates whatever
//! host candidates a caller already discovered and hands in.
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
//! caladea,liberation-sans}-*` SHA-256 pins.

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

/// Liberation Sans Regular — the bundled Arial/Helvetica substitute
/// (`docs/decisions/font-intake-004-liberation-sans.md`). Real
/// OpenType/TrueType bytes, SIL OFL-1.1 licensed (`assets/fonts/
/// liberation-sans/OFL.txt`, vendored alongside), suitable for
/// `xenon_layout::shape::RustybuzzShaper`/`xenon_raster::glyph` calls
/// exactly like any other font byte slice those seams already accept.
///
/// **Why this family and not Arimo**, Arial's own Croscore pairing:
/// `google/fonts`' own `ofl/arimo/` directory ships only a variable font
/// (`Arimo[wght].ttf`), and this engine has no variable-font
/// axis-instancing anywhere — the blocker
/// `font-intake-003-croscore-substitutes.md` recorded, unchanged.
/// Liberation Sans is the same Steve Matteson / Ascender Arial-metric
/// design Arimo itself is derived from, and still ships four separate
/// static TTFs, so it clears that blocker without needing it solved.
///
/// **Metric-identical to Arial, measured, not assumed**: 2048 units per
/// em and `hhea` ascender 1854 / descender -434 / lineGap 67, the same
/// four numbers real Arial declares; summing per-character advances over
/// an all-ASCII-letters-and-digits pangram gives 89 693 design units for
/// both, against Carlito's 78 428 (12.6% narrow). Both halves are pinned
/// by this module's own tests
/// (`the_arial_substitute_carries_arials_own_vertical_metrics`,
/// `the_arial_substitute_is_advance_identical_to_arial_over_a_pangram`),
/// so a careless later re-pointing of the Arial arm fails loudly.
pub const LIBERATION_SANS_REGULAR: &[u8] =
    include_bytes!("../assets/fonts/liberation-sans/LiberationSans-Regular.ttf");

/// Liberation Sans Bold — same family/licence as
/// [`LIBERATION_SANS_REGULAR`], vendored
/// `docs/decisions/font-intake-004-liberation-sans.md`.
pub const LIBERATION_SANS_BOLD: &[u8] =
    include_bytes!("../assets/fonts/liberation-sans/LiberationSans-Bold.ttf");

/// Liberation Sans Italic — same family/licence as
/// [`LIBERATION_SANS_REGULAR`], vendored
/// `docs/decisions/font-intake-004-liberation-sans.md`.
pub const LIBERATION_SANS_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/liberation-sans/LiberationSans-Italic.ttf");

/// Liberation Sans Bold Italic — same family/licence as
/// [`LIBERATION_SANS_REGULAR`], vendored
/// `docs/decisions/font-intake-004-liberation-sans.md`.
pub const LIBERATION_SANS_BOLD_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/liberation-sans/LiberationSans-BoldItalic.ttf");

/// DejaVu Sans -- the Lucida Sans Unicode metric substitute, vendored
/// under the Bitstream Vera licence (the font's own `name` ID 13 carries
/// the full text; DejaVu's own changes are public domain).
pub const DEJAVU_SANS_REGULAR: &[u8] =
    include_bytes!("../assets/fonts/dejavu-sans/DejaVuSans.ttf");

/// DejaVu Sans Bold -- same family and licence as [`DEJAVU_SANS_REGULAR`].
pub const DEJAVU_SANS_BOLD: &[u8] =
    include_bytes!("../assets/fonts/dejavu-sans/DejaVuSans-Bold.ttf");

/// DejaVu Sans Oblique -- same family and licence as
/// [`DEJAVU_SANS_REGULAR`].
pub const DEJAVU_SANS_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/dejavu-sans/DejaVuSans-Oblique.ttf");

/// DejaVu Sans Bold Oblique -- same family and licence as
/// [`DEJAVU_SANS_REGULAR`].
pub const DEJAVU_SANS_BOLD_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/dejavu-sans/DejaVuSans-BoldOblique.ttf");

/// The bundled-*family* selection axis — which of the six bundled font
/// families ([`CARLITO_REGULAR`] et al., plus the three families
/// `docs/decisions/font-intake-003-croscore-substitutes.md` added, the
/// one `docs/decisions/font-intake-004-liberation-sans.md` added and the
/// one `docs/decisions/font-intake-005-dejavu-sans.md` added) a
/// run's own authored typeface name resolves to. This is a distinct axis
/// from [`carlito_face`]'s (and [`resolve_face`]'s own) *weight*-
/// selection axis: picking a family answers "which of Carlito/Tinos/
/// Cousine/Caladea/Liberation Sans/DejaVu Sans", picking a weight
/// (bold/italic)
/// answers "which of that one family's own four static files" —
/// orthogonal questions, both needed to fully resolve one run's own font
/// bytes.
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
    /// Arial/Helvetica substitute — see [`LIBERATION_SANS_REGULAR`].
    LiberationSans,
    /// Verdana and Arial Black's substitute -- see [`DEJAVU_SANS_REGULAR`].
    DejaVuSans,
    /// Lucida Sans Unicode's stand-in: [`DEJAVU_SANS_REGULAR`] set at Lucida's own advance widths, glyph by glyph (see [`lucida_metric_dejavu`]),
    /// in place of the uniform width ratio the family used to take. Lucida has no italic and no bold of its own: PowerPoint shears its regular
    /// for the slanted runs (by [`typeface_italic_correction`]'s 0.342, measured), so the italic combinations are this same face, and the bold
    /// ones are the unedited DejaVu files (its bold runs keep the regular face anyway).
    DejaVuSansLucida,
    /// Palatino Linotype's stand-in: [`TINOS_REGULAR`] and its three siblings set at the real face's own advance widths, glyph by glyph, in each of
    /// Palatino's four weights (see [`palatino_metric_tinos`]), in place of the uniform width ratio (`1.113` regular, `1.076` bold) it used to take.
    TinosPalatino,
    /// Cambria's stand-in: [`CALADEA_REGULAR`] and its three siblings set at Cambria's own advance widths (see [`cambria_metric_caladea`]), in place of
    /// the uniform ratio (`1.0395` regular, `1.0197` bold) it used to take.
    CaladeaCambria,
    /// Century Gothic's stand-in: [`LIBERATION_SANS_REGULAR`] and its three siblings set at the real face's own advance widths, glyph by glyph, in each of
    /// its four weights (see [`century_gothic_metric_liberation`]), in place of the uniform width ratio (`1.025`, both weights) it used to take.
    LiberationSansCenturyGothic,
}

/// Select the real bundled face for `family` matching a run's own
/// resolved `bold`/`italic` (`xenon_core::text::ResolvedRunStyle`,
/// `a:rPr@b`/`@i`) — the direct generalization of [`carlito_face`]
/// across all six bundled families (`docs/decisions/
/// font-intake-003-croscore-substitutes.md`, `docs/decisions/
/// font-intake-004-liberation-sans.md`, `docs/decisions/
/// font-intake-005-dejavu-sans.md`). Always exact, never a
/// fallback-within-the-match: every one of the six families now has
/// complete four-weight coverage (Carlito since `font-intake-002`,
/// Tinos/Cousine/Caladea since `font-intake-003`, Liberation Sans since
/// `font-intake-004`, DejaVu Sans since `font-intake-005`), the same
/// "always `Some` in effect" posture
/// [`carlito_face`]'s own doc comment already establishes for its own one
/// family.
///
/// `FontFamily::Carlito` delegates to [`carlito_face`] itself rather
/// than duplicating its match arms, so there remains exactly one source
/// of truth for Carlito's own selection; [`carlito_face`]'s own existing
/// callers and tests are unaffected by this function's existence. The
/// other four families are a plain 2x2 match against their own four
/// constants, mirroring [`carlito_face`]'s own structure exactly.
#[must_use]
pub fn resolve_face(family: FontFamily, bold: bool, italic: bool) -> &'static [u8] {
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
        FontFamily::LiberationSans => match (bold, italic) {
            (false, false) => LIBERATION_SANS_REGULAR,
            (true, false) => LIBERATION_SANS_BOLD,
            (false, true) => LIBERATION_SANS_ITALIC,
            (true, true) => LIBERATION_SANS_BOLD_ITALIC,
        },
        FontFamily::DejaVuSans => match (bold, italic) {
            (false, false) => DEJAVU_SANS_REGULAR,
            (true, false) => DEJAVU_SANS_BOLD,
            (false, true) => DEJAVU_SANS_ITALIC,
            (true, true) => DEJAVU_SANS_BOLD_ITALIC,
        },
        FontFamily::DejaVuSansLucida => match (bold, italic) {
            (false, false) | (false, true) => lucida_metric_dejavu(),
            (true, false) => DEJAVU_SANS_BOLD,
            (true, true) => DEJAVU_SANS_BOLD_ITALIC,
        },
        FontFamily::TinosPalatino => palatino_metric_tinos(bold, italic),
        FontFamily::CaladeaCambria => cambria_metric_caladea(bold, italic),
        FontFamily::LiberationSansCenturyGothic => century_gothic_metric_liberation(bold, italic),
    }
}

/// `font` (an sfnt) with the advance width of each `(glyph id, advance)` of `advances` written over the glyph's entry of its `hmtx` table,
/// the file otherwise untouched and the same length. `None` for bytes with no `hhea` / `hmtx` table to read (never a panic: REL-REQ-5).
/// A glyph id with no `hmtx` entry of its own (the trailing glyphs share the last advance) is skipped.
fn with_advances(font: &[u8], advances: &[(u16, u16)]) -> Option<Vec<u8>> {
    let be16 = |at: usize| -> Option<usize> {
        Some(usize::from(u16::from_be_bytes([
            *font.get(at)?,
            *font.get(at + 1)?,
        ])))
    };
    let be32 = |at: usize| -> Option<usize> {
        let b = font.get(at..at + 4)?;
        usize::try_from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok()
    };
    let table = |tag: &[u8; 4]| -> Option<usize> {
        for i in 0..be16(4)? {
            let entry = 12 + 16 * i;
            if font.get(entry..entry + 4)? == tag {
                return be32(entry + 8);
            }
        }
        None
    };
    let hhea = table(b"hhea")?;
    let hmtx = table(b"hmtx")?;
    let metrics = be16(hhea + 34)?;
    let mut out = font.to_vec();
    for &(glyph, advance) in advances {
        let glyph = usize::from(glyph);
        if glyph < metrics {
            let at = hmtx + 4 * glyph;
            out.get_mut(at..at + 2)?
                .copy_from_slice(&advance.to_be_bytes());
        }
    }
    Some(out)
}

/// DejaVu Sans Regular set at Lucida Sans Unicode's advance widths ([`crate::advance_tables::LUCIDA_ON_DEJAVU`]: every glyph the two faces
/// share by codepoint), built once. A uniform width ratio put a line's total width back and left each glyph in the wrong place, `e` and `a` 6%
/// too wide and `i`, `l` and `f` 8% too narrow, about 3 px of pen error at 24 px; with Lucida's own advances the pen lands where PowerPoint's
/// does, and every path that reads the font's advances (shaping, measuring, wrapping, the painter's pen walk) agrees without being told. The
/// outlines are still DejaVu's (`crate::outline_fit::LUCIDA_SANS_UNICODE` warps them onto Lucida's). Lucida has no italic: PowerPoint shears its
/// regular and keeps the advances, so the slanted runs are this face too ([`typeface_italic_correction`] has the lean). If an edit cannot be
/// made the unedited face is returned.
pub(crate) fn lucida_metric_dejavu() -> &'static [u8] {
    LUCIDA_FACE
        .get_or_init(|| {
            with_advances(DEJAVU_SANS_REGULAR, crate::advance_tables::LUCIDA_ON_DEJAVU)
                .unwrap_or_else(|| DEJAVU_SANS_REGULAR.to_vec())
        })
        .as_slice()
}

/// The four weights of a stand-in set at an authored face's advance widths, each built once: `bases[i]` with `tables[i]` written over its `hmtx`
/// (see [`with_advances`]), `i` = bold + 2 x italic. A face whose edit cannot be made is the unedited stand-in.
type DerivedFaces = [std::sync::OnceLock<Vec<u8>>; 4];

fn derived_face(
    cells: &'static DerivedFaces,
    bases: [&'static [u8]; 4],
    tables: [&'static [(u16, u16)]; 4],
    bold: bool,
    italic: bool,
) -> &'static [u8] {
    let i = usize::from(bold) + 2 * usize::from(italic);
    cells[i]
        .get_or_init(|| with_advances(bases[i], tables[i]).unwrap_or_else(|| bases[i].to_vec()))
        .as_slice()
}

/// Tinos set at Palatino Linotype's advance widths, one face per weight ([`crate::advance_tables`]: every glyph the real face shares by codepoint
/// with Tinos, from `pala.ttf`, `palab.ttf`, `palai.ttf` and `palabi.ttf`). Palatino is a wider, rounder design than Times (every lowercase letter
/// is 4 to 14% wider, `i` and `l` most), so the ratio it used to take, `1.113`, put the line's total width right and every glyph in the wrong
/// place; with its own advances the pen lands where PowerPoint's does. The outlines are still Tinos's.
pub(crate) fn palatino_metric_tinos(bold: bool, italic: bool) -> &'static [u8] {
    use crate::advance_tables::{
        PALATINO_BOLD_ITALIC_ON_TINOS_BOLD_ITALIC, PALATINO_BOLD_ON_TINOS_BOLD,
        PALATINO_ITALIC_ON_TINOS_ITALIC, PALATINO_ON_TINOS,
    };
    static FACES: DerivedFaces = [
        std::sync::OnceLock::new(),
        std::sync::OnceLock::new(),
        std::sync::OnceLock::new(),
        std::sync::OnceLock::new(),
    ];
    derived_face(
        &FACES,
        [TINOS_REGULAR, TINOS_BOLD, TINOS_ITALIC, TINOS_BOLD_ITALIC],
        [
            PALATINO_ON_TINOS,
            PALATINO_BOLD_ON_TINOS_BOLD,
            PALATINO_ITALIC_ON_TINOS_ITALIC,
            PALATINO_BOLD_ITALIC_ON_TINOS_BOLD_ITALIC,
        ],
        bold,
        italic,
    )
}

/// Caladea set at Cambria's advance widths, one face per weight (`cambria.ttc`, `cambriab.ttf`, `cambriai.ttf`, `cambriaz.ttf`, scaled to Caladea's
/// 1000 units per em). Caladea is Cambria's Croscore substitute and shares its vertical metrics almost exactly, which made the pairing look
/// metric-compatible; the advances are not: Cambria's digits are tabular (`0.5537` em each, Caladea's `1` is `0.3620`) and its round lowercase is up
/// to 10% wider, where `M` goes the other way. The ratio it used to take (`1.0395` regular, `1.0197` bold) fixed a line's total and no glyph in it.
pub(crate) fn cambria_metric_caladea(bold: bool, italic: bool) -> &'static [u8] {
    use crate::advance_tables::{
        CAMBRIA_BOLD_ITALIC_ON_CALADEA_BOLD_ITALIC, CAMBRIA_BOLD_ON_CALADEA_BOLD,
        CAMBRIA_ITALIC_ON_CALADEA_ITALIC, CAMBRIA_ON_CALADEA,
    };
    static FACES: DerivedFaces = [
        std::sync::OnceLock::new(),
        std::sync::OnceLock::new(),
        std::sync::OnceLock::new(),
        std::sync::OnceLock::new(),
    ];
    derived_face(
        &FACES,
        [
            CALADEA_REGULAR,
            CALADEA_BOLD,
            CALADEA_ITALIC,
            CALADEA_BOLD_ITALIC,
        ],
        [
            CAMBRIA_ON_CALADEA,
            CAMBRIA_BOLD_ON_CALADEA_BOLD,
            CAMBRIA_ITALIC_ON_CALADEA_ITALIC,
            CAMBRIA_BOLD_ITALIC_ON_CALADEA_BOLD_ITALIC,
        ],
        bold,
        italic,
    )
}

/// Liberation Sans set at Century Gothic's advance widths, one face per weight ([`crate::advance_tables`]: every glyph the real face shares by codepoint
/// with Liberation Sans, from `GOTHIC.TTF`, `GOTHICB.TTF`, `GOTHICI.TTF` and `GOTHICBI.TTF`). Century Gothic is a geometric design: its round letters
/// are wide (`m` 5.7% wider than Arial's in the bold, `o` and `e` wider in the regular) and its `i`, `l` and `t` narrow, the regular cut 6.6% wider than
/// Liberation Sans over a pangram and the bold 1.0%, so the single ratio it used to take (`1.025`) set the bold title of `poi_themes` slide 4 5% too wide
/// and its regular body 5% too narrow; with its own advances the pen lands where PowerPoint's does. The outlines are still Liberation Sans's.
pub(crate) fn century_gothic_metric_liberation(bold: bool, italic: bool) -> &'static [u8] {
    use crate::advance_tables::{
        CENTURY_GOTHIC_BOLD_ITALIC_ON_LIBERATION_SANS_BOLD_ITALIC,
        CENTURY_GOTHIC_BOLD_ON_LIBERATION_SANS_BOLD,
        CENTURY_GOTHIC_ITALIC_ON_LIBERATION_SANS_ITALIC, CENTURY_GOTHIC_ON_LIBERATION_SANS,
    };
    derived_face(
        &CENTURY_GOTHIC_FACES,
        [
            LIBERATION_SANS_REGULAR,
            LIBERATION_SANS_BOLD,
            LIBERATION_SANS_ITALIC,
            LIBERATION_SANS_BOLD_ITALIC,
        ],
        [
            CENTURY_GOTHIC_ON_LIBERATION_SANS,
            CENTURY_GOTHIC_BOLD_ON_LIBERATION_SANS_BOLD,
            CENTURY_GOTHIC_ITALIC_ON_LIBERATION_SANS_ITALIC,
            CENTURY_GOTHIC_BOLD_ITALIC_ON_LIBERATION_SANS_BOLD_ITALIC,
        ],
        bold,
        italic,
    )
}

/// [`century_gothic_metric_liberation`]'s storage: a module static so that [`is_century_gothic_metric_liberation`] can ask without building a face.
static CENTURY_GOTHIC_FACES: DerivedFaces = [
    std::sync::OnceLock::new(),
    std::sync::OnceLock::new(),
    std::sync::OnceLock::new(),
    std::sync::OnceLock::new(),
];

/// Whether `font_bytes` IS one of the four Century Gothic stand-ins (the very slice [`century_gothic_metric_liberation`] returned: the shaping seam is
/// handed it by address). A face that was never built is no run's face, so nothing is built to find out.
fn is_century_gothic_metric_liberation(font_bytes: &[u8]) -> bool {
    CENTURY_GOTHIC_FACES.iter().any(|cell| {
        cell.get().is_some_and(|face| {
            face.len() == font_bytes.len() && std::ptr::eq(face.as_ptr(), font_bytes.as_ptr())
        })
    })
}

/// [`lucida_metric_dejavu`]'s storage: a module static so that [`is_lucida_metric_dejavu`] can ask without building the face.
static LUCIDA_FACE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();

/// Whether `font_bytes` IS the Lucida stand-in (the very slice [`lucida_metric_dejavu`] returned: the shaping seam is handed it by address). A face
/// that was never built is no run's face, so nothing is built to find out.
pub(crate) fn is_lucida_metric_dejavu(font_bytes: &[u8]) -> bool {
    LUCIDA_FACE.get().is_some_and(|face| {
        face.len() == font_bytes.len() && std::ptr::eq(face.as_ptr(), font_bytes.as_ptr())
    })
}

/// What an authored `@typeface` attribute actually *is*.
///
/// ECMA-376 lets a run name a font in two different ways through the
/// same attribute. Most of the time the value is a family name
/// (`"Arial"`), but it may instead be a **symbolic reference to a theme
/// slot** -- `"+mn-lt"` for the theme's minor latin font, `"+mj-lt"` for
/// its major one (DrawingML's `a:fontRef`-style `+<slot>-<script>`
/// shorthand, which PowerPoint writes freely into `a:rPr/a:latin`). The
/// two are told apart by the leading `+`, which is not legal in a real
/// family name.
///
/// **This distinction is not cosmetic**: a reference handed to
/// [`family_for_typeface`] as if it were a name matches nothing and
/// lands on the generic default, so a deck whose body runs say
/// `"+mn-lt"` renders in the fallback family while a deck that leaves
/// `a:latin` out entirely -- meaning exactly the same thing -- renders
/// in its theme font. Both spellings are common, often in the same
/// slide. In this corpus `+mn-lt` is authored 4 067 times across 161
/// decks, 60 of those occurrences in slide parts themselves.
///
/// The script half of the token (`-lt`, `-ea`, `-cs`) is read but does
/// not select: [`crate::theme::FontScheme`] carries the latin slots
/// only, deliberately, so `+mn-ea` resolves to the same minor face
/// `+mn-lt` does. That is a narrower answer than PowerPoint's and is
/// the existing scope of this engine's font scheme, not a new
/// limitation introduced here.
///
/// An unrecognized `+`-prefixed value is reported as
/// [`TypefaceRef::UnknownReference`] rather than guessed at or passed
/// through as a name: REL-REQ-5's "never fabricate" applied to a token
/// whose meaning this engine does not know. Callers inherit instead,
/// which is what an absent `a:latin` already does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypefaceRef {
    /// A plain family name -- hand it to [`family_for_typeface`].
    Name,
    /// `+mj-*`: the theme's **major** slot (title faces).
    ThemeMajor,
    /// `+mn-*`: the theme's **minor** slot (body faces).
    ThemeMinor,
    /// Some other `+`-prefixed token. Not a name, and not a slot this
    /// engine knows; the caller should inherit rather than invent.
    UnknownReference,
}

/// Classify an authored `@typeface` value -- see [`TypefaceRef`] for why
/// this has to happen before [`family_for_typeface`] ever sees it.
/// Trimmed and ASCII-case-insensitive, matching `family_for_typeface`'s
/// own input handling so the two agree about what a value is. Never
/// panics.
#[must_use]
pub fn classify_typeface(typeface: &str) -> TypefaceRef {
    let t = typeface.trim_ascii();
    if !t.starts_with('+') {
        return TypefaceRef::Name;
    }
    let slot = t.get(1..).unwrap_or("");
    if slot.eq_ignore_ascii_case("mj-lt")
        || slot.eq_ignore_ascii_case("mj-ea")
        || slot.eq_ignore_ascii_case("mj-cs")
    {
        TypefaceRef::ThemeMajor
    } else if slot.eq_ignore_ascii_case("mn-lt")
        || slot.eq_ignore_ascii_case("mn-ea")
        || slot.eq_ignore_ascii_case("mn-cs")
    {
        TypefaceRef::ThemeMinor
    } else {
        TypefaceRef::UnknownReference
    }
}

/// Whether the **authored** font has no real bold face, so a bold run in
/// it is emboldened synthetically rather than set in a true bold design.
///
/// **Why this is about the authored font, not the substitute.** When a
/// deck asks for bold in a family that ships only one weight, PowerPoint
/// synthesizes the bold from that single face: the letters thicken
/// slightly and barely widen. If this engine answers the same request by
/// selecting a real bold file from its substitute family, it paints a
/// genuinely bolder, heavier design than the one the export shows --
/// right by the letter of `a:rPr@b`, wrong against the pixels. Matching
/// PowerPoint means reproducing the *weight availability* of the font the
/// deck named, not the weight availability of the face we happen to
/// bundle.
///
/// `Lucida Sans Unicode` is the one family in this corpus that this is
/// true of: Windows ships it as a single `l_10646.ttf` with no bold
/// companion. Measured across all 3 383 ground-truth points, keeping the
/// regular face for its bold runs is worth **-6.609 blur with 16 slides
/// changed and not one regression** -- `GeomLec1_s12` 16.007 -> 14.699,
/// `GeomLec1_s8` 11.326 -> 10.109, `GeomLec1_s4` 5.861 -> 5.106.
///
/// **And then nothing emboldens it -- which is measured, not an
/// oversight.** The obvious completion is to apply the faux-bold stroke
/// (`xenon_raster::render`'s own `FAUX_BOLD_WIDTH_RATIO`) on top of the
/// regular face, since PowerPoint plainly does thicken these runs:
/// `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide7's `Euclid`
/// is visibly heavier in both PowerPoint's own export and LibreOffice's
/// than it is here. It was tried, and every stroke width makes the
/// corpus worse. Over the 16 ground-truth points the change can reach,
/// against this engine's own unstroked rendering:
///
/// | stroke ratio | subset blur | delta |
/// |---|---|---|
/// | none (today) | `179.651` | — |
/// | `0.01` | `181.621` | `+1.97` |
/// | `0.02` | `184.213` | `+4.56` |
/// | `0.03` | `187.802` | `+8.15` |
/// | `0.05` | `195.479` | `+15.83` |
/// | `0.08` (the faux-bold constant) | `209.039` | `+29.39` |
///
/// The response is linear in the ratio and extrapolates through zero, so
/// there is no better width to find -- not one of the 16 improved at any
/// setting. The substitute's own regular face is already heavy enough,
/// relative to Lucida Sans Unicode at the same size, to stand in for
/// PowerPoint's synthesized weight; adding ink overshoots.
///
/// **That table was measured against Liberation Sans, and the
/// substitute family has since changed** -- `font-intake-005` moved this
/// arm to DejaVu Sans, which is the one condition the note above said
/// would invalidate it. Keeping the regular face was re-measured on the
/// new family and still wins by a wide margin -- over the 49 points
/// those three decks own, selecting real DejaVu Sans Bold instead costs
/// **+51.329 blur** (324.747 -> 376.075) across 16 changed slides, not
/// one of them improved -- so the rule itself stands; the faux-bold
/// sweep was NOT re-run, so those six rows describe a face this arm no
/// longer selects. Treat them as the reason the question was closed,
/// not as a current measurement, and re-sweep before reopening it.
///
/// Deliberately a named single entry rather than a guess: `Verdana`,
/// `Tahoma` and the Croscore families all ship real bolds, and claiming
/// otherwise would make their bold runs too light. A family this engine
/// has not measured is assumed to have a bold, which is the common case
/// and the safe default.
#[must_use]
pub fn authored_face_has_no_bold(typeface: &str) -> bool {
    typeface
        .trim_ascii()
        .eq_ignore_ascii_case("Lucida Sans Unicode")
}

/// How much wider the authored font is than the face this engine
/// substitutes for it, in Pct1000 (`100_000` = same width).
///
/// **Why this exists.** A substitute that is metric-identical needs
/// nothing, and four of this engine's five pairings are: measured over
/// every character of slide text in this corpus, Calibri/Carlito and
/// Courier New/Cousine are `1.00000` exactly, Arial/Liberation Sans and
/// Times New Roman/Tinos `0.99999`. None of those appears below.
/// **Cambria/Caladea is the exception and was assumed to be one of
/// them** -- it measures `1.0395`, with per-glyph ratios running from
/// `0.918` (`M`) to `1.530` (`1`, where Cambria's digits are tabular at
/// a uniform `0.5537` em and Caladea's are proportional). It has a row
/// below now. A substitute
/// that is merely *nearest* does not have that property, and the
/// difference is not cosmetic -- it is where lines break. A face 9%
/// narrow fits roughly one extra word per long line, so every line after
/// the first lands on different text, which is a whole-paragraph error
/// rather than a per-glyph one. Scaling the advances puts the line
/// breaks back where PowerPoint puts them.
///
/// **Where the numbers come from.** Each ratio is the authored font's
/// own total advance over the substitute's, summed over **every
/// character of slide text in this corpus** (190 447 characters, 154
/// distinct) weighted by how often each actually occurs, measured at
/// 64 px so per-glyph rounding is a small share of each advance. The
/// real fonts were read only to derive these two numbers; nothing is
/// copied, embedded or shipped, the same "measure once, record the
/// constant with its provenance" pattern
/// [`WINGDINGS3_RIGHT_TRIANGLE_CONTOURS`] already uses.
///
/// | authored | substitute | ratio |
/// |------------------------|-----------------------|----------|
/// | `Cambria` | Caladea | `1.0395` |
/// | `Cambria` **bold** | Caladea Bold | `1.0197` |
/// | `Lucida Sans Unicode` | DejaVu Sans | `0.9662` |
/// | `Verdana` | DejaVu Sans | `0.99975` |
/// | `Verdana` **bold** | DejaVu Sans Bold | `0.99184` |
/// | `Arial Black` | DejaVu Sans Bold | `1.0155` |
/// | `Garamond` | Tinos | `0.9527` |
/// | `Calibri Light` | Carlito | `0.9869` |
/// | `Arial Narrow` | Liberation Sans | `0.8202` |
/// | `Consolas` | Cousine | `0.9162` |
/// | `Century Gothic` | Liberation Sans | retired: its own advances, `FontFamily::LiberationSansCenturyGothic` (was `1.0251`) |
/// | `Tahoma` | Liberation Sans | `0.9968` |
/// | `Tahoma` **bold** | Liberation Sans Bold | `1.0583` |
/// | `Franklin Gothic Medium` | Carlito **Bold** | `1.0225` |
/// | `Franklin Gothic Book` | Carlito | `1.0289` |
/// | `Franklin Gothic Book` **bold** | Carlito Bold | `1.0032` |
///
/// **The ratio depends on the WEIGHT whenever the two faces differ in
/// it.** `Tahoma`'s bold is a genuinely wider cut than its regular where
/// Liberation Sans Bold is not, so its bold runs need MORE correction
/// (`1.0583`) than its regular ones (`0.9968`) -- which is why this is
/// keyed on weight and not on family alone. The key is not a one-way
/// refinement either: `Verdana`'s two numbers straddle `1.0` the other
/// way, `0.99975` regular against `0.99184` bold.
/// `Lucida Sans Unicode` needs only one number because
/// [`authored_face_has_no_bold`] keeps its bold runs on the regular
/// substitute face: both weights are therefore measured against
/// Liberation Sans Regular, and one ratio serves both.
///
/// **What this does not do.** It corrects the *width* of a line, not the
/// shape of a letter: the glyphs are still Liberation Sans, set at their
/// own natural widths with the extra space distributed between them.
/// That is the trade this engine is making deliberately -- a correct
/// line break with slightly loose tracking, over a wrong line break.
///
/// `Tahoma` was the deferral this table used to name. It now has an arm
/// in [`family_for_typeface`], so the ratio above really is measured
/// against the face that gets selected. Its two rows were measured at
/// 2048 px for the reason the note below gives — the regular cut's
/// correction is a third of one percent.
#[must_use]
pub fn typeface_width_scale_pct1000(typeface: &str, bold: bool, all_caps: bool) -> i32 {
    let t = typeface.trim_ascii();
    if t.eq_ignore_ascii_case("Cambria") {
        // **No uniform ratio any more.** It was `1.03954` regular and `1.01968` bold: right for a line's total and wrong for every glyph in it
        // (Cambria's digits are tabular, `0.5537` em each, where Caladea's `1` is `0.3620`; its round lowercase is wider throughout and `M` narrower).
        // The stand-in is now Caladea set at Cambria's own advances (`FontFamily::CaladeaCambria`), and a ratio on top of exact advances would
        // widen them a second time.
        100_000
    } else if t.eq_ignore_ascii_case("Lucida Sans Unicode") {
        // **No uniform ratio any more.** It was `96_620` for both weights (DejaVu Sans is slightly WIDER than Lucida Sans Unicode, so the
        // one row of this table that shrank): right for the line's total and wrong for every glyph in it, `e` and `a` 6% too wide, `i`, `l` and `f`
        // 8% too narrow, about 3 px of pen error at 24 px. The stand-in is now DejaVu Sans set at Lucida's own advances
        // (`FontFamily::DejaVuSansLucida`), and a ratio on top of exact advances would shrink them a second time. The weight question is the same
        // as before: `authored_face_has_no_bold` keeps Lucida's bold runs on the regular face.
        100_000
    } else if t.eq_ignore_ascii_case("Garamond") {
        // **A serif reaching a sans fallback is the defect here**, and
        // the ratio is secondary: `Garamond` landed on Carlito as an
        // unrecognized name, so a slide's serif body rendered in a
        // humanist sans. Tinos is the closest bundled face at 7.5% RMS
        // (against Caladea's 8.0% and Carlito's 9.8%) with cap height
        // 0.6548 em against Garamond's own 0.6396.
        //
        // **`Palatino Linotype` is the same shape of defect and now
        // takes the same arm, but only alongside two things a family
        // move cannot carry on its own.** The move was tried first,
        // alone, and cost **+2.750 blur** on
        // `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx`
        // slide3 -- a real measurement, and a correct rejection at the
        // time. What a bare family move cannot fix is that the serif
        // places its own first baseline from its own `OS/2`: every line
        // of that slide landed 4-5px low. Its row in
        // [`typeface_win_ascent_descent_ratios_pct1000`] closes that,
        // and the ratio below closes the width. With all three the
        // slide measures **16.748 -> 15.210**; that function's own
        // Palatino row carries the full ladder.
        //
        // **Its x-height is NOT close and cannot be made so.** Garamond's
        // is 0.3857 em, famously small; Tinos' is 0.4590 and Caladea's
        // 0.4670, so every bundled serif sets its lowercase about a fifth
        // too large whatever the advances do. A width ratio corrects the
        // line, not the colour of the text, and that limit is recorded
        // here rather than discovered later.
        95_274
    } else if t.eq_ignore_ascii_case("Palatino Linotype") {
        // **No uniform ratio any more.** It was `1.11338` regular and `1.07628` bold, measured on the title and the body of `poi_aascu...5864` slide 3
        // (PowerPoint sets the 32 pt title in 671 px of ink where Tinos set 594): right for a line's total and wrong for every glyph in it (Palatino's
        // lowercase is 4 to 14% wider than Times's, `i` and `l` most). The stand-in is now Tinos set at Palatino's own advances
        // (`FontFamily::TinosPalatino`), and a ratio on top of exact advances would widen them a second time.
        100_000
    } else if t.eq_ignore_ascii_case("Trebuchet MS") {
        // **The second arm whose nearer-looking candidate lost, and it
        // lost the same way `Segoe UI`'s did.** On the raw ratio
        // Liberation Sans is almost an identity -- `1.00563` of it,
        // against `1.10313` of Carlito -- and its x-height is nearer too
        // (`0.5283` em against Trebuchet's own `0.5229`, where Carlito is
        // `0.4775`). An A/B of exactly that arm is worth `-0.347` over
        // the four points this family reaches; the Carlito arm is worth
        // **`-0.784`**, more than twice as much, and it is the lower-
        // scatter pairing: `11.28%` RMS about the mean against Liberation
        // Sans' `19.28%`.
        //
        // That is the same reading Century Gothic's row already records
        // -- a single scalar corrects the mean, so the face whose
        // per-character error is tightest around that mean is the one
        // that benefits from being corrected at all.
        //
        // Measured over the slide text of both decks that reach this
        // family (`poi_2411-Performance_Up.pptx`, which names it in its
        // own `p:defaultTextStyle`, and `lo_sd_ooxtheme.pptx`, which
        // names it in a theme): `1.10313` regular, `1.12809` bold, over
        // 6,962 characters.
        //
        // **It was the `p:defaultTextStyle` font tier that made this
        // reachable at all.** Before that tier landed, this deck's body
        // runs took the theme's Arial and the name was never resolved,
        // so this row could not have been measured against anything.
        if bold {
            112_809
        } else {
            110_313
        }
    } else if t.eq_ignore_ascii_case("Segoe UI") {
        // **The one arm in this table whose nearer-looking candidate
        // lost.** `Segoe UI` is Microsoft's own UI face and has no free
        // metric clone; it already reached Carlito through the
        // unrecognized-name fallback, 8% narrow on every line it set.
        //
        // On the raw ratio Liberation Sans is the obvious home --
        // `0.98851` of it against `1.08297` of Carlito over the slide
        // text of all three decks that author `<a:latin
        // typeface="Segoe UI"/>`. **An A/B of exactly that arm costs
        // `+0.21` blur** (`poi_KEY02` 3.180 -> 3.392), and the
        // dispersion says why: Segoe UI's per-character scatter about
        // its own mean is `10.06%` RMS against Liberation Sans and
        // `6.63%` against Carlito. A single width ratio can only correct
        // the mean, so the face it is nearest ON AVERAGE is not
        // necessarily the face it is nearest on the characters that
        // actually get set.
        //
        // `1.07577`, measured over `poi_KEY02.pptx`'s own slide text --
        // the one measurement point this arm reaches, and the honest
        // scope for it. (A `hmtx`-only recomputation of the same scope
        // gives `1.07507` at `5.67%` RMS; the shipped figure is the
        // shaped one, which is what the renderer actually applies.)
        // Worth **-1.164 blur** there, 3.208 -> 2.044.
        //
        // **Regular weight only.** Segoe UI Bold against Carlito Bold
        // measures `1.13382` over the same three decks -- five points
        // away from this one -- so bold Segoe UI is currently
        // under-corrected. A weight-keyed second ratio is the obvious
        // next step and is deliberately not asserted here until it has
        // its own A/B, the same rule every other arm in this table was
        // held to.
        107_577
    } else if t.eq_ignore_ascii_case("Calibri Light") {
        // **A weight of Calibri, not a different family**, and it
        // already reached Carlito through the unrecognized-name fallback
        // -- 118 references across 62 of this corpus' files, the widest
        // reach of any unmapped name. What it never had was the residual:
        // Calibri Light is 1.3% narrower than Calibri, so Carlito (which
        // IS Calibri, to 1.00000) set it 1.3% wide on every line.
        //
        // `0.98687` over every character of slide text in this corpus,
        // at **1.14% RMS** -- the two faces differ by a nearly uniform
        // scale, which is what a weight of the same design should do.
        // Carlito has no light cut to select, so the glyphs stay Carlito
        // Regular's and only the advances are corrected; this does not
        // claim to reproduce the lighter stroke.
        98_687
    } else if t.eq_ignore_ascii_case("Arial Narrow") {
        // **The tightest pairing in this table**: `0.82016` with 0.04%
        // RMS residual, i.e. Arial Narrow really is Arial's own advances
        // flat-scaled, and Liberation Sans is Arial to 0.99999. See
        // `family_for_typeface`'s own note for why this name was
        // deliberately excluded until it was measured.
        //
        // One number for both weights: this corpus' sixteen references
        // are all regular, so the bold cut is unmeasured and is not
        // claimed -- applying the regular ratio to a bold run is the
        // smaller error than leaving it uncorrected.
        82_016
    } else if t.eq_ignore_ascii_case("Consolas") {
        // Monospaced against monospaced, so the ratio is exact by
        // construction and the RMS residual is **0.0000**: every glyph
        // in Consolas is 0.550 em and every glyph in Cousine is 0.600,
        // and `0.91619` is that quotient. Before this, Consolas reached
        // Carlito -- a proportional face -- so a code listing's columns
        // did not line up at all.
        91_619
    } else if t.eq_ignore_ascii_case("Century Gothic") {
        // **No uniform ratio any more.** It was `1.02506` for both weights, chosen as the smallest correction of the three sans faces (Liberation
        // Sans, against DejaVu Sans' `0.8890` and Carlito's `1.1053`, at 14.7% / 15.1% / 16.0% RMS advance error after the best scalar): right for a
        // line's total for the mix of text it was measured on and wrong for every glyph in it. The regular cut is `1.0661` of Liberation Sans over a
        // pangram and the bold `1.0099`, so `poi_themes.pptx` slide 4 set "Austin Theme" (bold italic) 5% wide and its regular body 5% narrow, where
        // LibreOffice, with the real face, matched PowerPoint. A re-derived scalar did not help either (`1.07622` over the slide text cost `+0.2598` over
        // the corpus, split down the middle: the best scalar depends on WHICH TEXT a slide sets). The stand-in is now Liberation Sans set at Century
        // Gothic's own advances (`FontFamily::LiberationSansCenturyGothic`), and a ratio on top of exact advances would distort them a second time.
        // Its verticals stay a near-tie with the other candidates (cap height 0.6880 em against Century Gothic's own 0.7183, x-height 0.5283 against
        // 0.5312, where Carlito is 0.6416 and 0.4775).
        100_000
    } else if t.eq_ignore_ascii_case("Franklin Gothic Medium") {
        // **One number, because this name always lands in the bold
        // face.** `"Medium"` is one of [`typeface_is_heavy`]'s own
        // trailing weight words, so a run naming this family selects
        // Carlito Bold whatever its `a:rPr@b` says -- exactly the
        // situation `Arial Black` is in, and measured the same way.
        //
        // `poi_themes.pptx` slide9 is the fixture: its "Trek" theme
        // (`theme5`) names Franklin Gothic Medium as the major latin,
        // and PowerPoint's own export sets "SECTION HEADER IN THE TRECK
        // THEME" in 814px of ink.
        //
        // **Measured on the text as SET, not as authored**, and that is
        // what moved this row. `a:rPr@cap="all"` is in force on both
        // titles that reach this family, so the glyphs actually measured
        // are capitals -- and Franklin Gothic sets capitals relatively
        // wider against Carlito Bold than it sets lower case. Reading
        // the `<a:t>` text without resolving `@cap` measures a string
        // this engine never paints.
        //
        // Every corpus run that resolves to this family, size-weighted:
        // `poi_themes` slide9's title at 36pt (`1.04721` as set),
        // slide8's at 36pt (`1.05676`), and
        // `poi_aascu...id=5864.pptx` slide11's 24pt body sentence, which
        // authors no `@cap` and wants `1.02868`. That is `1.04283`
        // together; the same three runs taken as authored give `1.03402`
        // and the figure this row carried before was `1.02248`.
        //
        // **One scalar cannot serve both cases, and the cost is
        // recorded rather than hidden.** The A/B of this change is
        // `-0.469` on slide9 and `-0.206` on slide8 against `+0.116` on
        // the mixed-case `poi_aascu...s11`, i.e. `-0.558` over the
        // corpus. The capitalised runs dominate because they are larger
        // and there are two of them, which is exactly what the
        // size-weighting says.
        //
        // **One scalar could not serve both cases, and now it does not
        // have to.** The three runs disagree along one axis and only
        // one: the two capitalised titles want `1.04721` and `1.05676`,
        // the mixed-case sentence `1.02868`. That is not noise -- a
        // capital and a lower-case letter are different glyphs, and
        // Franklin Gothic's differ from Carlito Bold's by different
        // amounts -- so the ratio is keyed on which of them a run
        // actually sets.
        //
        // Measured by sweeping this one row against the three points it
        // reaches, every other row held fixed:
        //
        // | ratio     | s11 (mixed) | themes s8 (caps) | themes s9 (caps) |
        // |-----------|-------------|------------------|------------------|
        // | `1.02975` | **3.294**   | 1.953            | 2.368            |
        // | `1.04283` | 3.675       | 1.789            | 1.831            |
        // | `1.05260` | 3.892       | **1.579**        | **1.623**        |
        //
        // Each case's own best is its own measured number, and taking
        // both is worth `-0.799` against the single blended one.
        //
        // **Keyed on the text as SET, not on `@cap`**, which is the more
        // general statement of the same thing: a run typed in capitals
        // sets the same glyphs as one capitalised by `a:rPr@cap="all"`,
        // and wants the same correction. See
        // [`crate::text::text_is_all_caps`].
        //
        // **Three runs, two numbers, and that is stated rather than
        // dressed up.** The caps figure has two independent runs behind
        // it that agree to within 1%; the mixed-case one has a single
        // run. A fourth run of either kind is the thing that would test
        // this split rather than confirm it.
        //
        // **What this does NOT fix.** slide9's title is still the
        // dominant share of its own blur against LibreOffice's for the
        // same band: LibreOffice can open the real Franklin Gothic
        // Medium installed on this machine, and a width ratio corrects
        // the line, never the letterforms.
        if all_caps {
            105_260
        } else {
            102_975
        }
    } else if t.eq_ignore_ascii_case("Franklin Gothic Book") {
        // A separate family name from `Medium`, not a weight of it, and
        // not heavy -- so this one really does take two numbers. The
        // bold ratio is near 1.0000 and still recorded rather than
        // dropped: Carlito Bold happens to be almost exactly as wide as
        // Franklin Gothic Book, and a reader needs to see that it was
        // measured rather than assumed.
        if bold {
            100_317
        } else {
            102_888
        }
    } else if t.eq_ignore_ascii_case("Arial Black") {
        // Always set in the bold substitute (`typeface_is_heavy`), so
        // one ratio covers it whatever `@b` the run authors.
        //
        // **Measured from the export's own rendered width, because an
        // advance-only measurement misleads here.** Summing `hmtx`
        // advances over this corpus' Arial Black text says `0.96674` of
        // DejaVu Sans Bold -- i.e. narrower -- and rendering at that
        // ratio is `+0.651` WORSE than the Liberation Sans arm it
        // replaces, because `poi_themes` slide10's title stops wrapping
        // and sets "TRADE SHOW" on one line where PowerPoint sets two.
        // The export disagrees with the advance sum: PowerPoint paints
        // "TRADE" in 327px where DejaVu Sans Bold's own uncorrected
        // advances paint 322. Kerning is the difference the `hmtx` sum
        // cannot see, and the rendered width is the thing being matched.
        //
        // `327/322` = **`1.0155`**, which is what this row carries.
        //
        // The blur optimum over the 31 points these six decks cover sits
        // a little above it, at about `1.02` (`-1.832` against this
        // row's `-1.719`). That `0.11` is not chased: it is a sweep
        // minimum over five slides, not a measurement of anything, and
        // this table's numbers are measurements.
        101_553
    } else if t.eq_ignore_ascii_case("Tahoma") {
        if bold {
            105_829
        } else {
            99_678
        }
    } else if t.eq_ignore_ascii_case("Verdana") {
        // Both weights measured over this corpus' own Verdana text, and
        // both land within `1%` of no correction at all -- which is the
        // point of the pairing rather than an accident of it. They are
        // kept rather than rounded to `100_000`: they are what was
        // measured, and a reader should see how close the pairing is.
        if bold {
            99_184
        } else {
            99_975
        }
    } else {
        100_000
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
/// | Typeface name       | Resolves to                       |
/// |----------------------|------------------------------------|
/// | `Calibri`            | [`FontFamily::Carlito`]           |
/// | `Calibri Light`      | [`FontFamily::Carlito`]           |
/// | `Franklin Gothic Medium` | [`FontFamily::Carlito`]       |
/// | `Franklin Gothic Book`   | [`FontFamily::Carlito`]       |
/// | `Segoe UI`           | [`FontFamily::Carlito`]           |
/// | `Trebuchet MS`       | [`FontFamily::Carlito`]           |
/// | `Times New Roman`    | [`FontFamily::Tinos`]             |
/// | `Times`              | [`FontFamily::Tinos`]             |
/// | `Garamond`           | [`FontFamily::Tinos`]             |
/// | `Courier New`        | [`FontFamily::Cousine`]           |
/// | `Courier`            | [`FontFamily::Cousine`]           |
/// | `Consolas`           | [`FontFamily::Cousine`]           |
/// | `Cambria`            | [`FontFamily::Caladea`]           |
/// | `Arial`              | [`FontFamily::LiberationSans`]    |
/// | `Helvetica`          | [`FontFamily::LiberationSans`]    |
/// | `Tahoma`             | [`FontFamily::LiberationSans`]    |
/// | `Century Gothic`     | [`FontFamily::LiberationSansCenturyGothic`] |
/// | `Arial Narrow`       | [`FontFamily::LiberationSans`]    |
/// | `Lucida Sans Unicode`| [`FontFamily::DejaVuSans`]        |
/// | `Verdana`            | [`FontFamily::DejaVuSans`]        |
/// | `Arial Black`        | [`FontFamily::DejaVuSans`]        |
///
/// The Franklin Gothic, `Segoe UI` and `Trebuchet MS` rows resolve to the
/// same family the fallback would have given them, and are named anyway
/// for the reason the code says: a ratio in
/// [`typeface_width_scale_pct1000`] has to be measured against the face
/// that is actually selected, so the name has to resolve before the ratio
/// can mean anything.
///
/// Anything else — empty, whitespace-only, `"Papyrus"`, any other
/// unrecognized name — falls back to [`FontFamily::Carlito`], this
/// engine's existing default family. This function never panics and
/// never returns an error: REL-REQ-5's "never fabricate, never crash on
/// adversarial input" posture applied directly to typeface lookup.
///
/// **`"Arial"` was a deliberate, named *fallback* until
/// `font-intake-004`, and is now a real mapping.** The blocker that kept
/// it a fallback was specific and remains true: Arimo, Arial's own
/// Croscore substitute, ships upstream only as a variable font
/// (`Arimo[wght].ttf`), with no static per-weight file to vendor, and
/// this engine has no variable-font axis-instancing support at all.
/// `font-intake-004` does not solve that — it routes around it, by
/// bundling Liberation Sans, the same Arial-metric Matteson/Ascender
/// design Arimo itself derives from, which still publishes four static
/// TTFs. The variable-font gap is still open; an `Arimo` arm still must
/// not be added before it is closed.
///
/// **`"Verdana"` was the first arm chosen for nearness rather than
/// identity, and the nearest face turned out to be a different one.** It
/// pointed at Liberation Sans from `font-intake-004` until this change,
/// on a reading that was true as far as it went: in PowerPoint's own
/// 96-DPI export of
/// `poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx` slide 6 -- whose
/// theme (`theme3`, "Aspect") names Verdana and whose chart authors no
/// face of its own -- `Asian American` is 102px of ink against Verdana's
/// own 102.2px at 10pt, where Liberation Sans sets it 92.3px (10%
/// narrow) and Carlito 83.1px (19% narrow). Of the five families bundled
/// then that really was the closest, and the arm was worth -2.357 blur.
///
/// What that reading could not weigh is the sixth: Verdana is a
/// Bitstream-Vera-shaped design and DejaVu Sans, bundled since
/// `font-intake-005`, descends from Bitstream Vera. Against it the
/// advance ratio is `0.99975` regular and `0.99184` bold, against
/// Liberation Sans' `1.10966` and `1.16441`; the cap height is `0.7290`
/// em against Verdana's own `0.7271`, where Liberation Sans has `0.6880`;
/// the mean filled glyph area is within `2.3%`/`1.8%`, against
/// `11.9%`/`34.9%`. The arm itself carries why a near-`1.0` pairing is
/// not merely tidier -- a large width correction is applied by stretching
/// the glyph outline, so it thickens stems along with advances.
/// **Measured over all 3 383 ground-truth points**: 7 changed, 6
/// improved, aggregate blur -6.036, largest single move `cooper__s6`
/// 7.654 -> 4.034, largest regression +0.099.
///
/// **`"Lucida Sans Unicode"` was the first arm to leave Liberation
/// Sans**, and `font-intake-005` is why. It sat there from
/// `font-intake-004` until that change, on the same "nearest bundled
/// face, measured, no claim of metric identity" footing `"Verdana"`
/// stood on then -- and the paragraph that used to stand here named the
/// way out: *"Closing it needs either a Lucida-metric face (no free one
/// is known) or deliberate per-family advance compensation."* Both were
/// then tried. The compensation went in first, as this family's row in
/// [`typeface_width_scale_pct1000`]; the face turned out to exist after
/// all, and is DejaVu Sans.
///
/// **A scalar could not have closed it, and that is the point.** A
/// single per-family number corrects a line's total width, never the
/// shape of a letter, so it is only ever right on average. Measured
/// over every character of the three decks in this corpus that author
/// Lucida Sans Unicode (12 762 characters, 86 distinct,
/// frequency-weighted), the best possible scalar still leaves
/// **11.2% RMS per-character advance error** against Liberation Sans --
/// `J` alone is 76% off -- and the surviving line-break disagreements
/// were exactly where the error concentrated. Against DejaVu Sans the
/// same arithmetic leaves **5.7%**, and the vertical proportions, which
/// no width scalar touches at all, come into agreement as well: cap
/// height 0.7290 em against Lucida's own 0.7227 where Liberation Sans
/// is 0.6880 (4.8% short), `l` ascender 0.7598 against 0.7710 where
/// Liberation Sans is 0.7246 (6.0% short).
///
/// **Measured over all 3 383 ground-truth points.** See
/// `docs/decisions/font-intake-005-dejavu-sans.md` for the table; the
/// 49 points those three decks own improve in aggregate by `-29.125`
/// blur with 21 slides better, 2 marginally worse and no slide newly
/// behind LibreOffice, and the wrap on
/// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide 34
/// lands line-for-line on PowerPoint's own for the first time.
///
/// **DejaVu Sans is still not a Lucida clone**, and this arm claims no
/// more than the one it replaces: 5.7% RMS is a smaller error, not a
/// correct one. It is also the first bundled family chosen for being
/// the nearest match rather than an exact one by design, so its
/// residual scalar in [`typeface_width_scale_pct1000`] stays, at
/// `0.96620` -- DejaVu Sans is slightly WIDE where Liberation Sans was
/// narrow, which is why the correction changed sign.
///
/// **`"Tahoma"` is advance-identical to Liberation Sans and 8.9% off
/// Carlito**, so it moves to the family it actually matches. Over every
/// character of slide text in this corpus Tahoma measures `0.9968` of
/// Liberation Sans Regular — nearer to it than any of the three
/// names that have since left this family for DejaVu Sans, and close
/// enough that the residual would
/// be arguable if the alternative were not `1.0894` of the Carlito it
/// reached as an unknown family. Its **bold** is a genuinely wider cut
/// (`1.0583` of Liberation Sans Bold), so the two weights take different
/// ratios in [`typeface_width_scale_pct1000`], as `Franklin Gothic
/// Book`'s do.
///
/// This arm was deliberately deferred when `Verdana`'s went in, with the
/// note that a ratio measured against Liberation Sans would be the wrong
/// correction while the family still resolved to Carlito. That is what
/// this change settles: the family first, then the residual.
///
/// `Tahoma`'s own narrower sibling is not claimed — there is no
/// `Tahoma Narrow`, and `Verdana`/`Segoe UI` keep their own arms or
/// their own absence.
///
/// **`"Arial Black"` is an Arial by name and a BLACK weight by design,
/// and the weight is what picks its substitute.** It reached the generic
/// Carlito default until `font-intake-004`, which was the wrong family
/// twice over -- a Calibri-metric face standing in for an Arial-metric
/// one, and a regular design standing in for a heavy one -- and that
/// change put it on Liberation Sans Bold, which fixed the first half
/// only. [`typeface_is_heavy`] already selected the bold weight, so what
/// stayed wrong was how much ink that weight puts down: measured as mean
/// filled glyph area, Arial Black is `1.469x` Liberation Sans Bold and
/// `1.135x` DejaVu Sans Bold, the heaviest face bundled. The arm itself
/// carries the fixture and the figures; see
/// [`typeface_width_scale_pct1000`] for the residual.
///
/// This is an exact arm, not a prefix one: `Arial Narrow` is a
/// genuinely narrower design and is still deliberately unmapped.
///
/// **The match stays exact, not prefix.** `Lucida Sans`, `Lucida
/// Grande` and `Lucida Console` are different designs -- the last of
/// them monospaced -- and none is claimed by this arm; they continue to
/// reach the generic default.
///
/// **`"Helvetica"` maps there too, by this function's own existing
/// convention rather than as a new kind of guess.** The two arms above
/// it already pair a Microsoft name with the older name whose metrics it
/// was built to match — `Times New Roman`/`Times` to one family,
/// `Courier New`/`Courier` to another — and Arial/Helvetica is exactly
/// that same relationship: Arial was designed to Helvetica's own advance
/// widths, which is why PDF's core-14 and PostScript interpreters have
/// always substituted the two for each other. Mapping only `Arial` and
/// leaving `Helvetica` on Carlito would make this function inconsistent
/// with itself. **Worth stating plainly: this arm moves no pixel of the
/// current corpus, measured.** `Helvetica` is named somewhere on the
/// layout/master/theme chain of 6 of the 3 383 ground-truth measurement
/// points, in none of their own slide parts (`Arial`, by contrast, is in
/// 99 slide parts and reachable on 560 points), and none of those 6
/// renders changed in `font-intake-004`'s own full-corpus A/B. So it is
/// a consistency choice backed by the table's own precedent, not a
/// measured improvement, and it is reported as such.
///
/// **This is a flat, exact-name match only** — not fuzzy, not a prefix
/// match, not a CSS-font-stack-aware fallback chain (`"Arial, Helvetica,
/// sans-serif"` is not parsed as a list; the whole string either exactly
/// matches one of the eight names above, post-trim and case-fold, or it
/// falls back whole). `"Helvetica Neue"` therefore does **not** reach the Liberation Sans
/// arm, and deliberately so: it is a separate design with its own
/// advance widths, so routing it to an Arial-metric face would be a
/// different and unmeasured claim.
///
/// **`"Arial Narrow"` stood beside it on exactly that reasoning and has
/// since been measured.** It is not a separate design at all in the
/// sense that mattered: over every character of slide text in this
/// corpus it is Arial's own advances scaled by a flat `0.82016`, with
/// **0.04% RMS residual** -- the tightest pairing in this table by two
/// orders of magnitude, tighter than several of the "metric-identical"
/// ones are against their own partners. Its cap height (0.7158 em) and
/// x-height (0.5186) sit within 4% and 2% of Liberation Sans'. So it
/// gets an exact arm of its own and a ratio, and the prefix rule is
/// unchanged -- `Arial Narrow` is still matched whole, never as a prefix
/// of `Arial`.
/// A real, honestly-scoped narrower-than-ideal behavior, the same
/// posture every other narrow-first-slice function in this codebase
/// already documents about itself; widen it deliberately, in its own
/// decision doc, not incidentally.
/// The **authored** face's own `(OS/2.usWinAscent, usWinDescent)` as
/// Pct1000 of its em, for the families where that pair differs from the
/// substitute's -- the vertical sibling of
/// [`typeface_width_scale_pct1000`], and measured the same way: the real
/// font on a Windows machine is read ONCE to derive two integers, which
/// are recorded here with their provenance. Nothing is copied, embedded
/// or shipped.
///
/// **Why the authored pair and not the substitute's.** PowerPoint lays a
/// shape's first baseline out with the metrics of the font the deck
/// names, because on the machine that produced the ground truth that
/// font is installed. This engine substitutes a different file, and
/// `crate::text::line_box_ascent_descent_ratios_pct1000` then
/// renormalises *that* file's pair onto the 1.2em line box -- so a
/// family whose own ascent:descent ratio differs from its substitute's
/// puts the whole text block at the wrong height, by a constant that
/// scales with the font size and with nothing else.
///
/// | authored | raw A / D | line-box ascent | the substitute's | worth |
/// |-----------------------|---------------------|-----------|-----------------------|---------|
/// | `Lucida Sans Unicode` | `1.09668`/`0.43994` | `0.85644` | DejaVu Sans `0.95688` | `-41.240` |
/// | `Verdana` | `1.00537`/`0.20996` | `0.99269` | DejaVu Sans `0.95688` | `-0.516` |
/// | `Arial Black` | `1.10059`/`0.30957` | `0.93657` | DejaVu Sans `0.95688` | `-0.071` |
/// | `Calibri` | `0.95215`/`0.26855` | `0.93600` | Carlito `0.95215` | `-10.94`, with the exact snap |
/// | `Cambria` | `0.95020`/`0.22217` | `0.97259` | Caladea `1.05000` | `-3.137`, 5 slides, none worse |
///
/// **`Cambria`**: Caladea's own extent is 1.3em, so as the selected face it keeps
/// its raw `1.05` ascent -- `0.0774em` (5.6 px at 54 pt) below where PowerPoint
/// puts a Cambria line, whose box in the export is exactly `1.2 x` the size
/// (`lo_sd_tdf114848` slide 1: 64.8 pt lines at 54 pt). The authored pair is
/// renormalised onto that box like Calibri's. `lo_sd_tdf114848` slide 1
/// `8.844 -> 6.369`; the other 3 378 points are byte-identical.
///
/// **The fixture.** `Test_Examples/pptx/poi_aascu.org_workarea_
/// downloadasset.aspx_id=5864.pptx` slide34 is a `spAutoFit` text box
/// whose theme names Lucida Sans Unicode and whose first paragraph sets
/// 40pt. Against this deck's own PowerPoint export all ten of its text
/// rows sit 4-6px below PowerPoint's while the line-to-line pitch is
/// already exact to the pixel -- a constant block offset, which is the
/// signature of a first-baseline term and not of a spacing one.
/// `1.09668 x 1.2 / 1.53662 = 0.85644em` is `0.10044em` below DejaVu
/// Sans' own `0.95688em`, and `0.10044em` at 40pt is `5.4px`.
///
/// **Measured over all 3 383 ground-truth points**: 23 changed, 23
/// improved, **aggregate blur -41.240, no regression at all**. The
/// largest moves are `GeomLec1_s13` 13.080 -> 7.820, `GeomLec1_s7`
/// 13.560 -> 9.236 and `GeomLec1_s12` 11.297 -> 7.024; the fixture
/// itself goes 18.492 -> 16.476, which also takes it past LibreOffice's
/// 18.077 on that point.
///
/// **This pair is renormalised onto the 1.2em box unconditionally, and
/// the substitute's is not** -- `crate::text::
/// line_box_ascent_descent_ratios_pct1000` keeps a SELECTED face's raw
/// pair when its own extent already reaches 1.2em, and that asymmetry
/// is load-bearing in both directions. Removing it on the substitute
/// side was measured at **+44.51 blur** (that function's own doc
/// comment has the figures); keeping it on the authored side was
/// measured here, at **+57.64**, because Lucida's own extent is
/// `1.53662em` and the raw `1.09668` ascent it would then keep is
/// `0.14em` BELOW PowerPoint's own placement rather than above it.
///
/// **The asymmetry bites exactly where a metric-identical pairing does not
/// fit the renormalised box, and `Calibri`/Carlito is that case -- it now has
/// a row.** The two faces read `1950`/`550` at 2048 upem on BOTH sides, yet
/// Carlito's own extent is `1.2207em`, so the substitute keeps `0.95215`
/// while the authored pair is renormalised to `0.93600`. For a long time that
/// was the reason this function must not have a Calibri row: with the
/// baseline snapped by a sixth-of-a-pixel bias the row moved the ~2 500
/// Carlito slides of this corpus the wrong way (`+30.6` over a 664-slide
/// subset). **PowerPoint's own pixels say `0.93600` is the real value.** On
/// controlled decks exported through PowerPoint (`tools/ppt-calibration`) a
/// Calibri line's first baseline is `round(Y0) + round(0.936 em)` at all 14
/// sizes measured, and `0.95215` is 0.4 px too low at 24 px; the bias was
/// absorbing exactly that. The two have to change together -- on that subset
/// the bias rule scored `-21.18`, the exact snap alone `+46.31`, the row
/// alone `+9.42` against the unfitted baseline (`+30.6` against the bias),
/// and both together `-28.71` -- and over all 3 383 points the pair is
/// `-10.94`, 146 slides better and 63 worse. The slides that got worse
/// are the ones this engine mis-places for other reasons (`a:lnSpc` under
/// 100%, exact-point spacing, autofit); see `docs/PROGRESS.md`.
/// `Arial`/Liberation Sans, `Times New Roman`/Tinos and `Courier New`/
/// Cousine are identical on both sides AND below 1.2em, so they are
/// true no-ops -- and get no row, on the same "a row is a
/// measurement, not a tidy-up" rule.
///
/// **The other three nearest-match families were each A/B'd on their
/// own, and two of the three are not here.** All of them differ from
/// their substitutes by a third of Lucida's offset or less, which is why
/// Lucida is the one that showed up as a visible block shift and the one
/// measured first; the rest had to be measured one at a time, because
/// nothing about the size of the offset predicts its sign in blur.
///
/// * `Verdana`, `+0.03581em`: **`-0.516`** over 4 points, no regression.
///   Almost all of it is `poi_aascu...id=5864` slide18, 2.101 -> 1.588.
/// * `Arial Black`, `-0.02031em`: **`-0.071`** over 2 points.
///   `poi_themes` slide10 -0.105 against `poi_placeholder-layout-color`
///   +0.034 -- a real gain, and an honestly mixed one.
/// * `Segoe UI`, `+0.02142em`: **`+0.149`, so no row.** The whole of it
///   is `poi_KEY02.pptx`, whose 54pt title this engine already places
///   within a pixel of PowerPoint's; what that slide is actually short
///   of is Carlito's cap height (`0.6406em` against Segoe UI's own
///   `0.6992em`), which a vertical-metric row cannot reach and a
///   baseline shift only makes worse.
/// * `Tahoma`, `+0.02228em`: **`-0.009`, and no row either.** Two points
///   move, `poi_alterman_security` slide10 -0.014 against
///   `lo_sd_bnc870233_1` +0.005. That is a gain by arithmetic and not a
///   measurement of anything: it does not distinguish the row from no
///   row, and a row is a claim about what PowerPoint did. Recorded so
///   the question is not re-opened as if it were untested.
/// REQ: SPEC-16 FONT-REQ-1 (typeface substitution)
#[must_use]
pub fn typeface_win_ascent_descent_ratios_pct1000(typeface: &str) -> Option<(i64, i64)> {
    let t = typeface.trim_ascii();
    if t.eq_ignore_ascii_case("Calibri") || t.eq_ignore_ascii_case("Calibri Light") {
        // `1950/2048` and `550/2048`, read from `calibri.ttf`, `calibrib.ttf`,
        // `calibril.ttf` and `calibrii.ttf`, which all carry the identical pair.
        Some((95_215, 26_855))
    } else if t.eq_ignore_ascii_case("Cambria") {
        // `1946/2048` and `455/2048`, read from `cambria.ttc`'s Cambria face,
        // `cambriab.ttf`, `cambriai.ttf` and `cambriaz.ttf`, which all carry
        // the identical pair (`Cambria Math` in the same collection is a
        // different family and is not matched).
        Some((95_020, 22_217))
    } else if t.eq_ignore_ascii_case("Lucida Sans Unicode") {
        // `2246/2048` and `901/2048`, read from `l_10646.ttf`'s `OS/2`.
        Some((109_668, 43_994))
    } else if t.eq_ignore_ascii_case("Verdana") {
        // `2059/2048` and `430/2048`, from `verdana.ttf`.
        Some((100_537, 20_996))
    } else if t.eq_ignore_ascii_case("Arial Black") {
        // `2254/2048` and `634/2048`, from `ariblk.ttf`.
        Some((110_059, 30_957))
    } else if t.eq_ignore_ascii_case("Palatino Linotype") {
        // `2150/2048` and `613/2048`, read from `pala.ttf`. `palab.ttf`
        // reads the identical pair, so one row covers both weights.
        //
        // **This row is what makes a serif substitution pay at all**,
        // and it is the clearest case in this table of a row carrying a
        // family rather than trimming one. Palatino's own extent is
        // `1.34912em`, so the renormalising arm puts its ascent at
        // `1.04980 / 1.34912 * 1.2 = 0.93365em`. On
        // `poi_aascu...id=5864` slide3 that is `39.84px` of the 32pt
        // title's own em below a text top at `20.8px`, i.e. a baseline
        // at `60.6`; PowerPoint's own export draws it at `60`.
        //
        // Without the row the substitute places that baseline from its
        // OWN `OS/2`: Tinos and Caladea both read an ascent near
        // `1.05em` raw, which landed every line of that slide 4-5px low
        // and turned a `-1.5` family move into a `+2.5` regression. The
        // ladder, all else equal: Carlito 16.748, +ratio 16.557,
        // +ratio+row 16.709; Caladea +ratio 19.231, +ratio+row 15.620;
        // Tinos +ratio+row **15.210**.
        Some((104_980, 29_932))
    } else {
        None
    }
}

#[must_use]
pub fn family_for_typeface(typeface: &str) -> FontFamily {
    let trimmed = typeface.trim_ascii();
    if trimmed.eq_ignore_ascii_case("Calibri") || trimmed.eq_ignore_ascii_case("Calibri Light") {
        FontFamily::Carlito
    } else if trimmed.eq_ignore_ascii_case("Times New Roman")
        || trimmed.eq_ignore_ascii_case("Times")
        || trimmed.eq_ignore_ascii_case("Garamond")
    {
        FontFamily::Tinos
    } else if trimmed.eq_ignore_ascii_case("Palatino Linotype") {
        // Tinos set at Palatino's own advance widths: see `FontFamily::TinosPalatino`.
        FontFamily::TinosPalatino
    } else if trimmed.eq_ignore_ascii_case("Courier New")
        || trimmed.eq_ignore_ascii_case("Courier")
        || trimmed.eq_ignore_ascii_case("Consolas")
    {
        FontFamily::Cousine
    } else if trimmed.eq_ignore_ascii_case("Cambria") {
        // Caladea set at Cambria's own advance widths: see `FontFamily::CaladeaCambria`.
        FontFamily::CaladeaCambria
    } else if trimmed.eq_ignore_ascii_case("Franklin Gothic Medium")
        || trimmed.eq_ignore_ascii_case("Franklin Gothic Book")
        || trimmed.eq_ignore_ascii_case("Segoe UI")
        || trimmed.eq_ignore_ascii_case("Trebuchet MS")
    {
        // Already where the unrecognized-name fallback put them. Named
        // explicitly so the width ratios below have a face they are
        // actually measured against -- the same reason `Tahoma` had to
        // get an arm before its own ratios could go in, and the same
        // reason this one must not quietly become the generic default
        // again if that default ever moves.
        FontFamily::Carlito
    } else if trimmed.eq_ignore_ascii_case("Lucida Sans Unicode") {
        // DejaVu Sans set at Lucida's own advance widths: see `FontFamily::DejaVuSansLucida`.
        FontFamily::DejaVuSansLucida
    } else if trimmed.eq_ignore_ascii_case("Verdana")
        // **`Verdana` is a Bitstream-Vera-shaped design, not an Arial
        // one**, and DejaVu Sans descends from Bitstream Vera. Every
        // metric says so: the advance ratio is `0.99975` regular and
        // `0.99184` bold (against Liberation Sans' `1.10966`/`1.16441`),
        // the mean filled glyph area is within `2.3%` regular and `1.8%`
        // bold (against `11.9%`/`34.9%`), and the cap height is `0.7290`
        // em against Verdana's own `0.7271` (Liberation Sans: `0.6880`).
        //
        // **The Liberation Sans arm was not merely further off, it was
        // actively harmful at this size.** A `1.16441` correction is
        // applied by stretching the glyph OUTLINE, which thickens every
        // vertical stem by the same 16%, so `poi_aascu...id=5864.pptx`
        // slide32's 54pt bold "M o v e m e n t" came out visibly
        // heavier than PowerPoint's own export while matching its width
        // to 3px. Here the correction is ~1.00 and the stems are the
        // face's own.
        // **`Arial Black` is a BLACK weight, and weight is what picks
        // its substitute.** It sat on the Arial arm because it is an
        // Arial by name; what it actually needs is the heaviest face
        // bundled. Measured as mean filled glyph area over "TRADE SHOW",
        // Arial Black is `1.135x` DejaVu Sans Bold and `1.469x`
        // Liberation Sans Bold -- the Arial pairing left it 47% too
        // light. Cap height agrees: Arial Black's own `0.7158` em against
        // DejaVu Sans Bold's `0.7290` and Liberation Sans Bold's
        // `0.6880`. So does the advance scatter: `5.23%` RMS against
        // DejaVu Sans Bold, `6.31%` against Liberation Sans Bold.
        //
        // `Test_Examples/pptx/poi_themes.pptx` slide10 is the fixture --
        // its "Trek"-family theme names Arial Black as the major latin
        // and sets "TRADE SHOW" across the slide. PowerPoint's own
        // export paints that word in 12,495 px of ink; the Liberation
        // Sans Bold arm painted 9,613, a quarter of it missing.
        || trimmed.eq_ignore_ascii_case("Arial Black")
    {
        FontFamily::DejaVuSans
    } else if trimmed.eq_ignore_ascii_case("Century Gothic") {
        // Liberation Sans set at Century Gothic's own advance widths: see `FontFamily::LiberationSansCenturyGothic`.
        FontFamily::LiberationSansCenturyGothic
    } else if trimmed.eq_ignore_ascii_case("Arial")
        || trimmed.eq_ignore_ascii_case("Helvetica")
        || trimmed.eq_ignore_ascii_case("Tahoma")
        || trimmed.eq_ignore_ascii_case("Arial Narrow")
    {
        FontFamily::LiberationSans
    } else {
        // Unknown families stay on Carlito, deliberately and for now:
        // `font-intake-004` changes the Arial/Helvetica arms only, and
        // whether this default should itself become Liberation Sans is a
        // separate question with its own measurement (the generic default
        // also catches serif and display families, where an Arial-metric
        // face would be worse than Tinos). Do not fold that change in
        // here without its own corpus A/B.
        FontFamily::Carlito
    }
}

/// Whether `font_bytes` is one of `faces` -- by address when it is the very constant (the only case a caller reaches), by
/// content otherwise.
pub(crate) fn is_bundled_face(font_bytes: &[u8], faces: &[&[u8]]) -> bool {
    faces.iter().any(|face| {
        font_bytes.len() == face.len()
            && (std::ptr::eq(font_bytes.as_ptr(), face.as_ptr()) || font_bytes == *face)
    })
}

/// The pair kerning this engine gives back for a bundled face because the face PowerPoint draws in its place has none there
/// ([`xenon_layout::shape::KernExemptions`] has the measurement): **Carlito**, in all four weights, stands in for Calibri, which has
/// no kerning on a pair holding a hyphen-minus. Every other bundled face keeps the font's own kerning: Liberation Sans and Tinos
/// agree with Arial and Times New Roman on every pair class measured, Caladea's differences from Cambria are corpus-neutral, and
/// where DejaVu Sans (Verdana) or Liberation Sans (Tahoma) differ they differ pair by pair, not by a class a rule could name.
///
/// The face is told from its BYTES, because that is all the shaping seam is handed. Carlito is also where the generic fallback sends
/// the names with no arm of their own (Franklin Gothic, Segoe UI, Trebuchet MS, ...); nothing is measured for those, and they take
/// the same exemption.
///
/// **The Lucida stand-in ([`lucida_metric_dejavu`]) is exempt from every pair**: Lucida Sans Unicode sets no kerning in PowerPoint
/// (none of the corpus's 1 829 pairs, [`xenon_layout::shape::KernExemptions::every_pair`]), and the DejaVu Sans under it kerns 131 of them.
/// **So are the four Century Gothic stand-ins ([`century_gothic_metric_liberation`])**: the real files (`GOTHIC.TTF`, `GOTHICB.TTF`, `GOTHICI.TTF`,
/// `GOTHICBI.TTF`) hold no `kern` table and no `GPOS` at all, and the Liberation Sans under them kerns `AV`, `Te`, `To`, `Wa`, `Yo` and `r.` like Arial.
#[must_use]
pub fn kern_exemptions_for_font(font_bytes: &[u8]) -> xenon_layout::shape::KernExemptions {
    use xenon_layout::shape::KernExemptions;
    if is_lucida_metric_dejavu(font_bytes) || is_century_gothic_metric_liberation(font_bytes) {
        return KernExemptions {
            hyphen_minus: false,
            every_pair: true,
        };
    }
    if is_bundled_face(
        font_bytes,
        &[
            CARLITO_REGULAR,
            CARLITO_BOLD,
            CARLITO_ITALIC,
            CARLITO_BOLD_ITALIC,
        ],
    ) {
        KernExemptions {
            hyphen_minus: true,
            every_pair: false,
        }
    } else {
        KernExemptions::NONE
    }
}

/// Does this typeface NAME denote a heavy weight of its family — "Arial
/// Black", "Franklin Gothic Heavy", "Helvetica Neue UltraLight"'s
/// opposite number?
///
/// **Why this exists.** [`family_for_typeface`] substitutes a bundled
/// family for a named face, and that substitution is lossy in weight in a
/// way nothing downstream can recover: a run set in Arial Black carries no
/// `a:rPr@b` at all — PowerPoint gets the weight from the *face*, not from
/// a bold flag — so it resolves to the substitute family's REGULAR weight
/// and paints at roughly half the stroke thickness the deck asked for.
/// Carrying the named face's own weight class across the substitution is
/// what keeps "this text is heavy" true after the family changes.
///
/// **Measured, on the fixture that exposed it.** `Test_Examples/pptx/
/// lo_oox_tdf139618_WordArtBitmapFill.pptx` slide1 sets both its WordArt
/// lines in Arial Black. Against PowerPoint's own export the glyph
/// GEOMETRY already matched — ink columns 91..830 against PowerPoint's
/// 75..820, and line 1's 182..740 against 171..731, both inside 1% — while
/// total ink covered 9.14% of the slide against PowerPoint's 21.89%. The
/// error was weight, not size.
///
/// **Deliberately a trailing-token match, not a substring one.** "Blackadder
/// ITC" and "Heavyweight" are not heavy faces; "Arial Black" is. Only a
/// final whitespace-delimited token counts, and only the weight names
/// below — the ones that actually appear as a face-name suffix.
///
/// **Widened once, deliberately, to the mid-heavy tokens** — `Medium`,
/// `Demi`, `DemiBold`, `Semibold`. These are the *other* half of the same
/// lossy-substitution problem the paragraphs above describe, not a
/// different one: a run set in "Franklin Gothic Medium" likewise carries
/// no `a:rPr@b` (nothing anywhere up its inheritance chain authors one —
/// checked on the fixture below, run, layout, master and
/// `p:defaultTextStyle` alike), so it too resolved to the substitute's
/// regular weight.
///
/// Measured on `Test_Examples/pptx/poi_aascu.org_workarea_downloadasset.
/// aspx_id=5864.pptx` slide 11, whose 24pt heading is set in Franklin
/// Gothic Medium: against PowerPoint's own export that heading's own
/// 50-pixel band was the single largest remaining error region on the
/// slide, a quarter of the whole image's absolute difference, and the
/// error is weight — the geometry already lines up.
///
/// **This does overshoot, and that is the better of two errors.** These
/// names denote CSS weights 500-600, while the bundled substitute
/// families carry only 400 and 700, so "Medium" resolves to a face
/// heavier than the one the deck named. Against leaving it at 400 — a
/// face *lighter* than named, and lighter by more than the bold is
/// heavier — this is the closer of the two available answers, not an
/// exact one. Only four names in this whole corpus reach the new arms
/// (`Franklin Gothic Medium`, `Helvetica Neue Medium`, `Graphik
/// Semibold`, and `Graphik Bold` via the unchanged `a:rPr@b` path), so
/// it is also a narrow widening, not a sweeping one.
///
/// Widen it further in its own decision doc if a deck needs more, the
/// same posture [`family_for_typeface`]'s own doc comment already takes
/// about its exact-name matching.
#[must_use]
pub fn typeface_is_heavy(typeface: &str) -> bool {
    let trimmed = typeface.trim_ascii();
    let Some(last) = trimmed.rsplit(|c: char| c.is_ascii_whitespace()).next() else {
        return false;
    };
    // "ExtraBold"/"UltraBold"/"DemiBold" as one word, plus the ones that
    // stand alone. "Bold" itself is deliberately absent: a face literally
    // named "… Bold" is the family's ordinary bold, which the `a:rPr@b`
    // path already resolves, and treating it as heavy here would double
    // up. "Light"/"Thin"/"UltraLight" are deliberately absent too and
    // must stay so -- they are lighter than regular, and the bundled
    // families have nothing lighter to select ("Calibri Light" alone
    // appears 118 times across 62 files in this corpus).
    last.eq_ignore_ascii_case("Black")
        || last.eq_ignore_ascii_case("Heavy")
        || last.eq_ignore_ascii_case("ExtraBold")
        || last.eq_ignore_ascii_case("UltraBold")
        || last.eq_ignore_ascii_case("Medium")
        || last.eq_ignore_ascii_case("Demi")
        || last.eq_ignore_ascii_case("DemiBold")
        || last.eq_ignore_ascii_case("Semibold")
}

/// Confirmed, root-caused, **deliberately per-fixture** substitutions
/// for the legacy Windows-GDI "symbol font raw byte" `a:buChar` authoring
/// convention (SPEC-01 §16's bullet row) — **not** a general Wingdings/
/// Wingdings 2/Wingdings 3/Webdings/Symbol PUA-remap table; see this
/// function's own body comment for exactly why that's out of scope.
///
/// **The confirmed bug this closes**: `Test_Examples/pptx/
/// oxpt_PB001-Input2.pptx` slide1 authors, on every bulleted paragraph,
/// `<a:buFont typeface="Wingdings" .../><a:buChar char="§"/>`. The `char`
/// attribute's single character is U+00A7 — the same codepoint as the real
/// Unicode SECTION SIGN — but that is not what the author meant: this is
/// PowerPoint's own well-documented "legacy symbol-font raw byte" bullet
/// convention (the same convention Windows GDI itself, and every
/// font-rendering stack that wants old-Office compatibility, still
/// respects). The codepoint is numerically identical to the intended
/// single BYTE value inside Wingdings' own internal glyph table — which is
/// only expressible as a plain Unicode `char` at all because Latin-1's
/// 0x80-0xFF block happens to map 1:1 onto the identically-numbered
/// Unicode code points. Confirmed directly against real PowerPoint (COM
/// automation pixel diff, this ticket's own repro): Wingdings byte 0xA7 is
/// a small solid black filled square, not a section sign — and
/// [`CARLITO_REGULAR`] (the family this engine's own [`family_for_typeface`]
/// substitutes "Wingdings" with, since no legacy symbol font is bundled)
/// has a real, non-`.notdef` glyph for U+25AA BLACK SMALL SQUARE
/// (independently verified: shaping it against `CARLITO_REGULAR` resolves
/// glyph id 1410, not 0 — U+25A0 BLACK SQUARE, the more obvious-looking
/// alternative, was checked too and resolves to `.notdef` in this
/// specific bundled face, so it was rejected).
///
/// **The second confirmed bug this closes**: `Test_Examples/pptx/
/// poi_aptia.pptx` slide3 authors `<a:buFont typeface="Wingdings" .../>
/// <a:buChar char="Ø"/>` on every second-level bullet (18 occurrences in
/// that one file; 24 across the corpus, also in `poi_aascu.org_workarea_
/// downloadasset.aspx_id=5864` and `lo_sd_tdf106638`). Same convention as
/// the U+00A7 entry above: the authored U+00D8 is the raw BYTE 0xD8 into
/// Wingdings' own glyph table, not the Latin-1 letter it coincides with,
/// so the bundled-only path was painting a literal "Ø" — a large slashed
/// oval where PowerPoint draws a small right-pointing arrowhead.
///
/// **What PowerPoint actually paints, measured rather than assumed**: the
/// ground-truth render's own bullet ink (`ppt_png_multi/poi_aptia_s3.png`,
/// the bullet at x=162..178, y=189..207) is a 17x19px mark filling 0.28 of
/// its own bounding box — thin and open, with a concave back. Real
/// `wingding.ttf`'s `uniF0D8` outline (reached from the authored U+00D8
/// through the font's own `(1,0)` cmap, confirming this bullet IS painted
/// literally rather than through any PowerPoint-side bullet remap)
/// has bounds aspect 0.87 against that measured 0.89 — the two agree, so
/// the target shape is settled: an *outline* arrowhead, not a solid one.
///
/// **Why U+003E**: every codepoint in each bundled face was rasterized and
/// scored by IoU against that real ground-truth bullet bitmap. U+003E
/// GREATER-THAN SIGN wins at 0.507, against 0.195 for the unsubstituted
/// U+00D8 "Ø" this replaces — a 2.6x shape improvement, and it is a real
/// non-`.notdef` glyph in [`CARLITO_REGULAR`] (id 443), the family
/// [`family_for_typeface`] resolves "Wingdings" to. Two runners-up were
/// checked and rejected on evidence, not taste: U+25BA BLACK RIGHT-
/// POINTING POINTER scores lower (0.442) *because* it is solid — 0.53
/// fill against the target's 0.28, nearly double the ink, with a flat
/// vertical back the real glyph does not have — and is absent from
/// Carlito anyway; U+02C3 MODIFIER LETTER RIGHT ARROWHEAD is the
/// semantically apt name and scores within noise (0.493), but resolves to
/// `.notdef` (glyph id 0) in Caladea, so it is the more fragile of two
/// visually equivalent options. U+003E is covered by all four bundled
/// families and therefore cannot degrade to tofu.
///
/// **This does not close the general gap**, and deliberately says so: a
/// corpus scan finds symbol-font `a:buChar` in **29 fixtures**, ~550
/// occurrences, across 26 distinct (typeface, codepoint) pairs — the bulk
/// of them PUA-shifted (`U+F06C` alone appears 217 times, `Symbol`'s
/// `U+F02D` 84). Knowing a codepoint is PUA does not reveal what glyph to
/// draw; only the real symbol font does. Closing that properly is a
/// font-intake decision (ARCH-REQ-9), not more entries here.
///
/// **Why this engine cannot just load Wingdings' own real glyph, by
/// default**: [`crate`] bundles four Croscore families only (Carlito/
/// Tinos/Cousine/Caladea — `font-intake-001`/`-002`/`-003`), no legacy
/// symbol font is vendored, and LR-INV-2's determinism guarantee
/// (byte-identical PNG output on every machine) means the engine's
/// *default* rendering path can never depend on whatever font files
/// happen to be installed on the machine it runs on ([`host_fonts_enabled`]'s
/// own doc comment states this same constraint, for the same reason). A
/// real `Wingdings.ttf`, when present and explicitly opted into via
/// `XENON_HOST_FONTS=1`, resolves this exact bullet correctly with **no**
/// substitution needed at all: empirically confirmed (this dev machine's
/// own real `C:\Windows\Fonts\wingding.ttf`) that `rustybuzz`/`ttf-parser`'s
/// own cmap resolution already retries a (3,0) Windows-Symbol subtable at
/// codepoint `0xF000 | (c & 0xFF)` when the direct lookup misses, so
/// shaping the raw authored U+00A7 against a real Wingdings face already
/// lands on the same glyph id as shaping the PUA-shifted U+F0A7 explicitly
/// — glyph 131 either way, not `.notdef`. [`crate::render::run_font_bytes`]'s
/// existing [`host_face`] call already gives ordinary text runs this real-
/// font path; the bullet-painting pass now calls [`host_face`] the same
/// way before ever reaching this function, so this substitution table is
/// reached, and therefore only matters, on the bundled-only default path
/// where [`host_face`] returned `None`.
///
/// **Why this is one entry, not a general PUA table.** Building out
/// Wingdings' (or Wingdings 2/3's, Webdings', Symbol's) own full ~200-entry
/// internal glyph table by hand, unanchored to any confirmed real bug,
/// would be exactly the kind of speculative, unverifiable hardcoding this
/// engine's honesty rules (`CLAUDE.md`) reject: every other entry would be
/// a guess with no fixture evidence and no real-PowerPoint render to check
/// it against. This table is meant to grow the same way every other
/// fixture-driven fix in this codebase already does — one more confirmed,
/// pixel-diffed, real-fixture case at a time, never a bulk transcription.
///
/// A structurally *different*-looking bug does **not** belong in this
/// table: `fix/bullet-buFont-tofu`'s own diagnosis of `Test_Examples/pptx/
/// **`Wingdings` on DejaVu Sans was measured and is not the answer**,
/// though it is the obvious next thought and the reasoning for it is
/// sound as far as it goes. DejaVu Sans is the one bundled family with
/// real Dingbats coverage -- rendered at 64px it draws `U+2756` in 913
/// px of ink, `U+25C6` in 1201 and `U+2727` in 313, every one distinct
/// from its own 592-px `.notdef`, where Liberation Sans, Carlito,
/// Tinos, Cousine and Caladea each draw their identical tofu box for
/// all three. So a Wingdings bullet substituted to a real dingbat needs
/// that family. Routing the name there (plus a `'v' -> U+2756` row for
/// `lo_sd_rightToLeftParagraph`, whose `a:buChar char="v"` PowerPoint
/// paints as that very mark) measured **`+0.3286`** over all 3 383
/// ground-truth points: `poi_at.ecodesign..._elektronik` slide27
/// `+0.332`, `oxpt_PB001-Input2` `+0.059`, `poi_pptx2svg` `+0.013`,
/// against nine `poi_4554*` slides worth `-0.002` each. The family arm
/// is what costs -- it moves Wingdings TEXT runs as well as bullets,
/// and those slides' marks are nearer in Carlito.
///
/// **The narrower version was then measured too, and does not work
/// either.** Keeping the `'v'` row but routing only a SUBSTITUTED
/// bullet to DejaVu Sans -- and only when the substitute shapes to
/// `.notdef` in the face the bullet would otherwise use, so
/// `oxpt_PB001-Input2`'s `U+25AA` keeps the Carlito it already draws
/// correctly -- measured **`+0.0059`**: `lo_sd_rightToLeftParagraph`
/// `0.364 -> 0.366` and `cooper__s12` `2.231 -> 2.235`. The `-0.029`
/// the broad arm earned on that fixture came from DejaVu Sans carrying
/// the bullet's METRICS as well as its outline, not from the glyph
/// alone, and the advance still comes from the face selected before any
/// substitution. Drawing the right mark at the wrong advance is not
/// worth a row.
///
/// What the fixture actually needs is the OTHER half of its gap, which
/// no glyph table reaches: its `a:pPr` authors `algn="r" rtl="1"`, and
/// PowerPoint puts the bullet at the RIGHT end of the line with the
/// text to its left, where this engine puts it at the left in the
/// ordinary hanging-indent position.
///
/// **Superseded for the `v` row**: the mark is now drawn as geometry
/// ([`WINGDINGS_FOUR_DIAMONDS`], four diamonds with the real glyph's own
/// advance, `0.891` em), which sidesteps the stand-in face's metrics that
/// sank both experiments above; `lo_sd_rightToLeftParagraph` went 0.1066 ->
/// 0.0243 with it (the text half of that fixture's gap was the cross-run
/// kerning, not the hanging indent).
///
/// poi_pptx2svg.pptx` slide1 (`a:buFont typeface="Wingdings"`/`a:buChar
/// char="U+272D"` OUTLINED BLACK STAR) looks superficially similar (same
/// `a:buFont` typeface, same dingbat-ish territory) but is mechanically
/// unrelated: U+272D is a real, semantically-assigned Unicode Dingbats-
/// block codepoint, not a legacy raw-byte value, so no font-encoding-
/// convention substitution applies there at all — that fixture's own gap
/// is missing Dingbats *glyph coverage* in every bundled font (needs a new
/// bundled font or its own, separately-justified, ARCH-REQ-9-gated
/// dependency), correctly left undiagnosed-further by that session rather
/// than papered over with a hand-built fallback. Do not extend this
/// function to "fix" that case; it needs a different kind of fix entirely.
#[must_use]
pub fn known_symbol_font_bullet_glyph_substitute(typeface: &str, ch: char) -> Option<char> {
    if !typeface.trim_ascii().eq_ignore_ascii_case("Wingdings") {
        return None;
    }
    match ch {
        '\u{00A7}' => Some('\u{25AA}'), // BLACK SMALL SQUARE
        _ => None,
    }
}

/// `Wingdings` raw byte `0xD8`'s own mark, as geometry: the solid dart
/// with a concave back and a lighted upper facet that Unicode later
/// standardized as U+27A2 THREE-D TOP-LIGHTED RIGHTWARDS ARROWHEAD.
///
/// **Frame**: `1/`[`xenon_raster::backend::SYMBOL_BULLET_UNITS_PER_EM`] of an em, `x` right from
/// the pen origin, `y` up from the baseline — see [`SymbolBulletOutline`].
///
/// **Where these numbers come from**: PowerPoint's own pixels. Every
/// vertex below is a least-squares read of the antialiased edges of the
/// real bullet in `ppt_png_multi/poi_aptia_s3.png` (`Test_Examples/pptx/
/// poi_aptia.pptx` slide 3, rendered by PowerPoint 16.0), whose ink
/// occupies `x = 161.4..178.8`, `y = 188.0..208.1` on a text baseline at
/// `y ≈ 208.4`, i.e. `17.4 x 20.1` px against that line's own `≈ 27.9` px
/// em. Reduced to em fractions that is: back edge `0.085` em right of the
/// pen origin, tip `0.710`, notch `0.294`, half-height `0.361` above the
/// baseline and the same again to the top corner — the values tabulated
/// below. The silhouette is exactly symmetric about its own midline in
/// those pixels (row `198-k` and row `198+k` share one span for every
/// `k <= 10`), which is what fixes the tip's vertical position without
/// having to trust any single row's antialiasing.
///
/// **Independent cross-check.** A real `wingding.ttf` reaches this same
/// glyph (`uniF0D8`) from the authored `U+00D8` through its own legacy
/// `(1,0)` cmap; its outline — read only to confirm this measurement, not
/// to source it — is a 4-vertex silhouette and a 3-vertex counter on the
/// same 2048-unit em, and every value agrees with the pixel fit to within
/// `5` units (`0.25%` of an em): width `1282` vs `1280`, height `1480` vs
/// `1480`, notch depth `428` vs `428`. Two independent measurements of
/// the same shape agreeing that closely is also the proof that PowerPoint
/// paints this bullet **literally**, with no PowerPoint-side bullet
/// remap in between.
///
/// **Why the upper facet is a hole and not just thin ink.** The pixels
/// settle it: at `y = 194` the ground truth has ink at `x ≈ 165.3` and
/// again at `x ≈ 171.8` with *paper* (luminance `> 230`) in between, and
/// the same two-run signature repeats on every row from `192` to `197`.
/// Above the midline the mark is a hairline outline; below it, one solid
/// wedge. The whole-bbox fill fraction of `0.20` is the sum of those two
/// facts, not evidence of a hollow shape overall — nearly all of that ink
/// is the solid lower wedge.
const WINGDINGS_RIGHT_ARROWHEAD_CONTOURS: &[&[(i32, i32)]] = &[
    // The silhouette, counter-clockwise in this y-up frame: back-bottom
    // corner, tip, back-top corner, then the concave notch that makes it
    // a dart rather than a triangle.
    &[(174, 0), (1454, 740), (174, 1480), (602, 740)],
    // The lighted upper facet, wound clockwise so nonzero winding leaves
    // it unpainted. It is that facet inset by `49` units (`0.024` em)
    // from its two slanted edges and left flush with the midline — the
    // measured hairline is `≈ 0.5` px perpendicular at this fixture's
    // `≈ 27.9` px em, and there is no seam at all between the two facets
    // in the ground truth, which is exactly what "flush with the midline"
    // reproduces.
    &[(1357, 740), (657, 740), (306, 1348)],
];

/// `Wingdings 3` raw byte `0x7D`'s own mark, as geometry: the solid
/// right-pointing triangle PowerPoint paints for it.
///
/// **Frame**: `1/`[`xenon_raster::backend::SYMBOL_BULLET_UNITS_PER_EM`]
/// of an em, `x` right from the pen origin, `y` up from the baseline —
/// the same frame [`WINGDINGS_RIGHT_ARROWHEAD_CONTOURS`] uses.
///
/// **Where these numbers come from**: PowerPoint's own pixels, read at
/// two sizes so the em fractions are not one measurement's rounding.
/// `Test_Examples/pptx/poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx`
/// paints this bullet across its deck. Slide13 authors `sz="3600"` and
/// slides 5/6 inherit the master's own `lvl1pPr defRPr sz="2700"`, and the
/// master's `bodyStyle` sets `buSzPct val="68000"`, so the BULLET's own ems
/// are `0.68 x 48 = 32.64` px and `0.68 x 36 = 24.48` px at 96 DPI.
/// PowerPoint's silhouette measures `12 x 23` px and `9 x 17` px
/// respectively:
///
/// | bullet em | ink w | ink h | w/em | h/em |
/// |-----------|-------|-------|--------|--------|
/// | 32.64 px | 12 px | 23 px | `0.368` | `0.705` |
/// | 24.48 px |  9 px | 17 px | `0.368` | `0.694` |
///
/// The width agrees **exactly** at both sizes, which is what makes
/// `753/2048` a measurement rather than one slide's rounding; the two
/// heights bracket `1432/2048` (`0.699` em).
///
/// **History, so nobody undoes it.** These numbers were first written
/// against the REFERENCE run's em (`0.250` wide, `0.475` tall: every value
/// here times `0.68`), under a doc comment saying a painted outline "is
/// scaled by the reference run's own size, so `buSzPct` must not be applied
/// twice". That was a misdiagnosis of a different defect: this engine read
/// `a:buSzPct` from the paragraph's own `a:pPr` only and never from the
/// master, so every bullet of the deck was painted at 100% of its reference
/// size and the missing 68% had to be baked into this table. Inheriting the
/// size ([`crate::text::ResolvedParagraphBullet::size`] now walks the same
/// tiers as `a:buFont`) removed the cause, and the numbers are physical
/// again: each is `1/0.68` of what it was, which paints the identical
/// pixels at this deck's size and the right ones at any other.
///
/// **The back edge and the baseline seat are calibrated, not fitted.** A
/// glyph's left sidebearing and where it sits against the baseline are
/// properties of the pen this engine places, not of the ink PowerPoint
/// paints, so they were set by rendering this fixture and matching the
/// painted ink box to PowerPoint's own: the first estimate landed `1` px
/// right and `6` px low, and `193`/`377` are those corrections applied.
const WINGDINGS3_RIGHT_TRIANGLE_CONTOURS: &[&[(i32, i32)]] = &[
    // The silhouette, counter-clockwise in this y-up frame: back-bottom
    // corner, tip, back-top corner. Three vertices and no notch is what
    // separates it from the dart above.
    &[(193, 377), (946, 1093), (193, 1809)],
];

/// [`WINGDINGS3_RIGHT_TRIANGLE_CONTOURS`] as a paintable outline.
pub static WINGDINGS3_RIGHT_TRIANGLE: SymbolBulletOutline = SymbolBulletOutline {
    contours: WINGDINGS3_RIGHT_TRIANGLE_CONTOURS,
    // Ink width plus a matching right sidebearing, same convention and
    // same inertness as the dart's own.
    advance: 1138,
};

/// [`WINGDINGS_RIGHT_ARROWHEAD_CONTOURS`] as a paintable outline.
pub static WINGDINGS_RIGHT_ARROWHEAD: SymbolBulletOutline = SymbolBulletOutline {
    contours: WINGDINGS_RIGHT_ARROWHEAD_CONTOURS,
    // Ink width plus a matching right sidebearing. Inert today (a bullet
    // mark is emitted on a synthetic line of its own with nothing after
    // it) — see [`SymbolBulletOutline::advance`].
    advance: 1628,
};

/// `Wingdings` raw byte `0x6C`'s own mark, as geometry: the solid disc
/// PowerPoint paints for it -- the round bullet of every old Office master.
///
/// **Frame**: `1/`[`xenon_raster::backend::SYMBOL_BULLET_UNITS_PER_EM`] of an
/// em, `x` right from the pen origin, `y` up from the baseline, in the em of
/// the *bullet's own run* (the reference size after `a:buSzPct`).
///
/// **Where these numbers come from**: PowerPoint's own pixels.
/// `Test_Examples/pptx/poi_45541_Footer.pptx` (and the `_Header` and
/// `poi_45545_Comment` decks, which share its eleven slides) authors the
/// body bullet in its master as `buFont Wingdings`, `buChar l`,
/// `buSzPct 80000` over `sz="3200"`, i.e. a 34.13 px bullet em. Its export
/// paints 23 such bullets on slides 4 to 7, every one an aqua (`#00FFCC`)
/// disc, and the coverage of each reads as follows (sub-pixel, from the
/// green channel over the blue background):
///
/// | quantity | measured (px) | em of 34.13 px | units of 2048 |
/// |---|---|---|---|
/// | radius (from the 292-px area; sd 0.006 px over the 23) | `9.65` | `0.2827` | `579` |
/// | centre, right of the pen origin | `12.79` | `0.3747` | `767` |
/// | centre, above the baseline | `12.59` | `0.3689` | `755` |
///
/// The pen origin is the text area's left edge (the bullet hangs at
/// `marL + indent = 0`) and the baseline is that of the paragraph's own
/// first line, read off the flat bottom of its first capital letter.
///
/// **Independent cross-check, read only to confirm and never to source.**
/// A real `wingding.ttf`'s `uniF06C` outline is a circle of radius `592`
/// units centred on `(765, 740)`, advance `1529`. The measured centre
/// agrees in `x` to `2` units; the measured disc is `2.2%` smaller in
/// radius, which is what a bullet set at a whole `25` pt rather than at
/// `0.8 x 32 = 25.6` pt would draw (`592 x 25 / 25.6 = 578`), and its centre
/// sits `15` units (`0.26` px) higher than the font's own. Neither of those
/// two is explained by anything measured here, so the table keeps what the
/// pixels say and does not pretend to the glyph.
///
/// A regular 48-gon: the sagitta is `1.2` units (`0.02` px at this size).
#[rustfmt::skip] // a 48-vertex table: four to a row is readable, one to a row is a page
const WINGDINGS_BLACK_CIRCLE_CONTOURS: &[&[(i32, i32)]] = &[&[
    (1346, 755), (1341, 831), (1326, 905), (1302, 977),
    (1268, 1044), (1226, 1107), (1176, 1164), (1119, 1214),
    (1056, 1256), (989, 1290), (917, 1314), (843, 1329),
    (767, 1334), (691, 1329), (617, 1314), (545, 1290),
    (478, 1256), (415, 1214), (358, 1164), (308, 1107),
    (266, 1044), (232, 977), (208, 905), (193, 831),
    (188, 755), (193, 679), (208, 605), (232, 533),
    (266, 466), (308, 403), (358, 346), (415, 296),
    (477, 254), (545, 220), (617, 196), (691, 181),
    (767, 176), (843, 181), (917, 196), (989, 220),
    (1056, 254), (1119, 296), (1176, 346), (1226, 403),
    (1268, 465), (1302, 533), (1326, 605), (1341, 679),
]];

/// [`WINGDINGS_BLACK_CIRCLE_CONTOURS`] as a paintable outline.
pub static WINGDINGS_BLACK_CIRCLE: SymbolBulletOutline = SymbolBulletOutline {
    contours: WINGDINGS_BLACK_CIRCLE_CONTOURS,
    // The real glyph's own advance (`0.7466` em). Inert today -- a bullet
    // mark is emitted on a synthetic line of its own with nothing after
    // it -- see [`SymbolBulletOutline::advance`].
    advance: 1529,
};

/// `Wingdings` raw byte `0x76`'s own mark, as geometry: four equal diamonds, one at each point of a diamond (a black diamond with a white X cut through it).
///
/// **Frame**: `1/`[`xenon_raster::backend::SYMBOL_BULLET_UNITS_PER_EM`] of an em, `x` right from the pen origin, `y` up from the baseline, as the other marks.
///
/// **Where these numbers come from**: `Test_Examples/pptx/lo_sd_rightToLeftParagraph.pptx` authors `<a:buFont typeface="Wingdings"/><a:buChar char="v"/>` on a
/// 28 pt paragraph, and PowerPoint's export (`PPTX_PNG's/lo_sd_rightToLeftParagraph/slide1.png`) paints four small diamonds, the ink 27 px wide (columns
/// 352 to 378) at the bullet's own 37.3 px em. A real `wingding.ttf`'s `uniF076` outline, read only to confirm that shape and not to source it, is the
/// same four rotated squares: each a half-diagonal of `300` units, their centres `440` units apart on a `45` degree lattice (`(473, 740)`, `(913, 1180)`,
/// `(1353, 740)`, `(913, 300)`), ink from `x = 173` to `1653`, advance `1825` (`0.891` em). The engine drew the plain letter `v` of the bullet's stand-in face
/// there. A bullet is painted at its own pen origin with the advance a right-to-left paragraph hangs it by, so the advance is not decoration here.
const WINGDINGS_FOUR_DIAMONDS_CONTOURS: &[&[(i32, i32)]] = &[
    &[(473, 440), (173, 740), (473, 1040), (774, 740)],
    &[(913, 879), (613, 1180), (913, 1480), (1214, 1180)],
    &[(1353, 440), (1053, 740), (1353, 1040), (1653, 740)],
    &[(913, 0), (613, 300), (913, 600), (1213, 300)],
];

/// [`WINGDINGS_FOUR_DIAMONDS_CONTOURS`] as a paintable outline.
pub static WINGDINGS_FOUR_DIAMONDS: SymbolBulletOutline = SymbolBulletOutline {
    contours: WINGDINGS_FOUR_DIAMONDS_CONTOURS,
    // The real glyph's own advance (`0.891` em).
    advance: 1825,
};

/// One `a:buChar` bullet mark, drawn as **geometry** rather than fetched
/// from a font — for the marks whose `a:buFont` names a symbol face this
/// engine bundles no file for.
///
/// **Why this exists at all, and why the obvious cheaper fix was
/// abandoned.** This crate bundles four Croscore text families and no
/// legacy symbol font (see [`crate`]'s own module doc comment for the
/// licensing/ARCH-REQ-9 account), so a `<a:buFont typeface="Wingdings"/>`
/// mark has no glyph to fetch. The previous attempt at that gap
/// *substituted the nearest bundled codepoint*, chosen by rasterizing
/// every glyph in all four bundled faces and scoring each by IoU against
/// PowerPoint's own bullet bitmap. For `Wingdings 0xD8` the winner was
/// `U+003E` GREATER-THAN SIGN at `0.507`, against `0.195` for painting
/// the authored `U+00D8` literally — a real 2.6x improvement and still a
/// thin chevron where PowerPoint draws a solid dart. That approach is
/// exhausted rather than untried: **no bundled text face contains these
/// shapes**, so the ceiling is set by the search space, not by the search.
///
/// Painting the mark as a path has no such ceiling. These are simple
/// polygons; this engine already rasterizes far harder geometry for
/// `a:custGeom`, and a path is resolution-independent, so one table entry
/// is correct at every font size instead of at one.
///
/// **What this table is NOT.** It is not a Wingdings/Wingdings 2/
/// Wingdings 3/Webdings/Symbol codepoint map, and it cannot become one by
/// adding rows faster. A corpus census (`Test_Examples/pptx`, 185 decks)
/// finds symbol-font `a:buChar` in **29 fixtures, 554 occurrences, 26
/// distinct (typeface, codepoint) pairs**. Knowing that a codepoint is
/// PUA-shifted (`U+F0NN` = raw byte `0xNN` through the symbol font's own
/// `(3,0)` cmap) tells you the *encoding* and nothing whatever about the
/// *shape*: only the real symbol font, or a rendering of it, says which
/// glyph `0xNN` draws. **Every entry here is therefore a measured
/// reproduction of one specific glyph, and generalizes to no other.**
/// Closing the remaining pairs wholesale is a font-intake decision
/// (ARCH-REQ-9), not more rows in this function.
///
/// **Both encodings of the same byte resolve to the same entry.** A deck
/// may author the raw byte (`U+00D8`, the legacy GDI convention this
/// fixture uses) or its PUA-shifted twin (`U+F0D8`); they name one glyph
/// in one font, so they share one row rather than risking two rows
/// drifting apart.
#[must_use]
pub fn known_symbol_font_bullet_outline(
    typeface: &str,
    ch: char,
) -> Option<&'static SymbolBulletOutline> {
    let typeface = typeface.trim_ascii();
    if typeface.eq_ignore_ascii_case("Wingdings 3") {
        // Wingdings 3 raw byte 0x7D (and its PUA twin): the solid
        // right-pointing triangle. The GeomLec1 deck authors it as the
        // level-1 bullet in its own master, so it paints on most of
        // that deck's slides; before this arm existed every one of them
        // painted a `.notdef` box instead.
        return match ch {
            '\u{007D}' | '\u{F07D}' => Some(&WINGDINGS3_RIGHT_TRIANGLE),
            _ => None,
        };
    }
    if !typeface.eq_ignore_ascii_case("Wingdings") {
        return None;
    }
    match ch {
        // Wingdings raw byte 0xD8 (and its PUA twin) — the right-pointing
        // dart. `Test_Examples/pptx/poi_aptia.pptx` slide 3 and 23 more
        // occurrences across `lo_sd_tdf106638` and
        // `poi_aascu.org_workarea_downloadasset.aspx_id=5864`.
        '\u{00D8}' | '\u{F0D8}' => Some(&WINGDINGS_RIGHT_ARROWHEAD),
        // Wingdings raw byte 0x6C (and its PUA twin, 217 occurrences in the
        // corpus) -- the solid disc. `poi_45541_Footer` and its two sibling
        // decks author it as the level-1 bullet of their master, so it
        // paints on 33 ground-truth slides.
        '\u{006C}' | '\u{F06C}' => Some(&WINGDINGS_BLACK_CIRCLE),
        // Wingdings raw byte 0x76 (and its PUA twin) -- four small diamonds.
        // `lo_sd_rightToLeftParagraph`'s right-to-left bullet.
        '\u{0076}' | '\u{F076}' => Some(&WINGDINGS_FOUR_DIAMONDS),
        _ => None,
    }
}

/// GDI's `SYMBOL_CHARSET` — `LOGFONT.CharSet == 2`, the value that
/// declares a record's text bytes to be indices into the *named* face's
/// own internal glyph table rather than characters in any code page.
const SYMBOL_CHARSET: u8 = 2;

/// `Webdings` raw byte `0x6E`'s own mark: the solid disc that fills the
/// whole em square.
///
/// **Where these numbers come from, measured twice.** PowerPoint's own
/// 96-DPI export of `Test_Examples/pptx/poi_45541_Footer.pptx` slide 8
/// (`PPTX_PNG's/poi_45541_Footer/slide8.png`) paints this mark 67 times —
/// 65 feasibility dots in the matrix, two more in the legend key; the
/// first one's ink occupies a `13 x 13` px
/// box — aspect `1.000` — filling `0.834` of it, against `π/4 = 0.785`
/// for a true disc inscribed in its own bounding box (an antialiased
/// 13 px disc thresholded at half coverage reads slightly over π/4, which
/// is what that 0.834 is). A real `webdings.ttf`'s `uniF06E` outline —
/// read only to confirm that measurement, not to source it — is four
/// quadratic arcs whose extremes are `x = 0..2048` and `y = -410..1638`
/// on a 2048-unit em, i.e. a circle of radius `1024` centred on
/// `(1024, 614)`: exactly the ellipse inscribed in the box below. Two
/// independent measurements of the same shape agreeing is also the proof
/// that PowerPoint paints this byte literally, with no remap in between.
const WEBDINGS_FILLED_CIRCLE: xenon_raster::wmf::SymbolMark =
    xenon_raster::wmf::SymbolMark::FilledEllipse {
        x0: 0,
        y0: -410,
        x1: 2048,
        y1: 1638,
    };

/// `Webdings` raw byte `0x67`'s own mark: the solid square that fills the
/// whole em square.
///
/// **Measured the same two ways** as [`WEBDINGS_FILLED_CIRCLE`]. In
/// PowerPoint's own export of `poi_45541_Footer.pptx` slide 8 this mark
/// is the legend's "Non-Feasible Structures" swatch: `24 x 22` px of ink
/// filling `1.0000` of its own bounding box (the 22 is the legend box's
/// own rule cropping the bottom two rows, not the glyph). A real
/// `webdings.ttf`'s `uniF067` is a single four-vertex contour,
/// `(2048, -410) (0, -410) (0, 1638) (2048, 1638)` — the same box,
/// exactly.
const WEBDINGS_FILLED_SQUARE: xenon_raster::wmf::SymbolMark =
    xenon_raster::wmf::SymbolMark::FilledRect {
        x0: 0,
        y0: -410,
        x1: 2048,
        y1: 1638,
    };

/// The two `Webdings` bytes this engine reproduces, in byte order.
const WEBDINGS_METAFILE_MARKS: &[(u8, xenon_raster::wmf::SymbolMark)] = &[
    (0x67, WEBDINGS_FILLED_SQUARE),
    (0x6E, WEBDINGS_FILLED_CIRCLE),
];

/// Confirmed, root-caused, **deliberately per-glyph** geometry for the
/// legacy Windows-GDI "symbol font raw byte" convention as it appears
/// inside a *metafile* — a `META_CREATEFONTINDIRECT` naming a symbol face
/// with `LOGFONT.CharSet == SYMBOL_CHARSET`, whose `META_EXTTEXTOUT`
/// bytes then index that face's own glyph table.
///
/// This is the metafile sibling of
/// [`known_symbol_font_bullet_outline`]'s `a:buChar` table, and it is
/// **not** a Wingdings/Wingdings 2/Wingdings 3/Webdings/Symbol codepoint
/// map; the limit that function's own doc comment states applies here
/// verbatim and for the same reason.
///
/// **The confirmed bug this closes.** `Test_Examples/pptx/
/// poi_45541_Footer.pptx` slide 8 — and its two byte-identical twins,
/// `poi_45541_Header.pptx` slide 8 and `poi_45545_Comment.pptx` slide 8 —
/// is one `p:graphicFrame` holding a `p:oleObj progId="PowerPoint.Slide.8"`.
/// The engine never decodes that OLE payload (`crate::vml`'s own
/// "recognize, don't decode" posture); what it paints is the legacy VML
/// preview the slide's rels chain reaches, `ppt/media/image2.wmf`. That
/// metafile creates 29 `LOGFONT`s, of which 11 name `Webdings` with
/// `CharSet = 2`, and draws 68 single-byte `META_EXTTEXTOUT` records
/// through them: 67 of byte `0x6E` (65 feasibility dots in the matrix
/// and two more in the legend key) and one of byte `0x67` (the legend's
/// grey swatch). This engine bundles no
/// symbol face, so `xenon_core::render`'s own resolver substituted a
/// bundled text family and `xenon_raster::wmf::paint_ext_text` painted
/// each byte as the Latin-1 character it numerically equals — a literal
/// letter `n` in every cell of the matrix and a letter `g` in the legend.
///
/// **A corpus census decided the scope, not taste.** Every `.wmf` and
/// `.emf` part of every deck in `Test_Examples` (70 WMF parts, 10 EMF
/// parts) was decoded and every text record attributed to the `LOGFONT`
/// selected when it was drawn. Exactly two `(face, charset, byte)` triples
/// in the whole corpus are symbol-encoded: `Webdings`/`2`/`0x6E` (201
/// draws) and `Webdings`/`2`/`0x67` (3 draws) — the three twins' 68 marks
/// each. No other face in any corpus metafile declares `SYMBOL_CHARSET`
/// at all (the rest are `Arial`, `Times New Roman`, `Segoe UI`,
/// `Microsoft YaHei UI`, `Calibri`, on charsets 0, 1 and 238). So this
/// table is complete with respect to what this corpus can verify, and
/// every further row would be an unverifiable guess.
///
/// **Deliberately left unmapped, and why.** Every other `Webdings` byte;
/// every `Wingdings`, `Wingdings 2`, `Wingdings 3` and `Symbol` byte in a
/// metafile; and the PUA-shifted (`U+F0NN`) spelling a UTF-16 EMF text
/// record would use for the same convention. None is drawn anywhere in
/// this corpus, so none can be measured against a real PowerPoint render,
/// and a row no fixture exercises is exactly the speculative hardcoding
/// `CLAUDE.md` rejects. Note also what being PUA tells you: the
/// *encoding*, and nothing whatever about the *shape*.
///
/// `charset` is the record's own `LOGFONT.CharSet` byte. Only
/// [`SYMBOL_CHARSET`] reaches the table: a `LOGFONT` that names
/// `Webdings` on a text charset is declaring its bytes to be ordinary
/// characters, and this engine takes it at its word rather than
/// overriding it from the face name.
#[must_use]
pub fn known_symbol_font_metafile_marks(
    typeface: &str,
    charset: u8,
) -> Option<xenon_raster::wmf::SymbolMarks> {
    if charset != SYMBOL_CHARSET {
        return None;
    }
    if typeface.trim_ascii().eq_ignore_ascii_case("Webdings") {
        return Some(WEBDINGS_METAFILE_MARKS);
    }
    None
}

// ===================== Host font tier (LR-REQ-24) =======================

/// Whether the **opt-in host-font tier** is active for this process
/// (LR-REQ-24: "host fonts only if explicitly enabled").
///
/// **Off unless `XENON_HOST_FONTS` is set to `1` or `true`.** Reading the
/// policy from an environment variable rather than a render-call parameter
/// follows this crate's own existing precedent for process-scoped engine
/// policy (`XENON_LOG`, `crate::obs::parse_xenon_log_level`) and keeps
/// [`crate::render::render_slide_png_with_theme`]'s signature — and its
/// ~100 existing call sites — untouched.
///
/// **Why opt-in, permanently.** Activating host fonts deliberately breaks
/// two properties this engine otherwise guarantees:
/// - **LR-INV-2 determinism (Hard)**: the same deck renders byte-identical
///   PNG bytes everywhere. Host fonts make output depend on which fonts
///   the *machine* happens to have installed, so two machines can
///   legitimately disagree. With the default (disabled), only the four
///   bundled Croscore faces are ever reachable and determinism holds
///   exactly as before this tier existed.
/// - **FONT-REQ-1(b) conformance**: the conformance program's canonical
///   FontSet is `engine-only`; host fonts are excluded from it by
///   specification. A conformance run must never set this variable.
///
/// What it buys, in exchange: a deck that names a real installed typeface
/// this engine has no bundled substitute for (PowerPoint's own
/// `Calibri Light` title default being the motivating case — no bundled
/// family has a Light weight at all) renders in that *actual* face
/// instead of a metric-compatible-but-visibly-different stand-in.
///
/// Read once and cached for the process (`OnceLock`): a mid-run
/// environment change can never make one slide of a deck resolve
/// differently from the next.
#[must_use]
pub fn host_fonts_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        matches!(
            std::env::var("XENON_HOST_FONTS").as_deref(),
            Ok("1") | Ok("true")
        )
    })
}

/// One indexed host face: its own family name (as read from the font's own
/// `name` table, lowercased for matching), its bold/italic flags (from
/// `OS/2.fsSelection`, not from filename or subfamily-string guessing),
/// and its leaked bytes.
type HostFaceEntry = (String, bool, bool, &'static [u8]);

/// Platform font directories scanned by [`host_font_index`]. Deliberately
/// a fixed, documented list rather than a configurable search path: this
/// is a best-effort convenience tier, and an unbounded caller-supplied
/// path would be a real security surface (SEC-REQ-8's font-parsing
/// containment applies to whatever bytes land here).
fn host_font_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if cfg!(windows) {
        if let Ok(win) = std::env::var("SystemRoot") {
            dirs.push(std::path::PathBuf::from(win).join("Fonts"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(
                std::path::PathBuf::from(local)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Fonts"),
            );
        }
    } else if cfg!(target_os = "macos") {
        dirs.push(std::path::PathBuf::from("/System/Library/Fonts"));
        dirs.push(std::path::PathBuf::from("/Library/Fonts"));
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(std::path::PathBuf::from(home).join("Library/Fonts"));
        }
    } else {
        dirs.push(std::path::PathBuf::from("/usr/share/fonts"));
        dirs.push(std::path::PathBuf::from("/usr/local/share/fonts"));
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(std::path::PathBuf::from(&home).join(".local/share/fonts"));
            dirs.push(std::path::PathBuf::from(&home).join(".fonts"));
        }
    }
    dirs
}

/// Read one face's own family name and bold/italic flags from real font
/// bytes. Family name prefers the **legacy family (`name` ID 1)** and
/// falls back to the typographic family (ID 16) — deliberately that way
/// round, and load-bearing for the motivating case: Microsoft ships
/// `Calibri Light` with ID 1 = `"Calibri Light"` but ID 16 = `"Calibri"`
/// (the RIBBI-overflow convention, where the weight moves into the
/// typographic *subfamily* ID 17). Preferring ID 16 collapses that face
/// onto plain Calibri's own key, where the regular weight claims it first
/// and the Light face becomes unreachable — observed directly on this
/// machine before this preference was corrected. ID 1 is also the name
/// OOXML's own `a:latin@typeface` matches (`typeface="Calibri Light"`),
/// so it is the right key for resolving a deck's authored font anyway.
///
/// Bold/italic come from `OS/2.fsSelection` (bit 0 italic, bit 5 bold)
/// rather than from parsing the subfamily string, which is localized and
/// inconsistent across vendors. `None` for bytes that do not parse as a
/// font at all, or that carry no usable family name — REL-REQ-5: never
/// panics on whatever arbitrary files a font directory happens to
/// contain.
fn read_host_face_identity(bytes: &[u8]) -> Option<(String, bool, bool)> {
    use skrifa::raw::TableProvider;
    let font = skrifa::FontRef::new(bytes).ok()?;
    let name = font.name().ok()?;
    let mut legacy_family: Option<String> = None;
    let mut typographic_family: Option<String> = None;
    for record in name.name_record() {
        let id = record.name_id.get().to_u16();
        if id != 1 && id != 16 {
            continue;
        }
        let Ok(s) = record.string(name.string_data()) else {
            continue;
        };
        let value = s.chars().collect::<String>();
        if value.is_empty() {
            continue;
        }
        if id == 16 {
            typographic_family.get_or_insert(value);
        } else {
            legacy_family.get_or_insert(value);
        }
    }
    let family = legacy_family.or(typographic_family)?;
    let fs_selection = font.os2().ok().map_or(0, |os2| os2.fs_selection().bits());
    let italic = fs_selection & 0x0001 != 0;
    let bold = fs_selection & 0x0020 != 0;
    Some((family.to_lowercase(), bold, italic))
}

/// Build (once per process) the index of installed faces the host tier can
/// resolve against. Scans [`host_font_dirs`] non-recursively for
/// `.ttf`/`.otf` files, reads each one's own identity
/// ([`read_host_face_identity`]), and leaks the bytes so resolution can
/// hand out `&'static [u8]` exactly like the bundled faces do.
///
/// **The leak is bounded and deliberate**: one allocation per distinct
/// font file that actually parsed, once, for the life of the process —
/// the same lifetime `include_bytes!` gives the bundled faces, reached
/// the only way safe Rust can reach it for runtime-loaded data. Nothing
/// here grows per render.
///
/// Only ever called when [`host_fonts_enabled`] is true, so a default
/// (bundled-only) run never pays the directory scan or the leak.
/// `.ttc`/`.otc` collections are skipped — a collection needs per-face
/// indexing this slice does not implement, and silently indexing only its
/// first face would be worse than not indexing it at all.
fn host_font_index() -> &'static [HostFaceEntry] {
    static INDEX: std::sync::OnceLock<Vec<HostFaceEntry>> = std::sync::OnceLock::new();
    INDEX.get_or_init(|| {
        let mut out: Vec<HostFaceEntry> = Vec::new();
        for dir in host_font_dirs() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            // Sorted by path so the index -- and therefore which face wins
            // a duplicate (family, bold, italic) key -- is identical across
            // runs on the same machine, rather than depending on the
            // filesystem's own enumeration order.
            let mut paths: Vec<std::path::PathBuf> =
                entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for path in paths {
                let is_font = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"));
                if !is_font {
                    continue;
                }
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                let Some((family, bold, italic)) = read_host_face_identity(&bytes) else {
                    continue;
                };
                if out
                    .iter()
                    .any(|(f, b, i, _)| f == &family && *b == bold && *i == italic)
                {
                    continue; // first match wins, deterministically
                }
                let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
                out.push((family, bold, italic, leaked));
            }
        }
        out
    })
}

/// Resolve `typeface` against the real installed faces, at the requested
/// bold/italic — LR-REQ-24's own host tier, and LR-REQ-28 step 1's exact
/// family match performed against host faces rather than bundled ones.
///
/// Always `None` when [`host_fonts_enabled`] is false, so every caller can
/// call this unconditionally and get the bundled-only behavior by default.
/// Also `None` when no installed face carries that exact family name at
/// that exact weight/style — callers fall back to
/// [`resolve_face`]'s bundled substitution, never to a different host face
/// (a near-miss host font would be a worse, less predictable answer than
/// the documented metric-compatible substitute).
#[must_use]
pub fn host_face(typeface: &str, bold: bool, italic: bool) -> Option<&'static [u8]> {
    if !host_fonts_enabled() {
        return None;
    }
    let wanted = typeface.trim_ascii().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    host_font_index()
        .iter()
        .find(|(family, b, i, _)| family == &wanted && *b == bold && *i == italic)
        .map(|&(_, _, _, bytes)| bytes)
}

// ================= FontSet construction (LR-REQ-24..30) =================

use std::borrow::Cow;

use xenon_raster::backend::{ItalicCorrection, SymbolBulletOutline};

use sha2::{Digest, Sha256};

/// `OS/2.fsType` bit: restricted embedding — never loaded, per LR-REQ-25/
/// LR-REQ-30 and SPEC-16's fsType rights matrix.
pub const FS_TYPE_RESTRICTED: u16 = 0x0002;
/// `OS/2.fsType` bit: preview & print embedding.
pub const FS_TYPE_PREVIEW_PRINT: u16 = 0x0004;
/// `OS/2.fsType` bit: editable embedding.
pub const FS_TYPE_EDITABLE: u16 = 0x0008;
/// `OS/2.fsType` bit: no subsetting (irrelevant in v0.1 — this engine
/// never subsets — recorded for a future embedding feature's gate).
pub const FS_TYPE_NO_SUBSETTING: u16 = 0x0100;
/// `OS/2.fsType` bit: bitmap-only embedding (no scalable outlines).
pub const FS_TYPE_BITMAP_ONLY: u16 = 0x0200;

/// The activation decision [`classify_fs_type`] derives from one face's
/// `OS/2.fsType` bits (LR-REQ-25/LR-REQ-30). This struct only answers the
/// *activation* question ("may [`FontSet::build`] include this face at
/// all") — never a rendering question. SPEC-16 states two fsType tables
/// ("fsType rights matrix" and "fsType handling matrix") that disagree
/// with each other on what the `0x0200` bitmap-only bit means for
/// *rendering* specifically (one says outlines become unavailable and
/// the face is skipped for rendering; the other says outlines are still
/// used with a flag recorded) — both agree the bit does not block
/// *loading* ("Load for layout? yes" in both), which is all this
/// activation-only struct needs to decide, so `bitmap_only` is carried
/// through as plain metadata for a future SPEC-05/`xenon-raster`
/// consumer to interpret, deliberately without resolving which of the
/// two contradictory render-time descriptions is correct.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsTypeDecision {
    /// Whether [`FontSet::build`] may include this face at all.
    /// `false` only when [`FS_TYPE_RESTRICTED`] is set — "most
    /// restrictive wins" when combined with any other bit.
    pub may_activate: bool,
    /// [`FS_TYPE_BITMAP_ONLY`] was set (recorded metadata only; see the
    /// struct doc comment for why this module does not act on it).
    pub bitmap_only: bool,
    /// [`FS_TYPE_NO_SUBSETTING`] was set (recorded metadata only; this
    /// engine never subsets in v0.1, so the bit is currently inert).
    pub no_subsetting: bool,
}

/// Apply the fsType rights matrix (LR-REQ-25/LR-REQ-30) to one face's
/// already-extracted `OS/2.fsType` bits. A pure bit-level classifier,
/// deliberately kept independent of *how* the bits were obtained — a
/// caller-asserted value and a value read from real bytes via
/// [`read_fs_type_from_font_bytes`] both flow through this exact same
/// function.
#[must_use]
pub const fn classify_fs_type(fs_type: u16) -> FsTypeDecision {
    FsTypeDecision {
        may_activate: fs_type & FS_TYPE_RESTRICTED == 0,
        bitmap_only: fs_type & FS_TYPE_BITMAP_ONLY != 0,
        no_subsetting: fs_type & FS_TYPE_NO_SUBSETTING != 0,
    }
}

/// Read a face's real `OS/2.fsType` bits directly from its own font-file
/// bytes (LR-REQ-25/FONT-A1 step 2: "read `OS/2.fsType` before
/// activation") — the real font-byte parsing half of LR-REQ-25 this
/// module's doc comment previously named as missing entirely. Parses
/// under the same vetted `skrifa`/`read-fonts` stack SEC-REQ-8 names as
/// this engine's one font-byte-parsing containment boundary
/// (`dep-intake-004`); a face's `fsType` field sits at a fixed offset
/// inside the `OS/2` table present in every OS/2 table version since v0,
/// so no version-gating is needed to read it.
///
/// Returns `None`, never panics, for: bytes that do not parse as a valid
/// sfnt at all (truncated, corrupt, or simply not font data); and bytes
/// that parse but carry no `OS/2` table (a legal, if unusual, sfnt —
/// `OS/2` is not present in every possible font file, e.g. some bare
/// glyph-only collections). Both cases are indistinguishable from "no
/// rights information available" to a caller, which is the correct
/// posture — `FontSet::build`'s [`classify_fs_type`] call already treats
/// `fs_type: None` as unrestricted (no unenforceable rights claim ⇒ no
/// activation veto), so a caller that cannot determine real rights bits
/// gets the same permissive default a caller that never bothered to
/// check would have gotten under the pre-existing (round-1) contract —
/// this function only ever *adds* real information, never fabricates a
/// negative result into a false restriction.
#[must_use]
pub fn read_fs_type_from_font_bytes(bytes: &[u8]) -> Option<u16> {
    use skrifa::raw::TableProvider;
    let font = skrifa::FontRef::new(bytes).ok()?;
    font.os2().ok().map(|os2| os2.fs_type())
}

/// Which precedence tier a [`FontCandidate`] belongs to (LR-REQ-24):
/// embedded fonts first, this engine's own bundled Croscore set next,
/// host fonts last and only when explicitly enabled (and even then,
/// excluded from conformance runs per FONT-REQ-1(b) — a concern for the
/// conformance-program caller, not this module).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontSource {
    /// A `p:embeddedFont` part from the document itself.
    Embedded,
    /// One of this engine's own vendored Croscore faces.
    EngineBundled,
    /// A host-system font, only ever present when the caller explicitly
    /// opts in (`allow_host_fonts`) and supplies pre-discovered
    /// candidates — this module does not discover host fonts itself.
    Host,
}

/// One candidate face offered to [`FontSet::build`], before activation
/// is decided.
#[derive(Debug, Clone)]
pub struct FontCandidate {
    /// The face's family name (as read from the font, or the bundled
    /// family name for engine-bundled candidates).
    pub family: String,
    /// Bold weight flag (matches [`carlito_face`]/[`resolve_face`]'s own
    /// `bold` axis).
    pub bold: bool,
    /// Italic style flag.
    pub italic: bool,
    /// The face's own font-file bytes.
    pub bytes: Cow<'static, [u8]>,
    /// Which precedence tier this candidate belongs to.
    pub source: FontSource,
    /// Already-extracted `OS/2.fsType` bits, or `None` for engine-
    /// bundled candidates (this engine's own vendored, redistribution-
    /// cleared OFL faces are not subject to an embedding-rights check —
    /// there is no third-party embedding permission to check).
    pub fs_type: Option<u16>,
}

impl FontCandidate {
    /// Build an [`Embedded`](FontSource::Embedded) candidate from a real
    /// embedded font part's own bytes, deriving `fs_type` via
    /// [`read_fs_type_from_font_bytes`] rather than trusting a
    /// caller-asserted value — the real, end-to-end LR-REQ-25 path a
    /// future `p:embeddedFont`-ingestion caller should use: real bytes
    /// in, a real parsed `OS/2.fsType` out, feeding
    /// [`classify_fs_type`]'s activation decision downstream in
    /// [`FontSet::build`] unchanged. `family`/`bold`/`italic` still come
    /// from the caller (SPEC-16's "Embedded font part formats" section
    /// documents that PowerPoint itself trusts the `p:embeddedFont`
    /// slot, not a re-derivation from the face's own `name`/`OS/2`
    /// tables, for bold/italic classification) — only the *rights* bits
    /// are read from the bytes themselves, matching FONT-A1 step 2's own
    /// scope exactly, not a general metadata-from-bytes constructor.
    #[must_use]
    pub fn embedded_with_parsed_fs_type(
        family: String,
        bold: bool,
        italic: bool,
        bytes: Cow<'static, [u8]>,
    ) -> Self {
        let fs_type = read_fs_type_from_font_bytes(&bytes);
        Self {
            family,
            bold,
            italic,
            bytes,
            source: FontSource::Embedded,
            fs_type,
        }
    }
}

/// Why [`FontSet::build`] excluded a candidate — recorded in
/// [`FontSet::diagnostics`] rather than silently dropped (SPEC-16
/// FONT-REQ-6's "every rejection has a diagnostic" posture, applied at
/// the FontSet-construction layer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontRejectReason {
    /// [`FS_TYPE_RESTRICTED`] was set; the face was never activated.
    EmbeddingRestricted,
}

/// One rejected [`FontCandidate`], recorded instead of silently dropped.
#[derive(Debug, Clone)]
pub struct FontSetDiagnostic {
    /// The rejected candidate's family name.
    pub family: String,
    /// The rejected candidate's bold flag.
    pub bold: bool,
    /// The rejected candidate's italic flag.
    pub italic: bool,
    /// Why it was rejected.
    pub reason: FontRejectReason,
}

/// One activated face inside a built [`FontSet`], in resolution-
/// precedence order (LR-REQ-24) alongside its own decided activation
/// metadata.
#[derive(Debug, Clone)]
pub struct FontSetEntry {
    /// The face's family name.
    pub family: String,
    /// Bold weight flag.
    pub bold: bool,
    /// Italic style flag.
    pub italic: bool,
    /// Which precedence tier this face came from.
    pub source: FontSource,
    /// The face's own font-file bytes.
    pub bytes: Cow<'static, [u8]>,
    /// SHA-256 of `bytes`, independently recomputed here (not merely
    /// trusted from a caller-supplied value) — feeds
    /// [`FontSet::fingerprint`] (LR-REQ-26).
    pub sha256: [u8; 32],
    /// [`FsTypeDecision::bitmap_only`] for this face (`false` for
    /// engine-bundled faces, which carry no `fsType`).
    pub bitmap_only: bool,
    /// [`FsTypeDecision::no_subsetting`] for this face.
    pub no_subsetting: bool,
}

/// Which of LR-REQ-28's six resolution steps produced a
/// [`FontResolution`] — the three this module implements. See the
/// module doc comment for which of the other three steps are not yet
/// implemented and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontResolutionStep {
    /// Step 1: exact family name match (case-insensitive, trimmed)
    /// against an activated face's own family, at the requested
    /// bold/italic.
    ExactFamilyMatch,
    /// Step 3: fontmap substitution via [`family_for_typeface`]
    /// (LR-REQ-27's pure table-driven substitution).
    FontmapSubstitution,
    /// Step 6: last-resort face (Carlito Regular, always present in the
    /// bundled set) — reached only when neither of the above matched.
    LastResort,
}

/// The outcome of [`FontSet::resolve`]: which activated face to use, and
/// which resolution step found it (for provenance/diagnostics, mirroring
/// SPEC-16's worked examples).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontResolution {
    /// Index into the resolving [`FontSet`]'s own [`FontSet::faces`].
    pub face_index: usize,
    /// Which resolution step produced this match.
    pub step: FontResolutionStep,
}

/// The five bundled families' engine-bundled candidates, in a fixed
/// canonical order (Carlito, Tinos, Cousine, Caladea, Liberation Sans;
/// each family's own four weights in Regular/Bold/Italic/BoldItalic
/// order) — the LR-REQ-24 "engine fonts" precedence tier's fixed
/// contents.
///
/// Liberation Sans is **appended**, not inserted: the four Croscore
/// families keep the exact face indices they had before
/// `font-intake-004`, so nothing that already resolved to a given index
/// resolves differently now. The family-name strings are the faces' own
/// real `name`-table family names (`"Liberation Sans"`, with its space),
/// because [`FontSet::resolve`]'s step 1 matches a *requested* family
/// name against them directly.
fn engine_bundled_candidates() -> Vec<FontCandidate> {
    const FAMILIES: [(&str, FontFamily); 5] = [
        ("Carlito", FontFamily::Carlito),
        ("Tinos", FontFamily::Tinos),
        ("Cousine", FontFamily::Cousine),
        ("Caladea", FontFamily::Caladea),
        ("Liberation Sans", FontFamily::LiberationSans),
    ];
    const WEIGHTS: [(bool, bool); 4] = [(false, false), (true, false), (false, true), (true, true)];
    let mut out = Vec::with_capacity(FAMILIES.len() * WEIGHTS.len());
    for (name, family) in FAMILIES {
        for (bold, italic) in WEIGHTS {
            out.push(FontCandidate {
                family: name.to_string(),
                bold,
                italic,
                bytes: Cow::Borrowed(resolve_face(family, bold, italic)),
                source: FontSource::EngineBundled,
                fs_type: None,
            });
        }
    }
    out
}

/// LR-REQ-26: "ordered SHA-256 fingerprint" = SHA-256 over the *sorted*
/// list of (face file SHA-256, activation flags) — sorted, not
/// insertion-order, so the fingerprint depends only on *which* faces
/// (with which activation flags) ended up in the set, never on the order
/// candidates happened to be supplied in (FONT-A1 step 5).
fn compute_fingerprint(faces: &[FontSetEntry]) -> String {
    let mut items: Vec<(String, u8)> = faces
        .iter()
        .map(|f| {
            let hex: String = f.sha256.iter().map(|b| format!("{b:02x}")).collect();
            let mut flags = 0u8;
            if f.bitmap_only {
                flags |= 0b0000_0001;
            }
            if f.no_subsetting {
                flags |= 0b0000_0010;
            }
            (hex, flags)
        })
        .collect();
    items.sort();
    let mut hasher = Sha256::new();
    for (hex, flags) in &items {
        hasher.update(hex.as_bytes());
        hasher.update([*flags]);
    }
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// A resolved, immutable set of activated font faces (LR-REQ-24..30):
/// the FontSet type SPEC-04 §"FontSet and font resolution" and SPEC-16's
/// FONT-A1 describe. See the module doc comment for the precise, honest
/// scope of what [`FontSet::build`]/[`FontSet::resolve`] implement.
#[derive(Debug, Clone)]
pub struct FontSet {
    /// Activated faces, in LR-REQ-24 precedence order: embedded first,
    /// then engine-bundled, then host (when enabled) — [`FontSet::resolve`]
    /// depends on this order directly (first precedence match wins).
    pub faces: Vec<FontSetEntry>,
    /// Rejected candidates, recorded rather than silently dropped.
    pub diagnostics: Vec<FontSetDiagnostic>,
    /// LR-REQ-26's ordered SHA-256 fingerprint, as a lowercase hex
    /// string — depends only on the activated set's content, never on
    /// candidate input order (see [`compute_fingerprint`]).
    pub fingerprint: String,
}

impl FontSet {
    /// Build a [`FontSet`] from `embedded` candidates (always included,
    /// gated by their own `fsType`), this engine's fixed bundled set
    /// (always included, never gated), and `host` candidates (included
    /// only when `allow_host_fonts` is true — LR-REQ-24: "host fonts
    /// only if explicitly enabled"; this module performs no host-font
    /// *discovery* of its own, so `host` must already be pre-discovered
    /// by the caller).
    #[must_use]
    pub fn build(
        embedded: &[FontCandidate],
        allow_host_fonts: bool,
        host: &[FontCandidate],
    ) -> Self {
        let mut candidates: Vec<FontCandidate> =
            Vec::with_capacity(embedded.len() + 16 + host.len());
        candidates.extend(embedded.iter().cloned());
        candidates.extend(engine_bundled_candidates());
        if allow_host_fonts {
            candidates.extend(host.iter().cloned());
        }

        let mut faces = Vec::with_capacity(candidates.len());
        let mut diagnostics = Vec::new();
        for candidate in candidates {
            let decision = candidate.fs_type.map_or(
                FsTypeDecision {
                    may_activate: true,
                    bitmap_only: false,
                    no_subsetting: false,
                },
                classify_fs_type,
            );
            if !decision.may_activate {
                diagnostics.push(FontSetDiagnostic {
                    family: candidate.family,
                    bold: candidate.bold,
                    italic: candidate.italic,
                    reason: FontRejectReason::EmbeddingRestricted,
                });
                continue;
            }
            let mut hasher = Sha256::new();
            hasher.update(&candidate.bytes);
            let digest = hasher.finalize();
            let mut sha256 = [0u8; 32];
            sha256.copy_from_slice(&digest);
            faces.push(FontSetEntry {
                family: candidate.family,
                bold: candidate.bold,
                italic: candidate.italic,
                source: candidate.source,
                bytes: candidate.bytes,
                sha256,
                bitmap_only: decision.bitmap_only,
                no_subsetting: decision.no_subsetting,
            });
        }

        let fingerprint = compute_fingerprint(&faces);
        Self {
            faces,
            diagnostics,
            fingerprint,
        }
    }

    /// FONT-REQ-1(b)'s canonical `engine-only` conformance FontSet: no
    /// embedded candidates, host fonts disabled.
    #[must_use]
    pub fn default_engine_only() -> Self {
        Self::build(&[], false, &[])
    }

    /// LR-REQ-28's six-step resolution order, the three steps this
    /// module implements (see the module doc comment for the other
    /// three): (1) exact family match at the requested bold/italic,
    /// first precedence match wins; (3) fontmap substitution via
    /// [`family_for_typeface`]; (6) last-resort (Carlito Regular).
    /// Returns `None` only when the FontSet has no activated faces at
    /// all.
    #[must_use]
    pub fn resolve(
        &self,
        requested_family: &str,
        bold: bool,
        italic: bool,
    ) -> Option<FontResolution> {
        let trimmed = requested_family.trim_ascii();

        // Step 1: exact family match. `.find()` over `self.faces` in its
        // own precedence order gives first-match-wins semantics
        // directly -- an embedded face must never be shadowed by a
        // same-named engine-bundled face that merely appears later in
        // `faces`.
        if let Some(index) = self.faces.iter().position(|f| {
            f.family.eq_ignore_ascii_case(trimmed) && f.bold == bold && f.italic == italic
        }) {
            return Some(FontResolution {
                face_index: index,
                step: FontResolutionStep::ExactFamilyMatch,
            });
        }

        // Step 3: fontmap substitution (LR-REQ-27), reusing the existing
        // table-driven mapping.
        let mapped_family = match family_for_typeface(trimmed) {
            FontFamily::Carlito => "Carlito",
            FontFamily::Tinos | FontFamily::TinosPalatino => "Tinos",
            FontFamily::Cousine => "Cousine",
            FontFamily::Caladea | FontFamily::CaladeaCambria => "Caladea",
            FontFamily::LiberationSans | FontFamily::LiberationSansCenturyGothic => {
                "Liberation Sans"
            }
            FontFamily::DejaVuSans | FontFamily::DejaVuSansLucida => "DejaVu Sans",
        };
        if let Some(index) = self.faces.iter().position(|f| {
            f.family.eq_ignore_ascii_case(mapped_family) && f.bold == bold && f.italic == italic
        }) {
            return Some(FontResolution {
                face_index: index,
                step: FontResolutionStep::FontmapSubstitution,
            });
        }

        // Step 6: last resort -- Carlito Regular, always present in the
        // bundled set built by `Self::build`. Falls further back to
        // whatever the first activated face is, for a hand-built
        // `FontSet` (e.g. in tests) that omits Carlito entirely.
        if let Some(index) = self
            .faces
            .iter()
            .position(|f| f.family.eq_ignore_ascii_case("Carlito") && !f.bold && !f.italic)
        {
            return Some(FontResolution {
                face_index: index,
                step: FontResolutionStep::LastResort,
            });
        }
        if self.faces.is_empty() {
            None
        } else {
            Some(FontResolution {
                face_index: 0,
                step: FontResolutionStep::LastResort,
            })
        }
    }
}

/// The fixed order [`face_covering_text`] tries the bundled families in
/// when a run's own preferred face cannot render its text. Fixed, and
/// fixed *here*, because the whole engine is deterministic: the same
/// document must resolve the same face on every machine and every build,
/// so this can never become "whichever family the host happens to offer"
/// or an iteration order derived from a map.
///
/// Carlito first (the engine's own default substitute), then the other
/// three in the order `font-intake-003` vendored them, then Liberation
/// Sans last in the order `font-intake-004` vendored it.
///
/// **Appended, not inserted, on purpose.** This is the *coverage*
/// fallback — which face to try when a run's own preferred one shapes
/// its text entirely to `.notdef` — not the typeface-name substitution
/// table, and the two must not be conflated. Putting Liberation Sans
/// anywhere but last would re-decide existing fallbacks that are already
/// measured and tested (the Hebrew fixture's own Carlito→Tinos hop
/// below); putting it last adds a fifth family's coverage without
/// changing a single resolution that already had an answer.
const FALLBACK_FAMILIES: [FontFamily; 5] = [
    FontFamily::Carlito,
    FontFamily::Tinos,
    FontFamily::Cousine,
    FontFamily::Caladea,
    FontFamily::LiberationSans,
];

/// Whether `font_bytes` can render **every** character of `text` — that
/// is, whether shaping it produces no `.notdef` (glyph id 0).
///
/// Asks the shaper rather than parsing a `cmap` directly, deliberately:
/// `.notdef` is the real, post-shaping answer to "can this face draw
/// this?", and it is the exact condition that produces the visible
/// defect (a real font's `.notdef` is a paintable box, not an empty
/// outline — see [`xenon_layout::shape::shapeable_text`]'s own doc
/// comment, which already relies on that fact for Tab). It also reuses
/// the one shaping stack this engine has instead of adding a second,
/// independently-wrong coverage model beside it.
///
/// Unparseable font bytes (REL-REQ-5, never true for the four bundled,
/// tested families) count as "does not cover" rather than panicking.
fn face_covers_text(font_bytes: &'static [u8], text: &str) -> bool {
    let shapeable = xenon_layout::shape::shapeable_text(text);
    match xenon_layout::shape::Shaper::shape(
        &xenon_layout::shape::RustybuzzShaper,
        font_bytes,
        &shapeable,
    ) {
        Some(shaped) => shaped.glyphs.iter().all(|g| g.glyph_id != 0),
        None => false,
    }
}

/// Whether `font_bytes` can draw **nothing at all** of `text` — every one
/// of its non-whitespace characters shapes to `.notdef`.
///
/// This is the gate [`face_covering_text`] falls back on, and it is
/// deliberately much stricter than "some character is missing". A run
/// mixing scripts — a Latin sentence with one Hebrew word — must keep its
/// own face: re-facing the whole run to reach that one word would
/// silently change the font of all the Latin text around it, which is
/// both wrong and a real behaviour change for documents that render
/// correctly today. Measured: allowing the looser gate re-faced this
/// crate's own mixed-script BiDi fixture text (`"Hello שלום 123 world"`)
/// off Carlito, moving every Latin advance and re-splitting the wrapped
/// line. PowerPoint's own answer is per-character fallback; the honest
/// subset of that is "swap only when the face is useless for this run",
/// which is exactly the fixture's own case (two runs of pure Hebrew).
///
/// Whitespace is excluded because every bundled face maps U+0020 to a
/// real glyph, so a single space would otherwise make a wholly-unrenderable
/// run look partly renderable. Text with no non-whitespace character at
/// all is `false` — there is nothing to fail to draw.
fn face_draws_nothing_of(font_bytes: &'static [u8], text: &str) -> bool {
    let visible: String = xenon_layout::shape::shapeable_text(text)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if visible.is_empty() {
        return false;
    }
    match xenon_layout::shape::Shaper::shape(
        &xenon_layout::shape::RustybuzzShaper,
        font_bytes,
        &visible,
    ) {
        Some(shaped) => !shaped.glyphs.is_empty() && shaped.glyphs.iter().all(|g| g.glyph_id == 0),
        None => true,
    }
}

/// `preferred` when it can render every character of `text`; otherwise —
/// and **only when it can render none of it** ([`face_draws_nothing_of`])
/// — the first face in [`FALLBACK_FAMILIES`] (at the same `bold`/`italic`)
/// that can; otherwise `preferred` unchanged.
///
/// **This closes the one named-but-unimplemented half of LR-REQ-28 step
/// 5** (script-ranked fallback) that this module's own doc comment
/// records as "needs per-face cmap/script-coverage data this module has
/// no way to compute" — it does now, through the shaper, without a
/// second parser. Deliberately narrower than a real per-character
/// fallback chain: the decision is made **once per run**, so a run mixing
/// a covered and an uncovered script still resolves to a single face and
/// keeps `.notdef` for the uncovered part. A per-character split needs
/// run subdivision at script boundaries (`xenon_layout::itemize`), which
/// is a separate, larger change; this is the whole-run step, named, not a
/// silent approximation.
///
/// Real fixture: `Test_Examples/pptx/lo_oox_tdf125085_WordArtFontTheme.pptx`
/// slide1's two `lang="he-IL"` runs. Nothing in them names a typeface, so
/// they resolve to Carlito, which has no Hebrew at all — every one of
/// their ten characters painted as a `.notdef` box. Tinos and Cousine
/// each cover all ten (verified against their real `cmap` tables, and by
/// the test below), so Tinos wins the fixed order and the words render.
///
/// **Costs one extra shaping only for non-ASCII text.** All four bundled
/// families cover every printable ASCII character — proven by
/// `every_bundled_face_covers_printable_ascii` below, not assumed — so
/// ASCII text (every Latin-script fixture in the corpus) short-circuits
/// before shaping anything.
#[must_use]
pub fn face_covering_text(
    preferred: &'static [u8],
    text: &str,
    bold: bool,
    italic: bool,
) -> &'static [u8] {
    if text.is_ascii() || face_covers_text(preferred, text) {
        return preferred;
    }
    if !face_draws_nothing_of(preferred, text) {
        return preferred;
    }
    for family in FALLBACK_FAMILIES {
        let candidate = resolve_face(family, bold, italic);
        if face_covers_text(candidate, text) {
            return candidate;
        }
    }
    preferred
}

/// One character of a legacy SYMBOL font (`a:rPr/a:sym`) in a TEXT run, and what this engine sets in its place.
///
/// **Not the bullet table's job.** [`known_symbol_font_bullet_outline`] and [`known_symbol_font_bullet_glyph_substitute`] answer for an
/// `a:buChar`. A text run names its symbol font in `a:sym` and holds the glyph as a private-use character, `U+F000 | code` (`U+F0E0` is byte
/// `0xE0` of Wingdings). No bundled face has those, so the run painted `.notdef` and advanced by the box's width, which moved the rest of
/// the line (`lo_sd_tdf106638`: 7 px; `GeomLec1` slide 7: the whole second half of a line).
///
/// **Two entries, both measured on a real fixture, the same policy as the bullet table** (one confirmed, pixel-diffed case at a time, never a
/// bulk transcription of a symbol font's encoding):
///
/// | font | code | glyph | stand-in | real advance | fixture |
/// | --- | --- | --- | --- | --- | --- |
/// | Wingdings | `U+F0E0` | right arrow | DejaVu Sans `U+2192` | 2006 / 2048 em | `lo_sd_tdf106638` slide 1 |
/// | Symbol | `U+F0DE` | double right arrow | DejaVu Sans `U+21D2` | 2021 / 2048 em | `GeomLec1` slide 7 |
///
/// The stand-in is an arrow of DejaVu Sans (the one bundled face with arrow coverage), chosen against PowerPoint's own arrow on the fixture: every arrow of
/// the Arrows, Dingbats and Miscellaneous Symbols and Arrows blocks was set in the engine as Wingdings' `U+F0E0` and the slide scored, and rasterised at 20 pt
/// and scored by soft IoU against the export's arrow at its best offset. The two disagree: `U+2794` (HEAVY WIDE-HEADED RIGHTWARDS ARROW) has the closest ink
/// (IoU 0.719, against 0.521 for `U+2192`) but sits and sizes worse at the pen position the engine gives it (the slide's arrow region 0.0155 against 0.0143, the
/// whole slide 0.1120 against 0.1107); `U+2192`, a plain right arrow for a plain right arrow, is used because the engine draws it where PowerPoint's arrow is.
/// The advance is the real font's, read once from `wingding.ttf` / `symbol.ttf` offline; nothing of either font ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SymbolStandIn {
    /// The character DejaVu Sans draws instead.
    pub ch: char,
    /// The real glyph's advance in 2,048ths of an em.
    pub advance_2048: u16,
}

/// The [`SymbolStandIn`] for `ch` in the symbol font `typeface` (`a:sym@typeface`), or `None` for every other pair.
#[must_use]
pub fn symbol_font_text_stand_in(typeface: &str, ch: char) -> Option<SymbolStandIn> {
    let t = typeface.trim_ascii();
    if t.eq_ignore_ascii_case("Wingdings") && ch == '\u{F0E0}' {
        Some(SymbolStandIn {
            ch: SYMBOL_ARROW_WINGDINGS,
            advance_2048: 2006,
        })
    } else if t.eq_ignore_ascii_case("Symbol") && ch == '\u{F0DE}' {
        Some(SymbolStandIn {
            ch: SYMBOL_ARROW_SYMBOL,
            advance_2048: 2021,
        })
    } else {
        None
    }
}

/// DejaVu Sans's RIGHTWARDS ARROW, Wingdings' `U+F0E0`.
const SYMBOL_ARROW_WINGDINGS: char = '\u{2192}';
/// DejaVu Sans's RIGHTWARDS DOUBLE ARROW, Symbol's `U+F0DE`.
const SYMBOL_ARROW_SYMBOL: char = '\u{21D2}';

/// `text` with every character that has a [`SymbolStandIn`] in the symbol font `typeface` replaced by it.
#[must_use]
pub fn symbol_font_stand_in_text<'a>(typeface: &str, text: &'a str) -> std::borrow::Cow<'a, str> {
    if !text
        .chars()
        .any(|c| symbol_font_text_stand_in(typeface, c).is_some())
    {
        return std::borrow::Cow::Borrowed(text);
    }
    std::borrow::Cow::Owned(
        text.chars()
            .map(|c| symbol_font_text_stand_in(typeface, c).map_or(c, |s| s.ch))
            .collect(),
    )
}

/// Whether `text` is made of [`SymbolStandIn`] characters and spaces only, with at least one character: the shape of the run PowerPoint writes
/// for a symbol (`U+F0E0` and the space typed after it). A run with letters in it is ordinary text and keeps its own face.
#[must_use]
pub(crate) fn text_is_symbol_stand_ins(text: &str) -> bool {
    let mut any = false;
    for c in text.chars() {
        match c {
            SYMBOL_ARROW_WINGDINGS | SYMBOL_ARROW_SYMBOL => any = true,
            ' ' => {}
            _ => return false,
        }
    }
    any
}

/// The face a symbol run is set in: DejaVu Sans (its Oblique for an italic run) with the stand-in arrows at their real advances and the space
/// at `latin`'s own, built once per `(latin, italic)`.
///
/// PowerPoint sets the symbol in the symbol font and the space typed after it in the run's latin font, so a run `U+F0E0 ` in Arial is the
/// arrow's 2006/2048 em plus Arial's 569/2048; DejaVu's own space (651) would put the sentence after it 2.2 px late at 20 pt, and its own
/// arrow advance (1716) 3.8 px early. Every path that reads the font's advances (shaping, measuring, wrapping, the painter's pen walk)
/// agrees without being told, the way it does for the other derived faces. If an edit cannot be made the unedited DejaVu is returned.
pub(crate) fn symbol_stand_in_face(latin: &'static [u8], italic: bool) -> &'static [u8] {
    use xenon_layout::shape::Shaper;
    static FACES: std::sync::Mutex<std::collections::BTreeMap<(usize, bool), &'static [u8]>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    let base: &'static [u8] = if italic {
        DEJAVU_SANS_ITALIC
    } else {
        DEJAVU_SANS_REGULAR
    };
    let key = (latin.as_ptr() as usize, italic);
    let build = || -> Option<&'static [u8]> {
        let glyph = |text: &str| -> Option<(u16, i64)> {
            let run = xenon_layout::shape::RustybuzzShaper.shape(base, text)?;
            let g = run.glyphs.first()?;
            Some((u16::try_from(g.glyph_id).ok()?, g.x_advance))
        };
        let (latin_upem, _) = xenon_raster::glyph::font_summary(latin)?;
        let space_latin = xenon_layout::shape::RustybuzzShaper
            .shape(latin, " ")?
            .glyphs
            .first()?
            .x_advance;
        let to_2048 = |units: i64| -> Option<u16> {
            u16::try_from((units * 2048 + i64::from(latin_upem) / 2) / i64::from(latin_upem)).ok()
        };
        let wingdings = symbol_font_text_stand_in("Wingdings", '\u{F0E0}')?;
        let symbol = symbol_font_text_stand_in("Symbol", '\u{F0DE}')?;
        let edits = [
            (glyph(&wingdings.ch.to_string())?.0, wingdings.advance_2048),
            (glyph(&symbol.ch.to_string())?.0, symbol.advance_2048),
            (glyph(" ")?.0, to_2048(space_latin)?),
        ];
        let patched = with_advances(base, &edits)?;
        Some(Box::leak(patched.into_boxed_slice()))
    };
    let Ok(mut faces) = FACES.lock() else {
        return base;
    };
    if let Some(&face) = faces.get(&key) {
        return face;
    }
    let face = build().unwrap_or(base);
    faces.insert(key, face);
    face
}

/// The outline correction ([`ItalicCorrection`]) that carries a bundled ITALIC face's glyphs onto where the authored face's own italic draws
/// them, for the authored typefaces whose real italic was measured; `None` for the rest (and the caller applies it to an italic run only).
///
/// **Measured, not assumed.** The bundled italics are metric-compatible with the faces they stand in for, not outline-identical, and they are drawn
/// about a different slant origin: Liberation Sans Italic's ink sits 24 thousandths of an em left of Arial Italic's, Cousine's 66 left of Courier
/// New's, and Carlito and Caladea lean 4 and 3.4 degrees less than Calibri and Cambria. Per face, the real italic installed on the measurement
/// machine and the substitute were both rasterised at 1000 px to the em and, for every Latin letter and digit and every 1/50 em band of its height,
/// the ink's x-centroid compared: `shift_milli_em` is the weighted mean offset left after taking out the slant difference, `shear_milli`
/// that difference from the two faces' declared `post.italicAngle` (tan of the real minus tan of the substitute's, thousandths). The fonts were
/// read only to derive these numbers; nothing of them is copied or shipped.
///
/// **What it was checked against**: `poi_alterman_security.pptx` slide 7's 28 pt Arial italic run -- every glyph of it 0.9 px (24.3 thousandths) left
/// of PowerPoint's export, the same number the table's Arial row says. Upright and bold faces agree to a few thousandths (Arial +2, Times +1,
/// Calibri +1) and need nothing.
///
/// **Lucida Sans Unicode has no italic file at all**: PowerPoint shears the regular, and the stand-in for the slanted run is the regular's
/// stand-in, upright, so the correction is the WHOLE lean, not the difference between two slants. Measured on PowerPoint's own exports of
/// the face at 24, 48 and 96 pt (`gen_width_decks.py` styles `lu_r` / `lu_i` / `lu_bi`, `report_synth_style.py`): the per-row ink centroid of
/// the italic against the regular is a straight line in the height above the baseline, slope 0.342 (0.337 to 0.348 over six strings, 0.338 to
/// 0.345 for bold italic; 18.9 degrees, against DejaVu Oblique's 0.194), intercept under 0.01 em, residual under 0.2 px; the advances do not
/// change. A bold run keeps the regular face ([`authored_face_has_no_bold`]) and takes the same lean.
#[must_use]
pub fn typeface_italic_correction(typeface: &str, bold: bool) -> Option<ItalicCorrection> {
    let t = typeface.trim_ascii();
    // (shift thousandths of an em, shear thousandths): regular italic, then bold italic.
    let (regular, bold_italic): ((i16, i16), (i16, i16)) = if t.eq_ignore_ascii_case("Arial") {
        ((24, 0), (29, 0))
    } else if t.eq_ignore_ascii_case("Times New Roman") {
        ((5, 0), (11, 0))
    } else if t.eq_ignore_ascii_case("Calibri") {
        ((-17, 72), (-18, 72))
    } else if t.eq_ignore_ascii_case("Cambria") {
        ((2, 62), (-5, 62))
    } else if t.eq_ignore_ascii_case("Courier New") {
        ((66, 0), (62, 0))
    } else if t.eq_ignore_ascii_case("Consolas") {
        ((-17, -18), (-17, -18))
    } else if t.eq_ignore_ascii_case("Verdana") {
        ((5, 37), (7, 37))
    } else if t.eq_ignore_ascii_case("Georgia") {
        ((51, -62), (88, -62))
    } else if t.eq_ignore_ascii_case("Trebuchet MS") {
        ((4, 54), (12, 54))
    } else if t.eq_ignore_ascii_case("Segoe UI") {
        ((-8, 90), (10, 90))
    } else if t.eq_ignore_ascii_case("Palatino Linotype") {
        ((42, -117), (58, -117))
    } else if t.eq_ignore_ascii_case("Lucida Sans Unicode") {
        ((0, 342), (0, 342))
    } else {
        return None;
    };
    let (shift_milli_em, shear_milli) = if bold { bold_italic } else { regular };
    Some(ItalicCorrection {
        shift_milli_em,
        shear_milli,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Each bundled italic face draws its glyphs off where the authored face's italic does -- Liberation Sans Italic 24 thousandths of an
    /// em LEFT of Arial Italic's (the 1 px at 28 pt that `poi_alterman_security` slide 7's italic run sat from the export, every glyph of it),
    /// Cousine 66 left of Courier New's -- and the table carries what carries each one back (`shift_milli_em` right, plus `shear_milli`
    /// thousandths of a glyph point's height above the baseline where the two faces' slants differ). Measured from the real faces' ink, band by band.
    #[test]
    fn typeface_italic_correction_carries_the_measured_offsets_of_each_substitute() {
        let c = |t: &str, bold: bool| typeface_italic_correction(t, bold);
        assert_eq!(
            c("Arial", false),
            Some(ItalicCorrection {
                shift_milli_em: 24,
                shear_milli: 0
            })
        );
        assert_eq!(
            c("Arial", true),
            Some(ItalicCorrection {
                shift_milli_em: 29,
                shear_milli: 0
            })
        );
        assert_eq!(
            c("  arial ", false),
            c("Arial", false),
            "trimmed and case-blind"
        );
        assert_eq!(
            c("Calibri", false),
            Some(ItalicCorrection {
                shift_milli_em: -17,
                shear_milli: 72
            })
        );
        assert_eq!(
            c("Courier New", false),
            Some(ItalicCorrection {
                shift_milli_em: 66,
                shear_milli: 0
            })
        );
        assert_eq!(
            c("Courier New", true),
            Some(ItalicCorrection {
                shift_milli_em: 62,
                shear_milli: 0
            })
        );
        // Lucida Sans Unicode has no italic file: PowerPoint shears the regular by 0.342 (measured on its exports) about the baseline and keeps
        // the pen, and the stand-in for the slanted run is upright, so the whole lean is the correction; bold runs take the regular and the same lean.
        for bold in [false, true] {
            assert_eq!(
                c("Lucida Sans Unicode", bold),
                Some(ItalicCorrection {
                    shift_milli_em: 0,
                    shear_milli: 342
                }),
                "{bold}"
            );
        }
        // Not measured (no real italic to measure against): no correction.
        for name in ["Tahoma", "Arial Narrow", "Lucida Sans", "Wingdings", ""] {
            assert_eq!(c(name, false), None, "{name:?}");
        }
    }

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

    #[test]
    fn resolve_face_selects_the_matching_liberation_sans_weight_for_every_bold_italic_combination()
    {
        assert_eq!(
            resolve_face(FontFamily::LiberationSans, false, false),
            LIBERATION_SANS_REGULAR
        );
        assert_eq!(
            resolve_face(FontFamily::LiberationSans, true, false),
            LIBERATION_SANS_BOLD
        );
        assert_eq!(
            resolve_face(FontFamily::LiberationSans, false, true),
            LIBERATION_SANS_ITALIC
        );
        assert_eq!(
            resolve_face(FontFamily::LiberationSans, true, true),
            LIBERATION_SANS_BOLD_ITALIC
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
    fn family_for_typeface_matches_all_eight_mapped_aliases_exactly() {
        assert_eq!(family_for_typeface("Calibri"), FontFamily::Carlito);
        assert_eq!(family_for_typeface("Times New Roman"), FontFamily::Tinos);
        assert_eq!(family_for_typeface("Times"), FontFamily::Tinos);
        assert_eq!(family_for_typeface("Courier New"), FontFamily::Cousine);
        assert_eq!(family_for_typeface("Courier"), FontFamily::Cousine);
        assert_eq!(family_for_typeface("Cambria"), FontFamily::CaladeaCambria);
        assert_eq!(family_for_typeface("Arial"), FontFamily::LiberationSans);
        assert_eq!(family_for_typeface("Helvetica"), FontFamily::LiberationSans);
    }

    #[test]
    fn family_for_typeface_is_ascii_case_insensitive() {
        assert_eq!(family_for_typeface("CALIBRI"), FontFamily::Carlito);
        assert_eq!(family_for_typeface("times new roman"), FontFamily::Tinos);
        assert_eq!(family_for_typeface("CoUrIeR nEw"), FontFamily::Cousine);
    }

    #[test]
    fn family_for_typeface_trims_leading_and_trailing_ascii_whitespace() {
        assert_eq!(
            family_for_typeface("  Cambria  "),
            FontFamily::CaladeaCambria
        );
    }

    #[test]
    fn family_for_typeface_falls_back_to_carlito_for_an_unrecognized_name() {
        assert_eq!(family_for_typeface("Papyrus"), FontFamily::Carlito);
    }

    /// `font-intake-004`: Arial is no longer the generic fallback's most
    /// prominent casualty — it has its own arm, to its own metric-
    /// identical family. Pinned on its own rather than folded into the
    /// table test above, because it is the one mapping whose *absence*
    /// was itself previously pinned by a test of the opposite sense.
    #[test]
    fn family_for_typeface_maps_arial_to_its_own_metric_identical_substitute() {
        assert_eq!(family_for_typeface("Arial"), FontFamily::LiberationSans);
        assert_eq!(family_for_typeface("ARIAL"), FontFamily::LiberationSans);
        assert_eq!(family_for_typeface("  arial "), FontFamily::LiberationSans);
    }

    /// Helvetica rides the same arm, by the same Microsoft-name/older-
    /// name-it-matches convention `Times New Roman`/`Times` and
    /// `Courier New`/`Courier` already follow. No corpus slide authors
    /// it, so this is pinned for the convention's sake, not for a
    /// measured gain -- see `family_for_typeface`'s own doc comment.
    #[test]
    fn family_for_typeface_maps_helvetica_alongside_arial() {
        assert_eq!(family_for_typeface("Helvetica"), FontFamily::LiberationSans);
        assert_eq!(family_for_typeface("helvetica"), FontFamily::LiberationSans);
    }

    /// The authored-metric table is a handful of rows and a `None`, and both
    /// halves carry weight: each row is a measurement, and the `None` is
    /// what keeps every other family placing its first baseline exactly
    /// where it always has.
    /// REQ: SPEC-16 FONT-REQ-1 (typeface substitution)
    #[test]
    fn the_authored_vertical_metric_table_is_exactly_its_measured_rows() {
        // Each pair is `usWinAscent`/`usWinDescent` over `unitsPerEm`,
        // read from that family's own file on a Windows machine. The
        // arm's doc comment carries each row's own corpus A/B.
        for (name, pair) in [
            ("Lucida Sans Unicode", (109_668, 43_994)),
            ("Verdana", (100_537, 20_996)),
            ("Arial Black", (110_059, 30_957)),
            // All four Calibri files read `1950`/`550` at 2048 upem.
            ("Calibri", (95_215, 26_855)),
            ("Calibri Light", (95_215, 26_855)),
            // All four Cambria files read `1946`/`455` at 2048 upem.
            ("Cambria", (95_020, 22_217)),
        ] {
            assert_eq!(
                typeface_win_ascent_descent_ratios_pct1000(name),
                Some(pair),
                "{name}"
            );
        }
        // Trimmed and ASCII-case-insensitive, like every other table here.
        for spelling in ["LUCIDA SANS UNICODE", "  lucida sans unicode "] {
            assert_eq!(
                typeface_win_ascent_descent_ratios_pct1000(spelling),
                Some((109_668, 43_994)),
                "{spelling}"
            );
        }
        // `Calibri` has a row and Arial does not, for the same reason that
        // makes the pair a measurement: Carlito reads the identical
        // `1950`/`550` but its own extent reaches 1.2em, so the substitute
        // keeps `0.95215` while this table's value is always renormalised
        // to `0.93600`, which is where PowerPoint puts a Calibri baseline.
        // Liberation Sans, Tinos and Cousine sit below 1.2em and take the
        // renormalising arm on their own, so a row for them would be a
        // no-op. The arm's own doc comment carries the full account.
        //
        // `Segoe UI` and `Tahoma` DO differ from their substitutes
        // vertically and are still absent on purpose: the first measured
        // `+0.149` blur with a row and the second `-0.009`, which is a
        // gain by arithmetic and not a measurement. Both figures are in
        // the arm's own doc comment so neither is re-opened as untested.
        for unmapped in [
            "Arial",
            "Segoe UI",
            "Tahoma",
            "Times New Roman",
            // A different family from Cambria: its own `winAscent` is 3.1 em.
            "Cambria Math",
            "",
        ] {
            assert_eq!(
                typeface_win_ascent_descent_ratios_pct1000(unmapped),
                None,
                "{unmapped} has no measured row and must not acquire one by accident"
            );
        }
        // Exact-name matching, the same boundary every other table here
        // draws.
        assert_eq!(typeface_win_ascent_descent_ratios_pct1000("Lucida Sans"), None);
        assert_eq!(
            typeface_win_ascent_descent_ratios_pct1000("Lucida Sans Unicode Pro"),
            None
        );
    }

    /// **Verdana is a Bitstream-Vera-shaped design and resolves to the
    /// Bitstream-Vera-descended face**, not to the Arial-metric one it
    /// reached from `font-intake-004` until this change. The reading that
    /// put it there was true as far as it went -- of the five families
    /// bundled then, Liberation Sans set this corpus' Verdana text 10%
    /// narrow where Carlito set it 19% narrow -- and DejaVu Sans, bundled
    /// since `font-intake-005`, is nearer on every axis: advance ratio
    /// `0.99975` regular and `0.99184` bold against `1.10966`/`1.16441`,
    /// cap height `0.7290` em against Verdana's own `0.7271` where
    /// Liberation Sans has `0.6880`, mean filled glyph area within
    /// `2.3%`/`1.8%` against `11.9%`/`34.9%`. **Measured over all 3 383
    /// ground-truth points**: 7 changed, 6 improved, aggregate blur
    /// -6.036.
    /// REQ: SPEC-16 FONT-REQ-1 (typeface substitution)
    #[test]
    fn verdana_resolves_to_the_bitstream_vera_face_not_the_arial_metric_one() {
        assert_eq!(family_for_typeface("Verdana"), FontFamily::DejaVuSans);
        assert_eq!(family_for_typeface("VERDANA"), FontFamily::DejaVuSans);
        assert_eq!(family_for_typeface("  verdana "), FontFamily::DejaVuSans);
        assert_eq!(
            family_for_typeface("Verdana Pro"),
            FontFamily::Carlito,
            "exact-name match only, the same narrowing every other arm has"
        );
    }

    /// The exact-name boundary, pinned as a boundary: the two commonest
    /// names that merely *start* with a mapped one must keep falling back
    /// to Carlito rather than silently acquiring Arial's metrics. Both are
    /// separate designs with their own advance widths.
    /// A theme REFERENCE is not a family name, and must never be matched
    /// as one. This is the distinction `classify_typeface` exists to
    /// draw: `poi_aptia.pptx` slide 7 authors `<a:latin
    /// typeface="+mn-lt"/>` on some of its body runs and omits `a:latin`
    /// entirely on others, meaning the same thing both times, and before
    /// the token was dereferenced the first spelling rendered in the
    /// Carlito fallback while the second rendered in the theme's Arial --
    /// visibly different faces inside one bullet list.
    #[test]
    fn classify_typeface_tells_a_theme_reference_from_a_family_name() {
        assert_eq!(classify_typeface("+mn-lt"), TypefaceRef::ThemeMinor);
        assert_eq!(classify_typeface("+mj-lt"), TypefaceRef::ThemeMajor);
        assert_eq!(classify_typeface("Arial"), TypefaceRef::Name);
        assert_eq!(classify_typeface("Lucida Sans Unicode"), TypefaceRef::Name);
    }

    /// The script half of the token is read but does not select: this
    /// engine's `FontScheme` carries the latin slots only, so `+mn-ea`
    /// and `+mn-cs` resolve to the same minor face `+mn-lt` does. Pinned
    /// so that narrowing is a stated property rather than an accident.
    #[test]
    fn classify_typeface_folds_the_ea_and_cs_scripts_onto_their_own_slot() {
        for name in ["+mn-lt", "+mn-ea", "+mn-cs"] {
            assert_eq!(
                classify_typeface(name),
                TypefaceRef::ThemeMinor,
                "{name} names the MINOR slot"
            );
        }
        for name in ["+mj-lt", "+mj-ea", "+mj-cs"] {
            assert_eq!(
                classify_typeface(name),
                TypefaceRef::ThemeMajor,
                "{name} names the MAJOR slot"
            );
        }
    }

    /// Same trimming and ASCII case-insensitivity `family_for_typeface`
    /// applies to the identical attribute, so the two cannot disagree
    /// about what a value is.
    #[test]
    fn classify_typeface_trims_and_ignores_ascii_case() {
        assert_eq!(classify_typeface("  +mn-lt  "), TypefaceRef::ThemeMinor);
        assert_eq!(classify_typeface("+MN-LT"), TypefaceRef::ThemeMinor);
        assert_eq!(classify_typeface("+Mj-Lt"), TypefaceRef::ThemeMajor);
    }

    /// An unrecognized `+` token is reported as unknown rather than
    /// guessed at or passed through as a family name -- REL-REQ-5's
    /// "never fabricate" applied to a reference whose meaning this engine
    /// does not know. Callers inherit instead, which is exactly what an
    /// absent `a:latin` already does, so an unreadable token degrades to
    /// the same answer as no token at all.
    #[test]
    fn classify_typeface_reports_an_unknown_reference_rather_than_guessing() {
        for name in ["+", "+xx-lt", "+mn", "+mn-zz", "+ mn-lt"] {
            assert_eq!(
                classify_typeface(name),
                TypefaceRef::UnknownReference,
                "{name} is not a slot this engine knows"
            );
        }
    }

    /// A bare `+` never appears inside a real family name, so nothing
    /// that is a name is misread as a reference. The empty string is a
    /// name by this classification and is handled, as it always was, by
    /// the callers' own "authored-but-empty is absent" filter.
    #[test]
    fn classify_typeface_does_not_mistake_a_family_name_for_a_reference() {
        for name in ["", "Arial", "Calibri Light", "Lucida Sans", "MS PGothic"] {
            assert_eq!(classify_typeface(name), TypefaceRef::Name, "{name} is a name");
        }
    }

    /// `Lucida Sans Unicode` is mapped, and since `font-intake-005` to
    /// DejaVu Sans as the nearest of the six this engine bundles -- still
    /// not a claim of metric identity, just a much smaller error than the
    /// Liberation Sans it used to reach. Frequency-weighted over every
    /// character of the three decks that author it (12 762 characters, 86
    /// distinct), the best achievable scalar leaves 5.7% RMS
    /// per-character advance error against DejaVu Sans where Liberation
    /// Sans left 11.2%. The name reaches this corpus only through those
    /// three decks' themes, so the arm is narrow in reach.
    /// The measured ratios, pinned. These are not tuning knobs: each is
    /// the authored font's own advance over the substitute's, summed over
    /// every character of slide text in this corpus weighted by how often
    /// it occurs.
    #[test]
    fn typeface_width_scale_matches_the_measured_ratios() {
        // No uniform ratio for Lucida any more: its stand-in is set at Lucida's own advance widths glyph by glyph
        // (`FontFamily::DejaVuSansLucida`), and a ratio on top of exact advances would shrink them again. It had `96_620`.
        assert_eq!(
            typeface_width_scale_pct1000("Lucida Sans Unicode", false, false),
            100_000
        );
        assert_eq!(
            typeface_width_scale_pct1000("Lucida Sans Unicode", true, false),
            100_000
        );
        // Both of Verdana's land within `1%` of no correction at all,
        // which is the reason it changed families: these are the numbers
        // of a face that genuinely matches, not of a correction that
        // makes one fit.
        assert_eq!(typeface_width_scale_pct1000("Verdana", false, false), 99_975);
        assert_eq!(typeface_width_scale_pct1000("Verdana", true, false), 99_184);
    }

    /// **The weight is not a refinement, it is the difference between a
    /// correction and a regression.** Lucida Sans Unicode ships as a
    /// single face on Windows, so PowerPoint synthesizes its bold and
    /// barely widens the text, while this engine selects a real
    /// Liberation Sans Bold that is already nearly as wide as Lucida's
    /// regular. Correcting a bold run by the regular ratio overshoots by
    /// about 7.4%; measured, that one mistake moved `GeomLec1_s13`
    /// 15.169 -> 21.410 blur on its own. `Tahoma` moves the other way --
    /// it has a real bold, wider still than the substitute's -- so the
    /// two families' bold ratios must be free to differ in direction.
    #[test]
    fn typeface_width_scale_depends_on_the_weight_where_the_faces_differ() {
        // Tahoma has a real bold, wider still than Liberation Sans
        // Bold, so its bold runs need MORE correction than its regular.
        let tahoma_regular = typeface_width_scale_pct1000("Tahoma", false, false);
        let tahoma_bold = typeface_width_scale_pct1000("Tahoma", true, false);
        assert!(
            tahoma_bold > tahoma_regular,
            "a real bold that is wider still needs more correction"
        );
        // `Verdana` carried this assertion until it moved to DejaVu Sans,
        // and it now shows the other half of the same point: its two
        // numbers differ by under a percent and in the opposite
        // direction, the bold slightly NARROWER than DejaVu Sans Bold
        // where the regular is a hair wider than DejaVu Sans Regular. A
        // key that only ever refined upward would have to round one of
        // them away.
        assert!(
            typeface_width_scale_pct1000("Verdana", true, false)
                < typeface_width_scale_pct1000("Verdana", false, false)
        );
    }

    /// The two rules agree: a family with no real bold keeps the regular
    /// substitute, so one ratio covers both of its weights. If that ever
    /// stopped holding, its bold runs would be corrected against a face
    /// they are not actually set in.
    #[test]
    fn a_family_with_no_real_bold_needs_only_one_ratio() {
        for name in ["Lucida Sans Unicode", "lucida sans unicode"] {
            assert!(authored_face_has_no_bold(name), "{name}");
            assert_eq!(
                typeface_width_scale_pct1000(name, true, false),
                typeface_width_scale_pct1000(name, false, false),
                "{name}: both weights are set in the same substitute face"
            );
        }
        // Everything else is assumed to have a real bold, the common
        // case and the safe default.
        for name in ["Verdana", "Tahoma", "Arial", "Calibri", "Papyrus", ""] {
            assert!(!authored_face_has_no_bold(name), "{name}");
        }
    }

    /// A metric-identical substitution needs no correction at all, and
    /// must not get one: `Arial`/Liberation Sans and `Calibri`/Carlito
    /// both measure exactly `1.0000` over this corpus. Anything unmapped
    /// is left alone too, rather than guessed at.
    ///
    /// `Cambria` stood in this list on the assumption that
    /// `Cambria`/Caladea was a fifth metric-identical pairing. It is not
    /// -- it measures `1.0395` -- so it has graduated to
    /// [`the_cambria_pairing_is_not_metric_identical`], the same path
    /// `Verdana`, `Lucida Sans Unicode` and `Tahoma` took out of here.
    /// `Cambria Math` takes its place: a different family, five
    /// references in this corpus, genuinely unmeasured.
    ///
    /// `Tahoma` stood in this list while it had no arm in
    /// [`family_for_typeface`] and so no face to be corrected against. It
    /// has one now, and two measured ratios with it, so it has graduated
    /// to [`typeface_width_scale_for_tahoma_is_weight_keyed`] — the same
    /// path `Verdana` and `Lucida Sans Unicode` took out of here.
    ///
    /// `Segoe UI` stood here longest, and on purpose: it was not
    /// unmapped for want of measuring but because the arm that its
    /// metrics argued for — Liberation Sans — measured WORSE. It has now
    /// graduated to [`typeface_width_scale_for_segoe_ui_is_measured`] on
    /// a ratio against the face it already reached, which is a different
    /// claim from the one that was rejected.
    #[test]
    fn typeface_width_scale_is_neutral_for_everything_it_has_not_measured() {
        for name in [
            "Arial", "Helvetica", "Calibri", "Times New Roman", "Courier New",
            "Cambria Math", "Segoe UI Semibold", "Papyrus", "", "   ",
        ] {
            for bold in [false, true] {
                assert_eq!(
                    typeface_width_scale_pct1000(name, bold, false),
                    100_000,
                    "{name} (bold={bold}) must be left uncorrected"
                );
            }
        }
    }

    /// `Garamond` is a SERIF that was reaching the sans fallback, so the
    /// family move is the fix and the `0.95274` residual is secondary.
    /// Its x-height cannot be matched by any bundled serif -- 0.3857 em
    /// against Tinos' 0.4590 -- and that limit is stated on the ratio
    /// itself rather than left to be rediscovered.
    ///
    /// `Palatino Linotype` is the other serif in the same position and
    /// now takes the same arm -- but only together with a width ratio
    /// and a [`typeface_win_ascent_descent_ratios_pct1000`] row, since
    /// the family move alone cost +2.750 blur on `poi_aascu...5864`
    /// slide3 and the three together are worth -1.538. All three are
    /// pinned here so none can quietly leave without the others.
    #[test]
    fn garamond_and_palatino_both_reach_a_serif() {
        assert_eq!(family_for_typeface("Garamond"), FontFamily::Tinos);
        assert_eq!(family_for_typeface("  garamond  "), FontFamily::Tinos);
        assert_eq!(typeface_width_scale_pct1000("Garamond", false, false), 95_274);
        assert_eq!(typeface_width_scale_pct1000("Garamond", true, false), 95_274);

        assert_eq!(
            family_for_typeface("Palatino Linotype"),
            FontFamily::TinosPalatino
        );
        assert_eq!(
            family_for_typeface("  palatino linotype  "),
            FontFamily::TinosPalatino
        );
        assert_eq!(
            typeface_win_ascent_descent_ratios_pct1000("Palatino Linotype"),
            Some((104_980, 29_932))
        );
        // Tinos is set at Palatino's own advances now (`FontFamily::TinosPalatino`): no uniform ratio on top.
        assert_eq!(
            typeface_width_scale_pct1000("Palatino Linotype", false, false),
            100_000
        );
        assert_eq!(
            typeface_width_scale_pct1000("Palatino Linotype", true, false),
            100_000
        );
        // Exact, not prefix: "Palatino" alone is a different family.
        assert_eq!(typeface_width_scale_pct1000("Palatino", false, false), 100_000);

        // Exact, not prefix.
        assert_eq!(family_for_typeface("Garamond Premier Pro"), FontFamily::Carlito);
    }

    /// **Three pairings that are near-exact scales of a face this engine
    /// already bundles**, each reached by the unrecognized-name Carlito
    /// fallback until it was measured:
    ///
    /// * `Calibri Light` is a WEIGHT of Calibri, and Carlito is Calibri
    ///   to `1.00000` -- so the family was already right and only the
    ///   residual was missing. `0.98687` at **1.14% RMS**: the two cuts
    ///   differ by a nearly uniform scale, which is what a weight of one
    ///   design should do. 118 references across 62 of this corpus'
    ///   files, the widest reach of any unmapped name.
    /// * `Arial Narrow` is Arial's own advances flat-scaled: `0.82016`
    ///   at **0.04% RMS**, the tightest row in the table.
    /// * `Consolas` against `Cousine` is exact by construction --
    ///   `0.0000` RMS -- because both are monospaced: every Consolas
    ///   glyph is 0.550 em, every Cousine glyph 0.600, and `0.91619` is
    ///   that quotient. It reached a PROPORTIONAL face before, so a code
    ///   listing's columns did not line up at all.
    #[test]
    fn the_three_near_exact_pairings_reach_their_own_families() {
        assert_eq!(family_for_typeface("Calibri Light"), FontFamily::Carlito);
        assert_eq!(typeface_width_scale_pct1000("Calibri Light", false, false), 98_687);
        assert_eq!(typeface_width_scale_pct1000("  calibri LIGHT  ", true, false), 98_687);

        assert_eq!(family_for_typeface("Arial Narrow"), FontFamily::LiberationSans);
        assert_eq!(typeface_width_scale_pct1000("Arial Narrow", false, false), 82_016);
        assert_eq!(typeface_width_scale_pct1000("arial narrow", true, false), 82_016);

        assert_eq!(family_for_typeface("Consolas"), FontFamily::Cousine);
        assert_eq!(typeface_width_scale_pct1000("Consolas", false, false), 91_619);
        assert_eq!(typeface_width_scale_pct1000("CONSOLAS", true, false), 91_619);

        // Exact, never a prefix: these three neighbours are different
        // designs and must stay unmeasured.
        for other in ["Calibri Light Italic", "Arial Narrow Bold", "Consolas Mono"] {
            assert_eq!(
                typeface_width_scale_pct1000(other, false, false),
                100_000,
                "{other} is unmeasured and must be left uncorrected"
            );
        }
    }

    /// `Calibri Light` must NOT be treated as a heavy weight -- it is
    /// lighter than regular, and [`typeface_is_heavy`]'s own doc comment
    /// already records that `Light`/`Thin`/`UltraLight` are deliberately
    /// absent from its list because the bundled families have nothing
    /// lighter to select. Giving it a family arm does not change that.
    #[test]
    fn calibri_light_is_not_a_heavy_weight() {
        assert!(!typeface_is_heavy("Calibri Light"));
        assert!(!typeface_is_heavy("Segoe UI Light"));
    }

    /// **`Cambria`/Caladea was assumed metric-identical and is not.**
    /// Four of this engine's five substitute pairings really are
    /// (`Calibri`/Carlito and `Courier New`/Cousine measure `1.00000`
    /// exactly over this corpus, `Arial`/Liberation Sans and
    /// `Times New Roman`/Tinos `0.99999`); this one measures `1.0395`.
    ///
    /// The vertical metrics are what made the assumption easy to believe
    /// -- cap height 0.6670 em against Cambria's 0.6665, x-height 0.4670
    /// against 0.4668 -- while the advances diverge throughout. Cambria's
    /// digits are tabular, every one `0.5537` em, against Caladea's
    /// proportional set (`1` is `0.3620`, a ratio of `1.530`), and its
    /// round lowercase is wider (`e` and `o` both `1.106`); `M` goes the
    /// other way at `0.918`.
    ///
    /// The bold cut is closer (`1.0197`) than the regular, so the two
    /// weights take different numbers, as `Verdana`'s and `Tahoma`'s do.
    #[test]
    fn the_cambria_pairing_is_not_metric_identical() {
        // ... and so its stand-in is Caladea set at Cambria's own advances, with no uniform ratio on top.
        assert_eq!(
            typeface_width_scale_pct1000("Cambria", false, false),
            100_000
        );
        assert_eq!(
            typeface_width_scale_pct1000("Cambria", true, false),
            100_000
        );
        assert_eq!(family_for_typeface("Cambria"), FontFamily::CaladeaCambria);
        // The digits are Cambria's own tabular ones: every `0`..`9` is `0.5537` em wide, where Caladea's proportional `1` is `0.3620`.
        let face = resolve_face(FontFamily::CaladeaCambria, false, false);
        let plain = resolve_face(FontFamily::Caladea, false, false);
        assert_ne!(
            face.as_ptr(),
            plain.as_ptr(),
            "a derived face is its own bytes"
        );
        assert_eq!(face.len(), plain.len(), "the edit is in place");
        // Exact match, like every other row: `Cambria Math` is a
        // different family and must not pick this correction up.
        for other in ["Cambria Math", "Cambria Bold", "Cambrian"] {
            assert_eq!(
                typeface_width_scale_pct1000(other, false, false),
                100_000,
                "{other} is unmeasured and must be left uncorrected"
            );
        }
    }

    /// Trimmed and ASCII-case-insensitive, like every other typeface
    /// lookup in this module, so the three agree about what a name is.
    #[test]
    fn typeface_width_scale_trims_and_ignores_ascii_case() {
        assert_eq!(
            typeface_width_scale_pct1000("  cAmBrIa  ", false, false),
            100_000
        );
        assert_eq!(typeface_width_scale_pct1000("VERDANA", true, false), 99_184);
    }

    /// **`Century Gothic` is Liberation Sans set at the real face's own advance widths**, one derived face per weight
    /// ([`FontFamily::LiberationSansCenturyGothic`]). It is a geometric design and no bundled sans is near it per glyph (RMS advance error 14.7% after the
    /// best scalar against Liberation Sans), so the uniform ratio it used to take (`1.02506`, both weights) fixed a line's total for one text mix and
    /// left every glyph in the wrong place: the regular cut is 6.6% wider than Liberation Sans over a pangram, the bold only 1.0% (`m` is 5.7% wider, `i`
    /// 13.7% narrower), so the bold title of `poi_themes` slide 4 came out 5% too wide and its regular body 5% too narrow, and LibreOffice, which has the
    /// real face, beat this engine there.
    #[test]
    fn century_gothic_is_liberation_sans_set_at_its_own_advances() {
        const WEIGHTS: [(bool, bool); 4] =
            [(false, false), (true, false), (false, true), (true, true)];
        for name in ["Century Gothic", "  century gothic  "] {
            assert_eq!(
                family_for_typeface(name),
                FontFamily::LiberationSansCenturyGothic,
                "{name}"
            );
            for (bold, italic) in WEIGHTS {
                assert_eq!(
                    typeface_width_scale_pct1000(name, bold, italic),
                    100_000,
                    "{name}: exact advances need no ratio on top"
                );
            }
        }
        // Exact, not prefix: a different family must not pick it up.
        assert_eq!(typeface_width_scale_pct1000("Century Schoolbook", false, false), 100_000);
        assert_eq!(family_for_typeface("Century"), FontFamily::Carlito);
        assert_eq!(
            family_for_typeface("Century Gothic Bold"),
            FontFamily::Carlito
        );

        // Each weight is its own edited copy of the matching Liberation Sans file: another address, the same length (the edit is in place).
        for (bold, italic) in WEIGHTS {
            let derived = resolve_face(FontFamily::LiberationSansCenturyGothic, bold, italic);
            let plain = resolve_face(FontFamily::LiberationSans, bold, italic);
            assert_ne!(
                derived.as_ptr(),
                plain.as_ptr(),
                "a derived face is its own bytes"
            );
            assert_eq!(derived.len(), plain.len());
        }
        // The advances are Century Gothic's own (`GOTHIC.TTF` / `GOTHICB.TTF`, read once for the table, nothing of them copied). "Austin Theme" is
        // 13 179 design units regular and 13 188 bold against Liberation Sans' 12 635 and 13 541: the bold title was 2.6% too wide for the real face
        // before the ratio and 5.2% after, the regular text 4.3% too narrow. The italics share the regular's and the bold's advances.
        let derived =
            |bold, italic| resolve_face(FontFamily::LiberationSansCenturyGothic, bold, italic);
        assert_eq!(advance_sum(derived(false, false), "Austin Theme"), 13_179);
        assert_eq!(advance_sum(derived(true, false), "Austin Theme"), 13_188);
        assert_eq!(advance_sum(derived(false, true), "Austin Theme"), 13_179);
        assert_eq!(advance_sum(derived(true, true), "Austin Theme"), 13_188);
    }

    /// **The two Franklin Gothic names reach Carlito by an arm of their
    /// own, not by the unrecognized-name fallback**, and the difference
    /// matters even though both land in the same place today: the width
    /// ratios below are measured against Carlito specifically, so if the
    /// generic fallback ever moves they must not move with it. This is
    /// the same order `Tahoma` was made to follow -- the family first,
    /// then the residual.
    ///
    /// Carlito is the nearest bundled face on the axis a width ratio
    /// cannot correct: Franklin Gothic's own cap height is 0.6665 em
    /// against Carlito's 0.6416 (3.7% short), Liberation Sans' 0.6880
    /// (3.2% tall) and DejaVu Sans' 0.7290 (9.4% tall), and its x-height
    /// 0.4932 against 0.4775 / 0.5283 / 0.5469. Carlito is closest on
    /// both.
    #[test]
    fn the_franklin_gothic_names_reach_carlito_by_their_own_arm() {
        for name in [
            "Franklin Gothic Medium",
            "franklin gothic medium",
            "  Franklin Gothic Book  ",
        ] {
            assert_eq!(family_for_typeface(name), FontFamily::Carlito, "{name}");
        }
        // Still exact, not a prefix: the family's other members are
        // different designs and this arm does not claim them.
        for other in ["Franklin Gothic", "Franklin Gothic Heavy", "Franklin Gothic Demi"] {
            assert_eq!(
                typeface_width_scale_pct1000(other, false, false),
                100_000,
                "{other} is unmeasured and must be left uncorrected"
            );
        }
    }

    /// `Franklin Gothic Medium` always lands in the BOLD substitute --
    /// `"Medium"` is one of [`typeface_is_heavy`]'s own trailing weight
    /// words -- so like `Arial Black` it needs one ratio, measured
    /// against Carlito Bold, and both weights must return it. Getting
    /// this wrong is the mistake
    /// `typeface_width_scale_depends_on_the_weight_where_the_faces_differ`
    /// already documents for Lucida: correcting a run against a face it
    /// is not set in.
    ///
    /// `Franklin Gothic Book` is a separate family name rather than a
    /// weight of that one, is not heavy, and so really does take two
    /// numbers.
    #[test]
    fn franklin_gothic_mediums_ratio_is_measured_against_the_bold_face() {
        assert!(
            typeface_is_heavy("Franklin Gothic Medium"),
            "the Medium cut always selects the bold substitute"
        );
        // **Two numbers, keyed on the text as SET.** Franklin Gothic
        // sets capitals relatively wider against Carlito Bold than it
        // sets lower case, and the three corpus runs that reach this
        // family split cleanly along exactly that line. The arm itself
        // carries the sweep that measured both.
        assert_eq!(
            typeface_width_scale_pct1000("Franklin Gothic Medium", false, true),
            105_260,
            "capitals"
        );
        assert_eq!(
            typeface_width_scale_pct1000("Franklin Gothic Medium", false, false),
            102_975,
            "anything else"
        );
        // The weight is not a second axis here: this name always lands
        // in the bold face, so `@b` cannot change the answer.
        assert_eq!(
            typeface_width_scale_pct1000("Franklin Gothic Medium", true, true),
            typeface_width_scale_pct1000("Franklin Gothic Medium", false, true)
        );
        // Every other family measured one number over mixed-case corpus
        // text and still carries exactly that, whichever case it is
        // handed -- the new key changes nothing it was not measured for.
        for name in ["Verdana", "Tahoma", "Arial Narrow", "Garamond"] {
            assert_eq!(
                typeface_width_scale_pct1000(name, false, true),
                typeface_width_scale_pct1000(name, false, false),
                "{name} has one measured ratio and must answer with it either way"
            );
        }

        assert!(!typeface_is_heavy("Franklin Gothic Book"));
        assert_eq!(typeface_width_scale_pct1000("Franklin Gothic Book", false, false), 102_888);
        assert_eq!(typeface_width_scale_pct1000("Franklin Gothic Book", true, false), 100_317);
    }

    #[test]
    fn family_for_typeface_maps_lucida_sans_unicode_to_the_nearest_bundled_face() {
        assert_eq!(
            family_for_typeface("Lucida Sans Unicode"),
            FontFamily::DejaVuSansLucida
        );
        // The Arial block is unchanged by THIS intake. `Arial Black` and
        // `Verdana` have since joined DejaVu Sans on their own merits --
        // a black weight needing the heaviest face bundled, and a
        // Bitstream-Vera design needing the Bitstream-Vera one -- and
        // each move has its own test and its own measurement; both are
        // named here so the tests cannot silently disagree about where
        // they went.
        for arial_ish in ["Arial", "Helvetica", "Tahoma"] {
            assert_eq!(
                family_for_typeface(arial_ish),
                FontFamily::LiberationSans,
                "{arial_ish} must stay on Liberation Sans"
            );
        }
        for moved in ["Arial Black", "Verdana"] {
            assert_eq!(family_for_typeface(moved), FontFamily::DejaVuSans, "{moved}");
        }
        // Still an exact match and not a prefix one: the family's other
        // members are different designs and are not claimed here.
        assert_eq!(family_for_typeface("Lucida Sans"), FontFamily::Carlito);
        assert_eq!(family_for_typeface("Lucida Grande"), FontFamily::Carlito);
        assert_eq!(family_for_typeface("Lucida Console"), FontFamily::Carlito);
    }

    /// **The six DejaVu Sans bytes really are the four DejaVu Sans faces**,
    /// read from the vendored files themselves rather than assumed from
    /// their names -- the same posture
    /// `the_arial_substitute_carries_arials_own_vertical_metrics` holds for
    /// Liberation Sans. A careless later re-pointing of this family at some
    /// other file fails here.
    ///
    /// The vertical numbers are the half of the substitution a width
    /// correction cannot touch, and they are why this family exists:
    /// against real Lucida Sans Unicode's own `H` cap height of 0.7227 em
    /// and `l` ascender of 0.7710, DejaVu Sans measures 0.7290 and 0.7598
    /// where Liberation Sans measures 0.6880 and 0.7246.
    #[test]
    fn the_lucida_substitute_is_dejavu_sans_and_is_four_distinct_faces() {
        let faces = [
            (false, false, DEJAVU_SANS_REGULAR),
            (true, false, DEJAVU_SANS_BOLD),
            (false, true, DEJAVU_SANS_ITALIC),
            (true, true, DEJAVU_SANS_BOLD_ITALIC),
        ];
        for (bold, italic, expected) in faces {
            let got = resolve_face(FontFamily::DejaVuSans, bold, italic);
            assert_eq!(
                got.len(),
                expected.len(),
                "DejaVu Sans (bold={bold}, italic={italic}) selects the wrong file"
            );
            assert!(!got.is_empty(), "a bundled face is never empty");
        }
        // Four DISTINCT files, not one file reached four ways.
        let lens = [
            DEJAVU_SANS_REGULAR.len(),
            DEJAVU_SANS_BOLD.len(),
            DEJAVU_SANS_ITALIC.len(),
            DEJAVU_SANS_BOLD_ITALIC.len(),
        ];
        for i in 0..lens.len() {
            for j in (i + 1)..lens.len() {
                assert_ne!(lens[i], lens[j], "two DejaVu faces are the same file");
            }
        }
        // And a real TrueType header on each, so a truncated or
        // wrong-format asset cannot pass the length checks above.
        for bytes in [
            DEJAVU_SANS_REGULAR,
            DEJAVU_SANS_BOLD,
            DEJAVU_SANS_ITALIC,
            DEJAVU_SANS_BOLD_ITALIC,
        ] {
            assert_eq!(&bytes[..4], &[0x00, 0x01, 0x00, 0x00], "a TrueType sfnt header");
        }
    }

    /// **The Lucida stand-in is DejaVu Sans Regular set at Lucida Sans Unicode's own advance widths.** A uniform ratio put a line's total width
    /// back and left every glyph where it was not: `e` and `a` 6% too wide, `i`, `l` and `f` 8% too narrow, 3 px of pen error on average at
    /// 24 px. The numbers below are Lucida's advances (2048 to the em) against DejaVu's, on the glyphs the corpus sets most; the outlines are
    /// still DejaVu's.
    #[test]
    fn the_lucida_stand_in_is_dejavu_sans_set_at_lucidas_advances() {
        use xenon_layout::shape::{RustybuzzShaper, Shaper};
        let advance = |font: &[u8], text: &str| {
            RustybuzzShaper.shape(font, text).expect("shaped").glyphs[0].x_advance
        };
        let stand_in = resolve_face(FontFamily::DejaVuSansLucida, false, false);
        assert_eq!(
            stand_in.len(),
            DEJAVU_SANS_REGULAR.len(),
            "the same file, its advance widths edited in place"
        );
        for (text, dejavu, lucida) in [
            ("e", 1260, 1141),
            ("a", 1255, 1131),
            ("i", 569, 592),
            ("f", 721, 753),
            ("S", 1300, 1103),
            ("m", 1995, 1912),
            (" ", 651, 648),
        ] {
            assert_eq!(
                advance(DEJAVU_SANS_REGULAR, text),
                dejavu,
                "DejaVu {text:?}"
            );
            assert_eq!(advance(stand_in, text), lucida, "Lucida stand-in {text:?}");
        }
        // A glyph Lucida does not have keeps DejaVu's advance (U+2800, the blank Braille pattern).
        assert_eq!(
            advance(stand_in, "\u{2800}"),
            advance(DEJAVU_SANS_REGULAR, "\u{2800}")
        );
        // Lucida has no bold of its own: those combinations stay the unedited DejaVu files.
        assert_eq!(
            resolve_face(FontFamily::DejaVuSansLucida, true, false),
            DEJAVU_SANS_BOLD
        );
        assert_eq!(
            resolve_face(FontFamily::DejaVuSansLucida, true, true),
            DEJAVU_SANS_BOLD_ITALIC
        );
        // Lucida has no italic: PowerPoint shears its regular and keeps the pen, so the slanted runs are the same stand-in (the lean is
        // `typeface_italic_correction`'s).
        assert_eq!(
            resolve_face(FontFamily::DejaVuSansLucida, false, true),
            stand_in
        );
        // Verdana and Arial Black are other designs on the same files and keep them untouched.
        assert_eq!(
            resolve_face(family_for_typeface("Verdana"), false, false),
            DEJAVU_SANS_REGULAR
        );
    }

    /// `with_advances` edits one table in place and refuses what it cannot read: the bytes keep their length, a glyph with no `hmtx` entry of
    /// its own is skipped, and a buffer that is no sfnt gives `None` rather than a panic (REL-REQ-5).
    #[test]
    fn with_advances_edits_hmtx_in_place_and_refuses_junk() {
        assert!(with_advances(&[0u8; 12], &[(1, 100)]).is_none());
        assert!(with_advances(&[], &[]).is_none());
        let edited =
            with_advances(DEJAVU_SANS_REGULAR, &[(72, 777), (u16::MAX, 5)]).expect("a real sfnt");
        assert_eq!(edited.len(), DEJAVU_SANS_REGULAR.len());
        let differing = edited
            .iter()
            .zip(DEJAVU_SANS_REGULAR)
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            (1..=2).contains(&differing),
            "one big-endian u16 changed (1260 -> 777 differs in at most both bytes): {differing}"
        );
    }

    /// **This family's width correction pointed the other way** (DejaVu
    /// Sans is slightly WIDER than Lucida Sans Unicode, so the uniform
    /// ratio was `0.9662`, where the Arial-metric rows in
    /// [`typeface_width_scale_pct1000`] grow advances because their
    /// substitute is narrower) and **is gone**: the Lucida stand-in is set
    /// at Lucida's own advance widths glyph by glyph, which a uniform
    /// ratio on top of would shrink a second time. The Arial-metric rows
    /// still grow, and Verdana's still sits just under `1.0`.
    #[test]
    fn the_lucida_ratio_is_gone_and_the_arial_metric_ones_still_grow() {
        let lucida = typeface_width_scale_pct1000("Lucida Sans Unicode", false, false);
        assert_eq!(lucida, 100_000, "exact advances need no ratio");
        // (`Century Gothic` stood in this list until it, too, was set at its own advances: `FontFamily::LiberationSansCenturyGothic`.)
        for wider in ["Arial Black", "Tahoma"] {
            assert!(
                typeface_width_scale_pct1000(wider, true, false) > 100_000,
                "{wider} bold is corrected upward"
            );
        }
        // `Verdana` stood in the list above until it joined this same
        // family, and its direction changed with it: `0.99184` bold, below
        // `1.0` like Lucida's. The two are not the same case -- Lucida's
        // is a 3.4% shrink, Verdana's is under 1% in either weight -- but
        // "every other one grows" stopped being true of the table, so the
        // name comes out of the list rather than the list's assertion
        // being loosened to accommodate it.
        assert!(typeface_width_scale_pct1000("Verdana", true, false) < 100_000);
    }

    /// `Tahoma` is advance-identical to Liberation Sans (`0.9968` over
    /// this corpus) and 8.9% off the Carlito it reached as an unknown
    /// family, so it moves to the family it actually matches. The arm
    /// was deliberately deferred when `Verdana`'s went in, on the stated
    /// grounds that a ratio measured against Liberation Sans is the
    /// wrong correction while the family still resolves to Carlito.
    #[test]
    fn family_for_typeface_maps_tahoma_to_the_arial_substitute() {
        assert_eq!(family_for_typeface("Tahoma"), FontFamily::LiberationSans);
        assert_eq!(family_for_typeface("tahoma"), FontFamily::LiberationSans);
        assert_eq!(family_for_typeface("  TAHOMA  "), FontFamily::LiberationSans);
        // Exact, not prefix.
        assert_eq!(family_for_typeface("Tahoma Negreta"), FontFamily::Carlito);
    }

    /// Its two weights take different ratios: the regular cut is within a
    /// third of a percent of Liberation Sans Regular, while Tahoma Bold
    /// is a genuinely wider design than Liberation Sans Bold.
    #[test]
    fn typeface_width_scale_for_tahoma_is_weight_keyed() {
        assert_eq!(typeface_width_scale_pct1000("Tahoma", false, false), 99_678);
        assert_eq!(typeface_width_scale_pct1000("Tahoma", true, false), 105_829);
        assert_eq!(typeface_width_scale_pct1000("  tahoma ", false, false), 99_678);
        // A near name is not this family and takes no correction.
        assert_eq!(typeface_width_scale_pct1000("Tahoma Negreta", false, false), 100_000);
        // Not a heavy design, so it does not force the bold face.
        assert!(!typeface_is_heavy("Tahoma"));
    }

    /// `Trebuchet MS` takes an explicit Carlito arm and its measured
    /// ratios -- the second row in this table whose nearer-looking
    /// candidate lost an A/B, after `Segoe UI`.
    ///
    /// Liberation Sans is the near-identity on the raw ratio (`1.00563`
    /// against Carlito's `1.10313`) and nearer on x-height too, and it
    /// measured `-0.347` where Carlito measured `-0.784` over the four
    /// points this family reaches. The arm itself carries the numbers.
    #[test]
    fn trebuchet_ms_takes_the_carlito_arm_it_measured_best_against() {
        for name in ["Trebuchet MS", "trebuchet ms", "  TREBUCHET MS  "] {
            assert_eq!(family_for_typeface(name), FontFamily::Carlito, "{name}");
            assert_eq!(typeface_width_scale_pct1000(name, false, false), 110_313, "{name}");
            assert_eq!(typeface_width_scale_pct1000(name, true, false), 112_809, "{name}");
        }
        // Weight-keyed, and the two really do differ -- or the pair
        // would be one number dressed as two.
        assert_ne!(
            typeface_width_scale_pct1000("Trebuchet MS", false, false),
            typeface_width_scale_pct1000("Trebuchet MS", true, false)
        );
        // Measured over mixed-case corpus text, so the capitals key
        // changes nothing here (this family has one measurement, not
        // two -- the same posture every row but Franklin Gothic takes).
        assert_eq!(
            typeface_width_scale_pct1000("Trebuchet MS", false, true),
            typeface_width_scale_pct1000("Trebuchet MS", false, false)
        );
        // Exact, not prefix: a near name is a different design and takes
        // no correction.
        for other in ["Trebuchet", "Trebuchet MS Bold", "Trebu"] {
            assert_eq!(
                typeface_width_scale_pct1000(other, false, false),
                100_000,
                "{other} is not Trebuchet MS"
            );
        }
        // Not a heavy design, so it does not force the bold face.
        assert!(!typeface_is_heavy("Trebuchet MS"));
    }

    /// `Segoe UI` resolves to the Carlito it already reached, but now
    /// through an arm of its own rather than the unrecognized-name
    /// fallback. The family does not change; what changes is that the
    /// ratio below has a face it is measured against and cannot be
    /// silently re-pointed if that fallback ever moves (this table's own
    /// Rule 1, the same reason `Tahoma` needed an arm before its ratios
    /// could go in).
    #[test]
    fn family_for_typeface_keeps_segoe_ui_on_carlito_through_its_own_arm() {
        for name in ["Segoe UI", "segoe ui", "  SEGOE UI  "] {
            assert_eq!(family_for_typeface(name), FontFamily::Carlito, "{name}");
        }
        // Exact, not prefix. These are different designs -- the last two
        // are symbol fonts -- and none of them is claimed. They reach
        // Carlito too, but as the generic default, which is why they
        // take no width correction.
        for other in [
            "Segoe",
            "Segoe UI Light",
            "Segoe UI Semibold",
            "Segoe UI Black",
            "Segoe UI Emoji",
            "Segoe UI Symbol",
            "Segoe Print",
        ] {
            assert_eq!(
                typeface_width_scale_pct1000(other, false, false),
                100_000,
                "{other} is not Segoe UI and must take no correction"
            );
        }
    }

    /// The ratio itself. `1.07577` is measured over `poi_KEY02.pptx`'s
    /// own slide text -- the one measurement point this arm reaches --
    /// and is worth `-1.164` blur there.
    ///
    /// **Regular weight only, deliberately.** Segoe UI Bold against
    /// Carlito Bold measures `1.13382`, five points away, so the bold
    /// cut is under-corrected by this arm. That is recorded rather than
    /// guessed at: a second ratio goes in when it has its own A/B, not
    /// because the metrics suggest it.
    #[test]
    fn typeface_width_scale_for_segoe_ui_is_measured() {
        assert_eq!(typeface_width_scale_pct1000("Segoe UI", false, false), 107_577);
        // Case and surrounding space are not part of the key, exactly as
        // for every other family here.
        assert_eq!(typeface_width_scale_pct1000("  segoe ui  ", false, false), 107_577);
        // Both weights take the one measured ratio while only one is
        // measured. Pinned so that adding the bold figure is a visible
        // change to this assertion rather than a silent one.
        assert_eq!(typeface_width_scale_pct1000("Segoe UI", true, false), 107_577);
        // Not a heavy design, so it does not force the bold face.
        assert!(!typeface_is_heavy("Segoe UI"));
    }

    /// **`Arial Black` is substituted by WEIGHT, not by name.** It is
    /// an Arial and sat on the Arial arm for that reason; what it
    /// actually needs is the heaviest face bundled. Measured as mean
    /// filled glyph area, it is `1.135x` DejaVu Sans Bold against
    /// `1.469x` Liberation Sans Bold, and its cap height (`0.7158` em)
    /// is DejaVu Sans Bold's (`0.7290`) rather than Liberation Sans
    /// Bold's (`0.6880`). The arm itself carries the export measurement
    /// and the A/B.
    #[test]
    fn family_for_typeface_maps_arial_black_to_the_heaviest_bundled_face() {
        assert_eq!(family_for_typeface("Arial Black"), FontFamily::DejaVuSans);
        assert_eq!(family_for_typeface("arial black"), FontFamily::DejaVuSans);
        assert_eq!(family_for_typeface("  ARIAL BLACK  "), FontFamily::DejaVuSans);
        // Its plain-weight sibling is unaffected and stays on the Arial
        // arm -- only the BLACK cut moved.
        assert_eq!(family_for_typeface("Arial"), FontFamily::LiberationSans);
        // Still exact, not prefix -- `Arial Narrow` has an arm of its
        // own now (measured at 0.82016 of Liberation Sans with 0.04% RMS
        // residual), and it is reached by the whole name, never as a
        // prefix of `Arial`. `Arial Rounded MT` has no arm and proves
        // the prefix rule is still a rule.
        assert_eq!(
            family_for_typeface("Arial Narrow"),
            FontFamily::LiberationSans
        );
        assert_eq!(family_for_typeface("Arial Rounded MT"), FontFamily::Carlito);
    }

    /// Its width correction is one number: `typeface_is_heavy` always
    /// selects the bold substitute for it, so there is no regular cut to
    /// measure a second ratio against.
    #[test]
    fn typeface_width_scale_for_arial_black_is_weight_independent() {
        // `1.0155` -- measured from PowerPoint's own rendered width, not
        // from an `hmtx` sum, which disagrees here because of kerning.
        // See the arm for the two numbers and why the sum loses.
        assert_eq!(typeface_width_scale_pct1000("Arial Black", true, false), 101_553);
        assert_eq!(typeface_width_scale_pct1000("Arial Black", false, false), 101_553);
        // Measured over mixed-case text, so the capitals key leaves it
        // alone -- one measurement, one answer.
        assert_eq!(typeface_width_scale_pct1000("Arial Black", false, true), 101_553);
        assert!(typeface_is_heavy("Arial Black"));
    }

    #[test]
    fn family_for_typeface_does_not_prefix_match_arial_narrow_or_helvetica_neue() {
        // `Arial Narrow` stood here until it was measured; `Helvetica
        // Neue` still has not been, and the prefix rule it tests is
        // unchanged -- the name is matched whole either way.
        assert_eq!(family_for_typeface("Helvetica Neue"), FontFamily::Carlito);
        assert_eq!(family_for_typeface("Helvetica Neue UltraLight"), FontFamily::Carlito);
    }

    /// The default fallback is still Carlito, and `font-intake-004`
    /// deliberately did not change that -- whether unknown families
    /// should fall back to Liberation Sans instead is a separate question
    /// with its own corpus measurement. Pinned so that change cannot
    /// happen incidentally.
    #[test]
    fn family_for_typeface_default_fallback_is_still_carlito_after_the_arial_arm_landed() {
        // `Verdana`, `Lucida Sans Unicode` and now `Tahoma` used to stand
        // in this list and each has a named arm of its own
        // ([`family_for_typeface`]'s own table). The pin is unchanged in
        // intent: it guards the generic DEFAULT, not any particular
        // name's absence from the table, so the names left are ones that
        // remain genuinely unmapped.
        //
        // `Segoe UI` stood in this list and no longer does, and the
        // reason is worth keeping: what was rejected for it was the
        // LIBERATION SANS arm, not a correction as such. That arm was
        // measured twice. The first run, before
        // `resolve_slide_text_insets_with_chain` learned to inherit a
        // placeholder's `a:bodyPr` insets, cost **+0.77** over the two
        // points it reaches; most of that was the inset error being
        // attributed to the font. Re-measured after that landed, it still
        // cost **+0.21** (`poi_KEY02` 3.180 -> 3.392). Segoe UI now has
        // an explicit arm to the Carlito it was already reaching, so that
        // its measured ratio has a face it is actually measured against
        // (this table's own Rule 1) -- the family is unchanged, and this
        // pin is about the family.
        for name in ["Papyrus", "Futura Lt BT"] {
            assert_eq!(
                family_for_typeface(name),
                FontFamily::Carlito,
                "{name} must still reach the generic Carlito default"
            );
        }
    }

    #[test]
    fn family_for_typeface_falls_back_to_carlito_for_an_empty_string() {
        assert_eq!(family_for_typeface(""), FontFamily::Carlito);
    }

    #[test]
    fn family_for_typeface_falls_back_to_carlito_for_a_whitespace_only_string() {
        assert_eq!(family_for_typeface("   "), FontFamily::Carlito);
    }

    // -- the Arial substitution, stated as the metric property it buys --

    /// `(unitsPerEm, hhea.ascender, hhea.descender, hhea.lineGap)` straight
    /// out of a face's own real tables. The four numbers PowerPoint's own
    /// line layout is driven by, so "metric-compatible" is checkable here
    /// rather than merely asserted in a doc comment.
    fn vertical_metrics(bytes: &'static [u8]) -> (u16, i16, i16, i16) {
        use skrifa::raw::TableProvider;
        let font = skrifa::FontRef::new(bytes).expect("bundled face must parse");
        let head = font.head().expect("head");
        let hhea = font.hhea().expect("hhea");
        (
            head.units_per_em(),
            hhea.ascender().to_i16(),
            hhea.descender().to_i16(),
            hhea.line_gap().to_i16(),
        )
    }

    /// Sum of the horizontal advances `bytes` gives `text`, in font design
    /// units — the one number a too-narrow substitute gets wrong, and the
    /// reason Arial-in-Carlito is visible at a glance.
    fn advance_sum(bytes: &'static [u8], text: &str) -> u32 {
        use skrifa::MetadataProvider;
        let font = skrifa::FontRef::new(bytes).expect("bundled face must parse");
        let charmap = font.charmap();
        let metrics = font.glyph_metrics(
            skrifa::instance::Size::unscaled(),
            skrifa::instance::LocationRef::default(),
        );
        let mut total = 0.0f64;
        for ch in text.chars() {
            let gid = charmap
                .map(ch)
                .expect("every char of this pangram must map");
            total += f64::from(metrics.advance_width(gid).expect("advance"));
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            total.round() as u32
        }
    }

    /// Arial's own vertical metrics, read off `C:\Windows\Fonts\arial.ttf`
    /// (Monotype Arial, the exact file PowerPoint rendered the ground-truth
    /// corpus with on this machine) with a hand-rolled sfnt walk: 2048
    /// units per em, `hhea` ascender 1854, descender -434, lineGap 67.
    /// Carlito's own are 2048/1950/-550/0 — a different line box entirely,
    /// which is why an Arial-authored run laid out in Carlito mis-places
    /// every baseline as well as mis-measuring every advance.
    const ARIAL_VERTICAL_METRICS: (u16, i16, i16, i16) = (2048, 1854, -434, 67);

    /// The face an Arial-authored run resolves to must carry Arial's own
    /// line box, not merely *a* sans-serif one.
    #[test]
    fn the_arial_substitute_carries_arials_own_vertical_metrics() {
        let face = resolve_face(family_for_typeface("Arial"), false, false);
        assert_eq!(
            vertical_metrics(face),
            ARIAL_VERTICAL_METRICS,
            "(unitsPerEm, ascender, descender, lineGap) must match Arial's own"
        );
    }

    /// The advance-width half of the same property, and the one that shows
    /// up as visible error: summing per-character advances over a pangram
    /// covering every ASCII letter, both cases, and the digits.
    ///
    /// `89_693` design units is not a round number pulled from the air —
    /// it is what `C:\Windows\Fonts\arial.ttf` itself sums to over this
    /// exact string, measured directly from its `cmap`/`hmtx` tables.
    /// Carlito sums to 78_428 over the same string: **12.6% narrow**, the
    /// error this substitution exists to remove.
    #[test]
    fn the_arial_substitute_is_advance_identical_to_arial_over_a_pangram() {
        const PANGRAM: &str =
            "The quick brown fox jumps over the lazy dog, 0123456789 ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let face = resolve_face(family_for_typeface("Arial"), false, false);
        assert_eq!(
            advance_sum(face, PANGRAM),
            89_693,
            "the Arial substitute must be advance-identical to real Arial"
        );
        assert_eq!(
            advance_sum(CARLITO_REGULAR, PANGRAM),
            78_428,
            "premise: Carlito really is narrower -- if this ever changes, \
             the test above stops proving anything"
        );
    }

    // -- symbol_font_text_stand_in: a character of a legacy symbol font (`a:sym`) in a TEXT run --

    #[test]
    fn symbol_font_text_stand_in_maps_the_two_confirmed_arrows_and_nothing_else() {
        assert_eq!(
            symbol_font_text_stand_in("Wingdings", '\u{F0E0}'),
            Some(SymbolStandIn {
                ch: '\u{2192}',
                advance_2048: 2006
            })
        );
        assert_eq!(
            symbol_font_text_stand_in("symbol", '\u{F0DE}'),
            Some(SymbolStandIn {
                ch: '\u{21D2}',
                advance_2048: 2021
            })
        );
        // The same code in the other symbol font, another code in the same font, and a plain letter are not entries.
        assert_eq!(symbol_font_text_stand_in("Symbol", '\u{F0E0}'), None);
        assert_eq!(symbol_font_text_stand_in("Wingdings", '\u{F0DE}'), None);
        assert_eq!(symbol_font_text_stand_in("Wingdings", 'a'), None);
        assert_eq!(symbol_font_text_stand_in("Arial", '\u{F0E0}'), None);
    }

    #[test]
    fn symbol_font_stand_in_text_replaces_only_mapped_characters() {
        assert_eq!(
            symbol_font_stand_in_text("Wingdings", "\u{F0E0} then \u{F0E1}"),
            "\u{2192} then \u{F0E1}"
        );
        assert_eq!(
            symbol_font_stand_in_text("Calibri", "\u{F0E0} "),
            "\u{F0E0} ",
            "a typeface that is not a symbol font leaves the text alone"
        );
    }

    /// Wingdings' arrow is 2006/2048 em wide, DejaVu Sans's own arrows 1716: a run set in DejaVu with its own advance puts the text after the
    /// arrow 3.8 px early at 20 pt (the line of `lo_sd_tdf106638`). The stand-in face gives the arrow the real advance and the space the
    /// advance of the run's own (latin) face, because PowerPoint sets the space after a symbol in the run's latin font.
    #[test]
    fn the_symbol_stand_in_face_sets_the_arrow_at_the_real_advance_and_the_space_at_the_latin_faces(
    ) {
        use xenon_layout::shape::Shaper;
        let shape = |font: &[u8], text: &str| -> Vec<(u32, i64)> {
            xenon_layout::shape::RustybuzzShaper
                .shape(font, text)
                .expect("shapes")
                .glyphs
                .iter()
                .map(|g| (g.glyph_id, g.x_advance))
                .collect()
        };
        let latin = resolve_face(FontFamily::LiberationSans, false, false);
        let face = symbol_stand_in_face(latin, false);
        let got = shape(face, "\u{2192} \u{21D2}");
        let space = shape(latin, " ")[0].1;
        assert_eq!(got.len(), 3);
        assert_ne!(got[0].0, 0, "the arrow is a real glyph, not .notdef");
        assert_eq!(got[0].1, 2006, "Wingdings' arrow");
        assert_eq!(got[1].1, space, "the latin face's space");
        assert_eq!(got[2].1, 2021, "Symbol's double arrow");
        // Built once per latin face.
        assert!(std::ptr::eq(
            face.as_ptr(),
            symbol_stand_in_face(latin, false).as_ptr()
        ));
        assert!(!std::ptr::eq(
            face.as_ptr(),
            symbol_stand_in_face(resolve_face(FontFamily::Carlito, false, false), false).as_ptr()
        ));
    }

    #[test]
    fn text_is_symbol_stand_ins_only_when_every_visible_character_is_one() {
        assert!(text_is_symbol_stand_ins("\u{2192} "));
        assert!(text_is_symbol_stand_ins("\u{21D2}"));
        assert!(!text_is_symbol_stand_ins(" "));
        assert!(!text_is_symbol_stand_ins(""));
        assert!(!text_is_symbol_stand_ins("\u{2192} next"));
    }

    // -- known_symbol_font_bullet_glyph_substitute: the one confirmed,
    // root-caused Wingdings-bullet entry, and nothing beyond it --

    #[test]
    fn known_symbol_font_bullet_glyph_substitute_maps_wingdings_section_sign_to_black_small_square()
    {
        assert_eq!(
            known_symbol_font_bullet_glyph_substitute("Wingdings", '\u{00A7}'),
            Some('\u{25AA}')
        );
    }

    #[test]
    fn the_o_slash_bullet_is_drawn_as_geometry_and_no_longer_substituted_from_a_text_font() {
        // The two mechanisms must not both answer for one mark: a
        // substituted `>` painted underneath a drawn dart would be a
        // silent double-paint, and `>` is exactly the answer this change
        // replaces (measured IoU 0.507 against PowerPoint's own bullet,
        // against 0.925 for the drawn path -- see the outline's own doc
        // comment).
        assert_eq!(
            known_symbol_font_bullet_glyph_substitute("Wingdings", '\u{00D8}'),
            None
        );
        assert_eq!(
            known_symbol_font_bullet_outline("Wingdings", '\u{00D8}'),
            Some(&WINGDINGS_RIGHT_ARROWHEAD)
        );
    }

    #[test]
    fn the_o_slash_bullets_two_encodings_resolve_to_one_outline() {
        // The raw byte and its PUA-shifted twin name the same glyph in
        // the same font; two rows for them could drift apart.
        assert_eq!(
            known_symbol_font_bullet_outline("Wingdings", '\u{F0D8}'),
            known_symbol_font_bullet_outline("Wingdings", '\u{00D8}')
        );
    }

    /// Both encodings of Wingdings 3's own `0x7D` reach the triangle --
    /// a deck may author the raw byte or its PUA-shifted twin, and they
    /// name one glyph in one font.
    #[test]
    fn known_symbol_font_bullet_outline_maps_wingdings_3_right_triangle() {
        for ch in ['\u{007D}', '\u{F07D}'] {
            let got = known_symbol_font_bullet_outline("Wingdings 3", ch)
                .expect("Wingdings 3 0x7D is a measured entry");
            assert!(
                std::ptr::eq(got, &WINGDINGS3_RIGHT_TRIANGLE),
                "both encodings must share one entry"
            );
        }
    }

    /// The table is per (typeface, codepoint) and generalizes to
    /// neither axis: `Wingdings 3` is not `Wingdings`, and `0x7D` in one
    /// is not `0x7D` in the other. Knowing a codepoint is PUA-shifted
    /// says what the ENCODING is and nothing about the SHAPE.
    #[test]
    fn known_symbol_font_bullet_outline_does_not_generalize_wingdings_3() {
        // The triangle's own byte under the plain Wingdings face is a
        // different glyph entirely, and is not claimed here.
        assert!(known_symbol_font_bullet_outline("Wingdings", '\u{F07D}').is_none());
        // The dart's own byte under Wingdings 3 likewise.
        assert!(known_symbol_font_bullet_outline("Wingdings 3", '\u{F0D8}').is_none());
        // Neither face claims an unmeasured codepoint.
        assert!(known_symbol_font_bullet_outline("Wingdings 3", 'A').is_none());
        // And the two faces that do have entries keep them.
        assert!(known_symbol_font_bullet_outline("Wingdings", '\u{F0D8}').is_some());
    }

    /// Case- and whitespace-insensitive like its sibling, so a deck
    /// authoring `wingdings 3` reaches the same entry.
    #[test]
    fn known_symbol_font_bullet_outline_wingdings_3_is_case_and_space_insensitive() {
        for name in ["Wingdings 3", "wingdings 3", "  WINGDINGS 3  "] {
            assert!(
                known_symbol_font_bullet_outline(name, '\u{F07D}').is_some(),
                "{name} must reach the triangle"
            );
        }
        // Not a prefix match: `Wingdings 2` is a different font.
        assert!(known_symbol_font_bullet_outline("Wingdings 2", '\u{F07D}').is_none());
    }

    /// The silhouette's own measured proportions, pinned so a later edit
    /// cannot quietly reshape it: three vertices, a flat back edge at one
    /// x, a tip on the horizontal midline, `753/2048` wide and
    /// `1432/2048` tall. PowerPoint's own export measures `0.368` of the
    /// BULLET's em wide at BOTH sizes this deck uses, which is what makes
    /// the width exact rather than one slide's rounding.
    #[test]
    fn wingdings_3_right_triangle_keeps_its_measured_proportions() {
        let [contour] = WINGDINGS3_RIGHT_TRIANGLE.contours else {
            panic!("the triangle is a single closed contour");
        };
        let [(bx0, by0), (tipx, tipy), (bx1, by1)] = contour else {
            panic!("three vertices, no notch: {contour:?}");
        };
        assert_eq!(bx0, bx1, "the back edge is vertical");
        assert_eq!(
            tipy,
            &((by0 + by1) / 2),
            "the tip sits on the silhouette's own horizontal midline"
        );
        assert_eq!(tipx - bx0, 753, "width, measured at 0.368 em");
        assert_eq!(by1 - by0, 1432, "height, measured at ~0.699 em");
    }

    #[test]
    fn known_symbol_font_bullet_outline_none_for_the_o_slash_under_another_typeface() {
        // U+00D8 is a perfectly ordinary letter outside a symbol font --
        // drawing an arrowhead for it there would corrupt real text. Same
        // guard the substitution table has always carried.
        assert!(known_symbol_font_bullet_outline("Calibri", '\u{00D8}').is_none());
        assert!(known_symbol_font_bullet_outline("Wingdings 2", '\u{00D8}').is_none());
        assert!(known_symbol_font_bullet_glyph_substitute("Calibri", '\u{00D8}').is_none());
    }

    #[test]
    fn known_symbol_font_bullet_outline_is_case_and_whitespace_insensitive_like_its_sibling() {
        assert!(known_symbol_font_bullet_outline("WINGDINGS", '\u{00D8}').is_some());
        assert!(known_symbol_font_bullet_outline("  wingdings  ", '\u{00D8}').is_some());
    }

    #[test]
    fn known_symbol_font_bullet_outline_maps_wingdings_l_to_a_solid_disc() {
        // Wingdings byte 0x6C, authored raw (`l`, the legacy GDI convention
        // `poi_45541_Footer`'s master uses) or PUA-shifted (`U+F06C`, 217
        // occurrences across the corpus): both name one glyph in one font,
        // a filled circle, so both reach one mark.
        for ch in ['l', '\u{F06C}'] {
            let got = known_symbol_font_bullet_outline("Wingdings", ch)
                .unwrap_or_else(|| panic!("Wingdings {ch:?} has no drawn mark"));
            assert_eq!(got.contours.len(), 1, "a disc is one solid contour");
        }
        assert_eq!(
            known_symbol_font_bullet_outline("Wingdings", 'l'),
            known_symbol_font_bullet_outline("Wingdings", '\u{F06C}')
        );
    }

    #[test]
    fn known_symbol_font_bullet_outline_maps_wingdings_v_to_four_diamonds() {
        // Wingdings byte 0x76, authored raw (`v`, `lo_sd_rightToLeftParagraph`) or PUA-shifted (`U+F076`): one glyph, four diamonds.
        for ch in ['v', '\u{F076}'] {
            let got = known_symbol_font_bullet_outline("Wingdings", ch)
                .unwrap_or_else(|| panic!("Wingdings {ch:?} has no drawn mark"));
            assert_eq!(got.contours.len(), 4, "four separate diamonds");
            assert_eq!(got.advance, 1825);
        }
        // An ordinary `v` in any other face keeps painting the letter.
        assert!(known_symbol_font_bullet_outline("Calibri", 'v').is_none());
        assert!(known_symbol_font_bullet_outline("Wingdings 3", 'v').is_none());
    }

    #[test]
    fn known_symbol_font_bullet_outline_does_not_draw_a_disc_for_an_ordinary_l() {
        // `l` is just a letter outside a symbol font -- a bullet authored
        // in any other face must keep painting what it asks for -- and
        // inside Wingdings the row is that one byte, not its neighbours.
        assert!(known_symbol_font_bullet_outline("Calibri", 'l').is_none());
        assert!(known_symbol_font_bullet_outline("Arial", '\u{F06C}').is_none());
        assert!(known_symbol_font_bullet_outline("Wingdings 2", 'l').is_none());
        assert!(known_symbol_font_bullet_outline("Wingdings 3", 'l').is_none());
        assert!(known_symbol_font_bullet_outline("Wingdings", 'm').is_none());
        assert!(known_symbol_font_bullet_outline("Wingdings", 'k').is_none());
        assert!(known_symbol_font_bullet_outline("Wingdings", '\u{F06D}').is_none());
        // The name matching is as lenient as its siblings'.
        assert!(known_symbol_font_bullet_outline("  WINGDINGS ", 'l').is_some());
    }

    #[test]
    fn the_drawn_wingdings_l_disc_is_round_and_the_size_powerpoint_paints() {
        // Every expected number is read from PowerPoint's OWN render
        // (`poi_45541_Footer` slides 4-7): 23 bullets fit a
        // disc of radius 9.65 px (area 292 px, sd 0.01 px) whose centre
        // sits 12.79 px right of the pen and 12.59 px above the baseline at
        // that deck's 34.13 px bullet em -- 0.2827 em, 0.3747 em and 0.3689
        // em, i.e. 579, 767 and 755 units of a 2048-unit em.
        let outline = known_symbol_font_bullet_outline("Wingdings", 'l').unwrap();
        let contour = outline.contours[0];
        let n = contour.len() as f64;
        let (mut cx, mut cy) = (0.0, 0.0);
        for &(x, y) in contour {
            cx += f64::from(x);
            cy += f64::from(y);
        }
        cx /= n;
        cy /= n;
        let radii: Vec<f64> = contour
            .iter()
            .map(|&(x, y)| ((f64::from(x) - cx).powi(2) + (f64::from(y) - cy).powi(2)).sqrt())
            .collect();
        let mean = radii.iter().sum::<f64>() / n;
        assert!(
            radii.iter().all(|r| (r - mean).abs() <= 1.5),
            "round to within a unit and a half of the mean radius: {radii:?}"
        );
        assert!(
            (mean - 579.0).abs() <= 2.0,
            "radius {mean:.1} units; PowerPoint's disc is 579"
        );
        assert!(
            (cx - 767.0).abs() <= 2.0,
            "centre x {cx:.1} units, measured 767"
        );
        assert!(
            (cy - 755.0).abs() <= 2.0,
            "centre y {cy:.1} units above the baseline, measured 755"
        );
        // Real Wingdings sets the glyph in 0.7466 em of advance (1529 of
        // 2048), carried real although nothing visible depends on it: a
        // bullet mark is emitted on a synthetic line of its own.
        assert_eq!(outline.advance, 1529);
    }

    /// Looks `byte` up the same way `xenon_raster::wmf` does.
    fn metafile_mark(typeface: &str, charset: u8, byte: u8) -> Option<xenon_raster::wmf::SymbolMark> {
        known_symbol_font_metafile_marks(typeface, charset)
            .and_then(|t| t.iter().find_map(|&(b, m)| (b == byte).then_some(m)))
    }

    #[test]
    fn webdings_symbol_bytes_map_to_the_two_marks_measured_from_powerpoints_own_export() {
        // The full em square, `y = -410..1638` on a 2048-unit em: an
        // ellipse for 0x6E (the matrix's feasibility dot) and the same
        // box filled for 0x67 (the legend's swatch).
        assert_eq!(
            metafile_mark("Webdings", 2, 0x6E),
            Some(xenon_raster::wmf::SymbolMark::FilledEllipse {
                x0: 0,
                y0: -410,
                x1: 2048,
                y1: 1638,
            })
        );
        assert_eq!(
            metafile_mark("Webdings", 2, 0x67),
            Some(xenon_raster::wmf::SymbolMark::FilledRect {
                x0: 0,
                y0: -410,
                x1: 2048,
                y1: 1638,
            })
        );
    }

    #[test]
    fn the_metafile_mark_table_is_exactly_the_two_bytes_the_corpus_draws() {
        // The scope the census fixed, pinned: two rows, and no third.
        // Every other `Webdings` byte -- including the neighbours of the
        // two that are mapped -- is deliberately absent, because no
        // corpus metafile draws one and so none can be measured.
        let table = known_symbol_font_metafile_marks("Webdings", 2).expect("the table exists");
        assert_eq!(table.len(), 2, "exactly the two measured rows");
        for byte in [0x20u8, 0x41, 0x66, 0x68, 0x6D, 0x6F, 0x7E] {
            assert_eq!(
                metafile_mark("Webdings", 2, byte),
                None,
                "byte {byte:#04X} is deliberately unmapped"
            );
        }
    }

    #[test]
    fn a_metafile_logfont_on_a_text_charset_is_taken_at_its_word() {
        // `SYMBOL_CHARSET` (2) is GDI's own declaration that the bytes
        // index the named face's glyph table. A `LOGFONT` naming the same
        // face on any other charset is declaring ordinary characters, and
        // is not second-guessed from the face name.
        for charset in [0u8, 1, 128, 238, 255] {
            assert!(
                known_symbol_font_metafile_marks("Webdings", charset).is_none(),
                "charset {charset} is not SYMBOL_CHARSET"
            );
        }
    }

    #[test]
    fn the_metafile_mark_table_names_only_webdings() {
        // The sibling symbol faces are deliberately absent for the same
        // reason the unmapped bytes are: no corpus metafile draws one, so
        // there is nothing to measure a row against.
        for face in ["Wingdings", "Wingdings 2", "Wingdings 3", "Symbol", "Arial", ""] {
            assert!(
                known_symbol_font_metafile_marks(face, 2).is_none(),
                "{face} has no measured table"
            );
        }
    }

    #[test]
    fn the_metafile_mark_table_is_case_and_whitespace_insensitive_like_its_siblings() {
        assert!(known_symbol_font_metafile_marks("WEBDINGS", 2).is_some());
        assert!(known_symbol_font_metafile_marks("  webdings  ", 2).is_some());
    }

    #[test]
    fn known_symbol_font_bullet_outline_none_for_a_char_with_no_measured_entry() {
        // The table answers for measured glyphs only -- it is not, and
        // must never quietly become, a symbol-font codepoint mapping.
        assert!(known_symbol_font_bullet_outline("Wingdings", '\u{00A7}').is_none());
        assert!(known_symbol_font_bullet_outline("Wingdings", '\u{272D}').is_none());
        assert!(known_symbol_font_bullet_outline("Wingdings", 'A').is_none());
    }

    #[test]
    fn the_drawn_o_slash_arrowhead_reproduces_the_proportions_measured_off_powerpoint() {
        // Every expected number here is read from PowerPoint's OWN render
        // (ppt_png_multi/poi_aptia_s3.png), never from this engine's:
        // that bullet's ink is 17.4 x 20.1 px on a ~27.9 px em, i.e.
        // aspect 0.866, with its concave notch 5.8 px (0.33 of the width)
        // in from the back edge and its widest row exactly halfway down.
        let outer = WINGDINGS_RIGHT_ARROWHEAD.contours[0];
        let (min_x, max_x) = (
            outer.iter().map(|p| p.0).min().unwrap(),
            outer.iter().map(|p| p.0).max().unwrap(),
        );
        let (min_y, max_y) = (
            outer.iter().map(|p| p.1).min().unwrap(),
            outer.iter().map(|p| p.1).max().unwrap(),
        );
        let (w, h) = (f64::from(max_x - min_x), f64::from(max_y - min_y));
        assert!(
            (w / h - 0.866).abs() < 0.01,
            "aspect {:.3}, PowerPoint's own bullet measures 0.866",
            w / h
        );
        assert_eq!(
            min_y, 0,
            "the mark sits ON the baseline: PowerPoint's ink bottom is \
             within half a pixel of that line's own baseline"
        );
        // The notch: the one x that is neither the back edge nor the tip.
        let notch = outer
            .iter()
            .map(|p| p.0)
            .find(|&x| x != min_x && x != max_x)
            .expect("a dart has a notch; a plain triangle would not");
        assert!(
            (f64::from(notch - min_x) / w - 0.334).abs() < 0.02,
            "notch depth {:.3} of the width; measured 0.33",
            f64::from(notch - min_x) / w
        );
        // Vertical symmetry about the tip, which is what pins the tip's
        // own height: in the ground truth, row 198-k and row 198+k carry
        // the same ink span for every k up to 10.
        let tip_y = outer
            .iter()
            .find(|p| p.0 == max_x)
            .expect("the tip is the rightmost vertex")
            .1;
        assert_eq!(tip_y * 2, max_y, "the tip sits exactly at mid-height");
    }

    #[test]
    fn the_drawn_o_slash_arrowheads_lighted_facet_is_a_real_hole() {
        // PowerPoint's own pixels: from row 192 to row 197 the mark has
        // TWO ink runs per row with paper between them -- an upper facet
        // that is outlined, not filled. Under nonzero winding that only
        // comes out as a hole if the two contours wind opposite ways, so
        // this test measures the winding rather than trusting the vertex
        // order to look right.
        fn double_area(c: &[(i32, i32)]) -> i64 {
            (0..c.len())
                .map(|i| {
                    let (x0, y0) = c[i];
                    let (x1, y1) = c[(i + 1) % c.len()];
                    i64::from(x0) * i64::from(y1) - i64::from(x1) * i64::from(y0)
                })
                .sum()
        }
        let cs = WINGDINGS_RIGHT_ARROWHEAD.contours;
        assert_eq!(cs.len(), 2, "silhouette plus one counter");
        assert!(
            double_area(cs[0]).signum() != double_area(cs[1]).signum(),
            "silhouette {} and counter {} wind the same way, so the \
             lighted facet would paint solid",
            double_area(cs[0]),
            double_area(cs[1])
        );
        // Flush with the midline, not inset from it: the ground truth has
        // no seam at all between the lighted facet and the solid wedge.
        let mid = WINGDINGS_RIGHT_ARROWHEAD.contours[0]
            .iter()
            .map(|p| p.1)
            .max()
            .unwrap()
            / 2;
        assert_eq!(
            cs[1].iter().filter(|p| p.1 == mid).count(),
            2,
            "two of the counter's vertices must sit on the midline itself"
        );
    }

    #[test]
    fn known_symbol_font_bullet_glyph_substitute_is_case_insensitive_on_the_typeface_name() {
        assert_eq!(
            known_symbol_font_bullet_glyph_substitute("WINGDINGS", '\u{00A7}'),
            Some('\u{25AA}')
        );
        assert_eq!(
            known_symbol_font_bullet_glyph_substitute("wingdings", '\u{00A7}'),
            Some('\u{25AA}')
        );
    }

    #[test]
    fn known_symbol_font_bullet_glyph_substitute_trims_ascii_whitespace_on_the_typeface_name() {
        assert_eq!(
            known_symbol_font_bullet_glyph_substitute("  Wingdings  ", '\u{00A7}'),
            Some('\u{25AA}')
        );
    }

    #[test]
    fn known_symbol_font_bullet_glyph_substitute_none_for_a_different_typeface() {
        // Same raw byte, but a font this table has no confirmed evidence
        // for -- must not guess.
        assert_eq!(
            known_symbol_font_bullet_glyph_substitute("Webdings", '\u{00A7}'),
            None
        );
        assert_eq!(
            known_symbol_font_bullet_glyph_substitute("Calibri", '\u{00A7}'),
            None
        );
    }

    #[test]
    fn known_symbol_font_bullet_glyph_substitute_none_for_a_different_char() {
        // Same font, but a different raw byte this table has no confirmed
        // evidence for -- including the real Unicode Dingbats-block
        // codepoint (U+272D) the sibling `fix/bullet-buFont-tofu` branch's
        // own diagnosis found on a different fixture, deliberately never
        // added here (see this function's own doc comment for why).
        assert_eq!(
            known_symbol_font_bullet_glyph_substitute("Wingdings", 'A'),
            None
        );
        assert_eq!(
            known_symbol_font_bullet_glyph_substitute("Wingdings", '\u{272D}'),
            None
        );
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

    // -- vendored byte sanity: the four new Liberation Sans files --

    /// `(bytes, exact vendored length, sha256 pin)` for each of the four
    /// weights `font-intake-004` added, carrying the SHA-256 pin as well
    /// as the length — the stricter of the two patterns already in this
    /// module (`every_other_weight_is_real_nonempty_truetype_data_matching_its_own_pin`),
    /// chosen deliberately for a family vendored from a local file rather
    /// than fetched from a URL: the pin is the only thing that makes
    /// "these exact bytes" reproducible for anyone else.
    fn liberation_sans_weights() -> [(&'static [u8], usize, &'static str); 4] {
        [
            (
                LIBERATION_SANS_REGULAR,
                410_712,
                "76d04c18ea243f426b7de1f3ad208e927008f961dc5945e5aad352d0dfde8ee8",
            ),
            (
                LIBERATION_SANS_BOLD,
                414_456,
                "788abee4c806d660e8aee46689dd8540cd4bb98da03dcc9d171ce3efd99a9173",
            ),
            (
                LIBERATION_SANS_ITALIC,
                415_816,
                "e5bae5c4cde31f22142753855f4f8fb86da6ff39955ed3c0a11248b0d16948b0",
            ),
            (
                LIBERATION_SANS_BOLD_ITALIC,
                408_996,
                "698da70fc191cc5f33ad4d6d3fe830fe4624b898ea2e3169955928b7c491f1ee",
            ),
        ]
    }

    #[test]
    fn every_liberation_sans_weight_is_real_truetype_data_matching_its_own_pin() {
        use sha2::{Digest, Sha256};
        for (bytes, expected_len, expected_sha256) in liberation_sans_weights() {
            assert!(!bytes.is_empty(), "vendored font bytes must not be empty");
            assert_eq!(bytes.len(), expected_len, "exact vendored byte count");
            assert_eq!(&bytes[0..4], &[0x00, 0x01, 0x00, 0x00], "TrueType sfnt tag");
            let mut hasher = Sha256::new();
            hasher.update(bytes);
            let digest = hasher.finalize();
            let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, expected_sha256, "specs/assets.lock pin");
        }
    }

    /// Four genuinely different files, not one copied four times — the
    /// same failure mode `all_four_weights_are_pairwise_distinct_byte_sequences`
    /// guards for Carlito, and a live risk here because all four were
    /// copied from one directory by a loop over style names.
    #[test]
    fn all_four_liberation_sans_weights_are_pairwise_distinct_byte_sequences() {
        let all = [
            LIBERATION_SANS_REGULAR,
            LIBERATION_SANS_BOLD,
            LIBERATION_SANS_ITALIC,
            LIBERATION_SANS_BOLD_ITALIC,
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

    /// All four weights carry Arial's own line box, not just Regular —
    /// a bold run must not silently change the line height of the
    /// paragraph it sits in.
    #[test]
    fn every_liberation_sans_weight_carries_arials_own_vertical_metrics() {
        for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
            let face = resolve_face(FontFamily::LiberationSans, bold, italic);
            assert_eq!(
                vertical_metrics(face),
                ARIAL_VERTICAL_METRICS,
                "bold={bold} italic={italic}"
            );
        }
    }

    // ============ FontSet construction (LR-REQ-24..30) ============

    // -- classify_fs_type / LR-REQ-25 / LR-REQ-30 --

    #[test]
    fn classify_fs_type_restricted_bit_alone_blocks_activation() {
        let decision = classify_fs_type(FS_TYPE_RESTRICTED);
        assert!(!decision.may_activate);
        assert!(!decision.bitmap_only);
        assert!(!decision.no_subsetting);
    }

    #[test]
    fn classify_fs_type_restricted_combined_with_other_bits_still_blocks_activation() {
        // "most restrictive wins" (SPEC-16 fsType rights matrix
        // combination rule): restricted + bitmap-only + no-subsetting
        // together must still veto activation, not merely restricted
        // alone.
        let decision =
            classify_fs_type(FS_TYPE_RESTRICTED | FS_TYPE_BITMAP_ONLY | FS_TYPE_NO_SUBSETTING);
        assert!(!decision.may_activate);
    }

    #[test]
    fn classify_fs_type_non_restricted_bits_all_permit_activation_and_record_their_own_flags() {
        assert!(classify_fs_type(0x0000).may_activate);
        assert!(classify_fs_type(FS_TYPE_PREVIEW_PRINT).may_activate);
        assert!(classify_fs_type(FS_TYPE_EDITABLE).may_activate);

        let no_subset = classify_fs_type(FS_TYPE_NO_SUBSETTING);
        assert!(no_subset.may_activate);
        assert!(no_subset.no_subsetting);
        assert!(!no_subset.bitmap_only);

        let bitmap_only = classify_fs_type(FS_TYPE_BITMAP_ONLY);
        assert!(bitmap_only.may_activate);
        assert!(bitmap_only.bitmap_only);
        assert!(!bitmap_only.no_subsetting);
    }

    // -- read_fs_type_from_font_bytes (LR-REQ-25 real byte parsing, new
    //    this round) --

    /// Locate the `OS/2` table's `(offset, length)` within raw sfnt bytes
    /// via a small, dependency-free binary parse of the sfnt table
    /// directory (offset 4: `numTables:u16`; records start at offset 12,
    /// 16 bytes each: `tag:[u8;4]`, `checksum:u32`, `offset:u32`,
    /// `length:u32`) — used only to *locate* the table at a verified real
    /// offset (not a guessed one) so the sabotage/overwrite tests below
    /// can patch a genuine copy of real font bytes, mirroring the
    /// "hand-rolled binary parse, independently cross-checked" posture
    /// `font_conformance.rs`'s own doc comment already establishes for
    /// cmap format-4.
    fn locate_os2_table(bytes: &[u8]) -> (usize, usize) {
        let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
        for i in 0..num_tables {
            let rec = 12 + i * 16;
            if &bytes[rec..rec + 4] == b"OS/2" {
                let offset = u32::from_be_bytes([
                    bytes[rec + 8],
                    bytes[rec + 9],
                    bytes[rec + 10],
                    bytes[rec + 11],
                ]) as usize;
                let length = u32::from_be_bytes([
                    bytes[rec + 12],
                    bytes[rec + 13],
                    bytes[rec + 14],
                    bytes[rec + 15],
                ]) as usize;
                return (offset, length);
            }
        }
        panic!("OS/2 table not found in real bundled font bytes -- test fixture assumption broken");
    }

    /// `fsType` is a big-endian `u16` at relative offset 8 within `OS/2`
    /// (after `version:u16`@0, `xAvgCharWidth:i16`@2,
    /// `usWeightClass:u16`@4, `usWidthClass:u16`@6 — OS/2 spec field
    /// order, matching `read-fonts`'s own generated field order).
    fn patch_fs_type(buf: &mut [u8], new_fs_type: u16) {
        let (os2_offset, os2_len) = locate_os2_table(buf);
        assert!(os2_len >= 10, "OS/2 table too short to contain fsType");
        let fs_type_offset = os2_offset + 8;
        buf[fs_type_offset..fs_type_offset + 2].copy_from_slice(&new_fs_type.to_be_bytes());
    }

    #[test]
    fn read_fs_type_from_font_bytes_reads_the_real_installable_value_from_every_bundled_regular_face(
    ) {
        // Every bundled face is a real, open-license, installable font --
        // its own genuine, unmodified `OS/2.fsType` must read back as 0
        // (no restriction bits set), independently confirming the bundled
        // assets themselves carry no embedding restriction, not just
        // asserting it. Worth noting for the newest of them: real
        // Monotype Arial's own fsType is 0x0008 (editable-embedding),
        // which is exactly the kind of restriction an engine-bundled set
        // must not inherit -- Liberation Sans carries 0.
        for bytes in [
            CARLITO_REGULAR,
            TINOS_REGULAR,
            COUSINE_REGULAR,
            CALADEA_REGULAR,
            LIBERATION_SANS_REGULAR,
        ] {
            assert_eq!(read_fs_type_from_font_bytes(bytes), Some(0));
        }
    }

    #[test]
    fn read_fs_type_from_font_bytes_returns_none_never_panics_on_unparseable_bytes() {
        assert_eq!(read_fs_type_from_font_bytes(&[]), None);
        assert_eq!(read_fs_type_from_font_bytes(b"not a font at all"), None);
        // A real sfnt header truncated well before its own table
        // directory even finishes -- a realistic "partial download"
        // shape, not just an empty slice.
        assert_eq!(read_fs_type_from_font_bytes(&CARLITO_REGULAR[0..20]), None);
    }

    #[test]
    fn read_fs_type_from_font_bytes_reads_a_real_patched_restricted_value_from_genuine_bytes() {
        // A real, byte-level sabotage of a genuine font file (patch the
        // one real `OS/2.fsType` field inside an actual copy of Carlito's
        // own bytes), not a hand-fabricated fake struct -- proves the
        // read function actually walks the real sfnt table directory and
        // reads the real field, rather than e.g. always returning a
        // hardcoded value.
        let mut patched = CARLITO_REGULAR.to_vec();
        patch_fs_type(&mut patched, FS_TYPE_RESTRICTED);
        assert_eq!(
            read_fs_type_from_font_bytes(&patched),
            Some(FS_TYPE_RESTRICTED)
        );
        // The original constant itself must be untouched (patching a
        // owned copy, never mutating the embedded `&'static [u8]`).
        assert_eq!(read_fs_type_from_font_bytes(CARLITO_REGULAR), Some(0));
    }

    #[test]
    fn read_fs_type_from_font_bytes_reflects_the_latest_patch_not_a_stale_earlier_one() {
        // The standing "overwriting an already-populated value" test
        // discipline, applied to real bytes: patch the *same* buffer
        // twice with two different fsType values in sequence and confirm
        // each read reflects the latest write, not the first -- proves
        // the function re-reads the bytes fresh every call rather than
        // caching a first-seen value anywhere.
        let mut buf = CARLITO_REGULAR.to_vec();
        patch_fs_type(&mut buf, FS_TYPE_PREVIEW_PRINT);
        assert_eq!(
            read_fs_type_from_font_bytes(&buf),
            Some(FS_TYPE_PREVIEW_PRINT)
        );
        patch_fs_type(&mut buf, FS_TYPE_RESTRICTED);
        assert_eq!(
            read_fs_type_from_font_bytes(&buf),
            Some(FS_TYPE_RESTRICTED),
            "second patch must overwrite, not merge with or fall back to, the first"
        );
    }

    // -- FontCandidate::embedded_with_parsed_fs_type + FontSet::build
    //    end-to-end (real bytes -> real parse -> real gating) --

    #[test]
    fn embedded_with_parsed_fs_type_derives_fs_type_from_real_bytes_not_a_caller_assertion() {
        let candidate = FontCandidate::embedded_with_parsed_fs_type(
            "RealEmbedded".to_string(),
            false,
            false,
            Cow::Borrowed(CARLITO_REGULAR),
        );
        assert_eq!(candidate.fs_type, Some(0));
        assert_eq!(candidate.source, FontSource::Embedded);
        assert!(!candidate.bold && !candidate.italic);
    }

    #[test]
    fn font_set_build_rejects_an_embedded_candidate_whose_real_bytes_are_actually_restricted() {
        let mut patched = CARLITO_REGULAR.to_vec();
        patch_fs_type(&mut patched, FS_TYPE_RESTRICTED);
        let candidate = FontCandidate::embedded_with_parsed_fs_type(
            "RealRestrictedEmbedded".to_string(),
            false,
            false,
            Cow::Owned(patched),
        );
        let set = FontSet::build(&[candidate], false, &[]);
        assert!(
            !set.faces
                .iter()
                .any(|f| f.family == "RealRestrictedEmbedded"),
            "a face whose real, freshly-parsed OS/2.fsType is actually restricted must never \
             activate, end to end from real bytes"
        );
        assert_eq!(set.diagnostics.len(), 1);
        assert_eq!(set.diagnostics[0].family, "RealRestrictedEmbedded");
        assert_eq!(
            set.diagnostics[0].reason,
            FontRejectReason::EmbeddingRestricted
        );
    }

    #[test]
    fn font_set_build_activates_an_embedded_candidate_whose_real_bytes_are_actually_installable() {
        let candidate = FontCandidate::embedded_with_parsed_fs_type(
            "RealInstallableEmbedded".to_string(),
            false,
            false,
            Cow::Borrowed(CARLITO_REGULAR),
        );
        let set = FontSet::build(&[candidate], false, &[]);
        assert!(set.diagnostics.is_empty());
        // Structural/order check: still first in precedence order
        // (embedded before the 20 bundled faces), matching the plain
        // fake-candidate precedence test above -- the real-bytes
        // constructor does not change precedence semantics.
        assert_eq!(set.faces[0].family, "RealInstallableEmbedded");
        assert!(!set.faces[0].bitmap_only);
        assert!(!set.faces[0].no_subsetting);
        assert_eq!(set.faces.len(), 1 + 20);
    }

    // -- FontSet::build: precedence order (LR-REQ-24) --

    fn fake_candidate(family: &str, source: FontSource, fs_type: Option<u16>) -> FontCandidate {
        FontCandidate {
            family: family.to_string(),
            bold: false,
            italic: false,
            // Distinguishable, non-empty fake bytes -- this test
            // exercises ordering/gating, not real font parsing.
            bytes: Cow::Owned(format!("fake-bytes-for-{family}").into_bytes()),
            source,
            fs_type,
        }
    }

    #[test]
    fn font_set_build_orders_embedded_before_bundled_before_host() {
        let embedded = [fake_candidate("MyEmbedded", FontSource::Embedded, None)];
        let host = [fake_candidate("MyHostFont", FontSource::Host, None)];
        let set = FontSet::build(&embedded, true, &host);

        // Structural/order check, not just membership: the embedded
        // face must be first, the 20 bundled faces occupy the middle in
        // their own fixed family/weight order, and the host face is
        // last.
        assert_eq!(set.faces.len(), 1 + 20 + 1);
        assert_eq!(set.faces[0].family, "MyEmbedded");
        assert_eq!(set.faces[0].source, FontSource::Embedded);
        assert_eq!(set.faces[1].family, "Carlito");
        assert!(!set.faces[1].bold && !set.faces[1].italic);
        assert_eq!(set.faces[1].source, FontSource::EngineBundled);
        // Caladea BoldItalic keeps index 16 even though `font-intake-004`
        // added a fifth family -- it was appended, not inserted, so no
        // pre-existing face index moved.
        assert_eq!(set.faces[16].family, "Caladea");
        assert!(set.faces[16].bold && set.faces[16].italic);
        assert_eq!(set.faces[17].family, "Liberation Sans");
        assert!(!set.faces[17].bold && !set.faces[17].italic);
        assert_eq!(set.faces[20].family, "Liberation Sans");
        assert!(set.faces[20].bold && set.faces[20].italic);
        assert_eq!(set.faces.last().unwrap().family, "MyHostFont");
        assert_eq!(set.faces.last().unwrap().source, FontSource::Host);
    }

    #[test]
    fn font_set_build_excludes_host_candidates_when_not_allowed() {
        let host = [fake_candidate("MyHostFont", FontSource::Host, None)];
        let set = FontSet::build(&[], false, &host);
        assert_eq!(set.faces.len(), 20, "host font must not appear at all");
        assert!(!set.faces.iter().any(|f| f.family == "MyHostFont"));
    }

    #[test]
    fn font_set_build_rejects_restricted_embedded_font_with_a_recorded_diagnostic() {
        let embedded = [fake_candidate(
            "RestrictedFace",
            FontSource::Embedded,
            Some(FS_TYPE_RESTRICTED),
        )];
        let set = FontSet::build(&embedded, false, &[]);
        assert_eq!(set.faces.len(), 20, "restricted face excluded from faces");
        assert!(!set.faces.iter().any(|f| f.family == "RestrictedFace"));
        assert_eq!(set.diagnostics.len(), 1);
        assert_eq!(set.diagnostics[0].family, "RestrictedFace");
        assert_eq!(
            set.diagnostics[0].reason,
            FontRejectReason::EmbeddingRestricted
        );
    }

    #[test]
    fn font_set_build_activates_a_non_restricted_embedded_font_and_records_its_bitmap_only_flag() {
        let embedded = [fake_candidate(
            "BitmapFace",
            FontSource::Embedded,
            Some(FS_TYPE_BITMAP_ONLY),
        )];
        let set = FontSet::build(&embedded, false, &[]);
        assert!(set.diagnostics.is_empty());
        let face = set
            .faces
            .iter()
            .find(|f| f.family == "BitmapFace")
            .expect("bitmap-only face must still be activated");
        assert!(face.bitmap_only);
        assert!(!face.no_subsetting);
    }

    // -- FontSet fingerprint (LR-REQ-26) --

    #[test]
    fn fingerprint_is_deterministic_for_the_same_engine_only_set() {
        let a = FontSet::default_engine_only();
        let b = FontSet::default_engine_only();
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_eq!(a.fingerprint.len(), 64, "sha256 hex is 64 chars");
    }

    #[test]
    fn fingerprint_is_invariant_under_candidate_input_order_for_the_same_activated_set() {
        let one = fake_candidate("Alpha", FontSource::Embedded, None);
        let two = fake_candidate("Beta", FontSource::Embedded, None);

        let forward = FontSet::build(&[one.clone(), two.clone()], false, &[]);
        let reversed = FontSet::build(&[two, one], false, &[]);

        // Same activated *set* of faces, supplied in a different input
        // order -- LR-REQ-26/FONT-A1 step 5 sorts before hashing, so the
        // fingerprint must be identical even though `faces`' own
        // resolution-relevant order differs between the two sets.
        assert_ne!(
            forward.faces[0].family, reversed.faces[0].family,
            "resolution order does differ between the two builds"
        );
        assert_eq!(forward.fingerprint, reversed.fingerprint);
    }

    #[test]
    fn fingerprint_changes_when_the_activated_face_set_changes() {
        let baseline = FontSet::default_engine_only();
        let extra = fake_candidate("ExtraEmbedded", FontSource::Embedded, None);
        let with_extra = FontSet::build(&[extra], false, &[]);
        assert_ne!(baseline.fingerprint, with_extra.fingerprint);
    }

    #[test]
    fn fingerprint_excludes_rejected_restricted_candidates() {
        // A restricted candidate is excluded from `faces` entirely, so
        // it must not perturb the fingerprint either -- the fingerprint
        // is over *activated* faces only.
        let baseline = FontSet::default_engine_only();
        let restricted =
            fake_candidate("Restricted", FontSource::Embedded, Some(FS_TYPE_RESTRICTED));
        let with_restricted = FontSet::build(&[restricted], false, &[]);
        assert_eq!(baseline.fingerprint, with_restricted.fingerprint);
    }

    // -- FontSet::resolve (LR-REQ-27/LR-REQ-28 partial) --

    #[test]
    fn resolve_prefers_the_first_precedence_match_over_a_same_named_later_one() {
        // Overwriting-an-already-populated-value class: an embedded
        // face named "Carlito" must win resolution over the later
        // engine-bundled "Carlito" face of the same weight, because
        // precedence order (embedded first) says so -- not be silently
        // overwritten by whichever one a naive last-write-wins lookup
        // structure happened to see last.
        let embedded_carlito = fake_candidate("Carlito", FontSource::Embedded, None);
        let set = FontSet::build(&[embedded_carlito], false, &[]);

        let resolution = set
            .resolve("Carlito", false, false)
            .expect("Carlito must resolve");
        assert_eq!(resolution.step, FontResolutionStep::ExactFamilyMatch);
        let resolved = &set.faces[resolution.face_index];
        assert_eq!(resolved.source, FontSource::Embedded);
        assert_eq!(
            resolved.bytes.as_ref(),
            b"fake-bytes-for-Carlito".as_slice()
        );
    }

    #[test]
    fn resolve_falls_back_to_fontmap_substitution_when_no_exact_family_match_exists() {
        let set = FontSet::default_engine_only();
        // No face is literally named "Calibri" in the engine-only set
        // (the bundled substitute is named "Carlito"), so step 1 must
        // miss and step 3 (fontmap, via `family_for_typeface`) must hit.
        let resolution = set
            .resolve("Calibri", true, false)
            .expect("Calibri must resolve via fontmap substitution");
        assert_eq!(resolution.step, FontResolutionStep::FontmapSubstitution);
        let resolved = &set.faces[resolution.face_index];
        assert_eq!(resolved.family, "Carlito");
        assert!(resolved.bold && !resolved.italic);
        assert_eq!(resolved.bytes.as_ref(), CARLITO_BOLD);
    }

    #[test]
    fn resolve_falls_back_to_last_resort_carlito_regular_when_nothing_else_matches() {
        // Hand-built FontSet (bypassing `build`) whose only face is
        // Carlito Regular under a family name `family_for_typeface`
        // never maps anything to, so steps 1 and 3 must both miss and
        // step 6 (last resort) must be what resolves it.
        let mut hasher = Sha256::new();
        hasher.update(CARLITO_REGULAR);
        let digest = hasher.finalize();
        let mut sha256 = [0u8; 32];
        sha256.copy_from_slice(&digest);
        let set = FontSet {
            faces: vec![FontSetEntry {
                family: "Carlito".to_string(),
                bold: false,
                italic: false,
                source: FontSource::EngineBundled,
                bytes: Cow::Borrowed(CARLITO_REGULAR),
                sha256,
                bitmap_only: false,
                no_subsetting: false,
            }],
            diagnostics: vec![],
            fingerprint: String::new(),
        };
        let resolution = set
            .resolve("SomeTotallyUnmappedTypeface", true, true)
            .expect("must fall back to last resort");
        assert_eq!(resolution.step, FontResolutionStep::LastResort);
        assert_eq!(set.faces[resolution.face_index].family, "Carlito");
    }

    #[test]
    fn resolve_returns_none_for_a_font_set_with_no_activated_faces_at_all() {
        let empty = FontSet {
            faces: vec![],
            diagnostics: vec![],
            fingerprint: String::new(),
        };
        assert_eq!(empty.resolve("Calibri", false, false), None);
    }

    /// [`face_covering_text`]'s own ASCII short-circuit is only sound if
    /// every bundled face really does cover printable ASCII — asserted
    /// here rather than assumed, because the short-circuit skips the
    /// shaping check entirely for such text and would silently keep a
    /// `.notdef` if it were ever false.
    #[test]
    fn every_bundled_face_covers_printable_ascii() {
        let ascii: String = (0x20u8..=0x7Eu8).map(char::from).collect();
        for family in FALLBACK_FAMILIES {
            for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
                let face = resolve_face(family, bold, italic);
                assert!(
                    face_covers_text(face, &ascii),
                    "{family:?} bold={bold} italic={italic} must cover every \
                     printable ASCII character -- face_covering_text's own \
                     `text.is_ascii()` short-circuit depends on it"
                );
            }
        }
    }

    /// The `lo_oox_tdf125085_WordArtFontTheme` fixture's own two words.
    /// Carlito has no Hebrew; Tinos does, and wins the fixed order.
    #[test]
    fn hebrew_text_falls_back_off_carlito_to_a_covering_bundled_face() {
        let hebrew = "\u{5DE}\u{5D3}\u{5D9}\u{5E0}\u{5EA}"; // "medinat"
        assert!(
            !face_covers_text(CARLITO_REGULAR, hebrew),
            "premise: Carlito must NOT cover Hebrew -- if it ever does, \
             this test proves nothing and the fallback is untested"
        );
        let chosen = face_covering_text(CARLITO_REGULAR, hebrew, false, false);
        assert!(
            face_covers_text(chosen, hebrew),
            "the fallback must land on a face that actually covers the text"
        );
        let which = |face: &'static [u8]| -> &'static str {
            for (name, bytes) in [
                ("Carlito", CARLITO_REGULAR),
                ("Tinos", TINOS_REGULAR),
                ("Cousine", COUSINE_REGULAR),
                ("Caladea", CALADEA_REGULAR),
                ("Liberation Sans", LIBERATION_SANS_REGULAR),
            ] {
                if face == bytes {
                    return name;
                }
            }
            "unknown"
        };
        assert_eq!(
            which(chosen),
            "Tinos",
            "FALLBACK_FAMILIES order must be deterministic: Carlito is \
             tried first and fails, so Tinos wins"
        );
        assert!(
            face_covering_text(CARLITO_REGULAR, hebrew, true, false) == TINOS_BOLD,
            "the fallback must keep the run's own bold/italic weight"
        );
    }

    /// The counterpart to the fallback: a run the preferred face can draw
    /// *part* of must keep that face. Re-facing the whole run to reach one
    /// uncovered word would move every Latin advance around it — measured,
    /// this crate's own mixed-script BiDi fixture text is exactly such a
    /// run, and the looser gate re-split its wrapped line.
    #[test]
    fn a_mixed_script_run_keeps_its_preferred_face_even_though_part_is_uncovered() {
        let mixed = "Hello \u{5E9}\u{5DC}\u{5D5}\u{5DD} 123 world";
        assert!(
            !face_covers_text(CARLITO_REGULAR, mixed),
            "premise: Carlito must be missing the Hebrew part"
        );
        assert!(
            !face_draws_nothing_of(CARLITO_REGULAR, mixed),
            "premise: Carlito must still draw the Latin part"
        );
        assert!(
            face_covering_text(CARLITO_REGULAR, mixed, false, false) == CARLITO_REGULAR,
            "a partly-covered run must not be re-faced"
        );
    }

    /// A run the preferred face already covers must come back byte-
    /// identical — the fallback is additive, never a re-selection.
    #[test]
    fn face_covering_text_leaves_a_covered_run_on_its_preferred_face() {
        for family in FALLBACK_FAMILIES {
            let preferred = resolve_face(family, false, false);
            for text in ["Hello world", "", "1234 !?", "caf\u{e9} na\u{ef}ve"] {
                let chosen = face_covering_text(preferred, text, false, false);
                assert!(
                    std::ptr::eq(chosen.as_ptr(), preferred.as_ptr()),
                    "{family:?} already covers {text:?} -- must not be \
                     re-selected"
                );
            }
        }
    }

    /// The other half of the Hebrew fixture: having found a face that
    /// *can* draw the word, the shaper must also lay it out **right to
    /// left**. Proven positionally, not by trusting the direction flag —
    /// each character is shaped alone to learn its own glyph id, then the
    /// whole word is shaped and its glyph sequence must be that list
    /// **reversed**, which is exactly what visual order means for RTL.
    ///
    /// Shaped left-to-right (what this engine did before
    /// `shaping_direction_is_rtl` existed) the sequence comes back in
    /// logical order instead and the word paints mirrored.
    #[test]
    fn hebrew_shapes_right_to_left_so_the_first_character_paints_rightmost() {
        use xenon_layout::shape::{RustybuzzShaper, Shaper};
        let word = "\u{5DE}\u{5D3}\u{5D9}\u{5E0}\u{5EA}";
        let face = face_covering_text(CARLITO_REGULAR, word, false, false);

        let per_char: Vec<u32> = word
            .chars()
            .map(|c| {
                let shaped = RustybuzzShaper
                    .shape(face, &c.to_string())
                    .expect("bundled face shapes one Hebrew character");
                assert_eq!(shaped.glyphs.len(), 1, "one character, one glyph");
                shaped.glyphs[0].glyph_id
            })
            .collect();
        assert!(
            per_char.iter().all(|&g| g != 0),
            "premise: the chosen face must really cover every character"
        );

        let whole = RustybuzzShaper
            .shape(face, word)
            .expect("bundled face shapes the whole word");
        let got: Vec<u32> = whole.glyphs.iter().map(|g| g.glyph_id).collect();
        let mut want = per_char.clone();
        want.reverse();
        assert_eq!(
            got, want,
            "an RTL word must come back in VISUAL order (logical order \
             reversed); logical order here would be {per_char:?}"
        );
    }

    /// Text no bundled family can render (CJK — none of the four Croscore
    /// faces carry it) must degrade to the preferred face unchanged, not
    /// to some arbitrary other family that is equally unable to draw it.
    #[test]
    fn face_covering_text_keeps_the_preferred_face_when_nothing_covers_the_text() {
        let cjk = "\u{65E5}\u{672C}\u{8A9E}";
        let chosen = face_covering_text(CALADEA_REGULAR, cjk, false, false);
        assert!(
            std::ptr::eq(chosen.as_ptr(), CALADEA_REGULAR.as_ptr()),
            "no bundled family covers CJK, so the preferred face must \
             survive rather than being swapped for another that also fails"
        );
    }

    /// The name that motivated this: the fixture's own `a:latin
    /// typeface="Arial Black"`, which carries no `a:rPr@b` of its own.
    #[test]
    fn typeface_is_heavy_recognises_the_black_and_heavy_suffixes() {
        assert!(typeface_is_heavy("Arial Black"));
        assert!(typeface_is_heavy("  Arial Black  "), "leading/trailing space is trimmed");
        assert!(typeface_is_heavy("arial black"), "matched case-insensitively");
        assert!(typeface_is_heavy("Franklin Gothic Heavy"));
        assert!(typeface_is_heavy("Open Sans ExtraBold"));
        assert!(typeface_is_heavy("Foo UltraBold"));
    }

    /// A trailing-token match, not a substring one -- these are ordinary
    /// faces whose names merely CONTAIN a weight word, and treating them
    /// as heavy would silently embolden real corpus text.
    #[test]
    fn typeface_is_heavy_does_not_fire_on_a_name_that_merely_contains_a_weight_word() {
        assert!(!typeface_is_heavy("Blackadder ITC"));
        assert!(!typeface_is_heavy("Black Chancery Regular"));
        assert!(!typeface_is_heavy("Heavyweight"));
        assert!(!typeface_is_heavy("Arial"));
        assert!(!typeface_is_heavy("Calibri"));
        assert!(!typeface_is_heavy(""));
    }

    /// "... Bold" is deliberately NOT heavy: that is the family's own
    /// ordinary bold, which `a:rPr@b` already resolves, so treating it as
    /// heavy here would be a second, double-counted emboldening.
    #[test]
    fn typeface_is_heavy_leaves_a_plain_bold_face_name_alone() {
        assert!(!typeface_is_heavy("Arial Bold"));
        assert!(!typeface_is_heavy("Helvetica Neue Bold"));
    }

    /// The mid-heavy suffixes this function was widened to cover — the
    /// same lossy-substitution problem "Arial Black" has, one weight
    /// class down. `Franklin Gothic Medium` is the name that drove it:
    /// `poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide
    /// 11's 24pt heading is set in it, carries no `a:rPr@b` anywhere up
    /// its inheritance chain, and rendered at the substitute's regular
    /// weight against a visibly heavier one in PowerPoint's own export.
    #[test]
    fn typeface_is_heavy_covers_the_mid_heavy_suffixes() {
        assert!(typeface_is_heavy("Franklin Gothic Medium"));
        assert!(typeface_is_heavy("Helvetica Neue Medium"));
        assert!(typeface_is_heavy("Graphik Semibold"));
        assert!(typeface_is_heavy("Foo Demi"));
        assert!(typeface_is_heavy("Foo DemiBold"));
        assert!(typeface_is_heavy("franklin gothic medium"), "case-insensitive");
    }

    /// A LIGHT face must never come back heavy. There is nothing lighter
    /// than regular in the bundled families to select, so the honest
    /// answer for these is the regular weight — and getting it wrong
    /// would be loud: `Calibri Light` alone is authored 118 times across
    /// 62 files of this corpus.
    #[test]
    fn typeface_is_heavy_never_fires_on_a_light_face() {
        assert!(!typeface_is_heavy("Calibri Light"));
        assert!(!typeface_is_heavy("Segoe UI Light"));
        assert!(!typeface_is_heavy("Expert Sans Extra Light"));
        assert!(!typeface_is_heavy("Helvetica Neue UltraLight"));
        assert!(!typeface_is_heavy("Roboto Thin"));
        assert!(
            !typeface_is_heavy("Medium Sans Regular"),
            "still a trailing-token match, not a substring one"
        );
    }

    /// The first glyph's advance of `text` shaped against `face` with kerning `on`, the pairs `except` names given back.
    fn first_advance(
        face: &[u8],
        text: &str,
        on: bool,
        except: xenon_layout::shape::KernExemptions,
    ) -> i64 {
        use xenon_layout::shape::{RustybuzzShaper, Shaper};
        RustybuzzShaper
            .shape_kerned_except(face, text, on, except)
            .unwrap()
            .glyphs[0]
            .x_advance
    }

    /// **PowerPoint sets no kerning at all in Lucida Sans Unicode** (`measure_pair_kerning.ps1` over the corpus's own 1 829 pairs, 100 pt: the
    /// distance between two characters is the first one's plain advance, every time), and the DejaVu Sans that stands in for it kerns 131 of
    /// them -- `Te` -348 font units, `Fo` -73, `re` -45, `ex` -36 -- which pulled "Rev. Dr. Robert Schuller" 10 px short over its 486 px
    /// (`poi_aascu` 5864 slide 34). So the Lucida stand-in gives EVERY pair its plain advance back; plain DejaVu (Verdana) keeps its kerning.
    #[test]
    fn the_lucida_stand_in_gets_every_pair_its_plain_advance_back() {
        use xenon_layout::shape::KernExemptions;
        let face = resolve_face(FontFamily::DejaVuSansLucida, false, false);
        let exempt = kern_exemptions_for_font(face);
        for pair in ["Te", "Fo", "re", "ex", "ft", "r."] {
            let plain = first_advance(face, pair, false, KernExemptions::NONE);
            assert!(
                first_advance(face, pair, true, KernExemptions::NONE) < plain,
                "premise: DejaVu kerns {pair:?}"
            );
            assert_eq!(first_advance(face, pair, true, exempt), plain, "{pair:?}");
        }
        assert_eq!(
            kern_exemptions_for_font(DEJAVU_SANS_REGULAR),
            KernExemptions::NONE,
            "Verdana's DejaVu keeps its kerning"
        );
    }

    /// **Century Gothic's files hold no kerning at all**: `GOTHIC.TTF`, `GOTHICB.TTF`, `GOTHICI.TTF` and `GOTHICBI.TTF` have neither a `kern` table nor a `GPOS`, so
    /// PowerPoint has no pair to set (the same finding `measure_pair_kerning.ps1` made for Lucida Sans Unicode), and the Liberation Sans that stands in for it kerns
    /// `AV`, `Te`, `To`, `Wa`, `Yo` and `r.` like Arial. The Century Gothic stand-ins give EVERY pair its plain advance back; plain Liberation Sans (Arial) keeps its
    /// kerning.
    #[test]
    fn the_century_gothic_stand_in_gets_every_pair_its_plain_advance_back() {
        use xenon_layout::shape::KernExemptions;
        for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
            let face = resolve_face(FontFamily::LiberationSansCenturyGothic, bold, italic);
            let exempt = kern_exemptions_for_font(face);
            for pair in ["AV", "Te", "To", "Wa", "Yo", "r."] {
                let plain = first_advance(face, pair, false, KernExemptions::NONE);
                assert!(
                    first_advance(face, pair, true, KernExemptions::NONE) < plain,
                    "premise: Liberation Sans kerns {pair:?} (bold {bold}, italic {italic})"
                );
                assert_eq!(
                    first_advance(face, pair, true, exempt),
                    plain,
                    "{pair:?} (bold {bold}, italic {italic})"
                );
            }
        }
        assert_eq!(
            kern_exemptions_for_font(LIBERATION_SANS_REGULAR),
            KernExemptions::NONE,
            "Arial's Liberation Sans keeps its kerning"
        );
    }

    /// **Calibri sets no kerning on a pair holding a hyphen-minus, and Carlito has it** (`TextRange.Characters(i, 1).BoundLeft` over the
    /// corpus's own pairs, `xenon_layout::shape::KernExemptions`), so Carlito's hyphen pairs get their plain advance back and its other pairs
    /// keep their kerning. The premise is asserted too: every pair named here really is kerned by Carlito.
    #[test]
    fn carlito_gives_a_hyphen_pair_its_plain_advance_back_and_keeps_every_other_kern() {
        use xenon_layout::shape::KernExemptions;
        let exempt = kern_exemptions_for_font(CARLITO_REGULAR);
        for pair in ["t-", "r-", "y-", "T-", "-Y", "k-", "-f"] {
            let plain = first_advance(CARLITO_REGULAR, pair, false, KernExemptions::NONE);
            assert_ne!(
                first_advance(CARLITO_REGULAR, pair, true, KernExemptions::NONE),
                plain,
                "{pair}: Carlito kerns it"
            );
            assert_eq!(
                first_advance(CARLITO_REGULAR, pair, true, exempt),
                plain,
                "{pair}: Calibri does not"
            );
        }
        for pair in ["AV", "st", "To", "Wa"] {
            let kerned = first_advance(CARLITO_REGULAR, pair, true, KernExemptions::NONE);
            assert_ne!(
                kerned,
                first_advance(CARLITO_REGULAR, pair, false, KernExemptions::NONE),
                "{pair}: Carlito kerns it"
            );
            assert_eq!(
                first_advance(CARLITO_REGULAR, pair, true, exempt),
                kerned,
                "{pair} keeps it"
            );
        }
    }

    /// PowerPoint rounds a glyph's PLAIN advance to a master unit and adds the pair kern at full precision (font units, scaled, not rounded):
    /// its pen position of every character of a 195-character Calibri 14 pt paragraph (`measure_char_lefts.ps1`) is that sum to 0.01 pt
    /// everywhere, where rounding the kerned advance as a whole is off by up to 0.44 pt along the line. Carlito `T` before `a` is 998 units
    /// plain and kerns -160: 55 master units and -1.09375 pt, a pen step of 5.78125 pt (PowerPoint: 25.78 - 20 = 5.78), not the 5.75 of the
    /// kerned 838 units taken to the nearest unit.
    #[test]
    fn a_kerned_carlito_pair_is_the_rounded_plain_advance_plus_the_exact_kern() {
        use xenon_layout::shape::{RustybuzzShaper, Shaper};
        let exempt = kern_exemptions_for_font(CARLITO_REGULAR);
        let on = RustybuzzShaper
            .shape_kerned_except(CARLITO_REGULAR, "Ta", true, exempt)
            .unwrap();
        let t = on.glyphs[0];
        assert_eq!((t.x_advance, t.x_kern), (838, -160));
        assert_eq!(t.to_emu(1400, 2048).x_advance, 87_313 - 13_891);
        assert_eq!(on.glyphs[1].x_kern, 0, "the last glyph kerns with nothing");
        let off = RustybuzzShaper
            .shape_kerned_except(CARLITO_REGULAR, "Ta", false, exempt)
            .unwrap();
        assert_eq!((off.glyphs[0].x_advance, off.glyphs[0].x_kern), (998, 0));
        // A hyphen pair takes no kern at all: the plain advance, rounded, and nothing added.
        let hyphen = RustybuzzShaper
            .shape_kerned_except(CARLITO_REGULAR, "r-", true, exempt)
            .unwrap();
        assert_eq!(hyphen.glyphs[0].x_kern, 0);
        assert_eq!(
            hyphen.glyphs[0].x_advance,
            first_advance(
                CARLITO_REGULAR,
                "r-",
                false,
                xenon_layout::shape::KernExemptions::NONE
            )
        );
    }

    /// In a whole word only the two glyphs of a pair change: "Rucksack-Faktor" gives back `k`'s and `-`'s advances (the pairs `k-` and `-F`)
    /// and every other glyph keeps what the kerned shaping gave it.
    #[test]
    fn the_exemption_reaches_only_the_glyphs_of_the_hyphen_pair() {
        use xenon_layout::shape::{RustybuzzShaper, Shaper};
        let text = "Rucksack-Faktor";
        let advances = |on: bool, except| -> Vec<i64> {
            RustybuzzShaper
                .shape_kerned_except(CARLITO_REGULAR, text, on, except)
                .unwrap()
                .glyphs
                .iter()
                .map(|g| g.x_advance)
                .collect()
        };
        let kerned = advances(true, xenon_layout::shape::KernExemptions::NONE);
        let plain = advances(false, xenon_layout::shape::KernExemptions::NONE);
        let exempt = advances(true, kern_exemptions_for_font(CARLITO_REGULAR));
        assert_eq!(kerned.len(), 15);
        for i in 0..kerned.len() {
            // R u c k s a c k - F a k t o r: the `k` before the hyphen is index 7, the hyphen 8
            let want = if i == 7 || i == 8 {
                plain[i]
            } else {
                kerned[i]
            };
            assert_eq!(exempt[i], want, "glyph {i}");
        }
        assert_ne!(
            kerned[7], plain[7],
            "the premise: `k-` is kerned in Carlito"
        );
    }

    /// All four Carlito weights carry the exemption; no other bundled face does, and nothing that is not a bundled face does either.
    #[test]
    fn only_the_carlito_faces_carry_the_hyphen_exemption() {
        use xenon_layout::shape::KernExemptions;
        for face in [
            CARLITO_REGULAR,
            CARLITO_BOLD,
            CARLITO_ITALIC,
            CARLITO_BOLD_ITALIC,
        ] {
            assert!(kern_exemptions_for_font(face).hyphen_minus);
        }
        for face in [
            LIBERATION_SANS_REGULAR,
            LIBERATION_SANS_BOLD,
            TINOS_REGULAR,
            TINOS_BOLD_ITALIC,
            COUSINE_REGULAR,
            CALADEA_REGULAR,
            DEJAVU_SANS_REGULAR,
        ] {
            assert_eq!(kern_exemptions_for_font(face), KernExemptions::NONE);
        }
        assert_eq!(kern_exemptions_for_font(&[1, 2, 3]), KernExemptions::NONE);
        assert_eq!(kern_exemptions_for_font(&[]), KernExemptions::NONE);
    }

    /// A run PowerPoint does not kern has nothing to give back, and the faces that DO kern a hyphen pair (Arial's Liberation Sans, here) are
    /// shaped as before.
    #[test]
    fn an_unkerned_run_and_a_face_that_kerns_hyphens_are_left_alone() {
        use xenon_layout::shape::KernExemptions;
        let exempt = kern_exemptions_for_font(CARLITO_REGULAR);
        assert_eq!(
            first_advance(CARLITO_REGULAR, "T-", false, exempt),
            first_advance(CARLITO_REGULAR, "T-", false, KernExemptions::NONE)
        );
        let arial = kern_exemptions_for_font(LIBERATION_SANS_REGULAR);
        assert_eq!(
            first_advance(LIBERATION_SANS_REGULAR, "T-", true, arial),
            first_advance(LIBERATION_SANS_REGULAR, "T-", true, KernExemptions::NONE)
        );
    }
}
