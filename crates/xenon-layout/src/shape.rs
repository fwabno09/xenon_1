//! Text shaping (SPEC-02's own `xenon-layout` crate reference: "shaping
//! integration (rustybuzz behind the `Shaper` seam)"; dep-intake-004,
//! `docs/decisions/dep-intake-004-fonts.md`).
//!
//! **Deliberately narrow first slice**, the same posture every other
//! "first slice" in this engine has taken (ellipse-only geometry,
//! rect-only `prstGeom` fallback, single-fill-category resolvers, …):
//! [`Shaper::shape`] shapes exactly **one run** of text against **one**
//! already-loaded font, in the direction that run's own first strong
//! character calls for ([`shaping_direction_is_rtl`], UAX #9 P2/P3 --
//! this used to be left-to-right unconditionally). Still no
//! line-breaking, no multi-run composition, no complex-script
//! positioning beyond whatever rustybuzz's own default shaper plan already
//! produces for the script it auto-detects from the text. `Shaper::shape`
//! itself leaves output in the font's own design units (whatever
//! `unitsPerEm` its own `head` table declares) — [`advance_to_emu`] /
//! [`ShapedGlyph::to_emu`] (SPEC-04 LR-A3 step 3, App K B.8) now provide
//! that mapping into EMU as a sibling function, still following the same
//! "stay in the source's own unit system until the one designated
//! conversion site" discipline [`crate::math::round_emu`] enforces for
//! geometry.
//!
//! **Not wired into any render entry point yet.** This module is proven
//! at the library level only (see its own test module, using the
//! `fontations` project's shared dev-only test-font corpus), the same
//! "primitive exists, not yet reachable from the CLI" posture
//! `crate::presentation::slide_order` took before its own follow-up
//! wiring run. Wiring shaped output into actual pixels needs a real,
//! bundled production font first — a separate, still-open decision (see
//! the intake note's own "Consequences" section), not assumed here. Even
//! with EMU-space advances now available, LR-A3's remaining steps
//! (itemization/BiDi, line breaking, justification, tab stops, vertical
//! stacking — steps 1-2 and 4-7) are unimplemented; this module covers
//! only step 3.
//!
//! One narrow carve-out of step 4's own "tab stops" gap:
//! [`shapeable_text`] strips a run's own literal Tab (U+0009) characters
//! before they ever reach [`RustybuzzShaper::shape`]. Real tab-STOP-aware
//! horizontal advancement (consuming `a:pPr`'s own tab-list properties to
//! actually place the next glyph at the next stop) is still that
//! unimplemented step 4, unchanged; this only stops a tab from shaping to
//! a paintable notdef box, the real, pixel-verified bug
//! `Test_Examples/pptx/poi_45541_Footer.pptx` slide1's body placeholder
//! exposes (a paragraph whose sole run is three literal tab characters,
//! which Carlito's own cmap has no entry for, so it resolves to glyph 0 --
//! notdef, a real drawn box outline in this font -- where real
//! PowerPoint, which never draws a glyph for a whitespace/control
//! character, paints nothing at all).

use xenon_model::tree::FontFace;

/// One shaped glyph: font-design-unit position/advance data only, never
/// EMU (see this module's own doc comment). All fields are `i64` — B.2's
/// "no `f32`/`f64` on any geometry-affecting path" holds here too, even
/// though rustybuzz's own API returns `i32`: the widening happens once,
/// at this struct's own construction, never re-narrowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapedGlyph {
    /// The font's own glyph index (not a Unicode codepoint — shaping's
    /// whole job is character-to-glyph mapping, which may be 1:1, 1:many,
    /// many:1, or many:many depending on script/font).
    pub glyph_id: u32,
    /// How far the pen advances horizontally after this glyph.
    pub x_advance: i64,
    /// How far the pen advances vertically after this glyph (0 for
    /// purely horizontal text, which is all this slice ever requests).
    pub y_advance: i64,
    /// Horizontal draw-position offset from the pen, before advancing —
    /// does not itself affect the advance.
    pub x_offset: i64,
    /// Vertical draw-position offset from the pen, before advancing.
    pub y_offset: i64,
    /// The part of [`Self::x_advance`] that is the font's pair kerning with the NEXT glyph (font units, negative when the pair
    /// closes up): `x_advance` is the glyph's own advance plus this. `0` for an unkerned run, a pair this engine takes no kerning
    /// from, and any run whose kerned and plain shapings do not line up glyph for glyph. [`ShapedGlyph::to_emu`] rounds only
    /// the plain advance to a master unit and adds this at full precision, which is what PowerPoint does.
    pub x_kern: i64,
}

/// One shaped run's output: every glyph in shaped **visual** (not
/// logical) order -- for an RTL run too, since HarfBuzz itself emits a
/// right-to-left buffer's glyphs in visual, left-to-right-on-screen
/// order (see [`shaping_direction_is_rtl`]). A caller walking this list
/// while accumulating `x_advance` therefore paints either direction
/// correctly with no reversal of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedRun {
    /// The run's own glyphs, visual order.
    pub glyphs: Vec<ShapedGlyph>,
}

/// The seam `spec02.tex` names: shape `text` against `font_bytes`
/// (a whole, already-loaded OpenType/TrueType font binary — this trait
/// does no font *discovery*, matching or fallback of any kind, that is a
/// separate, later concern). `None` on any failure to shape at all
/// (unparseable/malformed font bytes) — never a panic on adversarial
/// input, the REL-REQ-5 posture every parser-adjacent intake in this
/// project takes. An empty `text` is not a failure — it shapes to an
/// empty (not `None`) glyph list.
pub trait Shaper {
    /// Shape one run, in whichever direction its own text calls for —
    /// see [`shaping_direction_is_rtl`].
    fn shape(&self, font_bytes: &[u8], text: &str) -> Option<ShapedRun>;

    /// [`Self::shape`] with the font's pair kerning switched ON (`true`, what
    /// `shape` does) or OFF (`false`). PowerPoint kerns a run only when a
    /// `kern` size is authored in its chain and the run's size reaches it
    /// (`xenon_core::text::ResolvedTextRun::kerning` has the measurement); a
    /// shaper that cannot switch it off shapes the same either way, which is
    /// this default.
    fn shape_kerned(&self, font_bytes: &[u8], text: &str, kerning: bool) -> Option<ShapedRun> {
        let _ = kerning;
        self.shape(font_bytes, text)
    }

    /// [`Self::shape_kerned`] with the pairs `except` names given back their plain advances: a kerned run keeps the font's own
    /// kerning everywhere else. A shaper that cannot tell the two apart shapes the same either way, which is this default.
    fn shape_kerned_except(
        &self,
        font_bytes: &[u8],
        text: &str,
        kerning: bool,
        except: KernExemptions,
    ) -> Option<ShapedRun> {
        let _ = except;
        self.shape_kerned(font_bytes, text, kerning)
    }
}

/// The pair kerning a substitute face applies and the face PowerPoint draws in its place does not (which bundled face gets which
/// is `xenon_core::fonts::kern_exemptions_for_font`'s to say). A pair is exempt when either of its two characters is one listed
/// here, and an exempt pair keeps the plain advances.
///
/// **Measured pair by pair, not assumed.** `TextRange.Characters(i, 1).BoundLeft` gives PowerPoint's pen position of the second
/// character of every adjacent pair the corpus's text holds (2 382 pairs in one text box at 100 pt; a kern is the distance to the
/// first character's whole-master-unit advance, and comes out a whole number of font units for all 2 374 Latin pairs), and this
/// engine's shaper gives the same pairs from the bundled face. Calibri against Carlito: the 1 200 letter pairs agree to the unit on
/// all 266 204 corpus occurrences, as do the digit, space and punctuation-and-space pairs, and the one class that does not is the
/// hyphen-minus -- Calibri (regular, bold, italic and Light alike) has NO kerning on a pair that holds one (`t-` `r-` `y-` `E-` `k-`
/// `T-` `-Y` ...), where Carlito has it on 15 corpus pairs, up to -160 font units. That moves the rest of a line such as
/// "Rucksack-Faktor: Wie viel ..." 1.1 to 1.5 px left of PowerPoint's. Arial/Liberation Sans and Times New Roman/Tinos agree on every
/// class and are not listed; Cambria/Caladea also differ on hyphen and space pairs, but taking them out is corpus-neutral (+0.013),
/// so it is not done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KernExemptions {
    /// A pair with U+002D HYPHEN-MINUS on either side.
    pub hyphen_minus: bool,
    /// EVERY pair: the face PowerPoint draws sets no kerning at all, so whatever the bundled face kerns is spurious. Lucida Sans Unicode: of
    /// the corpus's 1 829 pairs not one is kerned in PowerPoint (`measure_pair_kerning.ps1`, 100 pt), where the DejaVu Sans that stands in
    /// for it kerns 131 of them -- `Te` -348 font units, `Fo` -73, `re` -45, `ex` -36 -- on 15 500 corpus occurrences of letter pairs alone.
    pub every_pair: bool,
}

impl KernExemptions {
    /// Every pair keeps the kerning the font has.
    pub const NONE: Self = Self {
        hyphen_minus: false,
        every_pair: false,
    };

    /// Whether a pair holding `c` is exempt.
    fn exempts(self, c: char) -> bool {
        self.every_pair || (self.hyphen_minus && c == '-')
    }
}

/// Whether `text` should be shaped right-to-left: UAX #9 rules P2/P3 —
/// the direction of its own **first strong** (`L`/`R`/`AL`) character,
/// LTR when it has none at all (digits, punctuation, whitespace, or
/// empty). The same [`unicode_bidi::get_base_direction_full`] read
/// [`crate::bidi::itemize_by_bidi_level`] already uses for a paragraph's
/// own base level when `a:pPr@rtl` is absent — one rule, two callers, not
/// a second heuristic invented here.
///
/// **Why the shaper needs a direction at all.** `rustybuzz::shape`
/// hardcoded [`rustybuzz::Direction::LeftToRight`], which is not a
/// neutral default for RTL text: HarfBuzz uses the buffer direction both
/// to select the right shaping plan (RTL-only GSUB/GPOS features, mirrored
/// pair substitution) *and* to decide the output order, emitting an RTL
/// run's glyphs already in visual (left-to-right-on-screen) order. Shaped
/// LTR instead, a Hebrew or Arabic word comes back in logical order and
/// the pen — which only ever walks left to right, accumulating
/// `x_advance` — paints it mirrored.
///
/// Real fixture: `Test_Examples/pptx/lo_oox_tdf125085_WordArtFontTheme.pptx`
/// slide1 is two Hebrew runs (`lang="he-IL"`, `a:pPr@rtl="1"`), and the
/// PowerPoint export paints each word with its first authored character
/// on the **right**.
///
/// **Deliberately per-shaped-substring, not per-paragraph.** This is the
/// direction of the text actually handed to `shape()`, which is the unit
/// HarfBuzz needs one for; a paragraph's own base level (and the visual
/// reordering of several different-level runs along one line) is
/// [`crate::bidi`]/[`crate::fill::visual_line_token_runs`]' job and is
/// unchanged by this. A pure-LTR substring — every substring in every
/// Latin-script fixture — resolves `false` here and shapes byte-
/// identically to before this function existed.
#[must_use]
pub fn shaping_direction_is_rtl(text: &str) -> bool {
    unicode_bidi::get_base_direction_full(text) == unicode_bidi::Direction::Rtl
}

/// The OpenType features this engine switches **off**, against
/// `rustybuzz`'s defaults: the standard ligatures, `liga` and `clig`.
///
/// **PowerPoint does not set them.** Carlito (the bundled, Calibri-
/// compatible face) ligates `ti`, `tt`, `ff`, `fi`, `fl`, `ffi`, `ffl`,
/// `Th` and more, and `rustybuzz` applies those substitutions unasked.
/// PowerPoint's export of the same text draws the letters apart --
/// `Test_Examples/pptx/poi_customGeo.pptx` slide 5's "education" is a plain
/// `t` and `i` in the export and the joined `ti` glyph here -- and the
/// ligature glyph is 14 to 15 font units narrower than the pair it
/// replaces, so a line holding one comes out a fraction of a pixel short
/// of PowerPoint's. That fraction decides where near-edge lines break:
/// it alone keeps "the state board of education shall adopt" on one line
/// when PowerPoint wraps it.
///
/// **Measured over the whole corpus on its own** (`blur_abs` against
/// PowerPoint's exports): 775 slides change, 447 improve (-24.9 in all), 60
/// get worse (+1.4 in all, none by more than 0.17), net **-23.9**.
///
/// Only `liga` and `clig` go: `kern`, `ccmp`, `locl`, `rlig` (the *required*
/// ligatures Arabic shaping depends on) and everything else stay as
/// `rustybuzz` has them.
fn ligatures_off() -> &'static [rustybuzz::Feature] {
    static OFF: std::sync::OnceLock<Vec<rustybuzz::Feature>> = std::sync::OnceLock::new();
    OFF.get_or_init(|| {
        ["-liga", "-clig"]
            .iter()
            .filter_map(|f| f.parse::<rustybuzz::Feature>().ok())
            .collect()
    })
}

/// [`ligatures_off`] and pair kerning off too (`kern`): the features of a run PowerPoint does not kern.
fn ligatures_and_kerning_off() -> &'static [rustybuzz::Feature] {
    static OFF: std::sync::OnceLock<Vec<rustybuzz::Feature>> = std::sync::OnceLock::new();
    OFF.get_or_init(|| {
        ["-liga", "-clig", "-kern"]
            .iter()
            .filter_map(|f| f.parse::<rustybuzz::Feature>().ok())
            .collect()
    })
}

/// The [`Shaper`] this engine actually has (dep-intake-004): a thin
/// wrapper over `rustybuzz::{Face, UnicodeBuffer, shape}`. Zero fields —
/// rustybuzz's own shaping call is already a pure function of
/// (font bytes, buffer contents, direction/script/language, feature
/// list); this type exists only to give that pure function a [`Shaper`]
/// trait-object-friendly home.
#[derive(Debug, Default, Clone, Copy)]
pub struct RustybuzzShaper;

impl RustybuzzShaper {
    /// One shaping pass under `features`: the glyphs, and for each the byte offset in `text` of the character it starts at.
    fn shape_with_features(
        font_bytes: &[u8],
        text: &str,
        features: &[rustybuzz::Feature],
    ) -> Option<(Vec<ShapedGlyph>, Vec<u32>)> {
        let face = rustybuzz::Face::from_slice(font_bytes, 0)?;
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.set_direction(if shaping_direction_is_rtl(text) {
            rustybuzz::Direction::RightToLeft
        } else {
            rustybuzz::Direction::LeftToRight
        });
        let output = rustybuzz::shape(&face, features, buffer);
        let clusters = output
            .glyph_infos()
            .iter()
            .map(|info| info.cluster)
            .collect();
        let glyphs = output
            .glyph_infos()
            .iter()
            .zip(output.glyph_positions().iter())
            .map(|(info, pos)| ShapedGlyph {
                glyph_id: info.glyph_id,
                x_advance: i64::from(pos.x_advance),
                y_advance: i64::from(pos.y_advance),
                x_offset: i64::from(pos.x_offset),
                y_offset: i64::from(pos.y_offset),
                x_kern: 0,
            })
            .collect();
        Some((glyphs, clusters))
    }
}

impl Shaper for RustybuzzShaper {
    fn shape(&self, font_bytes: &[u8], text: &str) -> Option<ShapedRun> {
        self.shape_kerned(font_bytes, text, true)
    }

    fn shape_kerned(&self, font_bytes: &[u8], text: &str, kerning: bool) -> Option<ShapedRun> {
        self.shape_kerned_except(font_bytes, text, kerning, KernExemptions::NONE)
    }

    /// Pair kerning is an adjustment of the FIRST glyph's advance, and it is **split out** of it ([`ShapedGlyph::x_kern`]): a second
    /// pass with `kern` off gives each glyph's plain advance, and the difference is the kern, which [`ShapedGlyph::to_emu`] adds
    /// at full precision to the rounded plain advance, as PowerPoint does. An exempt pair keeps the plain advance and no kern.
    /// Left-to-right text only (a right-to-left run's visual order would put the pair's first glyph on the other side), and only
    /// when both passes agree on every glyph and cluster -- anything else is the kerned run as shaped, its kerns left in its
    /// advances (rounded together, as before).
    fn shape_kerned_except(
        &self,
        font_bytes: &[u8],
        text: &str,
        kerning: bool,
        except: KernExemptions,
    ) -> Option<ShapedRun> {
        let (glyphs, clusters) = Self::shape_with_features(
            font_bytes,
            text,
            if kerning {
                ligatures_off()
            } else {
                ligatures_and_kerning_off()
            },
        )?;
        let mut run = ShapedRun { glyphs };
        if !kerning || text.is_empty() || shaping_direction_is_rtl(text) {
            return Some(run);
        }
        let (plain, plain_clusters) =
            Self::shape_with_features(font_bytes, text, ligatures_and_kerning_off())?;
        if plain.len() != run.glyphs.len() || plain_clusters != clusters {
            return Some(run);
        }
        let exempt_at = |i: usize| {
            clusters
                .get(i)
                .and_then(|&c| text.get(c as usize..))
                .and_then(|rest| rest.chars().next())
                .is_some_and(|c| except.exempts(c))
        };
        for (i, (glyph, unkerned)) in run.glyphs.iter_mut().zip(&plain).enumerate() {
            if exempt_at(i) || exempt_at(i + 1) {
                glyph.x_advance = unkerned.x_advance;
            } else {
                glyph.x_kern = glyph.x_advance - unkerned.x_advance;
            }
        }
        Some(run)
    }
}

/// The text a caller should actually hand to [`Shaper::shape`] -- `text`
/// itself, unless it contains a literal Tab (U+0009), in which case every
/// Tab is dropped (never replaced with a space or anything else) before
/// shaping. rustybuzz shapes whatever codepoints it is given against the
/// font's own cmap; a font with no cmap entry for U+0009 (Carlito, the
/// bundled default, is one -- verified directly against its own cmap
/// table) resolves it to glyph 0, `.notdef`, and a real font's `.notdef`
/// is routinely a real, paintable outline (a box, in Carlito's case), not
/// an empty one. Real PowerPoint never draws a glyph for a whitespace/
/// control character at all, so a raw, unfiltered Tab reaching the shaper
/// produces a visible "tofu box" no real render ever shows -- the exact,
/// pixel-verified bug `Test_Examples/pptx/poi_45541_Footer.pptx` slide1's
/// body placeholder exposes: its third paragraph's sole run is three
/// literal Tab characters (`<a:t>\t\t\t</a:t>`), painting three empty
/// boxes side by side where real PowerPoint paints nothing.
///
/// **Deliberately narrower than real tab-stop handling**: this never
/// advances the pen to the next tab stop (`a:pPr`'s own tab-list
/// properties, LR-A3 step 4, still unimplemented anywhere in this crate --
/// this module's own doc comment) -- it only ensures a Tab never becomes a
/// paintable mark, by removing it before it can become one at all. A
/// caller after real tab-stop-aware horizontal placement still needs that
/// separate, larger feature; this is the minimal, honestly-scoped fix for
/// the narrower "never paint a visible box for a control character" bug.
/// Deliberately scoped to Tab alone, not every C0 control character --
/// Tab is the one this engine has real fixture evidence for; guessing at
/// the rest is not this function's job.
///
/// Returns a borrowed [`Cow`] unchanged for the overwhelmingly common
/// no-Tab case (no allocation), an owned, Tab-stripped copy only when
/// `text` actually contains one.
#[must_use]
pub fn shapeable_text(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('\t') {
        return std::borrow::Cow::Borrowed(text);
    }
    std::borrow::Cow::Owned(text.chars().filter(|&c| c != '\t').collect())
}

/// `a:latin`/`a:ea`/`a:cs`'s own mined `typeface` string (SPEC-01 §16's
/// [`FontFace`]) is a *name*, e.g. `"Calibri"` — never the font bytes
/// this seam needs. This function exists purely to document that gap
/// explicitly rather than leave it implicit: resolving a typeface name to
/// actual bytes is exactly the still-open "which font family to bundle,
/// and how" decision the intake note's own "Consequences" section names,
/// not something this module can do on its own. Always `None` today.
#[must_use]
pub fn resolve_font_bytes_stub(_typeface: &FontFace) -> Option<&'static [u8]> {
    None
}

/// One shaped glyph's advance/offset data converted from font-design
/// units into integer EMU (SPEC-04 LR-A3 step 3 / App K B.8's formula) —
/// the bridge between [`ShapedGlyph`]'s font-unit space and the
/// EMU-everywhere discipline the rest of this engine holds to
/// (ARCH-REQ-18; [`crate::math::round_emu`] the one rounding site).
/// Still glyph-level unit conversion only: no cluster mapping, no line
/// breaking, no positioning within a paragraph box (LR-A3 steps 4-7 —
/// separate, larger tickets), and **not wired into any render entry
/// point yet** — the same "primitive exists, not yet reachable" posture
/// this module's own doc comment already applies to [`RustybuzzShaper`]
/// itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapedGlyphEmu {
    /// Carried through unchanged from the source [`ShapedGlyph`].
    pub glyph_id: u32,
    pub x_advance: i64,
    pub y_advance: i64,
    pub x_offset: i64,
    pub y_offset: i64,
}

/// The `y_advance` of the placeholder glyph a literal Tab leaves in a shaped line ([`ShapedGlyphEmu::is_tab`]). Nothing reads a glyph's `y_advance`
/// (horizontal text only, always `0` otherwise), so it is the one field that can carry the mark without touching a struct literal anywhere; the value is
/// far from any real vertical advance and small enough that a sum of them cannot overflow.
pub const TAB_MARKER_Y_ADVANCE: i64 = 1 << 40;

impl ShapedGlyphEmu {
    /// Whether this is a Tab's placeholder (the font's space glyph, drawn as nothing): its `x_advance` is whatever the shaping stage could know -- the
    /// hanging indent's `marL` stop, else `0` -- and the line pass in `xenon-core` gives it the real distance to the next stop.
    #[must_use]
    pub fn is_tab(&self) -> bool {
        self.y_advance == TAB_MARKER_Y_ADVANCE
    }
}

/// LR-A3 step 3's own formula: `advance_EMU = round_emu(advance_units *
/// sz_centipt * 127 / upem)` — the spec's own "exact integer factor 127
/// = 12700/100" folded straight into the numerator so `round_emu` stays
/// the single rounding site (no separate `/100` step to round on its
/// own). Despite the spec naming this specifically for *advances*, the
/// formula is dimensionless unit conversion (font design units, at a
/// given point size, into EMU) — this function is applied identically to
/// [`ShapedGlyph`]'s offset fields too via [`ShapedGlyph::to_emu`], which
/// live in the same font-unit space.
///
/// `sz_centipt` is hundredths of a point (`a:rPr@sz="4400"` -> `4400`,
/// i.e. 44pt — SPEC-01 §16's own `RunProps::sz_centipt` field, same
/// name). `upem` is the font's own `unitsPerEm` (from its `head` table,
/// e.g. `rustybuzz::Face::units_per_em`, or
/// `xenon_raster::glyph::font_summary`). `upem == 0` is not a valid font
/// (OpenType requires 16..=16384) but is handled without panicking
/// regardless (returns 0), the standing "never panic on adversarial/
/// degenerate input" posture (REL-REQ-5) — `round_emu` itself would
/// otherwise divide by zero.
///
/// **App K B.15's own worked example contains an arithmetic error,
/// independently hand- and script-verified (recorded here and in
/// `docs/PROGRESS.md`, flag (l), rather than silently transcribed — same
/// posture as this crate's own `round_emu`'s documented B.46 deviation):**
/// the appendix states the advance for glyph "Q" is 1187 units at
/// `sz="4400"`, `upem=2048`, giving `round_emu(1187 * 4400 * 127 / 2048)
/// = round_emu(663,258,100 / 2048) = round_emu(323,856.49...) = 323,856
/// EMU`. The stated *inputs* actually multiply to `1187 * 4400 * 127 =
/// 663,295,600`, not the appendix's own stated `663,258,100` (verified
/// two independent ways: manual long multiplication and a standalone
/// `perl -e` recomputation), and `663,295,600 / 2048 = 323,874.8046875`,
/// which rounds half-away-from-zero to **323,875**, not 323,856. This
/// function's own test below pins the arithmetically-correct 323,875
/// value, not the appendix's stated one; App K's own B.8 recipe section
/// repeats the same wrong "323856-EMU" figure elsewhere and would need
/// the identical correction.
#[must_use]
pub fn advance_to_emu(advance_units: i64, sz_centipt: i64, upem: u16) -> i64 {
    if upem == 0 {
        return 0;
    }
    crate::math::round_emu(
        i128::from(advance_units) * i128::from(sz_centipt) * 127,
        i128::from(upem),
    )
}

/// EMU in one PowerPoint **master unit** -- 1/576 inch, 1/8 pt -- doubled,
/// because one master unit is 1587.5 EMU and this engine counts in whole
/// EMU. [`master_units_to_emu`] halves it again through
/// [`crate::math::round_emu`].
pub const MASTER_UNIT_EMU_X2: i128 = 3175;

/// A glyph advance in whole **master units** (1/8 pt): `advance_units`
/// design units at `sz_centipt` hundredths of a point, `upem` units to the
/// em, rounded half away from zero to the nearest unit.
///
/// **This is the unit PowerPoint lays text out in, and it is measured, not
/// assumed.** Rounding every glyph's advance to a whole 1/8 pt reproduces,
/// on the corpus's own PowerPoint exports:
///
/// * *which side of the box edge a near-edge line falls on.* The exact
///   measure agrees with PowerPoint on 103 of the 122 decidable line-fit
///   decisions that fall within 3 px of their limit; rounding to 1/8 pt
///   flips 13 of them, 9 toward PowerPoint's choice and 4 away. The
///   slides it fixes include `poi_customGeo` slide 5 (a line that fits by
///   0.014 px exactly and that PowerPoint wraps) and
///   `poi_2411-Performance_Up` slide 35 and `poi_60810` slide 19 (lines
///   that overflow by a fraction of a pixel exactly and that PowerPoint
///   keeps whole);
/// * *where the words of an ordinary line sit.* Across 10,451 words,
///   PowerPoint's drift from the exact layout, relative to the first word
///   of the line, follows the drift this rounding predicts with slope 0.86
///   (correlation 0.38). The same test with a grid of 1/16, 1/12, 1/10, 1/6
///   or 3/20 pt finds none (correlations -0.07 to 0.09): the unit is
///   specific, not "some coarse rounding";
/// * the corpus's total difference from PowerPoint, `blur_abs`, fell by
///   34.8 over 2,717 changed slides.
///
/// What it deliberately does **not** do: round a mark's offset or a
/// vertical advance ([`ShapedGlyph::to_emu`] keeps those exact), round
/// the box limit the line is tested against (rounding it to a master unit
/// as well changed one more decision and did not improve the agreement), or
/// round a pair's KERN: PowerPoint rounds the glyph's plain advance and adds
/// the kern at full precision ([`ShapedGlyph::x_kern`]). Its pen position of
/// every character of a Calibri 14 pt paragraph (195 characters) and of an Arial
/// 20 pt line (157) is that sum to the 0.01 pt it reports, and of a Times New
/// Roman 24 pt line (157) to within 0.015 pt, where rounding the kerned advance
/// as a whole puts a glyph up to 0.44 pt off by the end of the line.
#[must_use]
pub fn advance_to_master_units(advance_units: i64, sz_centipt: i64, upem: u16) -> i64 {
    if upem == 0 {
        return 0;
    }
    // sz_centipt / 100 pt, at 8 master units to the point.
    crate::math::round_emu(
        i128::from(advance_units) * i128::from(sz_centipt) * 8,
        i128::from(upem) * 100,
    )
}

/// `units` master units as EMU: 1587.5 EMU each, so an odd count lands on a
/// half EMU, which [`crate::math::round_emu`] takes half away from zero --
/// the one rounding site, applied once per advance.
#[must_use]
pub fn master_units_to_emu(units: i64) -> i64 {
    crate::math::round_emu(i128::from(units) * MASTER_UNIT_EMU_X2, 2)
}

impl ShapedGlyph {
    /// Convert this glyph's font-unit advance/offset fields to EMU at the
    /// given run size and font `upem`.
    ///
    /// `x_advance`, the advance along the line, is the glyph's own advance
    /// in **whole master units** ([`advance_to_master_units`]) because that
    /// is how PowerPoint measures it, **plus the pair kern at full
    /// precision** ([`Self::x_kern`] through [`advance_to_emu`]): PowerPoint
    /// rounds the plain advance and does not round the kern. The other three
    /// fields are exact conversions through [`advance_to_emu`].
    #[must_use]
    pub fn to_emu(&self, sz_centipt: i64, upem: u16) -> ShapedGlyphEmu {
        ShapedGlyphEmu {
            x_advance: master_units_to_emu(advance_to_master_units(
                self.x_advance - self.x_kern,
                sz_centipt,
                upem,
            ))
            .saturating_add(advance_to_emu(self.x_kern, sz_centipt, upem)),
            ..self.to_emu_exact(sz_centipt, upem)
        }
    }

    /// [`ShapedGlyph::to_emu`] with every field -- the advance too -- converted
    /// exactly through [`advance_to_emu`], for text PowerPoint does not lay
    /// out in master units (this engine's chart text: see the chart call
    /// sites in `xenon-core`).
    #[must_use]
    pub fn to_emu_exact(&self, sz_centipt: i64, upem: u16) -> ShapedGlyphEmu {
        ShapedGlyphEmu {
            glyph_id: self.glyph_id,
            x_advance: advance_to_emu(self.x_advance, sz_centipt, upem),
            y_advance: advance_to_emu(self.y_advance, sz_centipt, upem),
            x_offset: advance_to_emu(self.x_offset, sz_centipt, upem),
            y_offset: advance_to_emu(self.y_offset, sz_centipt, upem),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The one stop this engine implements: a hanging indent's own
    /// `marL`, reached only while the pen is still left of it.
    #[test]
    fn tab_advance_reaches_mar_l_and_nothing_else() {
        assert_eq!(tab_advance_emu(0, 457_200), 457_200);
        assert_eq!(tab_advance_emu(200_000, 457_200), 257_200);
        // Pen already at or past `marL`: no stop, no advance. This is
        // the `poi_customGeo.pptx` slide 46 case, where guessing an
        // interval instead cost 2.28 blur.
        assert_eq!(tab_advance_emu(457_200, 457_200), 0);
        assert_eq!(tab_advance_emu(900_000, 457_200), 0);
        // A paragraph with no hanging indent reaches nothing at all.
        assert_eq!(tab_advance_emu(0, 0), 0);
        // Never negative, whatever a deck authors.
        assert_eq!(tab_advance_emu(0, -457_200), 0);
    }

    /// A Tab that reaches `marL` becomes one outline-less glyph carrying
    /// exactly the advance to that stop -- so the text after it starts
    /// in the column PowerPoint puts it in.
    #[test]
    fn shape_emu_with_tabs_advances_to_the_mar_l_stop() {
        let upem = 1000u16;
        let sz = 2400i32;
        let plain = shape_emu_with_tabs(font_test_data::AHEM, "AB", sz, upem, 0)
            .expect("Ahem shapes");
        let tabbed = shape_emu_with_tabs(font_test_data::AHEM, "A	B", sz, upem, 4_000_000)
            .expect("Ahem shapes");
        assert_eq!(
            tabbed.len(),
            plain.len() + 1,
            "the Tab contributes exactly one carrier glyph: {tabbed:?}"
        );
        let plain_total: i64 = plain.iter().map(|g| g.x_advance).sum();
        let tabbed_total: i64 = tabbed.iter().map(|g| g.x_advance).sum();
        assert!(
            tabbed_total > plain_total,
            "the Tab must move the pen: {tabbed_total} vs {plain_total}"
        );
    }

    /// `shape_kerned(.., true)` is `shape`, and a shaper that cannot switch kerning off (the trait's default) shapes the same either way: the
    /// property that keeps every caller that never heard of kerning byte-identical.
    #[test]
    fn shape_kerned_with_kerning_on_is_plain_shape_and_the_default_ignores_the_flag() {
        for text in ["AV", "Hello", "To Wave", ""] {
            let plain = RustybuzzShaper
                .shape(font_test_data::AHEM, text)
                .expect("Ahem shapes");
            let on = RustybuzzShaper
                .shape_kerned(font_test_data::AHEM, text, true)
                .expect("Ahem shapes");
            assert_eq!(on, plain, "{text:?}");
            // Ahem has no kern pairs: off is the same too.
            let off = RustybuzzShaper
                .shape_kerned(font_test_data::AHEM, text, false)
                .expect("Ahem shapes");
            assert_eq!(off, plain, "{text:?} has nothing to kern in Ahem");
        }
        struct Fixed;
        impl Shaper for Fixed {
            fn shape(&self, _font_bytes: &[u8], _text: &str) -> Option<ShapedRun> {
                Some(ShapedRun {
                    glyphs: vec![ShapedGlyph {
                        glyph_id: 7,
                        x_advance: 11,
                        y_advance: 0,
                        x_offset: 0,
                        y_offset: 0,
                        x_kern: 0,
                    }],
                })
            }
        }
        assert_eq!(Fixed.shape_kerned(&[], "x", false), Fixed.shape(&[], "x"));
        assert_eq!(Fixed.shape_kerned(&[], "x", true), Fixed.shape(&[], "x"));
    }

    /// A Tab reaching no stop contributes no advance, so a paragraph whose Tabs reach nothing sets exactly as it did before Tabs were handled at all --
    /// what remains of it is a zero-advance placeholder per Tab ([`ShapedGlyphEmu::is_tab`]) for the line pass to find; every other glyph is the stripped
    /// text's, unchanged.
    #[test]
    fn shape_emu_with_tabs_is_the_old_behaviour_when_no_stop_is_reached() {
        let upem = 1000u16;
        let sz = 2400i32;
        for text in ["A	B", "			", "no tabs here"] {
            let stripped = RustybuzzShaper
                .shape(font_test_data::AHEM, &shapeable_text(text))
                .expect("Ahem shapes")
                .glyphs
                .iter()
                .map(|g| g.to_emu(i64::from(sz), upem))
                .collect::<Vec<_>>();
            let got = shape_emu_with_tabs(font_test_data::AHEM, text, sz, upem, 0)
                .expect("Ahem shapes");
            let tabs = got.iter().filter(|g| g.is_tab()).count();
            assert_eq!(
                tabs,
                text.matches('\t').count(),
                "{text:?}: one placeholder per Tab"
            );
            assert!(
                got.iter().filter(|g| g.is_tab()).all(|g| g.x_advance == 0),
                "{text:?}: and none of them moves the pen"
            );
            let visible: Vec<_> = got.into_iter().filter(|g| !g.is_tab()).collect();
            assert_eq!(visible, stripped, "{text:?} must shape as it always did");
        }
    }

    #[test]
    fn shapes_a_plain_ascii_run_into_a_nonempty_glyph_list_with_positive_advance() {
        let shaper = RustybuzzShaper;
        let run = shaper
            .shape(font_test_data::AHEM, "Hello")
            .expect("Ahem is a real, well-formed font");
        assert_eq!(
            run.glyphs.len(),
            5,
            "one glyph per ASCII letter, no ligatures in Ahem"
        );
        let total_advance: i64 = run.glyphs.iter().map(|g| g.x_advance).sum();
        assert!(
            total_advance > 0,
            "five real glyphs must advance the pen forward, got {total_advance}"
        );
        // Ahem's own defining property (the reason typography test suites
        // use it): every glyph is exactly one em wide. unitsPerEm varies
        // by font -- read it back from the same face rather than
        // hardcoding a magic number, so this assertion stays true even if
        // font-test-data ever changes Ahem's own units-per-em.
        let face = rustybuzz::Face::from_slice(font_test_data::AHEM, 0).expect("parses");
        let units_per_em = i64::from(face.units_per_em());
        for glyph in &run.glyphs {
            assert_eq!(
                glyph.x_advance, units_per_em,
                "Ahem's own defining property: every glyph advances exactly one em"
            );
        }
    }

    #[test]
    fn shapes_an_empty_string_to_an_empty_not_none_glyph_list() {
        let shaper = RustybuzzShaper;
        let run = shaper
            .shape(font_test_data::AHEM, "")
            .expect("a valid font shapes an empty run without error");
        assert!(run.glyphs.is_empty());
    }

    #[test]
    fn truncated_font_bytes_return_none_not_a_panic() {
        let shaper = RustybuzzShaper;
        // REL-REQ-5 / SPEC-14: adversarial input must never panic. This
        // is the deterministic-seeded-mutation-soak posture the intake
        // note's own "Fuzz targets" section names as the interim
        // discharge pending a real libFuzzer target.
        //
        // Empirically probed first (not guessed): Ahem's own bytes are
        // highly redundant (near-identical square glyph outlines), so
        // `Face::from_slice` on a half-length truncation still succeeds
        // -- every required table happens to fit in the first half. A
        // quarter-length truncation genuinely fails, confirmed by direct
        // probe before this assertion was written.
        let quarter = &font_test_data::AHEM[..font_test_data::AHEM.len() / 4];
        assert!(shaper.shape(quarter, "Hello").is_none());
        assert!(shaper.shape(&font_test_data::AHEM[..16], "Hello").is_none());
        assert!(shaper.shape(&[], "Hello").is_none());
    }

    #[test]
    fn a_second_independent_font_shapes_differently_than_ahem() {
        // Not just "Ahem happens to work" -- a second, structurally
        // different real font (Tinos, an Arial-metric-compatible open
        // font, also from the fontations project's own test corpus)
        // proves this seam is genuinely reading each font's own tables,
        // not returning some Ahem-specific hardcoded shape.
        let shaper = RustybuzzShaper;
        let ahem_run = shaper
            .shape(font_test_data::AHEM, "A")
            .expect("Ahem parses");
        let tinos_run = shaper
            .shape(font_test_data::TINOS_SUBSET, "A")
            .expect("Tinos parses");
        assert_eq!(ahem_run.glyphs.len(), 1);
        assert_eq!(tinos_run.glyphs.len(), 1);
        assert_ne!(
            ahem_run.glyphs[0].x_advance, tinos_run.glyphs[0].x_advance,
            "two structurally different real fonts must not shape 'A' to the same advance \
             width by coincidence -- if they do, something is reading only one font"
        );
    }

    #[test]
    fn advance_to_emu_matches_the_arithmetically_correct_b15_worked_example() {
        // App K B.15's own worked example ("Q" glyph, upem=2048,
        // sz="4400" i.e. 44pt) states round_emu(1187*4400*127/2048) =
        // 323,856 EMU, but 1187*4400*127 = 663,295,600, not the
        // appendix's own stated 663,258,100 -- see advance_to_emu's own
        // doc comment for the full two-independent-method
        // recomputation. This test pins the arithmetically correct
        // value, 323,875, not the appendix's stated 323,856.
        assert_eq!(advance_to_emu(1187, 4400, 2048), 323_875);
    }

    #[test]
    fn advance_to_emu_upem_zero_returns_zero_not_a_panic() {
        // REL-REQ-5: a degenerate/adversarial upem must never reach
        // round_emu's own division-by-zero panic path.
        assert_eq!(advance_to_emu(1000, 1800, 0), 0);
        assert_eq!(advance_to_emu(0, 0, 0), 0);
    }

    #[test]
    fn advance_to_emu_is_symmetric_under_negation_of_the_advance() {
        assert_eq!(
            advance_to_emu(-1187, 4400, 2048),
            -advance_to_emu(1187, 4400, 2048)
        );
    }

    #[test]
    fn advance_to_emu_real_shaped_ahem_glyph_matches_a_from_scratch_algebraic_check() {
        // Ahem's defining property (already proven by this module's own
        // shaping tests above): every glyph's x_advance equals the
        // font's own units_per_em exactly. That makes advance_to_emu's
        // formula simplify algebraically: round_emu(upem * sz_centipt *
        // 127, upem) is an *exact* division (upem cancels) = sz_centipt
        // * 127, with zero remainder -- true for any real upem value,
        // not just this one. This gives a from-scratch, independent way
        // to check the real end-to-end shaping -> EMU path without
        // re-deriving the same round_emu call the function itself makes.
        let shaper = RustybuzzShaper;
        let run = shaper
            .shape(font_test_data::AHEM, "A")
            .expect("Ahem parses");
        assert_eq!(run.glyphs.len(), 1);
        let face = rustybuzz::Face::from_slice(font_test_data::AHEM, 0).expect("parses");
        let upem = u16::try_from(face.units_per_em()).expect("a real font's upem fits u16");
        assert_eq!(
            run.glyphs[0].x_advance,
            i64::from(upem),
            "Ahem's own defining property"
        );
        let sz_centipt = 1800i64; // 18pt
        let converted = run.glyphs[0].to_emu(sz_centipt, upem);
        assert_eq!(
            converted.x_advance,
            sz_centipt * 127,
            "advance_units == upem makes round_emu's own division exact (upem cancels), \
             independent of round_emu's rounding behavior entirely"
        );
        assert_eq!(converted.glyph_id, run.glyphs[0].glyph_id);
    }

    #[test]
    fn advance_to_emu_real_shaped_multi_glyph_ahem_run_all_convert_to_the_same_positive_emu() {
        let shaper = RustybuzzShaper;
        let run = shaper
            .shape(font_test_data::AHEM, "AAA")
            .expect("Ahem parses");
        assert_eq!(run.glyphs.len(), 3);
        let face = rustybuzz::Face::from_slice(font_test_data::AHEM, 0).expect("parses");
        let upem = u16::try_from(face.units_per_em()).expect("a real font's upem fits u16");
        let sz_centipt = 1800i64;
        let emus: Vec<i64> = run
            .glyphs
            .iter()
            .map(|g| g.to_emu(sz_centipt, upem).x_advance)
            .collect();
        assert!(emus[0] > 0);
        assert!(
            emus.iter().all(|&e| e == emus[0]),
            "Ahem: every glyph is exactly one em wide, so every converted EMU advance \
             must be identical too: {emus:?}"
        );
    }

    #[test]
    fn shapeable_text_returns_the_input_borrowed_unchanged_when_it_has_no_tab() {
        let text = "Removing financing obstacles";
        match shapeable_text(text) {
            std::borrow::Cow::Borrowed(s) => assert_eq!(s, text),
            std::borrow::Cow::Owned(_) => {
                panic!("a tab-free string must not allocate an owned copy")
            }
        }
    }

    #[test]
    fn shapeable_text_strips_every_tab_and_preserves_every_other_character_in_order() {
        // The exact real fixture case: Test_Examples/pptx/poi_45541_Footer.pptx
        // slide1's body placeholder third paragraph, `<a:t>\t\t\t</a:t>`.
        assert_eq!(shapeable_text("\t\t\t").as_ref(), "");
        assert_eq!(shapeable_text("a\tb\tc").as_ref(), "abc");
        assert_eq!(
            shapeable_text("\tleading and trailing\t").as_ref(),
            "leading and trailing"
        );
        // A literal space is not a Tab -- it must survive untouched.
        assert_eq!(shapeable_text("a b\tc d").as_ref(), "a bc d");
    }

    #[test]
    fn shapeable_text_owned_case_still_allocates_only_when_a_tab_is_actually_present() {
        match shapeable_text("has\ta tab") {
            std::borrow::Cow::Owned(s) => assert_eq!(s, "hasa tab"),
            std::borrow::Cow::Borrowed(_) => {
                panic!("a tab-containing string must return an owned, filtered copy")
            }
        }
    }

    // ---------------------------------------------------------------
    // PowerPoint lays text out in whole *master units* (1/576 inch =
    // 1/8 pt = 1587.5 EMU): every glyph's advance is a whole number of
    // them. The evidence is in `docs/PROGRESS.md`; the pins below are the
    // arithmetic of the rule, on the real Carlito advances the corpus
    // measured it with.
    // ---------------------------------------------------------------

    fn glyph_with_advance(x_advance: i64) -> ShapedGlyph {
        ShapedGlyph {
            glyph_id: 7,
            x_advance,
            y_advance: 0,
            x_offset: 0,
            y_offset: 0,
            x_kern: 0,
        }
    }

    #[test]
    fn to_emu_puts_a_glyph_advance_on_the_master_unit_grid() {
        // Carlito 'e' is 1019/2048 em. At 18pt an em is 144 master units,
        // so the advance is 71.648 of them and PowerPoint sets 72:
        // 72 x 1587.5 EMU = 114,300 EMU exactly. Unrounded it would be
        // 113,742.
        assert_eq!(
            glyph_with_advance(1019).to_emu(1800, 2048).x_advance,
            114_300
        );
        // The space, 463/2048 em, is 32.555 master units -> 33, i.e.
        // 52,387.5 EMU, which `round_emu` takes half away from zero.
        assert_eq!(glyph_with_advance(463).to_emu(1800, 2048).x_advance, 52_388);
        // An advance already on the grid does not move: Ahem's em at
        // 18pt is exactly 144 master units.
        assert_eq!(
            glyph_with_advance(2048).to_emu(1800, 2048).x_advance,
            228_600
        );
    }

    #[test]
    fn to_emu_leaves_offsets_and_the_vertical_advance_in_exact_emu() {
        // Only the advance along the line is a layout quantity PowerPoint
        // rounds; a mark's offset and a vertical advance keep the exact
        // conversion.
        let g = ShapedGlyph {
            glyph_id: 7,
            x_advance: 1019,
            y_advance: 500,
            x_offset: 100,
            y_offset: -50,
            x_kern: 0,
        };
        let e = g.to_emu(1800, 2048);
        assert_eq!(e.y_advance, advance_to_emu(500, 1800, 2048));
        assert_eq!(e.x_offset, advance_to_emu(100, 1800, 2048));
        assert_eq!(e.y_offset, advance_to_emu(-50, 1800, 2048));
        assert_ne!(e.x_advance, advance_to_emu(1019, 1800, 2048));
    }

    /// PowerPoint rounds a glyph's plain advance to a master unit and then adds the pair kern at full precision, in font units:
    /// `tools/ppt-calibration/measure_char_lefts.ps1` reads its pen position of every character of a 195-character Calibri 14 pt
    /// paragraph, and this rule gives each of them to 0.01 pt where rounding the kerned advance (what this engine did) is off by
    /// up to 0.44 pt along the line. Carlito 'T' is 998 units plain and 838 kerned before 'a': 998 -> 54.58 master units -> 55 =
    /// 87,312.5 EMU, and the kern is -160 x 14 pt / 2048 = -1.09375 pt = -13,890.6 EMU: 5.78125 pt between the two pen positions,
    /// where the kerned advance rounded would be 46 units = 5.75 pt.
    #[test]
    fn to_emu_rounds_the_plain_advance_and_adds_the_pair_kern_at_full_precision() {
        let kerned = ShapedGlyph {
            x_advance: 838,
            x_kern: -160,
            ..glyph_with_advance(0)
        };
        let e = kerned.to_emu(1400, 2048);
        assert_eq!(e.x_advance, 87_313 - 13_891);
        // The same glyph with the kern folded into its advance (no `x_kern`) is the old, rounded-together answer.
        assert_eq!(glyph_with_advance(838).to_emu(1400, 2048).x_advance, 73_025);
        assert_ne!(e.x_advance, 73_025);
        // No kern, no difference.
        assert_eq!(glyph_with_advance(998).to_emu(1400, 2048).x_advance, 87_313);
        // The exact conversion does not care how the advance splits.
        assert_eq!(
            kerned.to_emu_exact(1400, 2048).x_advance,
            advance_to_emu(838, 1400, 2048)
        );
    }

    #[test]
    fn to_emu_x_advance_is_symmetric_and_degenerate_safe() {
        assert_eq!(
            glyph_with_advance(-1019).to_emu(1800, 2048).x_advance,
            -glyph_with_advance(1019).to_emu(1800, 2048).x_advance
        );
        assert_eq!(glyph_with_advance(1019).to_emu(1800, 0).x_advance, 0);
        assert_eq!(glyph_with_advance(0).to_emu(1800, 2048).x_advance, 0);
    }

    #[test]
    fn a_master_unit_is_one_576th_of_an_inch() {
        // 914,400 EMU to the inch; 576 master units to the inch.
        assert_eq!(MASTER_UNIT_EMU_X2 * 576, 914_400 * 2);
        assert_eq!(master_units_to_emu(576), 914_400);
        assert_eq!(
            master_units_to_emu(8),
            12_700,
            "8 master units are one point"
        );
    }

    #[test]
    fn advance_to_master_units_rounds_to_the_nearest_unit_half_away_from_zero() {
        // 1019/2048 em at 18pt (144 units to the em) = 71.648 -> 72.
        assert_eq!(advance_to_master_units(1019, 1800, 2048), 72);
        // An exact half: 105/1000 em at 12.5pt (100 units to the em) is
        // 10.5 units, taken away from zero in both directions.
        assert_eq!(advance_to_master_units(105, 1250, 1000), 11);
        assert_eq!(advance_to_master_units(-105, 1250, 1000), -11);
        // Just under a half stays down.
        assert_eq!(advance_to_master_units(104, 1250, 1000), 10);
        assert_eq!(advance_to_master_units(0, 1800, 2048), 0);
        assert_eq!(
            advance_to_master_units(1000, 1800, 0),
            0,
            "upem 0 never divides"
        );
    }

    #[test]
    fn master_units_to_emu_takes_an_odd_count_half_away_from_zero() {
        assert_eq!(master_units_to_emu(1), 1_588); // 1587.5
        assert_eq!(master_units_to_emu(2), 3_175);
        assert_eq!(master_units_to_emu(-1), -1_588);
        assert_eq!(master_units_to_emu(0), 0);
    }
}


/// How far a literal Tab advances the pen, in EMU — **the hanging
/// indent's own `marL` stop, and nothing else**.
///
/// `a:pPr@marL` with a negative `@indent` puts a paragraph's first line
/// at `marL + indent` and every later line at `marL`, and the Tab real
/// decks write between the two is how that first line's text reaches the
/// same column as the rest. Measured in PowerPoint's own 96-DPI export
/// of `Test_Examples/pptx/poi_customGeo.pptx` slide 25, whose
/// `Q:<Tab>Will the common core...` paragraph authors `marL="457200"
/// indent="-457200"`: the `Q:`/`A:` labels start at x=83 and the text
/// after the Tab starts at x=132, i.e. at `83 + 457200/9525 = 131`.
/// LibreOffice puts it at 132 too.
///
/// **A Tab that reaches no stop advances nothing**, which is this
/// engine's existing behavior, and that is a deliberate refusal to
/// guess rather than an oversight. The obvious next rule -- "otherwise
/// the next multiple of the default one-inch interval" -- was
/// implemented, measured, and **withdrawn**: `poi_customGeo.pptx` slide
/// 46 authors `Field testing:<Tab>2012-2013` with `marL="342900"`, so
/// its pen is already past `marL` when the Tab arrives, and PowerPoint
/// puts the date at 335px from the text origin -- not at any multiple of
/// 96px. The stop is really the `<a:tabLst><a:tab pos="3200400"/>` that
/// paragraph authors (3200400 EMU = 336px, the measured column). Guessing
/// the interval instead moved that slide 3.545 -> 5.825 blur, because the
/// invented advance also pushed the line past its own wrap width.
///
/// **`a:tabLst` is therefore the honest next step, not an interval.**
/// Exactly 3 paragraphs in this corpus author one, all three on that
/// slide; until their stops are read, those rows keep running their text
/// together exactly as they do today, and no other paragraph is touched.
#[must_use]
pub fn tab_advance_emu(pen_emu: i64, mar_l_emu: i64) -> i64 {
    if mar_l_emu > pen_emu {
        mar_l_emu - pen_emu
    } else {
        0
    }
}

/// Shape `text` into EMU glyphs **with each of its Tabs left as a placeholder** ([`ShapedGlyphEmu::is_tab`]), advanced to the hanging indent's `marL`
/// stop where one is reached.
///
/// [`shapeable_text`] removes a Tab outright so it can never become a paintable box, which is correct about the mark and wrong about the space:
/// PowerPoint paints no glyph for a Tab *and* moves the pen to the next stop. This keeps the first half and adds the second.
///
/// **The Tab is carried by the font's own SPACE glyph**, re-advanced to the stop. A space has no outline, so painting it draws exactly the nothing a Tab
/// must draw, while staying an ordinary glyph to every downstream consumer -- and in particular not glyph 0, whose `.notdef` box is the very mark
/// [`shapeable_text`] exists to keep off the page. It is ALWAYS there, even where the stop it can know of is none (advance `0`): the line pass that
/// knows the pen's real position, the paragraph's tab list and its default interval (`xenon-core`'s `expand_tab_stops`) finds it by
/// [`ShapedGlyphEmu::is_tab`] and sets the real advance. A face whose space cannot be shaped (REL-REQ-5; never true of the bundled families) leaves no
/// placeholder, and so no Tab.
///
/// `pen_emu` is measured from the start of `text`, so the `marL` stop is exact whenever `text` begins at its line's own text origin.
#[must_use]
pub fn shape_emu_with_tabs(
    font_bytes: &[u8],
    text: &str,
    sz_centipt: i32,
    upem: u16,
    mar_l_emu: i64,
) -> Option<Vec<ShapedGlyphEmu>> {
    shape_emu_with_tabs_kerned(font_bytes, text, sz_centipt, upem, mar_l_emu, true)
}

/// [`shape_emu_with_tabs`] with the run's own kerning decision ([`Shaper::shape_kerned`]).
#[must_use]
pub fn shape_emu_with_tabs_kerned(
    font_bytes: &[u8],
    text: &str,
    sz_centipt: i32,
    upem: u16,
    mar_l_emu: i64,
    kerning: bool,
) -> Option<Vec<ShapedGlyphEmu>> {
    shape_with_tab_markers(
        text,
        |s: &str| -> Option<Vec<ShapedGlyphEmu>> {
            Some(
                RustybuzzShaper
                    .shape_kerned(font_bytes, &shapeable_text(s), kerning)?
                    .glyphs
                    .iter()
                    .map(|g| g.to_emu(i64::from(sz_centipt), upem))
                    .collect(),
            )
        },
        mar_l_emu,
    )
}

/// `text` shaped segment by segment (`shape_segment` shapes one Tab-free piece), a Tab placeholder ([`ShapedGlyphEmu::is_tab`]) between every two:
/// [`shape_emu_with_tabs_kerned`]'s own loop, for callers whose shaping is not a plain `shape_kerned` (the exemptions of a substitute face, a run's
/// tracking). Text with no Tab is `shape_segment(text)` untouched.
#[must_use]
pub fn shape_with_tab_markers(
    text: &str,
    mut shape_segment: impl FnMut(&str) -> Option<Vec<ShapedGlyphEmu>>,
    mar_l_emu: i64,
) -> Option<Vec<ShapedGlyphEmu>> {
    if !text.contains('\t') {
        return shape_segment(text);
    }
    let space = shape_segment(" ")?.into_iter().next();
    let mut out: Vec<ShapedGlyphEmu> = Vec::new();
    let mut pen_emu = 0i64;
    let mut first = true;
    for segment in text.split('\t') {
        if !first {
            if let Some(space) = space {
                let advance = tab_advance_emu(pen_emu, mar_l_emu);
                out.push(ShapedGlyphEmu {
                    x_advance: advance,
                    y_advance: TAB_MARKER_Y_ADVANCE,
                    x_offset: 0,
                    y_offset: 0,
                    ..space
                });
                pen_emu = pen_emu.saturating_add(advance);
            }
        }
        first = false;
        for g in shape_segment(segment)? {
            pen_emu = pen_emu.saturating_add(g.x_advance);
            out.push(g);
        }
    }
    Some(out)
}
