//! Per-run text-run resolution (SPEC-04 LR-A3's remaining "reach a
//! render entry point" half, and SPEC-16 FONT-REQ-1's bundled font
//! actually put to use).
//!
//! **Real per-run resolution, not a paragraph-level composite.** Every
//! run in a paragraph — not just its first — now gets its own resolved
//! text/size/color/bold/italic and its own independently shaped glyph
//! list: [`ResolvedTextRun`] is one entry **per run**
//! ([`ResolvedTextRun::run_index`]), not one pre-concatenated entry per
//! paragraph. This closes the exact narrowing gap the sixty-second/
//! sixty-fourth runs' own `docs/PROGRESS.md` entries flagged as still
//! open right after faux bold/italic *painting* landed: a paragraph whose
//! styled (bold/italic/differently sized/colored) run sits anywhere but
//! first — `Test_Examples/pptx/poi_pptx2svg.pptx` slide1's "A quick brown
//! fox jumped over a lazy dog" pangram, where `"A "` is plain and only
//! `"quick"`/`"jumped"` carry `i`/`b` — previously rendered uniformly at
//! the first run's own (plain) style; every run's own authoring now
//! resolves and paints independently.
//!
//! Still no justification. The `a:pPr/a:defRPr` paragraph-property chain
//! (ECMA-376 §21.1.2.2.5's "default run properties for this paragraph")
//! is now **partially** resolved — its **size** (`@sz`, via this module's
//! own `para_def_rpr_sz_centipt`), **color** (`a:solidFill`, via
//! [`resolve_run_color_with_para_default`]), and **bold/italic**
//! (`@b`/`@i`, via `para_def_rpr_bool`) all sit as a tier between a run's
//! own `a:rPr` and the placeholder/master chain. Size and color close
//! `Test_Examples/pptx/poi_bug63290.pptx` slide1 (a run with no `a:rPr`
//! at all, which rendered at the 18pt engine default in black instead of
//! the paragraph's own authored 40pt red); bold closes
//! `Test_Examples/pptx/poi_bug65228.pptx` slide1 (two runs whose `a:rPr`
//! names only `lang`+`sz`, under paragraphs authoring `<a:defRPr b="1">`,
//! which real PowerPoint renders bold). Its remaining properties are
//! still **not** read from `a:defRPr` — `@u`/`@strike`, the
//! `a:latin`/`a:ea` typefaces, and `@cap` (run-level capitalization,
//! which this engine does not implement anywhere yet, and which is why
//! `poi_bug65228.pptx`'s own `cap="all"` still renders "März 2021" where
//! PowerPoint renders "MÄRZ 2021") — direct run properties first, the
//! same narrow-first-slice posture every other resolver in this crate
//! takes. Meanwhile the
//! **placeholder `a:lstStyle`/master `p:txStyles` chain now resolves five
//! real property categories**, each closing a pixel-verified fixture bug:
//! a placeholder run's own **text color**, when neither the
//! run itself nor its owning shape's `p:style/a:fontRef` resolves one
//! ([`resolve_run_color_full`]'s own two tiers), falls through to
//! the matching **layout**, then **master**, placeholder
//! shape's own `p:txBody/a:lstStyle/a:lvlNpPr` entry at the run's own
//! paragraph level ([`placeholder_lst_style_color`],
//! [`crate::theme::resolve_lst_style_level_color`]) — closing a real,
//! pixel-verified `Test_Examples/pptx/poi_themes.pptx` slide1 bug (the
//! "Subtitle 2" `subTitle` placeholder's own muted-gray color, authored
//! only on its slideLayout's own matching placeholder, previously
//! resolving to opaque black) — then one tier further to the master's own
//! `p:txStyles`. Font **size** ([`resolve_shape_text_runs`]), paragraph
//! **alignment** ([`resolve_slide_paragraph_aligns_with_chain`]), and
//! paragraph **bullets**
//! ([`resolve_slide_paragraph_bullets_with_chain`]) ride the identical
//! layout-then-master placeholder walk with the master `p:txStyles` tier
//! below it, and the text-frame's own **vertical anchor**
//! (`a:bodyPr@anchor`) resolves through the same placeholder chain into
//! [`TextInsets::anchor`] ([`resolve_slide_text_insets_with_chain`]) and
//! is consumed by `crate::render::build_glyph_runs`'s vertical-anchor
//! pass — all four verified together against `Test_Examples/pptx/
//! poi_bug58144-headers-footers-2007.pptx` slide1's real PowerPoint
//! export (its layout-centered subtitle, master-centered+ctr-anchored
//! title, and master-styled 12pt centered footer were the three dominant
//! contributors to that fixture's measured ~15.6k-px diff).
//! Line breaking/wrapping *within* a
//! paragraph now happens, but not here: this module still resolves each
//! run's own full, unwrapped text/glyphs exactly as before (it has no
//! access to a shape's own resolved layout width — that lives in
//! `xenon_layout::scene`, not the model tree this module walks); wrapping
//! itself is a post-process in `xenon_core::render::build_glyph_runs`,
//! once both this module's own output and the resolved scene are
//! available, and only for single-run paragraphs (a paragraph with more
//! than one run keeps rendering exactly as before — reconciling wrap
//! boundaries against multiple differently-styled runs sharing one line
//! is a separate, still-open problem).
//! `a:normAutofit`'s own cached `@fontScale` **is** applied to each run's
//! own resolved [`ResolvedTextRun::sz_centipt`] now (see
//! [`resolve_shape_text_runs`]'s own doc comment) — a shape's last-
//! computed shrink factor, baked back into the authored XML by
//! PowerPoint itself, not a shrink factor this module computes from real
//! overflow. `@lnSpcReduction` (no line-height/leading concept exists in
//! this render pipeline yet) and dynamically computing a shrink factor
//! from real box-overflow detection (needs paragraph line-wrapping,
//! which does not exist either) both remain out of scope, as does
//! `a:spAutoFit` (resizes the *shape* to fit its text, the opposite
//! direction from `a:normAutofit`). Every run's [`ResolvedTextRun::
//! glyphs_emu`] is still shaped, in *this* module, against the one bundled
//! engine font, [`CARLITO_REGULAR`] (SPEC-16 FONT-REQ-1/`docs/decisions/
//! font-intake-001-carlito.md`), **regardless of its own authored
//! `a:latin`/`a:ea`/`a:cs` typeface name** — [`xenon_layout::shape::
//! resolve_font_bytes_stub`]'s own doc comment names the same still-open
//! gap for that separate, permanently-blocked-from-doing-this-itself
//! stub. **[`ResolvedRunStyle::family`] closes the *resolution* half of
//! that gap** (`font-intake-003-croscore-substitutes.md`'s bundled-family
//! selection engine, `crate::fonts::{FontFamily, family_for_typeface}`,
//! finally wired to a real caller): each run's own direct `a:latin`
//! typeface name now resolves to one of the four bundled families right
//! here, in [`resolve_shape_run_styles`] — but the *re-shaping* half
//! (actually re-shaping `glyphs_emu` against that resolved family's own
//! bytes, the same "measure/paint against the real selected weight, not
//! whatever `glyphs_emu` happened to be shaped against" correctness fix
//! bold/italic already needed) is `xenon_core::render`'s job
//! (`resolve_run_font`/`text_run_to_glyph_run`), not this module's — this
//! module only resolves *which* family, never re-shapes anything itself.
//! `a:ea`/`a:cs` remain unconsulted (see [`ResolvedRunStyle::family`]'s
//! own doc comment for exactly why that narrower, `a:latin`-only slice is
//! deliberate, not an oversight).
//!
//! **A real, honestly-scoped tradeoff this granularity change
//! introduces**: each run is now shaped **independently**
//! (`RustybuzzShaper::shape` once per run, not once over a whole
//! paragraph's pre-concatenated text) so a per-run [`ResolvedTextRun::
//! sz_centipt`] can size that run's own glyphs correctly. A run boundary
//! that would have kerned/ligated as part of one continuously shaped
//! string (e.g. the same-size, same-color "AV" split across two adjacent
//! runs for some unrelated authoring reason) no longer benefits from
//! cross-run kerning — `xenon-raster`'s own paint loop still advances one
//! continuous pen position across every run sharing one paragraph
//! (`GlyphRunPaint::line_index`), so the *visible* text still reads as
//! one continuous line with correct content and ordering; only sub-pixel
//! inter-run kerning is affected, never dropped/reordered content.
//!
//! This module resolves *what* to paint (text, size, color, bold/italic)
//! and shapes it into EMU-space glyph advances
//! ([`ResolvedTextRun::glyphs_emu`]) — it does **not** place those glyphs
//! against a shape's own resolved device-space box. That placement needs
//! the shape's resolved geometry and the caller's own render scale,
//! neither of which this module has access to (`xenon-core::render`'s
//! job, which also owns the pen-continuation-across-runs logic at the
//! raster layer).

use xenon_layout::color::{apply_color_transforms, ColorTransformOp, ResolvedColor};
use xenon_layout::math::round_emu;
use xenon_layout::shape::{shapeable_text, RustybuzzShaper, ShapedGlyphEmu, Shaper};
use xenon_model::object_id::ObjectId;
use xenon_model::tree::{
    AlignKind, AnchorKind, Autofit, AutofitKind, BodyPr, BulletKind, CapsKind, ColorSpec,
    ColorValue, Paragraph, PctOrPts, PhRef, RunKind, Shape, ShapeNode, ShapeTree, StrikeKind,
    TabAlignKind, UnderlineKind, WrapKind,
};
use xenon_raster::backend::{TextDecoration, TextWarpBand, TextWarpPreset};
use xenon_raster::glyph::font_summary;
use xenon_xml::emit::UnknownBag;
use xenon_xml::rawtree::{RawKind, RawTree};

use crate::fonts::{
    classify_typeface, family_for_typeface, FontFamily, TypefaceRef, CARLITO_REGULAR,
};
use crate::shape_kind::PresetTextRect;
use crate::theme::{
    color_transform_ops_from_children, default_text_style_color, element_local_name,
    lst_style_level_outer_shadow, lst_style_level_reflection, master_tx_style_outer_shadow,
    master_tx_style_reflection, parse_hex_rgb, preset_color_rgb, resolve_lst_style_level_color,
    resolve_master_tx_style_color, resolve_scheme_color_name, resolve_shape_font_ref_color,
    run_direct_gradient, run_direct_gradient_mean_color, run_direct_outer_shadow,
    run_direct_reflection, ClrMap, ColorScheme, FontScheme, ResolvedGradient, ResolvedOuterShadow,
    ResolvedReflection,
};

/// ECMA's own `a:rPr@sz` terminal default (`spec01.tex`'s `a:rPr` table:
/// "chain (1800 terminal)") — 18pt. Applied only when a run's own
/// `r_pr.sz_centipt` is absent; this module does not walk the real
/// paragraph/list-style/placeholder chain SPEC-01 names (`a:pPr/
/// a:defRPr`, `p:lstStyle`, the placeholder/layout/master text-style
/// chain) — a narrow-first-slice gap, same "direct properties only,
/// chain resolution is a later ticket" posture
/// [`crate::theme::resolve_slide_stroke_styles`] already takes for
/// `a:ln`'s own cap/join. **Not applied to a title/`ctrTitle` placeholder
/// run** — see [`TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT`] for that carve-out
/// and why.
pub const DEFAULT_SZ_CENTIPT: i32 = 1800;

/// The terminal size for a run inside a **title or `ctrTitle` placeholder**
/// (LR-A1's own type-equivalence class, `spec04.tex` \S "Edge cases" row
/// 3) specifically, when nothing resolves one — a real, user-reported
/// divergence between `appendix/appG.tex`'s own engine-default table
/// (flat 1800 centipoints for "Font size", citing ECMA-376) and real
/// PowerPoint's own observed behavior for this exact case (confirmed
/// directly: `corpus/00_smoke/one-title.pptx`'s master carries no
/// `p:txStyles` at all, so LR-A1 steps 1-4 all fall through to step 5's
/// engine default for a title run with no own `a:rPr@sz` — real
/// PowerPoint still renders that title at 44pt, its own well-known
/// built-in default for an unstyled title placeholder, not 18pt). Same
/// "documented interpretation choice where the literal spec-text reading
/// would be indefensible" posture `docs/PROGRESS.md`'s own Known-gaps
/// flags (h)/(j)/(k)/(l)/(m) already establish, and the exact category
/// `appendix/appG.tex`'s own "Observed PowerPoint note (capture-linked;
/// D19 register)" table names for other properties (slide-size default,
/// bullet-size floor) — until a registry-disciplined spec edit either
/// blesses this carve-out or overrides it, code follows the observed
/// value for title/`ctrTitle` placeholders specifically; every other
/// placeholder type and every non-placeholder shape keeps
/// [`DEFAULT_SZ_CENTIPT`] unchanged. Deliberately narrower than a real
/// `p:titleStyle`/`p:lstStyle` chain walk (spec01.tex's own worked
/// example: "provenance for a title run's 44pt when nothing closer
/// supplies sz reads master.titleStyle.lvl1") — this constant is only
/// the step-5 terminal fallback for when that chain (steps 1-4) finds
/// nothing at all, same scope limit [`DEFAULT_SZ_CENTIPT`] already has.
pub const TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT: i32 = 4400;

/// Whether `shape` is a title-or-`ctrTitle` placeholder (LR-A1's own
/// type-equivalence class — `spec04.tex` \S "Edge cases" row 3: "title
/// matches ctrTitle and vice versa") — the gate for
/// [`TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT`] vs. [`DEFAULT_SZ_CENTIPT`].
/// `false` for every other placeholder type, an absent placeholder link,
/// and ECMA's own `body`-typed default when `@type` is present but empty
/// (`PhRef::ph_type`'s own doc comment) — a title run always carries an
/// explicit `type="title"` or `type="ctrTitle"` attribute in practice, so
/// treating an absent/empty type as non-title is the correct, conservative
/// reading, not a gap.
fn is_title_placeholder(shape: &Shape) -> bool {
    shape
        .ph
        .as_ref()
        .and_then(|p| p.ph_type.as_deref())
        .is_some_and(|t| t == "title" || t == "ctrTitle")
}

/// A sane, always-available fallback when a run's own color can't be
/// resolved at all — opaque black, ECMA's own conventional default text
/// color absent any other authority. Never used to paper over a
/// genuinely resolvable color; see [`resolve_run_color`]'s own doc
/// comment for exactly which cases fall through to this.
pub const DEFAULT_TEXT_COLOR: ResolvedColor = ResolvedColor {
    r: 0,
    g: 0,
    b: 0,
    a: 255,
};

/// One run's own resolved text/size/color within a shape's paragraph
/// (see this module's own doc comment for the exact per-run scope and
/// the cross-run-kerning tradeoff this granularity implies).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTextRun {
    /// The owning shape's identity.
    pub shape_id: ObjectId,
    /// This run's own paragraph's 0-based index within
    /// [`xenon_model::tree::TextBody::paragraphs`] — **the real document
    /// index, not a renumbering after skipping empty paragraphs**: a
    /// paragraph with no runs of its own contributes no
    /// [`ResolvedTextRun`] at all, but a *later* paragraph that does have
    /// a run keeps its own true index, so the vertical line spacing a
    /// caller derives from this field (one line per index, SPEC-04's own
    /// line-box model not yet resolved so this is a caller-side
    /// heuristic, not this module's concern) still lines up with the
    /// deck's real paragraph structure rather than visually collapsing a
    /// skipped blank line.
    pub paragraph_index: u32,
    /// This run's own 0-based position within its owning paragraph's
    /// [`xenon_model::tree::Paragraph::runs`] — the real document index
    /// (REL-REQ-5: `u32::try_from`, never `as`). Every run present in a
    /// paragraph contributes its own [`ResolvedTextRun`] (none skipped,
    /// none merged), so this is a dense `0, 1, 2, …` sequence per
    /// paragraph, not renumbered around anything. Paired with
    /// [`Self::paragraph_index`] and [`Self::shape_id`], this is exactly
    /// the join key [`resolve_slide_run_styles`]'s own [`ResolvedRunStyle`]
    /// entries line up against 1:1 (that function's own doc comment
    /// proves it) and the key `xenon_core::render::text_run_to_glyph_run`
    /// joins on.
    pub run_index: u32,
    /// This one run's own decoded text (`a:t`, refs already resolved,
    /// [`xenon_model::tree::Run::text`]) — **not** concatenated with any
    /// sibling run's own text. An earlier slice of this module composed a
    /// whole paragraph's runs into one pre-joined string specifically to
    /// fix a real content-loss bug (a shape's real visible text routinely
    /// sat in a paragraph's second or later run, silently dropped by a
    /// first-run-only reader — `Test_Examples/pptx/lo_sd_tdf106638.pptx`
    /// slide 1's subtitle paragraph is the real file that exposed it).
    /// That fix's actual guarantee — **no run is ever silently dropped**
    /// — is preserved here structurally: every run still contributes its
    /// own entry, none dropped; it is simply no longer pre-joined into one
    /// string a caller could not otherwise un-mix back into distinct
    /// per-run size/color/bold/italic (see this module's own doc comment
    /// for why per-run resolution needed exactly that reversal). `""` is
    /// a legal answer (e.g. an `a:br` line-break run, which always decodes
    /// to empty text) — kept, not filtered out, so that run's own
    /// position in the line still occupies its own (zero-glyph,
    /// zero-advance) slot rather than vanishing from [`Self::run_index`]'s
    /// own dense sequence.
    pub text: String,
    /// Whether this run is `a:br` (ECMA-376 §21.1.2.2.1 `CT_TextLineBreak`,
    /// [`xenon_model::tree::RunKind::LineBreak`]) — a **forced line break
    /// within this paragraph**, not a paragraph boundary and not an
    /// ordinary greedy-wrap point. `false` for every `a:r`/`a:fld` run
    /// (including one with empty text). [`Self::text`] is always `""` when
    /// this is `true` (`RunKind::LineBreak` never carries a character —
    /// see that variant's own doc comment), but the reverse is not a
    /// reliable test: an ordinary `a:r` can just as well decode to `""`.
    /// `xenon_core::render::build_glyph_runs` reads this to split one
    /// paragraph's own run group into hard-break-delimited segments, each
    /// wrapped independently — see that function's own doc comment for the
    /// full mechanics. [`Self::sz_centipt`]/[`Self::color`]/[`Self::shadow`]
    /// still resolve normally for a break run, off its own `a:rPr` exactly
    /// like any other run (ECMA's "properties for text typed after the
    /// break" convention, the same one `a:endParaRPr` uses at a true
    /// paragraph boundary) — a caller that needs to size a blank line
    /// immediately following a break (e.g. a trailing `a:br` with no run
    /// after it) reads those fields off this same entry rather than
    /// guessing a fallback size.
    pub is_line_break: bool,
    /// This run's own `a:rPr@sz`, or [`DEFAULT_SZ_CENTIPT`] when absent —
    /// resolved **per run** now, not hoisted from the paragraph's first
    /// run onto every later one. When the owning shape's own `a:bodyPr`
    /// carries `a:normAutofit` with a real `@fontScale`, that shape-level
    /// scale has **already** been applied here (see
    /// [`resolve_shape_text_runs`]'s own doc comment) — this is the
    /// final, already-scaled size a caller should paint at, the same
    /// "resolve once, hand the caller the resolved value" posture
    /// [`Self::color`] already takes.
    pub sz_centipt: i32,
    /// This run's own resolved color, or [`DEFAULT_TEXT_COLOR`] when
    /// unresolvable ([`resolve_run_color`]'s own doc comment names exactly
    /// which `ColorValue` variants this module reaches) — resolved **per
    /// run** now, not hoisted from the paragraph's first run.
    pub color: ResolvedColor,
    /// This run's own glyphs, shaped independently against
    /// [`CARLITO_REGULAR`] at this run's own [`Self::sz_centipt`]
    /// ([`xenon_layout::shape::ShapedGlyph::to_emu`], SPEC-04 LR-A3 step
    /// 3) — **relative pen advances from an implicit `(0, 0)` origin, not
    /// yet placed against the shape's own resolved device-space box** (see
    /// this module's own doc comment, and its cross-run-kerning tradeoff
    /// note).
    pub glyphs_emu: Vec<ShapedGlyphEmu>,
    /// This run's own resolved `a:rPr@spc` — **character tracking** in
    /// hundredths of a point (ECMA-376 21.1.2.3.9's `ST_TextPoint`),
    /// added to every glyph's advance. `0` when nothing in the chain
    /// authors one, which is almost every run in this corpus.
    ///
    /// `xenon_model::tree::RunProps::tracking_centipt` has carried the
    /// attribute since the P0 lift and nothing read it -- the same shape
    /// of gap `a:bodyPr@anchorCtr` and a SmartArt `a:ln@w` were both in.
    /// `Test_Examples/pptx/poi_KEY02.pptx` is what found it: its master's
    /// `p:titleStyle/a:lvl1pPr/a:defRPr` authors `spc="-150"`, and over
    /// the title's thirty characters at 54pt that is -45pt = -60px of
    /// width. PowerPoint's own export sets "Welcome to Internet Explorer
    /// 9" in 924px where the untracked setting is 984.
    ///
    /// **Resolved on the same closest-wins chain as [`Self::sz_centipt`]**
    /// -- the run's own `a:rPr`, then its paragraph's `a:pPr/a:defRPr`,
    /// then the placeholder chain (the body's own `a:lstStyle`, the
    /// layout/master candidate shapes', the master's `p:txStyles`), then
    /// `p:defaultTextStyle` -- because it is a run property authored at
    /// exactly the tiers `@sz` is, and `poi_KEY02`'s own value sits at the
    /// master tier where a direct-properties-only reading would miss it.
    pub tracking_centipt: i32,
    /// Whether PowerPoint kerns this run: **a run is kerned from the size its `kern` names up (`a:rPr@kern`, hundredths of a point), and
    /// `kern="0"` is no kerning**. What it does when NO `kern` is authored anywhere in the run's chain depends on the document: with no
    /// style defined at the run's level PowerPoint's own default applies, kerning from 12 pt ([`DEFAULT_KERN_CENTIPT`]); where the document
    /// defines the style (the master's title/body style of a placeholder's level, the presentation's default text style of a text box's
    /// level) and it authors no `kern`, there is none.
    ///
    /// Read from PowerPoint's export of `tools/ppt-calibration/gen_width_decks.py` (`XENON_WID_KERN`) in a template with no style
    /// anywhere: "AVAVAVAV TATATATA" in Arial at 10 to 14 pt is the UNKERNED width (143 to 181 px, 16 to 20 px wider than kerned) with
    /// `kern="0"`, with `kern="1200"` unkerned at 10 and 11 pt and kerned from 12 pt up, with `kern="1400"` kerned from 14 pt only -- and
    /// with `kern` ABSENT identical to `kern="1200"`, in every face tried (Arial, Times New Roman, Calibri, Verdana, Tahoma, Georgia, ...).
    /// In `poi_alterman_security` (a master `titleStyle`/`bodyStyle` that author no `kern`, a `defaultTextStyle` and an `otherStyle` that
    /// author `kern="1200"`) a title placeholder with `kern` absent is unkerned (letters and spaces alike) while a text box with it absent
    /// is kerned, so its slide 6's 28 pt title wraps "of" (A-space pair, 8.3 master units) where this engine kept it on the first line.
    /// Over the corpus: the decks with `kern` in the default/other style only (127 slides) gain 45, the 2,875 slides of decks with no style
    /// at all lose 87 if kerning is switched off for them, and a deck authoring `kern` in its title/body styles is kerned as before.
    ///
    /// **Resolved on the closest-wins chain of the other run properties** -- the run's own `a:rPr`, its paragraph's `a:pPr/a:defRPr`, the
    /// shape's own `a:lstStyle`, the layout/master placeholder candidates', the master's `p:txStyles` -- **with one difference from `@spc`:
    /// `p:defaultTextStyle` is reached only by a shape that is NOT a placeholder**, as for `@i` (`placeholder_chain_bool`).
    pub kerning: bool,
    /// This run's own resolved `a:effectLst/a:outerShdw` text shadow, or
    /// `None` when nothing in the chain resolves one -- unlike
    /// [`Self::color`], there is no fabricated default here: "no shadow"
    /// is a real, common, correct answer for the overwhelming majority of
    /// runs, not a degraded fallback. Resolved through the identical
    /// closest-wins three-tier chain [`Self::color`] itself rides (see
    /// this module's own doc comment): (1) the run's own direct
    /// `a:rPr/a:effectLst` ([`run_direct_outer_shadow`]); (2) absent that,
    /// the matching layout-then-master placeholder shape's own
    /// `a:lstStyle` level entry ([`lst_style_level_outer_shadow`]); (3)
    /// absent that too, the master `p:txStyles` entry
    /// ([`master_tx_style_outer_shadow`]). Real, pixel-verified fixture
    /// this chain's tier 3 closes: `Test_Examples/pptx/
    /// poi_45541_Footer.pptx` slide1's own title run authors no
    /// `a:effectLst` anywhere in its own placeholder chain, yet real
    /// PowerPoint still paints it with the same soft drop shadow the
    /// slide's own directly-shadowed attribution runs show, because the
    /// slideMaster's own `<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr>`
    /// carries the identical `a:effectLst/a:outerShdw` as a placeholder
    /// default.
    pub shadow: Option<ResolvedOuterShadow>,
    /// This run's own resolved `a:effectLst/a:reflection` text effect, or `None`: the Treck theme's title style (`p:titleStyle/a:lvl1pPr/a:defRPr/a:effectLst/a:reflection`) is the
    /// corpus case. The same tiers as [`Self::shadow`] -- the run's own `a:rPr/a:effectLst`, the placeholder shapes' `a:lstStyle` level, the master `p:txStyles` level -- with ONE
    /// difference: an `a:effectLst` REPLACES every inherited effect, so a tier that authors a list without a reflection ends the search with "none" instead of falling through
    /// to the next one (the shadow chain falls through; a deck with a shadowed master and a plain title run never showed the difference).
    pub reflection: Option<ResolvedReflection>,
    /// This run's own `a:rPr/a:gradFill` as a linear gradient ([`run_direct_gradient`]), or `None`: PowerPoint runs it over the run's LINE (the line's pen extent across, its
    /// line box down), which the painter does. [`Self::color`] stays the gradient's mean colour for everything that is painted flat (decorations, a reflection, an `a:path`
    /// gradient). The run's own direct property only: no fixture inherits one.
    pub gradient: Option<ResolvedGradient>,
    /// This run's own resolved `a:rPr/a:highlight` color -- the opaque
    /// box PowerPoint paints BEHIND the run's glyphs -- or `None` when
    /// the run authors none. Same "no fabricated default, absent is the
    /// correct common answer" posture as [`Self::shadow`], and resolved
    /// the same way [`resolve_run_color_with_para_default`]'s own tier 1
    /// resolves the run's `a:solidFill`: base [`ColorValue`] plus that
    /// color element's own LR-A2 transform-op children
    /// ([`resolve_run_highlight`]).
    ///
    /// **Deliberately a one-tier resolve, not [`Self::color`]'s or
    /// [`Self::shadow`]'s three.** ECMA does allow `a:highlight` on an
    /// `a:defRPr`, so a placeholder/master inheritance chain is
    /// *expressible*; no deck in the corpus authors one (the only two
    /// that use `a:highlight` at all -- `Test_Examples/pptx/
    /// poi_highlight-test-case.pptx` and `Test_Examples/pptx/
    /// poi_text-highlight.pptx` -- both author it directly on `a:rPr`),
    /// so walking the chain would be unverifiable machinery. Stated as a
    /// known narrower scope rather than left to be re-derived from the
    /// code.
    pub highlight: Option<ResolvedColor>,
    /// The kerning PowerPoint applies ACROSS the boundary between this run and the next, in EMU: the pair kern of this run's last character and the
    /// next run's first, added to this run's last glyph's advance. `0` for the last run of a paragraph and for every pair that is not shaped as one
    /// string: PowerPoint shapes the text of adjacent runs together when nothing about their face changes (`render::apply_cross_run_kerning` has the
    /// rule and the corpus slide that found it, `lo_sd_rightToLeftParagraph`'s "T" + "ext"). Set by `render::build_glyph_runs`, never by this module.
    pub kern_after_emu: i64,
}

/// One run's own resolved bold/italic authoring (`a:rPr@b`/`@i`, SPEC-01
/// §16's `a:rPr` scalar-attribute table,
/// `xenon_model::tree::RunProps::{bold,italic}`) — the same per-run scope
/// as [`ResolvedTextRun`], **not** the paragraph's first run alone (the
/// sixty-second/sixty-fourth runs' own detection/painting slices both
/// resolved and painted the paragraph's first run only; this extension is
/// what closes that documented gap — see this module's own doc comment).
///
/// Remains a standalone type next to [`ResolvedTextRun`] rather than new
/// fields on it — the same deliberate shape the sixty-fourth run's own
/// doc comment settled on: `xenon_core::render::text_run_to_glyph_run`
/// joins this on `(shape_id, paragraph_index, run_index)` against
/// [`resolve_slide_text_runs`]'s own output (see that function's own doc
/// comment for why the two always produce matching triples over the same
/// tree) to fill in [`xenon_raster::backend::GlyphRunPaint::bold`]/
/// [`xenon_raster::backend::GlyphRunPaint::italic`].
// No `Copy`: `typeface` is an owned `String` (see its own doc comment for
// why the unsubstituted name has to be carried). Every consumer either
// reads fields through a reference or clones explicitly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRunStyle {
    /// The owning shape's identity — same identity space as
    /// [`ResolvedTextRun::shape_id`].
    pub shape_id: ObjectId,
    /// Same "real document index" posture as
    /// [`ResolvedTextRun::paragraph_index`].
    pub paragraph_index: u32,
    /// Same "real document index, dense per paragraph, never renumbered"
    /// posture as [`ResolvedTextRun::run_index`].
    pub run_index: u32,
    /// This run's own `a:rPr@b` (`RunProps::bold`), collapsed to `false`
    /// when absent (`None`) or explicitly `Some(false)` — ECMA's own
    /// un-set default for this boolean attribute. Not resolved through
    /// any paragraph/list-style/placeholder chain (`a:pPr/a:defRPr`,
    /// `p:lstStyle`, …) — direct run property only, same narrow-slice
    /// posture every other resolver in this crate takes.
    pub bold: bool,
    /// This run's own `a:rPr@i` (`RunProps::italic`), same `None`/
    /// `Some(false)` -> `false` collapse and same scope note as
    /// [`Self::bold`].
    pub italic: bool,
    /// This run's own `a:rPr@u` (`RunProps::underline`), already collapsed
    /// from the model's own full-fidelity [`UnderlineKind`] onto the
    /// raster layer's three-way [`TextDecoration`] (App G's own `a:rPr`
    /// table row: "single underline class rendered; 17 ECMA styles
    /// collapse to \{none, single, double\}" — see [`underline_decoration`]
    /// for the exact collapse). Absent `a:rPr`/`@u` resolves to
    /// [`TextDecoration::None`], same "no authoring -> no effect" posture
    /// as [`Self::bold`]/[`Self::italic`].
    pub underline: TextDecoration,
    /// This run's own `a:rPr@strike` (`RunProps::strike`), same collapse
    /// posture as [`Self::underline`] but from [`StrikeKind`]'s own
    /// three-value ECMA set (`noStrike`/`sngStrike`/`dblStrike` map onto
    /// `None`/`Single`/`Double` directly — see [`strike_decoration`]).
    pub strike: TextDecoration,
    /// This run's own `a:rPr@baseline` (`RunProps::baseline_pct1000`),
    /// verbatim — ECMA Pct1000 (positive = superscript, negative =
    /// subscript), `0` when absent. Not resolved through any paragraph/
    /// list-style/placeholder chain, same direct-properties-only scope
    /// every other resolver in this crate takes.
    pub baseline_shift_pct1000: i32,
    /// This run's own resolved typeface **name**, before bundled-family
    /// substitution — [`Self::family`]'s own input, kept alongside it
    /// rather than discarded. `a:rPr/a:latin@typeface` when the run
    /// authors one; else the theme font slot this run inherits
    /// ([`crate::theme::FontScheme`], LR-A1 step 6 / LR-REQ-28 step 4 —
    /// `+mj-lt`'s `major_latin` for a title/`ctrTitle` placeholder,
    /// `+mn-lt`'s `minor_latin` for everything else); `None` when neither
    /// resolves.
    ///
    /// Preserved because bundled-family substitution is **lossy in
    /// exactly the way the host-font tier needs to undo**: `"Calibri"`
    /// and `"Calibri Light"` both substitute to
    /// [`FontFamily::Carlito`] (the only Calibri-class face bundled),
    /// so `family` alone cannot tell a caller which real typeface the
    /// deck actually asked for. A caller with access to real installed
    /// faces (LR-REQ-24's own opt-in host tier) needs this exact,
    /// unsubstituted name to match one.
    pub typeface: Option<String>,
    /// This run's own resolved bundled-[`FontFamily`] (SPEC-16 FONT-REQ-1/
    /// 2, `font-intake-003-croscore-substitutes.md`) — [`Self::typeface`]
    /// mapped through [`family_for_typeface`]. Absent `a:rPr`/`a:latin`
    /// **and** no theme font slot collapses to [`FontFamily::Carlito`] —
    /// this engine's existing default family, [`family_for_typeface`]'s
    /// own documented fallback for an unrecognized/absent name too — so a
    /// deck with neither an authored `a:latin` nor a theme `a:fontScheme`
    /// resolves exactly the family it already did before either this
    /// field or theme-slot inheritance existed.
    ///
    /// **Now theme-aware** (LR-A1 step 6): previously read `a:rPr/
    /// a:latin@typeface` *only*, so a run with no direct typeface always
    /// fell to Carlito regardless of what the deck's own theme declared.
    /// A run with no own `a:latin` now inherits the theme's major
    /// (title/`ctrTitle` placeholders) or minor (everything else) latin
    /// slot first, and only falls back to Carlito when that too is absent
    /// — the real, common case for every PowerPoint-authored deck, whose
    /// runs overwhelmingly carry no explicit `a:latin` at all and rely
    /// entirely on the theme.
    ///
    /// Still **not** resolved through the paragraph/list-style/placeholder
    /// text-style chain (`a:pPr/a:defRPr`, `p:lstStyle`, the layout/master
    /// `p:txStyles` levels) — LR-A1 steps 1-4 remain unimplemented for the
    /// text-style category; this closes step 6's theme-slot dereference
    /// specifically, which is what every real deck actually depends on.
    ///
    /// **`a:ea`/`a:cs` (the East-Asian/complex-script sibling typefaces)
    /// are deliberately not consulted here.** Real ECMA-376 rendering
    /// picks between the three per-character, by that character's own
    /// Unicode script (`a:latin` for Latin-script runs, `a:ea` for CJK,
    /// `a:cs` for Arabic/Hebrew/etc.) — a resolution this module cannot
    /// perform today: it has no per-character script itemization at this
    /// point in the pipeline (`xenon_layout::itemize`'s own script
    /// itemizer exists but is not wired in here — a different, still-open
    /// gap this module's own doc comment already names for BiDi/script
    /// runs generally). Always reading `a:latin` regardless of the run's
    /// own actual script is therefore a real, narrower-than-ECMA
    /// approximation, not a hidden bug: a CJK run authored with only an
    /// `a:ea` typeface (no `a:latin` sibling) resolves the same
    /// [`FontFamily::Carlito`] fallback every other `a:latin`-less run
    /// does, rather than whatever `a:ea` names.
    pub family: FontFamily,
}

/// [`UnderlineKind`] -> the raster layer's already-collapsed
/// [`TextDecoration`] (App G: "17 ECMA styles collapse to \{none, single,
/// double\}"). [`UnderlineKind::None`] -> [`TextDecoration::None`];
/// [`UnderlineKind::Double`] -> [`TextDecoration::Double`]; every other
/// named value (including [`UnderlineKind::Words`], which this engine does
/// not distinguish from a plain continuous underline — a documented,
/// narrower scope than ECMA's own "words only, not the spaces between"
/// semantics) collapses to [`TextDecoration::Single`].
#[must_use]
pub fn underline_decoration(kind: UnderlineKind) -> TextDecoration {
    match kind {
        UnderlineKind::None => TextDecoration::None,
        UnderlineKind::Double => TextDecoration::Double,
        _ => TextDecoration::Single,
    }
}

/// [`StrikeKind`] -> [`TextDecoration`] — a direct, lossless mapping
/// (ECMA's own `ST_TextStrikeType` already has exactly three values, the
/// same three [`TextDecoration`] models, so no collapse is needed here,
/// unlike [`underline_decoration`]'s 18-onto-3 reduction).
#[must_use]
pub fn strike_decoration(kind: StrikeKind) -> TextDecoration {
    match kind {
        StrikeKind::NoStrike => TextDecoration::None,
        StrikeKind::SingleStrike => TextDecoration::Single,
        StrikeKind::DoubleStrike => TextDecoration::Double,
    }
}

/// Resolve every shape's own every-run bold/italic authoring — see
/// [`ResolvedRunStyle`]'s own doc comment for the exact scope. Same
/// shape/paragraph/run traversal and "a paragraph with no runs
/// contributes no entry" posture as [`resolve_slide_text_runs`] (recurses
/// into groups, skips `Picture`/`GraphicFrame`, keeps each paragraph's
/// true document index across a skipped empty one) — every
/// [`ResolvedRunStyle`] this returns has a matching [`ResolvedTextRun`]
/// for the identical `(shape_id, paragraph_index, run_index)` triple from
/// that function, over the same tree (proven by
/// `resolve_slide_run_styles_entries_line_up_with_resolve_slide_text_runs_entries`
/// below).
///
/// `font_scheme` supplies the theme font slots a run with no direct
/// `a:latin` inherits ([`ResolvedRunStyle::family`]'s own doc comment for
/// the exact major-vs-minor rule). Pass [`FontScheme::default`] to opt out
/// entirely — both slots `None` reproduces this function's own
/// pre-theme-awareness behavior exactly (every `a:latin`-less run
/// resolving [`FontFamily::Carlito`]), which is also what a deck whose
/// theme genuinely declares no font scheme resolves.
#[must_use]
pub fn resolve_slide_run_styles(
    tree: &ShapeTree,
    font_scheme: &FontScheme,
) -> Vec<ResolvedRunStyle> {
    resolve_slide_run_styles_with_chain(tree, None, None, None, None, font_scheme)
}

/// [`resolve_slide_run_styles`], but with the **placeholder/layout/master
/// inheritance chain** available, so a run that authors no `a:rPr@b` of
/// its own can still resolve bold from an `a:defRPr` further up — the
/// same five-tier ladder [`resolve_slide_text_runs_with_chain`] already
/// walks for `sz`/`@cap`.
///
/// **The gap this closes, by the numbers.** Across the 285-deck
/// `Test_Examples` corpus, `b="…"` occurs 11,490 times — but 2,354 of
/// those are not bold at all (`a:rect`/`a:fillToRect`/`a:srcRect`/
/// `a:tileRect`/`a:fillRect`'s **bottom** coordinate, and `a:scrgbClr`'s
/// **blue** channel), which is why this count is stated per enclosing
/// element rather than as a raw match. Of the 9,136 that really are run
/// properties, 3,705 sit on a slide's own `a:rPr` (already reachable),
/// while **3,514 sit on an `a:defRPr` in a slideLayout, slideMaster or
/// theme** — roughly half of all real bold authoring, previously
/// unreachable.
///
/// Unlike `@cap`, this **can change line breaking**: bold selects a
/// different physical face (`crate::fonts`' (family, bold, italic) 2x2),
/// and `crate::render`'s own `measure_substring_emu`/`reshape_glyphs`
/// shape against that face, so a run turning bold measures wider and can
/// rewrap. That is why the change was predicted per fixture before being
/// measured.
#[must_use]
pub fn resolve_slide_run_styles_with_chain(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
    font_scheme: &FontScheme,
) -> Vec<ResolvedRunStyle> {
    let chain = RunStyleChain {
        layout_tree,
        master_shape_tree,
        master_tree,
        presentation_tree,
    };
    let mut out = Vec::new();
    collect_run_styles(&tree.shapes, font_scheme, &chain, &mut out);
    out
}

/// The four chain roots [`resolve_slide_run_styles_with_chain`] threads
/// down to each shape, bundled so the recursion keeps a small arity (the
/// same shape `resolve_slide_text_runs_inner`'s own parameter list would
/// take if it were introduced today).
#[derive(Clone, Copy, Default)]
struct RunStyleChain<'a> {
    layout_tree: Option<&'a ShapeTree>,
    master_shape_tree: Option<&'a ShapeTree>,
    master_tree: Option<&'a RawTree>,
    presentation_tree: Option<&'a RawTree>,
}

fn collect_run_styles(
    nodes: &[ShapeNode],
    font_scheme: &FontScheme,
    chain: &RunStyleChain<'_>,
    out: &mut Vec<ResolvedRunStyle>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                out.extend(resolve_shape_run_styles(s, font_scheme, chain));
            }
            ShapeNode::Group(g) => collect_run_styles(&g.children, font_scheme, chain, out),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// One paragraph's own placeholder-chain tier for a **boolean** run
/// property (`@b`/`@i`) — the tiers below `a:pPr/a:defRPr`, in
/// closest-wins order, mirroring `placeholder_lst_style_caps`'s ladder so
/// bold, italic and caps (routinely authored on the *same* `a:defRPr` in
/// real fixtures) can never resolve on different chains.
///
/// **`p:defaultTextStyle` is deliberately gated to NON-placeholder
/// shapes here**, unlike its size sibling. Real fixture, checked against
/// the PowerPoint export before this tier was wired:
/// `Test_Examples/pptx/poi_alterman_security.pptx` slide1's `ctrTitle`
/// authors `sz="4000" b="1"` with **no** `@i`, its slideLayout1
/// `ctrTitle` entry is an empty `<a:defRPr/>`, its master `p:titleStyle`
/// says nothing about `@i` — and the presentation's own
/// `p:defaultTextStyle/a:lvl1pPr/a:defRPr` authors `i="1"`. An ungated
/// walk therefore resolves italic, but the real export renders that
/// title **upright**: `p:defaultTextStyle` supplies defaults for text
/// that does not inherit from a placeholder chain, and a placeholder's
/// chain terminates at its master. Without this gate the change would
/// have italicised a title PowerPoint draws upright — caught by
/// predicting the affected fixtures before measuring.
///
/// The sibling [`default_text_style_sz_centipt`] tier is currently NOT
/// gated this way, and its own doc comment records that the fixture
/// motivating it authored identical sizes at both tiers and so could not
/// distinguish them. This fixture is evidence that the ungated posture
/// may be wrong for size too — deliberately left alone rather than
/// changed as a side effect of an italic ticket, since it needs its own
/// measurement on a deck whose two sizes actually differ.
fn placeholder_chain_bool(
    shape: &Shape,
    level: u8,
    chain: &RunStyleChain<'_>,
    attr: &str,
) -> Option<bool> {
    let from_attr = |s: String| match s.as_str() {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    };
    shape
        .ph
        .as_ref()
        .and_then(|ph| {
            xenon_layout::placeholder::resolve_placeholder_property(
                ph,
                chain.layout_tree,
                chain.master_shape_tree,
                |candidate| {
                    from_attr(lst_style_lvl_def_rpr_attr(
                        &candidate.body.as_ref()?.unknown,
                        level,
                        attr,
                    )?)
                },
            )
            .map(|(value, _level)| value)
        })
        .or_else(|| {
            shape
                .ph
                .as_ref()
                .zip(chain.master_tree)
                .and_then(|(ph, mt)| {
                    from_attr(master_tx_style_def_rpr_attr(
                        mt,
                        ph.ph_type.as_deref(),
                        level,
                        attr.as_bytes(),
                    )?)
                })
        })
        .or_else(|| {
            // Gated: a placeholder's chain terminates at its master (see
            // this function's own doc comment for the fixture).
            if shape.ph.is_some() {
                return None;
            }
            chain.presentation_tree.and_then(|pt| {
                from_attr(default_text_style_def_rpr_attr(pt, level, attr.as_bytes())?)
            })
        })
}

fn resolve_shape_run_styles(
    shape: &Shape,
    font_scheme: &FontScheme,
    chain: &RunStyleChain<'_>,
) -> Vec<ResolvedRunStyle> {
    let Some(body) = shape.body.as_ref() else {
        return Vec::new();
    };
    // The theme slot this shape's runs inherit when they author no
    // `a:latin` of their own -- LR-A1 step 6's `+mj-lt`/`+mn-lt` choice,
    // decided once per shape (it depends only on the shape's own
    // placeholder kind, never on the run) rather than re-derived per run.
    let inherited_typeface = if is_title_placeholder(shape) {
        font_scheme.major_latin.as_deref()
    } else {
        font_scheme.minor_latin.as_deref()
    };
    body.paragraphs
        .iter()
        .enumerate()
        .flat_map(|(pi, para)| {
            // Same `u32::try_from`-not-`as` REL-REQ-5 discipline as
            // `resolve_shape_text_runs`'s identical conversion. A
            // paragraph index that doesn't fit `u32` contributes no
            // entries for any of its runs, same "skip, don't fabricate a
            // wrapped index" posture as the rest of this module.
            let Ok(paragraph_index) = u32::try_from(pi) else {
                return Vec::new();
            };
            let level = para.props.as_ref().and_then(|p| p.level).unwrap_or(0);
            let placeholder_bold = placeholder_chain_bool(shape, level, chain, "b");
            let placeholder_italic = placeholder_chain_bool(shape, level, chain, "i");
            para.runs
                .iter()
                .enumerate()
                .filter_map(|(ri, run)| {
                    let run_index = u32::try_from(ri).ok()?;
                    // Same paragraph-default tier the size/color halves of
                    // `a:pPr/a:defRPr` already resolve in
                    // `resolve_paragraph_text_runs`: the run's own
                    // `a:rPr@b`/`@i` wins, then its paragraph's own
                    // `a:defRPr@b`/`@i`, then off. See
                    // [`para_def_rpr_bool`]'s own doc comment for the real
                    // fixture (`poi_bug65228.pptx` slide1, whose two runs
                    // carry `a:rPr` with only `lang`+`sz` while their
                    // paragraphs author `<a:defRPr b="1">`).
                    // Tier 3+: the placeholder/layout/master chain, below
                    // the run's own `a:rPr@b` and its paragraph's
                    // `a:defRPr@b` -- see [`placeholder_chain_bold`] for
                    // the corpus numbers behind adding it. Computed per
                    // PARAGRAPH (`a:pPr@lvl` can differ paragraph to
                    // paragraph within one shape), same as every other
                    // chain-resolved property here.
                    let bold = run
                        .r_pr
                        .as_ref()
                        .and_then(|p| p.bold)
                        .or_else(|| para_def_rpr_bool(para, "b"))
                        .or(placeholder_bold)
                        .unwrap_or(false);
                    // Same ladder as `bold` just above -- `@i` is
                    // routinely authored on the very same `a:defRPr`, so
                    // the two must not resolve on different chains.
                    let italic = run
                        .r_pr
                        .as_ref()
                        .and_then(|p| p.italic)
                        .or_else(|| para_def_rpr_bool(para, "i"))
                        .or(placeholder_italic)
                        .unwrap_or(false);
                    // **A hyperlink is underlined, whatever `@u` says.**
                    // `a:hlinkClick` carries no formatting of its own;
                    // PowerPoint supplies the underline and the theme's
                    // `hlink` colour -- and keeps the underline under an
                    // authored `u="none"` (measured on
                    // `tools/ppt-calibration/gen_hyperlink_decks.py`).
                    //
                    // `Test_Examples/pptx/poi_alterman_security.pptx`
                    // slide22 is four bare `<a:rPr><a:hlinkClick
                    // r:id="..."/></a:rPr>` runs: PowerPoint's own export
                    // and LibreOffice both draw them red and underlined,
                    // this engine drew them black and plain.
                    let underline = if run_is_hyperlink(run) {
                        TextDecoration::Single
                    } else {
                        run.r_pr
                            .as_ref()
                            .and_then(|p| p.underline)
                            .map_or(TextDecoration::None, underline_decoration)
                    };
                    let strike = run
                        .r_pr
                        .as_ref()
                        .and_then(|p| p.strike)
                        .map_or(TextDecoration::None, strike_decoration);
                    let baseline_shift_pct1000 = run
                        .r_pr
                        .as_ref()
                        .and_then(|p| p.baseline_pct1000)
                        .unwrap_or(0);
                    // Direct `a:rPr/a:latin` wins; absent that, the theme
                    // slot this shape inherits (LR-A1's own "direct
                    // properties win, then dereference the symbolic
                    // reference" order). An authored-but-empty typeface
                    // is treated as absent, same rule `FontScheme`'s own
                    // reader applies to an empty `@typeface`.
                    // A `+mn-lt`/`+mj-lt` value is a REFERENCE to a
                    // theme slot, not a family name, and has to be
                    // dereferenced before anything tries to match it --
                    // see [`classify_typeface`]. An unknown `+` token
                    // inherits, exactly as an absent `a:latin` does.
                    let authored = run
                        .r_pr
                        .as_ref()
                        .and_then(|p| p.latin.as_ref())
                        .map(|f| f.typeface.as_str())
                        .filter(|t| !t.is_empty());
                    // Tier 2: the placeholder chain's own `a:defRPr/
                    // a:latin` (the layout's `a:lstStyle`, then the
                    // master's `p:txStyles`), below the run's own
                    // `a:latin` and above the theme slot -- the same
                    // position, and the same chain, the `@b`/`@i` half
                    // of that very `a:defRPr` already resolves through.
                    // See [`placeholder_chain_typeface`].
                    // A chain tier names a theme SLOT as freely as a run
                    // does -- `+mj-lt` is by far the commonest value in
                    // this corpus's masters -- so it is dereferenced by
                    // the same rule before it can reach
                    // `family_for_typeface` as a literal.
                    let chain_typeface = placeholder_chain_typeface(shape, level, chain).and_then(
                        |t| match classify_typeface(&t) {
                            TypefaceRef::ThemeMajor => {
                                font_scheme.major_latin.as_deref().map(str::to_string)
                            }
                            TypefaceRef::ThemeMinor => {
                                font_scheme.minor_latin.as_deref().map(str::to_string)
                            }
                            TypefaceRef::UnknownReference => None,
                            TypefaceRef::Name => Some(t),
                        },
                    );
                    let typeface = match authored.map(classify_typeface) {
                        Some(TypefaceRef::ThemeMajor) => font_scheme.major_latin.as_deref(),
                        Some(TypefaceRef::ThemeMinor) => font_scheme.minor_latin.as_deref(),
                        Some(TypefaceRef::UnknownReference) => None,
                        Some(TypefaceRef::Name) => authored,
                        None => None,
                    }
                    .map(str::to_string)
                    .or_else(|| chain_typeface.clone())
                    .or_else(|| inherited_typeface.map(str::to_string));
                    let family = typeface
                        .as_deref()
                        .map_or(FontFamily::Carlito, family_for_typeface);
                    Some(ResolvedRunStyle {
                        shape_id: shape.id,
                        paragraph_index,
                        run_index,
                        bold,
                        italic,
                        underline,
                        strike,
                        baseline_shift_pct1000,
                        typeface,
                        family,
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// ECMA-376's own `a:bodyPr` inset defaults, in EMU — applied whenever a
/// shape authors no explicit `@lIns`/`@tIns`/`@rIns`/`@bIns`. 91440 EMU =
/// 0.1 inch (left/right), 45720 EMU = 0.05 inch (top/bottom).
pub const DEFAULT_INSET_L_EMU: i64 = 91_440;
/// See [`DEFAULT_INSET_L_EMU`].
pub const DEFAULT_INSET_T_EMU: i64 = 45_720;
/// See [`DEFAULT_INSET_L_EMU`].
pub const DEFAULT_INSET_R_EMU: i64 = 91_440;
/// See [`DEFAULT_INSET_L_EMU`].
pub const DEFAULT_INSET_B_EMU: i64 = 45_720;

/// One shape's own resolved text-body insets (`a:bodyPr@lIns`/`@tIns`/
/// `@rIns`/`@bIns`), each already defaulted — the margin between a shape's
/// own geometric box and the box its text actually lays out in.
///
/// **A real, measured gap this closes**: `xenon_model::tree::BodyPr` has
/// carried these four fields since the P0 lift, but nothing ever read
/// them, so text painted from the shape's own raw corner. Compared against
/// a real PowerPoint PNG export of the same deck, that put every line
/// ~9.6px too far left at scale 1.0 — exactly [`DEFAULT_INSET_L_EMU`]
/// (91440 EMU / 9525 EMU-per-px), the single largest contributor to the
/// residual pixel difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextInsets {
    /// Left inset in EMU (`@lIns`, default [`DEFAULT_INSET_L_EMU`]).
    pub l: i64,
    /// Top inset in EMU (`@tIns`, default [`DEFAULT_INSET_T_EMU`]).
    pub t: i64,
    /// Right inset in EMU (`@rIns`, default [`DEFAULT_INSET_R_EMU`]).
    pub r: i64,
    /// Bottom inset in EMU (`@bIns`, default [`DEFAULT_INSET_B_EMU`]).
    pub b: i64,
    /// The line-spacing factor (Pct1000, `100_000` = 100%) applied to the
    /// shape's first-baseline ascent — `85_000` for a title/`ctrTitle`
    /// placeholder, `100_000` for everything else. PowerPoint's own
    /// built-in `titleStyle` carries `a:lnSpc/a:spcPct val="85000"` when a
    /// deck's master authors no `p:txStyles` of its own, and a real
    /// PowerPoint PNG export confirms it: the title's measured first
    /// baseline sits at `tIns + 0.85 * winAscent * size` below the box top
    /// (predicted 100.3px vs measured 100px on this repo's own fixture),
    /// while a plain text box's sits at the unscaled
    /// `tIns + winAscent * size` (predicted 489.6 vs measured 488). Same
    /// observed-built-in-default category as
    /// [`TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT`], recorded on this field
    /// rather than a separate resolver because the one place that resolves
    /// insets ([`resolve_slide_text_insets`]) is also the one place with
    /// the `Shape` in hand to know its placeholder kind.
    pub line_spacing_pct1000: i64,
    /// The shape's own resolved `a:bodyPr@anchor` (vertical text
    /// anchoring, SPEC-01 §16's `a:bodyPr` table) — the one field here
    /// that resolves through the **placeholder chain** rather than direct
    /// authoring only ([`resolve_slide_text_insets_with_chain`]): the
    /// shape's own `@anchor` when authored, else the matching layout
    /// placeholder's, else the matching master placeholder's, else ECMA's
    /// own `t` terminal default. Rides in this struct (rather than a
    /// parallel per-shape slice) because `a:bodyPr` is where `@anchor` is
    /// authored — the same element the four insets come from — and because
    /// [`crate::render::build_glyph_runs`] already receives this struct
    /// per shape at the exact point vertical placement is computed. Real,
    /// pixel-verified gap this closes: `Test_Examples/pptx/
    /// poi_bug58144-headers-footers-2007.pptx` slide1's own `ctrTitle`
    /// placeholder — its slideMaster title placeholder authors
    /// `anchor="ctr"`, and the real PowerPoint export paints the title's
    /// ink a measured 44px lower than the top-anchored render (960x720
    /// export, ink rows 280-321 vs 236-277). [`Self::ZERO`]/[`Self::
    /// default`] both carry `Top`, byte-identical to every render before
    /// this field existed.
    pub anchor: AnchorKind,
    /// The shape's own `a:bodyPr@wrap="none"` — its text lays out on one
    /// line per paragraph and is allowed to **overflow the shape box**,
    /// rather than being broken at word boundaries to fit it.
    ///
    /// Rides here for the reason [`Self::anchor`] does: `a:bodyPr` is
    /// where it is authored, the same element the four insets come from,
    /// and this struct already reaches the renderer per shape.
    ///
    /// **`xenon_model::tree::BodyPr` has carried `@wrap` since the P0
    /// lift and nothing ever read it** — the same shape of gap the four
    /// insets themselves were in, and found the same way. The value is
    /// `ST_TextWrappingType`, whose two members are `square` (wrap, the
    /// default) and `none`. 600 `a:bodyPr` elements across this repo's
    /// 262-fixture ground-truth corpus author `none`, against 3273
    /// `square` and 13244 that leave it absent.
    ///
    /// **Direct authoring only, deliberately, unlike `anchor`.** A shape
    /// carrying `wrap="none"` almost always carries `a:spAutoFit` too and
    /// has had its `a:ext` written out already fitted to the unwrapped
    /// text; inheriting `none` down a placeholder chain onto a shape
    /// whose extent was never fitted that way would push text outside a
    /// box PowerPoint keeps it inside. `anchor` has no such coupling,
    /// which is why it resolves through the chain and this does not.
    pub wrap_none: bool,
    /// The shape's own `a:prstGeom@prst` **text rectangle**
    /// ([`crate::shape_kind::PresetTextRect`], which carries the full
    /// account and the measured `poi_customGeo.pptx` slide41 export
    /// behind it) — the box ECMA lays a non-rectangular preset's text
    /// out in, which for `prst="ellipse"` is the rectangle inscribed in
    /// the ellipse rather than the ellipse's own bounding box.
    ///
    /// Rides in this struct for the reason [`Self::anchor`] and
    /// [`Self::wrap_none`] do, and more strongly than either: it is
    /// *exactly* the same quantity the four inset sides are — "the
    /// margin between a shape's own geometric box and the box its text
    /// actually lays out in", this type's own opening sentence — just
    /// sourced from `p:spPr/a:prstGeom` rather than from
    /// `p:txBody/a:bodyPr`, and [`crate::render::build_glyph_runs`]
    /// composes the two by adding this rect's own edge insets onto
    /// `l`/`t`/`r`/`b` the moment it looks a shape's insets up, so every
    /// downstream consumer (wrapping, alignment, justification, the
    /// first-baseline offset, vertical anchoring) sees one text frame
    /// and needs to know nothing about where its edges came from.
    ///
    /// **A rect, not four EMU values**, because the inset depends on the
    /// shape's own extent and this resolver is not the layer that owns
    /// it: a shape inside a group, or a placeholder inheriting its box,
    /// gets its resolved extent from
    /// [`xenon_layout::scene::ResolvedShape::local_ext`], which the
    /// renderer has in hand and this function does not. Evaluating the
    /// rect there ([`crate::shape_kind::preset_text_rect_insets_emu`])
    /// keeps the one extent that wrapping already measures against as
    /// the one extent the frame is derived from.
    ///
    /// Direct authoring only, like [`Self::wrap_none`]: `a:prstGeom` is
    /// a property of this shape's own geometry, and a placeholder's
    /// geometry is not inherited through `p:ph` by this engine at all.
    pub preset_rect: PresetTextRect,
    /// The shape's own `a:bodyPr@anchorCtr="1"` -- ECMA-376 21.1.2.1.1's
    /// "Anchor Center", which **centres the text's own bounds box inside
    /// the shape** rather than aligning text inside the text box.
    ///
    /// The spec states the distinction and it is the whole of the
    /// behaviour: *"determine the smallest possible bounds box for the
    /// text and then centre that bounds box accordingly. This is
    /// different than paragraph alignment, which aligns the text within
    /// the text body."* So a left-aligned two-line label keeps its two
    /// lines left-aligned **to each other** and the pair of them moves as
    /// one; only when the block is a single line does this coincide with
    /// `algn="ctr"`.
    ///
    /// **Measured, on the fixture that exposed it.**
    /// `Test_Examples/pptx/lo_sd_slide-section-test.pptx` slide6 sets a
    /// single digit in an `prst="ellipse"` circle whose `a:bodyPr` is
    /// `wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" anchor="ctr"
    /// anchorCtr="1"`, and the paragraph authors no `algn` at all, so it
    /// is left-aligned. In PowerPoint's own 1058x595 export the circle
    /// spans x 47..164 and the digit's ink is centred on it at x 105.5;
    /// LibreOffice agrees to the pixel. This engine put the digit at
    /// 78.5 -- flush against the left edge of the ellipse's own inscribed
    /// text rectangle, which is exactly right for a left-aligned
    /// paragraph and exactly wrong for this attribute.
    ///
    /// **Direct authoring only**, like [`Self::wrap_none`] and for the
    /// same coupling: a shape carrying `anchorCtr` has had its box
    /// authored around the text it holds, and pushing the attribute down
    /// a placeholder chain onto a shape whose extent was never fitted
    /// that way would move text PowerPoint leaves alone. `false` is both
    /// ECMA's own default and what every render before this field
    /// existed did.
    pub anchor_ctr: bool,
}

impl Default for TextInsets {
    fn default() -> Self {
        Self {
            l: DEFAULT_INSET_L_EMU,
            t: DEFAULT_INSET_T_EMU,
            r: DEFAULT_INSET_R_EMU,
            b: DEFAULT_INSET_B_EMU,
            line_spacing_pct1000: 100_000,
            anchor: AnchorKind::Top,
            wrap_none: false,
            preset_rect: PresetTextRect::BoundingBox,
            anchor_ctr: false,
        }
    }
}

impl TextInsets {
    /// All-zero insets — text laid out flush against the shape's own box.
    /// Not a valid *resolved* value (a real shape with no authored insets
    /// defaults to [`Self::default`]'s ECMA margins, not zero); used only
    /// by [`crate::render::build_glyph_runs`] as the "this shape was not
    /// in the resolved-insets slice at all" contribution, so a caller that
    /// passes no insets gets no shift rather than a fabricated margin.
    /// `line_spacing_pct1000` stays 100% — zero would collapse text onto
    /// the box top, not reproduce the historical model. `anchor` stays
    /// `Top` for the same reason — the no-contribution value, not a
    /// fabricated re-anchoring.
    pub const ZERO: Self = Self {
        l: 0,
        t: 0,
        r: 0,
        b: 0,
        line_spacing_pct1000: 100_000,
        anchor: AnchorKind::Top,
        // `false` is the ECMA default (`square`) and is also what every
        // render before this field existed did, so a shape that never
        // reached the resolver keeps wrapping exactly as it used to.
        wrap_none: false,
        // Same reason: the bounding box is both ECMA's own rect for a
        // rectangular preset and what every shape's text frame was
        // before this field existed.
        preset_rect: PresetTextRect::BoundingBox,
        // ECMA's own default, and the no-contribution value: a shape
        // that never reached the resolver must not be re-centred.
        anchor_ctr: false,
    };
}

/// PowerPoint's own built-in title line-spacing (see
/// [`TextInsets::line_spacing_pct1000`]).
pub const TITLE_LINE_SPACING_PCT1000: i64 = 85_000;

/// The line-spacing factor a shape's own [`TextInsets::
/// line_spacing_pct1000`] carries — **resolved** from the deck, not
/// hardcoded per placeholder kind.
///
/// Order, closest-wins:
/// 1. the matching master `p:txStyles` entry's own `a:lvlNpPr/a:lnSpc/
///    a:spcPct` ([`master_tx_style_spacing`]), when the deck's master
///    authors such an entry at all;
/// 2. `100_000` when it authors the entry but no `a:lnSpc` **percentage**
///    — ECMA's own default, not a carried-over built-in. An exact
///    `a:spcPts` lands here too: an absolute line height is not a
///    percentage of the font's own ascent, and it is honoured on its own
///    path instead ([`exact_line_spacing_line_top_offset_emu`] for the
///    first baseline, `crate::render`'s `authored_line_advance_emu` for
///    the advance between lines);
/// 3. only when the master authors **no** `p:txStyles` entry for this
///    placeholder kind (or there is no master to read): PowerPoint's own
///    built-in style, which for a title/`ctrTitle` is
///    [`TITLE_LINE_SPACING_PCT1000`] (85%) and 100% otherwise.
///
/// A shape that is not a placeholder never consults the tier and stays
/// at `100_000`, exactly as before.
///
/// **Why this replaced an unconditional 85% for every title.** That
/// constant's own doc comment already stated the condition — PowerPoint's
/// built-in `titleStyle` carries `a:lnSpc/a:spcPct val="85000"` *when a
/// deck's master authors no `p:txStyles` of its own* — but the code
/// applied it to every title regardless, and almost every real deck
/// authors `p:txStyles`.
///
/// Measured on real PowerPoint exports at 96 DPI, dark-row band profiles
/// of each title's own resolved box, pitch expressed as a multiple of the
/// run's own em:
///
/// * `Test_Examples/pptx/poi_alterman_security.pptx` — master authors
///   `p:titleStyle/a:lvl1pPr` with **no** `a:lnSpc`. Across the 13 of its
///   slides whose title wraps to two measurable lines (28, 32, 40pt ×9,
///   44pt), PowerPoint's own pitch is **1.1812, 1.1932, 1.2000 ×9,
///   1.2054, 1.2188** em — i.e. exactly [`default_line_pitch_emu`] with
///   **no** 85% applied. This engine rendered 1.0125–1.0568 em (that
///   pitch × 0.85). On slide 1, x 60..900: PowerPoint's two title bands
///   are y 251..299 and y 315..363 (pitch 64px); this engine's were
///   y 254..302 and y 309..357 (pitch 55px). 40pt = 53.33px em, so 64px
///   is 1.2000em and 55px is 1.0312em.
///
///   Three rows are deliberately excluded from that set and from the two
///   `compatLnSpc` populations below — its own slide 10 (apparent
///   1.3333em), `poi_2411-Performance_Up.pptx` slide 13 (0.9375em) and
///   `poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
///   slide 21 (1.0057em). All three titles are **single-line**
///   (band-profiled to confirm it), so what an automated box profile
///   read as a second line is unrelated ink inside the title's own
///   resolved box, not a line advance. A sub-1.0 "pitch" cannot be one.
/// * `Test_Examples/pptx/poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx`
///   slide11 — a **different** deck, same shape of master, 36pt title:
///   PowerPoint 1.2083em against this engine's 1.0208em.
/// * The same deck's slides 5, 8 and 9 author `a:lnSpc/a:spcPct
///   val="90000"` on the title paragraph itself and measure 1.0833,
///   1.0982, 1.0833em = 0.90 × 1.2em — which this engine already
///   matched, because an authored `a:lnSpc` replaces this factor outright
///   rather than composing with it (`crate::render::build_glyph_runs`'s
///   own `first_line_spacing_pct1000`). Those rows are what make the
///   defect specifically the *unauthored* case.
/// * `Test_Examples/pptx/lo_sd_tdf160591.pptx` slide1's top-anchored
///   `title` has a master `p:titleStyle` with no `a:lnSpc`, and its ink
///   sits a measured 8px below the 85% prediction. Its theme font is
///   Century Gothic, whose installed `OS/2 usWinAscent` is 1989/2048 =
///   0.9712 against Carlito's 0.9502, so the font substitution accounts
///   for at most ~1.2px of that — the rest was the 85%.
/// * `Test_Examples/pptx/lo_sd_slide-sections.pptx` slide1's master
///   `p:titleStyle` authors `<a:lnSpc><a:spcPct val="90000"/></a:lnSpc>`,
///   and its title ink centre sits exactly midway between the 85% and
///   100% predictions (47.0 and 49.0 device px against PowerPoint's
///   50.5) — which is what rule 1's 90% resolves to.
///
/// The fixture the unconditional 85% was originally justified against,
/// `poi_bug58144-headers-footers-2007.pptx` slide1, is unaffected either
/// way: its title is `anchor="ctr"`, and `crate::render::
/// build_glyph_runs`' own anchor pass deliberately re-anchors such a
/// block off **unscaled** metrics (that pass's own doc comment says so,
/// and names that very fixture), so that fixture never exercised this
/// factor at all.
///
/// **`a:bodyPr@compatLnSpc` is deliberately NOT consulted here**, having
/// been measured and found inert. Of this corpus's 314 title
/// placeholders, 143 resolve `compatLnSpc="1"` (every one of them from
/// the master tier) and 171 resolve no `compatLnSpc` at all; the two
/// populations show the *same* PowerPoint pitch wherever no `a:lnSpc` is
/// authored — 14 single-paragraph wrapped boxes with the attribute yield
/// 14 pitch samples spanning 1.1812–1.2188em (median 1.2000), and 4
/// boxes without it yield 5 samples spanning 1.1953–1.2188em (median
/// 1.2083). And where `compatLnSpc="1"` coexists
/// with an authored `a:lnSpc` percentage, the authored value still wins
/// (the three `..._cooper_` slides above, 0.90 × 1.2em). So on this
/// corpus `compatLnSpc="1"` selects the point-size-derived 1.2em pitch
/// this engine already uses unconditionally — it changes nothing, and
/// implementing it would be a no-op dressed as a fix. The one
/// combination this corpus cannot settle is `compatLnSpc="1"` against an
/// **exact** `a:lnSpc/a:spcPts`: `poi_customGeo.pptx` slide19's title is
/// the only place the two coexist, and that title is single-line, so it
/// yields no pitch to measure.
fn first_baseline_line_spacing_pct1000(shape: &Shape, master_tx_styles: Option<&RawTree>) -> i64 {
    if let (Some(ph), Some(master)) = (shape.ph.as_ref(), master_tx_styles) {
        let ph_type = ph.ph_type.as_deref();
        if master_tx_style_lvl_node(master, ph_type, 0).is_some() {
            return match master_tx_style_spacing(master, ph_type, 0, b"lnSpc") {
                Some(PctOrPts::Pct(pct1000)) => i64::from(pct1000),
                // Rule 2: the entry exists, so the built-in never
                // applies -- an exact `a:spcPts` included.
                Some(PctOrPts::Pts(_)) | None => 100_000,
            };
        }
    }
    if is_title_placeholder(shape) {
        TITLE_LINE_SPACING_PCT1000
    } else {
        100_000
    }
}

/// A shape's own resolved vertical text offset, in EMU — added to a
/// shape's first line's own baseline (`crate::render::build_glyph_runs`'s
/// own vertical-origin pass; [`xenon_raster::backend::GlyphRunPaint::
/// line_top_offset_emu`]'s own doc comment has the exact "folded into
/// each fresh baseline, inherited by same-line continuations" rule).
///
/// `= insets.t + (insets.line_spacing_pct1000 * lineBoxAscent(font) -
/// 1em) * size`. The raster layer's own historical baseline model puts a
/// line's baseline at `(line_number) * em-size` below the shape's raw top
/// edge — em-size is the *advance* between lines, but the first
/// baseline's own distance from the text-box top is a property of the
/// font's own ascent, not of the em size. Which ascent PowerPoint
/// actually uses was determined by measurement, not assumed: the
/// `OS/2.usWinAscent`/`usWinDescent` asymmetry (the Windows rasterizer's
/// own metrics) against real PowerPoint PNG exports of this repo's own
/// corpus fixtures, not `hhea`/typo ascent, both of which measurably
/// disagree with it (Carlito's own `hhea` ascent is a full 0.20em taller
/// than its `winAscent`) — but *apportioned over the 1.2em line box
/// this engine stacks lines in* rather than taken raw, which
/// [`line_box_ascent_descent_ratios_pct1000`]'s own doc comment carries
/// the measurement and the reasoning for.
///
/// `font_bytes: None` (should-never-happen, REL-REQ-5) degrades to the
/// historical model exactly — a font whose line-box ascent happens to be
/// exactly 1em with zero top inset and 100% line spacing reproduces the
/// pre-this-function baseline bit-for-bit.
///
/// **Public specifically so `render_e2e.rs`'s own "does this test's
/// manual reconstruction reproduce the real production entry point
/// exactly" cross-checks can call the identical computation** rather than
/// re-deriving it — the same reason [`crate::fonts::carlito_face`] is
/// public and already used that way by those same tests.
#[must_use]
pub fn shape_line_top_offset_emu(
    insets: TextInsets,
    sz_centipt: i32,
    font_bytes: Option<&[u8]>,
) -> i64 {
    shape_line_top_offset_emu_with_ln_spc_reduction(insets, sz_centipt, font_bytes, None)
}

/// [`shape_line_top_offset_emu`] with the owning shape's own
/// `a:bodyPr/a:normAutofit/@lnSpcReduction` (Pct1000) taken off the line
/// spacing before the first baseline is placed -- `None` is exactly
/// [`shape_line_top_offset_emu`], so a shape with no autofit reduction
/// places its first baseline bit-for-bit where it always has.
///
/// **Autofit's reduction comes off the spacing in percentage points, and the
/// FIRST line's own box shrinks with it, not only the gaps between lines.**
/// ECMA-376 states `@lnSpcReduction` as a reduction of line spacing; this
/// engine applies it to every advance *between* lines
/// (`crate::render::reduce_by_ln_spc_reduction`) and, here, to the spacing
/// [`line_box_ascent_ratio_at_spacing_pct1000`] places the first baseline
/// by: `100% - 20%` is the 80% line, whose first baseline is that function's
/// 80% value (Calibri: `0.7200` em, against `0.9360` unreduced).
///
/// **Two readings, measured.** The first was `ascent x (1 - reduction)`,
/// which `Test_Examples/pptx/poi_customGeo.pptx` slide48's body
/// (960x720, `<a:normAutofit fontScale="62500" lnSpcReduction="20000"/>`,
/// `off.y=1905000` = 200px, default `tIns=45720` = 4.8px, ~32.8px em) put
/// 6.2px above the unreduced baseline against a measured 6px, and
/// `poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik` slide14
/// (`lnSpcReduction="10000"`) 4.1px against 5px. That reading was fitted to
/// two slides before the line-spacing rule was measured. Over all 3 383
/// ground-truth points, with the measured first-baseline rule behind both,
/// the subtractive reading is **17.18 blur better** (-31.34 against -14.16
/// for the same rule with the multiplicative reduction, 20 more slides
/// moved), and it is the reading the step between lines
/// (`reduce_by_ln_spc_reduction`) and the authored-percentage composition
/// (`120% - 20% = 100%`, `poi_customGeo` slide38) already used.
///
/// Clamped exactly as `crate::render::reduce_by_ln_spc_reduction` clamps
/// (REL-REQ-5): a pathological `> 100%` authored reduction collapses the
/// spacing, and the ascent with it, to zero, never past it, and a negative
/// reduction never lengthens the spacing.
#[must_use]
pub fn shape_line_top_offset_emu_with_ln_spc_reduction(
    insets: TextInsets,
    sz_centipt: i32,
    font_bytes: Option<&[u8]>,
    ln_spc_reduction_pct1000: Option<i32>,
) -> i64 {
    shape_line_top_offset_emu_for(
        None,
        insets,
        sz_centipt,
        font_bytes,
        ln_spc_reduction_pct1000,
    )
}

/// [`shape_line_top_offset_emu_with_ln_spc_reduction`] over an authored
/// face's own `(winAscent, winDescent)` -- `None` is exactly that
/// function, so a shape whose authored family has no measured row keeps
/// its first baseline bit-for-bit.
#[must_use]
pub fn shape_line_top_offset_emu_for(
    authored_win_pct1000: Option<(i64, i64)>,
    insets: TextInsets,
    sz_centipt: i32,
    font_bytes: Option<&[u8]>,
    ln_spc_reduction_pct1000: Option<i32>,
) -> i64 {
    let sz_emu = i64::from(sz_centipt) * 127;
    // The reduction comes off the spacing in percentage points (`.max(0)` on
    // both terms: never lengthen, never go below zero).
    let spacing_pct1000 = insets
        .line_spacing_pct1000
        .saturating_sub(i64::from(ln_spc_reduction_pct1000.unwrap_or(0).max(0)))
        .max(0);
    let ascent_minus_em = font_bytes
        .and_then(|bytes| {
            line_box_ascent_ratio_at_spacing_pct1000(authored_win_pct1000, bytes, spacing_pct1000)
        })
        .map_or(0, |asc_pct1000| {
            round_emu(
                i128::from(sz_emu) * i128::from(asc_pct1000 - 100_000),
                100_000,
            )
        });
    insets.t + ascent_minus_em
}

/// The **first baseline's distance below the top of a line box** under one
/// resolved line spacing, as Pct1000 of one em -- the first-baseline metric
/// [`shape_line_top_offset_emu`] needs. It is
/// [`first_baseline_ascent_at_spacing_pct1000`] of the face's own 100%
/// line-box ascent ([`line_box_ascent_descent_ratios_pct1000`]'s own doc
/// comment has what that box is and the measurement behind it); the rule
/// itself, and the PowerPoint measurements it comes from, are on that
/// function.
///
/// `None` exactly where [`line_box_ascent_descent_ratios_pct1000`]
/// returns `None` -- callers degrade to the historical 1em model, never
/// panic (REL-REQ-5).
///
/// `authored_win_pct1000` is the **authored** family's own
/// `(winAscent, winDescent)` where this engine has measured one
/// ([`crate::fonts::typeface_win_ascent_descent_ratios_pct1000`]);
/// `None` -- every family but a few -- reads the substitute's own bytes,
/// exactly as this function always has.
#[must_use]
pub(crate) fn line_box_ascent_ratio_at_spacing_pct1000(
    authored_win_pct1000: Option<(i64, i64)>,
    font_bytes: &[u8],
    line_spacing_pct1000: i64,
) -> Option<i64> {
    let (ascent_pct1000, _descent_pct1000) =
        line_box_ascent_descent_ratios_pct1000_for(authored_win_pct1000, font_bytes)?;
    Some(first_baseline_ascent_at_spacing_pct1000(
        ascent_pct1000,
        line_spacing_pct1000,
    ))
}

/// Where PowerPoint puts a line's baseline below the top of its line box when
/// the paragraph's line spacing is `line_spacing_pct1000` (100_000 = 100%) and
/// the face's own 100% line-box ascent is `ascent_pct1000` (`r` below), as
/// Pct1000 of one em.
///
/// **Measured against PowerPoint itself, not fitted to this engine's output.**
/// `tools/ppt-calibration/gen_line_spacing_decks.py` builds text boxes of four
/// lines at `a:spcPct` 50% to 200% in nine typefaces (Arial, Calibri, Times New
/// Roman, Courier New, Cambria, Verdana, Georgia, Tahoma, Segoe UI) and up to ten
/// sizes, exports them through PowerPoint's own COM exporter, and
/// `fit_line_spacing.py` asks, for every line, that
/// `round(Y0) + round(alpha * em + n * pitch * em)` -- the rule
/// `xenon_raster`'s baseline snap implements -- hold for ONE `alpha` and ONE
/// `pitch` per (typeface, spacing). Every (typeface, spacing) from 70% up has
/// such a pair, out of 6 936 measured lines; the pitch is **exactly `1.2 s` em** at
/// every one (ratio 1.0000 +-0.0005) and the first baseline is, with `s` the
/// spacing as a fraction and `c = max(0, 0.9 - r)` (zero for every face but
/// Courier New, `r = 0.8819`):
///
/// | spacing | first baseline, em below the box top | reading |
/// |---|---|---|
/// | `s = 100%`, authored or not | `r` | the face's own metrics; an explicit `spcPct 100000` is no different |
/// | `s > 100%` | `0.9 s - c` | the baseline a quarter of the way up the box, whatever the face |
/// | `s < 100%` | `max(0.9 s - c, r + 1.2 (s - 1))` | the face keeps its own descent until that would exceed a quarter of the box |
///
/// Arial (`r = 0.9724`): 70% `0.6300`, 80% `0.7324`, 90% `0.8524`, 100%
/// `0.9724`, 102% `0.9180`, 110% `0.9900`, 120% `1.0800`, 200% `1.8000`.
/// Calibri (`r = 0.9360`): 80% `0.7200`, 90% `0.8160`. Every one lies inside
/// the interval the measured cells allow (each is at most 0.008 em wide).
///
/// **Discontinuous at exactly 100%**: Arial is `0.9724` at 100% and `0.9180` at
/// 102%, because a spacing other than "single" leaves the face's own metrics
/// for the quarter line of the box. Tahoma and Verdana (`r = 0.9947`/`0.9927`)
/// sit at `0.9900` at 110%, *below* their own 100% baseline.
///
/// **Not measured, so not claimed**: below 70% (60% fits Calibri and Times at
/// `0.9 s`, 50% overlaps its own lines and cannot be read), a face with
/// `r < 0.9` other than Courier New, and Courier New between 100% and 106%,
/// where the data follow `r + 1.2 (s - 1)` and sit up to 0.56px above this form.
///
/// **What it replaced.** The engine scaled the ascent by the spacing, `s * r`,
/// which is exact at 100% and 0.04 to 0.11 em too low everywhere else (2.8px at
/// 24pt Arial, 120%). Two alternatives are recorded in this repo's history --
/// falling back to `s * winAscent` below a boundary, and adding the leading
/// share on top of `s * r` -- and each matched this rule on one side of it and
/// lost on the other, which is what their A/Bs saw. Measured over all 3 383
/// ground-truth points together with the line-box step
/// (`crate::render::stepped_line_pitch_emu`) and the subtractive autofit
/// reduction: **-37.76 blur**, 87 slides, 83 better.
#[must_use]
pub(crate) fn first_baseline_ascent_at_spacing_pct1000(
    ascent_pct1000: i64,
    line_spacing_pct1000: i64,
) -> i64 {
    const ONE: i64 = 100_000;
    if line_spacing_pct1000 == ONE {
        return ascent_pct1000;
    }
    let c = (90_000 - ascent_pct1000).max(0);
    let quarter_line = round_emu(
        i128::from(90_000) * i128::from(line_spacing_pct1000),
        i128::from(ONE),
    ) - c;
    if line_spacing_pct1000 > ONE {
        return quarter_line.max(0);
    }
    let keeps_descent = ascent_pct1000
        + round_emu(
            i128::from(120_000) * i128::from(line_spacing_pct1000 - ONE),
            i128::from(ONE),
        );
    quarter_line.max(keeps_descent).max(0)
}

/// `(OS/2.usWinAscent, OS/2.usWinDescent) / unitsPerEm` as Pct1000
/// (100_000 = 1.0em) — the pair [`crate::render::build_glyph_runs`]'s
/// vertical-anchor pass needs to measure a shape's own laid-out text
/// block (first line's ascent above its baseline + last line's descent
/// below its own) against the shape's own inner box before centering/
/// bottom-anchoring it ([`TextInsets::anchor`]). winAscent is the same
/// Windows-rasterizer metric [`shape_line_top_offset_emu`] already
/// measured real PowerPoint against for first-baseline placement;
/// winDescent is its OS/2 sibling, and the block-height model built from
/// their (unscaled) sum was verified the same way — on `Test_Examples/
/// pptx/poi_bug58144-headers-footers-2007.pptx` slide1's real PowerPoint
/// 960x720 export, it predicts the ctr-anchored title's ink placement
/// within 1px (predicted +44.9px shift vs measured +44) and the
/// ctr-anchored 12pt footer's within 1px (predicted ink rows ~681-692 vs
/// measured 681-691). `None` for bytes that fail to parse or carry no
/// `OS/2`/`head` table — the caller then applies no anchor shift at all
/// (REL-REQ-5: degrade to the historical top-anchored render, never a
/// half-computed shift).
///
/// Public for the same one reason [`shape_line_top_offset_emu`] is:
/// `render_e2e.rs`'s own manual-reconstruction cross-checks call the
/// identical computation rather than re-deriving it.
#[must_use]
pub fn win_ascent_descent_ratios_pct1000(font_bytes: &[u8]) -> Option<(i64, i64)> {
    use skrifa::raw::TableProvider;
    let font = skrifa::FontRef::new(font_bytes).ok()?;
    let upem = i64::from(font.head().ok()?.units_per_em());
    if upem <= 0 {
        return None;
    }
    let os2 = font.os2().ok()?;
    let win_ascent = i64::from(os2.us_win_ascent());
    let win_descent = i64::from(os2.us_win_descent());
    Some((
        round_emu(i128::from(win_ascent) * 100_000, i128::from(upem)),
        round_emu(i128::from(win_descent) * 100_000, i128::from(upem)),
    ))
}

/// [`default_line_pitch_emu`]'s own 1.2em, as the Pct1000 factor the
/// line-box ratios below renormalise onto. Deliberately the same number
/// that function derives its pitch from (`6/5`), written once here so
/// the two can never drift: a line box this engine stacks at 1.2em and
/// a baseline placed inside a box of some other height would disagree
/// about where the text sits.
const DEFAULT_LINE_PITCH_PCT1000: i64 = 120_000;

/// The **line box**'s own ascent and descent as Pct1000 of one em:
/// [`win_ascent_descent_ratios_pct1000`]'s raw pair renormalised, in
/// the font's own ascent:descent ratio, onto a box of
/// `max(`[`DEFAULT_LINE_PITCH_PCT1000`]`, A + D)`. For a face whose own
/// `A + D` already reaches 1.2em that max IS its own extent, so the
/// returned pair is the raw one unchanged.
///
/// **Why renormalised at all.** This engine stacks consecutive
/// baselines 1.2em apart, flat and not per-font
/// ([`default_line_pitch_emu`]'s own measurement), so for a face whose
/// own extent is SHORTER than that, 1.2em is the box PowerPoint is
/// working in and the raw ascent places the baseline by a fraction of a
/// box that is not the one being drawn -- the error being exactly the
/// mismatch between the two heights. Apportioning the taller box in the
/// font's own ascent:descent ratio removes that mismatch by
/// construction and leaves the metric that does the work -- the Windows
/// rasterizer's own winAscent/winDescent asymmetry, which
/// [`shape_line_top_offset_emu`]'s own doc comment records the
/// measurement for -- untouched.
///
/// **Why the max, rather than 1.2em unconditionally.** Measured, and
/// the measurement went against the simpler rule. Renormalising *every*
/// face onto a flat 1.2em box moves this corpus's 3,383 ground-truth
/// measurement points by `blur_abs` -80.07 on its 109 changed
/// Arial-themed points (86 improved, 23 worsened), -44.56 on its 33
/// Times New Roman ones (33 improved, 0 worsened) and -23.69 on its 116
/// other-font ones -- but **+51.27 on its 2,443 changed Calibri-themed
/// points** (only 289 improved, 2,154 worsened), with mean SSIM moving
/// the same way on each group. Calibri's metric-compatible Carlito has
/// `A + D = 1.22070em`, which is also Calibri's own documented
/// single-line height, so for that family PowerPoint's line box really
/// is the font's own extent and the raw ascent really is the box's --
/// shrinking it onto 1.2em moved 2,154 points the wrong way. Taking the
/// taller of the two keeps that family (and Caladea, 1.30000em)
/// byte-identical while keeping every point the apportionment fixes.
///
/// **Measured on `Test_Examples/pptx/poi_alterman_security.pptx`
/// slide 1** (960x720) against that slide's real PowerPoint COM export.
/// Its theme font is Arial, so the bundled Liberation Sans
/// (`A+D = 1.11719em`, the largest mismatch against 1.2em of any
/// bundled family) carries it. The slide holds one `anchor="ctr"` 40pt
/// `ctrTitle` wrapped to two lines and one `anchor="t"` 24pt
/// `subTitle` of three paragraphs, and both read the same way. Each
/// cell is how far DOWN that text band still has to move to sit where
/// the export puts it:
///
/// | band | raw OS/2 pair | this ratio |
/// |---|---|---|
/// | 40pt ctrTitle line 1 (ctr) | +1.24 px | -0.02 px |
/// | 40pt ctrTitle line 2 (ctr) | +1.26 px | -0.02 px |
/// | 24pt subTitle line 1 (t) | +2.18 px | +0.04 px |
/// | 24pt subTitle line 2 (t) | +2.10 px | -0.02 px |
/// | 24pt subTitle line 3 (t) | +2.02 px | -0.08 px |
/// | same slide's top bar (non-text control) | 0.00 px | 0.00 px |
/// | same slide's logo picture (non-text control) | +0.02 px | +0.02 px |
///
/// Measured by rendering the identical slide with the real installed
/// Arial (`XENON_HOST_FONTS=1`, so the glyph outlines are the export's
/// own and the only variable left is where the baseline sits) and
/// cross-correlating each band's row-ink profile against the export's
/// at 0.02px resolution -- correlations 0.998 to 0.9996 after, against
/// 1.0000 and 0.9999 for the two non-text controls, whose own 0.00 and
/// +0.02 px are what pin the method. The two shapes exercise the two
/// independent consumers (the top-anchored first baseline and the `ctr`
/// anchor pass's own block height) at two sizes, and the raw pair is
/// wrong by a *different* amount on each -- which is what distinguishes
/// this reading from a constant offset, and from the two alternatives
/// that also fit one band: putting all of the 1.2em box's leading above
/// the baseline (`winAscent + (1.2em - A - D)`) predicts +2.65px for the
/// subtitle against the +2.10 measured, and putting half above it
/// predicts +1.33px.
///
/// `None` exactly where [`win_ascent_descent_ratios_pct1000`] returns
/// `None`, plus a degenerate zero-sum pair (REL-REQ-5): callers degrade
/// to their own historical model rather than divide by zero.
#[must_use]
pub fn line_box_ascent_descent_ratios_pct1000(font_bytes: &[u8]) -> Option<(i64, i64)> {
    line_box_ascent_descent_ratios_pct1000_for(None, font_bytes)
}

/// [`line_box_ascent_descent_ratios_pct1000`] over an **authored** face's
/// own `(winAscent, winDescent)` pair when one is known, and over the
/// substitute's own bytes when it is not.
///
/// `None` is exactly [`line_box_ascent_descent_ratios_pct1000`], so a
/// family with no row in
/// [`crate::fonts::typeface_win_ascent_descent_ratios_pct1000`] places
/// its first baseline bit-for-bit where it always has. That function's
/// own doc comment carries why the authored pair is the right one and
/// which families deliberately have no row.
#[must_use]
pub fn line_box_ascent_descent_ratios_pct1000_for(
    authored_win_pct1000: Option<(i64, i64)>,
    font_bytes: &[u8],
) -> Option<(i64, i64)> {
    let (asc_pct1000, desc_pct1000) = match authored_win_pct1000 {
        Some(pair) => pair,
        None => win_ascent_descent_ratios_pct1000(font_bytes)?,
    };
    let own_extent_pct1000 = asc_pct1000.checked_add(desc_pct1000)?;
    if own_extent_pct1000 <= 0 {
        return None;
    }
    // A face whose own extent already fills (or overflows) the 1.2em
    // pitch keeps its raw pair, byte-for-byte: there is no leading to
    // apportion, and renormalising such a face onto 1.2em would SHRINK
    // its ascent. Carlito (1.22070em) and Caladea (1.30000em) take this
    // arm, which is why every Calibri- and Cambria-themed deck in the
    // corpus rendered byte-identically to before this function existed
    // (both families have since gained an authored row, which takes the
    // other arm: see `typeface_win_ascent_descent_ratios_pct1000`).
    //
    // **Removing this arm -- renormalising in BOTH directions, so the
    // rule becomes one uniform "always fit the pair onto 1.2em" -- was
    // measured over all 3 383 ground-truth points and loses badly.** It
    // moves 2 533 slides (Carlito is the unrecognized-name fallback, so
    // nearly everything), and across them costs **+44.51 blur: 2 192
    // worse against 341 better**. The wins are real and large where they
    // land -- `lo_sd_tdf114848` -1.677, `poi_customGeo_s34` -1.417, four
    // `..._Vertiefungsvortrag_elektronik` slides around -1.1 each -- and
    // the losses are small and everywhere. The reading that motivated it
    // was `..._5864_s34`, whose 40pt Lucida-authored lines sit 5px below
    // PowerPoint's: `1.0967 x 1.2/1.5366 = 0.8564em` predicts
    // PowerPoint's own first baseline there within half a pixel, which
    // is a clean story and still not grounds to change the rule for
    // every other face. Keep the branch.
    // **The authored path never takes this arm.** It exists for a face
    // this engine SELECTED, whose own extent is the box it would set its
    // own text in; an authored pair is a measurement of what PowerPoint
    // did with a font this engine does not have, and the one slide that
    // measures it says PowerPoint renormalised a 1.53662em face onto the
    // 1.2em box rather than letting it keep its own extent.
    if authored_win_pct1000.is_none() && own_extent_pct1000 >= DEFAULT_LINE_PITCH_PCT1000 {
        return Some((asc_pct1000, desc_pct1000));
    }
    let ascent = round_emu(
        i128::from(DEFAULT_LINE_PITCH_PCT1000) * i128::from(asc_pct1000),
        i128::from(own_extent_pct1000),
    );
    // The descent is the REMAINDER of the line box, never a second
    // independently-rounded share of it: the two must sum to exactly
    // the box, because the anchor pass's own block height is
    // `(n-1) * pitch + ascent + descent` and a block that is not an
    // exact whole number of line boxes would centre half a rounding
    // step off.
    Some((ascent, DEFAULT_LINE_PITCH_PCT1000 - ascent))
}

/// An exact `a:lnSpc` (`a:spcPts`, PowerPoint's "Exactly N pt") as the PERCENTAGE of the line's own 1.2 em box it is:
/// `S / (1.2 * size)`, in Pct1000 (100_000 = the natural box), for a type of `sz_centipt` hundredths of a point.
///
/// **PowerPoint treats the two forms alike.** Read from its own export of `tools/ppt-calibration/gen_line_spacing_decks.py
/// exact` -- Arial, Calibri and Times New Roman at 12, 18, 24 and 36 pt on exact lines of 10 to 50 pt, four lines a box,
/// 84 slides: the pitch is `S`, and the first baseline lies exactly where the same line box puts it as a percentage
/// ([`first_baseline_ascent_at_spacing_pct1000`] of this number, times the size). Past the type's own box that is three
/// quarters of the line -- 50, 38 and 30 pt lines put it 50, 38 and 30 px down on every face and size -- just under it the
/// face's own descent stays below the baseline (Arial 18 pt on a 20 pt line: row 21, not 20; Arial 36 pt on a 38 pt line: 40;
/// Calibri, whose descent is a fifth larger, none of that), and a very tight line goes back to three quarters. The step between
/// two paragraphs of different exact heights goes through their boxes like any two percentages (`poi_pptx2svg` slide 1: a 20 pt
/// line then a 30 pt one on 17 pt type, the baselines 68 px apart).
///
/// This replaces `S - typoDescent * size`, which fitted the eight shapes of the corpus that author an exact line height (all
/// compressed: `S` under 1.2 em, 0.33 px rms) and put an expanded one 4 px low. The percentage rule fits the same eight to
/// 0.4 px (`poi_customGeo` s24: PowerPoint 34.35 px, this 34.1; s27 31.19 and 31.5; `poi_pptx2svg` 21.10 and 20.7).
///
/// `100_000` for a size that is not there, so a degenerate run never divides by zero.
#[must_use]
pub fn exact_spacing_as_pct1000(exact_advance_emu: i64, sz_centipt: i32) -> i64 {
    let sz_emu = i64::from(sz_centipt) * 127;
    if sz_emu <= 0 {
        return 100_000;
    }
    round_emu(
        i128::from(exact_advance_emu) * 500_000,
        i128::from(sz_emu) * 6,
    )
}

/// `(shape id, resolved [`TextInsets`])` for every text-bearing shape on
/// `tree` — same traversal, group descent, and `Picture`/`GraphicFrame`
/// skipping as [`resolve_slide_run_styles`]. A shape with a `p:txBody` but
/// no `a:bodyPr` at all, or one whose `a:bodyPr` omits a given attribute,
/// resolves that side to its ECMA default rather than zero (absent means
/// "the standard margin", never "no margin").
///
/// Direct `a:bodyPr` attributes only — not resolved through the
/// placeholder/layout/master chain, the same narrow-first-slice posture
/// every other resolver in this module documents about itself. (The
/// four inset sides and the vertical anchor alike: this wrapper is
/// [`resolve_slide_text_insets_with_chain`] with both chain trees `None`,
/// kept for the callers — tests, the inherited-background tier — that
/// have no chain in hand.)
#[must_use]
pub fn resolve_slide_text_insets(tree: &ShapeTree) -> Vec<(ObjectId, TextInsets)> {
    resolve_slide_text_insets_with_chain(tree, None, None)
}

/// [`resolve_slide_text_insets`], extended with the **placeholder
/// vertical-anchor chain** ([`TextInsets::anchor`]'s own doc comment has
/// the real `poi_bug58144-headers-footers-2007.pptx` slide1 fixture bug
/// this closes): a shape whose own `a:bodyPr` authors no `@anchor` of its
/// own, and which has a `p:ph` link, resolves it through the matching
/// **layout**, then **master**, placeholder shape's own `a:bodyPr@anchor`
/// — the identical attribute-level "skip a level with nothing to say"
/// walk ([`xenon_layout::placeholder::resolve_placeholder_property`])
/// the text-color tier ([`placeholder_lst_style_color`]) already rides: a
/// matched placeholder whose `a:bodyPr` exists but carries no `@anchor`
/// (the fixture's own layout `ctrTitle`, authored as a bare
/// `<a:bodyPr/>`) is "absent at this level", falling through to the
/// master's own `anchor="ctr"`, never stopping the walk early. The four
/// inset sides deliberately stay direct-only (unchanged) — no fixture
/// evidences a chain-inherited inset yet, and fabricating that tier
/// untested would be scope creep, not fidelity. Either tree `None` skips
/// that level's lookup, so `(tree, None, None)` degrades to exactly the
/// direct-only behavior.
#[must_use]
pub fn resolve_slide_text_insets_with_chain(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
) -> Vec<(ObjectId, TextInsets)> {
    resolve_slide_text_insets_with_chain_and_master_tx_styles(
        tree,
        layout_tree,
        master_shape_tree,
        None,
    )
}

/// [`resolve_slide_text_insets_with_chain`], extended with the master
/// part's own **`p:txStyles` line-spacing tier** for
/// [`TextInsets::line_spacing_pct1000`] — the factor the first baseline's
/// own ascent ([`shape_line_top_offset_emu`]) and the default per-line
/// pitch (`crate::render`'s `scaled_default_line_pitch_emu`) are both
/// scaled by.
///
/// See [`first_baseline_line_spacing_pct1000`]'s own doc comment for the
/// resolution order and the real-export measurements behind it.
/// `master_tx_styles: None` degrades to exactly the previous behavior
/// (PowerPoint's built-in 85% for a title placeholder, 100% for
/// everything else), so the three-argument wrapper above is unchanged.
#[must_use]
pub fn resolve_slide_text_insets_with_chain_and_master_tx_styles(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tx_styles: Option<&RawTree>,
) -> Vec<(ObjectId, TextInsets)> {
    let mut out = Vec::new();
    collect_text_insets(
        &tree.shapes,
        layout_tree,
        master_shape_tree,
        master_tx_styles,
        &mut out,
    );
    out
}

fn collect_text_insets(
    nodes: &[ShapeNode],
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tx_styles: Option<&RawTree>,
    out: &mut Vec<(ObjectId, TextInsets)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                let Some(body) = s.body.as_ref() else {
                    continue;
                };
                let line_spacing_pct1000 = first_baseline_line_spacing_pct1000(s, master_tx_styles);
                let d = TextInsets::default();
                let mut insets = body.body_pr.as_ref().map_or(d, |bp| TextInsets {
                    l: bp.inset_l.unwrap_or(d.l),
                    t: bp.inset_t.unwrap_or(d.t),
                    r: bp.inset_r.unwrap_or(d.r),
                    b: bp.inset_b.unwrap_or(d.b),
                    line_spacing_pct1000: 100_000,
                    anchor: AnchorKind::Top,
                    // Direct authoring only -- see the field's own doc
                    // comment for why this one does NOT walk the
                    // placeholder chain the way `anchor` below does.
                    wrap_none: bp.wrap == Some(WrapKind::None),
                    // Direct authoring only too -- see the field's own
                    // doc comment for the coupling that keeps it off
                    // the placeholder chain.
                    anchor_ctr: bp.anchor_ctr == Some(true),
                    // Overwritten unconditionally just below, like
                    // `line_spacing_pct1000`: it comes from `p:spPr`,
                    // not from `a:bodyPr`, so it has no business being
                    // decided inside this `a:bodyPr` closure (which a
                    // body with no `a:bodyPr` at all never even runs).
                    preset_rect: PresetTextRect::BoundingBox,
                });
                insets.line_spacing_pct1000 = line_spacing_pct1000;
                // The shape's own `a:prstGeom` text rectangle
                // (`TextInsets::preset_rect`'s own doc comment has the
                // account): read straight off `p:spPr`'s own bag, with
                // no chain walk -- a shape's geometry is its own.
                insets.preset_rect = s
                    .sp_pr
                    .as_ref()
                    .map_or(PresetTextRect::BoundingBox, |sp_pr| {
                        crate::shape_kind::prst_geom_text_rect(&sp_pr.unknown)
                    });
                // **The four insets resolve on the placeholder chain**,
                // for exactly the reason `@anchor` just below does: a
                // placeholder's `a:bodyPr` inherits attribute by
                // attribute from the layout's shape of the same type and
                // then the master's, and only an attribute no tier
                // authors reaches ECMA's own default.
                //
                // Reading the shape's own `a:bodyPr` alone, as this did,
                // turns "the master set this to zero and the slide said
                // nothing" into "nobody set it, so use 91440" -- and
                // zeroed insets on a title placeholder are a standard
                // PowerPoint template idiom, not an exotic one.
                // `Test_Examples/pptx/poi_KEY02.pptx` is the measured
                // case: its master's title placeholder authors
                // `lIns="0" tIns="0" rIns="0" bIns="0"`, its layout's
                // `ctrTitle` authors an `a:bodyPr` carrying only
                // `<a:noAutofit/>`, and its slide authors a bare
                // `<a:bodyPr/>`. PowerPoint's own export starts that
                // title's ink at x 56 of 1280 and this engine started it
                // at x 66 -- 10px, which is [`DEFAULT_INSET_L_EMU`]
                // (91440 EMU = 9.6px) applied where the file said zero.
                //
                // `fn` pointers rather than one generic helper because
                // each side picks a different field off the same
                // `BodyPr`, and `resolve_placeholder_property` is
                // generic over its own closure.
                let chain_inset = |pick: fn(&BodyPr) -> Option<i64>| -> Option<i64> {
                    s.ph.as_ref().and_then(|ph| {
                        xenon_layout::placeholder::resolve_placeholder_property(
                            ph,
                            layout_tree,
                            master_shape_tree,
                            |candidate| pick(candidate.body.as_ref()?.body_pr.as_ref()?),
                        )
                        .map(|(value, _level)| value)
                    })
                };
                let own_inset = |pick: fn(&BodyPr) -> Option<i64>| -> Option<i64> {
                    body.body_pr.as_ref().and_then(|bp| pick(bp))
                };
                insets.l = own_inset(|bp| bp.inset_l)
                    .or_else(|| chain_inset(|bp| bp.inset_l))
                    .unwrap_or(d.l);
                insets.t = own_inset(|bp| bp.inset_t)
                    .or_else(|| chain_inset(|bp| bp.inset_t))
                    .unwrap_or(d.t);
                insets.r = own_inset(|bp| bp.inset_r)
                    .or_else(|| chain_inset(|bp| bp.inset_r))
                    .unwrap_or(d.r);
                insets.b = own_inset(|bp| bp.inset_b)
                    .or_else(|| chain_inset(|bp| bp.inset_b))
                    .unwrap_or(d.b);
                // Own direct `@anchor` first (direct always wins), then
                // the placeholder chain, then ECMA's own `t` terminal
                // default -- see `resolve_slide_text_insets_with_chain`'s
                // doc comment.
                insets.anchor = body
                    .body_pr
                    .as_ref()
                    .and_then(|bp| bp.anchor)
                    .or_else(|| {
                        s.ph.as_ref().and_then(|ph| {
                            xenon_layout::placeholder::resolve_placeholder_property(
                                ph,
                                layout_tree,
                                master_shape_tree,
                                |candidate| candidate.body.as_ref()?.body_pr.as_ref()?.anchor,
                            )
                            .map(|(anchor, _level)| anchor)
                        })
                    })
                    .unwrap_or(AnchorKind::Top);
                out.push((s.id, insets));
            }
            ShapeNode::Group(g) => {
                collect_text_insets(
                    &g.children,
                    layout_tree,
                    master_shape_tree,
                    master_tx_styles,
                    out,
                );
            }
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// One paragraph's own resolved `a:pPr@algn` (SPEC-01 §16 `a:pPr` table,
/// `xenon_model::tree::AlignKind`) — **paragraph** scope, unlike
/// [`ResolvedRunStyle`]/[`ResolvedTextRun`], which are per-run: alignment
/// is authored once per paragraph, not per run, so this joins on
/// `(shape_id, paragraph_index)` only, one level coarser than every other
/// resolved-style type in this module.
///
/// **Direct `a:pPr` attribute only, terminal-default collapsed** — the
/// same "narrow-first-slice, chain resolution is a later ticket" posture
/// [`ResolvedRunStyle`]'s own doc comment already takes: no `p:lstStyle`/
/// placeholder/master `a:defPPr`/`lvlNpPr` chain is walked here. Absent
/// `a:pPr`, or an absent/unparseable `@algn`, collapses to
/// [`AlignKind::Left`] — `spec01.tex`'s own `a:pPr` table row states
/// `@algn`'s terminal default explicitly as `"l (chain)"`, and this is
/// also byte-identical to every paragraph's behavior before this type
/// existed (every line always painted from the shape's own left edge),
/// so a deck with no authored `@algn` anywhere renders unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedParagraphAlign {
    /// The owning shape's identity — same identity space as
    /// [`ResolvedTextRun::shape_id`].
    pub shape_id: ObjectId,
    /// Same "real document index" posture as
    /// [`ResolvedTextRun::paragraph_index`] — **every** paragraph gets an
    /// entry here (unlike [`ResolvedTextRun`], which skips a paragraph
    /// with no runs of its own): alignment is a property of the
    /// paragraph itself, not of any run inside it, so there is no "empty
    /// paragraph, nothing to resolve" case the way there is for run
    /// text/style.
    pub paragraph_index: u32,
    /// This paragraph's own resolved `@algn`, already collapsed from
    /// `Option<AlignKind>` to a concrete value (see this type's own doc
    /// comment for the collapse rule).
    pub align: AlignKind,
    /// This paragraph's own `a:pPr@marL` in EMU — its **left indent from
    /// the shape's own left text inset** (ECMA-376 §21.1.2.2.7). `0` when
    /// unauthored, which is also ECMA's own default.
    ///
    /// **Why a margin lives on a type named `…Align`**: `@algn`, `@marL`
    /// and `@marR` are not three independent outputs — they are three
    /// inputs to the *same single* computation,
    /// [`crate::render::GlyphRunPaint::line_start_offset_emu`], performed
    /// in one place ([`crate::render`]'s own `apply_paragraph_alignment`).
    /// `@marL`/`@marR` inset the content box that `@algn` then centers or
    /// right-aligns *within*, so resolving them apart from alignment would
    /// mean two lookups feeding one arithmetic site. The type name is kept
    /// for API stability; read it as "this paragraph's resolved horizontal
    /// placement".
    ///
    /// **Scope — direct `a:pPr@marL` only, for now.** Unlike this type's
    /// own `align` (which walks the full `a:lstStyle` → placeholder →
    /// master `p:txStyles` → `p:defaultTextStyle` chain), the margin is
    /// read *only* off the paragraph's own `a:pPr`. A deck that authors
    /// `marL` solely on a layout/master `a:lvlNpPr` is therefore unchanged
    /// by this tier — deliberately a narrow first slice, recorded rather
    /// than silently implied, the same posture every other property
    /// category in this module took on its first landing.
    pub margin_l_emu: i64,
    /// This paragraph's own `a:pPr@marR` in EMU — [`Self::margin_l_emu`]'s
    /// right-hand sibling, narrowing the same content box from the other
    /// side. Resolved together with it (one authored concept: the
    /// paragraph's own horizontal content box) so the box can never come
    /// out asymmetric, which would be a worse render than honoring
    /// neither. Resolved through the same chain.
    pub margin_r_emu: i64,
    /// This paragraph's own `a:pPr@indent` in EMU — the **first line's**
    /// extra offset relative to [`Self::margin_l_emu`] (ECMA-376
    /// §21.1.2.2.7). Negative is the overwhelmingly common case: a
    /// *hanging* indent, where the first line (which is where a bullet
    /// goes) starts `indent` EMU to the LEFT of the paragraph's own left
    /// margin, and the wrapped continuation lines start at `marL`.
    ///
    /// Consumed by [`crate::render`]'s own bullet pass to place the
    /// bullet mark at `marL + indent`, which is exactly where PowerPoint
    /// puts it. Real fixture, measured to the pixel on
    /// `Test_Examples/pptx/poi_60810.pptx` slide1 (960x540, 9525 EMU/px,
    /// body placeholder at `off.x=534391` with the default `lIns=91440`):
    /// its master `p:bodyStyle` authors `lvl1pPr marL="342900"
    /// indent="-342900"` and `lvl2pPr marL="742950" indent="-285750"`, so
    /// level-0 bullets belong at `marL+indent = 0` (65.7px) and level-1
    /// bullets at `457200` (113.7px). The real PowerPoint export puts
    /// them at 67px and 114px respectively.
    pub indent_emu: i64,
    /// This paragraph's resolved `a:pPr@rtl`: `true` for a right-to-left
    /// paragraph, whose start edge is the RIGHT one. PowerPoint **mirrors**
    /// such a paragraph's horizontal geometry: [`Self::margin_l_emu`] insets
    /// the text from the right, the hanging bullet sits to the right of the
    /// text, [`Self::margin_r_emu`] insets it from the left -- and
    /// [`Self::align`] stays physical (`r` is the right edge, whichever way
    /// the text reads). Measured on the two corpus fixtures that carry it,
    /// `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` (the flag comes
    /// from the master's `p:bodyStyle`, so it is resolved through the same
    /// tiers as the margins) and `lo_sd_rightToLeftParagraph.pptx` (direct).
    /// Only the numeric `1`/`0` forms are read through the style tiers (the
    /// shared attribute reader parses an integer); PowerPoint and
    /// LibreOffice both write `1`.
    pub rtl: bool,
    /// Where this paragraph's literal Tabs stop ([`ParagraphTabs`]): `defTabSz` through the same tiers as the margins, `a:tabLst` from the paragraph's
    /// own `a:pPr`.
    pub tabs: ParagraphTabs,
}

/// The most custom tab stops one paragraph's [`ParagraphTabs`] keeps (PowerPoint's ruler allows 32; the widest list in the corpus has three).
pub const MAX_TAB_STOPS: usize = 8;

/// One inch in EMU: PowerPoint's default tab interval (`a:pPr@defTabSz` when nothing authors it).
pub const DEFAULT_TAB_SIZE_EMU: i64 = 914_400;

/// Where one paragraph's literal Tabs stop -- measured on PowerPoint's own lab (`tools/ppt-calibration/gen_tab_decks.py` + `report_tabs.py`, 28 cases):
///
/// * the **default stops** are every `defTabSz` (`default_emu`) from the TEXT ORIGIN -- the text body's left inset edge, not `marL` -- and exist only
///   PAST the paragraph's last custom stop: a paragraph with `<a:tab pos="180pt"/>` has no stop at 72 pt, a second Tab goes to the next default stop after
///   180 pt (216), not to 180 + 72;
/// * a Tab goes to the NEXT stop strictly past the pen: a pen standing exactly on a stop (`marL` 72 pt, a leading Tab) goes to the one after it (144);
/// * the hanging indent's `marL` is a left stop while the pen is still short of it (`marL="108pt" indent="-36pt"`, `Q:<Tab>` lands on 108);
/// * a custom stop's alignment (`l`, `r`, `ctr`) places the text after the Tab against the stop (its right edge, its centre).
///
/// `Copy` so the type rides [`ResolvedParagraphAlign`] unchanged: a fixed array of [`MAX_TAB_STOPS`], the first `count` valid, ascending by position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParagraphTabs {
    /// `a:pPr@defTabSz`, resolved through the same tiers as the margins; [`DEFAULT_TAB_SIZE_EMU`] when nothing authors it (or it is not positive).
    pub default_emu: i64,
    /// `a:pPr/a:tabLst`: the custom stops `(pos, alignment)` from the text origin, ascending; only the first [`Self::count`] are valid.
    pub stops: [(i64, TabAlignKind); MAX_TAB_STOPS],
    /// How many of [`Self::stops`] are valid.
    pub count: u8,
}

impl ParagraphTabs {
    /// No custom stop, the one-inch default interval: what a paragraph that authors nothing about tabs has.
    pub const DEFAULT: Self = Self {
        default_emu: DEFAULT_TAB_SIZE_EMU,
        stops: [(0, TabAlignKind::Left); MAX_TAB_STOPS],
        count: 0,
    };

    /// The valid custom stops.
    #[must_use]
    pub fn custom(&self) -> &[(i64, TabAlignKind)] {
        &self.stops[..usize::from(self.count).min(MAX_TAB_STOPS)]
    }

    /// The stop a Tab reaches from `pen_emu` (measured from the text origin): the smallest stop STRICTLY past the pen among the custom stops, the
    /// hanging indent's `mar_l_emu` (a left stop) and the default stops past the last custom one. `None` only for a pen so far out that no stop is
    /// representable (REL-REQ-5: never a panic).
    #[must_use]
    pub fn next_stop(&self, pen_emu: i64, mar_l_emu: i64) -> Option<(i64, TabAlignKind)> {
        let mut best: Option<(i64, TabAlignKind)> = None;
        let mut consider = |pos: i64, align: TabAlignKind| {
            if pos > pen_emu && best.map_or(true, |(b, _)| pos < b) {
                best = Some((pos, align));
            }
        };
        for &(pos, align) in self.custom() {
            consider(pos, align);
        }
        consider(mar_l_emu, TabAlignKind::Left);
        if self.default_emu > 0 {
            let floor = self
                .custom()
                .iter()
                .map(|&(pos, _)| pos)
                .fold(pen_emu, i64::max);
            if let Some(next) = floor
                .div_euclid(self.default_emu)
                .checked_add(1)
                .and_then(|k| k.checked_mul(self.default_emu))
            {
                consider(next, TabAlignKind::Left);
            }
        }
        best
    }
}

impl Default for ParagraphTabs {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One paragraph's own `a:pPr/a:tabLst`, as [`ParagraphTabs`] keeps it: the first [`MAX_TAB_STOPS`] stops with a non-negative position, sorted, and
/// `default_emu` as given (callers pass the resolved `defTabSz`).
fn paragraph_tabs(para: &Paragraph, default_emu: i64) -> ParagraphTabs {
    let mut tabs = ParagraphTabs::DEFAULT;
    if default_emu > 0 {
        tabs.default_emu = default_emu;
    }
    let mut stops: Vec<(i64, TabAlignKind)> = para
        .props
        .as_ref()
        .and_then(|p| p.tab_lst.as_ref())
        .map(|list| {
            list.stops
                .iter()
                .filter(|stop| stop.pos >= 0)
                .map(|stop| (stop.pos, stop.algn.unwrap_or(TabAlignKind::Left)))
                .collect()
        })
        .unwrap_or_default();
    stops.sort_by_key(|&(pos, _)| pos);
    for (slot, stop) in tabs.stops.iter_mut().zip(stops.iter()) {
        *slot = *stop;
    }
    tabs.count = u8::try_from(stops.len().min(MAX_TAB_STOPS)).unwrap_or(0);
    tabs
}

/// Resolve every shape's own every-paragraph `a:pPr@algn` — see
/// [`ResolvedParagraphAlign`]'s own doc comment for the exact scope. Same
/// shape traversal (recurses into groups, skips `Picture`/`GraphicFrame`)
/// as [`resolve_slide_run_styles`], but one entry **per paragraph**, not
/// per run — including paragraphs with no runs at all, since alignment is
/// resolved independently of whether a paragraph has any text.
#[must_use]
pub fn resolve_slide_paragraph_aligns(tree: &ShapeTree) -> Vec<ResolvedParagraphAlign> {
    let mut out = Vec::new();
    collect_paragraph_aligns(&tree.shapes, &mut out);
    out
}

fn collect_paragraph_aligns(nodes: &[ShapeNode], out: &mut Vec<ResolvedParagraphAlign>) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                out.extend(resolve_shape_paragraph_aligns(s));
            }
            ShapeNode::Group(g) => collect_paragraph_aligns(&g.children, out),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

fn resolve_shape_paragraph_aligns(shape: &Shape) -> Vec<ResolvedParagraphAlign> {
    let Some(body) = shape.body.as_ref() else {
        return Vec::new();
    };
    body.paragraphs
        .iter()
        .enumerate()
        .filter_map(|(pi, para)| {
            // Same `u32::try_from`-not-`as` REL-REQ-5 discipline every
            // other index conversion in this module follows: a paragraph
            // index that doesn't fit `u32` contributes no entry at all,
            // never a wrapped/truncated one.
            let paragraph_index = u32::try_from(pi).ok()?;
            let align = para
                .props
                .as_ref()
                .and_then(|p| p.align)
                .unwrap_or(AlignKind::Left);
            let (margin_l_emu, margin_r_emu, indent_emu) = para_margins_emu(para);
            Some(ResolvedParagraphAlign {
                shape_id: shape.id,
                paragraph_index,
                align,
                margin_l_emu,
                margin_r_emu,
                indent_emu,
                rtl: para.props.as_ref().and_then(|p| p.rtl).unwrap_or(false),
                tabs: paragraph_tabs(
                    para,
                    para.props.as_ref().and_then(|p| p.def_tab_sz).unwrap_or(0),
                ),
            })
        })
        .collect()
}

/// One paragraph's own direct `a:pPr@marL`/`@marR` in EMU, defaulting to
/// ECMA's own `0` when unauthored -- see
/// [`ResolvedParagraphAlign::margin_l_emu`]'s own doc comment for the
/// scope (direct only) and for why the pair resolves as one unit. Shared
/// by [`resolve_shape_paragraph_aligns`] and its `_with_chain` sibling so
/// the two entry points can never disagree on the margin.
fn para_margins_emu(para: &Paragraph) -> (i64, i64, i64) {
    para.props.as_ref().map_or((0, 0, 0), |p| {
        (
            p.margin_l.unwrap_or(0),
            p.margin_r.unwrap_or(0),
            p.indent.unwrap_or(0),
        )
    })
}

/// [`resolve_slide_paragraph_aligns`], extended with the full paragraph-
/// alignment inheritance chain, closest-wins: the paragraph's own direct
/// `a:pPr@algn`, else the owning shape's own `p:txBody/a:lstStyle`
/// level entry's `@algn` ([`lst_style_lvl_algn`]), else — for a
/// placeholder shape — the matching **layout**, then **master**,
/// placeholder shape's own `a:lstStyle` level entry's `@algn` (the
/// identical [`xenon_layout::placeholder::resolve_placeholder_property`]
/// walk the text-color tier already rides, with the same attribute-level
/// fallthrough: a matched level entry with no `@algn` of its own is
/// absent at that level, not a chain-stopper), else the master
/// `p:txStyles` tier ([`master_tx_style_algn`] — the tier this function
/// originally shipped with, for `Test_Examples/pptx/
/// poi_2411-Performance_Up.pptx` slide13's own centered title), else the
/// presentation-level `p:defaultTextStyle` tier
/// ([`default_text_style_algn`] — ECMA-376's actual terminal fallback,
/// consulted for EVERY shape, placeholder or not, unlike every tier
/// above it), else [`AlignKind::Left`].
///
/// **The real fixture bug the placeholder tiers close**
/// (`Test_Examples/pptx/poi_bug58144-headers-footers-2007.pptx` slide1,
/// pixel-verified against its real PowerPoint 960x720 export): its
/// `subTitle` placeholder's centered alignment is authored ONLY on the
/// slideLayout's own matching placeholder (`<a:lvl1pPr marL="0"
/// indent="0" algn="ctr">`) — no `p:txStyles` tier can ever see it, and
/// the master's `bodyStyle` has no `algn` at all, so the previous
/// master-tier-only chain painted it hard left (measured ink start x=66
/// vs real PowerPoint's centered x=132). Its `ftr` placeholder pins the
/// fallthrough half: the layout's own matching `ftr` authors a real but
/// alignment-silent `<a:lvl1pPr><a:defRPr/></a:lvl1pPr>`, which must fall
/// through to the MASTER `ftr` placeholder's own `algn="ctr"` (measured
/// centered ink start x=443) rather than stopping the walk — while the
/// `p:txStyles` `otherStyle` tier below would have said `algn="l"`,
/// proving the placeholder tier must sit ABOVE `p:txStyles`, not below.
///
/// **The real fixture bug the `defaultTextStyle` tier closes**
/// ([`default_text_style_algn`]'s own doc comment has the full pixel
/// evidence): `poi_45541_Footer.pptx` slide1's two non-placeholder text
/// boxes author no `algn` anywhere in their own chain, yet both are
/// `a:xfrm`-centered on the slide and real PowerPoint renders both
/// centered — matching only the presentation's own `p:defaultTextStyle`,
/// a tier no non-placeholder shape could reach before this one (every
/// tier above it is placeholder-gated).
///
/// Every `None` argument skips exactly that tier's lookup, so
/// `(tree, None, None, None, None)` degrades to
/// [`resolve_slide_paragraph_aligns`] plus the own-`a:lstStyle` tier
/// (which needs no chain input at all — it reads the shape's own body).
#[must_use]
pub fn resolve_slide_paragraph_aligns_with_chain(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
) -> Vec<ResolvedParagraphAlign> {
    let mut out = Vec::new();
    collect_paragraph_aligns_with_chain(
        &tree.shapes,
        layout_tree,
        master_shape_tree,
        master_tree,
        presentation_tree,
        &mut out,
    );
    out
}

fn collect_paragraph_aligns_with_chain(
    nodes: &[ShapeNode],
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
    out: &mut Vec<ResolvedParagraphAlign>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                out.extend(resolve_shape_paragraph_aligns_with_chain(
                    s,
                    layout_tree,
                    master_shape_tree,
                    master_tree,
                    presentation_tree,
                ));
            }
            ShapeNode::Group(g) => {
                collect_paragraph_aligns_with_chain(
                    &g.children,
                    layout_tree,
                    master_shape_tree,
                    master_tree,
                    presentation_tree,
                    out,
                );
            }
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

fn resolve_shape_paragraph_aligns_with_chain(
    shape: &Shape,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
) -> Vec<ResolvedParagraphAlign> {
    let Some(body) = shape.body.as_ref() else {
        return Vec::new();
    };
    body.paragraphs
        .iter()
        .enumerate()
        .filter_map(|(pi, para)| {
            let paragraph_index = u32::try_from(pi).ok()?;
            // Same "level can legitimately differ paragraph-to-paragraph
            // within one shape" reasoning `resolve_shape_text_runs`'s own
            // `placeholder_sz_centipt` doc comment gives for computing
            // this per-paragraph rather than once per shape.
            let level = para.props.as_ref().and_then(|p| p.level).unwrap_or(0);
            let align =
                para.props
                    .as_ref()
                    .and_then(|p| p.align)
                    .or_else(|| lst_style_lvl_algn(&body.unknown, level))
                    .or_else(|| {
                        shape.ph.as_ref().and_then(|ph| {
                            xenon_layout::placeholder::resolve_placeholder_property(
                                ph,
                                layout_tree,
                                master_shape_tree,
                                |candidate| {
                                    lst_style_lvl_algn(&candidate.body.as_ref()?.unknown, level)
                                },
                            )
                            .map(|(algn, _level)| algn)
                        })
                    })
                    .or_else(|| {
                        shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                            master_tx_style_algn(mt, ph.ph_type.as_deref(), level)
                        })
                    })
                    // ECMA's actual terminal fallback, tried for EVERY
                    // shape (placeholder or not) -- see
                    // `default_text_style_algn`'s own doc comment for the
                    // real non-placeholder fixture bug this closes.
                    .or_else(|| presentation_tree.and_then(|pt| default_text_style_algn(pt, level)))
                    .unwrap_or(AlignKind::Left);
            // `@marL`/`@marR`/`@indent` walk the **same five tiers** as
            // `align` just above, closest-wins: the paragraph's own
            // `a:pPr`, then this shape's own `a:lstStyle/a:lvlNpPr`, then
            // the matching layout/master placeholder shape's own
            // `a:lstStyle`, then the master `p:txStyles` entry for this
            // placeholder type, then -- for a NON-placeholder only --
            // `p:defaultTextStyle`. Each attribute
            // falls through independently (an `a:lvlNpPr` that exists but
            // says nothing about `@marL` must not pin it) -- see
            // [`lst_style_lvl_attr_emu`]. They resolve one-by-one rather
            // than as a unit because a real `a:lvlNpPr` routinely authors
            // `marL`+`indent` and no `marR`, and treating the missing one
            // as "stop the walk" would zero a margin an outer tier does
            // define.
            let resolve_attr_emu = |attr: &str, attr_bytes: &[u8], direct: Option<i64>| {
                direct
                    .or_else(|| lst_style_lvl_attr_emu(&body.unknown, level, attr))
                    .or_else(|| {
                        shape.ph.as_ref().and_then(|ph| {
                            xenon_layout::placeholder::resolve_placeholder_property(
                                ph,
                                layout_tree,
                                master_shape_tree,
                                |candidate| {
                                    lst_style_lvl_attr_emu(
                                        &candidate.body.as_ref()?.unknown,
                                        level,
                                        attr,
                                    )
                                },
                            )
                            .map(|(v, _level)| v)
                        })
                    })
                    .or_else(|| {
                        shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                            master_tx_style_attr_emu(mt, ph.ph_type.as_deref(), level, attr_bytes)
                        })
                    })
                    // **A placeholder's margin chain ends at the master's text
                    // style; `p:defaultTextStyle` is a non-placeholder's**, the
                    // gate `@b`, `@i` and `@kern` already carry. Measured on
                    // `poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx` slides
                    // 13-16: a title placeholder of `lvl="1"` paragraphs, centred by
                    // the master's `p:titleStyle` whose `lvl2pPr` authors no
                    // `marL`, under a `p:defaultTextStyle` `lvl2pPr marL="457200"`.
                    // The export centres each of the three title lines on the
                    // shape's centre (585, 585 and 587.5 px against 587.7); the
                    // default text style's 48 px margin put them 24 px right.
                    .or_else(|| {
                        presentation_tree
                            .filter(|_| shape.ph.is_none())
                            .and_then(|pt| default_text_style_attr_emu(pt, level, attr_bytes))
                    })
                    // **With no `p:defaultTextStyle` at all, PowerPoint's own built-in one
                    // indents a text box's level N by N x 457200 EMU** (36 pt a level, with
                    // or without a bullet); a style that exists and does not define the
                    // level leaves it at nothing, as the tier above says. `poi_ececapstone-
                    // spring2012.pptx` (a LibreOffice export: plain text boxes, no style
                    // anywhere): its `lvl="1"` sub-points stood 36 pt left of the export's.
                    .or_else(|| {
                        (attr == "marL" && shape.ph.is_none())
                            .then_some(presentation_tree)
                            .flatten()
                            .filter(|pt| !presentation_has_default_text_style(pt))
                            .map(|_| BUILTIN_LEVEL_MARGIN_EMU * i64::from(level))
                    })
                    .unwrap_or(0)
            };
            let direct = para.props.as_ref();
            let margin_l_emu = resolve_attr_emu("marL", b"marL", direct.and_then(|p| p.margin_l));
            let margin_r_emu = resolve_attr_emu("marR", b"marR", direct.and_then(|p| p.margin_r));
            let indent_emu = resolve_attr_emu("indent", b"indent", direct.and_then(|p| p.indent));
            // `@rtl` rides the same five tiers (a boolean read as `1`/`0`
            // through the integer reader): `GeomLec1` authors it solely on
            // the master's `p:bodyStyle` levels.
            let rtl =
                resolve_attr_emu("rtl", b"rtl", direct.and_then(|p| p.rtl.map(i64::from))) != 0;
            // `@defTabSz` rides the same tiers (an unauthored one resolves to `0`, which [`paragraph_tabs`] reads as the one-inch default).
            let def_tab_emu =
                resolve_attr_emu("defTabSz", b"defTabSz", direct.and_then(|p| p.def_tab_sz));
            Some(ResolvedParagraphAlign {
                shape_id: shape.id,
                paragraph_index,
                align,
                margin_l_emu,
                margin_r_emu,
                indent_emu,
                rtl,
                tabs: paragraph_tabs(para, def_tab_emu),
            })
        })
        .collect()
}

/// One paragraph's own resolved `a:pPr/a:lnSpc`/`a:spcBef`/`a:spcAft` —
/// raw [`PctOrPts`], unconverted, since converting `Pct` to EMU needs a
/// line-height reference (this paragraph's own resolved run size) that
/// only [`crate::render::build_glyph_runs`] has in hand at the point it
/// actually lays out lines; this resolver's own job is purely "what does
/// the paragraph itself author", the same division of labor
/// [`resolve_slide_paragraph_aligns`] already has (`AlignKind` resolved
/// here, the shape-width-relative offset computed downstream).
///
/// **A real, measured gap this closes**: paragraph spacing was lifted
/// into [`xenon_model::tree::ParaProps::space_before`]/`space_after`
/// since the P0 lift but never read by anything — every paragraph packed
/// directly against its neighbor. Against a real PowerPoint PNG export of
/// a real multi-paragraph fixture (`Test_Examples/pptx/poi_pptx2svg.
/// pptx` slide1), that error compounds down the shape: by the third
/// paragraph, Xenon's own unspaced text visibly overlapped the next
/// paragraph's own first line, a much larger error than any single-line
/// metric mismatch. `line_spacing` (`a:lnSpc`, added alongside) closes
/// the sibling gap *within* one paragraph's own wrapped lines — the same
/// fixture's "Being the highest level of formatting..." paragraph (which
/// wraps across three lines) authors an explicit `a:lnSpc/a:spcPts
/// val="3000"` (an exact 30pt line height) that, before this field was
/// read, was silently ignored in favor of the flat one-em-per-line
/// default, visibly tighter than the real PowerPoint export.
#[derive(Debug, Clone, Copy)]
pub struct ResolvedParagraphSpacing {
    /// The owning shape's identity.
    pub shape_id: ObjectId,
    /// Same "real document index, every paragraph gets an entry" posture
    /// as [`ResolvedParagraphAlign::paragraph_index`].
    pub paragraph_index: u32,
    /// `a:lnSpc`'s own resolved value — governs this paragraph's own
    /// baseline-to-baseline line advance (its first line's included, when
    /// the paragraph is not the shape's own first — see
    /// [`crate::render::build_glyph_runs`]'s vertical-origin pass),
    /// distinct from [`Self::space_before`]/[`Self::space_after`]
    /// (spacing *between* paragraphs). `None` when authored nowhere,
    /// meaning the engine's measured default pitch applies
    /// ([`default_line_pitch_emu`], 1.2em of each line's own size — never
    /// fabricated into this field itself, same absence posture as every
    /// other field here).
    pub line_spacing: Option<PctOrPts>,
    /// `a:spcBef`'s own resolved value, `None` when authored nowhere
    /// (never fabricated — a genuinely absent `a:spcBef` contributes no
    /// gap, not ECMA's own unrelated line-spacing default).
    pub space_before: Option<PctOrPts>,
    /// `a:spcAft`'s own resolved value, same absence posture as
    /// [`Self::space_before`].
    pub space_after: Option<PctOrPts>,
    /// The effective text size, in centipoints, of a **run-less**
    /// paragraph -- `Some` exactly when this paragraph has no runs at all
    /// (`None` for every paragraph that has even one run, including an
    /// empty-text `a:br` run). A run-less paragraph contributes no
    /// [`ResolvedTextRun`] (that type's own `paragraph_index` doc comment
    /// states the deliberate skip), yet real PowerPoint still gives it a
    /// full blank line's worth of vertical advance, sized by its own
    /// `a:endParaRPr@sz` -- measured on `Test_Examples/pptx/
    /// poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide1's
    /// "TextBox 7", whose run-less spacer paragraph (`a:endParaRPr
    /// sz="2800"`) occupies a real ~1.2 x 28pt step in the PowerPoint
    /// export between the italic title block and the "Ronald F. Ferguson"
    /// line; dropping it entirely was one of three compounding defects
    /// that painted that name block ~128px too high. Resolved from the
    /// paragraph's own bag-preserved `a:endParaRPr@sz` (`a:endParaRPr` is
    /// not in the typed P0 subset -- [`xenon_model::tree::Paragraph`]'s
    /// own doc comment), falling back to the same title-aware terminal
    /// engine default a real run with no `a:rPr@sz` would get
    /// ([`TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT`]/[`DEFAULT_SZ_CENTIPT`]),
    /// with the shape's own cached `a:normAutofit/@fontScale` applied on
    /// top exactly as [`resolve_slide_text_runs`] applies it to real runs.
    /// The three inherited tiers between those two ends -- the
    /// placeholder-matched layout/master shape's own `a:lstStyle`, the
    /// master `p:txStyles` entry (FIX-PLAN-001 §3.3's middle tier), and
    /// the presentation's own `p:defaultTextStyle` -- are walked here too,
    /// in the same order and with the same helpers
    /// [`resolve_shape_text_runs`] uses for a real run. An earlier version
    /// of this comment recorded the `p:txStyles` tier as deliberately
    /// skipped "because this resolver has no master tree in hand"; it has
    /// had one (and the layout/master shape trees, and the presentation
    /// tree) since `resolve_slide_paragraph_spacing_with_chain` grew them
    /// for `a:lnSpc`/`a:spcBef`, and the gap was simply never closed for
    /// the size.
    pub empty_line_sz_centipt: Option<i32>,
    /// The owning shape's own cached `a:bodyPr/a:normAutofit/
    /// @lnSpcReduction` (Pct1000), when present -- unlike
    /// [`Self::line_spacing`]/`space_before`/`space_after` (each authored
    /// per-paragraph on `a:pPr`), this is a single SHAPE-level value,
    /// broadcast identically onto every paragraph entry this shape
    /// produces (the same one-value-per-shape scope
    /// [`shape_normal_autofit_pct1000`]'s own doc comment describes for
    /// its sibling `fontScale` half). `None` for the same four-way
    /// "absent `a:bodyPr`, no autofit child, `a:noAutofit`, `a:spAutoFit`"
    /// collapse that field's own doc comment states -- meaning "no
    /// reduction", not a fabricated `0`. Per ECMA-376, this reduces
    /// whatever effective single-line height [`Self::line_spacing`] (or,
    /// absent that, the flat one-em-per-line default) already produces,
    /// applied multiplicatively on top of it, never in place of it --
    /// [`crate::render::build_glyph_runs`] is where that combination
    /// actually happens, this field only carries the raw authored value
    /// through.
    pub ln_spc_reduction_pct1000: Option<i32>,
}

/// Resolve every shape's own every-paragraph `a:pPr/a:lnSpc`/`a:spcBef`/
/// `a:spcAft` — see [`ResolvedParagraphSpacing`]'s own doc comment for
/// the exact scope. Same shape traversal and one-entry-per-paragraph-
/// including-empty-ones posture as [`resolve_slide_paragraph_aligns`].
#[must_use]
pub fn resolve_slide_paragraph_spacing(tree: &ShapeTree) -> Vec<ResolvedParagraphSpacing> {
    resolve_slide_paragraph_spacing_with_chain(tree, None, None, None, None)
}

/// [`resolve_slide_paragraph_spacing`], extended with the paragraph-
/// property inheritance chain -- the same five tiers
/// [`resolve_slide_paragraph_aligns_with_chain`] walks.
///
/// **`a:lnSpc` and `a:spcBef` consult the chain; `a:spcAft` does not**:
///
/// **`a:lnSpc` now walks the chain too** -- unblocked by the
/// `a:spcPct` base measurement (see [`spacing_to_emu`]) and landed with
/// its own before/after sweep across the 34 group-3 fixtures whose
/// masters author it.
/// * **`a:spcAft`** is simply unevidenced here: the fixture that drove
///   this work authors none, only 18 group-3 fixtures author it at master
///   level at all, and `spcBef`/`spcAft` **sum** between the same two
///   paragraphs ([`crate::render::build_glyph_runs`]'s own
///   `prev_space_after_emu`), so enabling both at once would make any
///   resulting movement impossible to attribute to either.
#[must_use]
pub fn resolve_slide_paragraph_spacing_with_chain(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
) -> Vec<ResolvedParagraphSpacing> {
    let mut out = Vec::new();
    collect_paragraph_spacing(
        &tree.shapes,
        layout_tree,
        master_shape_tree,
        master_tree,
        presentation_tree,
        &mut out,
    );
    out
}

fn collect_paragraph_spacing(
    nodes: &[ShapeNode],
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
    out: &mut Vec<ResolvedParagraphSpacing>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                out.extend(resolve_shape_paragraph_spacing(
                    s,
                    layout_tree,
                    master_shape_tree,
                    master_tree,
                    presentation_tree,
                ));
            }
            ShapeNode::Group(g) => collect_paragraph_spacing(
                &g.children,
                layout_tree,
                master_shape_tree,
                master_tree,
                presentation_tree,
                out,
            ),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

fn resolve_shape_paragraph_spacing(
    shape: &Shape,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
) -> Vec<ResolvedParagraphSpacing> {
    let Some(body) = shape.body.as_ref() else {
        return Vec::new();
    };
    // Shape-level, resolved once and broadcast onto every paragraph entry
    // below -- see `ResolvedParagraphSpacing::ln_spc_reduction_pct1000`'s
    // own doc comment for why this one value is duplicated per-paragraph
    // rather than threaded as a separate shape-keyed slice. The
    // `fontScale` half feeds `empty_line_sz_centipt` only (a run-less
    // paragraph's own stand-in for the per-run scaling
    // `resolve_shape_text_runs` applies to real runs).
    let autofit = shape_normal_autofit_pct1000(body.body_pr.as_deref());
    let ln_spc_reduction_pct1000 = autofit.map(|(_, reduction)| reduction);
    let font_scale_pct1000 = autofit.map(|(font_scale, _)| font_scale);
    // Same title-aware terminal default a real run with no size authored
    // anywhere resolves to -- see `ResolvedParagraphSpacing::
    // empty_line_sz_centipt`'s own doc comment for the exact chain (and
    // the one master-`p:txStyles` tier deliberately not consulted here).
    let default_sz_centipt = if is_title_placeholder(shape) {
        TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT
    } else {
        DEFAULT_SZ_CENTIPT
    };
    body.paragraphs
        .iter()
        .enumerate()
        .filter_map(|(pi, para)| {
            let paragraph_index = u32::try_from(pi).ok()?;
            // The paragraph's own outline level, keying every chain tier
            // below -- same per-paragraph (not per-shape) computation
            // `resolve_shape_paragraph_aligns_with_chain` documents.
            let level = para.props.as_ref().and_then(|p| p.level).unwrap_or(0);
            // `a:lnSpc` walks the same five tiers as `a:spcBef` below.
            // Unblocked by the Hundred-forty-seventh run's own
            // measurement of `a:spcPct`'s base (see [`spacing_to_emu`]):
            // with the base corrected to the 1.2em line height, an
            // authored `100000` now equals [`default_line_pitch_emu`]
            // exactly, so chaining can only change a render where a
            // master actually authors something other than 100%.
            //
            // A scan of all 95 group-3 fixtures found 34 authoring
            // `a:lnSpc` at master level: **32 of them author 90%** (the
            // stock Office-theme `p:bodyStyle` value) and only 2 author
            // exactly 100%. So this tier tightens body-placeholder pitch
            // from 1.2em to 0.9 x 1.2em = 1.08em on those decks -- which
            // is what real PowerPoint renders, and which the previously
            // uncorrected `spcPct` base would have turned into a wrong
            // 0.9em had it been switched on one run earlier.
            let line_spacing = para
                .props
                .as_ref()
                .and_then(|p| p.line_spacing)
                .map(|s| s.value)
                .or_else(|| lst_style_lvl_spacing(&body.unknown, level, "lnSpc"))
                .or_else(|| {
                    shape.ph.as_ref().and_then(|ph| {
                        xenon_layout::placeholder::resolve_placeholder_property(
                            ph,
                            layout_tree,
                            master_shape_tree,
                            |candidate| {
                                lst_style_lvl_spacing(
                                    &candidate.body.as_ref()?.unknown,
                                    level,
                                    "lnSpc",
                                )
                            },
                        )
                        .map(|(v, _level)| v)
                    })
                })
                .or_else(|| {
                    shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                        master_tx_style_spacing(mt, ph.ph_type.as_deref(), level, b"lnSpc")
                    })
                })
                .or_else(|| {
                    presentation_tree
                        .and_then(|pt| default_text_style_spacing(pt, level, b"lnSpc"))
                });
            // `a:spcBef` walks the full five-tier chain; see
            // `resolve_slide_paragraph_spacing_with_chain`'s own doc
            // comment for why its two siblings deliberately do not.
            let space_before = para
                .props
                .as_ref()
                .and_then(|p| p.space_before)
                .map(|s| s.value)
                .or_else(|| lst_style_lvl_spacing(&body.unknown, level, "spcBef"))
                .or_else(|| {
                    shape.ph.as_ref().and_then(|ph| {
                        xenon_layout::placeholder::resolve_placeholder_property(
                            ph,
                            layout_tree,
                            master_shape_tree,
                            |candidate| {
                                lst_style_lvl_spacing(
                                    &candidate.body.as_ref()?.unknown,
                                    level,
                                    "spcBef",
                                )
                            },
                        )
                        .map(|(v, _level)| v)
                    })
                })
                .or_else(|| {
                    shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                        master_tx_style_spacing(mt, ph.ph_type.as_deref(), level, b"spcBef")
                    })
                })
                .or_else(|| {
                    presentation_tree
                        .and_then(|pt| default_text_style_spacing(pt, level, b"spcBef"))
                });
            let space_after = para
                .props
                .as_ref()
                .and_then(|p| p.space_after)
                .map(|s| s.value);
            let empty_line_sz_centipt = para.runs.is_empty().then(|| {
                // The same three inherited tiers a REAL run with no
                // `a:rPr@sz` of its own walks in `resolve_shape_text_runs`
                // (placeholder-shape `a:lstStyle` -> master `p:txStyles`
                // -> presentation `p:defaultTextStyle`), in that same
                // order, before the same title-aware terminal default.
                // This resolver used to stop at `a:endParaRPr@sz` and drop
                // straight to that terminal default, which made a blank
                // spacer paragraph in a body placeholder 18pt tall no
                // matter how large the real text around it was.
                //
                // Measured on `Test_Examples/pptx/
                // poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
                // slide14 (960x720): the body placeholder's own paragraphs
                // resolve 32pt from `slideMaster1.xml`'s `<p:bodyStyle>
                // <a:lvl1pPr><a:defRPr sz="3200">`, and its one run-less
                // spacer paragraph authors `<a:endParaRPr lang="de-AT"/>`
                // with no `@sz`. PowerPoint's own export steps 112px from
                // the paragraph above it to the one below (2 x 46px line +
                // 2 x 10px `spcBef`); at 18pt this engine stepped 87px,
                // leaving every line after the spacer ~19px too high.
                let sz = end_para_rpr_sz_centipt(&para.unknown)
                    .or_else(|| {
                        shape.ph.as_ref().and_then(|ph| {
                            xenon_layout::placeholder::resolve_placeholder_property(
                                ph,
                                layout_tree,
                                master_shape_tree,
                                |candidate| {
                                    lst_style_lvl_def_rpr_sz(
                                        &candidate.body.as_ref()?.unknown,
                                        level,
                                    )
                                },
                            )
                            .map(|(sz, _level)| sz)
                        })
                    })
                    .or_else(|| {
                        shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                            master_tx_style_sz_centipt(mt, ph.ph_type.as_deref(), level)
                        })
                    })
                    .or_else(|| {
                        presentation_tree
                            .and_then(|pt| default_text_style_sz_centipt(pt, level))
                    })
                    .unwrap_or(default_sz_centipt);
                // The identical fontScale application `resolve_paragraph_
                // text_runs` performs on a real run's own size -- now
                // literally the same function, so the two cannot drift.
                match font_scale_pct1000 {
                    Some(scale) => autofit_scaled_sz_centipt(sz, scale),
                    None => sz,
                }
            });
            Some(ResolvedParagraphSpacing {
                shape_id: shape.id,
                paragraph_index,
                line_spacing,
                space_before,
                space_after,
                empty_line_sz_centipt,
                ln_spc_reduction_pct1000,
            })
        })
        .collect()
}

/// A run-less paragraph's own `a:endParaRPr@sz` (centipoints), read from
/// the paragraph's [`UnknownBag`]-preserved source bytes -- `a:endParaRPr`
/// is deliberately not in the typed P0 subset ([`xenon_model::tree::
/// Paragraph`]'s own doc comment), so this is a bag scan, the same
/// established pattern [`crate::theme::lst_style_level_solid_fill`]
/// already uses for `a:lstStyle` (and the same tiny prefix/attr helpers,
/// duplicated per module by that precedent rather than shared across a
/// crate-internal boundary for two small functions). `None` for no
/// `a:endParaRPr` entry at all, no `@sz` on it, or an unparseable value
/// -- every one of those is "nothing authored here", never zero.
fn end_para_rpr_sz_centipt(bag: &UnknownBag) -> Option<i32> {
    let bytes = bag
        .entries()
        .iter()
        .find(|e| bag_element_local_name(&e.bytes) == Some(b"endParaRPr".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(bytes).ok()?;
    extract_own_attr(text, 0, "sz")?.parse().ok()
}

/// A run's `a:rPr/a:sym@typeface`, the symbol font its private-use characters are drawn from, read from the run's [`UnknownBag`] (`a:sym` is
/// not in the typed `a:rPr` subset). `None` when the run authors none.
fn run_sym_typeface(bag: &UnknownBag) -> Option<String> {
    let bytes = bag
        .entries()
        .iter()
        .find(|e| bag_element_local_name(&e.bytes) == Some(b"sym".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(bytes).ok()?;
    extract_own_attr(text, 0, "typeface")
}

/// One paragraph's own `a:pPr/a:defRPr` source span, if it authored one.
///
/// ECMA-376 §21.1.2.2.5: `a:defRPr` inside `a:pPr` carries the **default
/// run properties for every run in that paragraph**, applying to any run
/// that does not override them with its own `a:rPr`. `a:defRPr` is not in
/// the P0 typed subset of `a:pPr` (`xenon_model::lift`'s own `a:pPr`
/// child match types only `a:lnSpc`/`a:spcBef`/`a:spcAft`/the `a:bu*`
/// family/`a:tabLst`), so it is preserved verbatim in
/// [`ParaProps::unknown`] -- read here the same way
/// [`end_para_rpr_sz_centipt`] reads its own untyped sibling out of the
/// paragraph's bag.
///
/// **The real, pixel-verified gap this opens up**: this module's own
/// header long recorded "no full `a:pPr/a:defRPr` paragraph-property
/// chain" as an accepted narrowing. `Test_Examples/pptx/poi_bug63290.pptx`
/// slide1 is the minimal deck that makes it visible -- one paragraph whose
/// `a:pPr` authors `<a:defRPr sz="4000"><a:solidFill><a:srgbClr
/// val="FF0000"/></a:solidFill></a:defRPr>`, a first run with **no
/// `a:rPr` at all** ("DefaultRunProperties "), and a second run whose own
/// `a:rPr` names `sz="4000"` + green ("ExplicitRunProperties"). Real
/// PowerPoint renders both at 40pt, the first red; pre-fix Xenon rendered
/// the first at the 18pt engine default in black, which also pushed the
/// second run's own start x badly left of where PowerPoint puts it.
fn para_def_rpr_text(para: &Paragraph) -> Option<&str> {
    let bytes = para
        .props
        .as_ref()?
        .unknown
        .entries()
        .iter()
        .find(|e| bag_element_local_name(&e.bytes) == Some(b"defRPr".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    std::str::from_utf8(bytes).ok()
}

/// One paragraph's own `a:pPr/a:defRPr@sz` in centipoints --
/// [`para_def_rpr_text`]'s size half, [`end_para_rpr_sz_centipt`]'s
/// `a:pPr`-side analog. `None` when the paragraph authors no `a:pPr`, no
/// `a:defRPr` in it, no `@sz` on that (a `a:defRPr` that names only a
/// color is a real and common shape, and must let the size walk continue
/// to the placeholder/master tiers -- the same attribute-level
/// fallthrough [`lst_style_lvl_def_rpr_sz`] already documents), or an
/// unparseable value.
fn para_def_rpr_sz_centipt(para: &Paragraph) -> Option<i32> {
    let text = para_def_rpr_text(para)?;
    extract_own_attr(text, 0, "sz")?.parse().ok()
}

/// One paragraph's own `a:pPr/a:defRPr@spc` — [`para_def_rpr_sz_centipt`]'s
/// tracking twin, read the same way off the same element.
fn para_def_rpr_tracking_centipt(para: &Paragraph) -> Option<i32> {
    let text = para_def_rpr_text(para)?;
    extract_own_attr(text, 0, "spc")?.parse().ok()
}

/// One paragraph's own `a:pPr/a:defRPr@`*attr* as an ECMA `xsd:boolean`
/// -- [`para_def_rpr_sz_centipt`]'s on/off sibling, used for `@b`/`@i`.
///
/// `Some(false)` (an explicitly authored `"0"`/`"false"`) is a real
/// "off", distinct from `None` ("this paragraph default says nothing
/// about it, keep walking") -- the same authored-off-vs-absent split
/// [`lst_style_lvl_bullet_kind`] already draws for `a:buNone`. An
/// unrecognized lexical value resolves `None` rather than guessing,
/// matching this module's "preserve authored value beats a lossy guess"
/// posture.
///
/// **Real fixture**: `Test_Examples/pptx/poi_bug65228.pptx` slide1's
/// "März 2021…" shape authors `<a:defRPr b="1" cap="all">` on both of its
/// paragraphs while each run's own `a:rPr` names only `lang` + `sz`. Real
/// PowerPoint renders both lines bold; without this tier they rendered
/// regular. (That deck's `cap="all"` -- PowerPoint renders "MÄRZ 2021"
/// upper-cased -- and its `<a:latin typeface="Graphik"/>` are *not* read
/// here: run-level text capitalization is not implemented anywhere in
/// this engine yet, and Graphik is not a bundled face, so both remain
/// open and are recorded as such rather than half-done.)
fn para_def_rpr_bool(para: &Paragraph, attr: &str) -> Option<bool> {
    let text = para_def_rpr_text(para)?;
    match extract_own_attr(text, 0, attr)?.as_str() {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

/// The local (namespace-prefix-stripped) element name a bag entry's own
/// source bytes open with -- same helper as `crate::theme::
/// element_local_name` (named with a `bag_` prefix here only to avoid
/// colliding with this module's own [`local_tag`], which it reuses).
fn bag_element_local_name(bytes: &[u8]) -> Option<&[u8]> {
    let rest = bytes.strip_prefix(b"<")?;
    let end = rest.iter().position(|&b| {
        b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b'/' || b == b'>'
    })?;
    Some(local_tag(&rest[..end]))
}

/// The value of `attr` on the *opening* tag starting at `tag_start` (`0`
/// = the whole span starts with the tag, as [`end_para_rpr_sz_centipt`]
/// calls it -- a bag entry's bytes always open with the element itself).
/// Same helper as `crate::theme::extract_own_attr`.
fn extract_own_attr(text: &str, tag_start: usize, attr: &str) -> Option<String> {
    let attrs_end = text[tag_start..].find(['>', '/'])? + tag_start;
    let tag_text = &text[tag_start..attrs_end];
    let needle = format!("{attr}=\"");
    let attr_start = tag_text.find(&needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let attr_end = rest.find('"')?;
    Some(rest[..attr_end].to_string())
}

/// Byte offset just past `<` for a tag whose local name is `tag` — same
/// helper as `crate::theme::find_tag_start`, duplicated across the same
/// crate-internal module boundary [`extract_own_attr`]/
/// [`bag_element_local_name`] already accept for their own theme.rs
/// siblings (that module keeps these private, and promoting them for two
/// small scanners is a bigger churn than the duplication).
fn find_tag_start(text: &str, tag: &str) -> Option<usize> {
    let mut search_from = 0;
    while let Some(rel) = text[search_from..].find('<') {
        let start = search_from + rel + 1;
        let after = &text[start..];
        let name_end = after.find([' ', '\t', '\n', '\r', '/', '>'])?;
        let name = &after[..name_end];
        let local = name.rsplit(':').next().unwrap_or(name);
        if local == tag {
            return Some(start);
        }
        search_from = start;
    }
    None
}

/// The byte offset just past the matching close of the tag opened at
/// `tag_start` — `crate::theme::find_tag_close`'s duplicate (see
/// [`find_tag_start`]). Same "assumes `tag` does not nest inside itself"
/// contract, true for every `a:lvlNpPr` level entry this module scans
/// (a level entry never contains another of the same level).
fn find_tag_close(text: &str, tag_start: usize, tag: &str) -> Option<usize> {
    let attrs_end = text[tag_start..].find(['>', '/'])? + tag_start;
    if text.as_bytes().get(attrs_end) == Some(&b'/') {
        let gt = text[attrs_end..].find('>')? + attrs_end;
        return Some(gt + 1);
    }
    let mut search_from = attrs_end;
    loop {
        let close_rel = text[search_from..].find("</")?;
        let close_start = search_from + close_rel + 2;
        let after = &text[close_start..];
        let name_end = after.find('>')?;
        let name = &after[..name_end];
        let local = name.rsplit(':').next().unwrap_or(name);
        if local == tag {
            return Some(close_start + name_end + 1);
        }
        search_from = close_start + name_end + 1;
    }
}

/// The span of a bag-preserved `a:lstStyle`'s own `a:lvlNpPr` entry at
/// `level`, as `(full_text, tag_start, tag_end)` — the shared navigation
/// prefix for this module's placeholder-`a:lstStyle` paragraph-property
/// readers ([`lst_style_lvl_algn`], [`lst_style_lvl_def_rpr_sz`],
/// [`lst_style_lvl_bullet_kind`], [`lst_style_lvl_bullet_font`]), the
/// same string-scan navigation `crate::theme::lst_style_level_solid_fill`
/// already uses for the color sibling of these readers (an `a:lstStyle`
/// is bag-preserved verbatim, never lifted —
/// [`xenon_model::tree::TextBody`]'s own doc comment — so scanning its
/// source bytes is the only access path there is). `None` when the bag
/// has no `a:lstStyle` entry at all, its bytes aren't UTF-8, or there is
/// no entry at this exact level — every one of those is "nothing to
/// inherit at this level", letting a placeholder-chain walk continue.
fn lst_style_lvl_span(body_bag: &UnknownBag, level: u8) -> Option<(&str, usize, usize)> {
    let lst_style_bytes = body_bag
        .entries()
        .iter()
        .find(|e| bag_element_local_name(&e.bytes) == Some(b"lstStyle".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(lst_style_bytes).ok()?;
    let lvl_tag = lvl_ppr_tag(level);
    // `lvl_ppr_tag` is pure ASCII by construction (`lvl{1..9}pPr`), so
    // this conversion cannot fail; `.ok()?` (not unwrap) keeps REL-REQ-5's
    // no-panic posture anyway.
    let lvl_tag_str = std::str::from_utf8(&lvl_tag).ok()?;
    let start = find_tag_start(text, lvl_tag_str)?;
    let end = find_tag_close(text, start, lvl_tag_str)?;
    Some((text, start, end))
}

/// A bag-preserved `a:lstStyle`'s own `a:lvlNpPr@algn` at `level` — the
/// placeholder-chain **alignment** tier's per-shape extraction
/// ([`resolve_slide_paragraph_aligns_with_chain`]'s own doc comment has
/// the real fixture bug). `@algn` sits directly on the level entry's own
/// opening tag, same shape as [`master_tx_style_algn`]'s read one tier
/// further out. `None` when the level entry exists but authors no
/// `@algn` of its own (attribute-level fallthrough — the fixture's own
/// layout `ftr` authors `<a:lvl1pPr><a:defRPr/></a:lvl1pPr>`, a real
/// entry with nothing to say about alignment, which must NOT stop the
/// walk before the master's own `algn="ctr"`).
fn lst_style_lvl_algn(body_bag: &UnknownBag, level: u8) -> Option<AlignKind> {
    let (text, start, _end) = lst_style_lvl_span(body_bag, level)?;
    extract_own_attr(text, start, "algn").and_then(|s| align_kind_from_str(&s))
}

/// A bag-preserved `a:lstStyle`'s own `a:lvlNpPr@`*attr* at `level`,
/// parsed as EMU — [`lst_style_lvl_algn`]'s numeric sibling, used for
/// `@marL`/`@marR`/`@indent`. Same attribute-level-fallthrough posture:
/// a level entry that exists but does not carry this particular
/// attribute resolves `None`, letting the walk continue outward rather
/// than pinning the value at that tier.
fn lst_style_lvl_attr_emu(body_bag: &UnknownBag, level: u8, attr: &str) -> Option<i64> {
    let (text, start, _end) = lst_style_lvl_span(body_bag, level)?;
    extract_own_attr(text, start, attr)?.parse().ok()
}

/// One `a:spcBef`/`a:spcAft`/`a:lnSpc` wrapper's own `a:spcPct`/`a:spcPts`
/// value, scanned out of an already-narrowed span. `a:spcPct` is checked
/// first because ECMA's `CT_TextSpacing` is a choice group -- at most one
/// is ever present -- and a percentage is by far the common authoring.
fn spacing_value_in_span(text: &str, tag: &str) -> Option<PctOrPts> {
    let start = find_tag_start(text, tag)?;
    let end = find_tag_close(text, start, tag)?;
    let inner = &text[start..end];
    if let Some(p) = find_tag_start(inner, "spcPct") {
        return extract_own_attr(inner, p, "val")?.parse().ok().map(PctOrPts::Pct);
    }
    let p = find_tag_start(inner, "spcPts")?;
    extract_own_attr(inner, p, "val")?.parse().ok().map(PctOrPts::Pts)
}

/// A bag-preserved `a:lstStyle`'s own `a:lvlNpPr/a:spcBef` (or sibling)
/// at `level` -- [`lst_style_lvl_attr_emu`]'s spacing-shaped sibling.
fn lst_style_lvl_spacing(body_bag: &UnknownBag, level: u8, tag: &str) -> Option<PctOrPts> {
    let (text, start, end) = lst_style_lvl_span(body_bag, level)?;
    spacing_value_in_span(&text[start..end], tag)
}

/// An `@val` attribute off a [`RawTree`] element node, parsed as `i32` --
/// the shared leaf read behind [`tree_lvl_spacing`].
fn node_val_i32(tree: &RawTree, node: usize) -> Option<i32> {
    let RawKind::Element { attrs, .. } = &tree.node(node).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| a.name.as_slice() == b"val")
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .and_then(|s| s.parse().ok())
}

/// [`spacing_value_in_span`]'s [`RawTree`] counterpart: the named spacing
/// wrapper under an already-located `a:lvlNpPr` node.
fn tree_lvl_spacing(tree: &RawTree, lvl_node: usize, tag: &[u8]) -> Option<PctOrPts> {
    let wrapper = find_first_by_local_name(tree, lvl_node, tag)?;
    if let Some(pct) = find_first_by_local_name(tree, wrapper, b"spcPct") {
        return node_val_i32(tree, pct).map(PctOrPts::Pct);
    }
    let pts = find_first_by_local_name(tree, wrapper, b"spcPts")?;
    node_val_i32(tree, pts).map(PctOrPts::Pts)
}

/// The master `p:txStyles` entry's own spacing wrapper at `level` --
/// [`master_tx_style_attr_emu`]'s spacing sibling.
///
/// **The real gap this closes**: `Test_Examples/pptx/poi_60810.pptx`
/// slide1 authors no `a:spcBef` anywhere on the slide or its
/// slideLayout4; the 20% inter-paragraph gap lives solely in
/// `slideMaster1.xml`'s `<p:bodyStyle><a:lvl1pPr><a:spcBef><a:spcPct
/// val="20000"/>`. Without this tier every paragraph packed tight,
/// accumulating a measured 52px vertical drift by the slide's last line.
fn master_tx_style_spacing(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
    tag: &[u8],
) -> Option<PctOrPts> {
    let lvl_node = master_tx_style_lvl_node(master_tree, ph_type, level)?;
    tree_lvl_spacing(master_tree, lvl_node, tag)
}

/// `p:defaultTextStyle`'s own spacing wrapper at `level` -- ECMA's
/// terminal tier, tried for every shape (placeholder or not), same as its
/// alignment and margin counterparts.
fn default_text_style_spacing(
    presentation_tree: &RawTree,
    level: u8,
    tag: &[u8],
) -> Option<PctOrPts> {
    let root = presentation_tree.root_index();
    let default_text_style =
        find_first_by_local_name(presentation_tree, root, b"defaultTextStyle")?;
    let lvl_tag = lvl_ppr_tag(level);
    let lvl_node = find_first_by_local_name(presentation_tree, default_text_style, &lvl_tag)?;
    tree_lvl_spacing(presentation_tree, lvl_node, tag)
}

/// A bag-preserved `a:lstStyle`'s own `a:lvlNpPr/a:defRPr@sz` at `level`
/// (centipoints) — the placeholder-chain **text-size** tier's per-shape
/// extraction ([`resolve_shape_text_runs`]'s `placeholder_sz_centipt` doc
/// comment has the real fixture bug). Same attribute-level-fallthrough
/// posture as [`lst_style_lvl_algn`]: a level entry whose `a:defRPr`
/// exists but carries no `@sz` (the fixture's own layout `ftr` again)
/// resolves `None`, letting the walk continue to the master's own
/// `sz="1200"`.
fn lst_style_lvl_def_rpr_sz(body_bag: &UnknownBag, level: u8) -> Option<i32> {
    lst_style_lvl_def_rpr_attr(body_bag, level, "sz")?
        .parse()
        .ok()
}

/// [`lst_style_lvl_def_rpr_sz`]'s tracking twin: an `a:lstStyle`'s own
/// `a:lvlNpPr/a:defRPr@spc` at `level`, through the same generic reader.
fn lst_style_lvl_def_rpr_tracking(body_bag: &UnknownBag, level: u8) -> Option<i32> {
    lst_style_lvl_def_rpr_attr(body_bag, level, "spc")?
        .parse()
        .ok()
}

/// [`lst_style_lvl_def_rpr_sz`] generalized to an arbitrary **named
/// attribute** of a bag-preserved `a:lstStyle`'s own
/// `a:lvlNpPr/a:defRPr` at `level`, returned verbatim.
///
/// Distinct from [`lst_style_lvl_attr_emu`], which reads `a:lvlNpPr`'s
/// **own** opening tag: paragraph properties like `@marL` live there,
/// but *run* properties (`@sz`, `@b`, `@cap`, …) live one element deeper,
/// on `a:defRPr`. Reading the wrong element silently resolves `None` and
/// degrades to "nothing authored at this tier", which is exactly the
/// absent-vs-unparseable confusion this engine refuses to make — hence a
/// separate reader rather than a parameter on that one.
/// One `a:lvlNpPr/a:defRPr/a:latin@typeface` out of a shape's own
/// `a:lstStyle` -- [`lst_style_lvl_def_rpr_attr`]'s child-element
/// sibling. The search is bounded to the `a:defRPr`'s own span so a
/// `a:latin` belonging to some other child of the same level (an
/// `a:buFont`, say) cannot be mistaken for it.
fn lst_style_lvl_def_rpr_latin(body_bag: &UnknownBag, level: u8) -> Option<String> {
    let (text, start, end) = lst_style_lvl_span(body_bag, level)?;
    let lvl_text = &text[start..end];
    let def_rpr_start = find_tag_start(lvl_text, "defRPr")?;
    let def_rpr_end = find_tag_close(lvl_text, def_rpr_start, "defRPr")?;
    let def_rpr = &lvl_text[def_rpr_start..def_rpr_end];
    let latin_start = find_tag_start(def_rpr, "latin")?;
    extract_own_attr(def_rpr, latin_start, "typeface").filter(|t| !t.is_empty())
}

/// [`tree_lvl_def_rpr_attr`]'s child-element sibling: the `a:latin`
/// typeface a parsed tree's own `a:defRPr` names.
fn tree_lvl_def_rpr_latin(tree: &RawTree, lvl_node: usize) -> Option<String> {
    let def_rpr = find_first_by_local_name(tree, lvl_node, b"defRPr")?;
    let latin = find_first_by_local_name(tree, def_rpr, b"latin")?;
    let RawKind::Element { attrs, .. } = &tree.node(latin).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| a.name.as_slice() == b"typeface")
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

/// The typeface a master's own `p:txStyles` declares for this
/// placeholder kind and outline level.
fn master_tx_style_def_rpr_latin(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
) -> Option<String> {
    let lvl_node = master_tx_style_lvl_node(master_tree, ph_type, level)?;
    tree_lvl_def_rpr_latin(master_tree, lvl_node)
}

/// Whether this shape's own `p:style` names an `a:fontRef` at all.
///
/// **A style font reference outranks `p:defaultTextStyle`, and this is
/// the gate that says so.** `a:fontRef idx="minor"`/`"major"` IS a font
/// choice -- it points at the theme slot explicitly -- so a shape
/// carrying one has already answered the question the presentation
/// default would otherwise answer, and must not fall through to it.
///
/// Measured, and the measurement is what put this gate here.
/// `Test_Examples/pptx/poi_customGeo.pptx` names Arial in its own
/// `p:defaultTextStyle` while its theme names Calibri, and nearly every
/// shape in it carries `<p:style>...<a:fontRef idx="minor">`. Reaching
/// the presentation default for those shapes cost **+17.4 over the
/// corpus**, twelve points regressing by more than 0.5 and one
/// (`poi_customGeo` slide25) by 6.77, against the 0.83 the one fixture
/// without a `p:style` gained. With the gate the gain is kept and every
/// one of those regressions is gone.
///
/// Only the PRESENCE of the reference is read. Which slot it names does
/// not matter here: either way the run falls through to the theme slot
/// `inherited_typeface` already supplies, and that is what PowerPoint
/// paints.
fn shape_names_a_font_ref(shape_bag: &UnknownBag) -> bool {
    shape_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"style".as_slice()))
        .and_then(|e| std::str::from_utf8(&e.bytes).ok())
        .is_some_and(|text| find_tag_start(text, "fontRef").is_some())
}

/// `p:presentation/p:defaultTextStyle`'s own `a:lvlNpPr/a:defRPr/a:latin`
/// -- [`default_text_style_def_rpr_attr`]'s font sibling, reached the
/// same way and for the same tier.
fn default_text_style_def_rpr_latin(presentation_tree: &RawTree, level: u8) -> Option<String> {
    let root = presentation_tree.root_index();
    let default_text_style =
        find_first_by_local_name(presentation_tree, root, b"defaultTextStyle")?;
    let lvl_tag = lvl_ppr_tag(level);
    let lvl_node = find_first_by_local_name(presentation_tree, default_text_style, &lvl_tag)?;
    tree_lvl_def_rpr_latin(presentation_tree, lvl_node)
}

/// The typeface this shape inherits from its placeholder chain --
/// [`placeholder_chain_bool`]'s exact shape, for the font instead of a
/// boolean, and gated the same way.
///
/// **Why this tier was missing and what it cost.** The run-style
/// resolver's font chain was "the run's own `a:latin`, else the theme
/// slot": a master that names a font in its own `p:txStyles` was simply
/// not consulted, and the run fell through to the theme. On
/// `Test_Examples/pptx/lo_sd_slide-sections.pptx` the master's
/// `p:titleStyle` authors `<a:latin typeface="Helvetica"/>` with
/// `b="1"`, and PowerPoint sets those titles in Arial Bold (Helvetica's
/// own Windows substitute) -- 1001 px of ink across slide3's title,
/// matching Liberation Sans Bold's own 1008.9 px advance at 36pt. This
/// engine fell through to the theme's `Calibri Light`, reached the
/// generic Carlito default, and set the same title in 873 px. The
/// `b="1"` half of that `a:defRPr` was already being read
/// ([`placeholder_chain_bool`]); only the font was not.
fn placeholder_chain_typeface(
    shape: &Shape,
    level: u8,
    chain: &RunStyleChain<'_>,
) -> Option<String> {
    shape
        .ph
        .as_ref()
        .and_then(|ph| {
            xenon_layout::placeholder::resolve_placeholder_property(
                ph,
                chain.layout_tree,
                chain.master_shape_tree,
                |candidate| {
                    lst_style_lvl_def_rpr_latin(&candidate.body.as_ref()?.unknown, level)
                },
            )
            .map(|(value, _level)| value)
        })
        .or_else(|| {
            shape
                .ph
                .as_ref()
                .zip(chain.master_tree)
                .and_then(|(ph, mt)| {
                    master_tx_style_def_rpr_latin(mt, ph.ph_type.as_deref(), level)
                })
        })
        .or_else(|| {
            // **The bottom tier, for a shape that is not a placeholder
            // at all**: `p:presentation/p:defaultTextStyle`. Gated on
            // `ph.is_none()` for the reason the `@b`/`@i`/`@sz` chain
            // beside this one is already gated -- a placeholder's chain
            // terminates at its master, and reaching past it would let
            // the presentation default override a master that
            // deliberately said nothing.
            //
            // **A plain text box had no font tier below the theme at
            // all.** Its runs went straight from "no `a:latin` of my
            // own" to `+mn-lt`, so a deck whose `p:defaultTextStyle`
            // names a different family was set in the theme's instead.
            // `Test_Examples/pptx/poi_ArtisticEffectSample.pptx` is the
            // fixture: its `p:defaultTextStyle` authors
            // `<a:latin typeface="Arial" charset="0"/>` while the theme
            // names Calibri for both slots, and its body text lives in a
            // plain `TextBox`. PowerPoint's own export sets "This is
            // sample pptx file." in 301px of ink and the line below it
            // in 663px; this engine set them in 277 and 615 -- 8% and
            // 7% narrow, which is just what Carlito is against
            // Liberation Sans for lower-case text. LibreOffice matches
            // the export at 300 and 662.
            if shape.ph.is_some() || shape_names_a_font_ref(&shape.unknown) {
                return None;
            }
            chain
                .presentation_tree
                .and_then(|pt| default_text_style_def_rpr_latin(pt, level))
        })
}

fn lst_style_lvl_def_rpr_attr(body_bag: &UnknownBag, level: u8, attr: &str) -> Option<String> {
    let (text, start, end) = lst_style_lvl_span(body_bag, level)?;
    let lvl_text = &text[start..end];
    let def_rpr_start = find_tag_start(lvl_text, "defRPr")?;
    extract_own_attr(lvl_text, def_rpr_start, attr)
}

/// One `a:lvlNpPr`'s own `a:defRPr` named attribute, off an already
/// located `a:lvlNpPr` node in a [`RawTree`] — the RawTree-side twin of
/// [`lst_style_lvl_def_rpr_attr`], shared by the master `p:txStyles` and
/// `p:defaultTextStyle` tiers so both navigate `a:defRPr` identically.
fn tree_lvl_def_rpr_attr(tree: &RawTree, lvl_node: usize, attr: &[u8]) -> Option<String> {
    let def_rpr = find_first_by_local_name(tree, lvl_node, b"defRPr")?;
    let RawKind::Element { attrs, .. } = &tree.node(def_rpr).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| a.name.as_slice() == attr)
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .map(str::to_string)
}

/// The master `p:txStyles` tier's own `a:lvlNpPr/a:defRPr@`*attr* at
/// `level` — [`master_tx_style_attr_emu`]'s `a:defRPr`-deep sibling (that
/// one reads `a:lvlNpPr`'s own tag; run properties are not there).
fn master_tx_style_def_rpr_attr(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
    attr: &[u8],
) -> Option<String> {
    let lvl_node = master_tx_style_lvl_node(master_tree, ph_type, level)?;
    tree_lvl_def_rpr_attr(master_tree, lvl_node, attr)
}

/// The `kern` PowerPoint applies when the document authors none and defines no style at the run's level: kerning from 12 pt up. Measured on a
/// template with no `p:defaultTextStyle` and no `p:txStyles` (`ResolvedTextRun::kerning`'s doc has the numbers).
const DEFAULT_KERN_CENTIPT: i32 = 1200;

/// The `kern` size a run with none authored gets in text that is NOT a placeholder (a text box, a table cell), in hundredths of a point: the
/// presentation's default text style's own `kern` at `level`; none (`0`) where that style defines the level and says nothing about `kern`;
/// PowerPoint's own 12 pt ([`DEFAULT_KERN_CENTIPT`]) where it defines no such style or the deck has no presentation part to read -- the
/// non-placeholder arm of [`ResolvedTextRun::kerning`]'s chain, shared with a table cell's runs.
#[must_use]
pub fn default_text_kern_centipt(presentation_tree: Option<&RawTree>, level: u8) -> i32 {
    let Some(pt) = presentation_tree else {
        return DEFAULT_KERN_CENTIPT;
    };
    default_text_style_def_rpr_attr(pt, level, b"kern")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            if default_text_style_defines_level(pt, level) {
                0
            } else {
                DEFAULT_KERN_CENTIPT
            }
        })
}

/// How far PowerPoint's built-in default text style indents each paragraph level of a text box in a deck whose presentation part has no
/// `p:defaultTextStyle` at all: 457200 EMU (36 pt) a level, the `marL` of the standard `lvlNpPr` ladder.
const BUILTIN_LEVEL_MARGIN_EMU: i64 = 457_200;

/// Whether `ppt/presentation.xml` carries a `p:defaultTextStyle` element at all.
fn presentation_has_default_text_style(presentation_tree: &RawTree) -> bool {
    let root = presentation_tree.root_index();
    find_first_by_local_name(presentation_tree, root, b"defaultTextStyle").is_some()
}

/// Whether `ppt/presentation.xml`'s `p:defaultTextStyle` defines an `a:lvlNpPr` entry at `level` at all (it does, in every deck PowerPoint wrote).
fn default_text_style_defines_level(presentation_tree: &RawTree, level: u8) -> bool {
    let root = presentation_tree.root_index();
    find_first_by_local_name(presentation_tree, root, b"defaultTextStyle")
        .and_then(|dts| find_first_by_local_name(presentation_tree, dts, &lvl_ppr_tag(level)))
        .is_some()
}

/// `ppt/presentation.xml`'s own `p:defaultTextStyle/a:lvlNpPr/a:defRPr@`
/// *attr* at `level` — the terminal tier, not gated on `shape.ph`, same
/// posture as [`default_text_style_sz_centipt`].
fn default_text_style_def_rpr_attr(
    presentation_tree: &RawTree,
    level: u8,
    attr: &[u8],
) -> Option<String> {
    let root = presentation_tree.root_index();
    let default_text_style =
        find_first_by_local_name(presentation_tree, root, b"defaultTextStyle")?;
    let lvl_tag = lvl_ppr_tag(level);
    let lvl_node = find_first_by_local_name(presentation_tree, default_text_style, &lvl_tag)?;
    tree_lvl_def_rpr_attr(presentation_tree, lvl_node, attr)
}

/// `@cap`'s ECMA `ST_TextCapsType` lexical space (§21.1.2.3.13), parsed
/// from an attribute value read off any chain tier. An unrecognised value
/// resolves `None` ("this tier says nothing"), never a fabricated
/// `CapsKind::None` — the same absent-vs-unparseable discipline
/// `xenon_model::lift`'s own `caps_kind` applies on the model side.
pub(crate) fn caps_kind_from_attr(value: &str) -> Option<CapsKind> {
    match value {
        "none" => Some(CapsKind::None),
        "small" => Some(CapsKind::Small),
        "all" => Some(CapsKind::All),
        _ => None,
    }
}

/// This paragraph's own `a:pPr/a:defRPr@cap` — [`para_def_rpr_bool`]'s
/// caps sibling, tier 1.5 (closer to the run than any placeholder tier,
/// further than the run's own `a:rPr@cap`).
fn para_def_rpr_caps(para: &Paragraph) -> Option<CapsKind> {
    let text = para_def_rpr_text(para)?;
    caps_kind_from_attr(&extract_own_attr(text, 0, "cap")?)
}

/// The placeholder-shape `a:lstStyle` **caps** tier: `ph`'s matching
/// placeholder shape in `layout_tree`, then the master's own, first level
/// whose `a:lvlNpPr/a:defRPr` actually carries `@cap` winning — the same
/// walk and the same attribute-level fallthrough
/// [`placeholder_lst_style_color`] performs for color.
///
/// This is the tier that carries the overwhelming majority of real
/// `cap="all"` authoring: across the 285-deck `Test_Examples` corpus, 97
/// of the 109 `cap="all"`/`cap="small"` occurrences sit on an `a:defRPr`
/// rather than a run's own `a:rPr`, and 91 of them live in a
/// `slideLayout` part. A run-tier-only implementation would leave ~89% of
/// real authoring unrendered.
fn placeholder_lst_style_caps(
    ph: &PhRef,
    level: u8,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
) -> Option<CapsKind> {
    xenon_layout::placeholder::resolve_placeholder_property(
        ph,
        layout_tree,
        master_shape_tree,
        |candidate| {
            caps_kind_from_attr(&lst_style_lvl_def_rpr_attr(
                &candidate.body.as_ref()?.unknown,
                level,
                "cap",
            )?)
        },
    )
    .map(|(caps, _level)| caps)
}

/// Apply a resolved [`CapsKind`] to one run's own decoded text, producing
/// the string this engine both **measures and paints** — never one for
/// measuring and another for painting.
///
/// **Why that single-string discipline is the whole point.** Unicode's
/// uppercase mapping is not length-preserving: German `ß` uppercases to
/// `SS`, one character becoming two (and `ﬁ` to `FI`, `ŉ` to `ʼN`). If a
/// run were shaped from its authored text and painted from an uppercased
/// copy, such a run would be measured one glyph short of what it draws,
/// and every wrap decision after it on that line would be wrong. Deriving
/// both from this one function makes the length change simply flow
/// through wrapping, which is why `str::to_uppercase` (full Unicode,
/// locale-independent) is used rather than `to_ascii_uppercase`.
///
/// **Measured scope**: across the whole 285-deck `Test_Examples` corpus,
/// exactly 2 of 22,473 `a:t` runs change length under `to_uppercase`
/// (both German `ß`, in `poi_at.ecodesign.www_downloads_
/// Vertiefungsvortrag_elektronik.pptx` slides 30 and 34), and neither is
/// reached by a `cap="all"` — that deck's only `cap="all"` sits on
/// `slideLayout3`'s title while those runs use layouts 2 and 13. So no
/// corpus fixture exercises the length change today; it is handled by
/// construction here and pinned by its own unit test rather than left to
/// be discovered later.
///
/// [`CapsKind::Small`] deliberately returns the text **unchanged**.
/// Real small caps render originally-lowercase letters as reduced-height
/// capitals, which needs either the font's own `smcp` feature or a
/// synthesized second size — neither exists in this engine. Upper-casing
/// them instead would paint them at full height, a visibly wrong answer
/// dressed as support. It is one single occurrence in the entire corpus,
/// and stays honestly unimplemented.
/// Whether a run's text, **as it will be set**, is all capitals --
/// at least one cased letter and no lower-case one.
///
/// This is the key [`crate::fonts::typeface_width_scale_pct1000`] uses
/// to choose between a family's capital and lower-case width ratios, and
/// it deliberately asks about the painted glyphs rather than about
/// `a:rPr@cap`: a run typed in capitals sets exactly the glyphs a
/// capitalised one does, and wants exactly the same correction. By the
/// time a [`ResolvedTextRun`] exists its `text` has already had
/// [`apply_caps`] run over it, so this reads the final string.
///
/// An uncased run -- digits, punctuation, CJK -- answers `false`, which
/// routes it to the lower-case ratio. That is the right default and not
/// a guess: every family's single measured ratio was taken over
/// mixed-case corpus text, so `false` is the number those rows already
/// carry.
#[must_use]
pub fn text_is_all_caps(text: &str) -> bool {
    let mut saw_cased = false;
    for c in text.chars() {
        if c.is_lowercase() {
            return false;
        }
        saw_cased |= c.is_uppercase();
    }
    saw_cased
}

pub(crate) fn apply_caps(text: &str, caps: CapsKind) -> std::borrow::Cow<'_, str> {
    match caps {
        CapsKind::All => std::borrow::Cow::Owned(text.to_uppercase()),
        CapsKind::None | CapsKind::Small => std::borrow::Cow::Borrowed(text),
    }
}

/// A bag-preserved `a:lstStyle`'s own `a:lvlNpPr` **bullet-kind** element
/// at `level` (`a:buNone`/`a:buChar`/`a:buAutoNum`, first in document
/// order per ECMA's own "exactly one of" choice group) — the
/// placeholder-chain **bullet** tier's per-shape extraction
/// ([`resolve_slide_paragraph_bullets_with_chain`]'s own doc comment has
/// the real fixture bug: a layout-authored `<a:buNone/>` must beat the
/// master `p:txStyles` bodyStyle's own `buChar`, exactly like every other
/// closer-tier-wins property here). An authored `a:buNone` resolves
/// `Some(BulletKind::None)` — a real, explicit "no bullet", distinct from
/// this function's `None` ("this level says nothing about bullets, keep
/// walking"). String-scanned within the level entry's own span, same
/// navigation as this family's other readers — `a:buChar`/`a:buNone`/
/// `a:buAutoNum` never nest deeper than the level entry's own direct
/// children in real, conformant XML (the same reasoning
/// [`master_tx_style_bullet`]'s own doc comment records for its
/// RawTree-side sibling).
fn lst_style_lvl_bullet_kind(body_bag: &UnknownBag, level: u8) -> Option<BulletKind> {
    let (text, start, end) = lst_style_lvl_span(body_bag, level)?;
    let lvl_text = &text[start..end];
    let bu_none = find_tag_start(lvl_text, "buNone");
    let bu_char = find_tag_start(lvl_text, "buChar");
    let bu_auto_num = find_tag_start(lvl_text, "buAutoNum");
    let first = [
        bu_none.map(|p| (p, 0u8)),
        bu_char.map(|p| (p, 1u8)),
        bu_auto_num.map(|p| (p, 2u8)),
    ]
    .into_iter()
    .flatten()
    .min_by_key(|&(p, _)| p)?;
    match first {
        (_, 0) => Some(BulletKind::None),
        (p, 1) => extract_own_attr(lvl_text, p, "char").map(BulletKind::Char),
        (p, _) => extract_own_attr(lvl_text, p, "type").map(|scheme| {
            let start_at = extract_own_attr(lvl_text, p, "startAt").and_then(|s| s.parse().ok());
            BulletKind::AutoNum { scheme, start_at }
        }),
    }
}

/// A bag-preserved `a:lstStyle`'s own `a:lvlNpPr/a:buFont@typeface` at
/// `level` — [`lst_style_lvl_bullet_kind`]'s font sibling, walked
/// independently of it (same independence [`master_tx_style_bullet`]
/// already gives the pair one tier further out).
fn lst_style_lvl_bullet_font(body_bag: &UnknownBag, level: u8) -> Option<String> {
    let (text, start, end) = lst_style_lvl_span(body_bag, level)?;
    let lvl_text = &text[start..end];
    let bu_font = find_tag_start(lvl_text, "buFont")?;
    extract_own_attr(lvl_text, bu_font, "typeface")
}

/// A bag-preserved `a:lstStyle`'s own `a:lvlNpPr` bullet-SIZE element at
/// `level` -- `a:buSzPct`, `a:buSzPts` or `a:buSzTx` (ECMA's "exactly one of"
/// choice group, first in document order) -- as the same unconverted
/// [`PctOrPts`] a paragraph's own direct `a:buSzPct`/`a:buSzPts` resolves
/// to. `a:buSzTx` ("the bullet follows the text") is an explicit 100%, and
/// a CLOSER tier's must beat a further one's percentage rather than fall
/// through to it, so it resolves `Some(Pct(100_000))`, not `None`.
///
/// [`lst_style_lvl_bullet_kind`]'s size sibling, walked independently of
/// it exactly as [`lst_style_lvl_bullet_font`] and
/// [`lst_style_lvl_bullet_color`] are.
fn lst_style_lvl_bullet_size(body_bag: &UnknownBag, level: u8) -> Option<PctOrPts> {
    let (text, start, end) = lst_style_lvl_span(body_bag, level)?;
    let lvl_text = &text[start..end];
    let pct = find_tag_start(lvl_text, "buSzPct");
    let pts = find_tag_start(lvl_text, "buSzPts");
    let tx = find_tag_start(lvl_text, "buSzTx");
    let first = [
        pct.map(|p| (p, 0u8)),
        pts.map(|p| (p, 1u8)),
        tx.map(|p| (p, 2u8)),
    ]
    .into_iter()
    .flatten()
    .min_by_key(|&(p, _)| p)?;
    match first {
        (p, 0) => extract_own_attr(lvl_text, p, "val")?
            .parse()
            .ok()
            .map(PctOrPts::Pct),
        (p, 1) => extract_own_attr(lvl_text, p, "val")?
            .parse()
            .ok()
            .map(PctOrPts::Pts),
        _ => Some(PctOrPts::Pct(100_000)),
    }
}

/// A bag-preserved `a:lstStyle`'s own `a:lvlNpPr/a:buClr` colour at
/// `level` — [`lst_style_lvl_bullet_kind`]'s colour sibling, walked
/// independently of it exactly as [`lst_style_lvl_bullet_font`] is.
///
/// **The real fixture this tier closes.**
/// `Test_Examples/pptx/poi_customGeo.pptx` slide22's body placeholder
/// authors no colour of its own at all; its `slideLayout14`'s matching
/// placeholder authors `<a:lstStyle><a:lvl1pPr><a:buClr><a:schemeClr
/// val="accent4"/></a:buClr>`, and that theme's `accent4` is `8064A2`.
/// The real PowerPoint export paints that slide's five list markers in
/// ink measured at RGB(128,100,162) — exactly `8064A2` — against body
/// text measured at RGB(0,0,0). Without this tier a marker falls back to
/// its paragraph's own text colour and comes out black.
fn lst_style_lvl_bullet_color(body_bag: &UnknownBag, level: u8) -> Option<ColorValue> {
    let (text, start, end) = lst_style_lvl_span(body_bag, level)?;
    let lvl_text = &text[start..end];
    let bu_clr = find_tag_start(lvl_text, "buClr")?;
    let close = find_tag_close(lvl_text, bu_clr, "buClr")?;
    scanned_color_value(&lvl_text[bu_clr..close])
}

/// The one `EG_ColorChoice` child inside an already-narrowed colour
/// wrapper's own span, read by the same string scan the rest of this
/// family uses.
///
/// **Base colour only — no LR-A2 transform-op chain.** The typed
/// [`ColorSpec`] path has [`run_color_transform_ops`] for that, but it
/// keys off an arena index into the `RawTree` a spec was lifted from,
/// and these inherited tiers have no such spec: a layout's or master's
/// `a:lstStyle` survives only as preserved text in an [`UnknownBag`].
/// Narrower than ECMA, and deliberately so rather than silently: every
/// `a:buClr` reachable from a corpus slide that has a PowerPoint export
/// is a bare `<a:srgbClr val="…"/>` or `<a:schemeClr val="…"/>` with no
/// transform children at all, so nothing measurable is lost here today.
/// `a:hslClr`/`a:scrgbClr` resolve to [`None`] exactly as
/// [`color_value_rgb`] already leaves them.
fn scanned_color_value(span: &str) -> Option<ColorValue> {
    if let Some(p) = find_tag_start(span, "srgbClr") {
        return extract_own_attr(span, p, "val").map(ColorValue::Srgb);
    }
    if let Some(p) = find_tag_start(span, "schemeClr") {
        return extract_own_attr(span, p, "val").map(ColorValue::Scheme);
    }
    if let Some(p) = find_tag_start(span, "prstClr") {
        return extract_own_attr(span, p, "val").map(ColorValue::Preset);
    }
    if let Some(p) = find_tag_start(span, "sysClr") {
        return extract_own_attr(span, p, "val").map(|name| ColorValue::Sys {
            name,
            last_clr: extract_own_attr(span, p, "lastClr"),
        });
    }
    None
}

/// One paragraph's own resolved `a:pPr` bullet triple —
/// [`xenon_model::tree::ParaProps::bullet`]/`bullet_size`/`bullet_font`,
/// resolved together since painting a [`BulletKind::Char`] bullet needs
/// all three in hand at once (kind decides *whether*/*what* glyph to
/// paint; size/font decide *how*).
///
/// **Direct `a:pPr` attribute only, no chain** — same narrow-first-slice
/// posture [`ResolvedParagraphAlign`]/[`ResolvedParagraphSpacing`] both
/// already take: no `p:lstStyle`/placeholder/master `a:buChar`/`a:buSzPct`/
/// `a:buFont` chain is walked here, direct-on-this-paragraph authoring
/// only. [`Self::kind`] being `None` covers **both** "nothing authored on
/// this paragraph" and an authored `a:buNone` alike — both mean "paint no
/// bullet for this paragraph", the one distinction this narrower type
/// does not preserve (a caller that needs to tell them apart still has
/// [`xenon_model::tree::ParaProps::bullet`] itself, one level up).
///
/// **`BulletKind::AutoNum` carries no number of its own.** The
/// constraint this type's own doc comment used to record — "auto-numbered
/// bullets need list-level counter state across sibling paragraphs this
/// resolver, scoped to one paragraph at a time, has no way to track" — is
/// still exactly true *here*, and is why [`Self::kind`] still holds only
/// the authored `@type`/`@startAt` pair and never a resolved index. What
/// changed is **where** that state is reachable, not whether the
/// constraint holds: [`crate::render::build_glyph_runs`] is handed the
/// whole slide-wide `Vec<ResolvedParagraphBullet>` at once, in shape then
/// paragraph order, so it can run the per-`(shape, level)` counter this
/// per-paragraph pass cannot — see its own auto-number pre-pass for the
/// measured counter rules. [`Self::level`] exists to feed that pre-pass.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedParagraphBullet {
    /// The owning shape's identity — same identity space as
    /// [`ResolvedParagraphAlign::shape_id`].
    pub shape_id: ObjectId,
    /// Same "real document index, every paragraph gets an entry" posture
    /// as [`ResolvedParagraphAlign::paragraph_index`].
    pub paragraph_index: u32,
    /// `a:buNone`/`a:buChar`/`a:buAutoNum`'s own resolved kind, or `None`
    /// when nothing authored here resolves one (see this type's own doc
    /// comment for why an authored `a:buNone` is not distinguished from
    /// absence at this type's own granularity).
    pub kind: Option<BulletKind>,
    /// `a:buSzPct`/`a:buSzPts`, unconverted (same "raw `PctOrPts`, caller
    /// converts against its own reference size" posture
    /// [`ResolvedParagraphSpacing::space_before`]'s own doc comment
    /// documents) — `None` when absent, meaning "100% of this paragraph's
    /// own reference run size", not a fabricated value.
    pub size: Option<PctOrPts>,
    /// `a:buFont@typeface`, verbatim — `None` when absent, meaning "this
    /// paragraph's own first run's own resolved font", the same
    /// ECMA-inheritance rule [`Self::size`]'s own "100% of the reference
    /// run" default follows.
    pub font_typeface: Option<String>,
    /// `a:pPr@lvl` (absent = `0`) — the outline level this paragraph sits
    /// at, carried here because a [`BulletKind::AutoNum`] list counter is
    /// scoped **per level**, not per text body: a level-1 numbered list
    /// nested under a level-0 bulleted paragraph starts again at 1 rather
    /// than continuing the level-0 sequence.
    ///
    /// Measured on `Test_Examples/pptx/poi_alterman_security.pptx`
    /// slide9 against its real PowerPoint export: its one `Rectangle 3`
    /// body holds a level-0 `a:buChar` paragraph ("The government has TWO
    /// LOA classifications:") followed by two level-1
    /// `a:buAutoNum type="arabicPeriod"` paragraphs, and the export
    /// numbers those two **1.** and **2.** — the level-0 paragraph above
    /// them neither contributes to nor resets that count.
    pub level: u8,
    /// `a:buClr`, already resolved against this slide's own colour map
    /// and theme scheme — `None` when no tier authors one, meaning "this
    /// paragraph's own first run's own colour", the same
    /// ECMA-inheritance rule [`Self::size`] and [`Self::font_typeface`]
    /// both already default to.
    ///
    /// **That default is not a fallback for a missing feature — it is the
    /// measured rule.** `Test_Examples/pptx/poi_alterman_security.pptx`
    /// slide9 authors no `a:buClr` anywhere in its chain, and its real
    /// PowerPoint export paints the first marker blue and the second red,
    /// each matching its own paragraph's own run colour exactly.
    /// `a:buClr` overrides that, and
    /// [`lst_style_lvl_bullet_color`]'s own doc comment carries the export
    /// that measures it.
    ///
    /// Populated only by [`resolve_slide_paragraph_bullets_with_chain`];
    /// always `None` from the narrower
    /// [`resolve_slide_paragraph_bullets`], which takes no colour map or
    /// scheme to resolve one against — the same "the chain superset owns
    /// the inherited tiers" split this pair of functions already has for
    /// kind and font.
    pub color: Option<ResolvedColor>,
}

/// Resolve every shape's own every-paragraph `a:pPr` bullet triple — see
/// [`ResolvedParagraphBullet`]'s own doc comment for the exact scope. Same
/// shape traversal and one-entry-per-paragraph-including-empty-ones
/// posture as [`resolve_slide_paragraph_aligns`].
#[must_use]
pub fn resolve_slide_paragraph_bullets(tree: &ShapeTree) -> Vec<ResolvedParagraphBullet> {
    let mut out = Vec::new();
    collect_paragraph_bullets(&tree.shapes, &mut out);
    out
}

fn collect_paragraph_bullets(nodes: &[ShapeNode], out: &mut Vec<ResolvedParagraphBullet>) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                out.extend(resolve_shape_paragraph_bullets(s));
            }
            ShapeNode::Group(g) => collect_paragraph_bullets(&g.children, out),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

fn resolve_shape_paragraph_bullets(shape: &Shape) -> Vec<ResolvedParagraphBullet> {
    let Some(body) = shape.body.as_ref() else {
        return Vec::new();
    };
    body.paragraphs
        .iter()
        .enumerate()
        .filter_map(|(pi, para)| {
            let paragraph_index = u32::try_from(pi).ok()?;
            let props = para.props.as_ref();
            let kind = props
                .and_then(|p| p.bullet.as_ref())
                .map(|b| b.kind.clone());
            let size = props.and_then(|p| p.bullet_size).map(|s| s.value);
            let font_typeface = props
                .and_then(|p| p.bullet_font.as_ref())
                .map(|f| f.typeface.clone());
            let level = props.and_then(|p| p.level).unwrap_or(0);
            Some(ResolvedParagraphBullet {
                shape_id: shape.id,
                paragraph_index,
                kind,
                size,
                font_typeface,
                level,
                // See `ResolvedParagraphBullet::color`: resolving one
                // needs a colour map and theme scheme this narrower
                // entry point is not given.
                color: None,
            })
        })
        .collect()
}

/// [`resolve_slide_paragraph_bullets`], extended with the bullet
/// inheritance chain, closest-wins: the paragraph's own direct bullet
/// authoring, else the owning shape's own `p:txBody/a:lstStyle` level
/// entry ([`lst_style_lvl_bullet_kind`]), else — for a placeholder shape
/// — the matching **layout**, then **master**, placeholder shape's own
/// `a:lstStyle` level entry (the identical
/// [`xenon_layout::placeholder::resolve_placeholder_property`] walk every
/// other placeholder text-property tier rides), else the master
/// `p:txStyles` tier ([`master_tx_style_bullet`] — the tier this function
/// originally shipped with, for `Test_Examples/pptx/
/// poi_2411-Performance_Up.pptx` slide13's own three master-bulleted body
/// paragraphs).
///
/// **The real fixture bug the placeholder tiers close**
/// (`Test_Examples/pptx/poi_bug58144-headers-footers-2007.pptx` slide1,
/// pixel-verified against its real PowerPoint export): its `subTitle`
/// placeholder's slideLayout authors `<a:lvl1pPr ...><a:buNone/>` — an
/// explicit, closer-tier "no bullet here" — while the master `p:txStyles`
/// `bodyStyle` (the `subTitle` type-class's own list) authors a real
/// `buChar`. With only the `p:txStyles` tier in the chain, that master
/// bullet leaked through and painted a spurious glyph at the subtitle's
/// own left edge (measured ink at x=23, in a band real PowerPoint leaves
/// empty); the layout's own `a:buNone` must win, the same closer-tier
/// precedence every other property category here follows. An authored
/// `a:buNone` at ANY tier resolves `Some(BulletKind::None)` and stops the
/// walk — distinct from a tier with no bullet-kind element at all
/// (`None`, keep walking).
///
/// `a:buFont` and `a:buSzPct`/`a:buSzPts`/`a:buSzTx` resolve through the
/// same tiers independently of which tier supplied `kind`
/// ([`master_tx_style_bullet_size`] has the real fixture the size needed).
/// Every `None`
/// argument skips exactly that tier's lookup, so `(tree, None, None,
/// None)` degrades to [`resolve_slide_paragraph_bullets`] plus the
/// own-`a:lstStyle` tier (which reads the shape's own body, no chain
/// input needed).
#[must_use]
pub fn resolve_slide_paragraph_bullets_with_chain(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<ResolvedParagraphBullet> {
    let mut out = Vec::new();
    collect_paragraph_bullets_with_chain(
        &tree.shapes,
        layout_tree,
        master_shape_tree,
        master_tree,
        clr_map,
        scheme,
        &mut out,
    );
    out
}

fn collect_paragraph_bullets_with_chain(
    nodes: &[ShapeNode],
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    out: &mut Vec<ResolvedParagraphBullet>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                out.extend(resolve_shape_paragraph_bullets_with_chain(
                    s,
                    layout_tree,
                    master_shape_tree,
                    master_tree,
                    clr_map,
                    scheme,
                ));
            }
            ShapeNode::Group(g) => {
                collect_paragraph_bullets_with_chain(
                    &g.children,
                    layout_tree,
                    master_shape_tree,
                    master_tree,
                    clr_map,
                    scheme,
                    out,
                );
            }
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

fn resolve_shape_paragraph_bullets_with_chain(
    shape: &Shape,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<ResolvedParagraphBullet> {
    let Some(body) = shape.body.as_ref() else {
        return Vec::new();
    };
    body.paragraphs
        .iter()
        .enumerate()
        .filter_map(|(pi, para)| {
            let paragraph_index = u32::try_from(pi).ok()?;
            let props = para.props.as_ref();
            let level = props.and_then(|p| p.level).unwrap_or(0);
            let direct_kind = props
                .and_then(|p| p.bullet.as_ref())
                .map(|b| b.kind.clone());
            let direct_font = props
                .and_then(|p| p.bullet_font.as_ref())
                .map(|f| f.typeface.clone());
            // `a:buSzPct`/`a:buSzPts`/`a:buSzTx`, walked over the SAME
            // tiers as `a:buClr` below and independently of `kind`:
            // this paragraph's own, then the owning shape's own
            // `a:lstStyle` level entry, then -- for a placeholder -- the
            // layout's and then the master's matching placeholder, then
            // the master `p:txStyles` tier. Direct-only before this, so
            // a master that authors `buSzPct 80000` painted at 100%.
            let size = props
                .and_then(|p| p.bullet_size)
                .map(|s| s.value)
                .or_else(|| lst_style_lvl_bullet_size(&body.unknown, level))
                .or_else(|| {
                    shape.ph.as_ref().and_then(|ph| {
                        xenon_layout::placeholder::resolve_placeholder_property(
                            ph,
                            layout_tree,
                            master_shape_tree,
                            |candidate| {
                                lst_style_lvl_bullet_size(&candidate.body.as_ref()?.unknown, level)
                            },
                        )
                        .map(|(size, _level)| size)
                    })
                })
                .or_else(|| {
                    shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                        master_tx_style_bullet_size(mt, ph.ph_type.as_deref(), level)
                    })
                });
            // `a:buClr`, walked over the SAME tiers as `a:buFont` and
            // independently of which one supplied `kind` -- ECMA makes
            // the three siblings of one `a:pPr`, not a package that
            // travels together. Closest-wins: this paragraph's own
            // `a:buClr`, then the owning shape's own `a:lstStyle` level
            // entry, then -- for a placeholder -- the layout's and then
            // the master's matching placeholder, then the master
            // `p:txStyles` tier.
            //
            // Deliberately NOT short-circuited on `direct_kind`: a
            // paragraph that authors its own `a:buAutoNum` while
            // inheriting its colour from the layout is exactly
            // `poi_customGeo.pptx` slide22, the fixture
            // `lst_style_lvl_bullet_color` carries the measurement for.
            let master_color_value = shape
                .ph
                .as_ref()
                .zip(master_tree)
                .and_then(|(ph, mt)| {
                    master_tx_style_bullet_color(mt, ph.ph_type.as_deref(), level)
                });
            let color = props
                .and_then(|p| p.bullet_clr.as_ref())
                .map(|spec| spec.value.clone())
                .or_else(|| lst_style_lvl_bullet_color(&body.unknown, level))
                .or_else(|| {
                    shape.ph.as_ref().and_then(|ph| {
                        xenon_layout::placeholder::resolve_placeholder_property(
                            ph,
                            layout_tree,
                            master_shape_tree,
                            |candidate| {
                                lst_style_lvl_bullet_color(
                                    &candidate.body.as_ref()?.unknown,
                                    level,
                                )
                            },
                        )
                        .map(|(value, _level)| value)
                    })
                })
                .or(master_color_value)
                .and_then(|value| color_value_rgb(&value, clr_map, scheme))
                .map(|rgb| ResolvedColor {
                    r: rgb.r,
                    g: rgb.g,
                    b: rgb.b,
                    a: 255,
                });
            let (kind, font_typeface) = if direct_kind.is_some() {
                (direct_kind, direct_font)
            } else {
                let (master_kind, master_font) = shape
                    .ph
                    .as_ref()
                    .zip(master_tree)
                    .map(|(ph, mt)| master_tx_style_bullet(mt, ph.ph_type.as_deref(), level))
                    .unwrap_or((None, None));
                let kind = lst_style_lvl_bullet_kind(&body.unknown, level)
                    .or_else(|| {
                        shape.ph.as_ref().and_then(|ph| {
                            xenon_layout::placeholder::resolve_placeholder_property(
                                ph,
                                layout_tree,
                                master_shape_tree,
                                |candidate| {
                                    lst_style_lvl_bullet_kind(
                                        &candidate.body.as_ref()?.unknown,
                                        level,
                                    )
                                },
                            )
                            .map(|(kind, _level)| kind)
                        })
                    })
                    .or(master_kind);
                let font = direct_font
                    .or_else(|| lst_style_lvl_bullet_font(&body.unknown, level))
                    .or_else(|| {
                        shape.ph.as_ref().and_then(|ph| {
                            xenon_layout::placeholder::resolve_placeholder_property(
                                ph,
                                layout_tree,
                                master_shape_tree,
                                |candidate| {
                                    lst_style_lvl_bullet_font(
                                        &candidate.body.as_ref()?.unknown,
                                        level,
                                    )
                                },
                            )
                            .map(|(font, _level)| font)
                        })
                    })
                    .or(master_font);
                (kind, font)
            };
            Some(ResolvedParagraphBullet {
                shape_id: shape.id,
                paragraph_index,
                kind,
                size,
                font_typeface,
                level,
                color,
            })
        })
        .collect()
}

/// Convert one `a:lnSpc`/`a:spcBef`/`a:spcAft` [`PctOrPts`] value to EMU,
/// given the paragraph's own reference size (its first run's resolved
/// `sz_centipt`) — `Pts` is already absolute (centipoints, the same unit
/// `sz_centipt` uses, so `* 127` to EMU exactly matches how font size
/// converts); `Pct` (Pct1000) is a percentage of the same one-line-height
/// approximation this module's own flat per-line stacking already uses
/// elsewhere (`ppem` as one line's height — SPEC-04's own LR-A3 step 4
/// names the *real* basis as `ascent+descent+lineGap`, not available at
/// this resolver's layer without per-run font metrics; `Pct` values are
/// authored far less often than `Pts` in real decks, so this narrower
/// approximation is the pragmatic first slice, not a claimed-exact
/// match). Negative results (a pathological negative `Pts`) clamp to
/// zero -- REL-REQ-5: spacing must never push a line *upward* past its
/// predecessor.
///
/// Two distinct callers reuse this same conversion for two distinct
/// purposes, since ECMA gives `a:lnSpc`'s `spcPct`/`spcPts` children the
/// identical `Pct`/`Pts` shape and semantics as `a:spcBef`/`a:spcAft`'s:
/// `crate::render::build_glyph_runs`'s `para_gaps` accumulation treats
/// this function's return as an inter-paragraph *gap* (`a:spcBef`/
/// `a:spcAft`); that same function's own per-line pitch instead treats
/// it as an *absolute single-line baseline-to-baseline advance*
/// (`a:lnSpc`), overriding the unauthored-case default
/// ([`default_line_pitch_emu`]) outright — this function itself has no
/// opinion on which; it only ever converts the raw spec to EMU.
///
/// **`Pct`'s base is the LINE HEIGHT (1.2em), not the font size (1.0em)
/// — measured against two real PowerPoint exports, for both callers
/// independently.** ECMA calls `a:spcPct` a percentage of "the line", and
/// PowerPoint's own "100%" line spacing is *single* spacing, which is the
/// same ~1.2em figure [`default_line_pitch_emu`] was separately
/// calibrated to. Reading it as a percentage of 1.0em made every
/// percentage-authored spacing ~17% too tight.
///
/// **Evidence 1 — `a:lnSpc`** (`Test_Examples/pptx/
/// poi_LIBRE_OFFICE-100610-0.pptx` slide1, "CustomShape 2"): four
/// consecutive `sz="2400"` paragraphs, each authoring `<a:lnSpc><a:spcPct
/// val="100000"/></a:lnSpc>`, with **no** `a:spcBef`/`a:spcAft` anywhere
/// and **no** `p:txStyles` in either of that deck's masters — so the
/// paragraph-to-paragraph advance is purely `a:lnSpc`. At 1280x720
/// (9525 EMU/px) the two readings predict 32.00px (1.0em) and 38.40px
/// (1.2em). The real export measures **38 and 39px**; this engine
/// measured **32 and 32px** before this change.
///
/// **Evidence 2 — `a:spcBef`**, checked separately rather than assumed to
/// share a base (`Test_Examples/pptx/
/// poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
/// slide1): two consecutive `sz="2400"` paragraphs each authoring
/// `<a:spcBef><a:spcPct val="50000"/></a:spcBef>`, no `a:lnSpc`. Advance
/// = default pitch + gap, predicting 54.4px (1.0em gap) or 57.6px (1.2em
/// gap). The real export measures **58px**; this engine measured 55px.
/// That deck's own unspaced 14pt lines measure 22-23px against
/// `default_line_pitch_emu`'s 22.4px prediction, independently confirming
/// the 1.2em pitch model the gap arithmetic rests on.
///
/// Computed as one unreduced fraction (`sz * 127 * 6 * pct / (5 *
/// 100000)`) rather than by calling [`default_line_pitch_emu`] and
/// scaling its result, so there is exactly **one** [`round_emu`] site and
/// no intermediate rounding — App K B.46's own discipline.
#[must_use]
pub fn spacing_to_emu(spec: PctOrPts, reference_sz_centipt: i32) -> i64 {
    let emu = match spec {
        PctOrPts::Pts(centipt) => i64::from(centipt) * 127,
        PctOrPts::Pct(pct1000) => {
            let sz_emu = i64::from(reference_sz_centipt) * 127;
            round_emu(i128::from(sz_emu) * 6 * i128::from(pct1000), 5 * 100_000)
        }
    };
    emu.max(0)
}

/// The engine's default single-line baseline-to-baseline advance
/// ("pitch"), in EMU, for a line whose paragraph authors no `a:lnSpc`
/// anywhere: **1.2em of the line's own size** (`sz_centipt * 127 * 6/5`,
/// [`round_emu`]-rounded for a non-multiple-of-5 size).
///
/// 1.2 is a measured value, not ECMA prose: a real PowerPoint PNG export
/// of `Test_Examples/pptx/poi_aascu.org_workarea_downloadasset.aspx_
/// id=5864.pptx` slide1 (a Times New Roman text box authoring no
/// `a:lnSpc`/`a:spcBef`/`a:spcAft` at any level) steps its baselines by
/// 54-55px for 34pt lines, 44.8px for its 28pt blank spacer, and 38.4px
/// for its 24pt line — all 1.2 x the line's own em within +-2px, where
/// the previous flat 1.0em-per-line model measurably undershot every
/// step (its compounding error placed that fixture's fifth paragraph
/// ~128px too high). The font-metric alternative (Times New Roman's
/// `hhea` ascent+descent+lineGap = 1.15em) measurably undershoots the
/// same export, so the flat measured ratio is kept — deliberately **not**
/// per-font — until a fixture demonstrates a font-dependent pitch.
///
/// Callers that have a resolved [`TextInsets`] in hand additionally scale
/// this by [`TextInsets::line_spacing_pct1000`] (PowerPoint's own
/// built-in 85% title line spacing — that field's own doc comment) —
/// deliberately not folded in here so this stays a pure size-to-pitch
/// conversion, usable where no insets exist.
#[must_use]
pub fn default_line_pitch_emu(sz_centipt: i32) -> i64 {
    let sz_emu = i64::from(sz_centipt) * 127;
    round_emu(i128::from(sz_emu) * 6, 5)
}

/// PowerPoint's own **render-time** super/subscript glyph shrink, as a
/// Pct1000 of the run's authored `sz`.
///
/// Measured, not inferred from the spec — and the measurement is what
/// makes this legitimate, because ECMA's `a:rPr@baseline` genuinely
/// carries no size-scale semantics. The decisive fixture is
/// `Test_Examples/pptx/poi_aascu.org_workarea_downloadasset.aspx_
/// id=5864.pptx` slide1, whose "A 21<sup>st</sup> Century" paragraph
/// authors its superscript run at **`sz="3400"`, byte-identical to the
/// `sz="3400"` of the "A 21" run beside it**, differing only by
/// `baseline="30000"`. The file therefore records no size reduction at
/// all, yet PowerPoint's own COM PNG export renders that run visibly
/// smaller than its neighbour: measured against the same export at
/// 960x720, the `"st"` pair spans **22px** where this engine drew
/// **32px** (0.688), and its `"t"` stands **17px** where this engine drew
/// **26px** (0.654). A shrink that appears in PowerPoint's pixels but not
/// in the file's bytes can only be applied at render time, which is
/// exactly what this constant reproduces.
///
/// 65% is Office's own long-standing super/subscript ratio and sits
/// inside the measurement's own error bar: at a 22px advance a single
/// pixel is ~4.5%, so 0.688 and 0.654 bracket it rather than contradict
/// it.
///
/// **The raise is deliberately NOT scaled with the glyphs.** The same
/// export puts the superscript's own baseline 14px above the line's, and
/// `baseline="30000"` of the *authored* 34pt em is 13.6px — so PowerPoint
/// offsets by a fraction of the run's original size while drawing the
/// glyphs at 65% of it. [`super_sub_adjust`] preserves that by
/// compensating the percentage, so this stays a scale-only change.
pub const SUPER_SUB_SIZE_PCT1000: i32 = 65_000;

/// A super/subscripted run's own **shaping** size and its **compensated**
/// baseline-shift percentage — the pair every glyph-emitting site needs
/// to render `a:rPr@baseline` the way PowerPoint does.
///
/// Returns `(shaping_sz_centipt, shift_pct1000)`:
///
/// * `shaping_sz_centipt` is [`SUPER_SUB_SIZE_PCT1000`] of the authored
///   size, and is what the run's glyphs must be **shaped, measured and
///   painted** at — all three, together. Shaping alone would shrink the
///   outlines while leaving full-size advances, opening a gap after the
///   run; measuring alone would wrap on widths nothing draws at.
///
/// * `shift_pct1000` is the authored percentage re-expressed against that
///   *smaller* em, so the absolute raise is unchanged. The consumer
///   (`xenon_raster::render::paint_glyph_run`) computes the offset as
///   `pct / 100_000 * ppem`, and `ppem` there now derives from the shrunk
///   size — so handing it the authored 30000 would silently shrink the
///   raise along with the glyphs. Computed from the two sizes' own ratio
///   rather than from the constant, so integer rounding in the size
///   cannot leak into the offset.
///
/// A run with no shift (`baseline_shift_pct1000 == 0`, overwhelmingly the
/// common case) is returned **completely untouched** — same size, same
/// zero — so this can be threaded through every glyph site without
/// perturbing a single ordinary run's pixels.
#[must_use]
pub fn super_sub_adjust(sz_centipt: i32, baseline_shift_pct1000: i32) -> (i32, i32) {
    if baseline_shift_pct1000 == 0 || sz_centipt <= 0 {
        return (sz_centipt, baseline_shift_pct1000);
    }
    let scaled = (i64::from(sz_centipt) * i64::from(SUPER_SUB_SIZE_PCT1000) + 50_000) / 100_000;
    // At least 1 centipoint: a size that rounded to zero would make the
    // run vanish and make the compensation below a division by zero.
    let shaping = scaled.clamp(1, i64::from(i32::MAX));
    // pct' = pct * authored / shaping, so pct'/100000 * shaping_em
    // reproduces pct/100000 * authored_em exactly. Symmetric rounding
    // keeps a subscript's own negative shift the mirror of the
    // equivalent superscript's.
    let num = i64::from(baseline_shift_pct1000) * i64::from(sz_centipt);
    let compensated = if num >= 0 {
        (num + shaping / 2) / shaping
    } else {
        (num - shaping / 2) / shaping
    };
    (
        shaping as i32,
        compensated.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    )
}

/// [`ColorValue`]'s base-color match, shared by [`resolve_run_color`] and
/// [`resolve_run_color_full`] so the two functions can't drift on which
/// variants they each recognize. Covers [`ColorValue::Srgb`] (direct hex),
/// [`ColorValue::Scheme`] (via `clr_map`/`scheme`, the same
/// [`resolve_scheme_color_name`] the shape-fill resolvers already use),
/// [`ColorValue::Preset`], and [`ColorValue::Sys`] (its own `last_clr` hex
/// fallback — no live system-color source, same posture every other
/// `sysClr` reader in this crate already takes). [`ColorValue::Hsl`]/
/// [`ColorValue::ScRgb`] are **not** reached (`None`) — a documented,
/// narrow-first-slice gap, not a parse failure.
fn color_value_rgb(
    value: &ColorValue,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<crate::theme::Rgb> {
    match value {
        ColorValue::Srgb(hex) => parse_hex_rgb(hex),
        ColorValue::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme),
        ColorValue::Preset(name) => preset_color_rgb(name),
        ColorValue::Sys { last_clr, .. } => last_clr.as_deref().and_then(parse_hex_rgb),
        ColorValue::Hsl { .. } | ColorValue::ScRgb { .. } => None,
    }
}

/// Whether this run is a hyperlink -- it authors `a:rPr/a:hlinkClick`.
///
/// One predicate for the colour and the underline so the two cannot
/// disagree about what a link is. Reads the typed
/// [`xenon_model::tree::RunProps::hlink_click`] rather than rescanning
/// the raw bag, the same way `highlight` already does for its own lifted
/// field.
///
/// **A link with no target still styles.** `a:hlinkClick` with no `r:id`
/// is an action-only link (`ppaction://`, a jump to another slide), and
/// PowerPoint colours and underlines it exactly as it does an external
/// one -- the styling follows the element, not its destination.
fn run_is_hyperlink(run: &xenon_model::tree::Run) -> bool {
    run.r_pr.as_ref().is_some_and(|p| p.hlink_click.is_some())
}

/// Resolve a run's own `a:rPr/a:solidFill`'s base color ([`color_value_rgb`]
/// for exactly which [`ColorValue`] variants this reaches). No LR-A2
/// transform-op chain is applied even when the base resolves (`ColorSpec`
/// itself carries no transform-op children in the typed model — see that
/// type's own doc comment for why), and a bare, colorless run falls
/// straight to `None` here, never consulting the owning shape's own
/// `p:style/a:fontRef` — **see [`resolve_run_color_full`] for the
/// transform-chain- and style-ref-aware superset that closes both of those
/// gaps**; this function is kept, unchanged, as the narrower building
/// block every existing caller/test already depends on. `None` on no
/// `a:rPr`/no `a:solidFill`/an unresolvable base; callers substitute
/// [`DEFAULT_TEXT_COLOR`] themselves — never fabricated here.
#[must_use]
pub fn resolve_run_color(
    color_spec: Option<&ColorSpec>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let rgb = color_value_rgb(&color_spec?.value, clr_map, scheme)?;
    Some(ResolvedColor {
        r: rgb.r,
        g: rgb.g,
        b: rgb.b,
        a: 255,
    })
}

/// [`crate::theme::color_transform_ops_from_children`]'s caller for a
/// run's own lifted [`ColorSpec`]: `spec.at.node` is the arena index, in
/// `slide_tree`, of the `a:solidFill` element itself (the color WRAPPER —
/// [`ColorSpec`]'s own doc comment: "provenance among its own parent's
/// typed children", not the color-choice child's own index), so this
/// first finds that wrapper's one recognized color-choice child
/// (`a:schemeClr`/`a:srgbClr`/`a:sysClr`/`a:prstClr`/`a:hslClr`/
/// `a:scrgbClr` — the same six `EG_ColorChoice` alternatives
/// [`xenon_model::lift::color_choice_fields`] already matched at lift
/// time, so exactly one is always present when `spec` itself resolved to
/// `Some`) and reads *that* child's own transform-op children. Empty
/// (never a hard failure) whenever `spec.at.node` is out of range for
/// `slide_tree` — a real possibility, not just defensive paranoia: a
/// hand-built [`ColorSpec`] in a test carries a fake `at` (`node: 0`),
/// and even a real one is only valid against the *exact* `RawTree`
/// instance it was lifted from ([`xenon_model::tree::ChildRef::node`]'s
/// own doc comment) — degrading to "no transform chain found" rather than
/// panicking or fabricating ops either way, the same graceful-degrade
/// posture every other best-effort lookup in this crate takes.
fn run_color_transform_ops(slide_tree: &RawTree, spec: &ColorSpec) -> Vec<ColorTransformOp> {
    if spec.at.node >= slide_tree.len() {
        return Vec::new();
    }
    let RawKind::Element { children, .. } = &slide_tree.node(spec.at.node).kind else {
        return Vec::new();
    };
    for &child in children {
        let RawKind::Element { name, .. } = &slide_tree.node(child).kind else {
            continue;
        };
        if matches!(
            local_tag(name),
            b"schemeClr" | b"srgbClr" | b"sysClr" | b"prstClr" | b"hslClr" | b"scrgbClr"
        ) {
            return color_transform_ops_from_children(slide_tree, child);
        }
    }
    Vec::new()
}

/// [`resolve_run_color`], extended to close BOTH real, pixel-verified
/// `poi_pptx2svg.pptx` slide1 rendering-fidelity bugs that function's own
/// narrower scope left open — the run-color analog of
/// [`crate::theme::resolve_shape_fill_full`]/[`crate::theme::
/// resolve_shape_line_color_full`], now covering all three LR-A1 color
/// property categories (fill, line, text) on the same "direct wins, then
/// style-ref, then nothing" precedence with the same transform-chain
/// treatment:
///
/// 1. **The run's own direct `a:rPr/a:solidFill`, full LR-A2 transform
///    chain applied** ([`run_color_transform_ops`], `slide_tree`) — closes
///    the "brown" pangram-run bug: `<a:schemeClr val="accent2"><a:lumMod
///    val="50000"/></a:schemeClr>` previously resolved to the theme's raw,
///    untransformed accent2 (`C0504D`/rgb(192,80,77)); with the transform
///    chain applied it now resolves to the real, lumMod-50%-darkened
///    rgb(99,37,35) real PowerPoint itself renders.
/// 2. **Absent that, the owning shape's own `p:style/a:fontRef` color**
///    (`shape_bag`, [`crate::theme::resolve_shape_font_ref_color`]) —
///    closes the "POI" run bug: the oval shape's bare `<a:rPr lang="en-US"
///    dirty="0" smtClean="0"/>` run carries no color of its own at all,
///    but its owning shape's `p:style/a:fontRef` names `<a:schemeClr
///    val="lt1"/>` (this deck's "light 1" slot, white) — real
///    PowerPoint's own observed default for a colorless run, previously
///    never consulted at all.
/// 3. **`None`** — genuinely nothing resolves anywhere in the chain (a
///    shape with no `p:style` at all, plus a run with no color of its
///    own); callers substitute [`DEFAULT_TEXT_COLOR`] themselves, same
///    posture [`resolve_run_color`] already documents. Rare in practice —
///    every real `p:sp` PowerPoint itself authors carries a `p:style`
///    block.
///
/// `slide_tree: None` degrades tier 1 to base-color-only (exactly
/// [`resolve_run_color`]'s own behavior) — a caller with no raw tree at
/// hand loses only the transform-chain refinement, never the base color.
/// `shape_bag` with no `p:style/a:fontRef` (or no `p:style` at all)
/// degrades tier 2 to `None`, same as today.
#[must_use]
pub fn resolve_run_color_full(
    color_spec: Option<&ColorSpec>,
    slide_tree: Option<&RawTree>,
    shape_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    resolve_run_color_with_para_default(color_spec, None, slide_tree, shape_bag, clr_map, scheme)
}

/// [`resolve_run_color_full`] with ECMA-376's **paragraph default run
/// properties** tier (`a:pPr/a:defRPr/a:solidFill`, passed as the already-
/// narrowed `para_def_rpr_text` span) spliced in between its two existing
/// tiers, giving the full closest-wins chain:
///
/// 1. the run's own direct `a:rPr/a:solidFill`, transform chain applied;
/// 2. **the owning paragraph's own `a:pPr/a:defRPr/a:solidFill`**
///    ([`crate::theme::resolve_def_rpr_color_in`], same base-color +
///    LR-A2 transform composition);
/// 3. the owning shape's `p:style/a:fontRef` color.
///
/// **Why tier 2 sits above the shape's `a:fontRef`, not below it**: both
/// are defaults a run's own `a:rPr` overrides, so the question is only
/// which is *closer* to the run. `a:defRPr` is authored on that run's own
/// immediate parent paragraph; `p:style/a:fontRef` is a shape-wide
/// style-matrix reference one whole level further out. ECMA's text
/// property resolution is innermost-first, so the paragraph's own
/// explicit default wins. (`poi_bug63290.pptx`, the fixture that drove
/// this, cannot by itself distinguish the two orderings -- its shape is a
/// bare `p:sp` with no `p:style` at all, so tier 3 is vacuous there; the
/// ordering above is chosen on ECMA's nesting rule, and
/// `resolve_run_color_with_para_default_prefers_the_paragraph_default_
/// over_the_shape_font_ref` pins it directly rather than leaving it to
/// coincidence.)
///
/// `para_def_rpr_text: None` (no `a:pPr`, or no `a:defRPr` in it) makes
/// this behave exactly as [`resolve_run_color_full`] always did.
#[must_use]
pub fn resolve_run_color_with_para_default(
    color_spec: Option<&ColorSpec>,
    para_def_rpr_text: Option<&str>,
    slide_tree: Option<&RawTree>,
    shape_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    if let Some(spec) = color_spec {
        if let Some(rgb) = color_value_rgb(&spec.value, clr_map, scheme) {
            let ops = slide_tree
                .map(|t| run_color_transform_ops(t, spec))
                .unwrap_or_default();
            return Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &ops));
        }
    }
    if let Some(color) =
        para_def_rpr_text.and_then(|t| crate::theme::resolve_def_rpr_color_in(t, clr_map, scheme))
    {
        return Some(color);
    }
    resolve_shape_font_ref_color(shape_bag, clr_map, scheme)
}

/// One run's own `a:rPr/a:highlight`, fully resolved --
/// [`ResolvedTextRun::highlight`]'s producer.
///
/// Structurally identical to [`resolve_run_color_with_para_default`]'s
/// own tier 1 (base [`xenon_model::tree::ColorValue`] via
/// [`color_value_rgb`], then that color element's own LR-A2 transform-op
/// children via [`run_color_transform_ops`]), and for the same reason:
/// `a:highlight` and `a:solidFill` are both `CT_Color` wrappers around
/// the same `EG_ColorChoice`, so a `<a:highlight><a:schemeClr
/// val="accent4"><a:lumMod val="60000"/></a:schemeClr></a:highlight>`
/// has to resolve through exactly the same theme lookup and transform
/// chain a text color does. `Test_Examples/pptx/poi_text-highlight.pptx`
/// slide1 is the corpus deck that authors a themed (`a:schemeClr`)
/// highlight, alongside a literal `a:srgbClr` one -- without the shared
/// path the themed one would resolve to nothing.
///
/// **No fallback tiers** -- see [`ResolvedTextRun::highlight`]'s own doc
/// comment for why a placeholder/master chain is deliberately not walked
/// here. `None` when the color does not resolve at all (e.g. a `phClr`
/// with no style-matrix substitution source), never a fabricated one:
/// painting the wrong opaque box behind text is strictly worse than
/// painting none.
#[must_use]
pub fn resolve_run_highlight(
    spec: &ColorSpec,
    slide_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let rgb = color_value_rgb(&spec.value, clr_map, scheme)?;
    let ops = slide_tree
        .map(|t| run_color_transform_ops(t, spec))
        .unwrap_or_default();
    Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &ops))
}

/// Resolve every shape's own every-run text/size/color (recurses into
/// groups, same convention as [`crate::shape_kind::slide_path_kinds`]/
/// [`crate::shape_kind::slide_unpaintable_ids`]). A shape with no
/// `p:txBody` contributes no entries at all; a paragraph with an empty
/// `runs` list contributes no entry for itself specifically (see
/// [`ResolvedTextRun::paragraph_index`] for why its index still isn't
/// reused) — never a fabricated empty run. A paragraph with one or more
/// runs contributes exactly one [`ResolvedTextRun`] **per run**, each
/// with that run's own text/size/color (see [`ResolvedTextRun::
/// run_index`]'s own doc comment for the exact per-run scope this
/// supersedes a prior paragraph-composed slice with).
#[must_use]
pub fn resolve_slide_text_runs(
    tree: &ShapeTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<ResolvedTextRun> {
    resolve_slide_text_runs_inner(
        tree,
        None,
        None,
        None,
        None,
        None,
        clr_map,
        scheme,
        &FontScheme::default(),
    )
}

/// [`resolve_slide_text_runs`], but with **placeholder text-size
/// inheritance** (FIX-PLAN-001 §3.3/§3.4): when a run's own `a:rPr@sz`
/// is absent AND its shape has a `p:ph` link, the matching `p:txStyles`
/// entry on `master_tree` (`titleStyle`/`bodyStyle`/`otherStyle`, keyed
/// by placeholder type per ECMA-376's own convention — see
/// [`tx_style_name_for_ph_type`]) is consulted, at the run's own
/// paragraph's list level (`a:pPr@lvl`, absent = level 0), for an
/// `a:defRPr@sz` — before finally falling to the same title-aware
/// terminal default [`resolve_slide_text_runs`] itself falls to
/// ([`TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT`]/[`DEFAULT_SZ_CENTIPT`]).
/// Real corpus proof: `Test_Examples/pptx/poi_pptx2svg.pptx` slide1's
/// "Title 3" (`<p:ph type="title"/>`, no `sz` of its own) inherits its
/// real master's `<p:titleStyle><a:lvl1pPr><a:defRPr sz="4400"/>` — 44pt
/// (`docs/decisions/fix-plan-001-render-fidelity-defaults.tex` §3.3's own
/// real-file finding, closed here).
///
/// **The size chain's layout/master placeholder-`a:lstStyle` tier (the
/// plan's §3.4 sketch's second tier) now sits ABOVE the `p:txStyles`
/// tier** — a run with no `@sz` of its own consults the matching layout,
/// then master, placeholder shape's own `a:lstStyle/a:lvlNpPr/a:defRPr
/// @sz` first ([`lst_style_lvl_def_rpr_sz`], attribute-level fallthrough
/// between the two levels), and only then the master `p:txStyles` entry,
/// before finally falling to the same title-aware terminal default.
/// Real fixture proof for the ordering:
/// `Test_Examples/pptx/poi_bug58144-headers-footers-2007.pptx` slide1's
/// footer — see [`resolve_shape_text_runs`]'s own inline comment.
///
/// **Also threads `slide_tree`** (this slide part's own already-parsed
/// [`RawTree`] — the same tree [`xenon_model::lift::lift_part`] lifted
/// `tree` from, still alive at the one production call site,
/// `crate::render::resolve_slide_scene_with_theme`) down to
/// [`resolve_run_color_full`]'s own tier-1 transform-chain lookup — see
/// that function's own doc comment. `None` degrades tier 1 to base-color-
/// only, same as [`resolve_slide_text_runs`].
///
/// **`layout_tree`/`master_shape_tree`** (the already-lifted, *typed*
/// [`ShapeTree`]s for the slide's own slideLayout and that layout's own
/// slideMaster — the identical pair [`crate::render::
/// resolve_slide_scene_with_theme`] already computes and passes to
/// [`xenon_layout::scene::resolve_scene_with_chain`] for geometry, and to
/// `crate::theme::resolve_slide_fills_with_chain`/
/// `resolve_slide_strokes_with_chain` for fill/line color): a run whose
/// color resolves nothing from either of [`resolve_run_color_full`]'s own
/// two tiers, and whose shape has a `p:ph` link, now falls through one
/// further tier — [`placeholder_lst_style_color`], the *matching*
/// placeholder shape's own `p:txBody/a:lstStyle` entry at this run's own
/// paragraph level, tried on `layout_tree` first, then `master_shape_tree`
/// (LR-A1 step 3's usual "first explicit value along slide→layout→master
/// wins" walk, via the identical [`xenon_layout::placeholder::
/// resolve_placeholder_property`] engine the geometry/fill/line
/// categories already share). Either argument `None` simply skips that
/// level's lookup (graceful degrade, same posture `master_tree: None`
/// already has for the size tier) — never a panic or a fabricated color.
///
/// **Also threads `presentation_tree`** (`ppt/presentation.xml`'s own
/// already-parsed [`RawTree`] — the same tree [`crate::render::
/// resolve_slide_scene_with_theme`] already resolves once, via
/// `presentation_raw_tree`, and passes to [`resolve_slide_paragraph_
/// aligns_with_chain`] for its own `p:defaultTextStyle` alignment tier)
/// down to [`crate::theme::default_text_style_color`]/
/// [`default_text_style_sz_centipt`] — ECMA-376's actual terminal color/
/// size fallback, tried for EVERY shape (placeholder or not), reached only
/// when every tier above (including the master `p:txStyles` one) resolves
/// nothing. `None` degrades both new tiers to a no-op, same graceful-
/// degrade posture every other `Option` argument here already has. See
/// [`crate::theme::default_text_style_color`]'s own doc comment for the
/// real, pixel-verified gap this tier closes (`Test_Examples/pptx/
/// lo_sd_tdf123684.pptx` slide1's own non-placeholder "TextBox 3") and why
/// it is not instead routed through [`resolve_master_tx_style_color`]'s
/// own `otherStyle`.
#[must_use]
#[allow(clippy::too_many_arguments)] // presentation_tree is the eighth -- see this function's own doc comment for why it's needed alongside the existing seven
pub fn resolve_slide_text_runs_with_chain(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    slide_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<ResolvedTextRun> {
    resolve_slide_text_runs_inner(
        tree,
        layout_tree,
        master_shape_tree,
        master_tree,
        slide_tree,
        presentation_tree,
        clr_map,
        scheme,
        &FontScheme::default(),
    )
}

/// [`resolve_slide_text_runs_with_chain`] plus the theme's own font
/// scheme — which this resolver needs for exactly one decision: the face
/// a WordArt shape's fit-to-rect solve measures against (see
/// [`word_art_run_face`], and [`word_art_fit_pct1000`] for why that fit
/// has to shape against the face that actually paints).
///
/// Kept as a separate entry point rather than a ninth parameter on
/// [`resolve_slide_text_runs_with_chain`] so every existing caller —
/// none of which resolves a `a:prstTxWarp` — keeps compiling and keeps
/// behaving identically: `FontScheme::default()` has both slots `None`,
/// which declines the new tier and leaves the fit measuring exactly what
/// it measured before.
#[must_use]
#[allow(clippy::too_many_arguments)] // font_scheme is the ninth -- see this function's own doc comment
pub fn resolve_slide_text_runs_with_chain_and_fonts(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    slide_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    font_scheme: &FontScheme,
) -> Vec<ResolvedTextRun> {
    resolve_slide_text_runs_inner(
        tree,
        layout_tree,
        master_shape_tree,
        master_tree,
        slide_tree,
        presentation_tree,
        clr_map,
        scheme,
        font_scheme,
    )
}

#[allow(clippy::too_many_arguments)]
fn resolve_slide_text_runs_inner(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    slide_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    font_scheme: &FontScheme,
) -> Vec<ResolvedTextRun> {
    // The bundled font never varies within a call (always Carlito, this
    // module's own narrow-slice posture), so its upem is read once
    // up-front rather than once per run.
    let (upem, _glyph_count) = font_summary(CARLITO_REGULAR).unwrap_or((0, 0));
    let mut out = Vec::new();
    collect_text_runs(
        &tree.shapes,
        layout_tree,
        master_shape_tree,
        master_tree,
        slide_tree,
        presentation_tree,
        clr_map,
        scheme,
        font_scheme,
        upem,
        &mut out,
    );
    out
}

#[allow(clippy::too_many_arguments)]
fn collect_text_runs(
    nodes: &[ShapeNode],
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    slide_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    font_scheme: &FontScheme,
    upem: u16,
    out: &mut Vec<ResolvedTextRun>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                out.extend(resolve_shape_text_runs(
                    s,
                    layout_tree,
                    master_shape_tree,
                    master_tree,
                    slide_tree,
                    presentation_tree,
                    clr_map,
                    scheme,
                    font_scheme,
                    upem,
                ));
            }
            ShapeNode::Group(g) => {
                collect_text_runs(
                    &g.children,
                    layout_tree,
                    master_shape_tree,
                    master_tree,
                    slide_tree,
                    presentation_tree,
                    clr_map,
                    scheme,
                    font_scheme,
                    upem,
                    out,
                );
            }
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// The shape's own cached `a:bodyPr/a:normAutofit`'s `@fontScale`/
/// `@lnSpcReduction` pair (both Pct1000) -- PowerPoint bakes its own
/// last-computed shrink factors back into the authored XML, so these are
/// real, usable values, not ones this module computes from overflow
/// (which needs paragraph line-wrapping, not yet implemented). `None` for
/// no `a:bodyPr`, no autofit child, `a:noAutofit`, and `a:spAutoFit`
/// alike -- all four mean "don't scale/reduce", deliberately kept
/// indistinguishable in effect here (see [`ResolvedTextRun::sz_centipt`]'s
/// own doc comment). Shared by [`resolve_shape_text_runs`] (which reads
/// only the `fontScale` half, to shrink every run's own `sz_centipt`) and
/// [`resolve_shape_paragraph_spacing`] (which reads only the
/// `lnSpcReduction` half, to shrink every line's own effective height) so
/// the two call sites can't drift on which of `a:normAutofit`'s own four
/// sibling non-scaling cases collapses to `None`.
/// One shape's own modeled WordArt warp: `a:bodyPr/a:prstTxWarp`'s preset
/// plus its `adj` guide, or `None` when the shape authors no warp, authors
/// one this engine does not model, or authors one whose effect is
/// explicitly nothing.
///
/// `a:prstTxWarp` is not a typed field on [`BodyPr`] — the model keeps it
/// opaque so a round-trip re-emits it byte-for-byte (see
/// `xenon_model::tree::BodyPr`'s own doc comment) — so this reads it out
/// of the element's own [`UnknownBag`], the same way every other
/// unmodeled-property reader in this crate reaches its element.
///
/// **`textNoShape` and `textPlain` deliberately resolve to `None`**, and
/// for two different reasons.
///
/// `textNoShape` is ECMA's own "no warp", and PowerPoint writes it on
/// essentially every ordinary text box (24 corpus fixtures author it,
/// none of them WordArt). Nothing about it is in question.
///
/// **`textPlain` is a different case: PowerPoint really does fit it, and
/// reproducing that fit measures worse.** The evidence that it fits is
/// not in doubt. `Test_Examples/pptx/
/// lo_oox_tdf125085_WordArtFontTheme.pptx` puts its text box at `off
/// 720000,720000` with `ext 2160000,2160000` — a rect of `75.6..302.4`
/// on both axes at 96 DPI — and PowerPoint's own export paints its two
/// Hebrew lines into an ink box of exactly `(75, 75)-(302, 302)`, flush
/// on all four sides. LibreOffice renders the identical box. The deck
/// authors `sz="3600"`; honouring it paints `120x86`, **17% of
/// PowerPoint's own ink**, which makes this the second-emptiest point in
/// this corpus.
///
/// Both ways of reproducing it were built and measured against that
/// export, and **both are worse than painting the authored size**:
///
/// * fit, plus one flat band per paragraph: the ink box comes out
///   `(75, 76)-(298, 301)` and the ink ratio `0.17 -> 1.04` — geometry
///   essentially exact — and blur goes **3.447 -> 3.688**.
/// * fit alone, no band, so the lines keep their natural spacing: ink
///   ratio `0.58`, blur **3.447 -> 3.884**.
///
/// The reason is the substitute face, not the fit. This deck's theme
/// names `Noto Serif`, which this engine does not bundle, so its Hebrew
/// is painted by whichever bundled face covers the script — and that
/// face is wider per unit height than PowerPoint's own fallback (the
/// widest line fits the rect's width to 4px while coming out 17% short
/// vertically). At the authored size that mismatch covers 17% of
/// PowerPoint's ink and mostly misses; at the fitted size it covers all
/// of it and lands in the wrong shape, which this metric scores worse.
/// LibreOffice's 3.567 on the same point sits between the two, so
/// shipping either version would hand it this slide.
///
/// Recorded rather than left as "no evidence": the evidence now exists
/// and points the other way, and the thing to revisit is the **face**,
/// not the fit. A bundled face whose Hebrew matches PowerPoint's own
/// fallback aspect would make the fit the obvious win it looks like.
fn shape_word_art_warp(shape: &Shape) -> Option<(TextWarpPreset, i32)> {
    let body_pr = shape.body.as_ref()?.body_pr.as_deref()?;
    let bytes = body_pr
        .unknown
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"prstTxWarp".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(bytes).ok()?;
    let preset = match attr_value(text, "prst")? {
        "textDeflateInflate" => TextWarpPreset::DeflateInflate,
        "textWave1" => TextWarpPreset::Wave1,
        "textWave2" => TextWarpPreset::Wave2,
        "textDoubleWave1" => TextWarpPreset::DoubleWave1,
        "textWave4" => TextWarpPreset::Wave4,
        "textCanUp" => TextWarpPreset::CanUp,
        "textCanDown" => TextWarpPreset::CanDown,
        "textTriangle" => TextWarpPreset::Triangle,
        "textTriangleInverted" => TextWarpPreset::TriangleInverted,
        "textRingInside" => TextWarpPreset::RingInside,
        "textRingOutside" => TextWarpPreset::RingOutside,
        _ => return None,
    };
    // `a:avLst/a:gd[@name="adj"]/@fmla="val N"`, or `adj1` for the six
    // presets whose own ECMA guide carries that name. A warp that authors
    // no `a:avLst` entry at all takes the preset's own default rather than
    // a zero — `val 0` is a real, very different envelope, so defaulting
    // to it would silently warp such a shape wrongly instead of the way
    // PowerPoint does.
    let adj = adj_val(text, warp_adj_guide_name(preset)).unwrap_or(match preset {
        TextWarpPreset::DeflateInflate => DEFLATE_INFLATE_DEFAULT_ADJ,
        TextWarpPreset::Wave1 | TextWarpPreset::Wave2 => WAVE_DEFAULT_ADJ,
        TextWarpPreset::DoubleWave1 | TextWarpPreset::Wave4 => DOUBLE_WAVE_DEFAULT_ADJ,
        TextWarpPreset::CanUp | TextWarpPreset::CanDown => CAN_DEFAULT_ADJ,
        TextWarpPreset::Triangle | TextWarpPreset::TriangleInverted => TRIANGLE_DEFAULT_ADJ,
        TextWarpPreset::RingInside | TextWarpPreset::RingOutside => RING_DEFAULT_ADJ,
    });
    Some((preset, adj))
}

/// Which `a:avLst/a:gd@name` carries a preset's single adjust value.
///
/// `textDeflateInflate` names it `adj`; the wave and can presets name
/// theirs `adj1` (their `adj2`, a horizontal phase shift, is not modeled
/// — no corpus deck authors one, and this engine has no measurement of
/// what it does).
fn warp_adj_guide_name(preset: TextWarpPreset) -> &'static str {
    match preset {
        TextWarpPreset::DeflateInflate
        | TextWarpPreset::Triangle
        | TextWarpPreset::TriangleInverted
        | TextWarpPreset::RingInside
        | TextWarpPreset::RingOutside => "adj",
        TextWarpPreset::Wave1
        | TextWarpPreset::Wave2
        | TextWarpPreset::DoubleWave1
        | TextWarpPreset::Wave4
        | TextWarpPreset::CanUp
        | TextWarpPreset::CanDown => "adj1",
    }
}

/// `textDeflateInflate`'s own ECMA-376 `a:avLst` default for `adj`, used
/// when a shape authors the preset with no adjust value of its own.
const DEFLATE_INFLATE_DEFAULT_ADJ: i32 = 35_000;

/// `textWave1`/`textWave2`'s own default `adj1`, recovered from
/// PowerPoint's own export rather than from ECMA's table — see
/// [`xenon_raster::backend::TextWarpBand::envelope_at`] for the
/// `lo_sd_tdf114848` slide 2 measurement that puts the band's inset at
/// `0.125 h`.
const WAVE_DEFAULT_ADJ: i32 = 12_500;

/// `textDoubleWave1`/`textWave4`'s own default `adj1`, from the same
/// measurement: those two bands inset `0.065 h`.
const DOUBLE_WAVE_DEFAULT_ADJ: i32 = 6_500;

/// `textCanUp`/`textCanDown`'s own default `adj1`, from the same
/// measurement: the band sags `0.095 h` away from the rect edge it is
/// flush with at the centre.
const CAN_DEFAULT_ADJ: i32 = 9_500;

/// `textTriangle` / `textTriangleInverted`'s own default `adj`: the side edges sit at half the rect's height (measured in PowerPoint, see
/// [`xenon_raster::backend::TextWarpPreset::TriangleInverted`]).
const TRIANGLE_DEFAULT_ADJ: i32 = 50_000;

/// `textRingInside` / `textRingOutside`'s own default `adj`: the ring's two ellipses are `0.3 h` high each way and leave the text a band of `0.4 h` (measured in PowerPoint on a
/// shape with no `a:avLst` entry: 121 px of 300, 81 px of 200; see [`xenon_raster::backend::TextWarpPreset::RingInside`]).
const RING_DEFAULT_ADJ: i32 = 60_000;

/// Every `(shape, paragraph)` in this slide's own shape tree that paints
/// into a WordArt envelope band, with the band it paints into.
///
/// One entry per paragraph of a warped shape, keyed the same way
/// `xenon_core::render`'s glyph-run pass keys everything else about a
/// paragraph — `(ObjectId, paragraph_index)`, which is exactly
/// [`xenon_raster::backend::GlyphRunPaint::line_index`] for every run this
/// crate produces. Empty, and therefore free, for a deck with no WordArt
/// in it at all — which is every deck in the corpus but one.
///
/// The gate is the same one [`word_art_fit_pct1000`] applies, and for the
/// same reason: the two must agree exactly, or a shape could be fitted to
/// its rect without being warped into it (a much worse render than
/// leaving it alone — see that function's own doc comment for the
/// measurement).
#[must_use]
pub fn resolve_slide_text_warps(tree: &ShapeTree) -> Vec<(ObjectId, u32, TextWarpBand)> {
    let mut out = Vec::new();
    collect_text_warps(&tree.shapes, &mut out);
    out
}

fn collect_text_warps(nodes: &[ShapeNode], out: &mut Vec<(ObjectId, u32, TextWarpBand)>) {
    for node in nodes {
        match node {
            ShapeNode::Shape(shape) => {
                if let Some((preset, adj)) = shape_word_art_warp(shape) {
                    let paragraphs =
                        shape.body.as_ref().map_or(0, |body| body.paragraphs.len());
                    if paragraphs == word_art_band_count(preset) {
                        for i in 0..paragraphs {
                            // Same `u32::try_from`-not-`as` REL-REQ-5
                            // discipline the paragraph loop in
                            // `resolve_shape_text_runs` already applies.
                            let (Ok(paragraph_index), Ok(band)) =
                                (u32::try_from(i), u8::try_from(i))
                            else {
                                continue;
                            };
                            out.push((shape.id, paragraph_index, TextWarpBand { preset, adj, band }));
                        }
                    }
                }
            }
            ShapeNode::Group(group) => collect_text_warps(&group.children, out),
            ShapeNode::Picture(_) | ShapeNode::Connector(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// How many envelope bands a preset's path list carves the shape's rect
/// into — `textDeflateInflate`'s four paths pair up into two.
///
/// This is what a shape's paragraph count has to match for the warp to
/// apply at all; see [`word_art_fit_pct1000`] for why a mismatch declines
/// rather than improvising.
fn word_art_band_count(preset: TextWarpPreset) -> usize {
    match preset {
        TextWarpPreset::DeflateInflate => 2,
        // Every one of the six wave and can presets is a single top path
        // and a single bottom path, i.e. one band for one line.
        TextWarpPreset::Wave1
        | TextWarpPreset::Wave2
        | TextWarpPreset::DoubleWave1
        | TextWarpPreset::Wave4
        | TextWarpPreset::CanUp
        | TextWarpPreset::CanDown
        | TextWarpPreset::Triangle
        | TextWarpPreset::TriangleInverted
        // a ring is one pair of paths too: one line, wrapped once round
        | TextWarpPreset::RingInside
        | TextWarpPreset::RingOutside => 1,
    }
}

/// The shape-level font scale that fits `runs` to a WordArt shape, in the
/// same Pct1000 units `a:normAutofit@fontScale` uses — or `None` when this
/// shape is not WordArt this engine models.
///
/// **What PowerPoint actually does, measured.** A warped shape ignores the
/// authored `a:rPr@sz` for sizing: the fixture authors `sz="1400"` (14pt)
/// and PowerPoint paints glyphs over 300px tall. The vertical size is not
/// a free parameter at all — each line's box is stretched into whatever
/// height its envelope band leaves it — so the only thing left to solve
/// for is the horizontal scale, and that is set by the widest line: in
/// `ppt_png/lo_oox_tdf139618_WordArtBitmapFill.png` the widest line's ink
/// spans x=75..820 against a shape rect of x=75.6..831.5, i.e. the line's
/// own advance width fills the rect's width (ink stops a little short of
/// advance, as it always does, by the trailing glyph's right side
/// bearing).
///
/// **Insets are deliberately not subtracted.** The same measurement pins
/// the block's vertical ink to rows 75..529 against a rect of
/// y=75.6..529.1 — flush with the rect, not inset by the authored
/// `tIns`/`bIns` of 45720 EMU (4.8px). PowerPoint fits WordArt to the
/// shape's rect itself.
///
/// `None` — leaving the shape on its ordinary authored-size path — for
/// every one of: no modeled warp; no direct `a:ext` to fit against (a
/// placeholder inheriting its size is a real case this has no measurement
/// for); a paragraph count that disagrees with the preset's band count;
/// and a degenerate measured width. The last two matter: a two-band
/// envelope has nowhere to put a third line, and *improvising* one would
/// be far worse than leaving the shape alone, because the fit and the warp
/// only make sense together — fitting text to the shape without also
/// warping it paints a hugely oversized straight block (measured on this
/// fixture at blur 20.5 against 18.7 for painting nothing at all).
fn word_art_fit_pct1000(
    shape: &Shape,
    runs: &[ResolvedTextRun],
    font_scheme: &FontScheme,
) -> Option<i32> {
    let (preset, _adj) = shape_word_art_warp(shape)?;
    let ext = shape.sp_pr.as_ref()?.xfrm.as_ref()?.ext.as_ref()?;
    let paragraphs = shape.body.as_ref()?.paragraphs.len();
    if paragraphs != word_art_band_count(preset) {
        return None;
    }
    let widest = widest_paragraph_advance_emu(shape, runs, font_scheme);
    if widest <= 0 || ext.cx <= 0 {
        return None;
    }
    // Same `i128`-then-`round_emu` discipline every other Pct1000 scale in
    // this crate uses (B.2/B.46), and the same REL-REQ-5 `i32::try_from`
    // degradation: an absurd ratio declines the fit rather than wrapping
    // into a small, silently-wrong one.
    let scale = round_emu(i128::from(ext.cx) * 100_000, i128::from(widest));
    i32::try_from(scale).ok().filter(|&s| s > 0)
}

/// The widest paragraph's own total advance width, EMU — each paragraph's
/// runs summed across all of their glyphs, then the maximum taken.
///
/// This is the unwrapped, single-line width of each paragraph, which is
/// exactly right for WordArt: a warped shape's paragraphs each occupy one
/// envelope band, so they never wrap.
///
/// **Measured against the face that will paint the run, not the one it
/// was shaped with.** This module shapes every [`ResolvedTextRun::
/// glyphs_emu`] against [`CARLITO_REGULAR`] whatever the run's own
/// `a:latin` says (see this module's own doc comment: the re-shaping
/// half of that gap belongs to `crate::render`), which for ordinary text
/// only perturbs a wrap decision — but a WordArt fit *is* the sizing
/// decision, so the same mismatch lands whole on the painted width.
/// `lo_oox_tdf139618_WordArtBitmapFill` is exactly that case: it authors
/// `typeface="Arial Black"` with no `a:rPr@b`, which
/// `crate::render::run_font_bytes` paints in Carlito **Bold** (a heavy
/// weight named in the family name is a weight), 3.18% wider across
/// "Birthday" than the Carlito Regular this module measured. Fitted on
/// the regular, the painted line overshot its own 831.5px shape box to
/// x=842 against PowerPoint's 819; re-shaped here it lands at 830.
fn widest_paragraph_advance_emu(
    shape: &Shape,
    runs: &[ResolvedTextRun],
    font_scheme: &FontScheme,
) -> i64 {
    let mut widest = 0i64;
    let mut current = (0u32, 0i64);
    for run in runs {
        if run.paragraph_index != current.0 {
            widest = widest.max(current.1);
            current = (run.paragraph_index, 0);
        }
        current.1 = current.1.saturating_add(word_art_run_advance_emu(shape, run, font_scheme));
    }
    widest.max(current.1)
}

/// One run's own advance width, EMU, re-shaped against its painted face
/// — or, when that face cannot be identified or read, the already-shaped
/// [`ResolvedTextRun::glyphs_emu`] total this function replaces.
///
/// Every fallback is the previous behaviour exactly, so a shape this
/// cannot improve on is never made worse than it was.
fn word_art_run_advance_emu(
    shape: &Shape,
    run: &ResolvedTextRun,
    font_scheme: &FontScheme,
) -> i64 {
    let shaped_total = || run.glyphs_emu.iter().map(|g| g.x_advance).sum::<i64>();
    let Some(face) = word_art_run_face(shape, run, font_scheme) else {
        return shaped_total();
    };
    let Some((upem, _glyph_count)) = font_summary(face) else {
        return shaped_total();
    };
    let Some(shaped) = RustybuzzShaper.shape_kerned_except(
        face,
        &shapeable_text(&run.text),
        run.kerning,
        crate::fonts::kern_exemptions_for_font(face),
    ) else {
        return shaped_total();
    };
    let total: i64 = shaped
        .glyphs
        .iter()
        .map(|g| g.to_emu(i64::from(run.sz_centipt), upem).x_advance)
        .sum();
    // **The fit has to measure the width the painter will actually
    // set.** A substituted face that is merely nearest gets a per-family
    // width correction (`crate::fonts::typeface_width_scale_pct1000`),
    // applied to both its advances and its glyph outlines. Measuring the
    // uncorrected width here and then painting the corrected one makes
    // the fit solve for a narrower line than it gets, and the text
    // overruns the band it was fitted into -- measured on
    // `Test_Examples/pptx/lo_oox_tdf139618_WordArtBitmapFill.pptx`,
    // whose `Arial Black` WordArt went 10.901 -> 15.402 blur when the
    // correction landed in the painter but not here.
    //
    // `100_000` is a no-op, which is every metric-identical
    // substitution and so almost every WordArt run.
    let scale = word_art_run_typeface(shape, run, font_scheme)
        .map_or(100_000, |t| {
            crate::fonts::typeface_width_scale_pct1000(&t, true, text_is_all_caps(&run.text))
        });
    if scale == 100_000 {
        return total;
    }
    round_emu(i128::from(total) * i128::from(scale), 100_000)
}

/// The bundled face `crate::render::run_font_bytes` will choose for this
/// run, or `None` when this function cannot say so on its own.
///
/// **Deliberately only the tiers that need no inputs this module has.**
/// The run's own direct `a:rPr/a:latin`, its own `@b`/`@i` and its
/// paragraph's `a:defRPr@b`/`@i` are all readable from `shape` alone, and
/// between them they decide the face for every WordArt body in the
/// corpus's one two-band WordArt shape.
///
/// A run with no direct `a:latin` of its own inherits one from the
/// theme's `+mj-lt`/`+mn-lt` slot, exactly the way
/// [`resolve_shape_run_styles`] resolves it — major for a title
/// placeholder, minor for everything else. That tier is not optional
/// here: `lo_sd_tdf114848` slide 2's eight WordArt shapes author no
/// `a:latin` at all and inherit the theme's own Cambria, which this
/// engine paints in the bundled Caladea. Measured over the four modeled
/// lines of that slide, Caladea Bold is 6.3% to 7.4% wider across their
/// text than the Carlito Regular this module shapes with, and fitted on
/// the Carlito the painted line overshot its own 296.7 px shape rect by
/// about 20 px — carrying ink outside the rect at both ends.
///
/// Two tiers the painter also consults stay out of reach without a
/// `RunStyleChain` and are therefore declined rather than guessed at: a
/// weight inherited down the placeholder chain, and
/// `crate::fonts::face_covering_text`'s missing-glyph swap (which
/// short-circuits for ASCII anyway). `None` leaves the fit measuring
/// what it measured before — no better, and no worse.
/// The authored typeface name this WordArt run resolves to, by the same
/// tiers [`word_art_run_face`] uses to pick its face -- factored out so
/// the fit solve and the face selection cannot disagree about which font
/// the run is in.
fn word_art_run_typeface(
    shape: &Shape,
    run: &ResolvedTextRun,
    font_scheme: &FontScheme,
) -> Option<String> {
    let para = shape
        .body
        .as_ref()?
        .paragraphs
        .get(usize::try_from(run.paragraph_index).ok()?)?;
    let authored = para.runs.get(usize::try_from(run.run_index).ok()?)?;
    let r_pr = authored.r_pr.as_ref();
    let authored_typeface = r_pr
        .and_then(|p| p.latin.as_ref())
        .map(|f| f.typeface.as_str())
        .filter(|t| !t.is_empty());
    match authored_typeface.map(classify_typeface) {
        Some(TypefaceRef::ThemeMajor) => font_scheme.major_latin.as_deref(),
        Some(TypefaceRef::ThemeMinor) => font_scheme.minor_latin.as_deref(),
        Some(TypefaceRef::UnknownReference) => None,
        Some(TypefaceRef::Name) => authored_typeface,
        None => None,
    }
    .or_else(|| {
        if is_title_placeholder(shape) {
            font_scheme.major_latin.as_deref()
        } else {
            font_scheme.minor_latin.as_deref()
        }
    })
    .filter(|t| !t.is_empty())
    .map(str::to_string)
}

fn word_art_run_face(
    shape: &Shape,
    run: &ResolvedTextRun,
    font_scheme: &FontScheme,
) -> Option<&'static [u8]> {
    let para = shape
        .body
        .as_ref()?
        .paragraphs
        .get(usize::try_from(run.paragraph_index).ok()?)?;
    let authored = para.runs.get(usize::try_from(run.run_index).ok()?)?;
    let r_pr = authored.r_pr.as_ref();
    // An authored-but-empty typeface is treated as absent, the same rule
    // `resolve_shape_run_styles` applies to the identical attribute.
    let authored_typeface = r_pr
        .and_then(|p| p.latin.as_ref())
        .map(|f| f.typeface.as_str())
        .filter(|t| !t.is_empty());
    // A `+mn-lt`/`+mj-lt` value names a theme SLOT rather than a family,
    // and is dereferenced here for the same reason, and by the same
    // rule, `resolve_shape_run_styles` dereferences it -- otherwise the
    // token reaches `family_for_typeface` as a literal and matches
    // nothing. See [`classify_typeface`].
    let typeface = match authored_typeface.map(classify_typeface) {
        Some(TypefaceRef::ThemeMajor) => font_scheme.major_latin.as_deref(),
        Some(TypefaceRef::ThemeMinor) => font_scheme.minor_latin.as_deref(),
        Some(TypefaceRef::UnknownReference) => None,
        Some(TypefaceRef::Name) => authored_typeface,
        None => None,
    }
    .or_else(|| {
        // LR-A1 step 6's own `+mj-lt`/`+mn-lt` choice, decided by the
        // shape's placeholder kind alone — the same rule, and the
        // same expression, `resolve_shape_run_styles` applies.
        if is_title_placeholder(shape) {
            font_scheme.major_latin.as_deref()
        } else {
            font_scheme.minor_latin.as_deref()
        }
    })
    .filter(|t| !t.is_empty())?;
    // The same two tiers `resolve_shape_run_styles` resolves `@b`/`@i`
    // through, minus its third (the placeholder chain), plus the heavy-
    // family-name rule `run_font_bytes` applies on top of both.
    let bold = r_pr
        .and_then(|p| p.bold)
        .or_else(|| para_def_rpr_bool(para, "b"))
        .unwrap_or(false)
        || crate::fonts::typeface_is_heavy(typeface);
    let italic = r_pr
        .and_then(|p| p.italic)
        .or_else(|| para_def_rpr_bool(para, "i"))
        .unwrap_or(false);
    Some(crate::fonts::resolve_face(
        family_for_typeface(typeface),
        bold,
        italic,
    ))
}

/// Two Pct1000 font scales composed into one — the shape's own cached
/// `a:normAutofit@fontScale` (if any) and its WordArt fit.
///
/// They genuinely stack: `a:normAutofit` is PowerPoint's own record of how
/// much it shrank the text to make it fit, and the WordArt fit is measured
/// against text already carrying that shrink. Absent an autofit scale this
/// is just the fit itself.
fn compose_font_scale_pct1000(autofit: Option<i32>, fit: i32) -> i32 {
    match autofit {
        Some(autofit) => i32::try_from(round_emu(
            i128::from(autofit) * i128::from(fit),
            100_000,
        ))
        .unwrap_or(fit),
        None => fit,
    }
}

/// One attribute's own value out of a serialized element's opening tag —
/// `attr_value("<a:prstTxWarp prst=\"textPlain\">", "prst")` is
/// `Some("textPlain")`.
///
/// Deliberately a plain scan of the element's own first tag rather than a
/// re-parse: these bytes came out of an [`UnknownBag`], so they are
/// already well-formed XML this crate itself emitted the capture of, and
/// the same "find the tag, read the attribute" shape every other
/// bag-reading resolver in this crate uses. Returns `None` rather than a
/// partial match when the attribute is absent or unterminated.
fn attr_value<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let tag_end = element.find('>')?;
    let tag = &element[..tag_end];
    let mut from = 0usize;
    loop {
        let at = tag[from..].find(name)? + from;
        let rest = &tag[at + name.len()..];
        let before_ok = at == 0 || tag.as_bytes()[at - 1].is_ascii_whitespace();
        if let Some(stripped) = rest.strip_prefix("=\"") {
            if before_ok {
                return stripped.find('"').map(|end| &stripped[..end]);
            }
        }
        from = at + name.len();
    }
}

/// `a:avLst/a:gd[@name=NAME]/@fmla`'s own `val N`, as an integer — the
/// one adjust value a preset text warp this engine models takes, under
/// whichever guide name that preset gives it (see
/// [`warp_adj_guide_name`]).
///
/// `None` for a warp with no `a:avLst` entry, an entry named something
/// else, or an `fmla` that is not the `val` form (every other formula kind
/// is a computed guide, which only appears in a preset's own `a:gdLst`,
/// never in an authored `a:avLst`).
fn adj_val(element: &str, name: &str) -> Option<i32> {
    let mut from = 0usize;
    // Matched on the local name with whatever namespace prefix the
    // document actually used (`<a:gd `, `<gd `, `<x:gd `, …) rather than
    // on a hardcoded `a:` — the bag holds the bytes exactly as authored,
    // and a deck is free to bind the DrawingML namespace to any prefix.
    while let Some(at) = element[from..].find("gd ") {
        let start = from + at;
        let opens = start > 0 && matches!(element.as_bytes()[start - 1], b'<' | b':');
        let Some(close) = element[start..].find("/>").map(|e| start + e + 2) else {
            return None;
        };
        if opens {
            let gd = &element[start..close];
            if attr_value(gd, "name") == Some(name) {
                return attr_value(gd, "fmla")
                    .and_then(|f| f.strip_prefix("val "))
                    .and_then(|v| v.trim().parse::<i32>().ok());
            }
        }
        from = close;
    }
    None
}

fn shape_normal_autofit_pct1000(body_pr: Option<&BodyPr>) -> Option<(i32, i32)> {
    body_pr.and_then(|b| match b.autofit {
        Some(Autofit {
            kind:
                AutofitKind::Normal {
                    font_scale_pct1000,
                    ln_spc_reduction_pct1000,
                },
            ..
        }) => Some((font_scale_pct1000, ln_spc_reduction_pct1000)),
        _ => None,
    })
}

#[allow(clippy::too_many_arguments)] // presentation_tree folded in alongside the existing 8 -- this run's own defaultTextStyle terminal-fallback source, see its two call sites below for why
fn resolve_shape_text_runs(
    shape: &Shape,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    master_tree: Option<&RawTree>,
    slide_tree: Option<&RawTree>,
    presentation_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    font_scheme: &FontScheme,
    upem: u16,
) -> Vec<ResolvedTextRun> {
    let Some(body) = shape.body.as_ref() else {
        return Vec::new();
    };
    let autofit_font_scale_pct1000 =
        shape_normal_autofit_pct1000(body.body_pr.as_deref()).map(|(font_scale, _)| font_scale);
    let default_sz_centipt = if is_title_placeholder(shape) {
        TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT
    } else {
        DEFAULT_SZ_CENTIPT
    };
    // The whole per-paragraph resolve, as a closure over the one input a
    // WordArt shape needs to vary: the shape-level font scale. Everything
    // else it captures is fixed for the shape, so calling it twice (once
    // to measure the text at its authored size, once to lay it out at the
    // size that measurement implies -- see [`word_art_fit_pct1000`]) can
    // only differ in the scale, never in colour/typeface/placeholder
    // resolution. A shape with no modeled `a:prstTxWarp` calls it exactly
    // once, with exactly the value this function always passed.
    let resolve_all = |font_scale_pct1000: Option<i32>| -> Vec<ResolvedTextRun> {
        body.paragraphs
            .iter()
        .enumerate()
        .flat_map(|(i, para)| {
            // `u32::try_from` rather than `as` -- a pathological
            // >4-billion-paragraph document is adversarial input, not a
            // real deck (REL-REQ-5: skip, don't silently wrap/truncate
            // the index into a misleading smaller value).
            let Ok(paragraph_index) = u32::try_from(i) else {
                return Vec::new();
            };
            // FIX-PLAN-001 §3.3: computed per-PARAGRAPH, not once per
            // shape -- `a:pPr@lvl` (the master `a:lvlNpPr` key) can
            // legitimately differ paragraph-to-paragraph within one
            // shape (e.g. a body placeholder's own nested outline
            // levels), even though shape.ph itself is shape-wide.
            let level = para.props.as_ref().and_then(|p| p.level).unwrap_or(0);
            // The placeholder-SHAPE `a:lstStyle` size tier sits ABOVE the
            // master `p:txStyles` tier (closer wins), with attribute-level
            // fallthrough between layout and master -- the real,
            // pixel-verified bug this ordering closes
            // (`Test_Examples/pptx/poi_bug58144-headers-footers-2007.pptx`
            // slide1's `ftr` placeholder): the master `ftr` placeholder's
            // own `<a:defRPr sz="1200">` names real PowerPoint's 12pt
            // footer, while the `p:txStyles` `otherStyle` tier says
            // `sz="1800"` -- with only the `txStyles` tier in the chain the
            // footer measurably rendered 18pt (its slideLayout `ftr`'s own
            // `<a:lvl1pPr><a:defRPr/></a:lvl1pPr>` is size-silent and must
            // fall through to the master's, not stop the walk).
            // **The shape's OWN `p:txBody/a:lstStyle` comes first.** It is
            // this very body's own default run properties (ECMA-376
            // 21.1.2.4.12), authored on the element being laid out, so
            // nothing inherited can outrank it -- and it was read only
            // off layout/master CANDIDATES, never off the shape itself,
            // so a shape that stated its own size was ignored entirely.
            //
            // `Test_Examples/pptx/lo_sd_numfmt.pptx` is the fixture, and
            // its date shape is the clean case: `<p:nvPr/>` with no
            // `p:ph` at all, so every tier below this one is gated off
            // for it, and its own `a:lstStyle/a:lvl1pPr/a:defRPr` states
            // `sz="1200"` with `tx1` at a 75% tint. PowerPoint's own
            // export draws that date 13px tall in grey; this engine drew
            // it 19px tall in black -- the bare engine defaults, because
            // the authored values were never consulted.
            //
            // Positioned below the paragraph's own `a:pPr/a:defRPr`
            // (nearer still to the run) and above the placeholder chain.
            // Across this corpus 28 ground-truth points carry a
            // non-placeholder shape with its own non-empty `a:lstStyle`,
            // and **no** placeholder carries one, so the placeholder
            // chain's own behaviour is untouched by construction.
            let placeholder_sz_centipt = shape
                .body
                .as_ref()
                .and_then(|b| lst_style_lvl_def_rpr_sz(&b.unknown, level))
                .or_else(|| shape
                .ph
                .as_ref()
                .and_then(|ph| {
                    xenon_layout::placeholder::resolve_placeholder_property(
                        ph,
                        layout_tree,
                        master_shape_tree,
                        |candidate| {
                            lst_style_lvl_def_rpr_sz(&candidate.body.as_ref()?.unknown, level)
                        },
                    )
                    .map(|(sz, _level)| sz)
                })
                .or_else(|| {
                    shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                        master_tx_style_sz_centipt(mt, ph.ph_type.as_deref(), level)
                    })
                }))
                .or_else(|| {
                    // ECMA-376's actual terminal size fallback, tried for
                    // EVERY shape (placeholder or not) -- unlike every
                    // tier above, not gated on `shape.ph` at all. See
                    // [`default_text_style_sz_centipt`]'s own doc comment
                    // for why this tier sits below (not instead of) the
                    // master `p:txStyles` one just above.
                    //
                    // **A shape that is not a placeholder reaches this
                    // tier DIRECTLY, skipping the master, and that is
                    // measured rather than assumed.** The reading that
                    // `p:txStyles/p:otherStyle` is the tier such a shape
                    // should fall to first is a natural one -- it is what
                    // the name suggests, and `tx_style_name_for_ph_type`
                    // already sends every non-title, non-body placeholder
                    // there. It was implemented and A/B'd, and PowerPoint
                    // disagrees: 13 ground-truth points moved and **every
                    // one got worse**, +34.61 blur in total, with
                    // `poi_aascu.org_hbcu_leadershipsummit_cooper_`
                    // slide9 alone going 2.732 -> 16.763.
                    //
                    // `Test_Examples/pptx/lo_oox_tdf151008_eaVertAnchor.
                    // pptx` is the clean single-variable case: its six
                    // plain text boxes author no `sz`, its master's
                    // `p:otherStyle` says `1512` and its
                    // `p:defaultTextStyle` says `1800`. Measured on
                    // PowerPoint's own export, one of its blocks inks 70
                    // rows; this engine inks 70 at `1800` and 81 at
                    // `1512`. The far tier is the right one.
                    presentation_tree
                        .and_then(|pt| default_text_style_sz_centipt(pt, level))
                });
            // The tracking half of the same tier, walked exactly as
            // `placeholder_sz_centipt` just above walks it: the body's
            // own `a:lstStyle`, then the layout/master candidate shapes',
            // then the master's `p:txStyles`, then `p:defaultTextStyle`.
            // `poi_KEY02.pptx`'s own `spc="-150"` sits at the
            // `p:txStyles` tier, which is why this tier exists at all --
            // a direct-properties-only reading would miss it.
            let placeholder_tracking_centipt = shape
                .body
                .as_ref()
                .and_then(|b| lst_style_lvl_def_rpr_tracking(&b.unknown, level))
                .or_else(|| shape
                .ph
                .as_ref()
                .and_then(|ph| {
                    xenon_layout::placeholder::resolve_placeholder_property(
                        ph,
                        layout_tree,
                        master_shape_tree,
                        |candidate| {
                            lst_style_lvl_def_rpr_tracking(
                                &candidate.body.as_ref()?.unknown,
                                level,
                            )
                        },
                    )
                    .map(|(spc, _level)| spc)
                })
                .or_else(|| {
                    shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                        master_tx_style_def_rpr_attr(mt, ph.ph_type.as_deref(), level, b"spc")
                            .and_then(|v| v.parse().ok())
                    })
                }))
                .or_else(|| {
                    presentation_tree.and_then(|pt| {
                        default_text_style_def_rpr_attr(pt, level, b"spc")
                            .and_then(|v| v.parse().ok())
                    })
                });
            // This run's own placeholder-chain text-color tier -- see
            // [`placeholder_lst_style_color`]'s own doc comment. Computed
            // once per paragraph (same "level can differ paragraph-to-
            // paragraph" reasoning as `placeholder_sz_centipt` just
            // above), consulted only as a fallback *after*
            // [`resolve_run_color_full`]'s own two tiers both resolve
            // nothing (see [`resolve_paragraph_text_runs`]).
            // The colour half of the same tier -- see
            // `placeholder_sz_centipt` just above for why the shape's own
            // `a:lstStyle` outranks everything inherited, and for the
            // `lo_sd_numfmt.pptx` date that measured it. The resolver
            // applies the level entry's own transform chain, which is
            // what turns that fixture's `tx1` + 75% tint into the grey
            // PowerPoint paints rather than flat black.
            let placeholder_color = shape
                .body
                .as_ref()
                .and_then(|b| {
                    crate::theme::resolve_lst_style_level_color(
                        &b.unknown,
                        level,
                        clr_map,
                        scheme,
                    )
                })
                .or_else(|| shape
                .ph
                .as_ref()
                .and_then(|ph| {
                    placeholder_lst_style_color(
                        ph,
                        level,
                        layout_tree,
                        master_shape_tree,
                        clr_map,
                        scheme,
                    )
                }))
                .or_else(|| {
                    // The master `p:txStyles` chain's own COLOR tier --
                    // `master_tx_style_sz_centipt`'s color sibling
                    // (`crate::theme::resolve_master_tx_style_color`),
                    // reached only when the placeholder SHAPE's own
                    // `a:lstStyle` (just above, at every level) resolves
                    // nothing either. Real, pixel-verified gap:
                    // `Test_Examples/pptx/poi_2411-Performance_Up.pptx`
                    // slide13's own title run has an empty `<p:spPr/>` and
                    // empty `<a:lstStyle/>` at every level (slide, layout,
                    // AND the master's own title placeholder shape), so
                    // this whole chain up to here still resolves nothing
                    // -- yet real PowerPoint renders it in the master's
                    // own `<p:txStyles><p:titleStyle>` color, one tier
                    // further out than any placeholder SHAPE's own
                    // `a:lstStyle` ever reaches.
                    shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                        resolve_master_tx_style_color(
                            mt,
                            ph.ph_type.as_deref(),
                            level,
                            clr_map,
                            scheme,
                        )
                    })
                })
                .or_else(|| {
                    // ECMA-376's actual terminal color fallback
                    // (`ppt/presentation.xml`'s own `p:defaultTextStyle`)
                    // -- tried for EVERY shape (placeholder or not),
                    // unlike every tier above (all gated on `shape.ph`).
                    //
                    // **Real, pixel-verified gap**: `Test_Examples/pptx/
                    // lo_sd_tdf123684.pptx` slide1's own "TextBox 3" -- a
                    // genuinely non-placeholder shape (`shape.ph ==
                    // None`), so neither tier above it ever even attempts
                    // a lookup. Its six runs are bare `<a:rPr .../>`, no
                    // color anywhere in their own chain, yet real
                    // PowerPoint renders them white (this deck's own
                    // `p:defaultTextStyle` names `<a:schemeClr
                    // val="tx1"/>`, which its inverted `p:clrMap`
                    // resolves to white) -- not opaque black, this whole
                    // chain's previous terminal answer.
                    //
                    // **Deliberately not routed through
                    // [`resolve_master_tx_style_color`]'s own `otherStyle`
                    // tier just above, even though that tier's `ph_type:
                    // None` would reach it just as easily**: see
                    // [`crate::theme::default_text_style_color`]'s own doc
                    // comment for the independent, already-pixel-verified
                    // proof (`poi_45541_Footer.pptx`, `crate::text::
                    // default_text_style_algn`'s own fixture) that a
                    // genuinely non-placeholder shape never reaches
                    // `p:txStyles` at all, master-tier or not -- and this
                    // file's own `resolve_slide_text_runs_with_chain_does_
                    // not_fabricate_a_master_txstyles_color_for_a_non_
                    // placeholder_shape` test, which pins exactly that.
                    presentation_tree
                        .and_then(|pt| default_text_style_color(pt, level, clr_map, scheme))
                });
            // This run's own placeholder-chain text-SHADOW tier --
            // [`ResolvedTextRun::shadow`]'s own doc comment has the full
            // three-tier account and the real fixture this tier 2/3 pair
            // closes. Computed once per paragraph, same "level can differ
            // paragraph-to-paragraph" reasoning as `placeholder_color`
            // just above, consulted only after a run's own direct
            // `a:rPr/a:effectLst` ([`run_direct_outer_shadow`]) resolves
            // nothing (see `resolve_paragraph_text_runs`).
            let placeholder_shadow = shape
                .ph
                .as_ref()
                .and_then(|ph| {
                    placeholder_lst_style_shadow(
                        ph,
                        level,
                        layout_tree,
                        master_shape_tree,
                        clr_map,
                        scheme,
                    )
                })
                .or_else(|| {
                    // The master `p:txStyles` chain's own SHADOW tier --
                    // `resolve_master_tx_style_color`'s effect-category
                    // sibling, reached only when the placeholder SHAPE's
                    // own `a:lstStyle` (just above, at every level)
                    // resolves nothing either. This is the tier
                    // `Test_Examples/pptx/poi_45541_Footer.pptx` slide1's
                    // own title run actually resolves through -- its
                    // `<p:spPr/>` (no direct effectLst) and empty
                    // `<a:lstStyle/>` at every placeholder level leave
                    // this whole chain up to here still resolving
                    // nothing, yet real PowerPoint renders the shadow
                    // from the master's own
                    // `<p:txStyles><p:titleStyle>` entry, one tier
                    // further out than any placeholder SHAPE's own
                    // `a:lstStyle` ever reaches.
                    shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                        master_tx_style_outer_shadow(
                            mt,
                            ph.ph_type.as_deref(),
                            level,
                            clr_map,
                            scheme,
                        )
                    })
                });
            // The same two placeholder tiers for the run's REFLECTION text effect (the Treck theme's title style lives in the master's `p:txStyles`).
            let placeholder_reflection = shape
                .ph
                .as_ref()
                .and_then(|ph| {
                    placeholder_lst_style_reflection(ph, level, layout_tree, master_shape_tree)
                })
                .or_else(|| {
                    shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                        master_tx_style_reflection(mt, ph.ph_type.as_deref(), level)
                    })
                });
            // This paragraph's own placeholder-chain `@cap` tier, on the
            // identical three-tier ladder `placeholder_sz_centipt` above
            // walks (placeholder-shape `a:lstStyle`, then master
            // `p:txStyles`, then `p:defaultTextStyle`) -- run properties
            // must not resolve on a different chain from one another.
            // `Test_Examples/pptx/poi_60810.pptx` slide1 is the real
            // fixture: its title placeholder authors `cap="all"` on BOTH
            // slideLayout4's own title `a:lstStyle/a:lvl1pPr/a:defRPr`
            // and the master's `p:titleStyle`, and PowerPoint renders
            // "TODAY'S SESSION" where this engine rendered "Today's
            // session".
            let placeholder_caps = shape
                .ph
                .as_ref()
                .and_then(|ph| {
                    placeholder_lst_style_caps(ph, level, layout_tree, master_shape_tree)
                })
                .or_else(|| {
                    shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                        caps_kind_from_attr(&master_tx_style_def_rpr_attr(
                            mt,
                            ph.ph_type.as_deref(),
                            level,
                            b"cap",
                        )?)
                    })
                })
                .or_else(|| {
                    // Terminal tier, tried for EVERY shape -- not gated
                    // on `shape.ph`, same as its size counterpart.
                    presentation_tree.and_then(|pt| {
                        caps_kind_from_attr(&default_text_style_def_rpr_attr(pt, level, b"cap")?)
                    })
                });
            // The `@kern` tier of the same walk -- see [`ResolvedTextRun::kerning`] for the measurement. The shape's own `a:lstStyle`,
            // then the layout/master candidates', then the master's `p:txStyles`; `p:defaultTextStyle` only for a shape that is not a
            // placeholder (a placeholder's chain ends at its master: `poi_alterman_security`'s title is unkerned although its
            // `defaultTextStyle` authors `kern="1200"`).
            let authored_kern_centipt: Option<i32> = shape
                .body
                .as_ref()
                .and_then(|b| lst_style_lvl_def_rpr_attr(&b.unknown, level, "kern"))
                .and_then(|v| v.parse().ok())
                .or_else(|| {
                    shape.ph.as_ref().and_then(|ph| {
                        xenon_layout::placeholder::resolve_placeholder_property(
                            ph,
                            layout_tree,
                            master_shape_tree,
                            |candidate| {
                                lst_style_lvl_def_rpr_attr(
                                    &candidate.body.as_ref()?.unknown,
                                    level,
                                    "kern",
                                )?
                                .parse()
                                .ok()
                            },
                        )
                        .map(|(kern, _level)| kern)
                    })
                })
                .or_else(|| {
                    shape.ph.as_ref().zip(master_tree).and_then(|(ph, mt)| {
                        master_tx_style_def_rpr_attr(mt, ph.ph_type.as_deref(), level, b"kern")
                            .and_then(|v| v.parse().ok())
                    })
                })
                .or_else(|| {
                    if shape.ph.is_some() {
                        return None;
                    }
                    presentation_tree.and_then(|pt| {
                        default_text_style_def_rpr_attr(pt, level, b"kern")
                            .and_then(|v| v.parse().ok())
                    })
                });
            // Nothing authored anywhere in the chain: where the document DEFINES the style at this level (the master's title/body style of a
            // placeholder, the presentation's default text style of a text box) and it says nothing about `kern`, there is none; where it
            // defines no such style, PowerPoint's own default (12 pt) applies. See [`ResolvedTextRun::kerning`].
            let placeholder_kern_centipt: i32 = authored_kern_centipt.unwrap_or_else(|| {
                let style_defined = match shape.ph.as_ref() {
                    Some(ph) => master_tree
                        .and_then(|mt| master_tx_style_lvl_node(mt, ph.ph_type.as_deref(), level))
                        .is_some(),
                    None => presentation_tree
                        .is_some_and(|pt| default_text_style_defines_level(pt, level)),
                };
                if style_defined {
                    0
                } else {
                    DEFAULT_KERN_CENTIPT
                }
            });
            resolve_paragraph_text_runs(
                shape,
                slide_tree,
                paragraph_index,
                para,
                clr_map,
                scheme,
                upem,
                font_scale_pct1000,
                default_sz_centipt,
                placeholder_sz_centipt,
                placeholder_tracking_centipt,
                placeholder_color,
                placeholder_shadow,
                placeholder_reflection,
                placeholder_caps,
                placeholder_kern_centipt,
            )
        })
            .collect()
    };
    let base = resolve_all(autofit_font_scale_pct1000);
    // WordArt: a shape whose `a:bodyPr` carries a modeled `a:prstTxWarp`
    // does not paint its text at the authored `a:rPr@sz` at all -- the
    // text is fitted to the shape. Measured once at the authored size,
    // then resolved a second time at the fitted one; a shape with no
    // modeled warp (every shape in the corpus but one) keeps `base`
    // untouched and pays nothing.
    match word_art_fit_pct1000(shape, &base, font_scheme) {
        Some(fit) => resolve_all(Some(compose_font_scale_pct1000(
            autofit_font_scale_pct1000,
            fit,
        ))),
        None => base,
    }
}

/// **The placeholder text-color chain's one new tier**: `ph`'s matching
/// placeholder shape in `layout_tree`, then (if that level has no value)
/// `master_shape_tree` — the exact LR-A1 step 3 "first explicit value
/// along slide→layout→master wins" walk
/// [`xenon_layout::placeholder::resolve_placeholder_property`] already
/// implements once, generically, for the geometry/fill/line categories
/// (`xenon_layout::placeholder`'s own module doc: "Any future property
/// category ... should ... drive it through this one matching/level-walk
/// function") — reused here, unmodified, for a fourth: text color's own
/// `a:lstStyle` tier. The per-shape extraction closure is
/// [`crate::theme::resolve_lst_style_level_color`], applied to the
/// matched candidate's own `p:txBody`'s `UnknownBag`
/// (`candidate.body.as_ref()?.unknown` — a candidate with no `p:txBody`
/// at all, e.g. a placeholder authored with an empty run-less shape,
/// simply has nothing to extract, same "skip this level" treatment as a
/// matched shape with no `a:lstStyle` child).
fn placeholder_lst_style_color(
    ph: &PhRef,
    level: u8,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    xenon_layout::placeholder::resolve_placeholder_property(
        ph,
        layout_tree,
        master_shape_tree,
        |candidate| {
            let body = candidate.body.as_ref()?;
            resolve_lst_style_level_color(&body.unknown, level, clr_map, scheme)
        },
    )
    .map(|(color, _level)| color)
}

/// [`placeholder_lst_style_color`]'s text-SHADOW sibling: `ph`'s matching
/// placeholder shape's own `p:txBody/a:lstStyle` level entry, tried on
/// `layout_tree` first, then `master_shape_tree`
/// ([`xenon_layout::placeholder::resolve_placeholder_property`]'s own
/// layout-then-master walk, reused unmodified) -- tier 2 of the run-shadow
/// chain [`ResolvedTextRun::shadow`]'s own doc comment describes. The
/// per-shape extraction closure is [`crate::theme::lst_style_level_outer_
/// shadow`], applied to the matched candidate's own `p:txBody`'s
/// `UnknownBag` -- a candidate with no `p:txBody` at all simply has
/// nothing to extract, same "skip this level" treatment
/// [`placeholder_lst_style_color`] already gives that case.
fn placeholder_lst_style_shadow(
    ph: &PhRef,
    level: u8,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedOuterShadow> {
    xenon_layout::placeholder::resolve_placeholder_property(
        ph,
        layout_tree,
        master_shape_tree,
        |candidate| {
            let body = candidate.body.as_ref()?;
            lst_style_level_outer_shadow(&body.unknown, level, clr_map, scheme)
        },
    )
    .map(|(shadow, _level)| shadow)
}

/// [`placeholder_lst_style_shadow`]'s REFLECTION sibling: the layout-then-master placeholder shape's `a:lstStyle` level `a:defRPr/a:effectLst`, `Some(None)` when that level authors an
/// effect list without a reflection (the search ends there, see [`ResolvedTextRun::reflection`]).
fn placeholder_lst_style_reflection(
    ph: &PhRef,
    level: u8,
    layout_tree: Option<&ShapeTree>,
    master_shape_tree: Option<&ShapeTree>,
) -> Option<Option<ResolvedReflection>> {
    xenon_layout::placeholder::resolve_placeholder_property(
        ph,
        layout_tree,
        master_shape_tree,
        |candidate| {
            let body = candidate.body.as_ref()?;
            lst_style_level_reflection(&body.unknown, level)
        },
    )
    .map(|(reflection, _level)| reflection)
}

/// **FIX-PLAN-001 §3.3**: which of `p:txStyles`' three lists a
/// placeholder type resolves through, ECMA-376's own convention (the
/// same type-class grouping [`crate::theme`]'s `p:style` resolution
/// text describes for the position/fill/line categories, applied here to
/// the text-style-list category, which is keyed by TYPE, not by
/// idx-matched shape instance the way `p:txStyles` has no per-instance
/// concept at all — every placeholder of a given type-class shares one
/// master-level default): `title`/`ctrTitle` → `titleStyle`;
/// `body`/`subTitle`, and an **absent** `@type` (ECMA's own "a `body`-
/// typed placeholder by default" rule, [`PhRef::ph_type`]'s own doc
/// comment) → `bodyStyle`; every other named type (`dt`/`ftr`/`sldNum`/
/// `pic`/`chart`/`tbl`/`clipArt`/`media`/`obj`/…) → `otherStyle`.
fn tx_style_name_for_ph_type(ph_type: Option<&str>) -> &'static [u8] {
    match ph_type {
        Some("title" | "ctrTitle") => b"titleStyle",
        Some("body" | "subTitle") | None => b"bodyStyle",
        Some(_) => b"otherStyle",
    }
}

/// `a:lvlNpPr`'s own tag name for a 0-based paragraph list level —
/// ECMA's own `N = level + 1` convention (`a:lvl1pPr`..`a:lvl9pPr`,
/// levels 0-8 per [`xenon_model::tree::ParaProps::level`]'s own doc
/// comment). An out-of-range level (preserved-as-authored per that same
/// doc comment, never range-validated at lift) clamps to `lvl9pPr` --
/// ECMA's own deepest defined level, a reasonable "at least try the
/// deepest real list-style entry" fallback rather than resolving nothing
/// at all for a technically-invalid-but-real authored value.
fn lvl_ppr_tag(level: u8) -> [u8; 7] {
    let n = level.saturating_add(1).min(9);
    let digit = b'0' + n;
    [b'l', b'v', b'l', digit, b'p', b'P', b'r']
}

fn local_tag(name: &[u8]) -> &[u8] {
    match name.iter().position(|&b| b == b':') {
        Some(pos) => &name[pos + 1..],
        None => name,
    }
}

/// Depth-first search from `node` (inclusive) for the first element
/// whose local (namespace-prefix-stripped) tag name is `local` --
/// `xenon_core::theme`'s own private `find_first_by_local_name` helper,
/// duplicated here rather than shared across a crate-internal module
/// boundary for a single small function (same tradeoff `theme.rs`'s own
/// `local_tag` already accepts for its one call site).
fn find_first_by_local_name(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
    let n = tree.node(node);
    let RawKind::Element { name, children, .. } = &n.kind else {
        return None;
    };
    if local_tag(name) == local {
        return Some(node);
    }
    for &child in children {
        if let Some(found) = find_first_by_local_name(tree, child, local) {
            return Some(found);
        }
    }
    None
}

/// **FIX-PLAN-001 §3.3's actual read**: `master_tree`'s
/// `p:txStyles/{titleStyle,bodyStyle,otherStyle}` (keyed by `ph_type`,
/// [`tx_style_name_for_ph_type`]) → its `a:lvlNpPr` entry at `level`
/// ([`lvl_ppr_tag`]) → that entry's own `a:defRPr@sz`. `None` at any
/// missing step (no `p:txStyles` at all, no matching style list, no
/// entry for this exact level, no `defRPr`, no `@sz`, or an unparseable
/// `@sz`) -- every one of those is "nothing to inherit here", never
/// treated as zero or fabricated.
fn master_tx_style_sz_centipt(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
) -> Option<i32> {
    let root = master_tree.root_index();
    let tx_styles = find_first_by_local_name(master_tree, root, b"txStyles")?;
    let style_node =
        find_first_by_local_name(master_tree, tx_styles, tx_style_name_for_ph_type(ph_type))?;
    let lvl_tag = lvl_ppr_tag(level);
    let lvl_node = find_first_by_local_name(master_tree, style_node, &lvl_tag)?;
    let def_rpr = find_first_by_local_name(master_tree, lvl_node, b"defRPr")?;
    let RawKind::Element { attrs, .. } = &master_tree.node(def_rpr).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| a.name.as_slice() == b"sz")
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .and_then(|s| s.parse().ok())
}

/// Shared navigation prefix for this master `p:txStyles` chain's two
/// newer sibling readers ([`master_tx_style_algn`], [`master_tx_style_
/// bullet`]) — the same `p:txStyles` -> `{title,body,other}Style` ->
/// `a:lvlNpPr` walk [`master_tx_style_sz_centipt`]'s own body already
/// inlines (kept as-is there, untouched, rather than refactored onto this
/// shared helper, to avoid touching that already-tested function for this
/// run's own unrelated new siblings). Returns the `a:lvlNpPr` entry's own
/// node index, or `None` at any missing step (no `p:txStyles` at all, no
/// matching style list, no entry at this exact level) — same "nothing to
/// inherit at this tier" posture as every other reader in this chain.
fn master_tx_style_lvl_node(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
) -> Option<usize> {
    let root = master_tree.root_index();
    let tx_styles = find_first_by_local_name(master_tree, root, b"txStyles")?;
    let style_node =
        find_first_by_local_name(master_tree, tx_styles, tx_style_name_for_ph_type(ph_type))?;
    let lvl_tag = lvl_ppr_tag(level);
    find_first_by_local_name(master_tree, style_node, &lvl_tag)
}

/// `xenon_model::lift`'s own (private) `align_kind` duplicated here — same
/// "duplicate a small leaf-mapping helper across a crate-internal module
/// boundary" tradeoff this whole file's own [`lvl_ppr_tag`]/
/// [`crate::theme::lvl_ppr_tag_name`] pair already establishes, needed
/// since that lift-time mapping is private to `xenon-model`'s own lift
/// module. ECMA `ST_TextAlignType`'s full 7-value lexical space
/// ([`AlignKind`]'s own doc comment: the SPEC-01 table's own listing
/// undercounts it by omitting `justLow`).
fn align_kind_from_str(s: &str) -> Option<AlignKind> {
    Some(match s {
        "l" => AlignKind::Left,
        "ctr" => AlignKind::Center,
        "r" => AlignKind::Right,
        "just" => AlignKind::Justify,
        "justLow" => AlignKind::JustifyLow,
        "dist" => AlignKind::Distribute,
        "thaiDist" => AlignKind::ThaiDistribute,
        _ => return None,
    })
}

/// The master `p:txStyles` chain's own paragraph-ALIGNMENT tier — the
/// real, pixel-verified gap `Test_Examples/pptx/poi_2411-Performance_Up.
/// pptx` slide13's own title paragraph exposes: no `a:pPr` at all (so no
/// direct `@algn`), yet the matching master `<p:titleStyle><a:lvl1pPr
/// algn="ctr">` names real PowerPoint's own centered title alignment,
/// previously never consulted by [`resolve_slide_paragraph_aligns`] at
/// any tier (that function's own doc comment: "direct `a:pPr` attribute
/// only, no chain" -- true before this reader). `@algn` sits directly on
/// the matched `a:lvlNpPr` element's own opening tag (unlike size/color,
/// which read a nested `a:defRPr` child) -- read straight off
/// [`master_tx_style_lvl_node`]'s own node attrs. `None` at any missing
/// step, or an authored `@algn` value outside the recognized 7
/// ([`align_kind_from_str`]) -- never fabricated.
fn master_tx_style_algn(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
) -> Option<AlignKind> {
    let lvl_node = master_tx_style_lvl_node(master_tree, ph_type, level)?;
    let RawKind::Element { attrs, .. } = &master_tree.node(lvl_node).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| a.name.as_slice() == b"algn")
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .and_then(align_kind_from_str)
}

/// [`master_tx_style_algn`]'s numeric sibling: the master `p:txStyles`
/// entry's own `a:lvlNpPr@`*attr* at `level`, parsed as EMU. Used for
/// `@marL`/`@marR`/`@indent`.
///
/// **The real, pixel-verified gap this tier closes**:
/// `Test_Examples/pptx/poi_60810.pptx` slide1's body paragraphs author no
/// `a:pPr@marL` at all, and neither its slide nor its slideLayout4
/// content placeholder carries an `a:lstStyle` saying anything about
/// margins -- the indentation lives solely in `slideMaster1.xml`'s own
/// `<p:bodyStyle><a:lvl1pPr marL="342900" indent="-342900">` /
/// `<a:lvl2pPr marL="742950" indent="-285750">`. Without this tier every
/// bulleted line rendered flush at the shape's own text inset.
fn master_tx_style_attr_emu(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
    attr: &[u8],
) -> Option<i64> {
    let lvl_node = master_tx_style_lvl_node(master_tree, ph_type, level)?;
    let RawKind::Element { attrs, .. } = &master_tree.node(lvl_node).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| a.name.as_slice() == attr)
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .and_then(|s| s.parse().ok())
}

/// The master `p:txStyles` chain's own paragraph-BULLET tier — the real,
/// pixel-verified gap `Test_Examples/pptx/poi_2411-Performance_Up.pptx`
/// slide13's own three body paragraphs expose: no `a:pPr` at all on any of
/// them (so no direct `a:buChar`/`a:buNone`/`a:buAutoNum`), yet the
/// matching master `<p:bodyStyle><a:lvl1pPr><a:buChar char="•"/>` names
/// real PowerPoint's own bullet glyph, previously never consulted by
/// [`resolve_slide_paragraph_bullets`] at any tier. Unlike `@algn`,
/// `a:buChar`/`a:buNone`/`a:buAutoNum`/`a:buFont` are `a:lvlNpPr`'s own
/// **children** (siblings of `a:defRPr`, not nested inside it) -- scanned
/// directly off [`master_tx_style_lvl_node`]'s own direct child list
/// (never recursing into `a:defRPr`'s own children, unlike
/// [`find_first_by_local_name`]'s DFS -- these bullet elements are never
/// nested that deep in real, conformant XML, and a direct-children-only
/// scan cannot mistake one of `a:defRPr`'s own descendants for a sibling),
/// first-match-wins per ECMA's own "exactly one of buNone/buChar/
/// buAutoNum" choice group (real, conformant decks never author more than
/// one; this reader simply keeps the first found rather than validating
/// uniqueness). `a:buFont` is independent of which (if any) kind element
/// is present, and is scanned for regardless.
///
/// Returns `(kind, font_typeface)` — `(None, None)` at any missing step
/// (no `p:txStyles` at all, no matching style list, no entry at this exact
/// level, or the level entry has neither a kind element nor a `a:buFont`)
/// -- never fabricated. `a:buSzPct`/`a:buSzPts` are read by
/// [`master_tx_style_bullet_size`], walked separately like the colour: an
/// absent size is "100% of the paragraph's own reference run size", the
/// right default for a tier that authors none and wrong for a master that
/// authors 80% -- this function used to be documented as leaving the size
/// out on the first reading alone.
fn master_tx_style_bullet(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
) -> (Option<BulletKind>, Option<String>) {
    let Some(lvl_node) = master_tx_style_lvl_node(master_tree, ph_type, level) else {
        return (None, None);
    };
    let RawKind::Element { children, .. } = &master_tree.node(lvl_node).kind else {
        return (None, None);
    };
    let mut kind: Option<BulletKind> = None;
    let mut font_typeface: Option<String> = None;
    for &child in children {
        let RawKind::Element { name, attrs, .. } = &master_tree.node(child).kind else {
            continue;
        };
        match local_tag(name) {
            b"buNone" if kind.is_none() => kind = Some(BulletKind::None),
            b"buChar" if kind.is_none() => {
                kind = attrs
                    .iter()
                    .find(|a| a.name.as_slice() == b"char")
                    .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
                    .map(|s| BulletKind::Char(s.to_string()));
            }
            b"buAutoNum" if kind.is_none() => {
                kind = attrs
                    .iter()
                    .find(|a| a.name.as_slice() == b"type")
                    .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
                    .map(|scheme| {
                        let start_at = attrs
                            .iter()
                            .find(|a| a.name.as_slice() == b"startAt")
                            .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
                            .and_then(|s| s.parse::<i32>().ok());
                        BulletKind::AutoNum {
                            scheme: scheme.to_string(),
                            start_at,
                        }
                    });
            }
            b"buFont" => {
                font_typeface = attrs
                    .iter()
                    .find(|a| a.name.as_slice() == b"typeface")
                    .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
                    .map(str::to_string);
            }
            _ => {}
        }
    }
    (kind, font_typeface)
}

/// [`master_tx_style_bullet`]'s size sibling: the master `p:txStyles`
/// level entry's own `a:buSzPct`/`a:buSzPts`/`a:buSzTx`, as the unconverted
/// [`PctOrPts`] a paragraph's own direct size resolves to (`a:buSzTx` is an
/// explicit 100%, see [`lst_style_lvl_bullet_size`]).
///
/// **The real fixture this tier closes**: `Test_Examples/pptx/
/// poi_45541_Footer.pptx` (and its two sibling decks, 33 ground-truth
/// slides) authors `<a:buSzPct val="80000"/>` in its master's `bodyStyle`
/// `lvl1pPr` and nothing about bullet size anywhere closer. PowerPoint's
/// export paints that deck's `Wingdings` `l` bullet as a disc 19.3 px
/// across on a 32 pt line; this engine read no size from any tier but the
/// paragraph's own, painted every bullet at 100%, and so drew it 24.1 px
/// across. The same silent 100% sat under every master that authors a size:
/// 29 decks of the corpus do.
///
/// Walked separately from the kind/font pair for the reason
/// [`master_tx_style_bullet_color`] records: a paragraph can take its
/// bullet KIND from this tier and its SIZE from a closer one, or the
/// reverse. Same direct-children-only scan, same `None`-at-any-missing-step
/// posture.
fn master_tx_style_bullet_size(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
) -> Option<PctOrPts> {
    let lvl_node = master_tx_style_lvl_node(master_tree, ph_type, level)?;
    let RawKind::Element { children, .. } = &master_tree.node(lvl_node).kind else {
        return None;
    };
    for &child in children {
        let RawKind::Element { name, attrs, .. } = &master_tree.node(child).kind else {
            continue;
        };
        let val = || {
            attrs
                .iter()
                .find(|a| a.name.as_slice() == b"val")
                .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
                .and_then(|s| s.parse::<i32>().ok())
        };
        match local_tag(name) {
            b"buSzPct" => return val().map(PctOrPts::Pct),
            b"buSzPts" => return val().map(PctOrPts::Pts),
            b"buSzTx" => return Some(PctOrPts::Pct(100_000)),
            _ => {}
        }
    }
    None
}

/// [`master_tx_style_bullet`]'s colour sibling: the master `p:txStyles`
/// level entry's own `a:buClr`, read as an unresolved [`ColorValue`] for
/// the caller to put through [`color_value_rgb`] with the slide's own
/// colour map and scheme.
///
/// Walked separately rather than folded into the tuple
/// [`master_tx_style_bullet`] returns, because `a:buClr` resolves through
/// its own independent tier chain — a paragraph can perfectly well take
/// its bullet KIND from this master tier and its bullet COLOUR from a
/// closer one, or the reverse. Same direct-children-only scan over the
/// level entry, and the same `None`-at-any-missing-step posture, that
/// function's own doc comment records.
fn master_tx_style_bullet_color(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
) -> Option<ColorValue> {
    let lvl_node = master_tx_style_lvl_node(master_tree, ph_type, level)?;
    let RawKind::Element { children, .. } = &master_tree.node(lvl_node).kind else {
        return None;
    };
    let bu_clr = children.iter().copied().find(|&child| {
        matches!(&master_tree.node(child).kind,
            RawKind::Element { name, .. } if local_tag(name) == b"buClr")
    })?;
    let RawKind::Element {
        children: clr_kids, ..
    } = &master_tree.node(bu_clr).kind
    else {
        return None;
    };
    for &child in clr_kids {
        let RawKind::Element { name, attrs, .. } = &master_tree.node(child).kind else {
            continue;
        };
        let attr = |want: &[u8]| {
            attrs
                .iter()
                .find(|a| a.name.as_slice() == want)
                .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
                .map(str::to_string)
        };
        match local_tag(name) {
            b"srgbClr" => return attr(b"val").map(ColorValue::Srgb),
            b"schemeClr" => return attr(b"val").map(ColorValue::Scheme),
            b"prstClr" => return attr(b"val").map(ColorValue::Preset),
            b"sysClr" => {
                return attr(b"val").map(|name| ColorValue::Sys {
                    name,
                    last_clr: attr(b"lastClr"),
                })
            }
            _ => {}
        }
    }
    None
}

/// The presentation-level `p:defaultTextStyle` chain's own paragraph-
/// ALIGNMENT tier -- ECMA-376's actual terminal fallback for paragraph
/// alignment, previously never consulted anywhere in this crate (an
/// exhaustive grep of `crates/` for `defaultTextStyle`/`default_text_
/// style` before this reader existed found exactly one hit: a doc
/// comment on `xenon_model::tree::LiftedPresentation` recording that
/// `p:defaultTextStyle` is preserved wholesale in that type's own
/// catch-all `unknown` bag, round-tripped as bytes but never mined into
/// queryable data). `ppt/presentation.xml`'s `p:defaultTextStyle` is one
/// `CT_TextListStyle` -- the same shape as each of the master `p:txStyles`
/// lists [`master_tx_style_algn`] already reads -- but unkeyed: no
/// `{title,body,other}Style`-style type selection, so this reader (unlike
/// [`master_tx_style_lvl_node`]) needs no `ph_type` argument at all and
/// applies identically regardless of placeholder type, or to a shape with
/// none.
///
/// **The real, pixel-verified gap**: `Test_Examples/pptx/
/// poi_45541_Footer.pptx` slide1's own two non-placeholder text boxes
/// (`Rectangle 4`/`Text Box 8`, ids 584708/584712) author no `algn`
/// anywhere in their own chain (no direct `a:pPr@algn`, an empty own
/// `<a:lstStyle/>`) -- both are non-placeholder shapes (`p:nvPr` is
/// present but empty, no `p:ph` child), so neither the placeholder-
/// `a:lstStyle` tier nor [`master_tx_style_algn`] above ever even
/// attempts a lookup for them (both gated on `shape.ph`). Both shapes'
/// own `a:xfrm` centers them exactly on the slide (`off.x + ext.cx/2 ==
/// slide_width/2`, independently, for both), and real PowerPoint renders
/// both centered. The only node in the slide -> layout -> master ->
/// presentation chain naming `algn="ctr"` for either is this deck's own
/// `p:defaultTextStyle/a:lvl1pPr` -- the master's own `p:otherStyle`
/// (the tier a genuinely non-placeholder shape would fall to, were that
/// tier ever reachable for one) says `algn="l"` instead, so a future
/// change reusing this fixture cannot pass by accident from that tier.
///
/// `None` at any missing step (no `p:defaultTextStyle` at all, no entry
/// at this exact level, no `@algn`), or an authored `@algn` outside the
/// recognized 7 ([`align_kind_from_str`]) -- never fabricated.
fn default_text_style_algn(presentation_tree: &RawTree, level: u8) -> Option<AlignKind> {
    let root = presentation_tree.root_index();
    let default_text_style =
        find_first_by_local_name(presentation_tree, root, b"defaultTextStyle")?;
    let lvl_tag = lvl_ppr_tag(level);
    let lvl_node = find_first_by_local_name(presentation_tree, default_text_style, &lvl_tag)?;
    let RawKind::Element { attrs, .. } = &presentation_tree.node(lvl_node).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| a.name.as_slice() == b"algn")
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .and_then(align_kind_from_str)
}

/// [`default_text_style_algn`]'s numeric sibling -- `p:defaultTextStyle`'s
/// own `a:lvlNpPr@`*attr* at `level`, parsed as EMU. ECMA's terminal
/// tier for `@marL`/`@marR`/`@indent`, tried for every shape (placeholder
/// or not), same as its alignment counterpart.
fn default_text_style_attr_emu(
    presentation_tree: &RawTree,
    level: u8,
    attr: &[u8],
) -> Option<i64> {
    let root = presentation_tree.root_index();
    let default_text_style =
        find_first_by_local_name(presentation_tree, root, b"defaultTextStyle")?;
    let lvl_tag = lvl_ppr_tag(level);
    let lvl_node = find_first_by_local_name(presentation_tree, default_text_style, &lvl_tag)?;
    let RawKind::Element { attrs, .. } = &presentation_tree.node(lvl_node).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| a.name.as_slice() == attr)
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .and_then(|s| s.parse().ok())
}

/// [`default_text_style_algn`]'s own text-SIZE sibling -- the
/// `p:defaultTextStyle` analog of [`master_tx_style_sz_centipt`], minus
/// that function's own leading `ph_type`-keyed style-list selection step
/// (same "one unkeyed `CT_TextListStyle`" shape [`default_text_style_algn`]'s
/// own doc comment already establishes; [`crate::theme::default_text_style_color`]'s
/// own doc comment has this reader's full "why not
/// [`master_tx_style_sz_centipt`]'s own `otherStyle`" rationale, its color-
/// tier sibling). `None` at any missing step (no `p:defaultTextStyle` at
/// all, no entry at this exact level, no `defRPr`, no `@sz`, or an
/// unparseable `@sz`) -- never fabricated, same posture
/// [`master_tx_style_sz_centipt`] already takes.
///
/// **The analogous size-tier gap `crate::theme::default_text_style_color`'s
/// own doc comment flags but cannot itself demonstrate**: `Test_Examples/
/// pptx/lo_sd_tdf123684.pptx` slide1's own master `otherStyle` and its
/// `ppt/presentation.xml` own `p:defaultTextStyle` happen to name the
/// identical `sz="1800"` at level 0, so that one fixture's own pixels
/// cannot distinguish this tier from the (wrong, for a non-placeholder
/// shape) master one -- this reader exists so a future deck whose two
/// sizes actually differ still resolves the real PowerPoint answer, the
/// same "keep size and color on the identical tier chain" consistency
/// [`resolve_shape_text_runs`]'s own `placeholder_sz_centipt`/
/// `placeholder_color` pair already maintains for every earlier tier.
/// **Why this tier is NOT gated to non-placeholder shapes, unlike its
/// `@b`/`@i` siblings** ([`placeholder_chain_bool`], whose gate
/// `poi_alterman_security.pptx` proved necessary in pixels).
///
/// The question was put to the corpus rather than argued. Gating this
/// tier could only change a render where, on one placeholder run, ALL of
/// these hold: no `a:rPr@sz`; no `a:pPr/a:defRPr@sz`; no `@sz` from the
/// layout's or master's matching placeholder `a:lstStyle` at that level;
/// **no `@sz` from the master `p:txStyles` entry either**; a
/// `p:defaultTextStyle@sz` that does exist; and a value differing from
/// the terminal engine default, so the two rules are distinguishable at
/// all. Counting placeholder runs surviving each condition across all
/// 285 `Test_Examples` decks:
///
/// | condition | runs surviving |
/// |---|---|
/// | placeholder runs | 2012 |
/// | no `a:rPr@sz` | 1282 |
/// | no `a:pPr/a:defRPr@sz` | 1282 |
/// | no placeholder `a:lstStyle@sz` | 1074 |
/// | **no master `p:txStyles@sz`** | **0** |
///
/// Every one of the 1074 runs that gets that far is answered by the
/// master `p:txStyles` tier, so this tier is **unreachable for a
/// placeholder shape anywhere in the corpus**. The healthy funnel
/// (2012 → 1282 → 1074) is what makes that zero a fact rather than an
/// under-matching bug — the population stays large right up to the
/// single filter that fires.
///
/// **The mechanism is NOT "masters always write `p:txStyles`"** — that
/// is false, and measurably so: of 335 masters in the corpus only 202
/// carry a `p:txStyles` element at all, so **133 (40%) have none**. Two
/// independent facts produce the zero instead:
///
/// 1. No placeholder run *reaches* any of those 133. The decks owning
///    them contain **no placeholder shapes at all** — the 100
///    `gslides_*` Google Slides exports plus ~10 LibreOffice-authored
///    decks emit every shape as a plain `<p:sp>` with no `<p:ph>`
///    whatsoever (verified: `gslides_002_text_heavy_4sl` has 12 `p:sp`
///    and 0 `p:ph`). Placeholder runs whose chain reaches a
///    `txStyles`-less master: **0**.
/// 2. For all 1074 placeholder runs that do reach the master tier, that
///    master has `p:txStyles` *and* the matching (style, level) entry
///    carries a `@sz`.
///
/// So a deck that WOULD discriminate is one with real placeholder shapes
/// whose master lacks `p:txStyles` (or whose relevant level lacks
/// `@sz`) — a combination this corpus does not contain. Gating is
/// therefore a provable no-op on all 285 decks: no fixture can
/// distinguish the two rules, no test could fail for the right reason,
/// and the repo's red-then-green rule says do not change behaviour on a
/// path no evidence reaches.
///
/// If a future deck ever does reach here on a placeholder,
/// [`placeholder_chain_bool`]'s gate is the established precedent and
/// master's own `b7a5b93` ("resolve NON-placeholder shape text
/// color/size via presentation `defaultTextStyle`") is the matching
/// colour/size semantics.
/// One size with the shape's own cached `a:bodyPr/a:normAutofit/
/// @fontScale` applied, **quantised to a whole point**.
///
/// The scaling itself is a plain Pct1000 multiply through the single
/// [`round_emu`] site (B.2/B.46). The quantisation is the measured part:
/// PowerPoint does not render an autofit-scaled size at its exact
/// fractional value, it renders it at a whole point.
///
/// **Two independent decks, two different typefaces, measured against
/// real PowerPoint exports by fitting each render's own word-start
/// offsets to that typeface's own `hmtx` advances:**
///
/// | fixture | authored | x fontScale | exact | PowerPoint renders |
/// |---|---|---|---|---|
/// | `poi_aptia.pptx` "Rectangle 2" (Arial Bold) | `sz="4400"` | 62.5% | 27.50pt | **28pt** (fit error 0.4%; 27.5 is off 1.4%, 27.0 off 3.2%) |
/// | `poi_pptx2svg.pptx` "Content Placeholder 4" para 2 (Calibri) | `sz="1600"` | 85% | 13.60pt | **~13.95pt**, i.e. 14 |
/// | `poi_pptx2svg.pptx` same shape, para 0 — CONTROL | `sz="2000"` | 85% | 17.00pt | **17pt**, unchanged |
///
/// The control matters: a shape-wide rescale would have moved the 17pt
/// paragraph too, and it does not — only the sizes that were not already
/// whole points move. That is what makes this quantisation rather than a
/// different scale factor.
///
/// **Which rounding rule, settled by measurement.** An earlier form of
/// this comment recorded that every autofit product then measured
/// (27.50, 13.60, 23.80, 39.95) had a fractional part `>= 0.5`, so
/// half-away-from-zero and *ceiling* could not be told apart, and that
/// half-away was chosen only for consistency with [`round_emu`]. A fifth
/// case has since been measured and that gap is closed:
///
/// | fixture | authored | x fontScale | exact | PowerPoint renders |
/// |---|---|---|---|---|
/// | `poi_aptia.pptx` slide 3 "Content Placeholder 2" (Arial) | `sz="2400"` | 92.5% | **22.20pt** | **22pt** — rounds **DOWN** |
///
/// Measured the same way as the sizes above -- fitting the export's own
/// ink widths to Arial's real `glyf`/`hmtx` metrics -- over the eleven
/// rendered lines of that shape: mean 21.999pt, sd 0.072, range
/// 21.83..22.08, against 22.00 exactly and 23.00 a full point away. The
/// same script recovers 32.00pt to within 0.15% for that slide's title,
/// which authors no `a:normAutofit` and therefore has a known answer.
///
/// So across all five measured cases: **truncation/floor is excluded**
/// (27.50 -> 28 and 13.60 -> 14 both round up), and **ceiling is
/// excluded** (22.20 -> 22 rounds down). Exactly two rules survive every
/// case -- half-away-from-zero and half-to-**even** -- and they differ
/// only on a product ending in exactly `.5` whose lower integer is even
/// (22.50 would give 23 and 22 respectively). The corpus's only `.5`
/// case is 27.50, whose lower integer 27 is odd, so both rules agree on
/// it. Half-away-from-zero is implemented, which matches [`round_emu`],
/// the repo's one rounding rule; nothing in the corpus can currently
/// distinguish it from half-to-even, and no rendered fixture depends on
/// the difference.
fn autofit_scaled_sz_centipt(sz_centipt: i32, scale_pct1000: i32) -> i32 {
    let scaled = round_emu(i128::from(sz_centipt) * i128::from(scale_pct1000), 100_000);
    if scale_pct1000 >= 100_000 {
        // No shrink: autofit chose nothing, so there is no
        // autofit-chosen size to quantise and the AUTHORED size stands.
        // PowerPoint renders an authored fractional size (12.5pt is
        // ordinary) perfectly faithfully — quantising here would corrupt
        // one on the strength of an `a:normAutofit` that did nothing.
        // Every fixture behind the quantisation has a scale BELOW 100%;
        // extending it to the no-shrink case would be speculation, not
        // measurement.
        return i32::try_from(scaled).unwrap_or(sz_centipt);
    }
    // Quantise to a whole point: 100 centipoints. REL-REQ-5 -- the
    // `i32::try_from` degrades to the unscaled size on a pathological
    // overflow rather than panicking, the same posture the un-quantised
    // multiply already took.
    let whole_points = round_emu(i128::from(scaled), 100).saturating_mul(100);
    i32::try_from(whole_points).unwrap_or(sz_centipt)
}

fn default_text_style_sz_centipt(presentation_tree: &RawTree, level: u8) -> Option<i32> {
    let root = presentation_tree.root_index();
    let default_text_style =
        find_first_by_local_name(presentation_tree, root, b"defaultTextStyle")?;
    let lvl_tag = lvl_ppr_tag(level);
    let lvl_node = find_first_by_local_name(presentation_tree, default_text_style, &lvl_tag)?;
    let def_rpr = find_first_by_local_name(presentation_tree, lvl_node, b"defRPr")?;
    let RawKind::Element { attrs, .. } = &presentation_tree.node(def_rpr).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| a.name.as_slice() == b"sz")
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .and_then(|s| s.parse().ok())
}

#[allow(clippy::too_many_arguments)] // five more than the base 6 (title-aware terminal default + FIX-PLAN-001 §3.3's placeholder_sz_centipt + resolve_run_color_full's slide_tree + this run's own placeholder_color + placeholder_shadow, folded in alongside the shape reference that replaced the bare shape_id)
fn resolve_paragraph_text_runs(
    shape: &Shape,
    slide_tree: Option<&RawTree>,
    paragraph_index: u32,
    para: &Paragraph,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    upem: u16,
    font_scale_pct1000: Option<i32>,
    default_sz_centipt: i32,
    placeholder_sz_centipt: Option<i32>,
    placeholder_tracking_centipt: Option<i32>,
    placeholder_color: Option<ResolvedColor>,
    placeholder_shadow: Option<ResolvedOuterShadow>,
    placeholder_reflection: Option<Option<ResolvedReflection>>,
    placeholder_caps: Option<CapsKind>,
    placeholder_kern_centipt: i32,
) -> Vec<ResolvedTextRun> {
    para.runs
        .iter()
        .enumerate()
        .filter_map(|(ri, run)| {
            // Same `u32::try_from`-not-`as` REL-REQ-5 discipline as the
            // paragraph index above.
            let run_index = u32::try_from(ri).ok()?;
            // Full LR-A1 chain, closest-wins: (1) the run's own `r_pr`
            // (direct properties always win, unchanged); (2) FIX-PLAN-001
            // §3.3's middle tier, the shape's own placeholder-matched
            // master `p:txStyles` entry (`placeholder_sz_centipt`,
            // already `None` for every non-placeholder shape and every
            // shape whose master has nothing at this level); (3)
            // `default_sz_centipt`, the caller's own already-decided
            // terminal engine default -- `TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT`
            // for a title/ctrTitle placeholder shape with no master
            // `p:txStyles` entry either, `DEFAULT_SZ_CENTIPT` otherwise
            // (see `is_title_placeholder`'s own doc comment).
            // Tier 1.5, between the run's own `a:rPr@sz` and the
            // placeholder chain: this run's own **paragraph**'s
            // `a:pPr/a:defRPr@sz` (ECMA-376 §21.1.2.2.5's default run
            // properties). Closer to the run than any placeholder/master
            // tier -- it is authored on the run's own parent element --
            // so it wins over them, while the run's own `a:rPr@sz` still
            // wins over it. See [`para_def_rpr_sz_centipt`]'s own doc
            // comment for the real fixture (`poi_bug63290.pptx` slide1,
            // where the first run has no `a:rPr` at all and rendered at
            // the 18pt engine default instead of the authored 40pt).
            let sz_centipt = run
                .r_pr
                .as_ref()
                .and_then(|p| p.sz_centipt)
                .or_else(|| para_def_rpr_sz_centipt(para))
                .or(placeholder_sz_centipt)
                .unwrap_or(default_sz_centipt);
            // Apply the shape's own cached autofit fontScale, if any --
            // same `round_emu`-as-the-one-rounding-site discipline
            // `xenon-layout::color` already uses for every other Pct1000
            // scale (B.2/B.46). REL-REQ-5: `i32::try_from`'s `unwrap_or`
            // degrades to the unscaled size on a pathological overflow,
            // never panics.
            let sz_centipt = match font_scale_pct1000 {
                Some(scale) => autofit_scaled_sz_centipt(sz_centipt, scale),
                None => sz_centipt,
            };
            // `a:rPr@spc`, on the identical closest-wins chain the size
            // just took -- see [`ResolvedTextRun::tracking_centipt`] for
            // why it is resolved through the chain rather than directly,
            // and for the `poi_KEY02.pptx` master tier that measured it.
            // `0` is "nothing authored", which is almost every run, and
            // leaves the advances bit-for-bit as they were.
            //
            // Deliberately NOT scaled by `font_scale_pct1000`. Autofit
            // shrinks the type size; ECMA states `@spc` as an absolute
            // measure in its own right, and PowerPoint's own autofit UI
            // reports a font scale and a line-spacing reduction, never a
            // tracking one. Nothing in this corpus authors both, so this
            // is an untested reading rather than a measured one, and it
            // is recorded as such.
            let tracking_centipt = run
                .r_pr
                .as_ref()
                .and_then(|p| p.tracking_centipt)
                .or_else(|| para_def_rpr_tracking_centipt(para))
                .or(placeholder_tracking_centipt)
                .unwrap_or(0);
            // The same closest-wins chain as size, one tier further:
            // (1) the run's own direct color, or its owning shape's own
            // `p:style/a:fontRef` ([`resolve_run_color_full`]'s own two
            // tiers); (2) absent both, this paragraph's own placeholder-
            // chain `a:lstStyle` color (`placeholder_color`, computed once
            // per paragraph by the caller -- see
            // [`placeholder_lst_style_color`]); (3) the hardcoded terminal
            // default, unchanged.
            let color_spec = run.r_pr.as_ref().and_then(|p| p.color.as_ref());
            // Tier 1's own other half: a run's `a:rPr/a:gradFill` (a
            // gradient TEXT fill) sits in the same `EG_FillProperties`
            // choice slot `color_spec`'s `a:solidFill` does -- a run has
            // one or the other, never both -- so it belongs at exactly the
            // same tier, ahead of this paragraph's own `a:defRPr` and the
            // placeholder chain, not behind them. Guarded on
            // `color_spec.is_none()` anyway: a malformed run authoring
            // both keeps the lifted `a:solidFill` this engine already
            // honored, rather than silently changing which one wins.
            //
            // The gradient is collapsed to one flat color
            // ([`run_direct_gradient_mean_color`], whose doc comment
            // carries the fixture, the arithmetic and the backend
            // limitation behind the approximation) -- an approximation of
            // a gradient, replacing a fabricated black that approximated
            // nothing.
            let run_grad_color = match color_spec {
                Some(_) => None,
                None => run
                    .r_pr
                    .as_ref()
                    .and_then(|p| run_direct_gradient_mean_color(&p.unknown, clr_map, scheme)),
            };
            // The theme's own `hlink` slot, for a run that is a
            // hyperlink -- see [`run_is_hyperlink`]. It sits ABOVE the run's
            // own direct colour: PowerPoint draws a hyperlink in the theme's
            // link colour whatever fill the run authors (measured on
            // `tools/ppt-calibration/gen_hyperlink_decks.py`: a link with an
            // authored `a:solidFill` 008000 is drawn 0563C1, empty or real
            // relationship id alike; only the Office 2019 `hlinkClr
            // val="tx"` extension, not in the corpus, lets the run's own
            // colour through).
            //
            // `hlink` goes through the colour map like any other scheme
            // slot, so a deck that remaps it is honoured. On
            // `poi_alterman_security.pptx` the slot is `FF252E`, which is
            // the red PowerPoint's own export paints those four links.
            let hlink_color = if run_is_hyperlink(run) {
                resolve_scheme_color_name("hlink", clr_map, scheme).map(|rgb| ResolvedColor {
                    r: rgb.r,
                    g: rgb.g,
                    b: rgb.b,
                    a: 255,
                })
            } else {
                None
            };
            let color = hlink_color
                .or(run_grad_color)
                .or_else(|| {
                    resolve_run_color_with_para_default(
                        color_spec,
                        para_def_rpr_text(para),
                        slide_tree,
                        &shape.unknown,
                        clr_map,
                        scheme,
                    )
                })
                .or(placeholder_color)
                .unwrap_or(DEFAULT_TEXT_COLOR);
            // [`ResolvedTextRun::shadow`]'s own three-tier chain: (1) this
            // run's own direct `a:rPr/a:effectLst`
            // ([`run_direct_outer_shadow`], reading straight off the run's
            // own `RunProps::unknown` bag -- `a:effectLst` is unmodeled at
            // lift, same as every other property category's own direct
            // tier reads its raw bag); (2)/(3) `placeholder_shadow`,
            // computed once per paragraph by the caller (see
            // [`placeholder_lst_style_shadow`]). Unlike `color`, there is
            // no terminal fabricated default -- `None` (no shadow) is
            // itself the correct, common answer, not a degraded one.
            let shadow = run
                .r_pr
                .as_ref()
                .and_then(|p| run_direct_outer_shadow(&p.unknown, clr_map, scheme))
                .or(placeholder_shadow);
            let gradient = run
                .r_pr
                .as_ref()
                .and_then(|p| run_direct_gradient(&p.unknown, clr_map, scheme));
            // [`ResolvedTextRun::reflection`]: the run's own `a:effectLst` ends the search whether or not it holds a reflection.
            let reflection = match run
                .r_pr
                .as_ref()
                .and_then(|p| run_direct_reflection(&p.unknown))
            {
                Some(direct) => direct,
                None => placeholder_reflection.flatten(),
            };
            // This run's own `a:rPr/a:highlight` -- unlike `shadow` just
            // above, a single direct tier with no placeholder/master
            // fallback (see [`ResolvedTextRun::highlight`]'s own doc
            // comment for why). `a:highlight` IS lifted into the typed
            // model (`RunProps::highlight`), so this reads the typed
            // field rather than rescanning the raw `unknown` bag the way
            // the still-unlifted `a:effectLst` above has to.
            let highlight = run
                .r_pr
                .as_ref()
                .and_then(|p| p.highlight.as_ref())
                .and_then(|spec| resolve_run_highlight(spec, slide_tree, clr_map, scheme));
            // Real, bundled font bytes always parse (proven by
            // `crate::fonts`'s own tests) -- `?` here is REL-REQ-5
            // discipline, not an expected path, the same posture
            // `RustybuzzShaper::shape`'s own doc comment states for its
            // `None` case. An empty-text run (e.g. a line-break run)
            // shapes to `Some` with an empty glyph list, not `None` --
            // it still contributes its own entry, occupying its own
            // (zero-width) slot in `run_index`'s dense sequence.
            // This run's own `@cap`, closest tier wins: its own
            // `a:rPr@cap`, then its paragraph's `a:pPr/a:defRPr@cap`,
            // then the placeholder chain the caller already walked, then
            // ECMA's terminal `none`. Same ladder as `sz` immediately
            // above -- see [`apply_caps`] for what each value does.
            let caps = run
                .r_pr
                .as_ref()
                .and_then(|p| p.caps)
                .or_else(|| para_def_rpr_caps(para))
                .or(placeholder_caps)
                .unwrap_or(CapsKind::None);
            // ONE string, derived once, used for both shaping and
            // storage. `to_uppercase` can change a run's LENGTH (`ß` ->
            // `SS`), so shaping `run.text` while storing an uppercased
            // copy would measure a run short of what it paints and
            // corrupt every later wrap decision on that line --
            // [`apply_caps`]' own doc comment records the corpus
            // measurement behind that.
            let display_text = apply_caps(&run.text, caps);
            // A character of a symbol font (`a:rPr/a:sym`) is set in the glyph a bundled face has for it, at the symbol font's own advance:
            // see [`crate::fonts::symbol_font_text_stand_in`].
            let sym_mapped: Option<String> = run
                .r_pr
                .as_ref()
                .and_then(|p| run_sym_typeface(&p.unknown))
                .and_then(|sym| {
                    match crate::fonts::symbol_font_stand_in_text(&sym, &display_text) {
                        std::borrow::Cow::Owned(mapped) => Some(mapped),
                        std::borrow::Cow::Borrowed(_) => None,
                    }
                });
            let display_text = match sym_mapped {
                Some(mapped) => std::borrow::Cow::Owned(mapped),
                None => display_text,
            };
            // `shapeable_text` strips any literal Tab before shaping (see
            // its own doc comment) -- `display_text` itself, stored on
            // `ResolvedTextRun::text` below, stays the real, unfiltered
            // decoded text; only what reaches the shaper is narrowed.
            // Kerning: the `kern` size in the run's chain (or the document's default) and whether this run's size reaches it (see
            // [`ResolvedTextRun::kerning`]).
            let kern_centipt: i32 = run
                .r_pr
                .as_ref()
                .and_then(|p| {
                    p.unknown_attrs
                        .iter()
                        .find(|a| a.name.as_slice() == b"kern")
                })
                .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
                .and_then(|v| v.parse().ok())
                .or_else(|| {
                    para_def_rpr_text(para)
                        .and_then(|text| extract_own_attr(text, 0, "kern"))
                        .and_then(|v| v.parse().ok())
                })
                .unwrap_or(placeholder_kern_centipt);
            let kerning = kern_centipt > 0 && sz_centipt >= kern_centipt;
            // A literal Tab leaves its placeholder glyph in the shaped run ([`xenon_layout::shape::ShapedGlyphEmu::is_tab`], advance `0`): the
            // line pass (`render::expand_tab_stops`) gives it the distance to the next stop. A run with no Tab shapes exactly as before.
            let glyphs_emu = xenon_layout::shape::shape_with_tab_markers(
                &display_text,
                |segment| {
                    let shaped = RustybuzzShaper.shape_kerned_except(
                        CARLITO_REGULAR,
                        &shapeable_text(segment),
                        kerning,
                        crate::fonts::kern_exemptions_for_font(CARLITO_REGULAR),
                    )?;
                    Some(
                        shaped
                            .glyphs
                            .iter()
                            .map(|g| g.to_emu(i64::from(sz_centipt), upem))
                            .collect(),
                    )
                },
                0,
            )?;
            Some(ResolvedTextRun {
                shape_id: shape.id,
                paragraph_index,
                run_index,
                text: display_text.into_owned(),
                is_line_break: matches!(run.kind, RunKind::LineBreak),
                sz_centipt,
                color,
                glyphs_emu,
                tracking_centipt,
                kerning,
                shadow,
                reflection,
                gradient,
                highlight,
                kern_after_emu: 0,
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_xml::emit::Anchor;
    use xenon_model::tree::{
        BodyPr, Bullet, BulletFont, BulletSize, ChildRef, FontFace, ParaProps, PhRef, Run, RunKind,
        RunProps, SpPr, SpacingSpec, TextBody,
    };
    use xenon_xml::emit::UnknownBag;

    fn at() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn run_with(text: &str, r_pr: Option<RunProps>) -> Run {
        Run {
            kind: RunKind::Text,
            text: text.to_string(),
            t: None,
            r_pr,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    /// An `a:br` (`RunKind::LineBreak`) stand-in -- always empty text (that
    /// invariant is enforced upstream at lift, not re-checked here), same
    /// shape as [`run_with`] otherwise, including a real `r_pr` so a test
    /// can exercise the ECMA "properties for text typed after the break"
    /// convention a break's own `a:rPr` carries.
    fn line_break_run_with(r_pr: Option<RunProps>) -> Run {
        Run {
            kind: RunKind::LineBreak,
            text: String::new(),
            t: None,
            r_pr,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn para_with_runs(runs: Vec<Run>) -> Paragraph {
        Paragraph {
            props: None,
            runs,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn shape_with_body(id_key: &str, body: Option<TextBody>) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            body,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    /// [`shape_with_body`]'s own sibling with a real placeholder link --
    /// used only by the tests that specifically need `Shape::ph` set
    /// (`is_title_placeholder`'s own tests), so `shape_with_body`'s 40+
    /// existing call sites stay untouched.
    fn shape_with_body_and_ph_type(
        id_key: &str,
        ph_type: &str,
        body: Option<TextBody>,
    ) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: Some(PhRef {
                ph_type: Some(ph_type.to_string()),
                idx: None,
            }),
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            body,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    fn text_body(paragraphs: Vec<Paragraph>) -> TextBody {
        TextBody {
            body_pr: None,
            paragraphs,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    /// [`text_body`]'s sibling for the placeholder-chain text-color tests
    /// below: a `p:txBody` whose own `UnknownBag` carries one raw
    /// `<a:lstStyle>...</a:lstStyle>` entry, the same shape a real
    /// slideLayout/slideMaster placeholder's own captured bag has
    /// (`xenon_model::tree::TextBody`'s own doc comment: `a:lstStyle`
    /// stays unmodeled). Mirrors `crate::theme::tests::bag_with`'s own
    /// "one entry, `Anchor::AtStart`" construction.
    fn text_body_with_lst_style(paragraphs: Vec<Paragraph>, lst_style_xml: &[u8]) -> TextBody {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, lst_style_xml.to_vec());
        TextBody {
            body_pr: None,
            paragraphs,
            unknown_attrs: vec![],
            unknown: bag,
            at: at(),
        }
    }

    fn text_body_with_body_pr(paragraphs: Vec<Paragraph>, body_pr: Option<BodyPr>) -> TextBody {
        TextBody {
            body_pr: body_pr.map(Box::new),
            paragraphs,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn body_pr_with_autofit(autofit: Option<Autofit>) -> BodyPr {
        BodyPr {
            inset_l: None,
            inset_t: None,
            inset_r: None,
            inset_b: None,
            anchor: None,
            anchor_ctr: None,
            wrap: None,
            vert: None,
            num_col: None,
            spc_col: None,
            autofit,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn autofit(kind: AutofitKind) -> Autofit {
        Autofit { kind, at: at() }
    }

    fn empty_clr_map_and_scheme() -> (ClrMap, ColorScheme) {
        (ClrMap::default(), ColorScheme::default())
    }

    fn r_pr_with_sz_and_color(sz_centipt: Option<i32>, color: Option<ColorSpec>) -> RunProps {
        RunProps {
            sz_centipt,
            bold: None,
            italic: None,
            underline: None,
            strike: None,
            tracking_centipt: None,
            baseline_pct1000: None,
            caps: None,
            lang: None,
            alt_lang: None,
            latin: None,
            ea: None,
            cs: None,
            color,
            highlight: None,
            hlink_click: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    /// `b="1"` on the LAYOUT placeholder's own `a:lstStyle/a:lvl1pPr/
    /// a:defRPr` reaches a slide run that authors no `@b` -- the tier
    /// holding 3,514 of the corpus's 9,136 real bold authorings, and the
    /// one `Test_Examples/pptx/poi_60810.pptx` slide1's title needs.
    ///
    /// The layout deliberately authors `b="1"` while the master
    /// `p:txStyles` answers `b="0"`, so this pins that the CLOSER tier
    /// wins rather than merely that some tier resolves — without the
    /// disagreement the test would pass on either ordering.
    #[test]
    fn bold_on_the_layout_placeholders_lst_style_beats_the_masters_tx_styles() {
        let layout_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="2400" b="1"/></a:lvl1pPr></a:lstStyle><a:p><a:r><a:t>Master title</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>"#;
        let master_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400" b="0"/></a:lvl1pPr></p:titleStyle></p:txStyles></p:sldMaster>"#;
        let slide_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Today's session</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let limits = xenon_xml::guard::XmlLimits::default();
        let layout_raw = RawTree::parse(layout_xml, &limits).expect("layout parses");
        let master_raw = RawTree::parse(master_xml, &limits).expect("master parses");
        let slide_raw = RawTree::parse(slide_xml, &limits).expect("slide parses");
        let mut diags = Vec::new();
        let layout_tree = xenon_model::lift::lift_part(
            &layout_raw,
            "ppt/slideLayouts/slideLayout1.xml",
            &mut diags,
        )
        .expect("lifts")
        .expect("shape-bearing")
        .tree;
        let tree = xenon_model::lift::lift_part(&slide_raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let scheme = FontScheme::default();

        // Without the chain (the pre-change entry point) the run is not
        // bold -- this is the behaviour being fixed, asserted so the test
        // proves a CHANGE rather than restating the new code.
        let before = resolve_slide_run_styles(&tree, &scheme);
        assert_eq!(before.len(), 1, "one run: {before:?}");
        assert!(
            !before[0].bold,
            "baseline: with no chain supplied the run cannot resolve bold"
        );

        let after = resolve_slide_run_styles_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            Some(&master_raw),
            None,
            &scheme,
        );
        assert_eq!(after.len(), 1, "one run: {after:?}");
        assert!(
            after[0].bold,
            "b=\"1\" on the layout title placeholder's own a:lstStyle/\
             a:lvl1pPr/a:defRPr must reach a slide run that authors no \
             @b, and must beat the master p:txStyles' own b=\"0\": \
             {after:?}"
        );
    }

    /// **`a:rPr@spc` walks the same chain `@sz` does**, and the master
    /// `p:txStyles` tier is the one that matters.
    /// `Test_Examples/pptx/poi_KEY02.pptx` authors its tracking nowhere
    /// else: its master's `p:titleStyle/a:lvl1pPr/a:defRPr` carries
    /// `spc="-150"` -- minus one and a half points per character -- and
    /// over that slide's own title at 54pt that is 60px of width.
    /// PowerPoint's own export sets the title in 924px where the
    /// untracked setting is 984.
    ///
    /// A direct-properties-only reading would miss it entirely, which is
    /// why this resolves through the placeholder chain rather than off
    /// `a:rPr` alone.
    #[test]
    fn tracking_falls_through_to_the_masters_tx_styles_tier() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "t#1",
            "title",
            Some(text_body(vec![para_with_runs(vec![run_with("Tracked", None)])])),
        )]);
        let master_tree = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400" spc="-150"/></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            Some(&master_tree),
            None,
            None,
            &clr_map,
            &scheme,
        );
        assert_eq!(runs.len(), 1, "one run: {runs:?}");
        assert_eq!(
            runs[0].tracking_centipt, -150,
            "the master p:titleStyle's own spc must reach a run that \
             authors none: {runs:?}"
        );
        assert_eq!(
            runs[0].sz_centipt, 4400,
            "the size still resolves off the same a:defRPr, which pins \
             that the two walk the one chain: {runs:?}"
        );
    }

    /// A run that authors its own `@spc` beats the inherited tier, and a
    /// run with no `@spc` anywhere in its chain resolves `0` -- never a
    /// fabricated default. That zero is what keeps almost every run in
    /// this corpus bit-for-bit unchanged.
    #[test]
    fn a_runs_own_spc_wins_and_absent_spc_is_zero() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let master_tree = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400" spc="-150"/></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        let mut own = r_pr_with_sz_and_color(None, None);
        own.tracking_centipt = Some(200);
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "t#1",
            "title",
            Some(text_body(vec![para_with_runs(vec![
                run_with("own", Some(own)),
                run_with("inherited", None),
            ])])),
        )]);
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            Some(&master_tree),
            None,
            None,
            &clr_map,
            &scheme,
        );
        assert_eq!(runs.len(), 2, "two runs: {runs:?}");
        assert_eq!(
            runs[0].tracking_centipt, 200,
            "the run's own spc beats the master tier: {runs:?}"
        );
        assert_eq!(
            runs[1].tracking_centipt, -150,
            "its untracked neighbour still inherits -- resolved per run, \
             not per shape: {runs:?}"
        );

        // Nothing anywhere in the chain: zero, not guessed.
        let bare = shape_tree_of(vec![shape_with_body(
            "s#1",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let none = resolve_slide_text_runs_with_chain(
            &bare, None, None, None, None, None, &clr_map, &scheme,
        );
        assert_eq!(
            none[0].tracking_centipt, 0,
            "absent is zero: {none:?}"
        );
    }

    /// The bottom tier of the same walk: `p:defaultTextStyle` reaches a
    /// non-placeholder shape, exactly as it does for `@sz`.
    #[test]
    fn tracking_falls_through_to_the_default_text_style_tier() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = shape_tree_of(vec![shape_with_body(
            "s#1",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="2600" spc="50"/></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            None,
            None,
            Some(&presentation),
            &clr_map,
            &scheme,
        );
        assert_eq!(
            runs[0].tracking_centipt, 50,
            "a non-placeholder shape must still reach the \
             presentation's own defaultTextStyle spc: {runs:?}"
        );
    }

    fn kern_attr(value: &str) -> xenon_xml::rawtree::RawAttr {
        xenon_xml::rawtree::RawAttr {
            name: b"kern".to_vec(),
            value_raw: value.as_bytes().to_vec(),
        }
    }

    /// **PowerPoint kerns a run only when a `kern` size is authored somewhere in its chain and the run's size reaches it.** Read from its export
    /// of `tools/ppt-calibration/gen_width_decks.py` (`XENON_WID_KERN`): "AVAVAVAV TATATATA" in Arial at 10 to 14 pt is 143 to 181 px wide with
    /// `kern` ABSENT and with `kern="0"` -- the unkerned widths, 16 to 20 px wider than the kerned ones -- the same at 10 and 11 pt with
    /// `kern="1200"` and kerned (155 px at 12 pt) from 12 pt up, and with `kern="1400"` kerned from 14 pt only.
    #[test]
    fn a_run_kerns_only_when_its_authored_kern_size_is_reached() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let cases: [(Option<&str>, i32, bool); 9] = [
            (Some("1200"), 1200, true),
            (Some("1200"), 1100, false),
            (Some("1400"), 1300, false),
            (Some("1400"), 1400, true),
            (Some("100"), 800, true),
            (Some("0"), 2400, false),
            // A document with no style at all: PowerPoint's own default, kerning from 12 pt.
            (None, 2400, true),
            (None, 1200, true),
            (None, 1100, false),
        ];
        for (kern, sz, want) in cases {
            let mut own = r_pr_with_sz_and_color(Some(sz), None);
            if let Some(k) = kern {
                own.unknown_attrs.push(kern_attr(k));
            }
            let tree = shape_tree_of(vec![shape_with_body(
                "s#1",
                Some(text_body(vec![para_with_runs(vec![run_with(
                    "AVAVAV",
                    Some(own),
                )])])),
            )]);
            let runs = resolve_slide_text_runs_with_chain(
                &tree, None, None, None, None, None, &clr_map, &scheme,
            );
            assert_eq!(runs[0].kerning, want, "kern {kern:?} at {sz}: {runs:?}");
        }
    }

    /// The width the run is shaped to follows the flag: an unkerned "AVAVAV" is wider than the kerned one (Carlito pairs A with V).
    #[test]
    fn a_run_without_kerning_is_shaped_wider_than_the_same_run_with_it() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let width_of = |kern: Option<&str>| -> i64 {
            let mut own = r_pr_with_sz_and_color(Some(2400), None);
            if let Some(k) = kern {
                own.unknown_attrs.push(kern_attr(k));
            }
            let tree = shape_tree_of(vec![shape_with_body(
                "s#1",
                Some(text_body(vec![para_with_runs(vec![run_with(
                    "AVAVAV",
                    Some(own),
                )])])),
            )]);
            let runs = resolve_slide_text_runs_with_chain(
                &tree, None, None, None, None, None, &clr_map, &scheme,
            );
            runs[0].glyphs_emu.iter().map(|g| g.x_advance).sum()
        };
        let kerned = width_of(Some("1200"));
        let plain = width_of(Some("0"));
        assert!(kerned < plain, "kerned {kerned} against unkerned {plain}");
    }

    /// **Calibri has no kerning on a pair that holds a hyphen-minus; Carlito has it** (`xenon_layout::shape::KernExemptions` has the pair-by-pair
    /// measurement), so a kerned run sets a hyphen pair at its plain advances. "k-F", "T-" and "-Y" hold nothing but hyphen pairs, so the kerned
    /// run is as wide as the unkerned one; "AV" is no hyphen pair and keeps its kerning.
    #[test]
    fn a_hyphen_pair_of_a_kerned_run_is_set_unkerned_and_a_letter_pair_is_not() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let width_of = |text: &str, kern: &str| -> i64 {
            let mut own = r_pr_with_sz_and_color(Some(2400), None);
            own.unknown_attrs.push(kern_attr(kern));
            let tree = shape_tree_of(vec![shape_with_body(
                "s#1",
                Some(text_body(vec![para_with_runs(vec![run_with(
                    text,
                    Some(own),
                )])])),
            )]);
            let runs = resolve_slide_text_runs_with_chain(
                &tree, None, None, None, None, None, &clr_map, &scheme,
            );
            runs[0].glyphs_emu.iter().map(|g| g.x_advance).sum()
        };
        for text in ["k-F", "T-", "-Y", "t-y"] {
            assert_eq!(
                width_of(text, "1200"),
                width_of(text, "0"),
                "{text}: a hyphen pair is not kerned"
            );
        }
        assert!(
            width_of("AV", "1200") < width_of("AV", "0"),
            "a letter pair is"
        );
    }

    /// **A placeholder's chain ends at its master**, as for `@i` (`placeholder_chain_bool`): `poi_alterman_security.pptx` slide 6's title
    /// (28 pt bold italic Arial) sits in a master whose `titleStyle` authors no `kern` while the presentation's `defaultTextStyle` and the
    /// master's `otherStyle` author `kern="1200"` -- and PowerPoint sets the title UNKERNED (the A-space pair before "of" would have kept
    /// "of" on the first line by 8 master units; PowerPoint wraps it, a plain text box with the same run does not).
    #[test]
    fn a_placeholder_kerns_from_its_masters_style_and_a_text_box_from_the_default_text_style() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr kern="1200"/></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let silent_master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400"/></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        let kerning_master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400" kern="1200"/></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        let title = || {
            shape_tree_of(vec![shape_with_body_and_ph_type(
                "t#1",
                "title",
                Some(text_body(vec![para_with_runs(vec![run_with(
                    "Determining LOA of",
                    Some(r_pr_with_sz_and_color(Some(2800), None)),
                )])])),
            )])
        };
        let runs = resolve_slide_text_runs_with_chain(
            &title(),
            None,
            None,
            Some(&silent_master),
            None,
            Some(&presentation),
            &clr_map,
            &scheme,
        );
        assert!(
            !runs[0].kerning,
            "the title does not reach defaultTextStyle: {runs:?}"
        );
        let runs = resolve_slide_text_runs_with_chain(
            &title(),
            None,
            None,
            Some(&kerning_master),
            None,
            Some(&presentation),
            &clr_map,
            &scheme,
        );
        assert!(
            runs[0].kerning,
            "the master's own kern reaches the title: {runs:?}"
        );
        // A text box (no placeholder) is where defaultTextStyle applies: 18 pt reaches kern 1200, not kern 2400.
        let text_box = shape_tree_of(vec![shape_with_body(
            "s#1",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "X",
                Some(r_pr_with_sz_and_color(Some(1800), None)),
            )])])),
        )]);
        let runs = resolve_slide_text_runs_with_chain(
            &text_box,
            None,
            None,
            Some(&silent_master),
            None,
            Some(&presentation),
            &clr_map,
            &scheme,
        );
        assert!(
            runs[0].kerning,
            "a text box kerns from the presentation's default text style: {runs:?}"
        );
        let big = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr kern="2400"/></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let runs = resolve_slide_text_runs_with_chain(
            &text_box,
            None,
            None,
            Some(&silent_master),
            None,
            Some(&big),
            &clr_map,
            &scheme,
        );
        assert!(!runs[0].kerning, "18 pt is below kern 2400: {runs:?}");
    }

    /// With NO `kern` authored anywhere, the document decides: a master that defines no text styles and a presentation with no default text
    /// style leave PowerPoint's own default (kerning from 12 pt -- every `gslides_*` deck, 2,875 slides, is kerned); a title placeholder
    /// whose master `titleStyle` defines its level without a `kern`, or a text box whose presentation `defaultTextStyle` defines its level
    /// without one, is not kerned at all.
    #[test]
    fn with_no_kern_authored_the_document_decides_between_the_default_and_none() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let title = || {
            shape_tree_of(vec![shape_with_body_and_ph_type(
                "t#1",
                "title",
                Some(text_body(vec![para_with_runs(vec![run_with(
                    "AVAV",
                    Some(r_pr_with_sz_and_color(Some(2800), None)),
                )])])),
            )])
        };
        let text_box = || {
            shape_tree_of(vec![shape_with_body(
                "s#1",
                Some(text_body(vec![para_with_runs(vec![run_with(
                    "AVAV",
                    Some(r_pr_with_sz_and_color(Some(1800), None)),
                )])])),
            )])
        };
        let defined_master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400"/></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        let bare_master = master_tree_with_tx_styles("");
        let defined_presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let kerning_of =
            |tree: &ShapeTree, master: Option<&RawTree>, presentation: Option<&RawTree>| {
                resolve_slide_text_runs_with_chain(
                    tree,
                    None,
                    None,
                    master,
                    None,
                    presentation,
                    &clr_map,
                    &scheme,
                )[0]
                .kerning
            };
        assert!(
            !kerning_of(&title(), Some(&defined_master), None),
            "a title style that defines the level without kern: none"
        );
        assert!(
            kerning_of(&title(), Some(&bare_master), None),
            "a master with no text styles: PowerPoint's own default"
        );
        assert!(
            kerning_of(&title(), None, None),
            "no master at all: the default"
        );
        assert!(
            !kerning_of(&text_box(), None, Some(&defined_presentation)),
            "a default text style that defines the level without kern: none"
        );
        assert!(
            kerning_of(&text_box(), None, None),
            "no default text style: the default"
        );
    }

    /// The master `p:txStyles` tier still applies when the layout says
    /// nothing about `@b` -- the tier `poi_au.asn.aes...Maloney.pptx`
    /// slide1's `ctrTitle` needs. Guards against a walk that stops at the
    /// layout instead of falling through it.
    #[test]
    fn bold_falls_through_a_silent_layout_to_the_masters_tx_styles() {
        let layout_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="2400"/></a:lvl1pPr></a:lstStyle><a:p><a:r><a:t>Master title</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>"#;
        let master_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400" b="1"/></a:lvl1pPr></p:titleStyle></p:txStyles></p:sldMaster>"#;
        let slide_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Chained</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let limits = xenon_xml::guard::XmlLimits::default();
        let layout_raw = RawTree::parse(layout_xml, &limits).expect("layout parses");
        let master_raw = RawTree::parse(master_xml, &limits).expect("master parses");
        let slide_raw = RawTree::parse(slide_xml, &limits).expect("slide parses");
        let mut diags = Vec::new();
        let layout_tree = xenon_model::lift::lift_part(
            &layout_raw,
            "ppt/slideLayouts/slideLayout1.xml",
            &mut diags,
        )
        .expect("lifts")
        .expect("shape-bearing")
        .tree;
        let tree = xenon_model::lift::lift_part(&slide_raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let styles = resolve_slide_run_styles_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            Some(&master_raw),
            None,
            &FontScheme::default(),
        );
        assert_eq!(styles.len(), 1, "one run: {styles:?}");
        assert!(
            styles[0].bold,
            "a layout whose a:defRPr carries no @b must not stop the \
             walk -- the master p:txStyles' own b=\"1\" still applies: \
             {styles:?}"
        );
    }

    /// **The font half of the same `a:defRPr` the `@b` test above
    /// walks to.** A master that names a typeface in its own
    /// `p:txStyles` must reach a slide run that authors no `a:latin`.
    /// `Test_Examples/pptx/lo_sd_slide-sections.pptx` is the fixture:
    /// its `p:titleStyle` authors `<a:latin typeface="Helvetica"/>` and
    /// PowerPoint sets those titles in Arial Bold, 1001px of ink on
    /// slide3 against the 873px this engine drew while the run fell
    /// through to the theme's own `Calibri Light`.
    #[test]
    fn a_masters_tx_styles_typeface_reaches_a_slide_run() {
        let layout_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="2400"/></a:lvl1pPr></a:lstStyle><a:p><a:r><a:t>Master title</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>"#;
        let master_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400" b="1"><a:latin typeface="Helvetica"/></a:defRPr></a:lvl1pPr></p:titleStyle></p:txStyles></p:sldMaster>"#;
        let slide_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Chained</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let scheme = FontScheme {
            major_latin: Some("Calibri Light".to_string()),
            minor_latin: Some("Calibri".to_string()),
        };
        let limits = xenon_xml::guard::XmlLimits::default();
        let layout_raw = RawTree::parse(layout_xml, &limits).expect("layout parses");
        let master_raw = RawTree::parse(master_xml, &limits).expect("master parses");
        let slide_raw = RawTree::parse(slide_xml, &limits).expect("slide parses");
        let mut diags = Vec::new();
        let layout_tree = xenon_model::lift::lift_part(
            &layout_raw,
            "ppt/slideLayouts/slideLayout1.xml",
            &mut diags,
        )
        .expect("lifts")
        .expect("shape-bearing")
        .tree;
        let tree = xenon_model::lift::lift_part(&slide_raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let styles = resolve_slide_run_styles_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            Some(&master_raw),
            None,
            &scheme,
        );
        assert_eq!(styles.len(), 1, "one run: {styles:?}");
        assert_eq!(
            styles[0].typeface.as_deref(),
            Some("Helvetica"),
            "the master's own p:txStyles font must win over the theme \
             slot the run would otherwise inherit: {styles:?}"
        );
    }

    /// **A chain tier names a theme SLOT as freely as a run does**, and
    /// `+mj-lt` is by far the commonest value in this corpus's masters
    /// (185 `p:titleStyle` and 518 `p:bodyStyle` occurrences). Passing
    /// that token through as if it were a family name is not a small
    /// error: it matches nothing, lands on the generic fallback, and
    /// measured over all 3 383 ground-truth points it regressed 107
    /// slides for +443 blur before the dereference went in.
    #[test]
    fn a_theme_token_in_the_tx_styles_tier_is_dereferenced_not_passed_through() {
        let layout_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="2400"/></a:lvl1pPr></a:lstStyle><a:p><a:r><a:t>Master title</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>"#;
        let master_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400" b="1"><a:latin typeface="+mj-lt"/></a:defRPr></a:lvl1pPr></p:titleStyle></p:txStyles></p:sldMaster>"#;
        let slide_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Chained</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let scheme = FontScheme {
            major_latin: Some("Georgia".to_string()),
            minor_latin: Some("Calibri".to_string()),
        };
        let limits = xenon_xml::guard::XmlLimits::default();
        let layout_raw = RawTree::parse(layout_xml, &limits).expect("layout parses");
        let master_raw = RawTree::parse(master_xml, &limits).expect("master parses");
        let slide_raw = RawTree::parse(slide_xml, &limits).expect("slide parses");
        let mut diags = Vec::new();
        let layout_tree = xenon_model::lift::lift_part(
            &layout_raw,
            "ppt/slideLayouts/slideLayout1.xml",
            &mut diags,
        )
        .expect("lifts")
        .expect("shape-bearing")
        .tree;
        let tree = xenon_model::lift::lift_part(&slide_raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let styles = resolve_slide_run_styles_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            Some(&master_raw),
            None,
            &scheme,
        );
        assert_eq!(styles.len(), 1, "one run: {styles:?}");
        assert_eq!(
            styles[0].typeface.as_deref(),
            Some("Georgia"),
            "+mj-lt names the theme's major slot, not a font called \
             \"+mj-lt\": {styles:?}"
        );
    }

    /// `@i` resolves on the same chain as `@b` — `i="1"` on the layout
    /// placeholder's own `a:lstStyle` reaches a slide run authoring no
    /// `@i`. The layout authors ONLY `@i` (no `@b`) and the run stays
    /// non-bold, so this cannot pass by italic accidentally reading
    /// bold's value.
    #[test]
    fn italic_on_the_layout_placeholders_lst_style_reaches_a_slide_run() {
        let layout_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Subtitle 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="subTitle" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr i="1"/></a:lvl1pPr></a:lstStyle><a:p><a:r><a:t>sub</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>"#;
        let slide_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Subtitle 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="subTitle" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>First page subtitle</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let limits = xenon_xml::guard::XmlLimits::default();
        let layout_raw = RawTree::parse(layout_xml, &limits).expect("layout parses");
        let slide_raw = RawTree::parse(slide_xml, &limits).expect("slide parses");
        let mut diags = Vec::new();
        let layout_tree = xenon_model::lift::lift_part(
            &layout_raw,
            "ppt/slideLayouts/slideLayout1.xml",
            &mut diags,
        )
        .expect("lifts")
        .expect("shape-bearing")
        .tree;
        let tree = xenon_model::lift::lift_part(&slide_raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let styles = resolve_slide_run_styles_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            None,
            None,
            &FontScheme::default(),
        );
        assert_eq!(styles.len(), 1, "one run: {styles:?}");
        assert!(
            styles[0].italic,
            "i=\"1\" on the layout subTitle placeholder's own a:lstStyle \
             must reach a slide run authoring no @i: {styles:?}"
        );
        assert!(
            !styles[0].bold,
            "the layout authors only @i -- italic must not be reading \
             bold's slot: {styles:?}"
        );
    }

    /// **`p:defaultTextStyle` must NOT reach a placeholder shape.**
    ///
    /// Minimal reproduction of `Test_Examples/pptx/
    /// poi_alterman_security.pptx` slide1: a `ctrTitle` authoring
    /// `b="1"` but no `@i`, a layout entry that is an empty
    /// `<a:defRPr/>`, a master `p:titleStyle` silent on `@i`, and a
    /// presentation `p:defaultTextStyle` authoring `i="1"`. The real
    /// PowerPoint export renders that title **upright**, so the walk must
    /// stop at the master for a placeholder. An ungated walk resolves
    /// italic and would paint a slanted title.
    ///
    /// The non-placeholder half of the same assertion is checked too, so
    /// this pins the GATE specifically rather than "defaultTextStyle is
    /// never read" — a change that dropped the tier entirely would still
    /// pass the first assertion but fail the second.
    #[test]
    fn default_text_style_reaches_a_plain_shape_but_never_a_placeholder() {
        let master_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="4400"/></a:lvl1pPr></p:titleStyle></p:txStyles></p:sldMaster>"#;
        let pres_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:defaultTextStyle><a:lvl1pPr><a:defRPr i="1" kern="1200"/></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#;
        // Two shapes: a ctrTitle PLACEHOLDER and a plain text box.
        let slide_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="ctrTitle"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="4000" b="1"/><a:t>Government-University</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="TextBox 2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>plain box</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let limits = xenon_xml::guard::XmlLimits::default();
        let master_raw = RawTree::parse(master_xml, &limits).expect("master parses");
        let pres_raw = RawTree::parse(pres_xml, &limits).expect("presentation parses");
        let slide_raw = RawTree::parse(slide_xml, &limits).expect("slide parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&slide_raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let styles = resolve_slide_run_styles_with_chain(
            &tree,
            None,
            None,
            Some(&master_raw),
            Some(&pres_raw),
            &FontScheme::default(),
        );
        assert_eq!(styles.len(), 2, "two runs: {styles:?}");
        assert!(
            !styles[0].italic,
            "p:defaultTextStyle's i=\"1\" must NOT reach a ctrTitle \
             PLACEHOLDER -- the real poi_alterman_security export renders \
             that title upright: {styles:?}"
        );
        assert!(
            styles[1].italic,
            "the same p:defaultTextStyle MUST still reach a plain \
             non-placeholder text box -- otherwise the gate has become \
             'never read defaultTextStyle', which is a different and \
             also-wrong rule: {styles:?}"
        );
    }

    /// A run's own `b="0"` beats an inherited `b="1"`: closest tier wins,
    /// and an explicit opt-out must not be overridden by the layout.
    #[test]
    fn an_explicit_b_zero_on_the_run_beats_an_inherited_bold() {
        let layout_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr b="1"/></a:lvl1pPr></a:lstStyle><a:p><a:r><a:t>t</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>"#;
        let slide_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" b="0"/><a:t>plain</a:t></a:r><a:r><a:rPr lang="en-US"/><a:t>inherits</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let limits = xenon_xml::guard::XmlLimits::default();
        let layout_raw = RawTree::parse(layout_xml, &limits).expect("layout parses");
        let slide_raw = RawTree::parse(slide_xml, &limits).expect("slide parses");
        let mut diags = Vec::new();
        let layout_tree = xenon_model::lift::lift_part(
            &layout_raw,
            "ppt/slideLayouts/slideLayout1.xml",
            &mut diags,
        )
        .expect("lifts")
        .expect("shape-bearing")
        .tree;
        let tree = xenon_model::lift::lift_part(&slide_raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let styles = resolve_slide_run_styles_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            None,
            None,
            &FontScheme::default(),
        );
        assert_eq!(styles.len(), 2, "two runs: {styles:?}");
        assert!(
            !styles[0].bold,
            "the run's own b=\"0\" must beat the layout's b=\"1\": {styles:?}"
        );
        assert!(
            styles[1].bold,
            "its sibling, authoring no @b, must still inherit bold -- \
             otherwise the first assertion would pass merely because the \
             chain is not wired up: {styles:?}"
        );
    }

    fn r_pr_with_caps(caps: Option<CapsKind>) -> RunProps {
        RunProps {
            caps,
            ..r_pr_with_bold_italic(None, None)
        }
    }

    /// A run's own `a:rPr@cap="all"` upper-cases the text this engine
    /// paints (ECMA-376 §21.1.2.3.13).
    /// [`text_is_all_caps`] asks about the glyphs that will be painted,
    /// not about `a:rPr@cap` -- a run typed in capitals sets the same
    /// glyphs a capitalised one does.
    #[test]
    fn text_is_all_caps_reads_the_string_not_the_attribute() {
        for yes in ["STRATEGY", "A", "SECTION HEADER 2010", "E-AUTH LEVEL 1"] {
            assert!(text_is_all_caps(yes), "{yes}");
        }
        for no in ["Strategy", "strategy", "sTRATEGY", "Section Header"] {
            assert!(!text_is_all_caps(no), "{no}");
        }
        // No cased letter at all -- digits, punctuation, an empty run,
        // CJK -- answers `false`, which routes to the lower-case ratio
        // every family's single measured number already carries.
        for uncased in ["", "2010", "  ", "-", "\u{55c0}\u{55c0}"] {
            assert!(
                !text_is_all_caps(uncased),
                "{uncased:?} has no cased letter and must not claim capitals"
            );
        }
    }

    #[test]
    fn cap_all_on_the_runs_own_r_pr_uppercases_the_painted_text() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = ShapeTree {
            shapes: vec![shape_with_body(
                "a#1",
                Some(text_body(vec![para_with_runs(vec![run_with(
                    "Today's session",
                    Some(r_pr_with_caps(Some(CapsKind::All))),
                )])])),
            )],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 1, "one run: {runs:?}");
        assert_eq!(runs[0].text, "TODAY'S SESSION");
    }

    fn r_pr_with_sym(typeface: &str) -> RunProps {
        let mut p = r_pr_with_latin("Arial");
        p.latin = None;
        p.unknown.push(
            xenon_xml::emit::Anchor::AtStart,
            format!("<a:sym typeface=\"{typeface}\"/>").into_bytes(),
        );
        p
    }

    /// A run whose `a:rPr` names a symbol font (`a:sym`) and holds a private-use character of it draws the glyph a bundled face has for it, set
    /// at the symbol font's own advance (`lo_sd_tdf106638`: Wingdings `U+F0E0`, a right arrow; `GeomLec1` slide 7: Symbol `U+F0DE`, a double
    /// arrow). Only the characters with a measured stand-in change; a plain run and an unmapped symbol keep their text.
    #[test]
    fn a_run_in_a_symbol_font_resolves_to_its_stand_in_character() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let texts = |text: &str, sym: Option<&str>| -> String {
            let tree = ShapeTree {
                shapes: vec![shape_with_body(
                    "a#1",
                    Some(text_body(vec![para_with_runs(vec![run_with(
                        text,
                        sym.map(r_pr_with_sym),
                    )])])),
                )],
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            };
            let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
            assert_eq!(runs.len(), 1, "one run: {runs:?}");
            runs[0].text.clone()
        };
        assert_eq!(texts("\u{F0E0} ", Some("Wingdings")), "\u{2192} ");
        assert_eq!(texts("\u{F0DE} ", Some("Symbol")), "\u{21D2} ");
        assert_eq!(texts("\u{F0E0} ", None), "\u{F0E0} ", "no a:sym: untouched");
        assert_eq!(
            texts("\u{F0E1} ", Some("Wingdings")),
            "\u{F0E1} ",
            "an unmeasured Wingdings code is left alone"
        );
    }

    /// `cap="none"` authored on the run itself beats an inherited
    /// `cap="all"` -- closest tier wins, the same ordering every other
    /// run property here follows. Without this, an explicit opt-out
    /// would be silently overridden by the layout.
    #[test]
    fn cap_none_on_the_run_beats_a_paragraph_default_cap_all() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        // `a:pPr/a:defRPr cap="all"` on the paragraph, `cap="none"` on
        // the run: the run wins.
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr cap="all"/></a:pPr><a:r><a:rPr lang="en-US" cap="none"/><a:t>opted out</a:t></a:r><a:r><a:rPr lang="en-US"/><a:t>inherits</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let raw_tree =
            RawTree::parse(xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&raw_tree, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            None,
            Some(&raw_tree),
            None,
            &clr_map,
            &scheme,
        );
        assert_eq!(runs.len(), 2, "two runs: {runs:?}");
        assert_eq!(
            runs[0].text, "opted out",
            "the run's own cap=\"none\" must beat its paragraph's \
             a:defRPr cap=\"all\": {runs:?}"
        );
        assert_eq!(
            runs[1].text, "INHERITS",
            "the sibling run, which authors no @cap of its own, must \
             still inherit the paragraph's a:defRPr cap=\"all\" -- \
             otherwise the first assertion would pass merely because the \
             paragraph tier is not wired up at all: {runs:?}"
        );
    }

    /// `cap="all"` authored on the LAYOUT placeholder's own
    /// `a:lstStyle/a:lvl1pPr/a:defRPr` reaches a slide run that authors
    /// no `@cap` at all -- the tier that carries 91 of the corpus's 109
    /// real occurrences (see [`placeholder_lst_style_caps`]), and the one
    /// `Test_Examples/pptx/poi_60810.pptx` slide1's title needs.
    #[test]
    fn cap_all_on_the_layout_placeholders_lst_style_reaches_a_slide_run() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let layout_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="2400" b="1" cap="all"/></a:lvl1pPr></a:lstStyle><a:p><a:r><a:t>Master title</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>"#;
        let slide_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" dirty="0"/><a:t>Today's session</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let limits = xenon_xml::guard::XmlLimits::default();
        let layout_raw = RawTree::parse(layout_xml, &limits).expect("layout parses");
        let slide_raw = RawTree::parse(slide_xml, &limits).expect("slide parses");
        let mut diags = Vec::new();
        let layout_tree = xenon_model::lift::lift_part(
            &layout_raw,
            "ppt/slideLayouts/slideLayout1.xml",
            &mut diags,
        )
        .expect("lifts")
        .expect("shape-bearing")
        .tree;
        let tree = xenon_model::lift::lift_part(&slide_raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            None,
            Some(&slide_raw),
            None,
            &clr_map,
            &scheme,
        );
        assert_eq!(runs.len(), 1, "one run: {runs:?}");
        assert_eq!(
            runs[0].text, "TODAY'S SESSION",
            "cap=\"all\" on the layout title placeholder's own \
             a:lstStyle/a:lvl1pPr/a:defRPr must reach a slide run that \
             authors no @cap: {runs:?}"
        );
    }

    /// **The reason `@cap` is a measurement problem and not only a
    /// glyph-selection one.** German `ß` upper-cases to `SS`: one
    /// character becomes two. This pins that the SHAPED GLYPHS follow the
    /// upper-cased string, not the authored one -- if shaping read
    /// `run.text` while storage read an upper-cased copy, this run would
    /// measure one glyph short of what it paints and every wrap decision
    /// after it on the line would be wrong.
    ///
    /// The bound is built from the upper-cased string's own length, and
    /// an explicit `assert_ne!` names the authored string's length, so
    /// the test cannot pass by measuring the wrong string. No corpus
    /// fixture exercises this (exactly 2 of 22,473 `a:t` runs change
    /// length under `to_uppercase`, and no `cap="all"` reaches either),
    /// which is precisely why it is pinned here.
    #[test]
    fn cap_all_uppercases_eszett_to_ss_and_the_shaped_glyphs_follow() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let authored = "Straße";
        let tree = ShapeTree {
            shapes: vec![shape_with_body(
                "a#1",
                Some(text_body(vec![para_with_runs(vec![run_with(
                    authored,
                    Some(r_pr_with_caps(Some(CapsKind::All))),
                )])])),
            )],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 1, "one run: {runs:?}");
        assert_eq!(runs[0].text, "STRASSE");
        assert_ne!(
            authored.chars().count(),
            "STRASSE".chars().count(),
            "test is ill-posed unless upper-casing actually changes the \
             character count here"
        );
        // One glyph per character for this Latin string in Carlito (no
        // ligature applies across "SS" at default settings) -- the point
        // is that the count follows the SEVEN-character upper-cased
        // string, not the six-character authored one.
        assert_eq!(
            runs[0].glyphs_emu.len(),
            "STRASSE".chars().count(),
            "the shaped glyphs must be measured from the upper-cased \
             text: {runs:?}"
        );
        assert_ne!(
            runs[0].glyphs_emu.len(),
            authored.chars().count(),
            "regression: the run was shaped from its AUTHORED text while \
             painting the upper-cased text -- measurement and painting \
             have diverged and wrapping after this run is wrong"
        );
    }

    /// `cap="small"` is deliberately NOT upper-cased: real small caps
    /// need reduced-height capitals this engine cannot yet produce, and
    /// full-height capitals would be a visibly wrong answer dressed as
    /// support. One single occurrence corpus-wide; see [`apply_caps`].
    #[test]
    fn cap_small_is_left_unimplemented_rather_than_approximated_as_all_caps() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = ShapeTree {
            shapes: vec![shape_with_body(
                "a#1",
                Some(text_body(vec![para_with_runs(vec![run_with(
                    "Small Caps",
                    Some(r_pr_with_caps(Some(CapsKind::Small))),
                )])])),
            )],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 1, "one run: {runs:?}");
        assert_eq!(
            runs[0].text, "Small Caps",
            "cap=\"small\" must leave the text as authored, not \
             upper-case it: {runs:?}"
        );
    }

    fn r_pr_with_bold_italic(bold: Option<bool>, italic: Option<bool>) -> RunProps {
        RunProps {
            sz_centipt: None,
            bold,
            italic,
            underline: None,
            strike: None,
            tracking_centipt: None,
            baseline_pct1000: None,
            caps: None,
            lang: None,
            alt_lang: None,
            latin: None,
            ea: None,
            cs: None,
            color: None,
            highlight: None,
            hlink_click: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    #[test]
    fn resolve_slide_text_runs_skips_shapes_with_no_txbody_or_empty_text() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = ShapeTree {
            shapes: vec![
                shape_with_body("a#1", None),
                shape_with_body("a#2", Some(text_body(vec![]))),
                shape_with_body("a#3", Some(text_body(vec![para_with_runs(vec![])]))),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert!(resolve_slide_text_runs(&tree, &clr_map, &scheme).is_empty());
    }

    #[test]
    fn resolve_slide_text_runs_shapes_a_runs_real_text() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![para_with_runs(vec![run_with("Hello", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].shape_id, ObjectId::from_key("a#1"));
        assert_eq!(runs[0].run_index, 0, "the paragraph's only run is index 0");
        assert_eq!(runs[0].text, "Hello");
        assert_eq!(runs[0].sz_centipt, DEFAULT_SZ_CENTIPT);
        assert_eq!(runs[0].color, DEFAULT_TEXT_COLOR);
        assert_eq!(
            runs[0].glyphs_emu.len(),
            5,
            "one glyph per ASCII letter, no ligatures for plain Latin text"
        );
        assert!(
            runs[0].glyphs_emu.iter().all(|g| g.x_advance > 0),
            "real shaped glyphs must have a positive EMU advance"
        );
    }

    /// The real-file-motivated fix this run adds: a title/`ctrTitle`
    /// placeholder run with no own `a:rPr@sz` (and, per
    /// `corpus/00_smoke/one-title.pptx`'s real master, no `p:titleStyle`
    /// to inherit from either) must resolve to
    /// [`TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT`] (44pt), not
    /// [`DEFAULT_SZ_CENTIPT`] (18pt) -- real PowerPoint's own observed
    /// built-in default for this exact case (see
    /// [`TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT`]'s own doc comment for the
    /// full divergence account). Proven load-bearing by sabotage-then-
    /// revert: reverting `is_title_placeholder`'s call site back to the
    /// flat `DEFAULT_SZ_CENTIPT` makes this exact assertion fail with
    /// 1800, not 4400.
    #[test]
    fn title_placeholder_run_with_no_own_sz_defaults_to_44pt_not_18pt() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![para_with_runs(vec![run_with(
            "My presentation",
            None,
        )])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body_and_ph_type("a#1", "title", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].sz_centipt, TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT);
    }

    /// [`is_title_placeholder`]'s own type-equivalence-class handling
    /// (LR-A1: title matches `ctrTitle` and vice versa) -- a
    /// `ctrTitle`-typed placeholder (the "Title Slide" layout's own title
    /// placeholder type) gets exactly the same 44pt carve-out as a plain
    /// `title`-typed one, not a third, unhandled case silently falling
    /// through to 18pt.
    #[test]
    fn ctrtitle_placeholder_gets_the_same_44pt_default_as_title() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![para_with_runs(vec![run_with(
            "My presentation",
            None,
        )])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body_and_ph_type("a#1", "ctrTitle", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs[0].sz_centipt, TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT);
    }

    /// The carve-out's own negative space: a non-title placeholder (here,
    /// `body`) with no own `a:rPr@sz` must keep the ordinary
    /// [`DEFAULT_SZ_CENTIPT`] (18pt) -- proof this fix is title-specific,
    /// not an accidental blanket increase for every placeholder type.
    #[test]
    fn body_placeholder_run_with_no_own_sz_keeps_the_ordinary_18pt_default() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![para_with_runs(vec![run_with("Body text", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body_and_ph_type("a#1", "body", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs[0].sz_centipt, DEFAULT_SZ_CENTIPT);
    }

    /// The carve-out's other negative space: a title placeholder's run
    /// that *does* carry its own explicit `a:rPr@sz` must keep that
    /// authored value verbatim, never overridden by the 44pt terminal
    /// default -- [`TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT`] only applies
    /// when the run itself supplies nothing, same "direct properties
    /// always win" precedence every other terminal default in this module
    /// already has.
    #[test]
    fn title_placeholder_run_with_its_own_explicit_sz_keeps_that_value() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let r_pr = r_pr_with_sz_and_color(Some(3200), None);
        let body = text_body(vec![para_with_runs(vec![run_with(
            "Custom-sized title",
            Some(r_pr),
        )])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body_and_ph_type("a#1", "title", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs[0].sz_centipt, 3200);
    }

    #[test]
    fn resolve_slide_text_runs_uses_the_runs_own_size_when_present() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let r_pr = RunProps {
            sz_centipt: Some(4400),
            bold: None,
            italic: None,
            underline: None,
            strike: None,
            tracking_centipt: None,
            baseline_pct1000: None,
            caps: None,
            lang: None,
            alt_lang: None,
            latin: None,
            ea: None,
            cs: None,
            color: None,
            highlight: None,
            hlink_click: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let body = text_body(vec![para_with_runs(vec![run_with("A", Some(r_pr))])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs[0].sz_centipt, 4400);
        // Larger size -> larger EMU advance, at the same font/glyph.
        let small_body = text_body(vec![para_with_runs(vec![run_with("A", None)])]);
        let small_tree = ShapeTree {
            shapes: vec![shape_with_body("a#2", Some(small_body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let small_runs = resolve_slide_text_runs(&small_tree, &clr_map, &scheme);
        assert!(runs[0].glyphs_emu[0].x_advance > small_runs[0].glyphs_emu[0].x_advance);
    }

    #[test]
    fn resolve_slide_text_runs_applies_normautofit_font_scale_to_every_runs_sz_centipt() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let scaled_body_pr = body_pr_with_autofit(Some(autofit(AutofitKind::Normal {
            font_scale_pct1000: 50_000,
            ln_spc_reduction_pct1000: 0,
        })));
        let scaled_body = text_body_with_body_pr(
            vec![para_with_runs(vec![run_with("Hello", None)])],
            Some(scaled_body_pr),
        );
        let unscaled_body = text_body(vec![para_with_runs(vec![run_with("Hello", None)])]);
        let tree = ShapeTree {
            shapes: vec![
                shape_with_body("a#1", Some(scaled_body)),
                shape_with_body("a#2", Some(unscaled_body)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 2);
        assert_eq!(
            runs[1].sz_centipt, DEFAULT_SZ_CENTIPT,
            "the shape with no autofit keeps the unscaled default size"
        );
        assert_eq!(
            runs[0].sz_centipt,
            DEFAULT_SZ_CENTIPT / 2,
            "a shape-level a:normAutofit fontScale of 50% must resolve the \
             run's sz_centipt to exactly half of what the identical run \
             resolves to with no autofit at all"
        );
    }

    #[test]
    fn resolve_slide_text_runs_leaves_sz_centipt_unscaled_for_every_non_normautofit_case() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        // Four distinct "don't scale" shapes: no BodyPr at all, a BodyPr
        // whose autofit field is None, an authored a:noAutofit, and an
        // authored a:spAutoFit -- all four must leave sz_centipt
        // completely unscaled, indistinguishable from each other in
        // effect (only a:normAutofit's own fontScale ever scales).
        let no_body_pr = text_body(vec![para_with_runs(vec![run_with("A", None)])]);
        let autofit_field_none = text_body_with_body_pr(
            vec![para_with_runs(vec![run_with("B", None)])],
            Some(body_pr_with_autofit(None)),
        );
        let no_autofit_kind = text_body_with_body_pr(
            vec![para_with_runs(vec![run_with("C", None)])],
            Some(body_pr_with_autofit(Some(autofit(AutofitKind::None)))),
        );
        let shape_autofit_kind = text_body_with_body_pr(
            vec![para_with_runs(vec![run_with("D", None)])],
            Some(body_pr_with_autofit(Some(autofit(AutofitKind::Shape)))),
        );
        let tree = ShapeTree {
            shapes: vec![
                shape_with_body("a#1", Some(no_body_pr)),
                shape_with_body("a#2", Some(autofit_field_none)),
                shape_with_body("a#3", Some(no_autofit_kind)),
                shape_with_body("a#4", Some(shape_autofit_kind)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 4);
        for r in &runs {
            assert_eq!(
                r.sz_centipt, DEFAULT_SZ_CENTIPT,
                "no BodyPr, BodyPr::autofit == None, a:noAutofit, and \
                 a:spAutoFit must all leave sz_centipt unscaled and \
                 indistinguishable from each other, got {r:?}"
            );
        }
    }

    /// `round_emu`'s half-away-from-zero behaviour at the fontScale
    /// multiply, still observable through the whole-point quantisation
    /// [`autofit_scaled_sz_centipt`] now applies.
    ///
    /// The original form of this test used `1801 * 50% = 900.5 -> 901`,
    /// which the quantisation swallows (901 and 900 both quantise to
    /// 900). This one is chosen so the two steps COMPOSE visibly:
    /// `1899 * 50% = 949.5`, which half-away-from-zero lifts to 950 and
    /// the quantiser then rounds to **1000** (10pt) — whereas a multiply
    /// that truncated to 949 would quantise to **900** (9pt), a whole
    /// point away. The `assert_ne!` names that wrong answer, so the
    /// multiply's rounding rule is still genuinely pinned rather than
    /// merely surviving behind a second rounding.
    #[test]
    fn resolve_slide_text_runs_rounds_font_scale_half_away_from_zero() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let r_pr = r_pr_with_sz_and_color(Some(1899), None);
        let body_pr = body_pr_with_autofit(Some(autofit(AutofitKind::Normal {
            font_scale_pct1000: 50_000,
            ln_spc_reduction_pct1000: 0,
        })));
        let body = text_body_with_body_pr(
            vec![para_with_runs(vec![run_with("A", Some(r_pr))])],
            Some(body_pr),
        );
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 1);
        assert_eq!(
            runs[0].sz_centipt, 1000,
            "1899 * 50% = 949.5 must round half-away-from-zero to 950, \
             which quantises to a whole 10pt"
        );
        assert_ne!(
            runs[0].sz_centipt, 900,
            "regression: the fontScale multiply truncated 949.5 to 949, \
             which quantises a whole point lower"
        );
    }

    /// The whole-point quantisation itself, on the two real fixture
    /// values that established it — and on a size that is already whole,
    /// which must not move. See [`autofit_scaled_sz_centipt`] for the
    /// PowerPoint measurements.
    #[test]
    fn autofit_scaled_sizes_quantise_to_whole_points() {
        // poi_aptia "Rectangle 2": 44pt x 62.5% = 27.50 -> PowerPoint 28pt
        assert_eq!(autofit_scaled_sz_centipt(4400, 62_500), 2800);
        // poi_pptx2svg para 2: 16pt x 85% = 13.60 -> 14pt
        assert_eq!(autofit_scaled_sz_centipt(1600, 85_000), 1400);
        // poi_pptx2svg para 0 (the CONTROL that must NOT move):
        // 20pt x 85% = 17.00, already whole
        assert_eq!(autofit_scaled_sz_centipt(2000, 85_000), 1700);
        // A no-shrink scale must NOT quantise: autofit chose nothing, so
        // an authored fractional size stands exactly as authored.
        // PowerPoint renders 12.34pt as 12.34pt.
        assert_eq!(autofit_scaled_sz_centipt(1234, 100_000), 1234);
        assert_ne!(
            autofit_scaled_sz_centipt(1234, 100_000),
            1200,
            "regression: quantising a size that autofit never shrank \
             corrupts an authored fractional size on the strength of an \
             a:normAutofit that did nothing"
        );
    }

    /// The one measured case that rounds **DOWN**, and the only one that
    /// tells the implemented rule apart from *ceiling*.
    ///
    /// Every other autofit product in the corpus has a fractional part
    /// `>= 0.5` and so rounds up, which ceiling reproduces exactly --
    /// meaning the whole test above passes just as well under a ceiling
    /// implementation and cannot, on its own, pin the rule. This one
    /// cannot: `poi_aptia.pptx` slide 3 "Content Placeholder 2" authors
    /// `sz="2400"` under `fontScale="92500"`, giving **22.20pt**, and a
    /// real PowerPoint export of that slide renders it at **22pt** --
    /// measured by fitting the export's own ink widths to Arial's real
    /// `glyf`/`hmtx` metrics over that shape's eleven rendered lines
    /// (mean 21.999pt, sd 0.072), with the same slide's non-autofit
    /// title recovering its known 32pt to within 0.15% as a control.
    /// See [`autofit_scaled_sz_centipt`] for the full five-case table.
    #[test]
    fn autofit_scaled_sizes_round_down_below_half_and_are_not_a_ceiling() {
        // poi_aptia slide 3: 24pt x 92.5% = 22.20 -> PowerPoint 22pt.
        assert_eq!(autofit_scaled_sz_centipt(2400, 92_500), 2200);
        assert_ne!(
            autofit_scaled_sz_centipt(2400, 92_500),
            2300,
            "regression: the quantiser is a CEILING -- 22.20pt must round \
             down to 22pt, which a real PowerPoint export of poi_aptia \
             slide 3 measures directly"
        );
    }

    /// The `lnSpcReduction` sibling of the `fontScale` tests just above --
    /// same `a:normAutofit` element, same shape-level broadcast posture,
    /// but resolved by [`resolve_slide_paragraph_spacing`] instead of
    /// [`resolve_slide_text_runs`] (see
    /// [`ResolvedParagraphSpacing::ln_spc_reduction_pct1000`]'s own doc
    /// comment for why it lives there, not on [`ResolvedTextRun`]). The
    /// real fixture this mirrors (`Test_Examples/pptx/poi_pptx2svg.pptx`
    /// slide1's "Content Placeholder 4") authors `fontScale="85000"`
    /// alongside `lnSpcReduction="10000"` on the identical
    /// `a:normAutofit` element -- this test's own two paragraphs stand in
    /// for that shape's mix of paragraphs with and without their own
    /// `a:lnSpc`, both of which must see the identical broadcast
    /// `ln_spc_reduction_pct1000`.
    #[test]
    fn resolve_slide_paragraph_spacing_carries_the_shapes_own_normautofit_ln_spc_reduction_onto_every_paragraph(
    ) {
        let body_pr = body_pr_with_autofit(Some(autofit(AutofitKind::Normal {
            font_scale_pct1000: 85_000,
            ln_spc_reduction_pct1000: 10_000,
        })));
        let body = text_body_with_body_pr(
            vec![
                para_with_runs(vec![run_with("First", None)]),
                para_with_runs(vec![run_with("Second", None)]),
            ],
            Some(body_pr),
        );
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let spacing = resolve_slide_paragraph_spacing(&tree);
        assert_eq!(spacing.len(), 2, "one entry per paragraph: {spacing:?}");
        for s in &spacing {
            assert_eq!(
                s.ln_spc_reduction_pct1000,
                Some(10_000),
                "the shape's own single lnSpcReduction=10% must broadcast \
                 identically onto every paragraph, whether or not that \
                 paragraph authors its own a:lnSpc: {spacing:?}"
            );
        }
    }

    /// Regression-safety companion, mirroring
    /// `resolve_slide_text_runs_leaves_sz_centipt_unscaled_for_every_non_normautofit_case`
    /// exactly: the same four "don't apply" cases (no `a:bodyPr`, `BodyPr::
    /// autofit == None`, an authored `a:noAutofit`, an authored
    /// `a:spAutoFit`) must all resolve `ln_spc_reduction_pct1000` to
    /// `None`, never a fabricated `Some(0)`.
    #[test]
    fn resolve_slide_paragraph_spacing_leaves_ln_spc_reduction_none_for_every_non_normautofit_case()
    {
        let no_body_pr = text_body(vec![para_with_runs(vec![run_with("A", None)])]);
        let autofit_field_none = text_body_with_body_pr(
            vec![para_with_runs(vec![run_with("B", None)])],
            Some(body_pr_with_autofit(None)),
        );
        let no_autofit_kind = text_body_with_body_pr(
            vec![para_with_runs(vec![run_with("C", None)])],
            Some(body_pr_with_autofit(Some(autofit(AutofitKind::None)))),
        );
        let shape_autofit_kind = text_body_with_body_pr(
            vec![para_with_runs(vec![run_with("D", None)])],
            Some(body_pr_with_autofit(Some(autofit(AutofitKind::Shape)))),
        );
        let tree = ShapeTree {
            shapes: vec![
                shape_with_body("a#1", Some(no_body_pr)),
                shape_with_body("a#2", Some(autofit_field_none)),
                shape_with_body("a#3", Some(no_autofit_kind)),
                shape_with_body("a#4", Some(shape_autofit_kind)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let spacing = resolve_slide_paragraph_spacing(&tree);
        assert_eq!(spacing.len(), 4);
        for s in &spacing {
            assert_eq!(
                s.ln_spc_reduction_pct1000, None,
                "no BodyPr, BodyPr::autofit == None, a:noAutofit, and \
                 a:spAutoFit must all leave ln_spc_reduction_pct1000 \
                 unset, got {s:?}"
            );
        }
    }

    /// A run-less paragraph whose own bag carries the exact
    /// `<a:endParaRPr ... sz="..."/>` source bytes the P0 lift preserves
    /// there ([`xenon_model::tree::Paragraph`]'s own doc comment) — the
    /// real spacer-paragraph shape `Test_Examples/pptx/poi_aascu.org_
    /// workarea_downloadasset.aspx_id=5864.pptx` slide1's "TextBox 7"
    /// authors (`sz="2800"`, this test's own bytes are a faithful
    /// abbreviation of that fixture's own paragraph 3).
    fn para_run_less_with_bag_bytes(bytes: &[u8]) -> Paragraph {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, bytes.to_vec());
        Paragraph {
            props: None,
            runs: vec![],
            unknown_attrs: vec![],
            unknown: bag,
            at: at(),
        }
    }

    #[test]
    fn resolve_slide_paragraph_spacing_reads_a_run_less_paragraphs_end_para_rpr_sz_and_leaves_run_bearing_paragraphs_none(
    ) {
        let body = text_body(vec![
            para_with_runs(vec![run_with("Real text", None)]),
            para_run_less_with_bag_bytes(
                br#"<a:endParaRPr lang="en-US" sz="2800" b="1" dirty="0" smtClean="0"><a:solidFill><a:prstClr val="black"/></a:solidFill><a:latin typeface="Times New Roman" pitchFamily="18" charset="0"/></a:endParaRPr>"#,
            ),
            para_with_runs(vec![run_with("More text", None)]),
        ]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let spacing = resolve_slide_paragraph_spacing(&tree);
        assert_eq!(spacing.len(), 3, "one entry per paragraph: {spacing:?}");
        assert_eq!(
            spacing[0].empty_line_sz_centipt, None,
            "a paragraph with a real run must resolve None -- its size \
             lives on its own runs, not here: {spacing:?}"
        );
        assert_eq!(
            spacing[1].empty_line_sz_centipt,
            Some(2800),
            "the run-less paragraph's own a:endParaRPr@sz must resolve \
             verbatim from its bag-preserved bytes: {spacing:?}"
        );
        assert_eq!(spacing[2].empty_line_sz_centipt, None);
    }

    /// **The authored pair is renormalised where the substitute's would
    /// not be**, and that asymmetry is the whole measurement: Lucida
    /// Sans Unicode's own extent is `1.53662em`, so the selected-face
    /// rule would hand back its raw `1.09668` ascent, which is `0.14em`
    /// BELOW where PowerPoint actually puts that deck's first baseline.
    /// Renormalised it is `0.85644em`, which matches to within half a
    /// pixel at 40pt. See
    /// [`crate::fonts::typeface_win_ascent_descent_ratios_pct1000`] for
    /// the fixture and the corpus A/B of both readings.
    /// REQ: SPEC-16 FONT-REQ-1 (typeface substitution)
    #[test]
    fn an_authored_pair_is_renormalised_even_when_it_overflows_the_line_box() {
        let lucida =
            crate::fonts::typeface_win_ascent_descent_ratios_pct1000("Lucida Sans Unicode")
                .expect("the one measured row");
        let (asc, desc) = line_box_ascent_descent_ratios_pct1000_for(
            Some(lucida),
            crate::fonts::DEJAVU_SANS_REGULAR,
        )
        .expect("a renormalised pair");
        assert_eq!(asc + desc, 120_000, "the box is 1.2em whatever the face");
        assert_eq!(asc, 85_644);
        assert!(
            asc < lucida.0,
            "a face that overflows 1.2em must come DOWN to the box, not keep its raw ascent"
        );
        // The substitute's own bytes still take the rule they always
        // did: the override is the only thing that changed.
        assert_eq!(
            line_box_ascent_descent_ratios_pct1000_for(None, crate::fonts::DEJAVU_SANS_REGULAR),
            line_box_ascent_descent_ratios_pct1000(crate::fonts::DEJAVU_SANS_REGULAR)
        );
        // And Carlito still reaches 1.2em on its own and keeps its raw
        // pair -- the arm this override deliberately steps around, which
        // is why a `Calibri` row renormalises where its substitute does not.
        let (carlito_asc, carlito_desc) =
            line_box_ascent_descent_ratios_pct1000(crate::fonts::CARLITO_REGULAR)
                .expect("Carlito parses");
        assert_eq!(
            carlito_asc + carlito_desc,
            122_070,
            "Carlito's own extent, kept rather than renormalised"
        );
    }

    /// **`Calibri` is renormalised though its substitute is not.** Carlito
    /// reads the same `1950`/`550` and reaches 1.2em on its own, so as the
    /// selected face it keeps its raw `0.95215`; as an authored pair the
    /// same numbers come out at `0.93600`, which is where PowerPoint's own
    /// export puts a Calibri line (14 of 14 sizes of bold, measured with
    /// `tools/ppt-calibration`). See
    /// [`crate::fonts::typeface_win_ascent_descent_ratios_pct1000`].
    /// REQ: SPEC-16 FONT-REQ-1 (typeface substitution)
    #[test]
    fn an_authored_calibri_pair_is_renormalised_where_carlitos_own_is_kept() {
        let calibri = crate::fonts::typeface_win_ascent_descent_ratios_pct1000("Calibri")
            .expect("Calibri has a measured row");
        assert_eq!(
            crate::fonts::typeface_win_ascent_descent_ratios_pct1000("Calibri Light"),
            Some(calibri)
        );
        assert_eq!(
            line_box_ascent_descent_ratios_pct1000_for(
                Some(calibri),
                crate::fonts::CARLITO_REGULAR
            ),
            Some((93_600, 26_400)),
            "the authored pair, on the 1.2em box"
        );
        assert_eq!(
            line_box_ascent_descent_ratios_pct1000_for(None, crate::fonts::CARLITO_REGULAR),
            Some((95_215, 26_855)),
            "the substitute's own pair, kept raw"
        );
    }

    /// **`Cambria` is renormalised though its substitute is not.** Caladea
    /// reads `1050`/`250` at 1000 upem, a 1.3em extent, so as the selected
    /// face it keeps `1.05em` of ascent; Cambria's own `1946`/`455` at 2048
    /// upem is a 1.17236em extent and, as an authored pair on the 1.2em box,
    /// puts the first baseline at `0.97259em` -- `0.0774em` higher, which is
    /// 5.6 px at 54 pt, where `lo_sd_tdf114848`'s Cambria title sat below
    /// PowerPoint's. See
    /// [`crate::fonts::typeface_win_ascent_descent_ratios_pct1000`].
    /// REQ: SPEC-16 FONT-REQ-1 (typeface substitution)
    #[test]
    fn an_authored_cambria_pair_is_renormalised_where_caladeas_own_is_kept() {
        let cambria = crate::fonts::typeface_win_ascent_descent_ratios_pct1000("Cambria")
            .expect("Cambria has a measured row");
        assert_eq!(
            line_box_ascent_descent_ratios_pct1000_for(
                Some(cambria),
                crate::fonts::CALADEA_REGULAR
            ),
            Some((97_259, 22_741)),
            "the authored pair, on the 1.2em box"
        );
        assert_eq!(
            line_box_ascent_descent_ratios_pct1000_for(None, crate::fonts::CALADEA_REGULAR),
            Some((105_000, 25_000)),
            "the substitute's own pair, kept raw"
        );
    }

    /// Every bundled face's line box is the taller of
    /// [`DEFAULT_LINE_PITCH_PCT1000`] and its own `winAscent +
    /// winDescent`, and its ascent/descent pair sums to exactly that
    /// box. A block of `n` lines is then exactly `n` line boxes tall,
    /// which is what lets `crate::render::build_glyph_runs`' own
    /// vertical-anchor pass centre it without half a rounding step of
    /// slack, and the asserted equality is what stops the two halves
    /// from being rounded independently.
    ///
    /// The second assertion is the one that pins the **max**: Carlito
    /// (1.22070em) and Caladea (1.30000em) must come back with their raw
    /// OS/2 pair untouched, because renormalising them onto a flat 1.2em
    /// box measurably moved 2,154 of this corpus's Calibri-themed
    /// measurement points the wrong way
    /// ([`line_box_ascent_descent_ratios_pct1000`]'s own doc comment has
    /// the per-family figures).
    #[test]
    fn every_bundled_faces_line_box_is_the_taller_of_the_pitch_and_its_own_extent() {
        for (name, face) in [
            ("Carlito regular", crate::fonts::CARLITO_REGULAR),
            ("Carlito bold", crate::fonts::CARLITO_BOLD),
            ("Liberation Sans regular", crate::fonts::LIBERATION_SANS_REGULAR),
            ("Liberation Sans bold", crate::fonts::LIBERATION_SANS_BOLD),
            ("Liberation Sans italic", crate::fonts::LIBERATION_SANS_ITALIC),
            ("Tinos regular", crate::fonts::TINOS_REGULAR),
            ("Cousine regular", crate::fonts::COUSINE_REGULAR),
            ("Caladea regular", crate::fonts::CALADEA_REGULAR),
        ] {
            let raw = win_ascent_descent_ratios_pct1000(face)
                .expect("every bundled face carries OS/2 and head");
            let (ascent, descent) = line_box_ascent_descent_ratios_pct1000(face)
                .expect("every bundled face carries OS/2 and head");
            assert_eq!(
                ascent + descent,
                (raw.0 + raw.1).max(DEFAULT_LINE_PITCH_PCT1000),
                "{name}'s line box must be the taller of the 1.2em pitch \
                 and its own {raw:?} extent, got ascent {ascent} + \
                 descent {descent}"
            );
            assert!(
                ascent > 0 && descent > 0,
                "{name} must keep both halves of its line box positive: \
                 ascent {ascent}, descent {descent}"
            );
            if raw.0 + raw.1 >= DEFAULT_LINE_PITCH_PCT1000 {
                assert_eq!(
                    (ascent, descent),
                    raw,
                    "{name} already fills the 1.2em pitch, so its pair must \
                     come back untouched"
                );
            } else {
                assert!(
                    ascent > raw.0,
                    "{name} is shorter than the 1.2em pitch, so its ascent \
                     must GROW into the box: {ascent} against raw {}",
                    raw.0
                );
            }
        }
        // Liberation Sans carries `poi_alterman_security.pptx`'s own
        // Arial, and is the bundled family whose raw OS/2 sum sits
        // furthest below the 1.2em box (1.11719em): 1.2 * 1854 / 2288.
        assert_eq!(
            line_box_ascent_descent_ratios_pct1000(crate::fonts::LIBERATION_SANS_BOLD),
            Some((97_238, 22_762))
        );
        // Carlito's own 1.22070em already exceeds the pitch.
        assert_eq!(
            line_box_ascent_descent_ratios_pct1000(crate::fonts::CARLITO_REGULAR),
            win_ascent_descent_ratios_pct1000(crate::fonts::CARLITO_REGULAR)
        );
    }

    /// PowerPoint's own first-baseline rule under `a:lnSpc`, checked against the
    /// interval every measured cell allowed (`tools/ppt-calibration`'s line-spacing
    /// sweep): each row is a typeface's own 100% line-box ascent `r`, a spacing, and
    /// the half-open interval of first-baseline offsets (Pct1000 of an em, to the
    /// 0.0001 em the fit prints) that all of that pair's cells -- 5 sizes x 3 box phases x 4 lines or more -- are
    /// consistent with at the measured pitch `1.2 s` em. A rule that is wrong by
    /// 0.001 em at one spacing fails here; the old `s * r` form is wrong by 0.04-0.11
    /// em at every spacing but 100%.
    /// REQ: SPEC-04 first-baseline placement
    #[test]
    fn first_baseline_ascent_lies_inside_every_interval_powerpoint_allowed() {
        // (typeface, r, spacing, lo, hi)
        let rows: [(&str, i64, i64, i64, i64); 38] = [
            ("Arial", 97_238, 70_000, 62_950, 63_230),
            ("Arial", 97_238, 80_000, 73_180, 73_440),
            ("Arial", 97_238, 90_000, 85_170, 85_340),
            ("Arial", 97_238, 100_000, 97_190, 97_270),
            ("Arial", 97_238, 102_000, 91_660, 91_870),
            ("Arial", 97_238, 110_000, 98_960, 99_110),
            ("Arial", 97_238, 120_000, 107_950, 108_080),
            ("Arial", 97_238, 150_000, 134_790, 135_230),
            ("Arial", 97_238, 200_000, 179_790, 180_210),
            ("Calibri", 93_600, 70_000, 62_950, 63_230),
            ("Calibri", 93_600, 80_000, 71_880, 72_060),
            ("Calibri", 93_600, 90_000, 81_580, 81_660),
            ("Calibri", 93_600, 100_000, 93_540, 93_750),
            ("Calibri", 93_600, 110_000, 98_960, 99_110),
            ("Calibri", 93_600, 150_000, 134_790, 135_230),
            ("Times New Roman", 96_561, 80_000, 72_420, 72_580),
            ("Times New Roman", 96_561, 90_000, 84_480, 84_710),
            ("Times New Roman", 96_561, 120_000, 107_950, 108_080),
            ("Courier New", 88_190, 70_000, 60_940, 61_310),
            ("Courier New", 88_190, 80_000, 69_810, 70_310),
            ("Courier New", 88_190, 90_000, 78_520, 79_310),
            ("Courier New", 88_190, 100_000, 87_890, 88_440),
            ("Courier New", 88_190, 110_000, 96_940, 97_270),
            ("Courier New", 88_190, 120_000, 105_890, 106_640),
            ("Courier New", 88_190, 150_000, 132_890, 133_360),
            ("Tahoma", 99_466, 70_000, 63_280, 63_620),
            ("Tahoma", 99_466, 90_000, 87_330, 87_520),
            ("Tahoma", 99_466, 100_000, 99_380, 99_610),
            ("Tahoma", 99_466, 110_000, 98_860, 99_280),
            ("Tahoma", 99_466, 150_000, 134_770, 135_230),
            ("Verdana", 99_269, 80_000, 75_190, 75_280),
            ("Verdana", 99_269, 120_000, 107_950, 108_090),
            ("Georgia", 96_846, 80_000, 72_840, 72_940),
            ("Georgia", 96_846, 110_000, 98_860, 99_280),
            ("Cambria", 97_259, 90_000, 85_170, 85_360),
            ("Cambria", 97_259, 150_000, 134_770, 135_230),
            ("Segoe UI", 97_357, 80_000, 73_120, 73_440),
            ("Segoe UI", 97_357, 120_000, 107_950, 108_090),
        ];
        for (face, r, spacing, lo, hi) in rows {
            let got = first_baseline_ascent_at_spacing_pct1000(r, spacing);
            assert!(
                (lo..hi).contains(&got),
                "{face} (r = {r}) at {spacing}: {got} must lie in [{lo}, {hi})"
            );
        }
    }

    /// The rule's two structural facts, stated apart from the table: an
    /// explicit `spcPct 100000` IS the face's own ascent (PowerPoint's export is
    /// identical with and without the element), and just past 100% the baseline
    /// DROPS to the quarter line instead of continuing from `r`.
    #[test]
    fn first_baseline_ascent_is_the_faces_own_at_100_percent_and_drops_just_above_it() {
        for r in [88_190i64, 93_600, 97_238, 99_466] {
            assert_eq!(first_baseline_ascent_at_spacing_pct1000(r, 100_000), r);
        }
        // Arial: 0.9724 em at 100%, 0.9180 at 102% (0.9 x 1.02).
        assert_eq!(
            first_baseline_ascent_at_spacing_pct1000(97_238, 102_000),
            91_800
        );
        // Tahoma sits BELOW its own 100% baseline at 110%.
        assert!(
            first_baseline_ascent_at_spacing_pct1000(99_466, 110_000) < 99_466,
            "0.99 em is under Tahoma's own 0.9947"
        );
        // The face keeps its own descent below 100% until a quarter of the box:
        // Arial at 80% is r + 1.2 (s - 1), at 70% the quarter line 0.9 s.
        assert_eq!(
            first_baseline_ascent_at_spacing_pct1000(97_238, 80_000),
            73_238
        );
        assert_eq!(
            first_baseline_ascent_at_spacing_pct1000(97_238, 70_000),
            63_000
        );
    }

    /// Never negative, and rising with the spacing on each side of 100%.
    /// An exact `a:lnSpc` is the percentage of the 1.2 em box it is: `S / (1.2 size)`.
    #[test]
    fn an_exact_line_height_is_the_percentage_of_the_one_point_two_em_box_it_is() {
        // 20 pt on 17 pt type (poi_pptx2svg's first paragraph after its fontScale): 20 / 20.4.
        assert_eq!(exact_spacing_as_pct1000(20 * 12_700, 1_700), 98_039);
        // 38 pt on 36 pt type (poi_customGeo's SmartArt title): 38 / 43.2.
        assert_eq!(exact_spacing_as_pct1000(38 * 12_700, 3_600), 87_963);
        // Exactly the box itself is 100%, and nothing rounds it away from it.
        assert_eq!(exact_spacing_as_pct1000(2_160 * 127, 1_800), 100_000);
        // 50 pt on 18 pt type: 50 / 21.6, a line more than twice the natural one.
        assert_eq!(exact_spacing_as_pct1000(50 * 12_700, 1_800), 231_481);
        // A size that is not there cannot divide: the neutral 100%.
        assert_eq!(exact_spacing_as_pct1000(38 * 12_700, 0), 100_000);
    }

    /// The first baseline an exact line height puts, read from PowerPoint's own export of `gen_line_spacing_decks.py exact`
    /// (Arial, Calibri and Times New Roman at 12-36 pt, 10 to 50 pt lines, 84 slides): in the percentage rule's own terms
    /// (`r` the face's 100% ascent, em the type's pixels) every one of the sampled rows is `first_baseline_ascent(r, S / 1.2 em) * em`
    /// -- `0.75 S` once the line is past the type's own box (50, 38, 30 pt lines: 50, 38, 30 px on every face and size), the face's
    /// own descent below the baseline just under it (Arial 18 pt on a 20 pt line: 21, not 20; Arial 36 pt on a 38 pt line: 40;
    /// Calibri: no such step), `0.75 S` again for a very tight line.
    #[test]
    fn an_exact_line_height_places_the_first_baseline_as_the_same_percentage_does() {
        let ascent_px = |r: i64, size_pt: i64, line_pt: i64| -> f64 {
            let s = exact_spacing_as_pct1000(line_pt * 12_700, (size_pt * 100) as i32);
            let a = first_baseline_ascent_at_spacing_pct1000(r, s);
            a as f64 / 100_000.0 * (size_pt as f64 * 4.0 / 3.0)
        };
        // Expanded lines: three quarters of the line, whatever the face and the size.
        for (r, size) in [(97_238, 18), (93_600, 18), (96_561, 24), (93_600, 36)] {
            for line in [30, 38, 50] {
                let got = ascent_px(r, size, line);
                assert!(
                    (got - line as f64).abs() < 0.01,
                    "r {r} size {size} line {line}: {got}"
                );
            }
        }
        // Just under the natural box the face keeps its own descent: PowerPoint's rows are 21 and 40 (Arial), 20 and 38 (Calibri).
        let near = |r: i64, size: i64, line: i64| ascent_px(r, size, line).round() as i64;
        assert_eq!(near(97_238, 18, 20), 21);
        assert_eq!(near(97_238, 36, 38), 40);
        assert_eq!(near(93_600, 18, 20), 20);
        assert_eq!(near(93_600, 36, 38), 38);
        // Tight: Times 12 pt on a 14 pt line is 15; Calibri 18 pt on a 14 pt line is 14.
        assert_eq!(near(96_561, 12, 14), 15);
        assert_eq!(near(93_600, 18, 14), 14);
    }

    #[test]
    fn first_baseline_ascent_is_never_negative_and_rises_with_the_spacing() {
        for r in [60_000i64, 88_190, 93_600, 97_238, 99_466, 130_000] {
            let mut last = None;
            for s in (0..=100_000i64).step_by(2_500) {
                let a = first_baseline_ascent_at_spacing_pct1000(r, s);
                assert!(a >= 0, "r {r} s {s}: {a}");
                if let Some(prev) = last {
                    assert!(
                        a >= prev,
                        "r {r}: not rising below 100% at {s}: {prev} -> {a}"
                    );
                }
                last = Some(a);
            }
            let mut last = None;
            for s in (102_500..=300_000i64).step_by(2_500) {
                let a = first_baseline_ascent_at_spacing_pct1000(r, s);
                if let Some(prev) = last {
                    assert!(
                        a > prev,
                        "r {r}: not rising above 100% at {s}: {prev} -> {a}"
                    );
                }
                last = Some(a);
            }
        }
    }

    /// The measured `poi_alterman_security.pptx` slide-1 subtitle: a
    /// 24pt `anchor="t"` shape with PowerPoint's own default `tIns`
    /// places its first baseline by the LINE BOX's ascent, which is
    /// 2.15px lower than the raw `OS/2.usWinAscent` ratio put it.
    ///
    /// That slide's theme font is Arial, so the bundled Liberation Sans
    /// carries it (`usWinAscent` 1854, `usWinDescent` 434, `upem` 2048 --
    /// a raw sum of 1.11719em against the 1.2em line box, the largest
    /// mismatch of any bundled family). The raw-ratio model put that
    /// first baseline 33.769px below the shape's own top edge, and the
    /// export's own sits a measured 2.10px further down; this ratio
    /// moves it to 35.916px and leaves a measured -0.02px residual on
    /// that band. [`line_box_ascent_descent_ratios_pct1000`]'s own doc
    /// comment has the whole measured table, how the export's bands were
    /// recovered, and the companion numbers for the same slide's
    /// `ctr`-anchored title.
    #[test]
    fn an_arial_shapes_first_baseline_lands_where_the_measured_export_puts_it() {
        let insets = TextInsets {
            t: DEFAULT_INSET_T_EMU,
            ..TextInsets::ZERO
        };
        let sz_centipt = 2400; // the fixture's own `sz="2400"` subTitle
        let offset = shape_line_top_offset_emu(
            insets,
            sz_centipt,
            Some(crate::fonts::LIBERATION_SANS_ITALIC),
        );
        // The raster puts line `n`'s baseline at `(n + 1) * em + offset`
        // (`xenon_raster::backend::GlyphRunPaint::line_top_offset_emu`),
        // so the first line's own baseline is one em plus this offset.
        let first_baseline_emu = i64::from(sz_centipt) * 127 + offset;
        #[allow(clippy::cast_precision_loss)]
        let first_baseline_px = first_baseline_emu as f64 / 9525.0;
        assert!(
            (first_baseline_px - 35.916).abs() < 0.01,
            "a 24pt Arial top-anchored first baseline must sit 35.92px \
             below its own shape's top edge (a measured 35.87 in the \
             export; the raw-winAscent model put it at 33.77), got \
             {first_baseline_px:.3}"
        );
    }

    /// `a:normAutofit/@lnSpcReduction` comes off the spacing in percentage
    /// points before the first baseline is placed, and `None` leaves it
    /// bit-for-bit where it always was.
    ///
    /// The 20% case is `Test_Examples/pptx/poi_customGeo.pptx` slide48's
    /// own `<a:normAutofit fontScale="62500" lnSpcReduction="20000"/>`;
    /// the 10% case is
    /// `poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
    /// slide14's. Both are asserted against the same arithmetic stated
    /// independently here (the first-baseline rule at the REDUCED spacing, minus
    /// the raster's own baked-in 1em) rather than against a copied magic number,
    /// so a change to the formula cannot quietly re-bless itself -- and against
    /// the multiplicative reading it replaced, which must come out different.
    #[test]
    fn ln_spc_reduction_comes_off_the_spacing_before_the_first_baseline_is_placed() {
        let insets = TextInsets {
            line_spacing_pct1000: 100_000,
            ..TextInsets::ZERO
        };
        let sz_centipt = 3200;
        let sz_emu = i64::from(sz_centipt) * 127;
        let font = Some(crate::fonts::CARLITO_REGULAR);
        let r = line_box_ascent_descent_ratios_pct1000(crate::fonts::CARLITO_REGULAR)
            .expect("bundled font has OS/2")
            .0;
        let offset_at = |asc_pct1000: i64| {
            round_emu(
                i128::from(sz_emu) * i128::from(asc_pct1000 - 100_000),
                100_000,
            )
        };

        assert_eq!(
            shape_line_top_offset_emu_with_ln_spc_reduction(insets, sz_centipt, font, None),
            shape_line_top_offset_emu(insets, sz_centipt, font),
            "no a:normAutofit reduction must be bit-for-bit the old model"
        );

        for reduction in [10_000i32, 20_000] {
            let reduced_spacing = 100_000 - i64::from(reduction);
            assert_eq!(
                shape_line_top_offset_emu_with_ln_spc_reduction(
                    insets,
                    sz_centipt,
                    font,
                    Some(reduction)
                ),
                offset_at(first_baseline_ascent_at_spacing_pct1000(r, reduced_spacing)),
                "lnSpcReduction {reduction} must place the first baseline as {reduced_spacing}% spacing does"
            );
            let multiplicative =
                round_emu(i128::from(r) * i128::from(100_000 - reduction), 100_000);
            assert_ne!(
                shape_line_top_offset_emu_with_ln_spc_reduction(
                    insets,
                    sz_centipt,
                    font,
                    Some(reduction)
                ),
                offset_at(multiplicative),
                "the multiplicative reading is the one this replaced: {reduction}"
            );
        }

        // REL-REQ-5: a pathological authored value collapses the ascent
        // to zero, never past it -- the same clamp
        // `crate::render::reduce_by_ln_spc_reduction` applies to every
        // advance between lines.
        let collapsed = round_emu(i128::from(sz_emu) * i128::from(-100_000i64), 100_000);
        for reduction in [100_000i32, 250_000, i32::MIN] {
            let got = shape_line_top_offset_emu_with_ln_spc_reduction(
                insets,
                sz_centipt,
                font,
                Some(reduction),
            );
            if reduction < 0 {
                assert_eq!(
                    got,
                    shape_line_top_offset_emu(insets, sz_centipt, font),
                    "a negative reduction clamps back to the full ascent, \
                     never grows it: {reduction}"
                );
            } else {
                assert_eq!(
                    got, collapsed,
                    "a >=100% reduction collapses the ascent to zero, never \
                     past it: {reduction}"
                );
            }
        }
    }

    /// A run-less paragraph with no `@sz` of its own inherits the same
    /// master `p:txStyles` size a real run in that placeholder would --
    /// the tier this resolver used to skip, leaving a blank spacer line
    /// 18pt tall inside a 32pt body placeholder.
    ///
    /// The XML is a faithful abbreviation of `Test_Examples/pptx/
    /// poi_at.ecodesign.www_downloads_Vertiefungsvortrag_elektronik.pptx`
    /// slide14: a bare `<p:ph idx="1"/>` body placeholder, a real 32pt
    /// paragraph (32pt only by inheritance -- nothing authors `@sz`
    /// anywhere on the slide), and a run-less spacer whose
    /// `<a:endParaRPr lang="de-AT"/>` carries no size either. PowerPoint
    /// gives that spacer a full 32pt line; this engine gave it 18pt and
    /// painted every line below it ~19px too high.
    ///
    /// Both halves are asserted: chained (the master is reachable) and
    /// unchained (it is not), so a change that dropped the terminal
    /// default instead of adding a tier above it still fails.
    #[test]
    fn a_run_less_paragraph_inherits_the_master_tx_styles_size_a_real_run_would() {
        let master_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:txStyles><p:bodyStyle><a:lvl1pPr marL="342900" indent="-342900"><a:defRPr sz="3200"/></a:lvl1pPr></p:bodyStyle></p:txStyles></p:sldMaster>"#;
        let slide_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Inhaltsplatzhalter 2"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:buNone/></a:pPr><a:r><a:rPr lang="de-AT"/><a:t>Real text</a:t></a:r></a:p><a:p><a:pPr><a:buNone/></a:pPr><a:endParaRPr lang="de-AT"/></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let limits = xenon_xml::guard::XmlLimits::default();
        let master_raw = RawTree::parse(master_xml, &limits).expect("master parses");
        let slide_raw = RawTree::parse(slide_xml, &limits).expect("slide parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&slide_raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;

        // Sanity: a REAL run in this placeholder resolves 32pt from that
        // same master tier, so 32pt is what the spacer must match.
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            Some(&master_raw),
            None,
            None,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(runs.len(), 1, "one real run: {runs:?}");
        assert_eq!(
            runs[0].sz_centipt, 3200,
            "sanity: the real run inherits the master p:bodyStyle's own \
             sz=\"3200\": {runs:?}"
        );

        let chained =
            resolve_slide_paragraph_spacing_with_chain(&tree, None, None, Some(&master_raw), None);
        assert_eq!(chained.len(), 2, "one entry per paragraph: {chained:?}");
        assert_eq!(
            chained[0].empty_line_sz_centipt, None,
            "the run-bearing paragraph keeps None: {chained:?}"
        );
        assert_eq!(
            chained[1].empty_line_sz_centipt,
            Some(3200),
            "the spacer must take the SAME 32pt its neighbouring real run \
             takes, not the 18pt terminal default: {chained:?}"
        );

        let unchained = resolve_slide_paragraph_spacing(&tree);
        assert_eq!(
            unchained[1].empty_line_sz_centipt,
            Some(DEFAULT_SZ_CENTIPT),
            "with no master reachable there is nothing to inherit, and the \
             terminal default still applies -- this tier sits ABOVE that \
             default, it does not replace it: {unchained:?}"
        );
    }

    /// The two fallback tiers past a bag-authored `@sz`: no `@sz` on the
    /// `a:endParaRPr` (or no `a:endParaRPr` entry at all) degrades to the
    /// same terminal engine default a real run with no size authored
    /// anywhere gets — [`DEFAULT_SZ_CENTIPT`] for a plain shape,
    /// [`TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT`] for a title placeholder —
    /// never `Some(0)`, never `None` (the paragraph really exists and
    /// really occupies a line in PowerPoint's own render).
    #[test]
    fn resolve_slide_paragraph_spacing_falls_back_to_the_title_aware_default_for_a_run_less_paragraph_without_sz(
    ) {
        let plain_body = text_body(vec![para_run_less_with_bag_bytes(
            br#"<a:endParaRPr lang="en-US" dirty="0"/>"#,
        )]);
        let no_end_para_rpr_body = text_body(vec![Paragraph {
            props: None,
            runs: vec![],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }]);
        let title_body = text_body(vec![para_run_less_with_bag_bytes(
            br#"<a:endParaRPr lang="en-US"/>"#,
        )]);
        let tree = ShapeTree {
            shapes: vec![
                shape_with_body("a#1", Some(plain_body)),
                shape_with_body("a#2", Some(no_end_para_rpr_body)),
                shape_with_body_and_ph_type("a#3", "title", Some(title_body)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let spacing = resolve_slide_paragraph_spacing(&tree);
        assert_eq!(spacing.len(), 3);
        assert_eq!(spacing[0].empty_line_sz_centipt, Some(DEFAULT_SZ_CENTIPT));
        assert_eq!(
            spacing[1].empty_line_sz_centipt,
            Some(DEFAULT_SZ_CENTIPT),
            "a run-less paragraph with no a:endParaRPr at all still \
             occupies a line -- terminal default, never None: {spacing:?}"
        );
        assert_eq!(
            spacing[2].empty_line_sz_centipt,
            Some(TITLE_PLACEHOLDER_DEFAULT_SZ_CENTIPT),
            "a title placeholder's run-less paragraph must fall back to \
             the same 44pt title default a real title run would: {spacing:?}"
        );
    }

    /// The `fontScale` half of `a:normAutofit` applies to a run-less
    /// paragraph's own resolved size exactly as it applies to a real
    /// run's ([`resolve_slide_text_runs`]'s own scaling) — the blank
    /// line a spacer paragraph occupies shrinks with the rest of the
    /// shape's text when PowerPoint bakes a shrink factor back in.
    #[test]
    fn resolve_slide_paragraph_spacing_scales_a_run_less_paragraphs_size_by_the_shapes_own_normautofit_font_scale(
    ) {
        let body_pr = body_pr_with_autofit(Some(autofit(AutofitKind::Normal {
            font_scale_pct1000: 50_000,
            ln_spc_reduction_pct1000: 0,
        })));
        let body = text_body_with_body_pr(
            vec![para_run_less_with_bag_bytes(
                br#"<a:endParaRPr lang="en-US" sz="2800"/>"#,
            )],
            Some(body_pr),
        );
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let spacing = resolve_slide_paragraph_spacing(&tree);
        assert_eq!(spacing.len(), 1);
        assert_eq!(
            spacing[0].empty_line_sz_centipt,
            Some(1400),
            "2800 * 50% fontScale = 1400, the identical scaling a real \
             run's own sz_centipt receives: {spacing:?}"
        );
    }

    /// [`default_line_pitch_emu`]'s own arithmetic: exactly 1.2em of the
    /// line's own size (the measured PowerPoint-export ratio its doc
    /// comment cites), never the flat 1.0em the pre-this-change model
    /// stacked lines at.
    #[test]
    fn default_line_pitch_emu_is_exactly_six_fifths_of_one_em() {
        // (size centipt, 1.2 x size x 127 EMU) -- the fixture's own five
        // authored sizes.
        for (sz, expected) in [
            (4000, 609_600),
            (3400, 518_160),
            (2800, 426_720),
            (2400, 365_760),
            (2000, 304_800),
        ] {
            assert_eq!(
                default_line_pitch_emu(sz),
                expected,
                "pitch(sz={sz}) must be exactly 1.2em"
            );
        }
        assert_eq!(
            default_line_pitch_emu(1800),
            274_320,
            "the terminal 18pt default: 1800 * 127 * 6/5"
        );
    }

    #[test]
    fn super_sub_adjust_leaves_an_ordinary_run_completely_untouched() {
        // The whole-corpus safety property, asserted rather than assumed:
        // 246 of the 262 ground-truth fixtures author no `a:rPr@baseline`
        // on any slide run at all, so a shift of 0 must be a literal
        // identity -- same size, same zero -- or this change would move
        // pixels on every one of them.
        for sz in [100, 1200, 1800, 2400, 3400, 4000, i32::MAX] {
            assert_eq!(
                super_sub_adjust(sz, 0),
                (sz, 0),
                "an unshifted run must pass through unchanged (sz={sz})"
            );
        }
    }

    #[test]
    fn super_sub_adjust_shrinks_the_glyphs_but_preserves_the_absolute_raise() {
        // The real fixture's own numbers (`poi_aascu.org_workarea_
        // downloadasset.aspx_id=5864.pptx` slide1): a 34pt run authoring
        // `baseline="30000"`, which PowerPoint's own export draws at ~65%
        // of 34pt while offsetting it by 30% of the FULL 34pt em.
        let (sz, pct) = super_sub_adjust(3400, 30_000);
        assert_eq!(sz, 2210, "34pt at 65% is 22.1pt");
        // The property that matters is not `pct`'s own value but the
        // absolute offset it reproduces downstream, where the consumer
        // computes `pct / 100_000 * em(sz)`. Checked in EMU against the
        // authored size's own 30%, which is what PowerPoint measured.
        let raise_emu = i64::from(pct) * (i64::from(sz) * 127) / 100_000;
        let authored_raise_emu = 30_000 * (3400i64 * 127) / 100_000;
        assert!(
            (raise_emu - authored_raise_emu).abs() <= 127,
            "the raise must survive the shrink to within one centipoint: \
             {raise_emu} vs {authored_raise_emu}"
        );
    }

    #[test]
    fn super_sub_adjust_mirrors_a_subscript_and_never_divides_by_zero() {
        // A subscript is the same shrink with the opposite offset sign;
        // rounding must be symmetric so it is not a pixel off from the
        // equivalent superscript.
        let (up_sz, up_pct) = super_sub_adjust(3400, 30_000);
        let (down_sz, down_pct) = super_sub_adjust(3400, -30_000);
        assert_eq!(up_sz, down_sz, "both directions shrink identically");
        assert_eq!(up_pct, -down_pct, "the offsets must be exact mirrors");
        // A size that would round to zero still yields a usable em: the
        // compensation divides by it, so a 0 here would be a panic on
        // adversarial input rather than a small glyph.
        let (tiny_sz, _) = super_sub_adjust(1, 30_000);
        assert!(tiny_sz >= 1, "shaping size must never round to zero");
        // And nothing overflows at the extremes.
        let _ = super_sub_adjust(i32::MAX, i32::MAX);
        let _ = super_sub_adjust(i32::MAX, i32::MIN);
        let _ = super_sub_adjust(1, i32::MIN);
    }

    #[test]
    fn resolve_slide_text_runs_descends_into_groups() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![para_with_runs(vec![run_with("nested", None)])]);
        let group = ShapeNode::Group(xenon_model::tree::GroupShape {
            id: ObjectId::from_key("g#1"),
            cnvpr_id: 1,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        });
        let tree = ShapeTree {
            shapes: vec![group],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].shape_id, ObjectId::from_key("a#1"));
    }

    #[test]
    fn resolve_slide_text_runs_resolves_every_paragraph_not_just_the_first() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![
            para_with_runs(vec![run_with("First", None)]),
            para_with_runs(vec![run_with("Second", None)]),
            para_with_runs(vec![run_with("Third", None)]),
        ]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 3, "one entry per paragraph, not just the first");
        let texts: Vec<&str> = runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["First", "Second", "Third"]);
        let indices: Vec<u32> = runs.iter().map(|r| r.paragraph_index).collect();
        assert_eq!(
            indices,
            vec![0, 1, 2],
            "paragraph_index must match each run's own document position, in order"
        );
        assert!(
            runs.iter().all(|r| r.shape_id == ObjectId::from_key("a#1")),
            "every entry still belongs to the same owning shape"
        );
    }

    #[test]
    fn resolve_slide_text_runs_keeps_the_true_paragraph_index_across_a_skipped_empty_paragraph() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![
            para_with_runs(vec![run_with("First", None)]),
            para_with_runs(vec![]), // no runs -- contributes no entry
            para_with_runs(vec![run_with("Third", None)]),
        ]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(
            runs.len(),
            2,
            "the empty middle paragraph contributes no entry of its own"
        );
        assert_eq!(runs[0].paragraph_index, 0);
        assert_eq!(runs[0].text, "First");
        assert_eq!(
            runs[1].paragraph_index, 2,
            "the third paragraph keeps its own true document index (2), not \
             renumbered down to 1 just because the middle one was skipped -- a \
             caller deriving line position from this index must still see the \
             blank line's own vertical space"
        );
        assert_eq!(runs[1].text, "Third");
    }

    #[test]
    fn resolve_slide_text_runs_uses_each_paragraphs_own_size_and_color_not_the_first_ones() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let red = ColorSpec {
            value: ColorValue::Srgb("FF0000".to_string()),
            at: at(),
        };
        let blue = ColorSpec {
            value: ColorValue::Srgb("0000FF".to_string()),
            at: at(),
        };
        let body = text_body(vec![
            para_with_runs(vec![run_with(
                "First",
                Some(r_pr_with_sz_and_color(Some(4400), Some(red))),
            )]),
            para_with_runs(vec![run_with(
                "Second",
                Some(r_pr_with_sz_and_color(Some(1200), Some(blue))),
            )]),
        ]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].sz_centipt, 4400, "paragraph 0 keeps its own size");
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0xFF,
                g: 0,
                b: 0,
                a: 255
            },
            "paragraph 0 keeps its own color"
        );
        assert_eq!(
            runs[1].sz_centipt, 1200,
            "paragraph 1 keeps its own, different size"
        );
        assert_eq!(
            runs[1].color,
            ResolvedColor {
                r: 0,
                g: 0,
                b: 0xFF,
                a: 255
            },
            "paragraph 1 keeps its own, different color, not paragraph 0's"
        );
    }

    #[test]
    fn resolve_slide_text_runs_reports_index_1_when_paragraph_0_itself_is_the_skipped_one() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![
            para_with_runs(vec![]), // paragraph 0: no runs -- skipped
            para_with_runs(vec![run_with("Second", None)]),
        ]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 1);
        assert_eq!(
            runs[0].paragraph_index, 1,
            "the sole resulting entry must report its own true index (1), not 0, \
             even though the skipped paragraph happened to be the very first one"
        );
        assert_eq!(runs[0].text, "Second");
    }

    #[test]
    fn resolve_slide_text_runs_resolves_every_run_within_one_paragraph_not_just_the_first() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        // The exact real-world shape that exposed the original content-loss
        // bug: `Test_Examples/pptx/lo_sd_tdf106638.pptx` slide 1's subtitle
        // paragraph splits its one visible sentence into a lone
        // leading-space run followed by the sentence run itself. Under the
        // current per-run model, both runs must resolve as their own,
        // distinct entries -- not one composed string.
        let body = text_body(vec![para_with_runs(vec![
            run_with(" ", None),
            run_with("stratégique si la France veut se positionner", None),
        ])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(
            runs.len(),
            2,
            "both runs belong to the same paragraph but must resolve as two \
             separate entries, not one merged/composed string -- otherwise a \
             caller could never recover per-run size/color/bold/italic"
        );
        assert_eq!(runs[0].paragraph_index, 0);
        assert_eq!(runs[1].paragraph_index, 0, "both share the same paragraph");
        assert_eq!(runs[0].run_index, 0);
        assert_eq!(runs[1].run_index, 1);
        assert_eq!(
            runs[0].text, " ",
            "the first run's own text must resolve on its own"
        );
        assert_eq!(
            runs[1].text, "stratégique si la France veut se positionner",
            "resolving only run_index 0 (or collapsing both into one composed \
             string) would either drop the real sentence or make it \
             unrecoverable per-run -- the real content-loss bug the prior \
             composition slice fixed must still not silently drop this run"
        );
        assert!(
            runs[1].glyphs_emu.len() > 10,
            "the second run's own text must actually shape into real glyphs"
        );
    }

    #[test]
    fn resolve_slide_text_runs_gives_an_empty_text_run_its_own_zero_width_entry() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![para_with_runs(vec![
            run_with("before", None),
            run_with("", None), // e.g. a line-break run: always "" text
            run_with("after", None),
        ])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(
            runs.len(),
            3,
            "every run contributes its own entry, including an empty-text one \
             -- none merged, none dropped"
        );
        let texts: Vec<&str> = runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["before", "", "after"]);
        let indices: Vec<u32> = runs.iter().map(|r| r.run_index).collect();
        assert_eq!(indices, vec![0, 1, 2]);
        assert!(
            runs[1].glyphs_emu.is_empty(),
            "an empty-text run must shape to zero glyphs, not fabricate any"
        );
    }

    /// The real `Test_Examples/pptx/
    /// poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide1 title
    /// pattern: `<a:r>Math 260</a:r><a:br><a:rPr sz="..."/></a:br><a:r>
    /// Foundations of Geometry</a:r>` in one paragraph. Before
    /// [`ResolvedTextRun::is_line_break`] existed, an `a:br` run resolved
    /// indistinguishably from an ordinary empty-text `a:r` (the previous
    /// test above), so nothing downstream could tell the two apart -- this
    /// pins the field this fix adds.
    #[test]
    fn resolve_slide_text_runs_flags_an_a_br_run_as_a_hard_line_break() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let break_rpr = r_pr_with_sz_and_color(Some(2000), None);
        let body = text_body(vec![para_with_runs(vec![
            run_with("Math 260", None),
            line_break_run_with(Some(break_rpr)),
            run_with("Foundations of Geometry", None),
        ])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 3, "text/break/text -- none merged, none dropped");
        assert_eq!(runs[0].text, "Math 260");
        assert!(
            !runs[0].is_line_break,
            "an ordinary a:r must never be flagged as a hard break"
        );
        assert_eq!(runs[1].text, "", "a:br always decodes to empty text");
        assert!(
            runs[1].is_line_break,
            "the middle run is RunKind::LineBreak and must be flagged"
        );
        assert_eq!(
            runs[1].sz_centipt, 2000,
            "a break's own a:rPr@sz still resolves normally, off the same \
             chain any other run's size does -- ECMA's \"properties for \
             text typed after the break\" convention, relevant to a \
             caller sizing a blank line immediately after a trailing break"
        );
        assert_eq!(runs[2].text, "Foundations of Geometry");
        assert!(!runs[2].is_line_break);
    }

    #[test]
    fn resolve_slide_text_runs_gives_each_run_its_own_size_and_color_not_the_first_runs() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let red = ColorSpec {
            value: ColorValue::Srgb("FF0000".to_string()),
            at: at(),
        };
        let blue = ColorSpec {
            value: ColorValue::Srgb("0000FF".to_string()),
            at: at(),
        };
        let body = text_body(vec![para_with_runs(vec![
            run_with("A", Some(r_pr_with_sz_and_color(Some(4400), Some(red)))),
            run_with("B", Some(r_pr_with_sz_and_color(Some(1200), Some(blue)))),
        ])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(
            runs.len(),
            2,
            "one entry per run now, not one composed line"
        );
        assert_eq!(runs[0].text, "A");
        assert_eq!(runs[1].text, "B");
        assert_eq!(runs[0].sz_centipt, 4400, "the first run keeps its own size");
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0xFF,
                g: 0,
                b: 0,
                a: 255
            },
            "the first run keeps its own color"
        );
        assert_eq!(
            runs[1].sz_centipt, 1200,
            "the second run keeps its OWN, different size -- a bug that hoists \
             the first run's size onto every run in the paragraph would fail \
             this assertion"
        );
        assert_eq!(
            runs[1].color,
            ResolvedColor {
                r: 0,
                g: 0,
                b: 0xFF,
                a: 255
            },
            "the second run keeps its OWN, different color, not the first \
             run's red"
        );
    }

    #[test]
    fn resolve_run_color_reads_direct_srgb() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let spec = ColorSpec {
            value: ColorValue::Srgb("FF00AA".to_string()),
            at: at(),
        };
        let resolved = resolve_run_color(Some(&spec), &clr_map, &scheme).expect("valid hex");
        assert_eq!(
            resolved,
            ResolvedColor {
                r: 0xFF,
                g: 0x00,
                b: 0xAA,
                a: 255
            }
        );
    }

    #[test]
    fn resolve_run_color_none_for_scheme_color_with_no_theme() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let spec = ColorSpec {
            value: ColorValue::Scheme("accent1".to_string()),
            at: at(),
        };
        assert_eq!(
            resolve_run_color(Some(&spec), &clr_map, &scheme),
            None,
            "an empty ClrMap/ColorScheme has no accent1 slot to resolve against"
        );
    }

    #[test]
    fn resolve_run_color_none_for_hsl_and_scrgb() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let hsl = ColorSpec {
            value: ColorValue::Hsl {
                hue: 0,
                sat: 0,
                lum: 0,
            },
            at: at(),
        };
        let scrgb = ColorSpec {
            value: ColorValue::ScRgb { r: 0, g: 0, b: 0 },
            at: at(),
        };
        assert_eq!(resolve_run_color(Some(&hsl), &clr_map, &scheme), None);
        assert_eq!(resolve_run_color(Some(&scrgb), &clr_map, &scheme), None);
    }

    #[test]
    fn resolve_run_color_none_when_absent() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        assert_eq!(resolve_run_color(None, &clr_map, &scheme), None);
    }

    /// A hand-authored two-shape slide part matching the exact real
    /// `Test_Examples/pptx/poi_pptx2svg.pptx` slide1 snippets both
    /// `resolve_run_color_full` regression tests below exercise: shape
    /// id 5 ("Content Placeholder 4"'s real "brown" run, direct
    /// `a:solidFill` + `a:lumMod` transform chain, BUG 1) and shape id 6
    /// ("Oval 5"'s real "POI" run, no color of its own at all but its
    /// owning shape's own real `p:style/a:fontRef`, BUG 2). Returns both
    /// the raw parsed tree (needed as `resolve_run_color_full`'s own
    /// `slide_tree` -- `ColorSpec::at.node` is only ever meaningful
    /// against the exact tree it was lifted from) and the lifted
    /// `ShapeTree`.
    fn lift_fixture_slide() -> (RawTree, ShapeTree) {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="5" name="Content Placeholder 4"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="2800" b="1" dirty="0" smtClean="0"><a:solidFill><a:schemeClr val="accent2"><a:lumMod val="50000"/></a:schemeClr></a:solidFill></a:rPr><a:t>brown</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="6" name="Oval 5"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="3"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="2"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style><p:txBody><a:bodyPr rtlCol="0" anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" dirty="0" smtClean="0"/><a:t>POI</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let raw_tree =
            RawTree::parse(xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let lifted = xenon_model::lift::lift_part(&raw_tree, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts without an internal-invariant error")
            .expect("shape-bearing part");
        (raw_tree, lifted.tree)
    }

    /// `Test_Examples/pptx/poi_bug63290.pptx` slide1's own paragraph
    /// shape, transcribed verbatim: a non-placeholder `txBox` whose
    /// `a:pPr` authors `<a:defRPr sz="4000">` + red `a:solidFill`, a first
    /// run with **no `a:rPr` at all**, and a second run whose own `a:rPr`
    /// names `sz="4000"` + green. The `p:style`-less shape means the
    /// `a:fontRef` tier is vacuous here, exactly as in the real deck.
    fn lift_para_def_rpr_slide() -> (RawTree, ShapeTree) {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Textfeld 1"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1475472" y="3075057"/><a:ext cx="9241056" cy="707886"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="none" rtlCol="0"><a:spAutoFit/></a:bodyPr><a:lstStyle/><a:p><a:pPr><a:defRPr lang="de-DE" sz="4000" dirty="0" err="1" smtClean="0"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:defRPr></a:pPr><a:r><a:t>DefaultRunProperties </a:t></a:r><a:r><a:rPr lang="de-DE" sz="4000" dirty="0" err="1" smtClean="0"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:rPr><a:t>ExplicitRunProperties</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let raw_tree =
            RawTree::parse(xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let lifted = xenon_model::lift::lift_part(&raw_tree, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts without an internal-invariant error")
            .expect("shape-bearing part");
        (raw_tree, lifted.tree)
    }

    /// The bug itself: a run with no `a:rPr` whatsoever must take BOTH its
    /// size and its color from its own paragraph's `a:pPr/a:defRPr`, not
    /// from the engine's terminal defaults.
    #[test]
    fn para_def_rpr_supplies_size_and_color_to_a_run_with_no_rpr() {
        let (raw_tree, tree) = lift_para_def_rpr_slide();
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            None,
            Some(&raw_tree),
            None,
            &clr_map,
            &scheme,
        );

        let default_run = runs
            .iter()
            .find(|r| r.text.trim() == "DefaultRunProperties")
            .expect("the a:rPr-less run resolves");
        assert_eq!(
            default_run.sz_centipt, 4000,
            "size must come from a:pPr/a:defRPr@sz (40pt), not DEFAULT_SZ_CENTIPT"
        );
        assert_ne!(
            default_run.sz_centipt, DEFAULT_SZ_CENTIPT,
            "18pt engine default is the exact pre-fix bug"
        );
        assert_eq!(
            default_run.color,
            ResolvedColor {
                r: 0xFF,
                g: 0x00,
                b: 0x00,
                a: 255,
            },
            "color must come from a:pPr/a:defRPr/a:solidFill (FF0000)"
        );
        assert_ne!(
            default_run.color, DEFAULT_TEXT_COLOR,
            "opaque black is the exact pre-fix bug"
        );
    }

    /// The other half of the same paragraph: an `a:rPr`-bearing run must
    /// keep winning over the paragraph default, so the fix cannot have
    /// simply made `a:defRPr` override everything.
    #[test]
    fn a_runs_own_rpr_still_beats_its_paragraphs_def_rpr() {
        let (raw_tree, tree) = lift_para_def_rpr_slide();
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            None,
            Some(&raw_tree),
            None,
            &clr_map,
            &scheme,
        );
        let explicit = runs
            .iter()
            .find(|r| r.text == "ExplicitRunProperties")
            .expect("the explicit run resolves");
        assert_eq!(
            explicit.color,
            ResolvedColor {
                r: 0x00,
                g: 0xFF,
                b: 0x00,
                a: 255,
            },
            "the run's own green a:rPr must beat the paragraph's red a:defRPr"
        );
        assert_eq!(explicit.sz_centipt, 4000);
    }

    /// Pins the precedence claim `resolve_run_color_with_para_default`'s
    /// own doc comment makes but which `poi_bug63290.pptx` cannot itself
    /// distinguish (its shape has no `p:style`): the paragraph's own
    /// `a:defRPr` is nearer the run than the shape-wide
    /// `p:style/a:fontRef`, so it wins.
    #[test]
    fn resolve_run_color_with_para_default_prefers_the_paragraph_default_over_the_shape_font_ref() {
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        // A shape whose style-ref font color is lt1 (white in this theme).
        let mut shape_bag = UnknownBag::new();
        shape_bag.push(
            Anchor::AtStart,
            br#"<p:style><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#
                .to_vec(),
        );
        let def_rpr = r#"<a:defRPr sz="4000"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:defRPr>"#;

        // Sanity: with no paragraph default, the fontRef tier really does
        // answer white -- otherwise this test proves nothing.
        assert_eq!(
            resolve_run_color_with_para_default(None, None, None, &shape_bag, &clr_map, &scheme),
            Some(ResolvedColor {
                r: 0xFF,
                g: 0xFF,
                b: 0xFF,
                a: 255
            }),
            "sanity: the shape's own a:fontRef resolves lt1/white here"
        );

        assert_eq!(
            resolve_run_color_with_para_default(
                None,
                Some(def_rpr),
                None,
                &shape_bag,
                &clr_map,
                &scheme
            ),
            Some(ResolvedColor {
                r: 0xFF,
                g: 0x00,
                b: 0x00,
                a: 255
            }),
            "the paragraph's own a:defRPr is nearer the run than the shape's a:fontRef"
        );
    }

    /// `para_def_rpr_text: None` must leave the function byte-identical in
    /// behavior to [`resolve_run_color_full`], which delegates to it.
    #[test]
    fn resolve_run_color_with_para_default_matches_full_when_there_is_no_para_default() {
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let mut shape_bag = UnknownBag::new();
        shape_bag.push(
            Anchor::AtStart,
            br#"<p:style><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#
                .to_vec(),
        );
        for spec in [
            None,
            Some(ColorSpec {
                value: ColorValue::Scheme("accent2".to_string()),
                at: at(),
            }),
        ] {
            assert_eq!(
                resolve_run_color_with_para_default(
                    spec.as_ref(),
                    None,
                    None,
                    &shape_bag,
                    &clr_map,
                    &scheme
                ),
                resolve_run_color_full(spec.as_ref(), None, &shape_bag, &clr_map, &scheme),
                "the None-para-default path must not change existing behavior"
            );
        }
    }

    /// **A hyperlink run takes the theme's own `hlink` slot and an
    /// underline.** `a:hlinkClick` carries no formatting of its own, and
    /// this engine read it only on the editing path -- so a link painted
    /// in whatever colour the surrounding text had, with no underline.
    ///
    /// `Test_Examples/pptx/poi_alterman_security.pptx` slide22 is four
    /// bare `<a:rPr><a:hlinkClick r:id="..."/></a:rPr>` runs over a theme
    /// whose `hlink` is `FF252E`; PowerPoint's own export and
    /// LibreOffice's both draw them that red, underlined.
    #[test]
    fn a_hyperlink_run_takes_the_themes_hlink_colour_and_an_underline() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"><a:hlinkClick r:id="rId2"/></a:rPr><a:t>www.example.com</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let raw_tree =
            RawTree::parse(xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&raw_tree, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let runs = resolve_slide_text_runs_with_chain(
            &tree, None, None, None, Some(&raw_tree), None, &clr_map, &scheme,
        );
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0x00,
                g: 0x00,
                b: 0xFF,
                a: 255
            },
            "the fixture theme's own hlink slot is 0000FF: {:?}",
            runs[0].color
        );
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(
            styles[0].underline,
            xenon_raster::backend::TextDecoration::Single,
            "a link is underlined"
        );
    }

    /// A hyperlink is the theme's `hlink` colour and underlined WHATEVER the run authors. Read from PowerPoint's own export of
    /// `tools/ppt-calibration/gen_hyperlink_decks.py` (Arial 44 pt bold "HEIL" in eight boxes): a link with an authored
    /// `a:solidFill` 008000 is drawn in the theme's 0563C1, empty relationship id and real one alike; a link with
    /// `u="none"` is still underlined. (Only the Office 2019 `hlinkClr val="tx"` extension -- not in the corpus -- lets the
    /// run's own colour through.) 20 of the corpus's 49 hyperlink runs author a fill of their own.
    #[test]
    fn a_hyperlink_is_the_themes_colour_and_underlined_whatever_the_run_authors() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" u="none"><a:solidFill><a:srgbClr val="008000"/></a:solidFill><a:hlinkClick r:id="rId2"/></a:rPr><a:t>styled link</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let raw_tree =
            RawTree::parse(xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&raw_tree, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let runs = resolve_slide_text_runs_with_chain(
            &tree, None, None, None, Some(&raw_tree), None, &clr_map, &scheme,
        );
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0x00,
                g: 0x00,
                b: 0xFF,
                a: 255
            },
            "the run's own 008000 does not beat the hlink slot: {:?}",
            runs[0].color
        );
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(
            styles[0].underline,
            xenon_raster::backend::TextDecoration::Single,
            "a link is underlined even with an authored u=\"none\""
        );
    }

    /// A run with no `a:hlinkClick` is untouched -- no colour, no
    /// underline. This is every other run in the corpus and must stay
    /// byte-identical.
    #[test]
    fn a_plain_run_gets_no_hyperlink_styling() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>plain</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let raw_tree =
            RawTree::parse(xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&raw_tree, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let runs = resolve_slide_text_runs_with_chain(
            &tree, None, None, None, Some(&raw_tree), None, &clr_map, &scheme,
        );
        assert_ne!(
            runs[0].color,
            ResolvedColor {
                r: 0x00,
                g: 0x00,
                b: 0xFF,
                a: 255
            },
            "a plain run must not pick up the hlink slot"
        );
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(
            styles[0].underline,
            xenon_raster::backend::TextDecoration::None
        );
    }

    /// **A text body's OWN `a:lstStyle` supplies its default size and
    /// colour**, and it outranks everything inherited -- it is authored on
    /// the very element being laid out.
    ///
    /// It was read only off layout/master CANDIDATE shapes, through
    /// `resolve_placeholder_property`, so a shape's own entry was never
    /// consulted at all. `Test_Examples/pptx/lo_sd_numfmt.pptx` is the
    /// clean case: its date shape authors `<p:nvPr/>` with no `p:ph`, so
    /// every inherited tier is gated off for it, and its own
    /// `a:lstStyle/a:lvl1pPr/a:defRPr` states `sz="1200"` with `tx1` at a
    /// 75% tint. PowerPoint's own export draws that date 13px tall in
    /// grey; this engine drew it 19px tall in black -- the bare engine
    /// defaults.
    #[test]
    fn a_shapes_own_lst_style_supplies_its_size_and_colour() {
        let limits = xenon_xml::guard::XmlLimits::default();
        let raw = RawTree::parse(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Date Placeholder 3"/><p:cNvSpPr><a:spLocks/></p:cNvSpPr><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="1200"><a:solidFill><a:srgbClr val="808080"/></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle><a:p><a:r><a:rPr lang="en-US"/><a:t>9/20/2026</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#, &limits).expect("parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            None,
            Some(&raw),
            None,
            &fixture_clr_map(),
            &fixture_theme_scheme(),
        );
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert_eq!(runs[0].sz_centipt, 1200, "the body's own a:lstStyle size");
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0x80,
                g: 0x80,
                b: 0x80,
                a: 255
            },
            "and its own colour: {:?}",
            runs[0].color
        );
    }

    /// An empty `<a:lstStyle/>` states nothing, so the engine defaults
    /// still apply -- the tier must not fabricate a size or a colour out
    /// of an empty element. This is the overwhelmingly common shape and
    /// must stay byte-identical.
    #[test]
    fn an_empty_own_lst_style_changes_nothing() {
        let limits = xenon_xml::guard::XmlLimits::default();
        let raw = RawTree::parse(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Date Placeholder 3"/><p:cNvSpPr><a:spLocks/></p:cNvSpPr><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>9/20/2026</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#, &limits).expect("parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let runs = resolve_slide_text_runs_with_chain(
            &tree, None, None, None, Some(&raw), None,
            &fixture_clr_map(), &fixture_theme_scheme(),
        );
        assert_eq!(runs[0].sz_centipt, DEFAULT_SZ_CENTIPT);
        assert_eq!(runs[0].color, DEFAULT_TEXT_COLOR);
    }

    /// The run's own `a:rPr` still wins over the body's `a:lstStyle` --
    /// the new tier sits below the run and below its paragraph's own
    /// `a:defRPr`, not above them.
    #[test]
    fn a_runs_own_rpr_still_beats_the_bodys_lst_style() {
        let limits = xenon_xml::guard::XmlLimits::default();
        let raw = RawTree::parse(br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Date Placeholder 3"/><p:cNvSpPr><a:spLocks/></p:cNvSpPr><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="1200"><a:solidFill><a:srgbClr val="808080"/></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle><a:p><a:r><a:rPr lang="en-US" sz="4000"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:rPr><a:t>9/20/2026</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#, &limits).expect("parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&raw, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let runs = resolve_slide_text_runs_with_chain(
            &tree, None, None, None, Some(&raw), None,
            &fixture_clr_map(), &fixture_theme_scheme(),
        );
        assert_eq!(runs[0].sz_centipt, 4000, "the run's own sz wins");
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0xFF,
                g: 0x00,
                b: 0x00,
                a: 255
            },
            "and its own colour wins: {:?}",
            runs[0].color
        );
    }

    /// A `a:defRPr` that names a color but no `@sz` must let the SIZE walk
    /// continue (attribute-level fallthrough), not pin the engine default.
    #[test]
    fn para_def_rpr_size_and_color_fall_through_independently() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:defRPr></a:pPr><a:r><a:t>ColorOnly</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let raw_tree =
            RawTree::parse(xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&raw_tree, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            None,
            Some(&raw_tree),
            None,
            &clr_map,
            &scheme,
        );
        let run = runs.first().expect("one run");
        assert_eq!(
            run.color,
            ResolvedColor {
                r: 0xFF,
                g: 0x00,
                b: 0x00,
                a: 255
            },
            "the color half still resolves"
        );
        assert_eq!(
            run.sz_centipt, DEFAULT_SZ_CENTIPT,
            "a size-silent a:defRPr must fall through to the terminal default, \
             not be treated as size 0 or block the walk"
        );
    }

    /// `Test_Examples/pptx/poi_bug65228.pptx` slide1's own paragraph
    /// shape: a run whose `a:rPr` names only `lang` + `sz` (no `@b`, no
    /// color) under a paragraph authoring `<a:defRPr b="1" cap="all">`
    /// with a white `a:solidFill`. Real PowerPoint renders it bold white.
    #[test]
    fn para_def_rpr_supplies_bold_to_a_run_whose_rpr_omits_it() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="P"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr b="1"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:defRPr></a:pPr><a:r><a:rPr lang="de-AT" sz="2800"/><a:t>Bolded</a:t></a:r></a:p><a:p><a:pPr><a:defRPr b="1"/></a:pPr><a:r><a:rPr lang="de-AT" b="0"/><a:t>ExplicitOff</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#;
        let raw_tree =
            RawTree::parse(xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let tree = xenon_model::lift::lift_part(&raw_tree, "ppt/slides/slide1.xml", &mut diags)
            .expect("lifts")
            .expect("shape-bearing")
            .tree;
        let font_scheme = FontScheme::default();
        let styles = resolve_slide_run_styles(&tree, &font_scheme);

        assert!(
            styles[0].bold,
            "a:pPr/a:defRPr@b=\"1\" must bold a run whose own a:rPr omits @b"
        );
        assert!(
            !styles[1].bold,
            "a run's own explicit b=\"0\" must still beat its paragraph's defRPr b=\"1\""
        );
        assert!(
            styles.iter().all(|s| !s.italic),
            "no @i authored anywhere -> italic stays off (the tier must not \
             turn on properties it was never given)"
        );
    }

    /// The real `poi_pptx2svg.pptx` deck's own `ppt/theme/theme1.xml`
    /// `a:clrScheme` values verbatim (accent2 = `C0504D`, lt1 = `sysClr
    /// window lastClr FFFFFF`) -- the exact base colors [`lift_fixture_slide`]'s
    /// two regression runs resolve against.
    fn fixture_theme_scheme() -> ColorScheme {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1F497D"/></a:dk2><a:lt2><a:srgbClr val="EEECE1"/></a:lt2><a:accent1><a:srgbClr val="4F81BD"/></a:accent1><a:accent2><a:srgbClr val="C0504D"/></a:accent2><a:accent3><a:srgbClr val="9BBB59"/></a:accent3><a:accent4><a:srgbClr val="8064A2"/></a:accent4><a:accent5><a:srgbClr val="4BACC6"/></a:accent5><a:accent6><a:srgbClr val="F79646"/></a:accent6><a:hlink><a:srgbClr val="0000FF"/></a:hlink><a:folHlink><a:srgbClr val="800080"/></a:folHlink></a:clrScheme></a:themeElements></a:theme>"#;
        let tree = RawTree::parse(xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        crate::theme::read_color_scheme(&tree).expect("clrScheme present")
    }

    /// A real, un-remapped `p:clrMap` -- every mapped position
    /// (`CLR_MAP_POSITIONS`) pointed at its own same-named
    /// [`ColorScheme`] slot (e.g. `accent2="accent2"`), the shape every
    /// real, unmodified `p:sldMaster`'s own `p:clrMap` takes.
    /// [`ClrMap::default`]'s all-absent slots instead model "no `p:clrMap`
    /// found at all" (an unresolvable slide->layout->master chain,
    /// [`crate::render::resolve_slide_scene_with_theme`]'s own
    /// `.unwrap_or_default()` gate) -- **not** what a real slide's own
    /// `clr_map` ever looks like, and using it here would fail these
    /// tests for a reason that has nothing to do with
    /// `resolve_run_color_full` itself: [`resolve_scheme_color_name`]'s
    /// own `CLR_MAP_POSITIONS`-vs-`SCHEME_SLOTS` dual membership (`"accent2"`
    /// is a name in *both* lists) means an absent-everywhere `ClrMap`
    /// makes a mapped-position name resolve to `None` even though the
    /// identically-named direct scheme slot the second `if` branch would
    /// have found does exist -- `"lt1"` (only ever a direct `SCHEME_SLOTS`
    /// name, never a `CLR_MAP_POSITIONS` one) has no such trap, which is
    /// exactly why the "POI"/lt1 regression test above didn't need this
    /// helper but the "brown"/accent2 one below does.
    fn fixture_clr_map() -> ClrMap {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:sldMaster>"#;
        let tree = RawTree::parse(xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        crate::theme::read_clr_map(&tree).expect("clrMap present")
    }

    #[test]
    fn resolve_run_color_full_applies_the_direct_runs_own_transform_chain() {
        // BUG 1 (`poi_pptx2svg.pptx` slide1's "brown" run): a direct
        // `a:rPr/a:solidFill`'s own `a:lumMod` transform-op child must be
        // applied, not silently dropped the way `resolve_run_color`'s own
        // narrower scope always did.
        let (raw_tree, tree) = lift_fixture_slide();
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let runs =
            resolve_slide_text_runs_with_chain(
                &tree,
                None,
                None,
                None,
                Some(&raw_tree),
                None,
                &clr_map,
                &scheme,
            );
        let brown = runs
            .iter()
            .find(|r| r.text == "brown")
            .expect("the brown run resolves");

        // The exact engine-computed answer, via the identical
        // `apply_color_transforms` call `resolve_run_color_full` itself
        // now wires in -- never a hand-derived approximation, so this
        // assertion can never drift from the pipeline's own math.
        let expected =
            apply_color_transforms((0xC0, 0x50, 0x4D), &[ColorTransformOp::LumMod(50_000)]);
        assert_eq!(
            brown.color, expected,
            "brown's own direct lumMod 50% transform chain must be applied"
        );
        assert_ne!(
            (brown.color.r, brown.color.g, brown.color.b),
            (0xC0, 0x50, 0x4D),
            "must not still be the untransformed raw accent2 base -- the bug this closes"
        );
    }

    #[test]
    fn resolve_run_color_full_falls_back_to_the_shapes_own_style_font_ref_color() {
        // BUG 2 (`poi_pptx2svg.pptx` slide1's "POI" run, inside "Oval 5"):
        // a colorless run (`<a:rPr lang="en-US" dirty="0" smtClean="0"/>`,
        // no `a:solidFill` at all) must fall back to its owning shape's
        // own `p:style/a:fontRef` color (`<a:schemeClr val="lt1"/>`, white
        // in this theme) rather than the hardcoded opaque-black terminal
        // default.
        let (raw_tree, tree) = lift_fixture_slide();
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let runs =
            resolve_slide_text_runs_with_chain(
                &tree,
                None,
                None,
                None,
                Some(&raw_tree),
                None,
                &clr_map,
                &scheme,
            );
        let poi = runs
            .iter()
            .find(|r| r.text == "POI")
            .expect("the POI run resolves");

        assert_eq!(
            poi.color,
            ResolvedColor {
                r: 0xFF,
                g: 0xFF,
                b: 0xFF,
                a: 255,
            },
            "a colorless run must fall back to its owning shape's own \
             p:style/a:fontRef color (lt1 = white here)"
        );
        assert_ne!(
            poi.color, DEFAULT_TEXT_COLOR,
            "must not fall all the way to the hardcoded opaque-black terminal \
             default when the owning shape's own style-ref resolves a color"
        );
    }

    #[test]
    fn resolve_run_color_full_degrades_to_base_color_only_when_slide_tree_is_none() {
        // A caller with no raw tree at hand (e.g. `resolve_slide_text_runs`,
        // the non-chain entry point) must still get the base color --
        // losing only the transform-chain refinement, never the color
        // itself. Same base-color scheme slot `resolve_run_color`'s own
        // tests already cover, reused here for the `_full` superset.
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let spec = ColorSpec {
            value: ColorValue::Scheme("accent2".to_string()),
            at: at(),
        };
        let bag = UnknownBag::default();
        let resolved =
            resolve_run_color_full(Some(&spec), None, &bag, &clr_map, &scheme).expect("resolves");
        assert_eq!(
            resolved,
            ResolvedColor {
                r: 0xC0,
                g: 0x50,
                b: 0x4D,
                a: 255,
            },
            "with no slide_tree, tier 1 must still resolve the untransformed base color"
        );
    }

    #[test]
    fn resolve_run_color_full_none_when_nothing_resolves_anywhere() {
        // Tier 3: no run color at all, AND the owning shape has no
        // `p:style` at all (empty bag) -- genuinely nothing to resolve;
        // callers substitute `DEFAULT_TEXT_COLOR` themselves, same
        // posture `resolve_run_color`'s own `_none_when_absent` test
        // already documents for the narrower function.
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let bag = UnknownBag::default();
        assert_eq!(
            resolve_run_color_full(None, None, &bag, &clr_map, &scheme),
            None
        );
    }

    // -- placeholder text-COLOR chain (resolve_slide_text_runs_with_chain's
    // -- new layout/master `a:lstStyle` tier, `placeholder_lst_style_color`) --

    fn shape_tree_of(shapes: Vec<ShapeNode>) -> ShapeTree {
        ShapeTree {
            shapes,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    /// The real `poi_themes.pptx` slide1 bug, reproduced as a minimal
    /// synthetic fixture: a `subTitle` placeholder run with no color of
    /// its own, and no `p:style` on its owning shape either, must
    /// inherit its matching **layout** placeholder's own `a:lstStyle`
    /// level-0 color -- the exact tier this run adds.
    #[test]
    fn resolve_slide_text_runs_with_chain_inherits_a_placeholder_color_from_the_layouts_own_lst_style(
    ) {
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "s#1",
            "subTitle",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "No subtitle",
                None,
            )])])),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "l#1",
            "subTitle",
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr algn="ctr"><a:defRPr><a:solidFill><a:schemeClr val="tx1"><a:tint val="75000"/></a:schemeClr></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            None,
            None,
            None,
            &clr_map,
            &scheme,
        );
        let expected =
            apply_color_transforms((0, 0, 0), &[ColorTransformOp::Tint(75_000)]);
        assert_eq!(runs[0].color, expected);
        assert_ne!(
            runs[0].color, DEFAULT_TEXT_COLOR,
            "must not fall all the way to opaque black when the layout's own \
             lstStyle resolves a color"
        );
    }

    /// The layout's own matching placeholder has an `a:lstStyle` with no
    /// entry at this run's own level (self-closing) -- "skip this level",
    /// falling through to the **master's** own matching placeholder
    /// instead, the identical "first explicit value along slide→layout→
    /// master wins" walk the geometry/fill/line categories already have.
    #[test]
    fn resolve_slide_text_runs_with_chain_falls_through_to_master_when_the_layout_placeholder_has_no_lst_style_entry(
    ) {
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "s#1",
            "subTitle",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "l#1",
            "subTitle",
            Some(text_body_with_lst_style(vec![], br#"<a:lstStyle/>"#)),
        )]);
        // "body" is type-equivalent to "subTitle" per LR-REQ-23 rule 3
        // (both idx-less here) -- the same equivalence class a real
        // subTitle-in-a-title-layout deck's own master placeholder is
        // typically authored under.
        let master_tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "m#1",
            "body",
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="445566"/></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            Some(&layout_tree),
            Some(&master_tree),
            None,
            None,
            None,
            &clr_map,
            &scheme,
        );
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0x44,
                g: 0x55,
                b: 0x66,
                a: 255,
            },
            "an empty layout-level lstStyle entry must fall through to the master's own"
        );
    }

    /// A run with its own direct color must never be overridden by the
    /// placeholder chain, even when the matching layout placeholder also
    /// has an `a:lstStyle` color of its own -- direct properties always
    /// win, unchanged precedence.
    #[test]
    fn resolve_slide_text_runs_with_chain_prefers_the_runs_own_direct_color_over_the_placeholder_chain(
    ) {
        let scheme = fixture_theme_scheme();
        let clr_map = fixture_clr_map();
        let own_color = ColorSpec {
            value: ColorValue::Scheme("accent2".to_string()),
            at: at(),
        };
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "s#1",
            "subTitle",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "X",
                Some(r_pr_with_sz_and_color(None, Some(own_color))),
            )])])),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "l#1",
            "subTitle",
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:schemeClr val="tx1"><a:tint val="75000"/></a:schemeClr></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            None,
            None,
            None,
            &clr_map,
            &scheme,
        );
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0xC0,
                g: 0x50,
                b: 0x4D,
                a: 255,
            },
            "the run's own direct accent2 color must win over the placeholder chain"
        );
    }

    /// A non-placeholder shape (`shape.ph == None`) must never consult the
    /// placeholder chain at all, even when a same-shaped layout/master
    /// entry happens to exist -- falls straight to the hardcoded terminal
    /// default, same as before this tier existed.
    #[test]
    fn resolve_slide_text_runs_with_chain_does_not_fabricate_a_color_for_a_non_placeholder_shape()
    {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = shape_tree_of(vec![shape_with_body(
            "s#1",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "l#1",
            "subTitle",
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="445566"/></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            None,
            None,
            None,
            &clr_map,
            &scheme,
        );
        assert_eq!(runs[0].color, DEFAULT_TEXT_COLOR);
    }

    /// The master `p:txStyles` chain's own COLOR tier -- reached only when
    /// neither the run's own two tiers nor the placeholder SHAPE's own
    /// `a:lstStyle` (at any level, `layout_tree`/`master_shape_tree` both
    /// `None` here) resolves anything, mirroring `Test_Examples/pptx/
    /// poi_2411-Performance_Up.pptx` slide13's own title run exactly: a
    /// title placeholder whose color only exists on the master's own
    /// `<p:txStyles><p:titleStyle>`.
    #[test]
    fn resolve_slide_text_runs_with_chain_falls_through_to_the_master_txstyles_color_tier_when_no_placeholder_shape_lst_style_resolves_anything(
    ) {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "s#1",
            "title",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Title", None,
            )])])),
        )]);
        let master_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree/></p:cSld><p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="276288"/></a:solidFill></a:defRPr></a:lvl1pPr></p:titleStyle></p:txStyles></p:sldMaster>"#;
        let master_tree =
            RawTree::parse(master_xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            Some(&master_tree),
            None,
            None,
            &clr_map,
            &scheme,
        );
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0x27,
                g: 0x62,
                b: 0x88,
                a: 255
            },
            "absent both the run's own color and any placeholder SHAPE's own \
             lstStyle, the master's own p:txStyles titleStyle color must \
             resolve: {:?}",
            runs[0]
        );
    }

    /// A non-placeholder shape must never consult the master `p:txStyles`
    /// tier either, same "never fabricate for a non-placeholder shape"
    /// posture [`resolve_slide_text_runs_with_chain_does_not_fabricate_a_
    /// color_for_a_non_placeholder_shape`] already proves for the
    /// placeholder-SHAPE `a:lstStyle` tier one level in.
    #[test]
    fn resolve_slide_text_runs_with_chain_does_not_fabricate_a_master_txstyles_color_for_a_non_placeholder_shape(
    ) {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = shape_tree_of(vec![shape_with_body(
            "s#1",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let master_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree/></p:cSld><p:txStyles><p:otherStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="445566"/></a:solidFill></a:defRPr></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>"#;
        let master_tree =
            RawTree::parse(master_xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            Some(&master_tree),
            None,
            None,
            &clr_map,
            &scheme,
        );
        assert_eq!(runs[0].color, DEFAULT_TEXT_COLOR);
    }

    /// The presentation-level `p:defaultTextStyle` color tier -- ECMA's
    /// actual terminal color fallback, consulted for EVERY shape, not just
    /// placeholders, unlike [`resolve_master_tx_style_color`]'s own
    /// `otherStyle` tier just above (which
    /// [`resolve_slide_text_runs_with_chain_does_not_fabricate_a_master_
    /// txstyles_color_for_a_non_placeholder_shape`] just above already
    /// pins as unreachable for this exact shape). Mirrors
    /// `resolve_slide_paragraph_aligns_with_chain_falls_through_to_the_
    /// default_text_style_algn_tier_for_a_non_placeholder_shape` one
    /// property category over.
    #[test]
    fn resolve_slide_text_runs_with_chain_falls_through_to_the_default_text_style_color_tier_for_a_non_placeholder_shape(
    ) {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = shape_tree_of(vec![shape_with_body(
            "s#1",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="778899"/></a:solidFill></a:defRPr></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            None,
            None,
            Some(&presentation),
            &clr_map,
            &scheme,
        );
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0x77,
                g: 0x88,
                b: 0x99,
                a: 255,
            },
            "a non-placeholder shape must still resolve the presentation's own \
             defaultTextStyle color, not fall all the way to the hardcoded \
             terminal default"
        );
    }

    /// `Test_Examples/pptx/lo_sd_tdf123684.pptx` slide1's own real
    /// `ppt/theme/theme1.xml` `a:clrScheme` ("Ion": `lt1` = `sysClr window
    /// lastClr FFFFFF`) and `ppt/slideMasters/slideMaster1.xml` `p:clrMap`
    /// (`bg1="dk1" tx1="lt1" ...`) verbatim -- the identical inverted
    /// mapping [`read_clr_map_reads_a_dark_slide_style_remapping`]
    /// (`xenon_core::theme`'s own test module) already covers in
    /// isolation, reused here end to end.
    fn lo_sd_tdf123684_scheme_and_clr_map() -> (ColorScheme, ClrMap) {
        let scheme_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Ion"><a:themeElements><a:clrScheme name="Ion"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1E5155"/></a:dk2><a:lt2><a:srgbClr val="EBEBEB"/></a:lt2><a:accent1><a:srgbClr val="B01513"/></a:accent1><a:accent2><a:srgbClr val="EA6312"/></a:accent2><a:accent3><a:srgbClr val="E6B729"/></a:accent3><a:accent4><a:srgbClr val="6AAC90"/></a:accent4><a:accent5><a:srgbClr val="54849A"/></a:accent5><a:accent6><a:srgbClr val="9E5E9B"/></a:accent6><a:hlink><a:srgbClr val="58C1BA"/></a:hlink><a:folHlink><a:srgbClr val="9DFFCB"/></a:folHlink></a:clrScheme></a:themeElements></a:theme>"#;
        let scheme_tree =
            RawTree::parse(scheme_xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let scheme = crate::theme::read_color_scheme(&scheme_tree).expect("clrScheme present");
        let clr_map_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:clrMap bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:sldMaster>"#;
        let clr_map_tree =
            RawTree::parse(clr_map_xml, &xenon_xml::guard::XmlLimits::default()).expect("parses");
        let clr_map = crate::theme::read_clr_map(&clr_map_tree).expect("clrMap present");
        (scheme, clr_map)
    }

    /// The real fixture, end to end: `Test_Examples/pptx/
    /// lo_sd_tdf123684.pptx` slide1's own non-placeholder "TextBox 3" (six
    /// bare `<a:rPr lang="en-US" .../>` runs, no color anywhere in their
    /// own chain). The deck's own master `p:otherStyle` names the same
    /// `tx1`/`sz="1800"` pair its `p:defaultTextStyle` does -- included
    /// here anyway, deliberately, so this test cannot pass by accident
    /// from that unreachable tier; see [`crate::theme::
    /// default_text_style_color`]'s own doc comment for the
    /// `poi_45541_Footer.pptx`-proven reason it truly is unreachable for a
    /// shape like this one. Only the presentation's own
    /// `p:defaultTextStyle`, resolved through this slide's own real,
    /// inverted `p:clrMap` (`bg1="dk1" tx1="lt1"`), names the real
    /// PowerPoint answer: white.
    #[test]
    fn resolve_slide_text_runs_with_chain_default_text_style_tier_matches_the_lo_sd_tdf123684_fixture(
    ) {
        let (scheme, clr_map) = lo_sd_tdf123684_scheme_and_clr_map();
        let master_tree = master_tree_with_tx_styles(
            r#"<p:txStyles><p:otherStyle><a:lvl1pPr marL="0" algn="l"><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:otherStyle></p:txStyles>"#,
        );
        let presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr marL="0" algn="l"><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let tree = shape_tree_of(vec![shape_with_body(
            "s#1",
            Some(text_body(vec![para_with_runs(vec![run_with("Test", None)])])),
        )]);
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            Some(&master_tree),
            None,
            Some(&presentation),
            &clr_map,
            &scheme,
        );
        assert_eq!(
            runs[0].color,
            ResolvedColor {
                r: 0xFF,
                g: 0xFF,
                b: 0xFF,
                a: 255,
            },
            "a non-placeholder TextBox with no color anywhere in its own chain \
             must resolve white via this deck's own tx1/inverted-clrMap \
             defaultTextStyle, not the hardcoded opaque-black terminal default"
        );
    }

    /// [`default_text_style_sz_centipt`]'s own non-placeholder-shape proof
    /// -- [`master_tx_style_sz_centipt`]'s own `otherStyle` tier names a
    /// deliberately DIFFERENT size (`sz="1400"`) than `p:defaultTextStyle`
    /// (`sz="2600"`) here, unlike `Test_Examples/pptx/
    /// lo_sd_tdf123684.pptx`'s own fixture (where the two coincide at
    /// `sz="1800"` -- see [`default_text_style_sz_centipt`]'s own doc
    /// comment) -- so this test alone proves the tier selection, not
    /// merely a value that happens to match either tier by coincidence.
    #[test]
    fn resolve_slide_text_runs_with_chain_falls_through_to_the_default_text_style_sz_tier_for_a_non_placeholder_shape(
    ) {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = shape_tree_of(vec![shape_with_body(
            "s#1",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let master_tree = master_tree_with_tx_styles(
            r#"<p:txStyles><p:otherStyle><a:lvl1pPr><a:defRPr sz="1400"/></a:lvl1pPr></p:otherStyle></p:txStyles>"#,
        );
        let presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="2600"/></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            None,
            None,
            Some(&master_tree),
            None,
            Some(&presentation),
            &clr_map,
            &scheme,
        );
        assert_eq!(
            runs[0].sz_centipt, 2600,
            "a non-placeholder shape must resolve the presentation's own \
             defaultTextStyle size (2600), not the unreachable master \
             otherStyle size (1400) nor the flat terminal default (1800)"
        );
    }

    /// **A non-placeholder shape's font chain reaches
    /// `p:defaultTextStyle`**, and a `p:style/a:fontRef` stops it there.
    ///
    /// `Test_Examples/pptx/poi_ArtisticEffectSample.pptx` is the fixture
    /// for the tier: its `p:defaultTextStyle` authors
    /// `<a:latin typeface="Arial"/>` while the theme names Calibri, and
    /// its body lives in a plain `TextBox` with no `p:style` at all.
    /// `Test_Examples/pptx/poi_customGeo.pptx` is the fixture for the
    /// gate: same shape of deck -- Arial in the presentation default,
    /// Calibri in the theme -- but its shapes carry
    /// `<a:fontRef idx="minor">`, and PowerPoint paints those in the
    /// theme's Calibri.
    #[test]
    fn a_plain_text_boxs_font_falls_through_to_the_presentation_default() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let _ = (&clr_map, &scheme);
        let presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"><a:latin typeface="Arial"/></a:defRPr></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let font_scheme = FontScheme {
            major_latin: Some("Calibri".to_string()),
            minor_latin: Some("Calibri".to_string()),
        };
        let body = text_body(vec![para_with_runs(vec![run_with("plain", None)])]);

        // No `p:style`, no placeholder: the presentation default wins
        // over the theme slot.
        let bare = shape_tree_of(vec![shape_with_body("t#1", Some(body.clone()))]);
        let styles = resolve_slide_run_styles_with_chain(
            &bare,
            None,
            None,
            None,
            Some(&presentation),
            &font_scheme,
        );
        assert_eq!(
            styles[0].typeface.as_deref(),
            Some("Arial"),
            "a plain text box takes p:defaultTextStyle's own font: {styles:?}"
        );

        // The same shape carrying `<a:fontRef idx="minor">` stops at the
        // theme slot instead -- the reference IS a font choice.
        let ShapeNode::Shape(mut styled) = shape_with_body("t#2", Some(body)) else {
            panic!("shape_with_body builds a Shape");
        };
        styled.unknown.push(
            Anchor::AtStart,
            br#"<p:style><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#
                .to_vec(),
        );
        let with_ref = shape_tree_of(vec![ShapeNode::Shape(styled)]);
        let styles = resolve_slide_run_styles_with_chain(
            &with_ref,
            None,
            None,
            None,
            Some(&presentation),
            &font_scheme,
        );
        assert_eq!(
            styles[0].typeface.as_deref(),
            Some("Calibri"),
            "an a:fontRef outranks the presentation default: {styles:?}"
        );
    }

    #[test]
    fn resolve_slide_run_styles_detects_a_bold_run() {
        let r_pr = r_pr_with_bold_italic(Some(true), None);
        let body = text_body(vec![para_with_runs(vec![run_with("Bold", Some(r_pr))])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 1);
        assert_eq!(styles[0].shape_id, ObjectId::from_key("a#1"));
        assert_eq!(styles[0].paragraph_index, 0);
        assert_eq!(styles[0].run_index, 0);
        assert!(styles[0].bold, "a:rPr@b=\"1\" must resolve to bold == true");
        assert!(!styles[0].italic, "no @i authored -> italic == false");
    }

    #[test]
    fn resolve_slide_run_styles_detects_an_italic_run() {
        let r_pr = r_pr_with_bold_italic(None, Some(true));
        let body = text_body(vec![para_with_runs(vec![run_with("Italic", Some(r_pr))])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 1);
        assert!(!styles[0].bold, "no @b authored -> bold == false");
        assert!(
            styles[0].italic,
            "a:rPr@i=\"1\" must resolve to italic == true"
        );
    }

    #[test]
    fn resolve_slide_run_styles_detects_both_bold_and_italic_together() {
        let r_pr = r_pr_with_bold_italic(Some(true), Some(true));
        let body = text_body(vec![para_with_runs(vec![run_with(
            "BoldItalic",
            Some(r_pr),
        )])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert!(styles[0].bold && styles[0].italic);
    }

    #[test]
    fn resolve_slide_run_styles_defaults_to_false_when_absent_or_explicitly_unset() {
        let no_r_pr = text_body(vec![para_with_runs(vec![run_with("Plain", None)])]);
        let explicit_false = text_body(vec![para_with_runs(vec![run_with(
            "Plain2",
            Some(r_pr_with_bold_italic(Some(false), Some(false))),
        )])]);
        let tree = ShapeTree {
            shapes: vec![
                shape_with_body("a#1", Some(no_r_pr)),
                shape_with_body("a#2", Some(explicit_false)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 2);
        for s in &styles {
            assert!(
                !s.bold && !s.italic,
                "no a:rPr at all, and an explicit b=\"0\"/i=\"0\", must both \
                 resolve to false, got {s:?}"
            );
        }
    }

    #[test]
    fn resolve_slide_run_styles_resolves_each_runs_own_bold_and_italic_not_the_first_runs() {
        let body = text_body(vec![para_with_runs(vec![
            run_with("A", Some(r_pr_with_bold_italic(Some(true), None))),
            run_with("B", Some(r_pr_with_bold_italic(Some(false), Some(true)))),
        ])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(
            styles.len(),
            2,
            "one style entry per run now, not one hoisted from the first"
        );
        assert_eq!(styles[0].run_index, 0);
        assert_eq!(styles[1].run_index, 1);
        assert!(styles[0].bold, "the first run's own bold == true");
        assert!(!styles[0].italic, "the first run's own italic == false");
        assert!(
            !styles[1].bold,
            "the second run's OWN bold (false), not the first run's true -- a \
             bug that hoists the first run's style onto every run would fail \
             this assertion"
        );
        assert!(
            styles[1].italic,
            "the second run's OWN italic (true), not the first run's false"
        );
    }

    #[test]
    fn resolve_slide_run_styles_keeps_the_true_paragraph_index_across_a_skipped_empty_paragraph() {
        let body = text_body(vec![
            para_with_runs(vec![run_with(
                "First",
                Some(r_pr_with_bold_italic(Some(true), None)),
            )]),
            para_with_runs(vec![]), // no runs -- contributes no entry
            para_with_runs(vec![run_with(
                "Third",
                Some(r_pr_with_bold_italic(None, Some(true))),
            )]),
        ]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 2);
        assert_eq!(styles[0].paragraph_index, 0);
        assert!(styles[0].bold);
        assert_eq!(
            styles[1].paragraph_index, 2,
            "the third paragraph keeps its own true document index (2), not \
             renumbered down to 1"
        );
        assert!(styles[1].italic);
    }

    #[test]
    fn resolve_slide_run_styles_descends_into_groups() {
        let body = text_body(vec![para_with_runs(vec![run_with(
            "nested",
            Some(r_pr_with_bold_italic(Some(true), None)),
        )])]);
        let group = ShapeNode::Group(xenon_model::tree::GroupShape {
            id: ObjectId::from_key("g#1"),
            cnvpr_id: 1,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        });
        let tree = ShapeTree {
            shapes: vec![group],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 1);
        assert_eq!(styles[0].shape_id, ObjectId::from_key("a#1"));
        assert!(styles[0].bold);
    }

    #[test]
    fn resolve_slide_run_styles_entries_line_up_with_resolve_slide_text_runs_entries() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![
            // Paragraph 0: two runs -- exercises run_index alignment, not
            // just paragraph_index alignment.
            para_with_runs(vec![
                run_with("First", Some(r_pr_with_bold_italic(Some(true), None))),
                run_with("Second", Some(r_pr_with_bold_italic(None, Some(true)))),
            ]),
            para_with_runs(vec![]), // skipped
            para_with_runs(vec![run_with(
                "Third",
                Some(r_pr_with_bold_italic(None, Some(true))),
            )]),
        ]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let text_runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(
            text_runs.len(),
            styles.len(),
            "both functions must contribute exactly one entry per (shape, \
             paragraph-with-a-run, run) triple over the same tree"
        );
        let text_triples: Vec<(ObjectId, u32, u32)> = text_runs
            .iter()
            .map(|r| (r.shape_id, r.paragraph_index, r.run_index))
            .collect();
        let style_triples: Vec<(ObjectId, u32, u32)> = styles
            .iter()
            .map(|s| (s.shape_id, s.paragraph_index, s.run_index))
            .collect();
        assert_eq!(
            text_triples, style_triples,
            "the (shape_id, paragraph_index, run_index) triples must match \
             exactly, in the same order, so a caller can zip/join the two by \
             position"
        );
    }

    fn r_pr_with_underline_strike_baseline(
        underline: Option<UnderlineKind>,
        strike: Option<StrikeKind>,
        baseline_pct1000: Option<i32>,
    ) -> RunProps {
        RunProps {
            sz_centipt: None,
            bold: None,
            italic: None,
            underline,
            strike,
            tracking_centipt: None,
            baseline_pct1000,
            caps: None,
            lang: None,
            alt_lang: None,
            latin: None,
            ea: None,
            cs: None,
            color: None,
            highlight: None,
            hlink_click: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    #[test]
    fn underline_decoration_maps_none_directly_and_double_directly() {
        assert_eq!(
            underline_decoration(UnderlineKind::None),
            TextDecoration::None
        );
        assert_eq!(
            underline_decoration(UnderlineKind::Double),
            TextDecoration::Double
        );
    }

    #[test]
    fn underline_decoration_collapses_every_other_named_value_to_single() {
        // App G: "17 ECMA styles collapse to {none, single, double}" --
        // every named value other than `none`/`dbl` must land on `Single`,
        // including `Words` (this engine does not distinguish "underline
        // words only" from a plain continuous underline -- a documented,
        // narrower scope, see `underline_decoration`'s own doc comment).
        let collapse_to_single = [
            UnderlineKind::Words,
            UnderlineKind::Single,
            UnderlineKind::Heavy,
            UnderlineKind::Dotted,
            UnderlineKind::DottedHeavy,
            UnderlineKind::Dash,
            UnderlineKind::DashHeavy,
            UnderlineKind::DashLong,
            UnderlineKind::DashLongHeavy,
            UnderlineKind::DotDash,
            UnderlineKind::DotDashHeavy,
            UnderlineKind::DotDotDash,
            UnderlineKind::DotDotDashHeavy,
            UnderlineKind::Wavy,
            UnderlineKind::WavyHeavy,
            UnderlineKind::WavyDouble,
        ];
        for kind in collapse_to_single {
            assert_eq!(
                underline_decoration(kind),
                TextDecoration::Single,
                "{kind:?} must collapse to TextDecoration::Single"
            );
        }
    }

    #[test]
    fn strike_decoration_maps_all_three_ecma_values_directly() {
        assert_eq!(
            strike_decoration(StrikeKind::NoStrike),
            TextDecoration::None
        );
        assert_eq!(
            strike_decoration(StrikeKind::SingleStrike),
            TextDecoration::Single
        );
        assert_eq!(
            strike_decoration(StrikeKind::DoubleStrike),
            TextDecoration::Double
        );
    }

    #[test]
    fn resolve_slide_run_styles_detects_underline_strike_and_baseline_shift() {
        let r_pr = r_pr_with_underline_strike_baseline(
            Some(UnderlineKind::Single),
            Some(StrikeKind::DoubleStrike),
            Some(-25_000),
        );
        let body = text_body(vec![para_with_runs(vec![run_with("Styled", Some(r_pr))])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 1);
        assert_eq!(
            styles[0].underline,
            TextDecoration::Single,
            "a:rPr@u=\"sng\" must resolve to TextDecoration::Single"
        );
        assert_eq!(
            styles[0].strike,
            TextDecoration::Double,
            "a:rPr@strike=\"dblStrike\" must resolve to TextDecoration::Double"
        );
        assert_eq!(
            styles[0].baseline_shift_pct1000, -25_000,
            "a:rPr@baseline=\"-25000\" must resolve verbatim"
        );
    }

    #[test]
    fn resolve_slide_run_styles_defaults_underline_strike_and_baseline_when_absent() {
        let body = text_body(vec![para_with_runs(vec![run_with("Plain", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 1);
        assert_eq!(styles[0].underline, TextDecoration::None);
        assert_eq!(styles[0].strike, TextDecoration::None);
        assert_eq!(styles[0].baseline_shift_pct1000, 0);
    }

    #[test]
    fn resolve_slide_run_styles_resolves_each_runs_own_underline_strike_and_baseline_not_the_first_runs(
    ) {
        let body = text_body(vec![para_with_runs(vec![
            run_with(
                "A",
                Some(r_pr_with_underline_strike_baseline(
                    Some(UnderlineKind::Single),
                    None,
                    Some(30_000),
                )),
            ),
            run_with(
                "B",
                Some(r_pr_with_underline_strike_baseline(
                    None,
                    Some(StrikeKind::SingleStrike),
                    Some(-25_000),
                )),
            ),
        ])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 2);
        assert_eq!(styles[0].underline, TextDecoration::Single);
        assert_eq!(
            styles[0].strike,
            TextDecoration::None,
            "the first run's own strike must stay None, not the second run's Single"
        );
        assert_eq!(styles[0].baseline_shift_pct1000, 30_000);
        assert_eq!(
            styles[1].underline,
            TextDecoration::None,
            "the second run's own underline must stay None, not the first run's Single"
        );
        assert_eq!(styles[1].strike, TextDecoration::Single);
        assert_eq!(styles[1].baseline_shift_pct1000, -25_000);
    }

    fn para_props_with_align(align: Option<AlignKind>) -> ParaProps {
        ParaProps {
            align,
            level: None,
            margin_l: None,
            margin_r: None,
            indent: None,
            rtl: None,
            def_tab_sz: None,
            line_spacing: None,
            space_before: None,
            space_after: None,
            bullet: None,
            bullet_size: None,
            bullet_font: None,
            bullet_clr: None,
            tab_lst: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn para_with_align(align: Option<AlignKind>, runs: Vec<Run>) -> Paragraph {
        Paragraph {
            props: Some(para_props_with_align(align)),
            runs,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    #[test]
    fn resolve_slide_paragraph_aligns_defaults_to_left_when_no_ppr_at_all() {
        let body = text_body(vec![para_with_runs(vec![run_with("Plain", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let aligns = resolve_slide_paragraph_aligns(&tree);
        assert_eq!(aligns.len(), 1);
        assert_eq!(aligns[0].align, AlignKind::Left);
    }

    #[test]
    fn resolve_slide_paragraph_aligns_defaults_to_left_when_ppr_present_but_algn_absent() {
        let body = text_body(vec![para_with_align(None, vec![run_with("Plain", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let aligns = resolve_slide_paragraph_aligns(&tree);
        assert_eq!(aligns.len(), 1);
        assert_eq!(
            aligns[0].align,
            AlignKind::Left,
            "an authored a:pPr with no @algn of its own must still collapse \
             to Left, not panic or leave the paragraph unresolved"
        );
    }

    #[test]
    fn resolve_slide_paragraph_aligns_resolves_center_and_right_verbatim() {
        let body = text_body(vec![
            para_with_align(Some(AlignKind::Center), vec![run_with("A", None)]),
            para_with_align(Some(AlignKind::Right), vec![run_with("B", None)]),
        ]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let aligns = resolve_slide_paragraph_aligns(&tree);
        assert_eq!(aligns.len(), 2);
        assert_eq!(aligns[0].paragraph_index, 0);
        assert_eq!(
            aligns[0].align,
            AlignKind::Center,
            "paragraph 0's own a:pPr@algn=\"ctr\" must resolve verbatim, not \
             the second paragraph's Right"
        );
        assert_eq!(aligns[1].paragraph_index, 1);
        assert_eq!(
            aligns[1].align,
            AlignKind::Right,
            "paragraph 1's own a:pPr@algn=\"r\" must resolve verbatim, not \
             the first paragraph's Center"
        );
    }

    #[test]
    fn resolve_slide_paragraph_aligns_gives_every_paragraph_an_entry_even_one_with_no_runs_at_all()
    {
        // Unlike `resolve_slide_text_runs` (which skips a run-less
        // paragraph entirely, see `resolve_slide_text_runs_skips_shapes_
        // with_no_txbody_or_empty_text`), alignment is a property of the
        // paragraph itself -- an empty paragraph still gets an entry here.
        let body = text_body(vec![
            para_with_align(Some(AlignKind::Right), vec![]),
            para_with_runs(vec![run_with("Second", None)]),
        ]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let aligns = resolve_slide_paragraph_aligns(&tree);
        assert_eq!(
            aligns.len(),
            2,
            "a run-less paragraph must still contribute its own entry: {aligns:?}"
        );
        assert_eq!(aligns[0].paragraph_index, 0);
        assert_eq!(aligns[0].align, AlignKind::Right);
        assert_eq!(aligns[1].paragraph_index, 1);
        assert_eq!(aligns[1].align, AlignKind::Left);
    }

    #[test]
    fn resolve_slide_paragraph_aligns_descends_into_groups() {
        let body = text_body(vec![para_with_align(
            Some(AlignKind::Center),
            vec![run_with("nested", None)],
        )]);
        let group = ShapeNode::Group(xenon_model::tree::GroupShape {
            id: ObjectId::from_key("g#1"),
            cnvpr_id: 1,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        });
        let tree = ShapeTree {
            shapes: vec![group],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let aligns = resolve_slide_paragraph_aligns(&tree);
        assert_eq!(aligns.len(), 1);
        assert_eq!(aligns[0].shape_id, ObjectId::from_key("a#1"));
        assert_eq!(aligns[0].align, AlignKind::Center);
    }

    #[test]
    fn resolve_slide_paragraph_aligns_skips_shapes_with_no_txbody() {
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert!(resolve_slide_paragraph_aligns(&tree).is_empty());
    }

    // -- resolve_slide_paragraph_aligns_with_chain (master p:txStyles algn
    // tier) --

    /// Wraps `tx_styles_xml` (a full `<p:txStyles>...</p:txStyles>` span)
    /// in a minimal, otherwise-empty `p:sldMaster` root -- same shape as
    /// `xenon_core::theme::tests::master_tree_with`, duplicated here (a
    /// module-private test helper, not the crate-internal-boundary
    /// tradeoff this file's own non-test helpers document elsewhere).
    fn master_tree_with_tx_styles(tx_styles_xml: &str) -> RawTree {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree/></p:cSld>{tx_styles_xml}</p:sldMaster>"#
        );
        RawTree::parse(xml.as_bytes(), &xenon_xml::guard::XmlLimits::default()).expect("parses")
    }

    /// The real fixture bug: `Test_Examples/pptx/poi_2411-Performance_Up.
    /// pptx` slide13's own title paragraph authors no `a:pPr` at all, yet
    /// the matching master `<p:titleStyle><a:lvl1pPr algn="ctr">` names
    /// real PowerPoint's own centered alignment.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_falls_through_to_the_master_txstyles_algn_tier_when_no_direct_algn(
    ) {
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#1",
            "title",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Title", None,
            )])])),
        )]);
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr/></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        let aligns =
            resolve_slide_paragraph_aligns_with_chain(&tree, None, None, Some(&master), None);
        assert_eq!(aligns.len(), 1);
        assert_eq!(aligns[0].align, AlignKind::Center);
    }

    /// A paragraph's own direct `a:pPr@algn` always wins, even when the
    /// master `p:txStyles` tier would resolve a different value -- the
    /// same "direct beats every inherited tier" precedence every other
    /// property category in this chain follows.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_prefers_the_paragraphs_own_direct_algn() {
        let body = text_body(vec![Paragraph {
            props: Some(para_props_with_align(Some(AlignKind::Right))),
            runs: vec![run_with("Title", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }]);
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#1",
            "title",
            Some(body),
        )]);
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr/></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        let aligns =
            resolve_slide_paragraph_aligns_with_chain(&tree, None, None, Some(&master), None);
        assert_eq!(aligns[0].align, AlignKind::Right);
    }

    /// `@rtl` resolves through the same tiers as the margins. The real
    /// fixture: `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx`'s master
    /// authors `<p:bodyStyle><a:lvl1pPr marL="365760" indent="-256032"
    /// algn="r" rtl="1">` and no slide, layout or placeholder says anything
    /// about direction, so every body paragraph is right-to-left only by
    /// inheritance. A paragraph's own direct `@rtl` still wins, a shape no
    /// tier reaches stays left-to-right, and the chain-less resolver reads
    /// the direct value alone.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_reads_rtl_from_the_master_body_style() {
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:bodyStyle><a:lvl1pPr marL="365760" indent="-256032" algn="r" rtl="1"><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
        );
        // Inherited from the master's body style, margins alongside it.
        let inherited = shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#1",
            "body",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let aligns =
            resolve_slide_paragraph_aligns_with_chain(&inherited, None, None, Some(&master), None);
        assert!(
            aligns[0].rtl,
            "the master's rtl=\"1\" reaches the paragraph"
        );
        assert_eq!(aligns[0].margin_l_emu, 365_760);
        assert_eq!(aligns[0].indent_emu, -256_032);
        assert_eq!(aligns[0].align, AlignKind::Right);

        // A direct `rtl="0"` beats the master.
        let mut props = para_props_with_align(None);
        props.rtl = Some(false);
        let direct = shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#2",
            "body",
            Some(text_body(vec![Paragraph {
                props: Some(props),
                runs: vec![run_with("X", None)],
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }])),
        )]);
        let aligns =
            resolve_slide_paragraph_aligns_with_chain(&direct, None, None, Some(&master), None);
        assert!(!aligns[0].rtl, "a paragraph's own rtl=\"0\" wins");

        // A shape that is not a placeholder never consults the master tier.
        let plain = shape_tree_of(vec![shape_with_body(
            "a#3",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let aligns =
            resolve_slide_paragraph_aligns_with_chain(&plain, None, None, Some(&master), None);
        assert!(!aligns[0].rtl);

        // The chain-less resolver sees the direct value and nothing else.
        let mut props = para_props_with_align(None);
        props.rtl = Some(true);
        let own = shape_tree_of(vec![shape_with_body(
            "a#4",
            Some(text_body(vec![Paragraph {
                props: Some(props),
                runs: vec![run_with("X", None)],
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }])),
        )]);
        assert!(resolve_slide_paragraph_aligns(&own)[0].rtl);
        assert!(!resolve_slide_paragraph_aligns(&inherited)[0].rtl);
    }

    /// A non-placeholder shape must never consult the master `p:txStyles`
    /// tier -- falls straight to the hardcoded `Left` default, same as
    /// before this tier existed.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_does_not_fabricate_for_a_non_placeholder_shape() {
        let tree = shape_tree_of(vec![shape_with_body(
            "a#1",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr/></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        let aligns =
            resolve_slide_paragraph_aligns_with_chain(&tree, None, None, Some(&master), None);
        assert_eq!(aligns[0].align, AlignKind::Left);
    }

    /// `master_tree: None` degrades to exactly [`resolve_slide_paragraph_
    /// aligns`]'s own pre-existing behavior.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_degrades_to_left_when_master_tree_is_none() {
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#1",
            "title",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Title", None,
            )])])),
        )]);
        let aligns = resolve_slide_paragraph_aligns_with_chain(&tree, None, None, None, None);
        assert_eq!(aligns[0].align, AlignKind::Left);
    }

    // -- resolve_slide_paragraph_aligns_with_chain (presentation-level
    // p:defaultTextStyle algn tier -- ECMA's actual terminal fallback,
    // ppt/presentation.xml's own `<p:defaultTextStyle>`, consulted for
    // EVERY shape, not just placeholders) --

    /// [`master_tree_with_tx_styles`]'s `p:presentation`/
    /// `p:defaultTextStyle` counterpart -- same minimal-wrapper shape, for
    /// this tier's own tests.
    /// The real gap: `Test_Examples/pptx/poi_60810.pptx` slide1 authors no
    /// `a:spcBef` on the slide OR its slideLayout4 -- the 20%
    /// inter-paragraph gap lives solely in `slideMaster1`'s
    /// `<p:bodyStyle><a:lvl1pPr><a:spcBef><a:spcPct val="20000"/>`.
    /// Pre-fix `resolve_slide_paragraph_spacing` took only a `ShapeTree`
    /// and so could never see it; every paragraph packed tight, drifting a
    /// measured 52px up by the slide's last line.
    #[test]
    fn resolve_slide_paragraph_spacing_reads_spc_bef_from_the_master_tx_styles_tier() {
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:spcBef><a:spcPct val="20000"/></a:spcBef></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
        );
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "body#1",
            "body",
            Some(1),
            Some(text_body(vec![para_with_runs(vec![run_with("Line", None)])])),
        )]);

        // Direct-only entry point: still blind to the master, unchanged.
        let direct = resolve_slide_paragraph_spacing(&tree);
        assert_eq!(
            direct[0].space_before, None,
            "the direct-only entry point must keep its old behaviour exactly"
        );

        let chained =
            resolve_slide_paragraph_spacing_with_chain(&tree, None, None, Some(&master), None);
        assert_eq!(
            chained[0].space_before,
            Some(PctOrPts::Pct(20_000)),
            "a:spcBef must resolve from the master p:txStyles bodyStyle tier"
        );
    }

    /// A paragraph's own authored `a:spcBef` still wins over every outer
    /// tier -- the chain must not invert closest-wins precedence.
    #[test]
    fn a_paragraphs_own_spc_bef_still_beats_the_master_tx_styles_tier() {
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:spcBef><a:spcPct val="20000"/></a:spcBef></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
        );
        let mut para = para_with_runs(vec![run_with("Line", None)]);
        para.props = Some(ParaProps {
            align: None,
            level: None,
            margin_l: None,
            margin_r: None,
            indent: None,
            rtl: None,
            def_tab_sz: None,
            line_spacing: None,
            space_before: Some(SpacingSpec {
                value: PctOrPts::Pts(600),
                at: at(),
            }),
            space_after: None,
            bullet: None,
            bullet_size: None,
            bullet_font: None,
            bullet_clr: None,
            tab_lst: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        });
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "body#2",
            "body",
            Some(1),
            Some(text_body(vec![para])),
        )]);
        let chained =
            resolve_slide_paragraph_spacing_with_chain(&tree, None, None, Some(&master), None);
        assert_eq!(
            chained[0].space_before,
            Some(PctOrPts::Pts(600)),
            "the paragraph's own a:spcBef wins over the master tier"
        );
    }

    /// `a:lnSpc` now consults the chain (unblocked by the `a:spcPct` base
    /// measurement -- see `spacing_to_emu`); `a:spcAft` still does not,
    /// for its own separate reason: it SUMS with `spcBef` between the
    /// same two paragraphs (`crate::render::build_glyph_runs`'s own
    /// `prev_space_after_emu`), so enabling both at once would make any
    /// resulting movement impossible to attribute to either. This test
    /// keeps that remaining narrowing a decision rather than an accident.
    #[test]
    fn ln_spc_consults_the_chain_but_spc_aft_deliberately_does_not() {
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcAft><a:spcPct val="35000"/></a:spcAft></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
        );
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "body#3",
            "body",
            Some(1),
            Some(text_body(vec![para_with_runs(vec![run_with("Line", None)])])),
        )]);
        let chained =
            resolve_slide_paragraph_spacing_with_chain(&tree, None, None, Some(&master), None);
        assert_eq!(
            chained[0].line_spacing,
            Some(PctOrPts::Pct(90_000)),
            "the stock Office-theme 90% bodyStyle lnSpc must reach the paragraph"
        );
        assert_eq!(
            chained[0].space_after, None,
            "spcAft must stay direct-only: it sums with spcBef, so chaining              both at once would make movement unattributable"
        );
        // And the direct-only entry point is unchanged by all of this.
        let direct = resolve_slide_paragraph_spacing(&tree);
        assert_eq!(direct[0].line_spacing, None);
        assert_eq!(direct[0].space_after, None);
    }


    /// The `a:spcPct` base question, settled by measurement (see
    /// [`spacing_to_emu`]'s own doc comment for both fixtures and their
    /// numbers): a percentage is of the **1.2em line height**, not the
    /// 1.0em font size. Reading it as 1.0em made every percentage-authored
    /// spacing ~17% too tight.
    #[test]
    fn spacing_to_emu_pct_is_a_fraction_of_the_line_height_not_the_font_size() {
        // poi_LIBRE_OFFICE-100610-0's own 24pt lnSpc spcPct=100000.
        let sz = 2400;
        assert_eq!(
            spacing_to_emu(PctOrPts::Pct(100_000), sz),
            365_760,
            "100% of 24pt must be the 1.2em line height (28.8pt), not 24pt"
        );
        assert_ne!(
            spacing_to_emu(PctOrPts::Pct(100_000), sz),
            304_800,
            "304800 EMU (= 1.0em) is the exact pre-fix wrong answer"
        );
        // poi_at.ecodesign...elektronik's own 24pt spcBef spcPct=50000.
        assert_eq!(spacing_to_emu(PctOrPts::Pct(50_000), sz), 182_880);
        // `Pts` is absolute and must be completely unaffected.
        assert_eq!(spacing_to_emu(PctOrPts::Pts(600), sz), 76_200);
        // Negative/zero clamp behaviour unchanged.
        assert_eq!(spacing_to_emu(PctOrPts::Pts(-500), sz), 0);
        assert_eq!(spacing_to_emu(PctOrPts::Pct(0), sz), 0);
    }

    /// The invariant that makes the whole model coherent: "100% line
    /// spacing" must mean exactly the same advance as authoring no
    /// `a:lnSpc` at all, since PowerPoint's 100% *is* single spacing.
    /// Pins the two functions together so neither can drift alone.
    #[test]
    fn spacing_to_emu_at_100_pct_equals_the_unauthored_default_line_pitch() {
        for sz in [800, 1200, 1400, 1600, 1800, 2400, 3200, 4400, 6000] {
            assert_eq!(
                spacing_to_emu(PctOrPts::Pct(100_000), sz),
                default_line_pitch_emu(sz),
                "100% lnSpc must equal the unauthored default pitch at sz={sz}"
            );
        }
    }

    fn presentation_tree_with_default_text_style(default_text_style_xml: &str) -> RawTree {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">{default_text_style_xml}</p:presentation>"#
        );
        RawTree::parse(xml.as_bytes(), &xenon_xml::guard::XmlLimits::default()).expect("parses")
    }

    /// A non-placeholder shape must never consult the master `p:txStyles`
    /// tier ([`resolve_slide_paragraph_aligns_with_chain_does_not_
    /// fabricate_for_a_non_placeholder_shape`] above already pins that),
    /// but it MUST consult `p:defaultTextStyle` -- the one tier in this
    /// chain that is not placeholder-gated at all.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_falls_through_to_the_default_text_style_algn_tier_for_a_non_placeholder_shape(
    ) {
        let tree = shape_tree_of(vec![shape_with_body(
            "a#1",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr algn="ctr"><a:defRPr/></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let aligns = resolve_slide_paragraph_aligns_with_chain(
            &tree,
            None,
            None,
            None,
            Some(&presentation),
        );
        assert_eq!(aligns[0].align, AlignKind::Center);
    }

    /// The real fixture: `Test_Examples/pptx/poi_45541_Footer.pptx`
    /// slide1's own non-placeholder "Rectangle 4"/"Text Box 8" text boxes
    /// (ids 584708/584712) author no `algn` anywhere in their own chain;
    /// both are `a:xfrm`-centered on the slide and real PowerPoint renders
    /// both centered. The deck's own master `p:otherStyle` says `algn="l"`
    /// (the tier a non-placeholder shape would fall to, were that tier
    /// ever reachable for one) -- included here, deliberately contrary, so
    /// this test cannot pass by accidentally reaching that tier instead.
    /// Only the presentation's own `p:defaultTextStyle` (`algn="ctr"` in
    /// the real file) names the real PowerPoint answer.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_default_text_style_tier_matches_the_poi_45541_footer_fixture(
    ) {
        let tree = shape_tree_of(vec![shape_with_body(
            "a#1",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Antonio Vives",
                None,
            )])])),
        )]);
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:otherStyle><a:lvl1pPr algn="l"><a:defRPr/></a:lvl1pPr></p:otherStyle></p:txStyles>"#,
        );
        let presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr algn="ctr"><a:defRPr/></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let aligns = resolve_slide_paragraph_aligns_with_chain(
            &tree,
            None,
            None,
            Some(&master),
            Some(&presentation),
        );
        assert_eq!(
            aligns[0].align,
            AlignKind::Center,
            "a non-placeholder shape must resolve the presentation's own \
             defaultTextStyle, not the unreachable master otherStyle"
        );
    }

    /// `p:defaultTextStyle` is the chain's terminal fallback -- it must
    /// sit BELOW the master `p:txStyles` tier, not above it, so a
    /// placeholder shape that already resolves through `p:txStyles` must
    /// never reach it.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_master_txstyles_tier_beats_the_default_text_style_tier(
    ) {
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#1",
            "title",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Title", None,
            )])])),
        )]);
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr algn="r"><a:defRPr/></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        let presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr algn="ctr"><a:defRPr/></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let aligns = resolve_slide_paragraph_aligns_with_chain(
            &tree,
            None,
            None,
            Some(&master),
            Some(&presentation),
        );
        assert_eq!(aligns[0].align, AlignKind::Right);
    }

    /// The `kern` size of a run with none authored in text that is not a placeholder (a text box, a table cell): the default text style's own,
    /// none where that style defines the level and names no `kern`, PowerPoint's 12 pt where it defines no such style or there is no
    /// presentation part.
    #[test]
    fn the_default_text_kern_is_the_default_text_styles_else_none_else_twelve_points() {
        let with = |xml: &str| {
            let presentation = presentation_tree_with_default_text_style(xml);
            default_text_kern_centipt(Some(&presentation), 0)
        };
        assert_eq!(
            with(
                r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr kern="1400"/></a:lvl1pPr></p:defaultTextStyle>"#
            ),
            1400
        );
        assert_eq!(
            with(
                r#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:defaultTextStyle>"#
            ),
            0,
            "the style defines the level and says nothing about kern: none"
        );
        assert_eq!(
            with(
                r#"<p:defaultTextStyle><a:lvl2pPr><a:defRPr kern="1200"/></a:lvl2pPr></p:defaultTextStyle>"#
            ),
            1200,
            "no level-1 entry at all: PowerPoint's own default"
        );
        assert_eq!(default_text_kern_centipt(None, 0), 1200);
    }

    /// `Test_Examples/pptx/poi_aascu.org_hbcu_leadershipsummit_cooper_.pptx` slides 13-16: a title placeholder whose paragraphs are `lvl="1"`,
    /// centred by the master's `p:titleStyle` (whose `lvl2pPr` authors no `marL`), under a presentation whose `p:defaultTextStyle` `lvl2pPr` says
    /// `marL="457200"`. PowerPoint centres every line of such a title on the shape's centre (the export's three lines sit at 585, 585 and 587.5 px
    /// against the shape's 587.7); the engine took the default text style's 48 px margin and sat 24 px to the right on all four slides. A
    /// placeholder's margins end at the master's text style -- the default text style is a non-placeholder's, as it already is for `@b`, `@i` and
    /// `@kern`.
    #[test]
    fn a_placeholders_margins_do_not_fall_through_to_the_presentations_default_text_style() {
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr/></a:lvl1pPr><a:lvl2pPr algn="ctr"><a:defRPr/></a:lvl2pPr></p:titleStyle></p:txStyles>"#,
        );
        let presentation = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl2pPr marL="457200" indent="-114300" algn="l"><a:defRPr/></a:lvl2pPr></p:defaultTextStyle>"#,
        );
        let level_one_paragraph = || {
            let mut props = para_props_with_align(None);
            props.level = Some(1);
            text_body(vec![Paragraph {
                props: Some(props),
                runs: vec![run_with("X", None)],
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }])
        };
        let title = shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#1",
            "title",
            Some(level_one_paragraph()),
        )]);
        let aligns = resolve_slide_paragraph_aligns_with_chain(
            &title,
            None,
            None,
            Some(&master),
            Some(&presentation),
        );
        assert_eq!(aligns[0].align, AlignKind::Center);
        assert_eq!(
            (aligns[0].margin_l_emu, aligns[0].indent_emu),
            (0, 0),
            "a placeholder's margin chain ends at the master's title style"
        );

        // A text box is not a placeholder: it takes the default text style's level-2 margin and hanging indent.
        let plain = shape_tree_of(vec![shape_with_body("a#2", Some(level_one_paragraph()))]);
        let aligns = resolve_slide_paragraph_aligns_with_chain(
            &plain,
            None,
            None,
            Some(&master),
            Some(&presentation),
        );
        assert_eq!(
            (aligns[0].margin_l_emu, aligns[0].indent_emu),
            (457_200, -114_300)
        );
    }

    /// **With no `p:defaultTextStyle` at all, PowerPoint indents a text box's paragraph by 457200 EMU (36 pt) a level**; with one that does not define
    /// the level, by nothing. Read from PowerPoint's own layout (`Lines(i).BoundLeft`, `tools/ppt-calibration/gen_level_decks.py`, a LibreOffice-style
    /// package: plain `CustomShape` text boxes, zero insets, Arial 18 pt): levels 0..8 start at 39.69 + 36 k pt with no bullet, with a bullet (text after
    /// the mark) and with `buNone`; a style defining only `lvl1pPr` leaves levels 1..8 at 39.69, and `lvl2pPr marL="100000"` moves level 1 by exactly
    /// that. `poi_ececapstonespring2012.pptx` slides 3-13 and 16 are the corpus's (21 paragraphs): their sub-points stood 36 pt left of the export's.
    #[test]
    fn a_text_box_indents_each_level_36_pt_when_the_deck_has_no_default_text_style() {
        let paragraph = |level: u8, margin_l: Option<i64>| {
            let mut props = para_props_with_align(None);
            props.level = Some(level);
            props.margin_l = margin_l;
            text_body(vec![Paragraph {
                props: Some(props),
                runs: vec![run_with("X", None)],
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }])
        };
        let margin =
            |level: u8, margin_l: Option<i64>, ph: bool, presentation: Option<&RawTree>| {
                let tree = if ph {
                    shape_tree_of(vec![shape_with_body_and_ph_type(
                        "a#1",
                        "body",
                        Some(paragraph(level, margin_l)),
                    )])
                } else {
                    shape_tree_of(vec![shape_with_body(
                        "a#1",
                        Some(paragraph(level, margin_l)),
                    )])
                };
                resolve_slide_paragraph_aligns_with_chain(&tree, None, None, None, presentation)[0]
                    .margin_l_emu
            };
        let none = presentation_tree_with_default_text_style("");
        for level in 0..=8u8 {
            assert_eq!(
                margin(level, None, false, Some(&none)),
                457_200 * i64::from(level),
                "level {level} of a text box in a deck with no default text style"
            );
        }
        // an authored margin wins, and a placeholder does not take the text box's built-in
        assert_eq!(margin(1, Some(100_000), false, Some(&none)), 100_000);
        assert_eq!(margin(1, None, true, Some(&none)), 0);
        // no presentation part to read: nothing is assumed
        assert_eq!(margin(1, None, false, None), 0);
        // a default text style that exists decides for itself: an undefined level has no margin
        let lvl1_only = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl1pPr marL="0"><a:defRPr/></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        assert_eq!(margin(1, None, false, Some(&lvl1_only)), 0);
        assert_eq!(margin(4, None, false, Some(&lvl1_only)), 0);
        let lvl2_100k = presentation_tree_with_default_text_style(
            r#"<p:defaultTextStyle><a:lvl2pPr marL="100000"><a:defRPr/></a:lvl2pPr></p:defaultTextStyle>"#,
        );
        assert_eq!(margin(1, None, false, Some(&lvl2_100k)), 100_000);
        assert_eq!(margin(2, None, false, Some(&lvl2_100k)), 0);
    }

    // -- the placeholder-`a:lstStyle` alignment/size/bullet/anchor tiers
    // (the `poi_bug58144-headers-footers-2007.pptx` slide1 fixture bugs --
    // each `_with_chain` doc comment has the measured pixel evidence) --

    /// [`shape_with_body_and_ph_type`]'s sibling with an explicit
    /// `p:ph@idx` too -- the fixture's own footer placeholder authors
    /// `type="ftr" idx="11"` against a master whose matching `ftr` has
    /// `idx="3"`, so its chain hop is LR-REQ-23's *type-equivalence
    /// fallback*, not an idx match; these tests pin that exact shape.
    fn shape_with_body_and_ph(
        id_key: &str,
        ph_type: &str,
        idx: Option<u32>,
        body: Option<TextBody>,
    ) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: Some(PhRef {
                ph_type: Some(ph_type.to_string()),
                idx,
            }),
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            body,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    /// The fixture's own subtitle bug, minimally: centered alignment
    /// authored ONLY on the slideLayout placeholder's own `a:lstStyle`
    /// (`<a:lvl1pPr ... algn="ctr">`), with the master `p:txStyles` tier
    /// deliberately answering something else (`algn="r"`) to pin that the
    /// closer placeholder tier wins, not just that *some* tier resolves.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_inherits_the_layout_placeholders_own_lst_style_algn(
    ) {
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "subTitle",
            Some(1),
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Subtitle", None,
            )])])),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "subTitle",
            Some(1),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr marL="0" indent="0" algn="ctr"><a:buNone/><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:bodyStyle><a:lvl1pPr algn="r"><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
        );
        let aligns = resolve_slide_paragraph_aligns_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            Some(&master),
            None,
        );
        assert_eq!(
            aligns[0].align,
            AlignKind::Center,
            "the layout placeholder's own lstStyle algn must beat the \
             master p:txStyles tier"
        );
    }

    /// The fixture's own footer bug, alignment half: the layout `ftr`'s
    /// real-but-alignment-silent `<a:lvl1pPr><a:defRPr/></a:lvl1pPr>` must
    /// fall THROUGH to the master `ftr` placeholder's own `algn="ctr"`
    /// (attribute-level fallthrough), which in turn must beat the
    /// `p:txStyles` `otherStyle` tier's own contrary `algn="l"`.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_falls_through_an_algn_silent_layout_level_to_the_masters_own(
    ) {
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "ftr",
            Some(11),
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Slide footer",
                None,
            )])])),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "ftr",
            Some(11),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let master_shapes = shape_tree_of(vec![shape_with_body_and_ph(
            "m#1",
            "ftr",
            Some(3),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr algn="ctr" fontAlgn="auto"><a:defRPr sz="1200"/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:otherStyle><a:lvl1pPr algn="l"><a:defRPr sz="1800"/></a:lvl1pPr></p:otherStyle></p:txStyles>"#,
        );
        let aligns = resolve_slide_paragraph_aligns_with_chain(
            &tree,
            Some(&layout_tree),
            Some(&master_shapes),
            Some(&master),
            None,
        );
        assert_eq!(
            aligns[0].align,
            AlignKind::Center,
            "an algn-silent layout level entry must not stop the walk, and \
             the master placeholder's own algn must beat otherStyle's"
        );
    }

    /// The shape's OWN `p:txBody/a:lstStyle` sits above the placeholder
    /// chain -- closest wins, same precedence as every other tier pair.
    #[test]
    fn resolve_slide_paragraph_aligns_with_chain_prefers_the_shapes_own_lst_style_over_the_chain() {
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "subTitle",
            Some(1),
            Some(text_body_with_lst_style(
                vec![para_with_runs(vec![run_with("X", None)])],
                br#"<a:lstStyle><a:lvl1pPr algn="r"><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "subTitle",
            Some(1),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr algn="ctr"><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let aligns = resolve_slide_paragraph_aligns_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            None,
            None,
        );
        assert_eq!(aligns[0].align, AlignKind::Right);
    }

    /// The fixture's own footer bug, size half: the master `ftr`
    /// placeholder's own `a:lstStyle` `defRPr sz="1200"` (reached through
    /// the size-silent layout level, type-equivalence hop `idx 11 -> idx
    /// 3`) must beat the master `p:txStyles` `otherStyle` tier's own
    /// `sz="1800"` -- the exact 18pt-instead-of-12pt bug the fixture
    /// measured.
    #[test]
    fn resolve_slide_text_runs_with_chain_prefers_the_master_placeholders_lst_style_sz_over_tx_styles(
    ) {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "ftr",
            Some(11),
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Slide footer",
                None,
            )])])),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "ftr",
            Some(11),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let master_shapes = shape_tree_of(vec![shape_with_body_and_ph(
            "m#1",
            "ftr",
            Some(3),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="1200"/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:otherStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:otherStyle></p:txStyles>"#,
        );
        let runs = resolve_slide_text_runs_with_chain(
            &tree,
            Some(&layout_tree),
            Some(&master_shapes),
            Some(&master),
            None,
            None,
            &clr_map,
            &scheme,
        );
        assert_eq!(
            runs[0].sz_centipt, 1200,
            "the master placeholder's own lstStyle defRPr@sz must beat the \
             p:txStyles otherStyle tier's 1800"
        );
    }

    /// The fixture's own subtitle-bullet regression: the slideLayout's
    /// explicit `<a:buNone/>` must beat the master `p:txStyles`
    /// `bodyStyle` tier's own `buChar` -- with only the `p:txStyles` tier
    /// in the chain, that master bullet leaked through and painted a
    /// spurious glyph real PowerPoint never paints.
    #[test]
    fn resolve_slide_paragraph_bullets_with_chain_a_layout_bu_none_beats_the_master_tx_styles_bu_char(
    ) {
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "subTitle",
            Some(1),
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Has some text",
                None,
            )])])),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "subTitle",
            Some(1),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr marL="0" indent="0" algn="ctr"><a:buNone/><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let master = master_tree_with_tx_styles(
            "<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buFont typeface=\"Arial\"/><a:buChar char=\"\u{2022}\"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>",
        );
        let bullets = resolve_slide_paragraph_bullets_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            Some(&master),
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(
            bullets[0].kind,
            Some(BulletKind::None),
            "the layout's own explicit buNone must stop the chain before \
             the master p:txStyles bodyStyle buChar"
        );
    }

    /// **`a:buClr` resolves through the placeholder chain even when the
    /// paragraph authors its own bullet KIND directly.**
    ///
    /// The real fixture: `Test_Examples/pptx/poi_customGeo.pptx` slide22's
    /// body placeholder authors `<a:buAutoNum type="arabicPeriod"
    /// startAt="6"/>` on every paragraph and no colour anywhere, while its
    /// `slideLayout14`'s matching placeholder authors
    /// `<a:lstStyle><a:lvl1pPr><a:buClr><a:schemeClr val="accent4"/>`.
    /// The real PowerPoint export paints those markers in that theme's
    /// `accent4` (`8064A2`, measured as ink RGB(128,100,162)) against
    /// black body text. Short-circuiting the colour walk on "this
    /// paragraph authored its own kind" -- which is what the kind/font
    /// pair does -- would miss it, so the colour tier is walked
    /// unconditionally.
    #[test]
    fn resolve_slide_paragraph_bullets_with_chain_takes_bu_clr_from_the_layout_under_a_direct_bullet(
    ) {
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "body",
            Some(1),
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Numbered text",
                None,
            )])])),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "body",
            Some(1),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr><a:buClr><a:srgbClr val="8064A2"/></a:buClr><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let bullets = resolve_slide_paragraph_bullets_with_chain(
            &tree,
            Some(&layout_tree),
            None,
            None,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(
            bullets[0].color,
            Some(ResolvedColor {
                r: 0x80,
                g: 0x64,
                b: 0xA2,
                a: 255,
            }),
            "the layout's own a:lstStyle buClr must reach a paragraph that \
             authors no colour of its own: {:?}",
            bullets[0]
        );
    }

    /// No `a:buClr` anywhere resolves to `None` — "inherit this
    /// paragraph's own first run's colour", never a fabricated one.
    ///
    /// `Test_Examples/pptx/poi_alterman_security.pptx` slide9 is the
    /// export that measures the rule this `None` stands for: it authors no
    /// `a:buClr` in any tier, and PowerPoint paints its first marker blue
    /// and its second red, each matching its own paragraph's own run.
    #[test]
    fn resolve_slide_paragraph_bullets_with_chain_leaves_bu_clr_none_when_no_tier_authors_one() {
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "body",
            Some(1),
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Numbered text",
                None,
            )])])),
        )]);
        let bullets = resolve_slide_paragraph_bullets_with_chain(
            &tree,
            None,
            None,
            None,
            &ClrMap::default(),
            &ColorScheme::default(),
        );
        assert_eq!(bullets[0].color, None, "{:?}", bullets[0]);
    }

    /// The fixture's own title-anchor bug, resolution half: the shape's
    /// own and the layout's own `a:bodyPr` both exist but author no
    /// `@anchor` (attribute-level fallthrough at both levels), so the
    /// master title placeholder's own `anchor="ctr"` -- reached through
    /// `ctrTitle`/`title` type-equivalence -- must resolve.
    #[test]
    fn resolve_slide_text_insets_with_chain_inherits_the_masters_placeholder_anchor_through_an_anchor_silent_layout(
    ) {
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "ctrTitle",
            None,
            Some(text_body_with_body_pr(
                vec![para_with_runs(vec![run_with("Test file", None)])],
                Some(body_pr_with_autofit(None)),
            )),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "ctrTitle",
            None,
            Some(text_body_with_body_pr(vec![], Some(body_pr_with_autofit(None)))),
        )]);
        let mut master_body_pr = body_pr_with_autofit(None);
        master_body_pr.anchor = Some(AnchorKind::Center);
        let master_shapes = shape_tree_of(vec![shape_with_body_and_ph(
            "m#1",
            "title",
            None,
            Some(text_body_with_body_pr(vec![], Some(master_body_pr))),
        )]);
        let insets = resolve_slide_text_insets_with_chain(
            &tree,
            Some(&layout_tree),
            Some(&master_shapes),
        );
        assert_eq!(insets.len(), 1);
        assert_eq!(
            insets[0].1.anchor,
            AnchorKind::Center,
            "an anchor-silent own/layout a:bodyPr must fall through to the \
             master placeholder's own anchor=\"ctr\""
        );
    }

    /// **The four insets resolve on the placeholder chain**, exactly as
    /// `@anchor` does, and a tier's own zero is a real zero.
    ///
    /// `Test_Examples/pptx/poi_KEY02.pptx` is the measured case: its
    /// master's title placeholder authors `lIns="0" tIns="0" rIns="0"
    /// bIns="0"`, its layout's `ctrTitle` an `a:bodyPr` carrying only
    /// `<a:noAutofit/>`, and its slide a bare `<a:bodyPr/>`. Reading the
    /// shape's own `a:bodyPr` alone turned "the master set zero and
    /// nobody overrode it" into "nobody set it, so use 91440", and
    /// PowerPoint's own export starts that title's ink 10px -- one
    /// `DEFAULT_INSET_L_EMU` -- left of where this engine started it.
    #[test]
    fn resolve_slide_text_insets_with_chain_inherits_the_masters_placeholder_insets() {
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "ctrTitle",
            None,
            Some(text_body_with_body_pr(
                vec![para_with_runs(vec![run_with("Test file", None)])],
                Some(body_pr_with_autofit(None)),
            )),
        )]);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "ctrTitle",
            None,
            Some(text_body_with_body_pr(vec![], Some(body_pr_with_autofit(None)))),
        )]);
        let mut master_body_pr = body_pr_with_autofit(None);
        master_body_pr.inset_l = Some(0);
        master_body_pr.inset_t = Some(0);
        master_body_pr.inset_r = Some(0);
        master_body_pr.inset_b = Some(0);
        let master_shapes = shape_tree_of(vec![shape_with_body_and_ph(
            "m#1",
            "title",
            None,
            Some(text_body_with_body_pr(vec![], Some(master_body_pr))),
        )]);
        let insets = resolve_slide_text_insets_with_chain(
            &tree,
            Some(&layout_tree),
            Some(&master_shapes),
        );
        assert_eq!(insets.len(), 1);
        assert_eq!(
            (insets[0].1.l, insets[0].1.t, insets[0].1.r, insets[0].1.b),
            (0, 0, 0, 0),
            "an inset-silent own/layout a:bodyPr must fall through to the \
             master placeholder's own zeros, not to the ECMA defaults"
        );
    }

    /// Direct authoring wins over the chain, per side independently: a
    /// shape that authors only `@lIns` keeps its own left margin and
    /// still inherits the other three.
    #[test]
    fn resolve_slide_text_insets_prefers_the_shapes_own_inset_over_the_chain() {
        let mut own_body_pr = body_pr_with_autofit(None);
        own_body_pr.inset_l = Some(182_880);
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "ctrTitle",
            None,
            Some(text_body_with_body_pr(
                vec![para_with_runs(vec![run_with("X", None)])],
                Some(own_body_pr),
            )),
        )]);
        let mut master_body_pr = body_pr_with_autofit(None);
        master_body_pr.inset_l = Some(0);
        master_body_pr.inset_r = Some(0);
        let master_shapes = shape_tree_of(vec![shape_with_body_and_ph(
            "m#1",
            "title",
            None,
            Some(text_body_with_body_pr(vec![], Some(master_body_pr))),
        )]);
        let insets = resolve_slide_text_insets_with_chain(&tree, None, Some(&master_shapes));
        assert_eq!(insets[0].1.l, 182_880, "the shape's own @lIns wins");
        assert_eq!(insets[0].1.r, 0, "and the master's own @rIns still reaches it");
        assert_eq!(
            insets[0].1.t, DEFAULT_INSET_T_EMU,
            "a side no tier authors is still ECMA's default"
        );
    }

    /// The layout is the nearer tier and outranks the master, side by
    /// side -- the same ordering `resolve_placeholder_property` gives
    /// `@anchor`.
    #[test]
    fn resolve_slide_text_insets_takes_the_layouts_inset_over_the_masters() {
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "ctrTitle",
            None,
            Some(text_body_with_body_pr(
                vec![para_with_runs(vec![run_with("X", None)])],
                Some(body_pr_with_autofit(None)),
            )),
        )]);
        let mut layout_body_pr = body_pr_with_autofit(None);
        layout_body_pr.inset_l = Some(45_720);
        let layout_tree = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "ctrTitle",
            None,
            Some(text_body_with_body_pr(vec![], Some(layout_body_pr))),
        )]);
        let mut master_body_pr = body_pr_with_autofit(None);
        master_body_pr.inset_l = Some(0);
        master_body_pr.inset_t = Some(0);
        let master_shapes = shape_tree_of(vec![shape_with_body_and_ph(
            "m#1",
            "title",
            None,
            Some(text_body_with_body_pr(vec![], Some(master_body_pr))),
        )]);
        let insets = resolve_slide_text_insets_with_chain(
            &tree,
            Some(&layout_tree),
            Some(&master_shapes),
        );
        assert_eq!(insets[0].1.l, 45_720, "the layout is the nearer tier");
        assert_eq!(
            insets[0].1.t, 0,
            "a side the layout is silent about still reaches the master"
        );
    }

    /// The shape's own authored `@anchor` always wins over the chain --
    /// and the chain-less wrapper keeps resolving it too.
    #[test]
    fn resolve_slide_text_insets_prefers_the_shapes_own_anchor_over_the_chain() {
        let mut own_body_pr = body_pr_with_autofit(None);
        own_body_pr.anchor = Some(AnchorKind::Bottom);
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "ctrTitle",
            None,
            Some(text_body_with_body_pr(
                vec![para_with_runs(vec![run_with("X", None)])],
                Some(own_body_pr),
            )),
        )]);
        let mut master_body_pr = body_pr_with_autofit(None);
        master_body_pr.anchor = Some(AnchorKind::Center);
        let master_shapes = shape_tree_of(vec![shape_with_body_and_ph(
            "m#1",
            "title",
            None,
            Some(text_body_with_body_pr(vec![], Some(master_body_pr))),
        )]);
        let chained =
            resolve_slide_text_insets_with_chain(&tree, None, Some(&master_shapes));
        assert_eq!(chained[0].1.anchor, AnchorKind::Bottom);
        let direct = resolve_slide_text_insets(&tree);
        assert_eq!(
            direct[0].1.anchor,
            AnchorKind::Bottom,
            "the chain-less wrapper must still resolve the shape's own \
             direct @anchor"
        );
    }

    // -- ResolvedParagraphBullet (Char-bullet resolution, AutoNum/None left
    // unpainted -- see that type's own doc comment for the exact scope) --

    fn para_props_with_bullet(
        bullet: Option<Bullet>,
        bullet_size: Option<BulletSize>,
        bullet_font: Option<BulletFont>,
    ) -> ParaProps {
        ParaProps {
            bullet,
            bullet_size,
            bullet_font,
            ..para_props_with_align(None)
        }
    }

    fn char_bullet(glyph: &str) -> Bullet {
        Bullet {
            kind: BulletKind::Char(glyph.to_string()),
            unknown_attrs: vec![],
            at: at(),
        }
    }

    #[test]
    fn resolve_slide_paragraph_bullets_resolves_a_char_bullet_verbatim() {
        let props = para_props_with_bullet(Some(char_bullet("\u{2726}")), None, None);
        let body = text_body(vec![Paragraph {
            props: Some(props),
            runs: vec![run_with("Starred", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let bullets = resolve_slide_paragraph_bullets(&tree);
        assert_eq!(bullets.len(), 1);
        assert_eq!(bullets[0].shape_id, ObjectId::from_key("a#1"));
        assert_eq!(bullets[0].paragraph_index, 0);
        assert_eq!(
            bullets[0].kind,
            Some(BulletKind::Char("\u{2726}".to_string()))
        );
        assert_eq!(bullets[0].size, None);
        assert_eq!(bullets[0].font_typeface, None);
    }

    #[test]
    fn resolve_slide_paragraph_bullets_resolves_bullet_size_and_font_when_authored() {
        let props = para_props_with_bullet(
            Some(char_bullet("*")),
            Some(BulletSize {
                value: PctOrPts::Pct(75_000),
                at: at(),
            }),
            Some(BulletFont {
                typeface: "Wingdings".to_string(),
                unknown_attrs: vec![],
                at: at(),
            }),
        );
        let body = text_body(vec![Paragraph {
            props: Some(props),
            runs: vec![run_with("Item", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let bullets = resolve_slide_paragraph_bullets(&tree);
        assert_eq!(bullets.len(), 1);
        assert_eq!(bullets[0].size, Some(PctOrPts::Pct(75_000)));
        assert_eq!(bullets[0].font_typeface, Some("Wingdings".to_string()));
    }

    #[test]
    fn resolve_slide_paragraph_bullets_resolves_none_for_an_authored_a_bu_none() {
        let props = para_props_with_bullet(
            Some(Bullet {
                kind: BulletKind::None,
                unknown_attrs: vec![],
                at: at(),
            }),
            None,
            None,
        );
        let body = text_body(vec![Paragraph {
            props: Some(props),
            runs: vec![run_with("Unbulleted", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let bullets = resolve_slide_paragraph_bullets(&tree);
        assert_eq!(bullets.len(), 1);
        assert_eq!(bullets[0].kind, Some(BulletKind::None));
    }

    #[test]
    fn resolve_slide_paragraph_bullets_resolves_kind_none_when_no_ppr_at_all() {
        let body = text_body(vec![para_with_runs(vec![run_with("Plain", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let bullets = resolve_slide_paragraph_bullets(&tree);
        assert_eq!(bullets.len(), 1);
        assert_eq!(bullets[0].kind, None);
    }

    #[test]
    fn resolve_slide_paragraph_bullets_gives_every_paragraph_an_entry_even_one_with_no_runs_at_all()
    {
        let body = text_body(vec![
            Paragraph {
                props: Some(para_props_with_bullet(Some(char_bullet("*")), None, None)),
                runs: vec![],
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            },
            para_with_runs(vec![run_with("Second", None)]),
        ]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let bullets = resolve_slide_paragraph_bullets(&tree);
        assert_eq!(
            bullets.len(),
            2,
            "a run-less paragraph must still contribute its own entry: {bullets:?}"
        );
        assert_eq!(bullets[0].paragraph_index, 0);
        assert_eq!(bullets[0].kind, Some(BulletKind::Char("*".to_string())));
        assert_eq!(bullets[1].paragraph_index, 1);
        assert_eq!(bullets[1].kind, None);
    }

    // -- resolve_slide_paragraph_bullets_with_chain (master p:txStyles
    // bullet tier) --

    /// The real fixture bug: `Test_Examples/pptx/poi_2411-Performance_Up.
    /// pptx` slide13's own three body paragraphs author no `a:pPr` at all,
    /// yet the matching master `<p:bodyStyle><a:lvl1pPr><a:buChar
    /// char="•"/>` names real PowerPoint's own bullet glyph.
    #[test]
    fn resolve_slide_paragraph_bullets_with_chain_falls_through_to_the_master_txstyles_bullet_tier_when_no_direct_ppr_at_all(
    ) {
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#1",
            "body",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Lightweight",
                None,
            )])])),
        )]);
        let master = master_tree_with_tx_styles(
            "<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buChar char=\"\u{2022}\"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>",
        );
        let bullets = resolve_slide_paragraph_bullets_with_chain(&tree, None, None, Some(&master), &ClrMap::default(), &ColorScheme::default());
        assert_eq!(bullets.len(), 1);
        assert_eq!(
            bullets[0].kind,
            Some(BulletKind::Char("\u{2022}".to_string()))
        );
    }

    /// The master tier's own `a:buFont` is read too, independently of
    /// which tier supplied `kind`.
    #[test]
    fn resolve_slide_paragraph_bullets_with_chain_also_inherits_the_masters_own_bu_font() {
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#1",
            "body",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Item", None,
            )])])),
        )]);
        let master = master_tree_with_tx_styles(
            r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buFont typeface="Wingdings"/><a:buChar char="*"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
        );
        let bullets = resolve_slide_paragraph_bullets_with_chain(&tree, None, None, Some(&master), &ClrMap::default(), &ColorScheme::default());
        assert_eq!(bullets[0].font_typeface, Some("Wingdings".to_string()));
    }

    // -- resolve_slide_paragraph_bullets_with_chain: `a:buSzPct`/`a:buSzPts`
    // through every tier --
    //
    // `a:buSzPct` is a sibling of `a:buFont`/`a:buClr` and inherits exactly
    // as they do. It used to be read from the paragraph's own `a:pPr` only,
    // so a master that says `buSzPct 80000` painted its bullets at 100% --
    // `poi_45541_Footer` slide 5's disc was 24 px across where PowerPoint's
    // is 19.

    fn bu_size_tree(extra_para_props: Option<ParaProps>) -> ShapeTree {
        let mut para = para_with_runs(vec![run_with("Item", None)]);
        para.props = extra_para_props;
        shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#1",
            "body",
            Some(text_body(vec![para])),
        )])
    }

    fn bu_size_chain(
        tree: &ShapeTree,
        layout: Option<&ShapeTree>,
        master_tx_styles: Option<&str>,
    ) -> Vec<ResolvedParagraphBullet> {
        let master = master_tx_styles.map(master_tree_with_tx_styles);
        resolve_slide_paragraph_bullets_with_chain(
            tree,
            layout,
            None,
            master.as_ref(),
            &ClrMap::default(),
            &ColorScheme::default(),
        )
    }

    #[test]
    fn bullet_size_is_inherited_from_the_master_tx_styles_body_style() {
        // `poi_45541_Footer`'s own master: `<a:buSzPct val="80000"/>` before
        // the Wingdings bullet it sizes.
        let bullets = bu_size_chain(
            &bu_size_tree(None),
            None,
            Some(
                r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buSzPct val="80000"/><a:buFont typeface="Wingdings"/><a:buChar char="l"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
            ),
        );
        assert_eq!(bullets[0].size, Some(PctOrPts::Pct(80_000)));
        // The kind and font still come from the same tier, untouched.
        assert_eq!(bullets[0].kind, Some(BulletKind::Char("l".to_string())));
        assert_eq!(bullets[0].font_typeface, Some("Wingdings".to_string()));
    }

    #[test]
    fn bullet_size_in_points_is_inherited_too() {
        let bullets = bu_size_chain(
            &bu_size_tree(None),
            None,
            Some(
                r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buSzPts val="1400"/><a:buChar char="x"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
            ),
        );
        assert_eq!(bullets[0].size, Some(PctOrPts::Pts(1_400)));
    }

    #[test]
    fn bullet_size_follows_the_closest_tier_layout_over_master() {
        let layout = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "body",
            Some(1),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr><a:buSzPct val="60000"/><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "body",
            Some(1),
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Item", None,
            )])])),
        )]);
        let bullets = bu_size_chain(
            &tree,
            Some(&layout),
            Some(
                r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buSzPct val="80000"/><a:buChar char="x"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
            ),
        );
        assert_eq!(
            bullets[0].size,
            Some(PctOrPts::Pct(60_000)),
            "the layout placeholder's own a:lstStyle is closer than the master's p:txStyles"
        );
    }

    #[test]
    fn bullet_size_a_shapes_own_lst_style_beats_the_layout_and_a_direct_size_beats_both() {
        let layout = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "body",
            Some(1),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr><a:buSzPct val="60000"/><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let own_lst = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "body",
            Some(1),
            Some(text_body_with_lst_style(
                vec![para_with_runs(vec![run_with("Item", None)])],
                br#"<a:lstStyle><a:lvl1pPr><a:buSzPct val="90000"/><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let bullets = bu_size_chain(&own_lst, Some(&layout), None);
        assert_eq!(bullets[0].size, Some(PctOrPts::Pct(90_000)));

        let direct = bu_size_tree(Some(para_props_with_bullet(
            None,
            Some(BulletSize {
                value: PctOrPts::Pct(70_000),
                at: at(),
            }),
            None,
        )));
        let bullets = bu_size_chain(
            &direct,
            Some(&layout),
            Some(
                r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buSzPct val="80000"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
            ),
        );
        assert_eq!(bullets[0].size, Some(PctOrPts::Pct(70_000)));
    }

    #[test]
    fn bullet_size_tx_at_a_closer_tier_resets_an_inherited_percentage_to_the_text_size() {
        // `a:buSzTx` is "the bullet follows the text": an explicit 100%,
        // which must beat a master that says 80%, not fall through to it.
        let layout = shape_tree_of(vec![shape_with_body_and_ph(
            "l#1",
            "body",
            Some(1),
            Some(text_body_with_lst_style(
                vec![],
                br#"<a:lstStyle><a:lvl1pPr><a:buSzTx/><a:defRPr/></a:lvl1pPr></a:lstStyle>"#,
            )),
        )]);
        let tree = shape_tree_of(vec![shape_with_body_and_ph(
            "s#1",
            "body",
            Some(1),
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Item", None,
            )])])),
        )]);
        let bullets = bu_size_chain(
            &tree,
            Some(&layout),
            Some(
                r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buSzPct val="80000"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
            ),
        );
        assert_eq!(bullets[0].size, Some(PctOrPts::Pct(100_000)));
    }

    #[test]
    fn bullet_size_is_inherited_even_when_the_paragraph_authors_its_own_bullet_kind() {
        // Kind and size are siblings, not a package: a paragraph that picks
        // its own glyph still takes its size from the list style.
        let tree = bu_size_tree(Some(para_props_with_bullet(
            Some(char_bullet("*")),
            None,
            None,
        )));
        let bullets = bu_size_chain(
            &tree,
            None,
            Some(
                r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buSzPct val="75000"/><a:buChar char="x"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
            ),
        );
        assert_eq!(bullets[0].kind, Some(BulletKind::Char("*".to_string())));
        assert_eq!(bullets[0].size, Some(PctOrPts::Pct(75_000)));
    }

    #[test]
    fn bullet_size_reads_the_paragraphs_own_level_and_none_when_no_tier_authors_one() {
        // A level-1 (second-level) paragraph reads `lvl2pPr`, never `lvl1pPr`.
        let mut props = para_props_with_bullet(None, None, None);
        props.level = Some(1);
        let bullets = bu_size_chain(
            &bu_size_tree(Some(props)),
            None,
            Some(
                r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buSzPct val="80000"/><a:defRPr/></a:lvl1pPr><a:lvl2pPr><a:buSzPct val="65000"/><a:defRPr/></a:lvl2pPr></p:bodyStyle></p:txStyles>"#,
            ),
        );
        assert_eq!(bullets[0].size, Some(PctOrPts::Pct(65_000)));

        // Nothing authored anywhere: `None` ("100% of the reference run"),
        // never a fabricated figure.
        let bullets = bu_size_chain(
            &bu_size_tree(None),
            None,
            Some(
                r#"<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buChar char="x"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
            ),
        );
        assert_eq!(bullets[0].size, None);
    }

    /// A paragraph's own direct bullet always wins, even when the master
    /// `p:txStyles` tier would resolve a different glyph.
    #[test]
    fn resolve_slide_paragraph_bullets_with_chain_prefers_the_paragraphs_own_direct_bullet() {
        let body = text_body(vec![Paragraph {
            props: Some(para_props_with_bullet(Some(char_bullet("*")), None, None)),
            runs: vec![run_with("Item", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }]);
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type("a#1", "body", Some(body))]);
        let master = master_tree_with_tx_styles(
            "<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buChar char=\"\u{2022}\"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>",
        );
        let bullets = resolve_slide_paragraph_bullets_with_chain(&tree, None, None, Some(&master), &ClrMap::default(), &ColorScheme::default());
        assert_eq!(bullets[0].kind, Some(BulletKind::Char("*".to_string())));
    }

    /// An authored `a:buNone` (`props.bullet` resolves to `Some(Bullet {
    /// kind: BulletKind::None, .. })`, not `None`) is a real, explicit
    /// override and must stop the chain right there -- never falls
    /// through to the master tier's own real bullet glyph.
    #[test]
    fn resolve_slide_paragraph_bullets_with_chain_treats_an_authored_bu_none_as_a_real_override_not_a_fallback_trigger(
    ) {
        let props = para_props_with_bullet(
            Some(Bullet {
                kind: BulletKind::None,
                unknown_attrs: vec![],
                at: at(),
            }),
            None,
            None,
        );
        let body = text_body(vec![Paragraph {
            props: Some(props),
            runs: vec![run_with("Unbulleted", None)],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }]);
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type("a#1", "body", Some(body))]);
        let master = master_tree_with_tx_styles(
            "<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buChar char=\"\u{2022}\"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>",
        );
        let bullets = resolve_slide_paragraph_bullets_with_chain(&tree, None, None, Some(&master), &ClrMap::default(), &ColorScheme::default());
        assert_eq!(bullets[0].kind, Some(BulletKind::None));
    }

    /// A non-placeholder shape must never consult the master `p:txStyles`
    /// tier -- falls straight to `kind: None`, same as before this tier
    /// existed.
    #[test]
    fn resolve_slide_paragraph_bullets_with_chain_does_not_fabricate_for_a_non_placeholder_shape() {
        let tree = shape_tree_of(vec![shape_with_body(
            "a#1",
            Some(text_body(vec![para_with_runs(vec![run_with("X", None)])])),
        )]);
        let master = master_tree_with_tx_styles(
            "<p:txStyles><p:bodyStyle><a:lvl1pPr><a:buChar char=\"\u{2022}\"/><a:defRPr/></a:lvl1pPr></p:bodyStyle></p:txStyles>",
        );
        let bullets = resolve_slide_paragraph_bullets_with_chain(&tree, None, None, Some(&master), &ClrMap::default(), &ColorScheme::default());
        assert_eq!(bullets[0].kind, None);
    }

    /// `master_tree: None` degrades to exactly [`resolve_slide_paragraph_
    /// bullets`]'s own pre-existing behavior.
    #[test]
    fn resolve_slide_paragraph_bullets_with_chain_degrades_to_none_when_master_tree_is_none() {
        let tree = shape_tree_of(vec![shape_with_body_and_ph_type(
            "a#1",
            "body",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Item", None,
            )])])),
        )]);
        let bullets = resolve_slide_paragraph_bullets_with_chain(&tree, None, None, None, &ClrMap::default(), &ColorScheme::default());
        assert_eq!(bullets[0].kind, None);
    }

    // -- ResolvedRunStyle::family (font-intake-003 wired to a real caller) --

    fn r_pr_with_latin(typeface: &str) -> RunProps {
        RunProps {
            sz_centipt: None,
            bold: None,
            italic: None,
            underline: None,
            strike: None,
            tracking_centipt: None,
            baseline_pct1000: None,
            caps: None,
            lang: None,
            alt_lang: None,
            latin: Some(FontFace {
                typeface: typeface.to_string(),
                unknown_attrs: vec![],
                at: at(),
            }),
            ea: None,
            cs: None,
            color: None,
            highlight: None,
            hlink_click: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    #[test]
    fn resolve_slide_run_styles_resolves_the_runs_own_latin_typeface_to_the_matching_font_family() {
        let body = text_body(vec![para_with_runs(vec![run_with(
            "Styled",
            Some(r_pr_with_latin("Times New Roman")),
        )])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 1);
        assert_eq!(
            styles[0].family,
            FontFamily::Tinos,
            "a:latin typeface=\"Times New Roman\" must resolve to FontFamily::Tinos, \
             the same mapping family_for_typeface documents and tests independently"
        );
    }

    #[test]
    fn resolve_slide_run_styles_defaults_to_carlito_when_latin_is_absent() {
        let body = text_body(vec![para_with_runs(vec![run_with("Plain", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 1);
        assert_eq!(
            styles[0].family,
            FontFamily::Carlito,
            "no a:rPr/a:latin at all must fall back to FontFamily::Carlito, the \
             engine's pre-existing behavior, so an unauthored deck renders unchanged"
        );
        assert_eq!(
            styles[0].typeface, None,
            "with no direct a:latin and an empty FontScheme, no typeface name resolves"
        );
    }

    // -- theme font slots (LR-A1 step 6 / LR-REQ-28 step 4) --

    /// A `FontScheme` shaped like this project's own real
    /// `corpus/00_smoke/one-title.pptx` theme (hand-verified against its
    /// raw `ppt/theme/theme1.xml`): major = "Calibri Light" (what
    /// PowerPoint applies to titles), minor = "Calibri" (body).
    fn one_title_font_scheme() -> FontScheme {
        FontScheme {
            major_latin: Some("Calibri Light".to_string()),
            minor_latin: Some("Calibri".to_string()),
        }
    }

    /// The headline theme-slot behavior: a **title** placeholder run with
    /// no `a:latin` of its own inherits the theme's *major* latin slot
    /// (`+mj-lt`), not the minor one and not the bare Carlito fallback.
    #[test]
    fn title_placeholder_with_no_own_latin_inherits_the_themes_major_font_slot() {
        let body = text_body(vec![para_with_runs(vec![run_with("Title", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body_and_ph_type("a#1", "title", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &one_title_font_scheme());
        assert_eq!(
            styles[0].typeface.as_deref(),
            Some("Calibri Light"),
            "a title placeholder must inherit +mj-lt (majorFont), not +mn-lt"
        );
    }

    /// The other half of the same rule: a **non-title** shape inherits the
    /// theme's *minor* latin slot (`+mn-lt`) — proving the major/minor
    /// choice is really keyed on placeholder kind, not applied uniformly.
    #[test]
    fn non_title_shape_with_no_own_latin_inherits_the_themes_minor_font_slot() {
        let body = text_body(vec![para_with_runs(vec![run_with("Body", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &one_title_font_scheme());
        assert_eq!(
            styles[0].typeface.as_deref(),
            Some("Calibri"),
            "a non-title shape must inherit +mn-lt (minorFont), not +mj-lt"
        );
    }

    /// LR-A1's own precedence, unchanged by theme-slot inheritance: a run
    /// that authors its own `a:latin` keeps it, and the theme slot never
    /// overrides it.
    #[test]
    fn a_runs_own_direct_latin_still_wins_over_the_theme_font_slot() {
        let body = text_body(vec![para_with_runs(vec![run_with(
            "Explicit",
            Some(r_pr_with_latin("Courier New")),
        )])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body_and_ph_type("a#1", "title", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &one_title_font_scheme());
        assert_eq!(styles[0].typeface.as_deref(), Some("Courier New"));
        assert_eq!(
            styles[0].family,
            FontFamily::Cousine,
            "the run's own direct a:latin must still drive family resolution"
        );
    }

    /// Both "Calibri" and "Calibri Light" substitute to the one bundled
    /// Calibri-class face (Carlito) — the exact lossiness
    /// [`ResolvedRunStyle::typeface`] exists to let a host-font caller
    /// undo, pinned here so the two really are distinguishable by name
    /// even though `family` collapses them.
    #[test]
    fn calibri_and_calibri_light_share_a_family_but_keep_distinct_typeface_names() {
        let title = text_body(vec![para_with_runs(vec![run_with("T", None)])]);
        let body = text_body(vec![para_with_runs(vec![run_with("B", None)])]);
        let tree = ShapeTree {
            shapes: vec![
                shape_with_body_and_ph_type("a#1", "title", Some(title)),
                shape_with_body("a#2", Some(body)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &one_title_font_scheme());
        assert_eq!(styles[0].family, styles[1].family, "both map to Carlito");
        assert_eq!(styles[0].family, FontFamily::Carlito);
        assert_ne!(
            styles[0].typeface, styles[1].typeface,
            "the unsubstituted names must stay distinct: {:?} vs {:?}",
            styles[0].typeface, styles[1].typeface
        );
    }

    // -- resolve_slide_text_insets (a:bodyPr@lIns/tIns/rIns/bIns) --

    /// A shape with a `p:txBody` but no `a:bodyPr` at all resolves ECMA's
    /// own default margins — absent means "the standard margin", never
    /// zero (see `TextInsets`'s own doc comment for the measured ~9.6px
    /// left-edge error the pre-inset renderer had).
    #[test]
    fn text_insets_default_to_the_ecma_margins_when_no_body_pr_at_all() {
        let body = text_body(vec![para_with_runs(vec![run_with("A", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let insets = resolve_slide_text_insets(&tree);
        assert_eq!(insets.len(), 1);
        assert_eq!(insets[0].1, TextInsets::default());
        assert_eq!(insets[0].1.l, DEFAULT_INSET_L_EMU);
        assert_eq!(insets[0].1.t, DEFAULT_INSET_T_EMU);
        assert_eq!(insets[0].1.line_spacing_pct1000, 100_000);
    }

    /// An authored inset wins over its default, per side independently —
    /// an authored `@lIns` must not disturb the other three sides' own
    /// defaults.
    #[test]
    fn text_insets_authored_lins_wins_and_other_sides_keep_their_defaults() {
        let mut body = text_body(vec![para_with_runs(vec![run_with("A", None)])]);
        body.body_pr = Some(Box::new(BodyPr {
            inset_l: Some(0),
            inset_t: None,
            inset_r: Some(182_880),
            inset_b: None,
            anchor: None,
            anchor_ctr: None,
            wrap: None,
            vert: None,
            num_col: None,
            spc_col: None,
            autofit: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }));
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let insets = resolve_slide_text_insets(&tree);
        assert_eq!(insets[0].1.l, 0, "authored lIns=0 is a real zero margin");
        assert_eq!(insets[0].1.t, DEFAULT_INSET_T_EMU);
        assert_eq!(insets[0].1.r, 182_880);
        assert_eq!(insets[0].1.b, DEFAULT_INSET_B_EMU);
        assert!(
            !insets[0].1.wrap_none,
            "an absent @wrap is ECMA's `square`, i.e. it wraps"
        );
    }

    /// `a:bodyPr@wrap` reaches [`TextInsets::wrap_none`] -- the flag
    /// `crate::render` reads to decide whether a paragraph may be broken
    /// at word boundaries at all.
    ///
    /// **`ST_TextWrappingType` has exactly two members and only one of
    /// them suppresses wrapping**, so `square` and absent must both come
    /// back `false` and only `none` `true`. Asserting all three is the
    /// point: a resolver that keyed on "the attribute is present" rather
    /// than on its value would pass a `none`-only test and then stop
    /// wrapping every shape that authors `square` explicitly -- 3273 of
    /// them across this repo's ground-truth corpus, against 600 `none`.
    #[test]
    fn text_insets_carry_wrap_none_only_for_the_none_value() {
        let make = |wrap: Option<WrapKind>| {
            let mut body = text_body(vec![para_with_runs(vec![run_with("A", None)])]);
            body.body_pr = Some(Box::new(BodyPr {
                inset_l: None,
                inset_t: None,
                inset_r: None,
                inset_b: None,
                anchor: None,
                anchor_ctr: None,
                wrap,
                vert: None,
                num_col: None,
                spc_col: None,
                autofit: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }));
            let tree = ShapeTree {
                shapes: vec![shape_with_body("a#1", Some(body))],
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            };
            resolve_slide_text_insets(&tree)[0].1
        };
        assert!(make(Some(WrapKind::None)).wrap_none, "wrap=\"none\"");
        assert!(!make(Some(WrapKind::Square)).wrap_none, "wrap=\"square\"");
        assert!(!make(None).wrap_none, "@wrap absent defaults to square");

        // The four insets must be untouched by any of it -- `@wrap` and
        // `@lIns`..`@bIns` are independent attributes of one element, and
        // reading one must not disturb another.
        assert_eq!(make(Some(WrapKind::None)).l, DEFAULT_INSET_L_EMU);
        assert_eq!(make(Some(WrapKind::None)).b, DEFAULT_INSET_B_EMU);
    }

    /// The title-placeholder line-spacing carve-out
    /// ([`TITLE_LINE_SPACING_PCT1000`], PowerPoint's own built-in
    /// titleStyle 85% — see `TextInsets::line_spacing_pct1000`'s doc
    /// comment for the real-export measurement): a title resolves 85%, a
    /// plain shape 100%.
    #[test]
    fn text_insets_title_placeholder_carries_the_85pct_line_spacing() {
        let title = text_body(vec![para_with_runs(vec![run_with("T", None)])]);
        let plain = text_body(vec![para_with_runs(vec![run_with("B", None)])]);
        let tree = ShapeTree {
            shapes: vec![
                shape_with_body_and_ph_type("a#1", "title", Some(title)),
                shape_with_body("a#2", Some(plain)),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let insets = resolve_slide_text_insets(&tree);
        assert_eq!(insets[0].1.line_spacing_pct1000, TITLE_LINE_SPACING_PCT1000);
        assert_eq!(insets[1].1.line_spacing_pct1000, 100_000);
    }

    /// [`first_baseline_line_spacing_pct1000`]'s three rules, against the
    /// three master shapes that distinguish them -- the real
    /// `poi_alterman_security.pptx` defect in miniature (its master
    /// authors a `p:titleStyle/a:lvl1pPr` carrying no `a:lnSpc`, and
    /// PowerPoint's own export steps that title's two lines by a measured
    /// 1.2000em, not the 85% model's 1.02em).
    #[test]
    fn text_insets_title_line_spacing_resolves_from_the_master_tx_styles_tier() {
        let title = || {
            shape_tree_of(vec![shape_with_body_and_ph_type(
                "a#1",
                "title",
                Some(text_body(vec![para_with_runs(vec![run_with("T", None)])])),
            )])
        };
        let of = |master: Option<&RawTree>| {
            resolve_slide_text_insets_with_chain_and_master_tx_styles(
                &title(),
                None,
                None,
                master,
            )[0]
                .1
                .line_spacing_pct1000
        };

        // Rule 3 -- no master `p:txStyles` to read at all: PowerPoint's
        // own built-in title style, unchanged.
        assert_eq!(of(None), TITLE_LINE_SPACING_PCT1000, "no master at all");
        let bare = master_tree_with_tx_styles("<p:txStyles><p:bodyStyle/></p:txStyles>");
        assert_eq!(
            of(Some(&bare)),
            TITLE_LINE_SPACING_PCT1000,
            "a master authoring no p:titleStyle entry keeps the built-in"
        );

        // Rule 2 -- the master authors the entry but no `a:lnSpc`: ECMA's
        // own 100%, NOT a carried-over built-in 85%.
        let silent = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:spcBef><a:spcPct val="0"/></a:spcBef></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        assert_eq!(
            of(Some(&silent)),
            100_000,
            "an authored p:titleStyle with no a:lnSpc must resolve ECMA's 100%"
        );

        // Rule 1 -- the master authors the entry WITH an `a:lnSpc`
        // percentage: that percentage.
        let ninety = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:lnSpc><a:spcPct val="90000"/></a:lnSpc></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        assert_eq!(of(Some(&ninety)), 90_000, "an authored a:lnSpc percentage");

        // An exact `a:spcPts` is not a percentage of the font's own
        // ascent, so it does not become this factor -- the entry still
        // exists, so rule 2's 100% applies and the exact measure is
        // honoured on its own path instead
        // ([`exact_spacing_as_pct1000`]).
        let exact = master_tree_with_tx_styles(
            r#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:lnSpc><a:spcPts val="3000"/></a:lnSpc></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        assert_eq!(of(Some(&exact)), 100_000, "an exact a:spcPts is not a factor");

        // A non-placeholder shape never consults the tier.
        let plain = shape_tree_of(vec![shape_with_body(
            "a#2",
            Some(text_body(vec![para_with_runs(vec![run_with("B", None)])])),
        )]);
        assert_eq!(
            resolve_slide_text_insets_with_chain_and_master_tx_styles(
                &plain,
                None,
                None,
                Some(&ninety),
            )[0]
                .1
                .line_spacing_pct1000,
            100_000,
            "a non-placeholder shape must stay at 100%"
        );
    }

    #[test]
    fn resolve_slide_run_styles_resolves_each_runs_own_latin_not_the_first_runs() {
        let body = text_body(vec![para_with_runs(vec![
            run_with("A", Some(r_pr_with_latin("Courier New"))),
            run_with("B", Some(r_pr_with_latin("Cambria"))),
            run_with("C", None),
        ])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let styles = resolve_slide_run_styles(&tree, &FontScheme::default());
        assert_eq!(styles.len(), 3);
        assert_eq!(
            styles[0].family,
            FontFamily::Cousine,
            "run 0's own \"Courier New\" must resolve independently of its siblings"
        );
        assert_eq!(
            styles[1].family,
            FontFamily::CaladeaCambria,
            "run 1's own \"Cambria\" must resolve independently, not run 0's Cousine"
        );
        assert_eq!(
            styles[2].family,
            FontFamily::Carlito,
            "run 2's own absent a:latin must fall back to Carlito, not inherit \
             either sibling's resolved family"
        );
    }

    /// `attr_value` reads the attribute it is asked for and not a
    /// same-prefixed neighbour -- `prst` must not be answered by the
    /// `prstTxWarp` in the element's own name, which is the exact
    /// substring collision this element makes easy to get wrong.
    #[test]
    fn attr_value_reads_prst_past_the_elements_own_prst_prefixed_name() {
        let el = "<a:prstTxWarp prst=\"textDeflateInflate\"><a:avLst/></a:prstTxWarp>";
        assert_eq!(attr_value(el, "prst"), Some("textDeflateInflate"));
    }

    #[test]
    fn attr_value_is_none_for_an_absent_attribute() {
        let el = "<a:prstTxWarp prst=\"textPlain\"/>";
        assert_eq!(attr_value(el, "adj"), None);
    }

    /// The real fixture's own adjust value
    /// (`Test_Examples/pptx/lo_oox_tdf139618_WordArtBitmapFill.pptx`
    /// slide1's `a:prstTxWarp`), read out of the `a:avLst` entry.
    #[test]
    fn adj_val_reads_the_real_fixtures_own_adjust_guide() {
        let el = "<a:prstTxWarp prst=\"textDeflateInflate\"><a:avLst>                  <a:gd name=\"adj\" fmla=\"val 24108\"/></a:avLst></a:prstTxWarp>";
        assert_eq!(adj_val(el, "adj"), Some(24_108));
    }

    /// A guide named something other than `adj` is not the adjust value,
    /// even though it is the element's only `a:gd`.
    #[test]
    fn adj_val_ignores_a_differently_named_guide() {
        let el = "<a:prstTxWarp prst=\"textArchUp\"><a:avLst>                  <a:gd name=\"adj2\" fmla=\"val 1000\"/></a:avLst></a:prstTxWarp>";
        assert_eq!(adj_val(el, "adj"), None);
    }

    /// A warp that authors no `a:avLst` at all has no adjust value of its
    /// own -- the caller substitutes the preset's ECMA default, which is
    /// a very different envelope from `val 0`.
    #[test]
    fn adj_val_is_none_for_a_warp_with_no_avlst_entry() {
        assert_eq!(adj_val("<a:prstTxWarp prst=\"textDeflateInflate\"/>", "adj"), None);
    }

    /// A namespace prefix other than `a:` still resolves -- the bag holds
    /// the bytes exactly as the deck authored them, and the DrawingML
    /// namespace may be bound to any prefix.
    #[test]
    fn adj_val_reads_a_guide_under_a_non_a_namespace_prefix() {
        let el = "<x:prstTxWarp prst=\"textDeflateInflate\"><x:avLst>                  <x:gd name=\"adj\" fmla=\"val 42000\"/></x:avLst></x:prstTxWarp>";
        assert_eq!(adj_val(el, "adj"), Some(42_000));
    }

    /// The WordArt fit and a cached `a:normAutofit` fontScale multiply --
    /// half the size, then double it, is the identity.
    #[test]
    fn compose_font_scale_pct1000_multiplies_the_two_scales() {
        assert_eq!(compose_font_scale_pct1000(Some(50_000), 200_000), 100_000);
        assert_eq!(compose_font_scale_pct1000(None, 200_000), 200_000);
        assert_eq!(compose_font_scale_pct1000(Some(100_000), 731_000), 731_000);
    }

    /// `textDeflateInflate`'s four envelope paths pair into two bands,
    /// which is the paragraph count a shape must have for the warp to
    /// apply at all.
    #[test]
    fn word_art_band_count_pairs_the_presets_paths() {
        assert_eq!(word_art_band_count(TextWarpPreset::DeflateInflate), 2);
    }

    /// The six wave and can presets are each a single top path over a
    /// single bottom path, so one line fills the whole shape.
    #[test]
    fn word_art_band_count_is_one_for_every_wave_and_can_preset() {
        for preset in [
            TextWarpPreset::Wave1,
            TextWarpPreset::Wave2,
            TextWarpPreset::DoubleWave1,
            TextWarpPreset::Wave4,
            TextWarpPreset::CanUp,
            TextWarpPreset::CanDown,
        ] {
            assert_eq!(word_art_band_count(preset), 1, "{preset:?}");
        }
    }

    /// Each of `lo_sd_tdf114848` slide 2's six modeled `@prst` values
    /// resolves to its own preset and its own measured default `adj1`.
    /// All eight shapes on that slide author an empty `<a:avLst/>`, so
    /// the default is what every one of them actually renders with.
    #[test]
    fn slide2s_wave_and_can_presets_resolve_with_their_own_default_adj() {
        for (prst, preset, adj) in [
            ("textWave1", TextWarpPreset::Wave1, 12_500),
            ("textWave2", TextWarpPreset::Wave2, 12_500),
            ("textDoubleWave1", TextWarpPreset::DoubleWave1, 6_500),
            ("textWave4", TextWarpPreset::Wave4, 6_500),
            ("textCanUp", TextWarpPreset::CanUp, 9_500),
            ("textCanDown", TextWarpPreset::CanDown, 9_500),
        ] {
            let shape = shape_with_prst_tx_warp(&format!(
                "<a:prstTxWarp prst=\"{prst}\"><a:avLst/></a:prstTxWarp>"
            ));
            assert_eq!(
                shape_word_art_warp(&shape),
                Some((preset, adj)),
                "{prst} with an empty avLst"
            );
        }
    }

    /// `textTriangle` / `textTriangleInverted` resolve with the default `adj` of 50 000 (the side edges at half the height), read their authored `adj`
    /// under the name `adj`, and are one band for one line.
    #[test]
    fn the_triangle_presets_resolve_with_their_adj_and_one_band() {
        for (prst, preset) in [
            ("textTriangle", TextWarpPreset::Triangle),
            ("textTriangleInverted", TextWarpPreset::TriangleInverted),
        ] {
            let shape = shape_with_prst_tx_warp(&format!(
                "<a:prstTxWarp prst=\"{prst}\"><a:avLst/></a:prstTxWarp>"
            ));
            assert_eq!(
                shape_word_art_warp(&shape),
                Some((preset, 50_000)),
                "{prst}"
            );
            assert_eq!(word_art_band_count(preset), 1, "{prst}");
            let authored = shape_with_prst_tx_warp(&format!(
                "<a:prstTxWarp prst=\"{prst}\"><a:avLst><a:gd name=\"adj\" fmla=\"val 25000\"/></a:avLst></a:prstTxWarp>"
            ));
            assert_eq!(
                shape_word_art_warp(&authored),
                Some((preset, 25_000)),
                "{prst} with an authored adj"
            );
        }
    }

    /// The wave and can presets name their adjust guide `adj1`, not the
    /// `adj` `textDeflateInflate` uses, so an authored one has to be
    /// read under that name or the shape silently renders at the
    /// default.
    #[test]
    fn a_wave_presets_authored_adj1_is_read_in_place_of_its_default() {
        let shape = shape_with_prst_tx_warp(
            "<a:prstTxWarp prst=\"textWave1\"><a:avLst>\
             <a:gd name=\"adj1\" fmla=\"val 20000\"/>\
             <a:gd name=\"adj2\" fmla=\"val 0\"/></a:avLst></a:prstTxWarp>",
        );
        assert_eq!(
            shape_word_art_warp(&shape),
            Some((TextWarpPreset::Wave1, 20_000))
        );
    }

    /// `textRingInside`/`textRingOutside` — the two presets on that same slide whose text is bent right round a ring, which a vertical envelope cannot express: they resolve to
    /// their own presets (`xenon_raster::backend::RingWarp` maps them) with PowerPoint's measured default `adj` of 60000 when the shape authors none, and with the authored one
    /// (the guide is named `adj`) when it does.
    #[test]
    fn the_ring_presets_resolve_with_their_measured_default_adj() {
        for (prst, preset) in [
            ("textRingInside", TextWarpPreset::RingInside),
            ("textRingOutside", TextWarpPreset::RingOutside),
        ] {
            let shape = shape_with_prst_tx_warp(&format!(
                "<a:prstTxWarp prst=\"{prst}\"><a:avLst/></a:prstTxWarp>"
            ));
            assert_eq!(
                shape_word_art_warp(&shape),
                Some((preset, 60_000)),
                "{prst}"
            );
            let authored = shape_with_prst_tx_warp(&format!(
                "<a:prstTxWarp prst=\"{prst}\"><a:avLst><a:gd name=\"adj\" fmla=\"val 80000\"/></a:avLst></a:prstTxWarp>"
            ));
            assert_eq!(
                shape_word_art_warp(&authored),
                Some((preset, 80_000)),
                "{prst}"
            );
            assert_eq!(word_art_band_count(preset), 1);
        }
    }

    /// A shape whose `a:bodyPr` carries nothing but `element`, which is
    /// how [`shape_word_art_warp`] reaches an `a:prstTxWarp`.
    fn shape_with_prst_tx_warp(element: &str) -> Shape {
        let mut body_pr = body_pr_with_autofit(None);
        body_pr
            .unknown
            .push(xenon_xml::emit::Anchor::AtStart, element.as_bytes().to_vec());
        let ShapeNode::Shape(mut shape) = shape_with_body(
            "a#1",
            Some(text_body(vec![para_with_runs(vec![run_with("x", None)])])),
        ) else {
            panic!("shape_with_body builds a ShapeNode::Shape");
        };
        if let Some(body) = shape.body.as_mut() {
            body.body_pr = Some(Box::new(body_pr));
        }
        shape
    }

    /// One `ResolvedTextRun` pointing at paragraph 0 / run 0 of a shape,
    /// carrying **no** shaped glyphs of its own -- which is what lets the
    /// tests below tell a re-shape apart from a fallback to the stored
    /// total.
    fn resolved_run_at(text: &str, sz_centipt: i32) -> ResolvedTextRun {
        ResolvedTextRun {
            shape_id: ObjectId::from_key("a#1"),
            paragraph_index: 0,
            run_index: 0,
            text: text.to_string(),
            is_line_break: false,
            sz_centipt,
            color: ResolvedColor {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            glyphs_emu: vec![],
            // These test fixtures predate `a:rPr@spc`; nothing they
            // exercise tracks, so zero -- the untracked advances.
            tracking_centipt: 0,
            kerning: true,
            shadow: None,
            reflection: None,
            gradient: None,
            highlight: None,
            kern_after_emu: 0,
        }
    }

    fn word_art_shape(typeface: &str, text: &str) -> Shape {
        let ShapeNode::Shape(shape) = shape_with_body(
            "a#1",
            Some(text_body(vec![para_with_runs(vec![run_with(
                text,
                Some(r_pr_with_latin(typeface)),
            )])])),
        ) else {
            panic!("shape_with_body builds a ShapeNode::Shape");
        };
        shape
    }

    /// `a:latin typeface="Arial Black"` with no `a:rPr@b` of its own is
    /// *painted* in the bundled family's BOLD -- a heavy weight named in
    /// the family name is a weight, not decoration -- so the WordArt fit
    /// has to measure it there too. Fitting on the regular is what used
    /// to push `lo_oox_tdf139618_WordArtBitmapFill`'s painted line past
    /// its own shape box.
    ///
    /// **The family is Liberation Sans, not Carlito**: `Arial Black` is
    /// an Arial and is substituted as one ([`family_for_typeface`]'s own
    /// arm). It reached the generic Carlito default before, which was
    /// the wrong family twice over -- a Calibri-metric face standing in
    /// for an Arial-metric one. The weight half of this test is
    /// unchanged and is what it has always been about.
    #[test]
    fn word_art_run_face_takes_the_bold_cut_a_heavy_family_name_implies() {
        let shape = word_art_shape("Arial Black", "Birthday");
        let face = word_art_run_face(
            &shape,
            &resolved_run_at("Birthday", 1_400),
            &FontScheme::default(),
        );
        // Compared by value, not by pointer: `resolve_face` is a `const
        // fn`, so the `include_bytes!` blob it hands back is free to be a
        // separately-materialized copy of the same bytes.
        assert!(
            face.is_some_and(|f| f == crate::fonts::DEJAVU_SANS_BOLD),
            "Arial Black must measure against the bold cut it paints with              -- DejaVu Sans Bold since the family moved there by weight"
        );
        assert!(
            face.is_some_and(|f| f != crate::fonts::DEJAVU_SANS_REGULAR),
            "and specifically not the regular this module shaped it with"
        );
        assert!(
            face.is_some_and(|f| f != crate::fonts::CARLITO_BOLD),
            "and no longer the generic default's bold either"
        );
    }

    /// And the advance actually comes from re-shaping against that face:
    /// the run here carries no `glyphs_emu` at all, so a fallback to the
    /// stored total would be visible as a zero.
    #[test]
    fn word_art_run_advance_emu_reshapes_rather_than_summing_the_stored_glyphs() {
        let shape = word_art_shape("Arial Black", "Birthday");
        let run = resolved_run_at("Birthday", 1_400);
        assert_eq!(
            run.glyphs_emu.iter().map(|g| g.x_advance).sum::<i64>(),
            0,
            "premise: this run has no stored advance to fall back to"
        );
        assert!(word_art_run_advance_emu(&shape, &run, &FontScheme::default()) > 0);
    }

    /// A run with no direct `a:latin` of its own is a tier this function
    /// cannot resolve without a `FontScheme`, so it declines -- and its
    /// caller then measures exactly what it measured before, rather than
    /// a guess.
    #[test]
    fn word_art_run_face_declines_a_run_with_no_direct_latin_and_no_theme_slot() {
        let shape = latinless_word_art_shape();
        let run = resolved_run_at("Birthday", 1_400);
        assert_eq!(
            word_art_run_face(&shape, &run, &FontScheme::default()),
            None
        );
        assert_eq!(
            word_art_run_advance_emu(&shape, &run, &FontScheme::default()),
            0,
            "declining means the stored total, which here is zero"
        );
    }

    /// But a theme that *does* fill `+mn-lt` resolves the run through it
    /// -- which is the tier `lo_sd_tdf114848` slide 2's eight WordArt
    /// shapes actually live on. They author no `a:latin` at all and
    /// inherit the theme's own Cambria, which this engine substitutes
    /// with the bundled Caladea; measuring that fit against Carlito
    /// instead overshot their shape rects by about 20 px.
    #[test]
    fn word_art_run_face_inherits_the_themes_own_minor_latin_slot() {
        let shape = latinless_word_art_shape();
        let run = resolved_run_at("Birthday", 1_400);
        let scheme = FontScheme {
            major_latin: Some("Calibri".to_string()),
            minor_latin: Some("Cambria".to_string()),
        };
        let face = word_art_run_face(&shape, &run, &scheme);
        assert!(
            face.is_some_and(|f| f == crate::fonts::resolve_face(FontFamily::CaladeaCambria, false, false)),
            "the theme's Cambria is painted in the bundled Caladea (at Cambria's advances), so the fit must measure there"
        );
        assert!(
            face.is_some_and(|f| f != CARLITO_REGULAR),
            "and specifically not the Carlito this module shaped it with"
        );
        assert!(word_art_run_advance_emu(&shape, &run, &scheme) > 0);
    }

    /// A shape whose single run authors no `a:latin` of its own.
    fn latinless_word_art_shape() -> Shape {
        let ShapeNode::Shape(shape) = shape_with_body(
            "a#1",
            Some(text_body(vec![para_with_runs(vec![run_with(
                "Birthday", None,
            )])])),
        ) else {
            panic!("shape_with_body builds a ShapeNode::Shape");
        };
        shape
    }

    /// `Test_Examples/pptx/poi_customGeo.pptx` slide41's own body shape,
    /// minimally: a `p:sp` whose `p:spPr` authors
    /// `<a:prstGeom prst="ellipse">` and whose `a:bodyPr` authors the
    /// deck's own four explicit insets. The rect must reach
    /// `TextInsets` so the renderer can compose the two.
    #[test]
    fn resolve_slide_text_insets_carries_an_ellipses_own_inscribed_text_rect() {
        let mut body_pr = body_pr_with_autofit(None);
        body_pr.inset_l = Some(91_440);
        body_pr.inset_t = Some(45_720);
        body_pr.inset_r = Some(91_440);
        body_pr.inset_b = Some(45_720);
        let tree = shape_tree_of(vec![shape_with_prst_geom(
            "e#1",
            Some(br#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#),
            Some(text_body_with_body_pr(
                vec![para_with_runs(vec![run_with("Ohio had been", None)])],
                Some(body_pr),
            )),
        )]);
        let insets = resolve_slide_text_insets(&tree);
        assert_eq!(insets.len(), 1);
        assert_eq!(
            insets[0].1.preset_rect,
            PresetTextRect::InscribedEllipse,
            "the preset's own a:rect must reach the renderer"
        );
        assert_eq!(
            (insets[0].1.l, insets[0].1.t),
            (91_440, 45_720),
            "the four authored a:bodyPr insets stay exactly as authored --              the rect composes with them, it does not replace them"
        );
    }

    /// `roundRect` stood in this list until it gained a measured text
    /// rect of its own (`shape_kind::PresetTextRect::RoundedCorner`);
    /// `snipRoundRect` is its nearest still-unmeasured sibling and takes
    /// its place, so the case this test exists to cover -- a preset whose
    /// rect this engine has NOT derived -- is still covered.
    #[test]
    fn resolve_slide_text_insets_leaves_a_rectangular_preset_on_its_bounding_box() {
        for geom in [
            Some(br#"<a:prstGeom prst="rect"/>"#.as_slice()),
            Some(br#"<a:prstGeom prst="snipRoundRect"/>"#.as_slice()),
            None,
        ] {
            let tree = shape_tree_of(vec![shape_with_prst_geom(
                "r#1",
                geom,
                Some(text_body(vec![para_with_runs(vec![run_with("x", None)])])),
            )]);
            let insets = resolve_slide_text_insets(&tree);
            assert_eq!(insets.len(), 1);
            assert_eq!(
                insets[0].1.preset_rect,
                PresetTextRect::BoundingBox,
                "{geom:?} lays its text out in its own bounding box"
            );
        }
    }

    fn shape_with_prst_geom(
        id_key: &str,
        prst_geom: Option<&[u8]>,
        body: Option<TextBody>,
    ) -> ShapeNode {
        let mut bag = UnknownBag::new();
        if let Some(xml) = prst_geom {
            bag.push(Anchor::AtStart, xml.to_vec());
        }
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag,
                at: at(),
            }),
            body,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    /// `ParagraphTabs::next_stop`, one assertion per PowerPoint lab case (`tools/ppt-calibration/gen_tab_decks.py`: every number is the edge PowerPoint's export
    /// has for the text after the Tab, in points from the text origin).
    #[test]
    fn next_stop_follows_powerpoints_default_custom_and_hanging_stops() {
        const PT: i64 = 12_700;
        let default = ParagraphTabs::DEFAULT;
        let stop = |tabs: &ParagraphTabs, pen_pt: f64, mar_l_pt: i64| {
            tabs.next_stop((pen_pt * PT as f64) as i64, mar_l_pt * PT)
                .map(|(pos, _)| pos / PT)
        };
        // Default stops every 72 pt from the text origin; the next one STRICTLY past the pen (a pen on a stop goes to the one after it).
        assert_eq!(stop(&default, 0.0, 0), Some(72), "a leading Tab");
        assert_eq!(stop(&default, 36.0, 36), Some(72), "marL 36 pt");
        assert_eq!(
            stop(&default, 72.0, 72),
            Some(144),
            "marL 72 pt: the pen is ON a stop"
        );
        assert_eq!(stop(&default, 108.0, 108), Some(144), "marL 108 pt");
        assert_eq!(
            stop(&default, 235.2, 0),
            Some(288),
            "16 letters of text first (the pen at 235 pt)"
        );
        // The hanging indent's marL is a stop while the pen is short of it.
        assert_eq!(
            stop(&default, 0.0, 36),
            Some(36),
            "marL 36 pt, hanging: a leading Tab"
        );
        assert_eq!(
            stop(&default, 96.6, 108),
            Some(108),
            "marL 108 pt, hanging: after a short label"
        );
        assert_eq!(
            stop(&default, 111.0, 18),
            Some(144),
            "marL 18 pt, hanging: a long label is past it"
        );
        // A smaller `defTabSz`.
        let small = ParagraphTabs {
            default_emu: 36 * PT,
            ..ParagraphTabs::DEFAULT
        };
        assert_eq!(stop(&small, 0.0, 0), Some(36));
        assert_eq!(
            stop(&small, 117.6, 0),
            Some(144),
            "pen at 117.6 pt: 108 is behind it"
        );
        // Custom stops: no default stop BEFORE the last custom one; after it, the next multiple of the interval.
        let mut custom = ParagraphTabs::DEFAULT;
        custom.stops[0] = (180 * PT, TabAlignKind::Left);
        custom.count = 1;
        assert_eq!(
            stop(&custom, 0.0, 0),
            Some(180),
            "no default stop at 72 or 144"
        );
        assert_eq!(
            stop(&custom, 180.0, 0),
            Some(216),
            "past the custom stop: the default interval (3 x 72), not 180 + 72"
        );
        assert_eq!(stop(&custom, 216.0, 0), Some(288));
        assert_eq!(
            stop(&custom, 66.0, 36),
            Some(180),
            "marL 36 is behind a label that ends at 66 pt"
        );
        let mut two = ParagraphTabs::DEFAULT;
        two.stops[0] = (36 * PT, TabAlignKind::Left);
        two.stops[1] = (180 * PT, TabAlignKind::Right);
        two.count = 2;
        assert_eq!(stop(&two, 0.0, 0), Some(36));
        assert_eq!(
            two.next_stop(36 * PT, 0),
            Some((180 * PT, TabAlignKind::Right)),
            "the second stop keeps its alignment"
        );
        // A custom stop BEFORE the pen (and before marL): the defaults start after it.
        let mut early = ParagraphTabs::DEFAULT;
        early.stops[0] = (20 * PT, TabAlignKind::Left);
        early.count = 1;
        assert_eq!(stop(&early, 36.0, 36), Some(72));
    }

    /// `paragraph_tabs` keeps a paragraph's own `a:tabLst` sorted, at most [`MAX_TAB_STOPS`] of them, and falls back to one inch for a missing or
    /// non-positive `defTabSz`.
    #[test]
    fn paragraph_tabs_sorts_the_list_and_defaults_the_interval() {
        use xenon_model::tree::{TabList, TabStop};
        let stop = |pos: i64, algn: Option<TabAlignKind>| TabStop {
            pos,
            algn,
            unknown_attrs: Vec::new(),
            at: at(),
        };
        let mut props = para_props_with_align(None);
        props.tab_lst = Some(TabList {
            stops: vec![
                stop(2_286_000, Some(TabAlignKind::Right)),
                stop(457_200, None),
                stop(-5, None),
            ],
            at: at(),
        });
        let mut para = para_with_align(None, Vec::new());
        para.props = Some(props);
        let tabs = paragraph_tabs(&para, 0);
        assert_eq!(tabs.default_emu, DEFAULT_TAB_SIZE_EMU);
        assert_eq!(
            tabs.custom(),
            &[
                (457_200, TabAlignKind::Left),
                (2_286_000, TabAlignKind::Right)
            ],
            "sorted, the negative position dropped, a missing alignment is left"
        );
        assert_eq!(paragraph_tabs(&para, 457_200).default_emu, 457_200);
        assert_eq!(paragraph_tabs(&para, -1).default_emu, DEFAULT_TAB_SIZE_EMU);
        assert_eq!(
            paragraph_tabs(&para_with_align(None, Vec::new()), 0),
            ParagraphTabs::DEFAULT
        );
    }
}
