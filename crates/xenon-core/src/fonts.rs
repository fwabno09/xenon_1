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
//! retired / still open" section). There is still no cmap union index,
//! and still no Noto coverage set or Arimo (Arial's own Croscore
//! substitute is blocked on an upstream variable-font-only publication
//! this engine's font pipeline cannot instance yet — see
//! [`family_for_typeface`]'s own doc comment and `font-intake-003`'s
//! "Not adopted this round" section for the full account).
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
//! primitive, not the end-to-end pipeline.
//!
//! **Round 3 (SPEC-14 r3) closes the size-ceiling half of that same
//! sentence's old gap**: FONT-A1's own 32 MiB/face size ceiling
//! (SPEC-14 "Ceiling quick-reference" table, "font face bytes" row,
//! error-detail key `max_font_bytes`; also named directly in SPEC-14's
//! own "Edge cases" section -- "embedded font that is itself a ZIP bomb
//! ... faces > 32 MiB skipped + diagnostic") is now enforced in
//! [`FontSet::build`] itself, on every candidate's own `bytes.len()`,
//! checked first -- before the fsType decision and before the SHA-256
//! hash -- so an oversized candidate never pays for either (the
//! panic-freedom argument's own (c): "ceilings precede allocation
//! proportional to untrusted values"). This closes the
//! *ceiling-enforcement* primitive at the one seam that exists today;
//! it does not by itself create the still-missing real
//! `p:embeddedFont`-ingestion call site the paragraph above already
//! names as absent -- once that caller lands, oversized real document
//! bytes are already rejected here, honestly ahead of the caller that
//! will one day feed them.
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

// ================= FontSet construction (LR-REQ-24..30) =================

use std::borrow::Cow;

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

/// SPEC-14 "Ceiling quick-reference" table, "font face bytes" row
/// (default 32 MiB, error-detail key `max_font_bytes`) -- SEC-REQ-8's
/// "font stack size ceiling" and the spec's own "Edge cases" section
/// ("embedded font that is itself a ZIP bomb: faces > 32 MiB skipped +
/// diagnostic"). [`FontSet::build`] checks every candidate's own
/// `bytes.len()` against this ceiling *before* the fsType decision and
/// *before* the SHA-256 hash (panic-freedom argument (c): "ceilings
/// precede allocation proportional to untrusted values") -- an
/// oversized candidate is skipped with a [`FontRejectReason::FaceTooLarge`]
/// diagnostic, never hashed, never activated, regardless of source
/// (embedded, engine-bundled, or host). 32 MiB (33,554,432 bytes) is
/// used for the "32 MB" the table's second column states, matching the
/// binary-prefix reading the edge-case sentence's own "32 MiB" spelling
/// makes explicit; a face at exactly this many bytes is accepted (the
/// breach condition is strictly-greater-than, "$>$ 32 MiB" read
/// literally), only a face one byte larger is skipped.
pub const MAX_FONT_FACE_BYTES: usize = 32 * 1024 * 1024;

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
    /// The candidate's own `bytes.len()` exceeded [`MAX_FONT_FACE_BYTES`]
    /// (SPEC-14 `max_font_bytes` ceiling row) -- the candidate was never
    /// hashed or fsType-decided; only its length was ever read to reach
    /// this decision.
    FaceTooLarge,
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

/// The four bundled Croscore families' engine-bundled candidates, in a
/// fixed canonical order (Carlito, Tinos, Cousine, Caladea; each family's
/// own four weights in Regular/Bold/Italic/BoldItalic order) — the
/// LR-REQ-24 "engine fonts" precedence tier's fixed contents.
fn engine_bundled_candidates() -> Vec<FontCandidate> {
    const FAMILIES: [(&str, FontFamily); 4] = [
        ("Carlito", FontFamily::Carlito),
        ("Tinos", FontFamily::Tinos),
        ("Cousine", FontFamily::Cousine),
        ("Caladea", FontFamily::Caladea),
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
            // SPEC-14 `max_font_bytes` ceiling: checked first, cheaply,
            // before either the fsType decision or the SHA-256 hash
            // below -- an oversized candidate never pays for either
            // (panic-freedom argument (c): ceilings precede work
            // proportional to untrusted values). See
            // `MAX_FONT_FACE_BYTES`'s own doc comment for the exact
            // byte threshold and the spec citations.
            if candidate.bytes.len() > MAX_FONT_FACE_BYTES {
                diagnostics.push(FontSetDiagnostic {
                    family: candidate.family,
                    bold: candidate.bold,
                    italic: candidate.italic,
                    reason: FontRejectReason::FaceTooLarge,
                });
                continue;
            }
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
            FontFamily::Tinos => "Tinos",
            FontFamily::Cousine => "Cousine",
            FontFamily::Caladea => "Caladea",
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
        // Every bundled Croscore face is a real, open-license,
        // installable font -- its own genuine, unmodified `OS/2.fsType`
        // must read back as 0 (no restriction bits set), independently
        // confirming the bundled assets themselves carry no embedding
        // restriction, not just asserting it.
        for bytes in [
            CARLITO_REGULAR,
            TINOS_REGULAR,
            COUSINE_REGULAR,
            CALADEA_REGULAR,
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
        // (embedded before the 16 bundled faces), matching the plain
        // fake-candidate precedence test above -- the real-bytes
        // constructor does not change precedence semantics.
        assert_eq!(set.faces[0].family, "RealInstallableEmbedded");
        assert!(!set.faces[0].bitmap_only);
        assert!(!set.faces[0].no_subsetting);
        assert_eq!(set.faces.len(), 1 + 16);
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

    /// Like [`fake_candidate`] but with caller-supplied `bytes`, for the
    /// `max_font_bytes` ceiling tests below, which need to control the
    /// exact byte length rather than a short distinguishable string.
    fn fake_candidate_with_bytes(
        family: &str,
        source: FontSource,
        fs_type: Option<u16>,
        bytes: Vec<u8>,
    ) -> FontCandidate {
        FontCandidate {
            family: family.to_string(),
            bold: false,
            italic: false,
            bytes: Cow::Owned(bytes),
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
        // face must be first, the 16 bundled faces occupy the middle in
        // their own fixed family/weight order, and the host face is
        // last.
        assert_eq!(set.faces.len(), 1 + 16 + 1);
        assert_eq!(set.faces[0].family, "MyEmbedded");
        assert_eq!(set.faces[0].source, FontSource::Embedded);
        assert_eq!(set.faces[1].family, "Carlito");
        assert!(!set.faces[1].bold && !set.faces[1].italic);
        assert_eq!(set.faces[1].source, FontSource::EngineBundled);
        assert_eq!(set.faces[16].family, "Caladea");
        assert!(set.faces[16].bold && set.faces[16].italic);
        assert_eq!(set.faces.last().unwrap().family, "MyHostFont");
        assert_eq!(set.faces.last().unwrap().source, FontSource::Host);
    }

    #[test]
    fn font_set_build_excludes_host_candidates_when_not_allowed() {
        let host = [fake_candidate("MyHostFont", FontSource::Host, None)];
        let set = FontSet::build(&[], false, &host);
        assert_eq!(set.faces.len(), 16, "host font must not appear at all");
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
        assert_eq!(set.faces.len(), 16, "restricted face excluded from faces");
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

    // -- FontSet::build: max_font_bytes ceiling (SPEC-14 r3) --

    #[test]
    fn font_set_build_rejects_a_candidate_whose_bytes_exceed_max_font_face_bytes() {
        let huge = fake_candidate_with_bytes(
            "HugeFace",
            FontSource::Embedded,
            None,
            vec![0u8; MAX_FONT_FACE_BYTES + 1],
        );
        let set = FontSet::build(&[huge], false, &[]);
        assert_eq!(set.faces.len(), 16, "oversized face excluded from faces");
        assert!(!set.faces.iter().any(|f| f.family == "HugeFace"));
        assert_eq!(set.diagnostics.len(), 1);
        assert_eq!(set.diagnostics[0].family, "HugeFace");
        assert_eq!(set.diagnostics[0].reason, FontRejectReason::FaceTooLarge);
    }

    #[test]
    fn font_set_build_accepts_a_candidate_at_exactly_the_max_font_face_bytes_boundary() {
        // Strictly-greater-than semantics: exactly at the ceiling must
        // still activate; only one byte over must not (the companion
        // "exceeds" test above proves the other half of this boundary,
        // guarding against an off-by-one in either direction).
        let at_boundary = fake_candidate_with_bytes(
            "AtBoundaryFace",
            FontSource::Embedded,
            None,
            vec![0u8; MAX_FONT_FACE_BYTES],
        );
        let set = FontSet::build(&[at_boundary], false, &[]);
        assert!(set.diagnostics.is_empty());
        assert!(set.faces.iter().any(|f| f.family == "AtBoundaryFace"));
        assert_eq!(set.faces.len(), 1 + 16);
    }

    #[test]
    fn font_set_build_diagnoses_every_oversized_candidate_not_just_the_first() {
        // Structural/order check: two independently-oversized candidates
        // from different families must each get their own diagnostic, in
        // input order -- proves the ceiling is a per-candidate skip, not
        // a whole-build abort, and not a single-diagnostic-then-silent-
        // drop-of-the-rest (the shapes-per-slide ceiling's own coarser
        // "one diagnostic total" behavior is a deliberate, different
        // design for a different, DoS-shaped risk; this ceiling's own
        // risk is a large allocation per candidate, so diagnosing each
        // one is both cheap and more informative).
        let first = fake_candidate_with_bytes(
            "FirstHuge",
            FontSource::Embedded,
            None,
            vec![0u8; MAX_FONT_FACE_BYTES + 1],
        );
        let second = fake_candidate_with_bytes(
            "SecondHuge",
            FontSource::Embedded,
            None,
            vec![0u8; MAX_FONT_FACE_BYTES + 100],
        );
        let set = FontSet::build(&[first, second], false, &[]);
        assert_eq!(set.faces.len(), 16);
        assert_eq!(set.diagnostics.len(), 2);
        assert_eq!(set.diagnostics[0].family, "FirstHuge");
        assert_eq!(set.diagnostics[0].reason, FontRejectReason::FaceTooLarge);
        assert_eq!(set.diagnostics[1].family, "SecondHuge");
        assert_eq!(set.diagnostics[1].reason, FontRejectReason::FaceTooLarge);
    }

    #[test]
    fn font_set_build_still_activates_other_candidates_after_skipping_an_oversized_one() {
        // The ceiling must not abort the whole build: a normal-size
        // candidate supplied alongside an oversized one must still
        // activate normally, in its own right precedence position.
        let huge = fake_candidate_with_bytes(
            "HugeFace",
            FontSource::Embedded,
            None,
            vec![0u8; MAX_FONT_FACE_BYTES + 1],
        );
        let normal = fake_candidate("NormalFace", FontSource::Embedded, None);
        let set = FontSet::build(&[huge, normal], false, &[]);
        assert!(set.faces.iter().any(|f| f.family == "NormalFace"));
        assert_eq!(set.faces.len(), 1 + 16, "only the huge one excluded");
        assert_eq!(set.diagnostics.len(), 1);
        assert_eq!(set.diagnostics[0].family, "HugeFace");
    }

    #[test]
    fn embedded_with_parsed_fs_type_end_to_end_rejects_a_genuinely_oversized_hostile_buffer() {
        // The real end-to-end path a future p:embeddedFont-ingestion
        // caller would use: adversarial bytes (not valid font data -- a
        // hostile author does not need to hand a well-formed face to
        // exhaust memory) flow through the exact same public constructor
        // and FontSet::build call a real caller would make.
        // read_fs_type_from_font_bytes is not tricked into doing real
        // parse work either: 0xAA-filled bytes carry no sfnt magic, so it
        // returns None fast, and the size ceiling rejects the candidate
        // regardless before that result is even used.
        let hostile_bytes = vec![0xAAu8; MAX_FONT_FACE_BYTES + 1];
        let candidate = FontCandidate::embedded_with_parsed_fs_type(
            "HostileHugeFace".to_string(),
            false,
            false,
            Cow::Owned(hostile_bytes),
        );
        let set = FontSet::build(&[candidate], false, &[]);
        assert!(!set.faces.iter().any(|f| f.family == "HostileHugeFace"));
        assert_eq!(set.diagnostics.len(), 1);
        assert_eq!(set.diagnostics[0].family, "HostileHugeFace");
        assert_eq!(set.diagnostics[0].reason, FontRejectReason::FaceTooLarge);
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
}
