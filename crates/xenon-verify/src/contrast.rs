//! DX-A3's detector: **contrast/min-size** (spec06.tex class registry
//! table row, quoted verbatim: "resolved text color vs effective
//! background ratio < DX-REQ-9 constants; or resolved size < floor" ->
//! **warning**, hints `adjust_color`/`adjust_font_size`; DX-REQ-9:
//! "thresholds as versioned constants: WCAG 4.5:1 / 3:1 large; min
//! legible 9pt @ 96 DPI"; DX-REQ-15: the effective-background walk).
//!
//! **Real input, no invented plumbing, same posture as every other
//! detector in this crate**: `xenon-verify` has no `xenon-model` edge
//! (ARCH-REQ-1), and `xenon-layout`'s own `resolve_scene`/
//! `resolve_scene_with_chain` doc comments state plainly that "color,
//! font, and style inheritance ... are unimplemented" at that layer. So,
//! exactly like [`crate::collision`]'s `CollisionShape` carries
//! caller-classified opacity through because this crate cannot derive it
//! itself, [`ContrastRun`] carries an already-resolved run color/size and
//! an already-ordered background-fill stack as caller-supplied facts. The
//! future caller (`xenon-core`, which already holds the lifted `p:rPr`
//! run properties, the theme, and the fill chain) is expected to pass
//! those facts through, not this crate to fabricate or re-derive them --
//! the same division of labor [`crate::off_slide`]'s own doc comment
//! states for slide dimensions and [`crate::collision`]'s for opacity.
//!
//! **What this module newly contributes** (the two pieces that did not
//! already exist anywhere in this workspace, per the task's own scoping):
//! a fixed-point WCAG 2.1 relative-luminance/contrast-ratio
//! implementation ([`wcag_ratio_x100`]), and [`effective_background`]:
//! DX-REQ-15's normative walk (shape fill -> group fill(s) -> slide
//! background, topmost first) including gradient-fill reduction via "the
//! mean of the two nearest stops" ([`gradient_mean_color`]).
//!
//! # Three spec self-contradictions this module had to pick a reading
//! for (recorded here, the same discipline [`crate::diagnostic`]'s and
//! [`crate::collision`]'s own module doc comments already establish for
//! this spec family)
//!
//! **1. Does a gradient background abstain, or get reduced to a color?**
//! DX-A3's own reference pseudocode (spec06.tex "Detector pseudocode
//! (reference)") tests `if bg is Gradient|Image|Pattern|Unknown: emit(...
//! abstained ...); continue` -- gradient is grouped with the always-abstain
//! cases. But DX-REQ-15, three sections earlier and explicitly normative
//! ("Effective-background computation for contrast (normative)"), says the
//! opposite in its own sentence: "gradients sample the mean of the two
//! nearest stops over the covered span" -- a reduction rule, not an
//! abstention rule. This module follows **DX-REQ-15** for the ordinary
//! case (2+ stops resolve to a mean color, which is then scored like any
//! other resolved background) and reserves the pseudocode's
//! `Gradient -> abstain` branch for the one case DX-REQ-15's own rule
//! cannot mechanically complete: fewer than two stops (a caller-supplied
//! gradient authored fewer than two `a:gs` stops, or the mean stops turn
//! out not fully opaque themselves, so no single trustworthy color can be
//! asserted). Reasons this reading over the reverse: DX-REQ-15 is the
//! section explicitly labelled normative for exactly this computation,
//! while the pseudocode section is headed "(reference)"; and the task
//! brief scoping this very module explicitly names "gradient
//! mean-of-two-nearest-stops sampling for gradient fills" as required new
//! work -- work that a literal "Gradient always abstains" reading would
//! make unreachable dead code. Pinned by
//! [`tests::gradient_background_with_two_opaque_stops_is_resolved_and_scored_not_abstained`]
//! below.
//!
//! **2. Abstention detail vocabulary: the edge-case table vs Appendix E's
//! own dictionary.** spec06.tex's "Edge cases (normative outcomes)" table
//! names the image-over-text abstention's detail value
//! `background-indeterminate`; Appendix E's own normative
//! "Detail-field dictionaries (per class)" section types the *same*
//! field as a closed enum with no such member at all --
//! `"gradient_background"|"image_background"|"pattern_background"|"transparent_stack"`.
//! This module follows Appendix E's closed enum (`image_background`) --
//! the same "the normative field-type declaration outranks a prose aside
//! in an unrelated table" precedent [`crate::diagnostic`]'s own doc
//! comment already applies to this spec family, here pointing the
//! opposite direction (appendix over table) because this time it is the
//! appendix that carries the actual schema declaration.
//!
//! **3. The worked-example contrast ratio does not reproduce.** Appendix
//! E's own scored-contrast worked example (`appendix/appE.tex` "Complete
//! per-class diagnostic examples (v1.9)") states `fg:"#B9B9B9"`,
//! `bg:"#FFFFFF"`, `ratio_x100:181`. An independent double-precision
//! recomputation of the literal, standard WCAG 2.1 relative-luminance
//! formula (the same one DX-REQ-9 cites by name, cross-checked against a
//! from-scratch Python re-implementation before this module's own
//! `wcag_ratio_x100` was written) gives **196**, not 181, for that exact
//! color pair -- and this module's own fixed-point implementation agrees
//! with the double-precision recomputation, not the spec's stated number.
//! This is the same class of divergence `xenon_layout::color`'s own
//! module doc comment already documents and resolves three times over for
//! this project's color pipeline (flag (j): "a spec-stated ... result
//! that is actually reproducible by a naive ... blend instead" / simple
//! transcription slips, not a formula disagreement) -- per that same
//! established precedent ("follow the verified math over an unreconciled
//! spec illustration"), this module pins the independently-verified 196,
//! not 181, in
//! [`tests::wcag_ratio_matches_an_independently_recomputed_reference_value`]
//! below, and does not silently "fix" the math to hit a number this
//! module cannot itself independently derive.
//!
//! # Deliberately out of scope this slice (named, not silently skipped)
//!
//! - **Hints.** The registry table names `adjust_color`/`adjust_font_size`
//!   as this class's hints, but spec06.tex's own normative "Hint parameter
//!   dictionaries" section -- which *does* define params for
//!   `resize_shape`/`move_shape`/`reduce_text`/`reorder_z`/
//!   `substitute_font` -- defines **no** param shape for either
//!   `adjust_color` or `adjust_font_size` (the only two of DX-REQ-12's
//!   nine actions missing from that dictionary). Appendix E's older,
//!   condensed worked example fills in an ad hoc
//!   `{"target":"text","suggest_srgb":"#5F6368"}` shape, but nothing
//!   computes a "suggested" replacement color anywhere in this codebase,
//!   and inventing one here would be exactly the "guessing" DX-REQ-15's
//!   own abstention rule exists to forbid one section over. This module
//!   emits contrast/min-size diagnostics with no `hint` (matching this
//!   crate's own top-level doc comment, which already names "hint
//!   computation beyond `move_shape`/`reorder_z`" as open) rather than
//!   fabricate a params shape the spec never actually defined.
//! - **Gradient axis geometry.** Real per-pixel gradient sampling needs
//!   the fill's own angle/path geometry projected against the run's
//!   line-box rect -- geometry this crate has no way to derive (no
//!   `xenon-model` edge) and DX-REQ-15's "over the covered span" wording
//!   does not itself define precisely. [`ContrastRun::gradient_span`] is
//!   instead a caller-supplied `ST_Percentage` interval (the same "plain
//!   parameter, not fabricated" posture [`crate::off_slide`]'s own slide
//!   dimensions already establish) representing whatever portion of the
//!   gradient's `[0, 100000]` stop range the caller believes the run
//!   covers; a caller with no finer information can safely pass
//!   `(0, 100_000)` (the whole gradient), which is exactly what every test
//!   below does.
//! - **The tolerance registry.** spec06.tex's own "Tolerance registry
//!   mechanics" section describes thresholds eventually living in a
//!   versioned `tolerances-v1.json` repo file rather than as literal
//!   compiled constants. That registry is listed among this crate's own
//!   top-level "still honestly unimplemented" items; this module follows
//!   [`crate::collision`]'s and [`crate::off_slide`]'s own established
//!   precedent instead (`MIN_OVERLAP_EMU2`, `MOVE_SHAPE_MARGIN_EMU`) --
//!   versioned, documented `pub const`s in the detector module itself,
//!   with the version string ([`THRESHOLDS_VERSION`]) carried on every
//!   scored record so a future migration to a real registry file is a
//!   visible, mechanical edit rather than a silent one.

use xenon_layout::color::{ResolvedColor, ResolvedGradientStop};
use xenon_layout::geometry::ResolvedRect;
use xenon_layout::math::round_emu;

use crate::diagnostic::{Diagnostic, DiagnosticClass, GeometryEmu, Severity};
use crate::json::JsonValue;

// ------------------------------------------------------------- thresholds

/// DX-REQ-9's own literal constants: "WCAG 4.5:1 / 3:1 large".
pub const AA_NORMAL_THRESHOLD_X100: i64 = 450;
/// See [`AA_NORMAL_THRESHOLD_X100`].
pub const AA_LARGE_THRESHOLD_X100: i64 = 300;

/// WCAG Success Criterion 1.4.3's own numeric definition of "large text":
/// at least 18pt regular weight. DX-REQ-9 names the *ratio* pair ("4.5:1 /
/// 3:1 large") but does not itself restate the point-size boundary that
/// decides which one applies to a given run -- this module borrows WCAG's
/// own published boundary (the ratio pair's own source standard) rather
/// than inventing a different one spec06 never proposed.
pub const LARGE_TEXT_REGULAR_MIN_CENTIPT: i64 = 1800;
/// See [`LARGE_TEXT_REGULAR_MIN_CENTIPT`]: WCAG 1.4.3's bold-text large-text
/// boundary, at least 14pt bold.
pub const LARGE_TEXT_BOLD_MIN_CENTIPT: i64 = 1400;

/// DX-REQ-9's third constant: "min legible 9pt @ 96 DPI" -- an absolute
/// floor independent of contrast (the registry row's own "... or resolved
/// size < floor" clause). In centipoints (hundredths of a point), the same
/// unit convention this workspace's hint dictionary already uses
/// (`adjust_font_size{to_centipoints}`).
pub const MIN_LEGIBLE_SIZE_CENTIPT: i64 = 900;

/// Appendix E's own worked-example literal
/// (`appendix/appE.tex`: `"thresholds_version":"wcag-2.1-aa-1"`) --
/// pinned verbatim so a future threshold change is a visible version bump.
pub const THRESHOLDS_VERSION: &str = "wcag-2.1-aa-1";

/// `true` iff `size_centipt`/`bold` meets WCAG 1.4.3's "large text"
/// definition (see [`LARGE_TEXT_REGULAR_MIN_CENTIPT`]/
/// [`LARGE_TEXT_BOLD_MIN_CENTIPT`]), which selects the 3:1 threshold
/// instead of 4.5:1.
#[must_use]
pub fn is_large_text(size_centipt: i64, bold: bool) -> bool {
    size_centipt >= LARGE_TEXT_REGULAR_MIN_CENTIPT
        || (bold && size_centipt >= LARGE_TEXT_BOLD_MIN_CENTIPT)
}

/// DX-A3's `threshold(run.size, run.bold)`: the "AA table, versioned" the
/// pseudocode names, resolved to one of DX-REQ-9's two ratio constants.
#[must_use]
pub fn contrast_threshold_x100(size_centipt: i64, bold: bool) -> i64 {
    if is_large_text(size_centipt, bold) {
        AA_LARGE_THRESHOLD_X100
    } else {
        AA_NORMAL_THRESHOLD_X100
    }
}

// --------------------------------------------------- WCAG contrast ratio

/// gamma8 (0..=255) -> exact linear-light Q16.16 fraction, per the sRGB
/// EOTF WCAG 2.1's own relative-luminance formula cites. **Identical
/// values to `xenon_layout::color`'s own private `LINEARIZE_LUT`**
/// (same formula, same generation method) -- duplicated rather than
/// reused because that table is a module-private implementation detail of
/// a different crate's color-transform pipeline, not a public item this
/// crate (`xenon-verify -> xenon-layout` only, no visibility into
/// `xenon-layout`'s private items) can import. Unlike that module's own
/// use (which linearizes arbitrary intermediate Q16.16 values produced
/// mid-transform-chain and therefore needs interpolation between grid
/// points), every color this module ever linearizes is an already-final
/// 8-bit channel value ([`ResolvedColor`]'s own fields), so a direct
/// index is exact -- no interpolation required here.
#[rustfmt::skip]
const LINEARIZE_LUT: [i64; 256] = [
    0, 20, 40, 60, 80, 99, 119, 139, 159, 179, 199, 219, 241, 264, 288, 313,
    340, 367, 396, 427, 458, 491, 526, 562, 599, 637, 677, 718, 761, 805, 851, 898,
    947, 997, 1048, 1101, 1156, 1212, 1270, 1330, 1391, 1453, 1517, 1583, 1651, 1720, 1791, 1863,
    1937, 2013, 2090, 2170, 2250, 2333, 2418, 2504, 2592, 2681, 2773, 2866, 2961, 3058, 3157, 3258,
    3360, 3464, 3570, 3678, 3788, 3900, 4014, 4129, 4247, 4366, 4488, 4611, 4736, 4864, 4993, 5124,
    5257, 5392, 5530, 5669, 5810, 5953, 6099, 6246, 6395, 6547, 6701, 6856, 7014, 7174, 7336, 7500,
    7666, 7834, 8004, 8177, 8352, 8529, 8708, 8889, 9072, 9258, 9446, 9636, 9828, 10022, 10219, 10418,
    10619, 10822, 11028, 11236, 11446, 11658, 11873, 12090, 12309, 12531, 12754, 12981, 13209, 13440, 13673, 13909,
    14147, 14387, 14629, 14874, 15122, 15372, 15624, 15878, 16135, 16394, 16656, 16920, 17187, 17456, 17727, 18001,
    18278, 18556, 18838, 19121, 19408, 19696, 19988, 20281, 20578, 20876, 21178, 21481, 21788, 22096, 22408, 22722,
    23038, 23357, 23679, 24003, 24329, 24659, 24991, 25325, 25662, 26002, 26344, 26689, 27036, 27387, 27739, 28095,
    28453, 28813, 29177, 29543, 29911, 30283, 30657, 31033, 31413, 31795, 32180, 32567, 32957, 33350, 33746, 34144,
    34545, 34949, 35355, 35765, 36177, 36591, 37009, 37429, 37852, 38278, 38707, 39138, 39572, 40009, 40449, 40892,
    41337, 41786, 42237, 42691, 43147, 43607, 44069, 44534, 45003, 45474, 45947, 46424, 46904, 47386, 47871, 48360,
    48851, 49345, 49842, 50342, 50844, 51350, 51859, 52370, 52884, 53402, 53922, 54445, 54972, 55501, 56033, 56568,
    57106, 57647, 58191, 58738, 59288, 59841, 60397, 60956, 61518, 62083, 62651, 63222, 63796, 64373, 64953, 65536,
];

/// WCAG 2.1's relative luminance, `0.2126*R + 0.7152*G + 0.0722*B` over
/// linearized channels, returned as an exact integer numerator over the
/// fixed denominator `10_000 * 65_536` (so no rounding happens here --
/// rounding happens exactly once, at [`wcag_ratio_x100`]'s own final
/// division, App K B.2/B.46 single-rounding-site discipline).
fn relative_luminance_num(c: ResolvedColor) -> i128 {
    let r = i128::from(LINEARIZE_LUT[usize::from(c.r)]);
    let g = i128::from(LINEARIZE_LUT[usize::from(c.g)]);
    let b = i128::from(LINEARIZE_LUT[usize::from(c.b)]);
    2126 * r + 7152 * g + 722 * b
}

/// Denominator [`relative_luminance_num`]'s return value is implicitly
/// over: `65_536` (Q16.16) times `10_000` (the luminance weights'
/// per-mille... actually per-ten-thousand -- 0.2126 == 2126/10000).
const LUM_DEN: i128 = 65_536 * 10_000;
/// `0.05 * LUM_DEN`, exact (`LUM_DEN` is divisible by 20): the WCAG ratio
/// formula's own additive constant, `(L1 + 0.05) / (L2 + 0.05)`.
const LUM_OFFSET_005: i128 = LUM_DEN / 20;

/// DX-A3's `wcag_ratio_x100(run.color, bg.color)`: the WCAG 2.1 contrast
/// ratio between two colors, `x100` (so `450` means `4.50:1`), integer
/// fixed-point throughout (ARCH-REQ-18: no floats on this path). Alpha is
/// ignored -- both colors arriving here are the already-resolved,
/// effectively-opaque colors the caller/[`effective_background`] decided
/// to score (a translucent color is never handed to this function; see
/// [`effective_background`]'s own walk, which only ever returns a fully
/// opaque [`ResolvedColor`] or an abstention).
#[must_use]
pub fn wcag_ratio_x100(a: ResolvedColor, b: ResolvedColor) -> i64 {
    let la = relative_luminance_num(a) + LUM_OFFSET_005;
    let lb = relative_luminance_num(b) + LUM_OFFSET_005;
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    round_emu(hi * 100, lo)
}

// ---------------------------------------------- DX-REQ-15 background walk

/// One layer of DX-REQ-15's own walk order ("shape fill -> group -> slide
/// background"): a caller-classified fill, in the same "the caller already
/// holds this, this crate cannot derive it" posture
/// [`crate::collision::Opacity`] already establishes for the identical
/// underlying fact (this crate has no `xenon-model` edge to read `a:spPr`
/// fill XML itself).
#[derive(Debug, Clone, PartialEq)]
pub enum BackgroundFill {
    /// `a:solidFill`. Not necessarily opaque -- `color.a < 255` (an
    /// `a:alpha`/`a:alphaMod`/`a:alphaOff` transform already applied by
    /// the caller, same as [`xenon_layout::color::apply_color_transforms`]'s
    /// own output) means the walk continues to the next lower layer,
    /// exactly like [`BackgroundFill::None`].
    Solid(ResolvedColor),
    /// `a:gradFill`'s authored stops, already resolved to concrete colors
    /// (theme/`clrMap` lookup already done by the caller -- this module
    /// only reduces already-resolved stops, per [`gradient_mean_color`]).
    Gradient(Vec<ResolvedGradientStop>),
    /// `a:blipFill` (a raster image fill / picture). Exact pixel color is
    /// unknowable without media decoding, which v0.1 forbids (the same
    /// posture DX-A2's own opacity tri-state already takes for pictures) --
    /// always abstains (edge-case table: "Text over image poster ->
    /// contrast detector abstains").
    Image,
    /// `a:pattFill` -- two alternating colors, not reducible to one;
    /// always abstains.
    Pattern,
    /// `a:noFill`, or a solid fill whose transform chain reduced its
    /// coverage to fully transparent -- the walk continues to the next
    /// lower layer.
    None,
}

/// The wire `reason` string for an abstained finding -- Appendix E's own
/// closed enum (`"Detail-field dictionaries (per class)"`, `contrast`
/// subsection): `"gradient_background"|"image_background"|
/// "pattern_background"|"transparent_stack"`. See this module's own
/// top-of-file doc comment (contradiction 2) for why this enum, not the
/// edge-case table's differently-spelled `background-indeterminate`, is
/// what this module emits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbstainReason {
    GradientBackground,
    ImageBackground,
    PatternBackground,
    TransparentStack,
}

impl AbstainReason {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            AbstainReason::GradientBackground => "gradient_background",
            AbstainReason::ImageBackground => "image_background",
            AbstainReason::PatternBackground => "pattern_background",
            AbstainReason::TransparentStack => "transparent_stack",
        }
    }
}

/// [`effective_background`]'s own result: either a single resolved,
/// fully-opaque color to score against, or an abstention with its reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectiveBackground {
    Resolved(ResolvedColor),
    Abstain(AbstainReason),
}

/// DX-REQ-15's own two-nearest-stops mean: given a gradient's already
/// pos-sorted-or-not stop list (this function does not require the caller
/// to have sorted it -- it scans for nearest by distance directly) and the
/// `ST_Percentage` position the run is considered to occupy (the midpoint
/// of [`ContrastRun::gradient_span`] -- see this module's own top-of-file
/// doc comment for why a single representative point, not real per-pixel
/// axis geometry, is what this crate can offer), returns the **unweighted
/// arithmetic mean** of the two nearest stops' colors (channel-wise,
/// rounded half-up) -- deliberately a plain mean, not
/// [`xenon_layout::color::lerp_srgb8_linear_light`]'s weighted
/// position-aware interpolation, because DX-REQ-15's own words are "the
/// mean of the two nearest stops", not "the position-weighted blend of
/// the two nearest stops" -- a different, simpler operation this module
/// takes at face value rather than silently upgrading to the fancier one
/// this crate's sibling `xenon-layout` happens to already have.
///
/// `None` when fewer than two stops are given (DX-REQ-15's own rule is
/// undefined with fewer than two stops to take "the two nearest" from);
/// [`effective_background`] treats that as its own abstention trigger.
#[must_use]
pub fn gradient_mean_color(
    stops: &[ResolvedGradientStop],
    span: (u32, u32),
) -> Option<ResolvedColor> {
    if stops.len() < 2 {
        return None;
    }
    let mid = (i64::from(span.0) + i64::from(span.1)) / 2;
    let mut idx: Vec<usize> = (0..stops.len()).collect();
    idx.sort_by_key(|&i| {
        let d = (i64::from(stops[i].pos) - mid).abs();
        (d, stops[i].pos, i)
    });
    let a = stops[idx[0]].color;
    let b = stops[idx[1]].color;
    let mean = |x: u8, y: u8| -> u8 { (u16::from(x) + u16::from(y)).div_ceil(2) as u8 };
    Some(ResolvedColor {
        r: mean(a.r, b.r),
        g: mean(a.g, b.g),
        b: mean(a.b, b.b),
        a: mean(a.a, b.a),
    })
}

/// DX-REQ-15's own driver: "The background of a text run = the topmost
/// opaque fill beneath the run's line-box rect in z-order (slide
/// background as base)". `layers` arrives **topmost first** (shape's own
/// fill, then each ancestor group's fill nearest-to-farthest, then the
/// slide background last -- the walk order the REQ names verbatim: "shape
/// fill -> group -> slide bg"); `span` is [`ContrastRun::gradient_span`],
/// forwarded to [`gradient_mean_color`] for any [`BackgroundFill::Gradient`]
/// layer encountered.
///
/// A layer is "opaque" (stops the walk) iff it is a [`BackgroundFill::Solid`]
/// with `color.a == 255`, or a [`BackgroundFill::Gradient`] whose
/// [`gradient_mean_color`] both resolves *and* comes out fully opaque
/// (`a == 255`) -- see this module's own top-of-file doc comment
/// (contradiction 1) for why a resolvable gradient scores rather than
/// abstains. [`BackgroundFill::Image`]/[`BackgroundFill::Pattern`] always
/// abstain unconditionally, regardless of position in the stack.
/// [`BackgroundFill::None`] and a non-opaque [`BackgroundFill::Solid`]
/// are transparent -- the walk continues to the next lower layer. Running
/// off the end of `layers` without finding an opaque fill is DX-REQ-15's
/// own "fully transparent stack" case: [`AbstainReason::TransparentStack`].
#[must_use]
pub fn effective_background(layers: &[BackgroundFill], span: (u32, u32)) -> EffectiveBackground {
    for layer in layers {
        match layer {
            BackgroundFill::Solid(c) if c.a == 255 => {
                return EffectiveBackground::Resolved(*c);
            }
            BackgroundFill::Solid(_) | BackgroundFill::None => {}
            BackgroundFill::Gradient(stops) => {
                return match gradient_mean_color(stops, span) {
                    Some(c) if c.a == 255 => EffectiveBackground::Resolved(c),
                    _ => EffectiveBackground::Abstain(AbstainReason::GradientBackground),
                };
            }
            BackgroundFill::Image => {
                return EffectiveBackground::Abstain(AbstainReason::ImageBackground);
            }
            BackgroundFill::Pattern => {
                return EffectiveBackground::Abstain(AbstainReason::PatternBackground);
            }
        }
    }
    EffectiveBackground::Abstain(AbstainReason::TransparentStack)
}

// -------------------------------------------------------------- detector

/// One text run as this detector sees it: an already-resolved color/size
/// (see this module's own top-of-file doc comment for why those arrive
/// pre-resolved) plus the DX-REQ-15 background stack beneath it.
#[derive(Debug, Clone, PartialEq)]
pub struct ContrastRun {
    /// The run's resolved line-box rect (DX-INV-2 addressing). This
    /// crate's own text pipeline has no real per-line-box resolution yet
    /// (`xenon-layout`'s own crate doc: no vertical stacking/autofit) --
    /// callers pass whatever resolved rect they have (a shape's own
    /// resolved rect is a legitimate coarse stand-in until finer geometry
    /// exists), the same "accept what the caller can supply today" stance
    /// this module takes throughout.
    pub rect: ResolvedRect,
    /// The run's resolved foreground text color.
    pub color: ResolvedColor,
    /// The run's resolved font size, centipoints.
    pub size_centipt: i64,
    /// The run's resolved bold flag (feeds [`is_large_text`]).
    pub bold: bool,
    /// DX-REQ-15's walk stack, topmost first, slide background last.
    pub background: Vec<BackgroundFill>,
    /// See [`gradient_mean_color`] and this module's own top-of-file doc
    /// comment ("Gradient axis geometry"). `(0, 100_000)` (the whole
    /// gradient) is a safe default absent finer information.
    pub gradient_span: (u32, u32),
}

fn hex_color(c: ResolvedColor) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

/// Render an `x100` fixed-point value (e.g. `196`) as a two-decimal
/// string (`"1.96"`) -- used for both ratio and threshold in the message
/// text and, via the same helper, for a centipoint size in points
/// (`900` -> `"9.00"`; centipoints already share the x100 scale).
fn format_x100(v: i64) -> String {
    format!("{}.{:02}", v / 100, v % 100)
}

fn abstain_diagnostic(run: &ContrastRun, slide: u32, reason: AbstainReason) -> Diagnostic {
    let geometry = GeometryEmu {
        x: run.rect.off_x,
        y: run.rect.off_y,
        cx: run.rect.ext_cx,
        cy: run.rect.ext_cy,
    };
    let detail = vec![
        ("status".to_string(), JsonValue::str("abstained")),
        ("reason".to_string(), JsonValue::str(reason.as_str())),
    ];
    let message = match reason {
        AbstainReason::GradientBackground => {
            "contrast not scored: effective background is a gradient"
        }
        AbstainReason::ImageBackground => "contrast not scored: effective background is an image",
        AbstainReason::PatternBackground => {
            "contrast not scored: effective background is a pattern"
        }
        AbstainReason::TransparentStack => {
            "contrast not scored: no opaque fill resolves beneath this text"
        }
    };
    Diagnostic::new(
        DiagnosticClass::Contrast,
        Severity::Info,
        slide,
        run.rect.id,
        Some(geometry),
        message,
    )
    .with_detail(detail)
}

/// `None` when neither the contrast-ratio rule nor the min-size rule is
/// violated (no diagnostic); `Some` otherwise.
fn scored_diagnostic(run: &ContrastRun, slide: u32, bg: ResolvedColor) -> Option<Diagnostic> {
    let ratio_x100 = wcag_ratio_x100(run.color, bg);
    let large = is_large_text(run.size_centipt, run.bold);
    let threshold_x100 = contrast_threshold_x100(run.size_centipt, run.bold);
    let contrast_fails = ratio_x100 < threshold_x100;
    let below_min_size = run.size_centipt < MIN_LEGIBLE_SIZE_CENTIPT;
    if !contrast_fails && !below_min_size {
        return None;
    }

    let wcag_label = if large {
        "AA-large-text"
    } else {
        "AA-normal-text"
    };
    let mut detail = vec![
        ("fg".to_string(), JsonValue::str(hex_color(run.color))),
        ("bg".to_string(), JsonValue::str(hex_color(bg))),
        ("ratio_x100".to_string(), JsonValue::Int(ratio_x100)),
        ("threshold_x100".to_string(), JsonValue::Int(threshold_x100)),
        ("wcag".to_string(), JsonValue::str(wcag_label)),
        (
            "thresholds_version".to_string(),
            JsonValue::str(THRESHOLDS_VERSION),
        ),
    ];
    // Additive beyond Appendix E's documented "scored" field set --
    // sanctioned by that same section's own opening rule ("additions are
    // schema-minor events; consumers may rely on presence rules"), needed
    // because the registry's "or resolved size < floor" clause has no
    // detail shape of its own anywhere in Appendix E (see this module's
    // own top-of-file doc comment).
    if below_min_size {
        detail.push(("below_min_size".to_string(), JsonValue::Bool(true)));
        detail.push(("size_centipt".to_string(), JsonValue::Int(run.size_centipt)));
        detail.push((
            "min_size_floor_centipt".to_string(),
            JsonValue::Int(MIN_LEGIBLE_SIZE_CENTIPT),
        ));
    }

    let message = match (contrast_fails, below_min_size) {
        (true, true) => format!(
            "contrast {}:1 below the {}:1 threshold, and text size {}pt is below the {}pt minimum legible size",
            format_x100(ratio_x100),
            format_x100(threshold_x100),
            format_x100(run.size_centipt),
            format_x100(MIN_LEGIBLE_SIZE_CENTIPT),
        ),
        (true, false) => format!(
            "contrast {}:1 below the {}:1 threshold",
            format_x100(ratio_x100),
            format_x100(threshold_x100),
        ),
        (false, true) => format!(
            "text size {}pt is below the {}pt minimum legible size",
            format_x100(run.size_centipt),
            format_x100(MIN_LEGIBLE_SIZE_CENTIPT),
        ),
        (false, false) => unreachable!("guarded above: at least one of the two must be true"),
    };

    let geometry = GeometryEmu {
        x: run.rect.off_x,
        y: run.rect.off_y,
        cx: run.rect.ext_cx,
        cy: run.rect.ext_cy,
    };
    Some(
        Diagnostic::new(
            DiagnosticClass::Contrast,
            Severity::Warning,
            slide,
            run.rect.id,
            Some(geometry),
            message,
        )
        .with_detail(detail),
    )
}

/// DX-A3 contrast/min-size detector: one diagnostic per run that either
/// fails its WCAG contrast ratio, falls under the min-legible-size floor,
/// or has no scorable background at all (an abstention, per DX-REQ-15).
/// `slide` is the 1-based presentation-order slide number, the same
/// convention every other detector in this crate uses.
#[must_use]
pub fn detect_contrast(runs: &[ContrastRun], slide: u32) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for run in runs {
        match effective_background(&run.background, run.gradient_span) {
            EffectiveBackground::Abstain(reason) => {
                out.push(abstain_diagnostic(run, slide, reason));
            }
            EffectiveBackground::Resolved(bg) => {
                if let Some(d) = scored_diagnostic(run, slide, bg) {
                    out.push(d);
                }
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_layout::geometry::ObjectId;

    fn rect(key: &str, x: i64, y: i64, cx: i64, cy: i64) -> ResolvedRect {
        ResolvedRect {
            id: ObjectId::from_key(key),
            off_x: x,
            off_y: y,
            ext_cx: cx,
            ext_cy: cy,
            rot_60kdeg: 0,
        }
    }

    fn rgb(r: u8, g: u8, b: u8) -> ResolvedColor {
        ResolvedColor { r, g, b, a: 255 }
    }

    fn rgba(r: u8, g: u8, b: u8, a: u8) -> ResolvedColor {
        ResolvedColor { r, g, b, a }
    }

    fn run(
        key: &str,
        color: ResolvedColor,
        size_centipt: i64,
        bold: bool,
        background: Vec<BackgroundFill>,
    ) -> ContrastRun {
        ContrastRun {
            rect: rect(key, 914_400, 914_400, 3_048_000, 457_200),
            color,
            size_centipt,
            bold,
            background,
            gradient_span: (0, 100_000),
        }
    }

    fn detail_of<'a>(d: &'a Diagnostic, key: &str) -> &'a JsonValue {
        d.detail
            .as_ref()
            .and_then(|v| v.iter().find(|(k, _)| k == key))
            .map(|(_, v)| v)
            .unwrap_or_else(|| panic!("detail {key} missing from {d:?}"))
    }

    // ------------------------------------------------- wcag_ratio_x100

    #[test]
    fn wcag_ratio_of_a_color_against_itself_is_exactly_one_to_one() {
        assert_eq!(
            wcag_ratio_x100(rgb(0x44, 0x72, 0xC4), rgb(0x44, 0x72, 0xC4)),
            100
        );
    }

    #[test]
    fn wcag_ratio_of_black_on_white_is_the_textbook_21_to_1() {
        // The maximum possible WCAG ratio, a well-known textbook constant
        // independent of this module's own implementation.
        assert_eq!(wcag_ratio_x100(rgb(0, 0, 0), rgb(255, 255, 255)), 2100);
    }

    #[test]
    fn wcag_ratio_is_symmetric_under_fg_bg_swap() {
        let a = rgb(0x20, 0x20, 0x20);
        let b = rgb(0xE0, 0xE0, 0xE0);
        assert_eq!(wcag_ratio_x100(a, b), wcag_ratio_x100(b, a));
    }

    #[test]
    fn wcag_ratio_matches_an_independently_recomputed_reference_value() {
        // fg=#B9B9B9 / bg=#FFFFFF is Appendix E's own worked-example color
        // pair. The spec's stated ratio_x100 (181) does not reproduce
        // under the literal WCAG 2.1 formula -- an independent
        // double-precision Python re-implementation of the identical
        // formula gets 196, matching this module's fixed-point output
        // exactly. See this module's own top-of-file doc comment
        // (contradiction 3) for the full accounting; this test pins the
        // independently-verified value, not the spec table's.
        assert_eq!(
            wcag_ratio_x100(rgb(0xB9, 0xB9, 0xB9), rgb(0xFF, 0xFF, 0xFF)),
            196
        );
    }

    // --------------------------------------------------- gradient_mean_color

    #[test]
    fn gradient_mean_of_two_stops_is_the_plain_unweighted_average() {
        let stops = vec![
            ResolvedGradientStop {
                pos: 0,
                color: rgb(0, 0, 0),
            },
            ResolvedGradientStop {
                pos: 100_000,
                color: rgb(100, 200, 250),
            },
        ];
        // Span midpoint 50000 is equidistant from both stops -- either
        // order of "the two nearest" is this exact same pair (there are
        // only two stops total), so the mean is unambiguous.
        let mean = gradient_mean_color(&stops, (0, 100_000)).expect("2 stops resolve");
        assert_eq!(
            mean,
            rgb(50, 100, 125),
            "plain mean, not a position-weighted lerp"
        );
    }

    #[test]
    fn gradient_mean_picks_the_two_stops_nearest_the_span_not_the_two_endpoints() {
        // Three stops; span midpoint sits at 20, closest to stops at 10
        // and 30 -- the far stop at 90 must be excluded from the mean.
        let stops = vec![
            ResolvedGradientStop {
                pos: 10,
                color: rgb(200, 0, 0),
            },
            ResolvedGradientStop {
                pos: 30,
                color: rgb(0, 200, 0),
            },
            ResolvedGradientStop {
                pos: 90,
                color: rgb(0, 0, 200),
            },
        ];
        let mean = gradient_mean_color(&stops, (20, 20)).expect("3 stops resolve");
        assert_eq!(
            mean,
            rgb(100, 100, 0),
            "the far stop must not influence the mean"
        );
    }

    #[test]
    fn gradient_mean_of_fewer_than_two_stops_is_none() {
        let stops = vec![ResolvedGradientStop {
            pos: 0,
            color: rgb(1, 2, 3),
        }];
        assert_eq!(gradient_mean_color(&stops, (0, 100_000)), None);
    }

    // ------------------------------------------------- effective_background

    #[test]
    fn walk_finds_the_topmost_opaque_solid_and_ignores_lower_layers() {
        let layers = vec![
            BackgroundFill::Solid(rgb(10, 20, 30)),
            BackgroundFill::Solid(rgb(200, 200, 200)), // must never be reached
        ];
        assert_eq!(
            effective_background(&layers, (0, 100_000)),
            EffectiveBackground::Resolved(rgb(10, 20, 30))
        );
    }

    #[test]
    fn walk_falls_through_a_transparent_shape_fill_to_the_group_fill_beneath() {
        // DX-REQ-15's own walk order, exercised literally: shape fill (not
        // opaque) -> group fill (not opaque either) -> slide bg (opaque,
        // wins).
        let layers = vec![
            BackgroundFill::None,                      // shape: a:noFill
            BackgroundFill::Solid(rgba(1, 2, 3, 0)),   // group: fully transparent solid
            BackgroundFill::Solid(rgb(255, 255, 255)), // slide bg
        ];
        assert_eq!(
            effective_background(&layers, (0, 100_000)),
            EffectiveBackground::Resolved(rgb(255, 255, 255))
        );
    }

    #[test]
    fn walk_abstains_on_a_fully_transparent_stack() {
        let layers = vec![
            BackgroundFill::None,
            BackgroundFill::Solid(rgba(9, 9, 9, 0)),
        ];
        assert_eq!(
            effective_background(&layers, (0, 100_000)),
            EffectiveBackground::Abstain(AbstainReason::TransparentStack)
        );
    }

    #[test]
    fn walk_abstains_unconditionally_on_an_image_fill() {
        let layers = vec![
            BackgroundFill::Image,
            BackgroundFill::Solid(rgb(255, 255, 255)),
        ];
        assert_eq!(
            effective_background(&layers, (0, 100_000)),
            EffectiveBackground::Abstain(AbstainReason::ImageBackground)
        );
    }

    #[test]
    fn walk_abstains_unconditionally_on_a_pattern_fill() {
        let layers = vec![BackgroundFill::Pattern];
        assert_eq!(
            effective_background(&layers, (0, 100_000)),
            EffectiveBackground::Abstain(AbstainReason::PatternBackground)
        );
    }

    #[test]
    fn walk_resolves_a_two_opaque_stop_gradient_via_the_mean_not_an_abstention() {
        // Contradiction 1 (this module's own top-of-file doc comment):
        // DX-REQ-15 reduces a resolvable gradient to a color rather than
        // abstaining.
        let layers = vec![BackgroundFill::Gradient(vec![
            ResolvedGradientStop {
                pos: 0,
                color: rgb(0, 0, 0),
            },
            ResolvedGradientStop {
                pos: 100_000,
                color: rgb(255, 255, 255),
            },
        ])];
        assert_eq!(
            effective_background(&layers, (0, 100_000)),
            EffectiveBackground::Resolved(rgb(128, 128, 128))
        );
    }

    #[test]
    fn walk_abstains_on_a_degenerate_single_stop_gradient() {
        let layers = vec![BackgroundFill::Gradient(vec![ResolvedGradientStop {
            pos: 50_000,
            color: rgb(1, 2, 3),
        }])];
        assert_eq!(
            effective_background(&layers, (0, 100_000)),
            EffectiveBackground::Abstain(AbstainReason::GradientBackground)
        );
    }

    // ----------------------------------------------- contrast_threshold_x100

    #[test]
    fn eighteen_point_regular_text_gets_the_large_text_threshold() {
        assert_eq!(
            contrast_threshold_x100(1800, false),
            AA_LARGE_THRESHOLD_X100
        );
        assert_eq!(
            contrast_threshold_x100(1799, false),
            AA_NORMAL_THRESHOLD_X100
        );
    }

    #[test]
    fn fourteen_point_bold_text_gets_the_large_text_threshold_but_regular_does_not() {
        assert_eq!(contrast_threshold_x100(1400, true), AA_LARGE_THRESHOLD_X100);
        assert_eq!(
            contrast_threshold_x100(1400, false),
            AA_NORMAL_THRESHOLD_X100
        );
    }

    // ------------------------------------------------------- detect_contrast

    #[test]
    fn clearly_compliant_black_on_white_normal_text_emits_nothing() {
        let runs = [run(
            "a",
            rgb(0, 0, 0),
            1200, // 12pt, normal
            false,
            vec![BackgroundFill::Solid(rgb(255, 255, 255))],
        )];
        let out = detect_contrast(&runs, 1);
        assert!(
            out.is_empty(),
            "21:1 black-on-white must never be flagged: {out:?}"
        );
    }

    #[test]
    fn low_contrast_text_is_flagged_as_a_contrast_warning_with_appendix_e_shaped_detail() {
        // Light gray on white, 12pt normal text -- well under 4.5:1.
        let runs = [run(
            "victim",
            rgb(0xB9, 0xB9, 0xB9),
            1200,
            false,
            vec![BackgroundFill::Solid(rgb(0xFF, 0xFF, 0xFF))],
        )];
        let out = detect_contrast(&runs, 3);
        assert_eq!(out.len(), 1, "{out:?}");
        let d = &out[0];
        assert_eq!(d.class, DiagnosticClass::Contrast);
        assert_eq!(d.severity, Severity::Warning);
        assert_eq!(d.slide, 3);
        assert_eq!(d.object_id, ObjectId::from_key("victim"));
        assert_eq!(detail_of(d, "fg"), &JsonValue::str("#B9B9B9"));
        assert_eq!(detail_of(d, "bg"), &JsonValue::str("#FFFFFF"));
        assert_eq!(detail_of(d, "ratio_x100"), &JsonValue::Int(196));
        assert_eq!(detail_of(d, "threshold_x100"), &JsonValue::Int(450));
        assert_eq!(detail_of(d, "wcag"), &JsonValue::str("AA-normal-text"));
        assert_eq!(
            detail_of(d, "thresholds_version"),
            &JsonValue::str(THRESHOLDS_VERSION)
        );
        assert_eq!(d.message, "contrast 1.96:1 below the 4.50:1 threshold");
    }

    #[test]
    fn compliant_contrast_but_below_the_min_legible_size_floor_is_still_flagged() {
        // Black on white (21:1, comfortably compliant) at 6pt -- below the
        // 9pt DX-REQ-9 floor. The registry rule is an "or": this alone
        // must trigger a warning even though contrast is fine.
        let runs = [run(
            "tiny",
            rgb(0, 0, 0),
            600,
            false,
            vec![BackgroundFill::Solid(rgb(255, 255, 255))],
        )];
        let out = detect_contrast(&runs, 1);
        assert_eq!(out.len(), 1, "{out:?}");
        let d = &out[0];
        assert_eq!(d.severity, Severity::Warning);
        assert_eq!(detail_of(d, "below_min_size"), &JsonValue::Bool(true));
        assert_eq!(detail_of(d, "size_centipt"), &JsonValue::Int(600));
        assert_eq!(
            detail_of(d, "min_size_floor_centipt"),
            &JsonValue::Int(MIN_LEGIBLE_SIZE_CENTIPT)
        );
        assert_eq!(
            d.message,
            "text size 6.00pt is below the 9.00pt minimum legible size"
        );
    }

    #[test]
    fn nine_point_text_exactly_at_the_floor_is_not_flagged_for_size() {
        let runs = [run(
            "at_floor",
            rgb(0, 0, 0),
            MIN_LEGIBLE_SIZE_CENTIPT,
            false,
            vec![BackgroundFill::Solid(rgb(255, 255, 255))],
        )];
        assert!(
            detect_contrast(&runs, 1).is_empty(),
            "9pt exactly meets the floor (strict <)"
        );
    }

    #[test]
    fn large_bold_text_with_a_three_to_one_ratio_passes_the_relaxed_large_text_threshold() {
        // 24pt bold: comfortably "large text" (>= 18pt regular already
        // qualifies, bold or not). Pick a gray/white pair whose ratio sits
        // between 3:1 and 4.5:1 -- must pass under the large-text 3:1 bar
        // even though it would fail the normal-text 4.5:1 bar. (#808080 on
        // white computes to ratio_x100 395 -- independently cross-checked
        // in Python against the same WCAG formula this module implements,
        // and reconfirmed by the `fixture sanity` assertion just below.)
        let fg = rgb(0x80, 0x80, 0x80); // a mid-gray
        let bg = rgb(0xFF, 0xFF, 0xFF);
        let ratio = wcag_ratio_x100(fg, bg);
        assert!(
            (AA_LARGE_THRESHOLD_X100..AA_NORMAL_THRESHOLD_X100).contains(&ratio),
            "fixture sanity: ratio {ratio} must sit strictly between the two thresholds"
        );
        let runs = [run(
            "large",
            fg,
            2400,
            true,
            vec![BackgroundFill::Solid(bg)],
        )];
        assert!(
            detect_contrast(&runs, 1).is_empty(),
            "large text at {ratio}:1 must pass the relaxed 3:1 bar"
        );
    }

    #[test]
    fn the_same_gray_at_normal_text_size_fails_the_stricter_threshold() {
        // Same color pair as the large-text pass case above, but at a
        // normal (non-large) size -- must now fail under 4.5:1. Proves the
        // size-dependent threshold selection actually changes the verdict,
        // not just the reported number.
        let fg = rgb(0x80, 0x80, 0x80);
        let bg = rgb(0xFF, 0xFF, 0xFF);
        let runs = [run(
            "normal",
            fg,
            1200,
            false,
            vec![BackgroundFill::Solid(bg)],
        )];
        let out = detect_contrast(&runs, 1);
        assert_eq!(
            out.len(),
            1,
            "the identical colors must now fail at normal size: {out:?}"
        );
        assert_eq!(
            detail_of(&out[0], "wcag"),
            &JsonValue::str("AA-normal-text")
        );
    }

    #[test]
    fn a_transparent_shape_fill_over_an_opaque_slide_background_is_scored_against_the_slide_bg() {
        // The DX-REQ-15 walk exercised end-to-end through detect_contrast:
        // the shape itself has no fill, so the slide background (opaque
        // black) is what the text is actually scored against.
        let runs = [run(
            "on_slide_bg",
            rgb(10, 10, 10), // near-black text
            1200,
            false,
            vec![BackgroundFill::None, BackgroundFill::Solid(rgb(0, 0, 0))],
        )];
        let out = detect_contrast(&runs, 1);
        assert_eq!(out.len(), 1, "near-black-on-black must fail: {out:?}");
        assert_eq!(detail_of(&out[0], "bg"), &JsonValue::str("#000000"));
    }

    #[test]
    fn an_image_background_abstains_at_info_severity_with_the_appendix_e_reason() {
        let runs = [run(
            "poster",
            rgb(255, 255, 255),
            1200,
            false,
            vec![BackgroundFill::Image],
        )];
        let out = detect_contrast(&runs, 5);
        assert_eq!(out.len(), 1, "{out:?}");
        let d = &out[0];
        assert_eq!(d.class, DiagnosticClass::Contrast);
        assert_eq!(d.severity, Severity::Info);
        assert_eq!(d.slide, 5);
        assert_eq!(detail_of(d, "status"), &JsonValue::str("abstained"));
        assert_eq!(detail_of(d, "reason"), &JsonValue::str("image_background"));
        assert_eq!(
            d.message,
            "contrast not scored: effective background is an image"
        );
    }

    #[test]
    fn a_gradient_background_that_cannot_resolve_abstains_with_the_gradient_reason() {
        let runs = [run(
            "degenerate_gradient",
            rgb(0, 0, 0),
            1200,
            false,
            vec![BackgroundFill::Gradient(vec![ResolvedGradientStop {
                pos: 0,
                color: rgb(1, 2, 3),
            }])],
        )];
        let out = detect_contrast(&runs, 1);
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(
            detail_of(&out[0], "reason"),
            &JsonValue::str("gradient_background")
        );
    }

    #[test]
    fn a_two_stop_opaque_gradient_background_is_scored_not_abstained() {
        // Black-to-white gradient reduces (mean) to mid-gray #808080;
        // white text on #808080 must be well below 4.5:1.
        let runs = [run(
            "over_gradient",
            rgb(255, 255, 255),
            1200,
            false,
            vec![BackgroundFill::Gradient(vec![
                ResolvedGradientStop {
                    pos: 0,
                    color: rgb(0, 0, 0),
                },
                ResolvedGradientStop {
                    pos: 100_000,
                    color: rgb(255, 255, 255),
                },
            ])],
        )];
        let out = detect_contrast(&runs, 1);
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(detail_of(&out[0], "bg"), &JsonValue::str("#808080"));
        assert!(
            out[0]
                .detail
                .as_ref()
                .unwrap()
                .iter()
                .all(|(k, _)| k != "status"),
            "a resolved gradient must be a scored record, not an abstention: {out:?}"
        );
    }

    #[test]
    fn multiple_runs_each_get_their_own_independent_verdict() {
        let runs = [
            run(
                "ok",
                rgb(0, 0, 0),
                1200,
                false,
                vec![BackgroundFill::Solid(rgb(255, 255, 255))],
            ),
            run(
                "bad",
                rgb(0xB9, 0xB9, 0xB9),
                1200,
                false,
                vec![BackgroundFill::Solid(rgb(255, 255, 255))],
            ),
        ];
        let out = detect_contrast(&runs, 1);
        assert_eq!(
            out.len(),
            1,
            "only the low-contrast run should be flagged: {out:?}"
        );
        assert_eq!(out[0].object_id, ObjectId::from_key("bad"));
    }
}
