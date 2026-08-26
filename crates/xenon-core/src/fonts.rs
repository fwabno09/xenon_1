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
//! caladea}-*` SHA-256 pins.
//!
//! **[`typeface_substitution`]/[`family_canonical_name`] (SPEC-06's
//! font-substitution diagnostic, `specs/spec06.tex:24`) — added.** Closes
//! a real, previously-stale gap: `xenon_core::verify`'s own
//! `UNIMPLEMENTED_CLASSES` doc comment claimed "no fontset-fingerprint/
//! substitution computation exists anywhere in this workspace" to justify
//! leaving `DiagnosticClass::FontSubstitution` permanently undetected —
//! true of the FONT-A1 *fingerprint* at the time (`DeterminismEnvelope::
//! fontset_fp` was hardcoded `"unset"`; now wired for real via
//! [`engine_only_fontset_fingerprint`], added in a later round -- see that
//! function's own doc comment) but not of *substitution*: this
//! very module's own [`family_for_typeface`] has been a real,
//! wired-into-rendering substitution computation since `font-intake-003`,
//! landed several rounds before that stale claim was last written.
//! [`typeface_substitution`] is the small, honest seam between the two —
//! it answers "did this run's own resolution differ from what was
//! requested" directly from [`family_for_typeface`]'s existing table,
//! with no new resolution logic and no dependency on the fingerprint,
//! cmap union index, or general font-byte parsing (the latter two remain
//! genuinely missing). See its
//! own doc comment for the exact scope (bundled-only; host fonts are a
//! disclosed narrowing) and `xenon_core::verify::detect_font_substitution`
//! for the wired detector.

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

/// The [`FontFamily`] this engine's own bundled Croscore weight files
/// present themselves as, canonically — the exact string a run resolving
/// to `family` renders in, and the wire `"used"` value SPEC-06's
/// font-substitution diagnostic detail dictionary names
/// (`appendix/appE.tex`'s own worked example: `"used":"Carlito"`). A
/// thin, total accessor rather than a second copy of [`resolve_face`]'s
/// own match arms — a new [`FontFamily`] variant fails to compile here
/// (no wildcard arm), the same total-function posture this workspace's
/// other per-variant accessors already take (e.g. `xenon_verify::
/// diagnostic::DiagnosticClass::as_str`).
#[must_use]
pub const fn family_canonical_name(family: FontFamily) -> &'static str {
    match family {
        FontFamily::Carlito => "Carlito",
        FontFamily::Tinos => "Tinos",
        FontFamily::Cousine => "Cousine",
        FontFamily::Caladea => "Caladea",
    }
}

/// One run's own font resolution outcome, when [`typeface_substitution`]
/// decides a genuine substitution occurred (SPEC-06's font-substitution
/// diagnostic, DX class registry row: "any LR-A4 outcome $\neq$ step-1/2
/// exact match", `specs/spec06.tex:24`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontSubstitution {
    /// The bundled family this run will actually render in.
    pub resolved_family: FontFamily,
    /// Whether the requested-to-resolved pairing is one of
    /// [`family_for_typeface`]'s four *designed* Croscore substitutions
    /// (`docs/decisions/font-intake-003-croscore-substitutes.md`'s own
    /// "Family → typeface-substitution mapping" table: Calibri→Carlito,
    /// Times New Roman/Times→Tinos, Courier New/Courier→Cousine,
    /// Cambria→Caladea — each a real, upstream-published
    /// metric-compatible pairing, not this engine's own unverified claim)
    /// as opposed to landing on [`FontFamily::Carlito`] through
    /// [`family_for_typeface`]'s catch-all fallback for an unrecognized
    /// name (that function's own doc comment: "a deliberate, named
    /// fallback, not a gap" — but also not a claim of metric fitness for
    /// whatever was actually requested, e.g. `"Arial"`).
    pub metric_compatible: bool,
}

/// Whether resolving `typeface` (a run's own requested `a:latin`/`a:ea`/
/// `a:cs` typeface name — [`crate::text::ResolvedRunStyle::typeface`],
/// preserved on that struct for exactly this comparison per its own doc
/// comment) through [`family_for_typeface`] is a genuine substitution, at
/// exactly the point that function already resolves a family name to the
/// bundled bytes SPEC-06's font-substitution class means by "LR-A4
/// outcome" (`specs/spec06.tex:24`). This engine implements three of
/// LR-REQ-28's six resolution steps in the *unused* `FontSet::resolve`
/// path (step 1 exact match, step 3 fontmap substitution, step 6 last
/// resort — see that function's own doc comment); the actual render call
/// sites (`crate::render::run_font_bytes`, `crate::text::
/// resolve_shape_run_styles`) never construct a `FontSet` at all and go
/// straight through [`family_for_typeface`]/[`resolve_face`] instead, so
/// this function reasons directly over that flat table rather than the
/// unused three-step machinery — step 2 (alias table) and steps 4/5
/// (theme font slot re-dereference, script-ranked fallback) are not
/// implemented anywhere in this workspace (`FontSet::resolve`'s own doc
/// comment), so "step-1/2 exact match" collapses to exactly one real
/// question this engine can ask: does `typeface` name the bundled family
/// [`family_for_typeface`] resolves it to, literally?
///
/// `None` when no substitution occurred: `typeface`, trimmed and
/// ASCII-case-folded, already names one of the four bundled families'
/// own canonical names directly ([`family_canonical_name`]'s own four
/// values) — a deck that authors `a:latin typeface="Carlito"` (or
/// `"Tinos"`/`"Cousine"`/`"Caladea"`) literally renders in exactly the
/// face it named, with nothing substituted. **Checked directly against
/// all four names, not via `family_canonical_name(family_for_typeface(
/// trimmed))`** — those are two different questions: none of `Tinos`/
/// `Cousine`/`Caladea` is one of [`family_for_typeface`]'s own six
/// recognized alias strings, so all three fall through its catch-all arm
/// to [`FontFamily::Carlito`] (it has no dedicated "name your own bundled
/// family" case — see that function's own doc comment), which would
/// make the resolved-family route wrongly treat a deck naming `"Tinos"`
/// verbatim as a substitution *to* Carlito. Skipping this check entirely
/// would misreport a substitution that never happened for every such
/// deck; getting the check's *shape* wrong (comparing against the
/// resolved family instead of the fixed four-name set) would misreport
/// it for three of the four.
///
/// `Some(FontSubstitution)` otherwise. **Host fonts are a disclosed
/// narrowing, not silently ignored**: this function reasons only about
/// the bundled-only path every render takes by default
/// ([`host_fonts_enabled`] is `false` unless `XENON_HOST_FONTS` is set,
/// and LR-REQ-24 excludes the host tier from conformance runs entirely);
/// under `XENON_HOST_FONTS=1`, a real render tries [`host_face`] first
/// and may resolve `typeface` to a real installed face this function
/// cannot see, in which case a font-substitution diagnostic built from
/// this function's `Some` result would be a false positive for that one
/// run. Not folded in here because [`host_face`]'s own per-process
/// `OnceLock` cache (its own doc comment: "a mid-run environment change
/// can never make one slide ... resolve differently") makes the
/// host-enabled branch unsafe to flip inside the same test binary this
/// module's own test suite already shares with every other `fonts.rs`
/// test — a real, named gap, not an oversight, matching this module's
/// own existing disclosure style for `resolve_font_bytes_stub` and the
/// missing cmap union index named above.
#[must_use]
pub fn typeface_substitution(typeface: &str) -> Option<FontSubstitution> {
    let trimmed = typeface.trim_ascii();
    // Exact match against *any* of the four bundled families' own
    // canonical names -- not merely against `family_for_typeface(trimmed)`
    // resolved family. Those are two different questions: `Carlito`,
    // `Tinos`, `Cousine`, and `Caladea` are none of them one of
    // `family_for_typeface`'s own six recognized alias strings, so all
    // four fall through its catch-all arm to `FontFamily::Carlito` --
    // which only accidentally matches when the *input itself* is
    // `"Carlito"`. Comparing against `family_canonical_name(family_for_
    // typeface(trimmed))` instead of this direct four-way check would
    // therefore wrongly report a request for `"Tinos"`/`"Cousine"`/
    // `"Caladea"` (verbatim, exactly as bundled) as a substitution *to*
    // Carlito -- caught by this module's own
    // `typeface_substitution_is_none_when_the_deck_names_the_bundled_
    // family_itself` test during development (a real bug, not a
    // hypothetical one) and fixed here before it ever escaped this file.
    if trimmed.eq_ignore_ascii_case("Carlito")
        || trimmed.eq_ignore_ascii_case("Tinos")
        || trimmed.eq_ignore_ascii_case("Cousine")
        || trimmed.eq_ignore_ascii_case("Caladea")
    {
        return None;
    }
    let resolved_family = family_for_typeface(trimmed);
    let metric_compatible = trimmed.eq_ignore_ascii_case("Calibri")
        || trimmed.eq_ignore_ascii_case("Times New Roman")
        || trimmed.eq_ignore_ascii_case("Times")
        || trimmed.eq_ignore_ascii_case("Courier New")
        || trimmed.eq_ignore_ascii_case("Courier")
        || trimmed.eq_ignore_ascii_case("Cambria");
    Some(FontSubstitution {
        resolved_family,
        metric_compatible,
    })
}

/// One confirmed, root-caused, **deliberately single-entry** substitution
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
    if typeface.trim_ascii().eq_ignore_ascii_case("Wingdings") && ch == '\u{00A7}' {
        Some('\u{25AA}') // BLACK SMALL SQUARE
    } else {
        None
    }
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

/// A [`FontSet`] with zero activated faces — Appendix D's own `E_FONT`
/// trigger (`appendix/appD.tex` catalog row 10: "FontSet unusable (no
/// fallback face loadable)"), and precisely the condition
/// [`FontSet::resolve`]'s own doc comment already names as its only
/// `None`-producing case ("Returns `None` only when the FontSet has no
/// activated faces at all"). [`FontSet::unusable`] detects it directly;
/// `crate::error::map_font_set_unusable` converts one of these into the
/// catalog's real `E_FONT` `XnError` record, matching Appendix D's own
/// "Per-code error-record examples (v1.9)" worked example
/// (`appendix/appD.tex:72-75`) field for field. Before this pair of
/// additions, `XnCode::Font` was constructed nowhere in this workspace
/// outside this module's own catalog table and tests — confirmed by a
/// workspace-wide grep for `XnCode::Font` — despite the trigger
/// condition already being named, on the record, in this exact doc
/// comment's neighbor.
#[derive(Debug, Clone)]
pub struct FontSetUnusable {
    /// How many font candidates were offered ([`FontSet::build`]'s own
    /// `embedded`/bundled/`host` inputs combined, before gating) —
    /// Appendix D's `attempted` details key (`appendix/appD.tex`'s
    /// "Details-object key reference" table). Caller-supplied rather
    /// than stored on [`FontSet`] itself, so [`FontSet::unusable`] stays
    /// truthful for a hand-built `FontSet` in a test that never went
    /// through [`FontSet::build`] at all.
    pub attempted: usize,
    /// A human-readable description of the most recent rejection this
    /// `FontSet` recorded ([`FontSet::diagnostics`]'s last entry), or
    /// the fixed string `"no font candidates offered"` when even
    /// `diagnostics` is empty — Appendix D's `last_error` details key.
    /// **Honesty note, matching this module's own doc comment's
    /// existing disclosures**: [`FontSet::build`] does not yet parse
    /// general candidate bytes to detect a genuine font-parse failure
    /// (the module doc comment's own "Still open" list already names
    /// that gap as a separate, larger slice) — today the only rejection
    /// reason this can ever describe is
    /// [`FontRejectReason::EmbeddingRestricted`], a real but narrower
    /// slice of what Appendix D's own worked example (`"truncated head
    /// table"`) envisions a fuller implementation reporting one day.
    pub last_error: String,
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

    /// Appendix D's `E_FONT` trigger, checked directly against this
    /// `FontSet`'s own activated faces: `Some` iff `self.faces` is
    /// empty — exactly the condition [`FontSet::resolve`]'s own doc
    /// comment names as its only `None` case, so a caller that gets
    /// `None` back from the first `resolve()` call after building a
    /// `FontSet` can always explain *why* by calling this instead of
    /// re-deriving the same emptiness check a second time.
    #[must_use]
    pub fn unusable(&self, attempted: usize) -> Option<FontSetUnusable> {
        if !self.faces.is_empty() {
            return None;
        }
        let last_error = self.diagnostics.last().map_or_else(
            || "no font candidates offered".to_string(),
            |d| {
                let reason = match d.reason {
                    FontRejectReason::EmbeddingRestricted => "embedding restricted (fsType)",
                };
                format!(
                    "{} (bold={}, italic={}) rejected: {reason}",
                    d.family, d.bold, d.italic
                )
            },
        );
        Some(FontSetUnusable {
            attempted,
            last_error,
        })
    }
}

/// SPEC-16 FONT-REQ-1's own requirement, verbatim: "Every conformance
/// result records the FontSet fingerprint (LR-REQ-26)." Computed for real
/// against this engine's own canonical `engine-only` FontSet
/// ([`FontSet::default_engine_only`]) and cached for the life of the
/// process (`OnceLock`, the same posture [`host_fonts_enabled`] and
/// [`host_font_index`] already use for process-scoped, environment-
/// independent state): the answer depends on nothing but this build's own
/// sixteen compiled-in bundled Croscore font files
/// ([`engine_bundled_candidates`]), which can never change mid-process, so
/// recomputing a fresh SHA-256 over several megabytes of embedded font
/// bytes on every call to this function's one real caller
/// (`xenon_core::verify::verify_package_cancellable`, once per `verify()`)
/// would be pure waste for an answer that is always identical.
///
/// **Closes a real, previously-stale documentation gap, not a new design
/// decision.** [`FontSet::fingerprint`]/`compute_fingerprint` have computed
/// a real, independently-tested LR-REQ-26 fingerprint since the
/// [`FontSet`] type itself landed (see
/// `fingerprint_is_deterministic_for_the_same_engine_only_set` and its
/// neighboring tests below, all pre-existing). Despite that, this module's
/// own doc comment and three separate doc comments in
/// `xenon_core::verify` kept claiming `DeterminismEnvelope::fontset_fp`
/// "stays" hardcoded `"unset"` because "no fontset-fingerprint ...
/// computation exists anywhere in this workspace" — true the day that
/// sentence was first written, false from the moment `FontSet::fingerprint`
/// landed a few rounds later, and never corrected since (the exact same
/// "conflated, stale claim" bug class `detect_font_substitution`'s own doc
/// comment already found and fixed once for the *substitution* half of
/// that identical sentence). This function, and its call site in
/// `xenon_core::verify::verify_package_cancellable`, is the actual wiring
/// those comments described as permanently missing.
#[must_use]
pub fn engine_only_fontset_fingerprint() -> &'static str {
    static FP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    FP.get_or_init(|| FontSet::default_engine_only().fingerprint)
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

    // -- family_canonical_name --

    #[test]
    fn family_canonical_name_matches_each_bundled_family_own_name() {
        assert_eq!(family_canonical_name(FontFamily::Carlito), "Carlito");
        assert_eq!(family_canonical_name(FontFamily::Tinos), "Tinos");
        assert_eq!(family_canonical_name(FontFamily::Cousine), "Cousine");
        assert_eq!(family_canonical_name(FontFamily::Caladea), "Caladea");
    }

    // -- typeface_substitution (SPEC-06 font-substitution, spec06.tex:24) --

    #[test]
    fn typeface_substitution_flags_a_designed_croscore_pairing_as_metric_compatible() {
        // Appendix E's own worked example (`appendix/appE.tex:253-255`):
        // requested Calibri, used Carlito, metric_compatible:true.
        let sub = typeface_substitution("Calibri").expect("Calibri is not its own bundled name");
        assert_eq!(sub.resolved_family, FontFamily::Carlito);
        assert!(sub.metric_compatible);
    }

    #[test]
    fn typeface_substitution_flags_every_documented_croscore_alias_as_metric_compatible() {
        for (requested, family) in [
            ("Calibri", FontFamily::Carlito),
            ("Times New Roman", FontFamily::Tinos),
            ("Times", FontFamily::Tinos),
            ("Courier New", FontFamily::Cousine),
            ("Courier", FontFamily::Cousine),
            ("Cambria", FontFamily::Caladea),
        ] {
            let sub = typeface_substitution(requested)
                .unwrap_or_else(|| panic!("{requested} must report a substitution"));
            assert_eq!(sub.resolved_family, family, "requested {requested}");
            assert!(sub.metric_compatible, "requested {requested}");
        }
    }

    #[test]
    fn typeface_substitution_flags_an_unrecognized_name_as_not_metric_compatible() {
        // "Arial" has no dedicated Croscore pairing bundled
        // (`family_for_typeface`'s own doc comment: Arimo is not
        // vendored) -- it still lands on Carlito, but only via the
        // catch-all fallback, so it must not claim metric compatibility.
        let sub = typeface_substitution("Arial").expect("Arial is not its own bundled name");
        assert_eq!(sub.resolved_family, FontFamily::Carlito);
        assert!(!sub.metric_compatible);
    }

    #[test]
    fn typeface_substitution_is_none_when_the_deck_names_the_bundled_family_itself() {
        // A deck authoring `a:latin typeface="Carlito"` literally is not
        // a substitution: the requested name already is the resolved
        // family's own canonical name, even though `family_for_typeface`
        // reaches it via its catch-all arm internally.
        assert_eq!(typeface_substitution("Carlito"), None);
        assert_eq!(typeface_substitution("Tinos"), None);
        assert_eq!(typeface_substitution("Cousine"), None);
        assert_eq!(typeface_substitution("Caladea"), None);
    }

    #[test]
    fn typeface_substitution_is_none_case_insensitively_and_after_trimming() {
        assert_eq!(typeface_substitution("  carlito  "), None);
        assert_eq!(typeface_substitution("CARLITO"), None);
    }

    #[test]
    fn typeface_substitution_is_case_insensitive_and_trims_for_the_alias_table_too() {
        let sub = typeface_substitution("  CALIBRI  ").expect("case/whitespace must not matter");
        assert_eq!(sub.resolved_family, FontFamily::Carlito);
        assert!(sub.metric_compatible);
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

    // -- engine_only_fontset_fingerprint (FONT-REQ-1/LR-REQ-26) --

    /// FONT-REQ-1/LR-REQ-26: the cached accessor must equal a fully
    /// independent, uncached `FontSet::default_engine_only()` computation
    /// -- proving the cache wrapper does not silently drift from (or
    /// freeze a stale copy of) what a fresh build actually computes.
    #[test]
    fn engine_only_fontset_fingerprint_matches_a_fresh_uncached_build() {
        let fresh = FontSet::default_engine_only().fingerprint;
        assert_eq!(engine_only_fontset_fingerprint(), fresh.as_str());
    }

    /// FONT-REQ-1/LR-REQ-26: a real SHA-256 hex fingerprint, not the
    /// long-hardcoded `"unset"` placeholder this function replaces at its
    /// one real call site (`xenon_core::verify::verify_package_cancellable`):
    /// exactly 64 lowercase hex characters.
    #[test]
    fn engine_only_fontset_fingerprint_is_a_real_lowercase_sha256_hex_string() {
        let fp = engine_only_fontset_fingerprint();
        assert_ne!(fp, "unset");
        assert_eq!(fp.len(), 64, "fingerprint: {fp:?}");
        assert!(
            fp.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "fingerprint must be lowercase hex only: {fp:?}"
        );
    }

    /// FONT-REQ-1/LR-REQ-26: the `OnceLock` cache must hand back the
    /// *same* string on every call within one process -- not merely an
    /// equal-by-value one (`&'static str` from the same backing
    /// allocation each time).
    #[test]
    fn engine_only_fontset_fingerprint_is_stable_across_repeated_calls() {
        let a = engine_only_fontset_fingerprint();
        let b = engine_only_fontset_fingerprint();
        assert_eq!(a, b);
        assert!(std::ptr::eq(a, b), "OnceLock must cache, not recompute");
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

    #[test]
    fn unusable_returns_none_when_the_font_set_has_activated_faces() {
        // `default_engine_only` always includes the four bundled Croscore
        // families (`engine_bundled_candidates`), so this is never the
        // Appendix-D `E_FONT` condition.
        let set = FontSet::default_engine_only();
        assert!(set.unusable(1).is_none());
    }

    #[test]
    fn unusable_reports_the_most_recent_rejection_and_the_attempted_count() {
        // Hand-built FontSet (bypassing `build`), same pattern as
        // `resolve_returns_none_for_a_font_set_with_no_activated_faces_at_all`
        // immediately above: zero activated faces, one recorded rejection.
        let empty = FontSet {
            faces: vec![],
            diagnostics: vec![FontSetDiagnostic {
                family: "SomeRestrictedFace".to_string(),
                bold: false,
                italic: true,
                reason: FontRejectReason::EmbeddingRestricted,
            }],
            fingerprint: String::new(),
        };
        let unusable = empty
            .unusable(4)
            .expect("a FontSet with no activated faces must report unusable");
        assert_eq!(unusable.attempted, 4);
        assert_eq!(
            unusable.last_error,
            "SomeRestrictedFace (bold=false, italic=true) rejected: embedding restricted (fsType)"
        );
    }

    #[test]
    fn unusable_reports_a_fixed_message_when_no_candidates_were_ever_offered() {
        let empty = FontSet {
            faces: vec![],
            diagnostics: vec![],
            fingerprint: String::new(),
        };
        let unusable = empty
            .unusable(0)
            .expect("a FontSet with no activated faces must report unusable");
        assert_eq!(unusable.last_error, "no font candidates offered");
    }
}
