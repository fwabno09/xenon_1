//! SPEC-04 LR-A1 step 3, **color property category**: theme color scheme
//! (`a:clrScheme`), the master's `p:clrMap`, per-shape solid-fill *base*
//! color resolution (`p:spPr/a:solidFill/{a:schemeClr,a:srgbClr,
//! a:sysClr,a:prstClr}`), and now the full LR-A2 color-*transform*
//! pipeline (`a:alpha`/`a:alphaMod`/`a:alphaOff`/`a:tint`/`a:shade`/
//! `a:lumMod`/`a:lumOff`/`a:satMod`/`a:hueMod`) via [`xenon_layout::color`]
//! â€” this module's job is finding *which* base color and *which* ordered
//! transform chain a shape's XML declares (raw-XML/string reading, this
//! crate's established stopgap posture); the transform *math* itself is
//! `xenon-layout::color::apply_color_transforms`, a pure function with no
//! XML awareness (LR-INV-1), reused unchanged from here and from any
//! future typed-model read path.
//!
//! **Recorded scope note (same posture as [`crate::presentation`]):**
//! none of `a:clrScheme`, `p:clrMap`, or `a:solidFill` are in
//! `xenon-model`'s P0 typed subset â€” theme parts aren't lifted at all,
//! and a shape's `p:spPr` fill/line properties stay in its `UnknownBag`.
//! This module reads them directly: the theme/clrMap readers walk raw
//! XML (same pattern as [`crate::presentation::slide_size_emu`]); the
//! fill reader scans a shape's already-captured `p:spPr` `UnknownBag`
//! entries for the one whose local element name is `solidFill`, rather
//! than re-parsing the part's XML a second time â€” the bag already holds
//! that exact byte span verbatim (IO-REQ-25). A future `xenon-model`
//! ticket that properly types these (theme lift, `a:ln`/fill attribute-
//! lift tables) should retire this module's raw-XML half in favor of
//! typed fields; the resolution *logic* (clrMap indirection, scheme
//! lookup, transform-chain application) stays useful regardless of where
//! the raw values come from.
//!
//! **Also reads `p:style/a:fillRef`** (the style-matrix reference most
//! real-world shapes actually use, rather than a direct
//! `p:spPr/a:solidFill` â€” [`shape_style_fill_ref`] +
//! [`fill_style_slot_phclr_ops`] + [`resolve_shape_fill_full`]):
//! only the common "plain `phClr` solid fill" style-list-entry shape is
//! resolved; a gradient/pattern entry, or a non-`phClr` color inside the
//! entry, is deliberately left unresolved (recorded as present but
//! unsupported, not silently treated as no-fill). The `a:fillRef`'s own
//! transform-child ops (e.g. `<a:fillRef idx="2"><a:schemeClr
//! val="accent1"><a:shade val="50000"/></a:schemeClr></a:fillRef>` â€” a
//! pattern real POI/PowerPoint-authored decks use routinely) are read
//! and applied; **the style-list entry's own transform ops on its
//! `phClr` placeholder are now composed in too** (twenty-fifth run,
//! closing the gap the eleventh run's own Done entry first flagged):
//! `a:fmtScheme/a:fillStyleLst`'s `idx`-th entry commonly wraps
//! `<a:schemeClr val="phClr">` in its own `a:shade`/`a:satMod`/etc.
//! children (the real, widely-deployed Office default theme's
//! `a:lnStyleLst` idx-1 entry is exactly this shape, `<a:shade
//! val="95000"/><a:satMod val="105000"/>` â€” found in well over half of
//! `Test_Examples/pptx`'s themes). Per DrawingML's style-matrix
//! semantics, substituting `phClr` means substituting the *entire*
//! `a:fillRef`/`a:lnRef` color reference (base color plus its own already-
//! applied ops), and the wrapping `a:schemeClr val="phClr"` element's own
//! child ops then apply *on top of* that substituted value, not
//! independently of it â€” so composing the two op chains (fillRef/lnRef's
//! own ops first, in authored order, then the fmtScheme entry's own ops,
//! also in authored order) onto the *same* base color via one
//! [`apply_color_transforms`] call is mathematically exactly this
//! substitution ([`fill_style_slot_phclr_ops`]/
//! [`line_style_slot_phclr_ops`] extract the entry's own ops
//! structurally, since the theme tree is already a parsed [`RawTree`]
//! here, not raw shape bytes needing [`color_transform_ops`]'s text
//! scan). [`fill_style_slot_is_phclr_solid`] (the boolean predicate) is
//! kept, now defined in terms of the ops-returning function.
//!
//! **Fill *inheritance* through the placeholder chain**
//! ([`resolve_slide_fills_with_chain`]): a shape with a `p:ph` link and no
//! own fill (direct or style-referenced) resolves the matching layout,
//! then master, placeholder's own fill instead of "no fill" â€” LR-A1 step
//! 3's fill/style property category, the same matching/level-walk rule
//! the geometry category already uses
//! ([`xenon_layout::placeholder::resolve_placeholder_property`], reused
//! here rather than re-implemented). [`resolve_slide_fills`] (no chain) is
//! kept unchanged alongside it, same coexistence as
//! `xenon_layout::scene::resolve_scene`/`resolve_scene_with_chain`.
//!
//! **Also reads line/stroke color** ([`shape_line_solid_fill`] +
//! [`shape_style_line_ref`] + [`line_style_slot_is_phclr_solid`] +
//! [`resolve_shape_line_color_full`]): `a:lnRef`'s the exact sibling
//! mechanism to `a:fillRef` (SPEC-04 LR-A1's combined "fill/line/effect"
//! property category, LR-REQ-20's "style refs into
//! Fill/Line/EffectStyleLists"), so this reuses the identical
//! `color_ref_in`/`apply_color_transforms` machinery: a shape's own
//! direct `p:spPr/a:ln/a:solidFill` wins if present; otherwise
//! `p:style/a:lnRef` resolves through the theme's `a:lnStyleLst` when
//! that slot is a plain `phClr` solid fill (same restriction as the fill
//! case â€” a gradient/pattern line fill, or a non-`phClr` color, is
//! recorded as present but unsupported). **Line color *inheritance*
//! through the placeholder chain** ([`resolve_slide_strokes_with_chain`],
//! twenty-first run): the fill category's own `resolve_slide_fills_with_
//! chain` (seventeenth run) sibling for the line/stroke category â€” a
//! placeholder shape with no line color of its own (direct or style-
//! referenced) now inherits its matching layout, then master, placeholder
//! shape's own line color, reusing `xenon_layout::placeholder::
//! resolve_placeholder_property` exactly as the fill category does.
//! [`resolve_slide_strokes`] (no chain) is kept unchanged alongside it.
//!
//! **`p:clrMapOvr` (SPEC-04 LR-REQ-16)**: a slide's or slideLayout's own
//! color-map override (`<a:overrideClrMapping .../>`, the same twelve
//! `p:clrMap` attributes) or explicit non-override
//! (`<a:masterClrMapping/>`) resolves via [`read_clr_map_ovr`] +
//! [`effective_clr_map`], composed into one **chained** map by
//! [`effective_clr_map_chained`]: the slide's own override, else its
//! layout's, else the slideMaster's `p:clrMap`.
//!
//! The thirty-seventh run landed this half-wired, and both halves of what
//! it deferred turned out to be load-bearing. It (a) read
//! `<a:masterClrMapping/>` as "bind to the master, skipping my layout"
//! and applied each part's own override only to that part's own content,
//! and (b) wired it into [`resolve_slide_background`] alone, leaving every
//! shape fill, stroke, text-run and gradient color on the slide resolving
//! through the raw master-derived map -- on the strength of a corpus scan
//! that concluded no file in `Test_Examples` exercised a visible
//! difference. That conclusion was wrong.
//! `Test_Examples/pptx/lo_sd_layout-clrmap-override.pptx` authors
//! `<a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" .../>`
//! on its *layout* and `<a:masterClrMapping/>` on its *slide*, and real
//! PowerPoint renders that slide inverted -- black ground, white `tx1`
//! text, a black `bg1`-filled rectangle -- while this renderer painted
//! the un-inverted map, wrong in 97% of pixels (fidelity score 573,
//! SSIM 0.019, the worst fixture in the corpus by a factor of four).
//!
//! So `<a:masterClrMapping/>` means "I declare no override of my own" and
//! falls through to what the part inherits, and
//! [`crate::render::resolve_slide_scene_with_theme`] now hoists the
//! chained map once and hands it to *every* color category, keeping the
//! raw master map only for the three `p:bg` chains, which walk
//! slide/layout/master themselves and apply each level's own effective map
//! per level. Two properties keep this from disturbing decks that author
//! no override: [`effective_clr_map_chained`] returns `master_map`
//! unchanged when neither part overrides, and slots an override leaves
//! untouched still fall back per-slot.
//!
//! One related fix travels with it. [`resolve_slide_background`]'s
//! fallback conflated "no level authors a `p:bg` at all" (the spec's
//! implicit default, which is `bg1` through the effective map -- black
//! under this fixture's override) with "a `p:bg` is authored but this
//! renderer cannot resolve it yet" (an honest unresolved, where opaque
//! white stays the conservative placeholder). [`has_authored_bg`] now
//! tells them apart; `poi_themes.pptx` slide9's unresolvable `p:bgRef`
//! into a `blipFill` style slot is the second case and is pinned
//! unchanged in `render_e2e.rs`.
//!//! **`a:objectDefaults` (SPEC-04 LR-A1 step 4, LR-REQ-21), this run**: a
//! generic shape's own theme-wide default fill â€” `a:theme/a:objectDefaults/
//! a:spDef`, ECMA's `CT_ObjectStyleDefaults`' shape-category default
//! definition â€” now sits between the placeholder chain (step 3,
//! [`resolve_slide_fills_with_chain`]) and this engine's own hard-coded
//! fallback (step 5) for the fill/line/effect property category's fill
//! sub-category: [`resolve_object_defaults_fill`] resolves `a:spDef`'s own
//! direct `a:spPr/a:solidFill` first ([`object_defaults_direct_fill`]),
//! falling back to `a:spDef/a:style/a:fillRef`'s style-matrix indirection
//! ([`object_defaults_style_fill_ref`] + [`fill_style_slot_phclr_ops`],
//! composed exactly like [`resolve_shape_fill_full`]'s own style-ref
//! branch) â€” PowerPoint's own built-in themes' real-world convention,
//! never a bare direct fill. Wired into [`collect_fills_with_chain`] as a
//! whole-chain-final fallback for **non-placeholder** shapes only (tried
//! once per such shape, after its own direct/style-ref fill already
//! failed), so it reaches every real caller through
//! [`resolve_slide_fills_with_chain`] (`crate::render`'s own fill-
//! resolution entry point) without that module needing any change of its
//! own. A shape's own direct-but-unresolved fill (`a:grpFill` aside,
//! `a:blipFill`/`a:pattFill`/`a:noFill`/an unresolvable `a:gradFill`) still
//! suppresses this tier exactly as it already suppresses the placeholder
//! chain ([`shape_has_any_direct_fill`]) â€” an authored, if unresolved,
//! direct choice must never be overridden by a theme-wide default either.
//! **A shape with a `p:ph` placeholder link never reaches this tier at
//! all, even once its own whole slide->layout->master chain (step 3)
//! resolves nothing** â€” real-file-caught on `Test_Examples/pptx/
//! lo_sd_tdf89927.pptx` slide1 (a `p:ph type="title"` whose own `p:spPr`
//! and matching slideLayout/slideMaster placeholders are *all* completely
//! fill-less): `a:objectDefaults/a:spDef` documents a brand-new *plain*
//! autoshape's default style, not a placeholder fallback, and applying it
//! to that shape fabricated a plausible accent color real PowerPoint never
//! shows (it renders that shape with no fill at all). See
//! [`collect_fills_with_chain`]'s own doc comment for the full account.
//! **Purely additive**: every existing theme fixture in this module's own
//! test suite, and (per a real scan of this project's own `Test_Examples/
//! pptx` corpus's `theme1.xml` parts) the overwhelming majority of real-
//! world themes, carry either no `a:objectDefaults` at all or a bare
//! self-closing `<a:objectDefaults/>` (LibreOffice's own exporter's
//! convention) â€” [`resolve_object_defaults_fill`] returns `None` for both,
//! so this tier can only ever turn a previously-`None` fill result into
//! `Some`, never change one that already resolved. **Scope, deliberately
//! narrow**: only the fill sub-category (`a:spDef`) is wired; `a:lnDef`
//! (connector-shape line defaults) and `a:txDef` (text-box body/list-style
//! defaults), and the no-placeholder-chain [`resolve_slide_fills`]/
//! [`resolve_shape_fill_full`] entry points, are left for a follow-up
//! slice.
//!
//! **Deliberately out of scope, still**: `a:pattFill`/`a:blipFill` shape
//! fills (only `a:solidFill` is read directly here; `a:gradFill` is
//! [`resolve_slide_gradient_fills`]'s own separate function, not this
//! one's; `a:noFill` and anything else resolve to "no fill", same as
//! absent); `a:ln`'s own non-color properties (`@w` width, `cap`, `cmpd`,
//! dash pattern, arrow
//! heads â€” only the stroke *color* is resolved; the raster stroke width
//! stays the existing hardcoded 1px hairline default regardless); of
//! LR-A2/App K B.7's
//! nine documented color-transform ops, all nine are read and applied
//! ([`xenon_layout::color::ColorTransformOp`]), as are `a:gamma` and
//! `a:invGamma`, `a:hueOff` and `a:satOff` â€” the last four sit
//! outside B.7's documented nine but
//! are read here anyway because PowerPoint's own binary-`.ppt` converter
//! wraps legacy `a:shade` in them, and skipping them silently turns a
//! linear-light `a:shade` into a visibly wrong color (see
//! `xenon_layout::color`'s module docs). A transform-child element
//! outside those thirteen (`a:comp`, `a:gray`,
//! `a:red`/`a:redMod`/`a:redOff` and the green/blue equivalents â€” real
//! ECMA-376 elements, just outside v0.1's documented math) is still
//! silently skipped by [`color_transform_ops`], not diagnosed: a
//! documented scope gap, not a parse failure.

use xenon_layout::color::{
    apply_color_transforms, ColorTransformOp, GradientInterpolation, ResolvedColor,
    ResolvedGradientStop,
};
use xenon_layout::math::EMU_PER_PX_AT_SCALE_1;
use xenon_model::package::Package;
use xenon_model::tree::{ShapeNode, ShapeTree};
use xenon_raster::backend::{DashPattern, LineCap, LineEndArrows, LineJoin, StrokeStyle};
use xenon_raster::light3d::{Bevel3d, BevelPreset, LightRig, Shape3dPaint, SurfaceMaterial};
use xenon_xml::emit::UnknownBag;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawAttr, RawKind, RawTree};

/// One resolved sRGB *base* color, 8 bits per channel, no alpha â€” this is
/// the theme-scheme/clrMap swatch representation (`a:clrScheme` rows,
/// `a:srgbClr`/`a:sysClr@lastClr` direct values); it is *not* the type a
/// fully color-transform-resolved shape fill produces (that is
/// [`xenon_layout::color::ResolvedColor`], which carries alpha too, via
/// [`resolve_shape_fill`]/[`resolve_shape_fill_full`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

/// `a:clrScheme`'s twelve named slots, in ECMA-376 order (`a:dk1`
/// through `a:folHlink`). A slot is `None` when the theme's row for it
/// is missing or unparseable â€” a malformed theme degrades that slot to
/// unresolvable, not a fabricated color.
const SCHEME_SLOTS: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// A theme's resolved color scheme.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ColorScheme {
    rgb: [Option<Rgb>; 12],
}

impl ColorScheme {
    /// The resolved color for a direct scheme slot name (`"dk1"`,
    /// `"accent3"`, â€¦). `None` for an unknown name or an unparsed slot.
    #[must_use]
    pub fn slot(&self, name: &str) -> Option<Rgb> {
        SCHEME_SLOTS
            .iter()
            .position(|&s| s == name)
            .and_then(|i| self.rgb[i])
    }
}

/// `p:clrMap`'s twelve mapped-name attributes, in ECMA-376 order.
const CLR_MAP_POSITIONS: [&str; 12] = [
    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// The master's `p:clrMap`: mapped-name -> the scheme slot it addresses.
#[derive(Debug, Clone, Default)]
pub struct ClrMap {
    target_slot: [Option<&'static str>; 12],
}

impl ClrMap {
    /// The scheme slot name `position` (`"bg1"`, `"tx2"`, â€¦) maps to.
    #[must_use]
    pub fn resolve(&self, position: &str) -> Option<&'static str> {
        CLR_MAP_POSITIONS
            .iter()
            .position(|&p| p == position)
            .and_then(|i| self.target_slot[i])
    }
}

/// Resolve an `a:schemeClr@val` name (either a mapped name â€” `bg1`/`tx1`/
/// `bg2`/`tx2` â€” or a direct scheme slot name) to its color, per
/// [`ClrMap`] then [`ColorScheme`]. `"phClr"` (placeholder color â€” only
/// meaningful inside a `fmtScheme` style reference, never on a shape's
/// own `p:spPr`) and any other unrecognized name resolve to `None`.
#[must_use]
pub fn resolve_scheme_color_name(
    name: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Rgb> {
    if CLR_MAP_POSITIONS.contains(&name) {
        return scheme.slot(clr_map.resolve(name)?);
    }
    if SCHEME_SLOTS.contains(&name) {
        return scheme.slot(name);
    }
    None
}

/// Read `a:clrScheme`'s twelve rows from a parsed theme part
/// (`a:theme/a:themeElements/a:clrScheme`). Each row is either
/// `a:srgbClr val="RRGGBB"` (used directly) or `a:sysClr val="â€¦"
/// lastClr="RRGGBB"` (the `lastClr` fallback â€” this slice has no live
/// system color source, same posture as every other headless-engine
/// reader of `sysClr`).
#[must_use]
pub fn read_color_scheme(theme_tree: &RawTree) -> Option<ColorScheme> {
    let clr_scheme = find_first_by_local_name(theme_tree, theme_tree.root_index(), b"clrScheme")?;
    let mut scheme = ColorScheme::default();
    let RawKind::Element { children, .. } = &theme_tree.node(clr_scheme).kind else {
        return Some(scheme);
    };
    for &child in children {
        let RawKind::Element {
            name,
            children: slot_children,
            ..
        } = &theme_tree.node(child).kind
        else {
            continue;
        };
        let Some(slot_idx) = SCHEME_SLOTS
            .iter()
            .position(|&s| local_tag(name) == s.as_bytes())
        else {
            continue;
        };
        scheme.rgb[slot_idx] = slot_children
            .iter()
            .find_map(|&c| color_element_rgb(theme_tree, c));
    }
    Some(scheme)
}

/// A theme's own `a:fontScheme` latin typeface names — the `+mj-lt` /
/// `+mn-lt` theme font slots SPEC-04's LR-A1 step 6 ("font via FontScheme
/// per script class") and LR-REQ-28's own step 4 ("theme font slot")
/// name. Read by [`read_font_scheme`]; consumed by
/// [`crate::text::resolve_slide_run_styles`] as the typeface a run with no
/// direct `a:rPr/a:latin` of its own inherits.
///
/// **Latin slot only** (`a:majorFont/a:latin@typeface`,
/// `a:minorFont/a:latin@typeface`) — `a:ea`/`a:cs` (the East-Asian and
/// complex-script slots) are deliberately not read, the exact same
/// `a:latin`-only narrowing [`crate::text::ResolvedRunStyle::family`]'s own
/// doc comment already documents and for the same reason: this engine has
/// no script-itemization step feeding font selection yet, so there is
/// nothing that could correctly *choose* between the three slots per run.
/// Either field is `None` when the theme has no `a:fontScheme`, no such
/// `a:majorFont`/`a:minorFont` child, no `a:latin` under it, or an empty
/// `@typeface` (PowerPoint writes `typeface=""` for a genuinely unset
/// slot, as this project's own `corpus/00_smoke/one-title.pptx` theme does
/// for both `a:ea` and `a:cs` — an empty name must degrade to "nothing
/// authored", never to a literal empty-string typeface lookup).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontScheme {
    /// `a:majorFont/a:latin@typeface` — the `+mj-lt` slot, which
    /// PowerPoint applies to **title** placeholders.
    pub major_latin: Option<String>,
    /// `a:minorFont/a:latin@typeface` — the `+mn-lt` slot, PowerPoint's
    /// own default for body text and every non-title shape.
    pub minor_latin: Option<String>,
}

/// Read `a:fontScheme`'s major/minor latin typeface names from a parsed
/// theme part (`a:theme/a:themeElements/a:fontScheme`) — see
/// [`FontScheme`] for the exact, deliberately-narrow scope. Never fails:
/// a theme with no font scheme at all returns
/// [`FontScheme::default`] (both slots `None`), the same best-effort
/// degrade [`read_color_scheme`]'s own `Option` return already gives its
/// callers.
#[must_use]
pub fn read_font_scheme(theme_tree: &RawTree) -> FontScheme {
    let mut out = FontScheme::default();
    let Some(font_scheme) =
        find_first_by_local_name(theme_tree, theme_tree.root_index(), b"fontScheme")
    else {
        return out;
    };
    let RawKind::Element { children, .. } = &theme_tree.node(font_scheme).kind else {
        return out;
    };
    for &child in children {
        let RawKind::Element {
            name,
            children: slot_children,
            ..
        } = &theme_tree.node(child).kind
        else {
            continue;
        };
        let slot = match local_tag(name) {
            b"majorFont" => &mut out.major_latin,
            b"minorFont" => &mut out.minor_latin,
            _ => continue,
        };
        // `a:latin` is a *direct* child of a:majorFont/a:minorFont, and a
        // direct-child-only scan is required rather than a recursive
        // `find_first_by_local_name`: a font scheme's own `a:font`
        // script-override children (`<a:font script="Grek"
        // typeface="..."/>`, legal siblings of a:latin) would otherwise be
        // reachable, and a recursive search could return one of those
        // instead of the real latin slot.
        *slot = slot_children.iter().find_map(|&c| {
            let RawKind::Element { name, attrs, .. } = &theme_tree.node(c).kind else {
                return None;
            };
            if local_tag(name) != b"latin" {
                return None;
            }
            let attr = attrs.iter().find(|a| a.name.as_slice() == b"typeface")?;
            let value = std::str::from_utf8(&attr.value_raw).ok()?;
            // An empty `@typeface` means "no theme font authored for this
            // slot", not a typeface literally named "" -- see FontScheme's
            // own doc comment for the real-fixture evidence.
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        });
    }
    out
}

/// Shared by [`read_clr_map`] (`p:clrMap`'s own twelve attributes) and
/// [`read_clr_map_ovr`] (`a:overrideClrMapping`'s own twelve attributes,
/// the identical ECMA attribute set on a different element) -- an
/// unrecognized or missing attribute's slot simply stays `None`, same
/// posture both callers already relied on before this was factored out.
fn clr_map_from_attrs(attrs: &[RawAttr]) -> ClrMap {
    let mut map = ClrMap::default();
    for (i, position) in CLR_MAP_POSITIONS.iter().enumerate() {
        let Some(value) = attrs
            .iter()
            .find(|a| a.name.as_slice() == position.as_bytes())
        else {
            continue;
        };
        let Ok(value_str) = std::str::from_utf8(&value.value_raw) else {
            continue;
        };
        map.target_slot[i] = SCHEME_SLOTS.iter().find(|&&s| s == value_str).copied();
    }
    map
}

/// Read `p:clrMap`'s twelve attributes from a parsed slide master part's
/// root (`p:sldMaster@clrMap` is actually a `<p:clrMap .../>` child
/// element per ECMA-376, not attributes on the root â€” read accordingly).
#[must_use]
pub fn read_clr_map(master_tree: &RawTree) -> Option<ClrMap> {
    let clr_map_node = find_first_by_local_name(master_tree, master_tree.root_index(), b"clrMap")?;
    let RawKind::Element { attrs, .. } = &master_tree.node(clr_map_node).kind else {
        return None;
    };
    Some(clr_map_from_attrs(attrs))
}

/// Read a slide's or slideLayout's own `p:clrMapOvr` (SPEC-04 LR-REQ-16):
/// `None` both when the element is absent *and* when it is present as
/// `<a:masterClrMapping/>` (ECMA's "no override, the ancestor
/// slideMaster's own `p:clrMap` applies unchanged" choice) -- both cases
/// mean the identical thing to every caller here, so this function does
/// not distinguish them; use [`effective_clr_map`] rather than matching on
/// `None` yourself. `Some` only for `<a:overrideClrMapping .../>`'s own
/// twelve attributes, read via the same [`clr_map_from_attrs`]
/// [`read_clr_map`] itself uses (`p:clrMapOvr`'s override child shares
/// `p:clrMap`'s exact attribute set per ECMA-376's `CT_ColorMapping`/
/// `CT_ColorMappingOverride`).
#[must_use]
pub fn read_clr_map_ovr(tree: &RawTree) -> Option<ClrMap> {
    let ovr_node = find_first_by_local_name(tree, tree.root_index(), b"clrMapOvr")?;
    let override_node = find_first_by_local_name(tree, ovr_node, b"overrideClrMapping")?;
    let RawKind::Element { attrs, .. } = &tree.node(override_node).kind else {
        return None;
    };
    Some(clr_map_from_attrs(attrs))
}

/// `tree`'s own effective clrMap for resolving *its own* authored
/// `a:schemeClr` references: `tree`'s own [`read_clr_map_ovr`] when it
/// resolves to `Some`, else `master_map` verbatim -- covering both the
/// "no `p:clrMapOvr` at all" and "explicit `<a:masterClrMapping/>`" cases,
/// and (best-effort, same degrade posture every other chain lookup in this
/// module already follows) `tree = None` (an unresolvable part).
///
/// This is the **one-hop building block**, not the map a slide's own
/// content should be resolved through -- for that, use
/// [`effective_clr_map_chained`], which composes two hops so a layout's
/// override reaches the slides that use it. Calling this directly with
/// the master map is correct only for a part resolving its *own*
/// authored references at its *own* level (as the three `p:bg` chains
/// do, one level at a time).
#[must_use]
pub fn effective_clr_map(tree: Option<&RawTree>, master_map: &ClrMap) -> ClrMap {
    tree.and_then(read_clr_map_ovr)
        .unwrap_or_else(|| master_map.clone())
}

/// The **chained** effective clrMap a slide's own content resolves its
/// `a:schemeClr` mapped names (`bg1`/`tx1`/`bg2`/`tx2`/`accent*`/`hlink`/
/// `folHlink`) through: the slide's own `<a:overrideClrMapping/>` when it
/// has one, else its slideLayout's own, else the slideMaster's `p:clrMap`
/// (`master_map`) -- i.e. [`effective_clr_map`] applied twice, layout
/// first, so the layout's override becomes the slide's *fallback* rather
/// than being skipped over.
///
/// **This supersedes the thirty-seventh run's "independent per part,
/// always relative to the master, never chained" reading of
/// [`read_clr_map_ovr`]'s doc comment**, which is contradicted by real
/// PowerPoint output: `Test_Examples/pptx/lo_sd_layout-clrmap-override`
/// authors `<a:overrideClrMapping bg1="dk1" tx1="lt1" .../>` on its
/// *layout* and an explicit `<a:masterClrMapping/>` on its *slide*, and
/// PowerPoint renders that slide's own `bg1`-filled shapes black and its
/// own `tx1` text white -- the layout's override reaching the slide's own
/// content. `<a:masterClrMapping/>` therefore means "I declare no
/// override of my own" (fall through to what I inherit), not "skip my
/// layout and bind to the master". Slots the override leaves untouched
/// still fall back to `master_map` inside [`clr_map_from_attrs`]'s own
/// per-slot `None`, so a partial override is not a wholesale reset.
#[must_use]
pub fn effective_clr_map_chained(
    slide_tree: Option<&RawTree>,
    layout_tree: Option<&RawTree>,
    master_map: &ClrMap,
) -> ClrMap {
    let layout_map = effective_clr_map(layout_tree, master_map);
    effective_clr_map(slide_tree, &layout_map)
}

/// Whether this part authors a `p:cSld/p:bg` element **at all**,
/// regardless of whether its contents resolve to a color here.
///
/// [`resolve_slide_background`] needs to tell two very different
/// situations apart, which its single `Rgba8::WHITE` fallback previously
/// conflated: (a) *no level in the chain authors a background* -- the
/// spec's own implicit default applies, which is the `bg1` mapped name
/// resolved through the slide's effective color map, not a literal white;
/// and (b) *a background is authored but this renderer cannot resolve it
/// yet* (e.g. a `p:bgRef` addressing an `a:bgFillStyleLst` `blipFill`
/// slot) -- an honest "unresolved" for which opaque white stays the
/// conservative placeholder rather than a guessed color.
fn has_authored_bg(tree: &RawTree) -> bool {
    find_first_by_local_name(tree, tree.root_index(), b"cSld")
        .and_then(|csld| find_first_by_local_name(tree, csld, b"bg"))
        .is_some()
}

/// Which level of the slide -> layout -> master chain **owns** this
/// slide's background, as an index into that fixed order (`0` slide, `1`
/// layout, `2` master), or `None` when no level authors a `p:bg` at all.
///
/// ECMA-376 models `p:cSld/p:bg` as a single element carrying a single
/// `EG_Background` choice (`p:bgPr`'s own `EG_FillProperties`, or a
/// `p:bgRef` style-matrix index). Background inheritance is therefore
/// resolved **at the element level, once**: the shallowest level that
/// authors a `p:bg` supplies the whole background, and every deeper
/// level's own `p:bg` is inert -- regardless of which fill *kind* each
/// one happens to author.
///
/// This is what the three independent background chains
/// ([`resolve_slide_background`], [`resolve_slide_background_gradient`]
/// and [`crate::image::resolve_slide_background_image`]) each consult
/// before looking at any level, and it closes the gap those functions'
/// own doc comments previously disclosed: because each chain walked all
/// three levels looking only for *its own* fill kind, a slide that
/// authored one kind and a master that authored another produced **both**
/// results at once, composited on top of each other.
///
/// Real file this was measured on: `Test_Examples/pptx/poi_themes.pptx`
/// slide7 authors `<p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg2">
/// <a:lumMod val="90000"/></a:schemeClr></a:solidFill></p:bgPr></p:bg>`
/// (its own visible text says so: "Overridden background -- Slide
/// background overrides slide master"), while `slideMaster3.xml` authors
/// `<p:bg><p:bgRef idx="1002"><a:schemeClr val="bg2"/></p:bgRef></p:bg>`
/// and `theme3.xml`'s `a:bgFillStyleLst` entry 1002 is an `a:gradFill`.
/// The solid chain correctly resolved the slide's own flat colour, the
/// gradient chain independently resolved the master's gradient, and the
/// renderer painted the gradient over the flat colour -- PowerPoint
/// samples a flat `[189 239 87]` top to bottom where this engine ramped
/// `[193 241 94]` -> `[128 163 61]`.
///
/// Deliberately keyed on "authors a `p:bg` element" rather than
/// "authors a `p:bg` this engine can resolve": a level whose background
/// is a fill kind with no geometry here still *blocks* its master, the
/// same way PowerPoint blocks it, rather than silently falling through
/// to a deeper level's unrelated background. That is the same
/// authored-versus-resolvable distinction [`has_authored_bg`] was
/// already introduced to draw for the terminal-default case.
#[must_use]
pub fn bg_owner_level(
    slide_tree: &RawTree,
    layout_tree: Option<&RawTree>,
    master_tree: Option<&RawTree>,
) -> Option<usize> {
    [Some(slide_tree), layout_tree, master_tree]
        .iter()
        .position(|t| t.is_some_and(has_authored_bg))
}

/// What a shape's own `p:spPr/a:solidFill` (or a style-ref's own color
/// child) declares as its *base* color, unresolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FillColorRef {
    /// `a:schemeClr@val` â€” resolve via [`resolve_scheme_color_name`].
    Scheme(String),
    /// `a:srgbClr@val`, or an already-resolved `a:sysClr@lastClr`/
    /// `a:prstClr@val` (LR-A2: sysClr resolves via its `lastClr`
    /// fallback â€” no live system-color source; prstClr resolves via
    /// [`preset_color_rgb`]'s table) â€” already a concrete color either
    /// way.
    Srgb(Rgb),
}

/// A base color reference plus its ordered LR-A2 transform-op chain
/// (`a:alpha`/`a:alphaMod`/`a:alphaOff`/`a:tint`/`a:shade`/`a:lumMod`/
/// `a:lumOff`/`a:satMod`/`a:hueMod`, as authored, document order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FillRef {
    /// The base color.
    pub base: FillColorRef,
    /// Transform ops, document order (empty if the color element has no
    /// recognized transform children).
    pub transforms: Vec<ColorTransformOp>,
}

/// Scan a shape's `p:spPr` [`UnknownBag`] for its `a:solidFill` child
/// (if any) and extract the base color reference plus transform chain it
/// declares ([`color_ref_in`]). ECMA allows exactly one color child per
/// `a:solidFill`.
#[must_use]
pub fn shape_solid_fill(sp_pr_bag: &UnknownBag) -> Option<FillRef> {
    let solid_fill_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"solidFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(solid_fill_bytes).ok()?;
    color_ref_in(text)
}

/// [`shape_solid_fill`]'s picture-fill sibling: a shape's `p:spPr/
/// a:blipFill/a:blip/@r:embed`, read verbatim — [`bg_blip_fill`]'s own
/// `UnknownBag`-scanning counterpart (that one scans a freshly-navigated
/// `p:bgPr`; a shape's `p:spPr` already arrives as one, the same "raw rel
/// id, not yet resolved to bytes" posture [`xenon_model::tree::Picture::
/// image_rel`] has for `p:pic`). `None` when there is no direct
/// `a:blipFill` at all, or its `a:blip` has an `r:link` (externally-
/// linked media) instead of `r:embed` — same MEDIA-REQ-6 out-of-scope
/// posture `crate::image::resolve_slide_images`'s own doc comment already
/// establishes for `p:pic`. Resolving the id to real media-part bytes
/// needs a [`Package`], one layer up
/// ([`crate::image::resolve_slide_shape_fill_images`]).
#[must_use]
pub fn shape_blip_fill_rid(sp_pr_bag: &UnknownBag) -> Option<String> {
    let blip_fill_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"blipFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(blip_fill_bytes).ok()?;
    let blip_start = find_tag_start(text, "blip")?;
    extract_own_attr(text, blip_start, "r:embed")
}

/// [`shape_blip_fill_rid`]'s own sibling: does a shape's direct `p:spPr/
/// a:blipFill/a:blip` carry a direct `<a:grayscl/>` child — the same
/// `EG_ColorTransform` presence check [`xenon_model::lift::
/// mine_blip_grayscl`] already performs for a `p:pic`'s own blip (via
/// real node navigation there; this is that same fact, read from a
/// shape's raw `UnknownBag` bytes instead, the identical "raw text scan
/// within the blip's own element span" posture this function's own
/// `r:embed` sibling already takes). Scoped to `<a:grayscl` appearing
/// between the `a:blip` tag's own start and close, not merely anywhere in
/// the whole `a:blipFill` bytes -- a sibling element of `a:blip` (e.g. a
/// same-named foreign-namespace element) could otherwise false-positive.
/// `false` for no `a:blipFill`, no `a:blip`, or a real `a:blip` with no
/// `a:grayscl` child — REL-REQ-5, never fabricated.
#[must_use]
pub fn shape_blip_fill_grayscl(sp_pr_bag: &UnknownBag) -> bool {
    let Some(blip_fill_bytes) = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"blipFill".as_slice()))
        .map(|e| e.bytes.as_slice())
    else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(blip_fill_bytes) else {
        return false;
    };
    let Some(blip_start) = find_tag_start(text, "blip") else {
        return false;
    };
    let Some(blip_end) = find_tag_close(text, blip_start, "blip") else {
        return false;
    };
    text[blip_start..blip_end].contains("<a:grayscl")
}

/// [`shape_blip_fill_grayscl`]'s own opacity sibling: a shape's direct
/// `p:spPr/a:blipFill/a:blip/a:alphaModFix@amt` (`CT_AlphaModulateFixed`,
/// ECMA-376 20.1.8.44) in Pct1000 -- `52000` = the image paints at 52%
/// opacity over whatever is already behind the shape. This is the same
/// fact [`xenon_model::lift::mine_blip_alpha_mod_fix`] already mines for
/// a `p:pic`'s own `p:blipFill/a:blip`, read here from a shape's raw
/// `UnknownBag` bytes instead -- the identical "raw text scan within the
/// blip's own element span" posture this function's `r:embed` and
/// `a:grayscl` siblings already take, and the reason a shape needed its
/// own reader at all: a `p:sp`'s fill blip is never lifted into a
/// `Picture`, so the picture-side mining never sees it.
///
/// Scoped to the `a:blip` element's own span, not merely anywhere in the
/// `a:blipFill` bytes: `a:alphaModFix` is a member of the blip's
/// `EG_ColorTransform` group, and a same-named element outside it (a
/// foreign-namespace sibling of `a:blip`) must not be mistaken for one.
///
/// `None` -- meaning fully opaque, the overwhelmingly common case and
/// REL-REQ-5's "absent, never fabricated" -- for no `a:blipFill`, no
/// `a:blip`, no `a:alphaModFix`, an `a:alphaModFix` with no `amt`
/// attribute (ECMA leaves it defaulted, and a defaulted `CT_Percentage`
/// here is 100%, i.e. exactly the no-op this `None` already means), an
/// unparseable `amt`, or a negative one. Values above `100_000` are left
/// for the paint side to clamp, the same posture `p:pic`'s own mining
/// takes.
///
/// **Motivating fixture**: `Test_Examples/pptx/poi_backgrounds.pptx`
/// slide3's "Isosceles Triangle 3" and "Oval 4" are tiled `a:blipFill`
/// shapes carrying `<a:alphaModFix amt="52000"/>` and `amt="60000"`.
/// PowerPoint's own export blends both textures with the sand-textured
/// placeholder behind them; without this read the two shapes painted
/// their textures fully opaque.
#[must_use]
pub fn shape_blip_fill_alpha_mod_fix(sp_pr_bag: &UnknownBag) -> Option<i32> {
    let blip_fill_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"blipFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(blip_fill_bytes).ok()?;
    alpha_mod_fix_amt_in_blip_span(text)
}

/// [`shape_blip_fill_rid`]'s own `EG_FillModeProperties` sibling: a
/// shape's direct `p:spPr/a:blipFill/a:tile` repeat parameters -- the
/// picture-fill counterpart of [`bg_blip_fill_tile`]'s slide background,
/// reading the identical `CT_TileInfoProperties` grammar through the
/// identical [`parse_tile_info_from_span`] (one parse, two sources: a
/// freshly-navigated `p:bgPr` there, a shape's own already-`UnknownBag`ed
/// `p:spPr` here -- the same split [`shape_blip_fill_rid`] itself has
/// against [`bg_blip_fill`]).
///
/// `None` -- the overwhelmingly common case -- whenever the shape has no
/// direct `a:blipFill` at all, or its `a:blipFill` authors `a:stretch`
/// (or no `EG_FillModeProperties` child): the image then stretches once
/// across the shape, this crate's own pre-existing behaviour for every
/// picture fill. `Some` only when `<a:tile>` is genuinely present, with
/// each of the four attributes independently defaulted to ECMA's own
/// stated default when absent or unparsable -- see [`BgTileInfo`]'s doc
/// comment for the per-field meanings, and
/// `xenon_raster::backend::tiled_image_transform`'s for the paint-side
/// `algn`/`flip` scope, which this read does not narrow further.
///
/// **Motivating fixture**: `Test_Examples/pptx/poi_aascu.org_workarea_
/// downloadasset.aspx_id=5864.pptx` slide1's own layout (slideLayout49)
/// gives "Freeform 10" -- the large decorative wedge across the bottom
/// of the title slide -- `<a:blipFill><a:blip r:embed="rId2"><a:alphaModFix
/// amt="50000"/></a:blip><a:tile tx="0" ty="0" sx="50000" sy="50000"
/// flip="none" algn="t"/></a:blipFill>`. PowerPoint's own export carries
/// that texture; without this read the shape painted one stretched copy
/// of the 50%-scaled tile instead.
#[must_use]
pub fn shape_blip_fill_tile(sp_pr_bag: &UnknownBag) -> Option<BgTileInfo> {
    let blip_fill_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"blipFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(blip_fill_bytes).ok()?;
    parse_tile_info_from_span(text)
}

/// A shape's own direct `a:blipFill/a:srcRect`: the four Pct1000 insets `[l, t, r, b]` (an absent attribute is `0`, ECMA's default; each is clamped to
/// `-100_000..=100_000`, a negative inset being the decal padding `a:srcRect` allows), or `None` when the fill authors no `a:srcRect` at all.
#[must_use]
pub fn shape_blip_fill_src_rect(sp_pr_bag: &UnknownBag) -> Option<[i32; 4]> {
    let blip_fill_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"blipFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(blip_fill_bytes).ok()?;
    let rect_start = find_tag_start(text, "srcRect")?;
    let side = |attr: &str| -> i32 {
        extract_own_attr(text, rect_start, attr)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0)
            .clamp(-100_000, 100_000)
    };
    Some([side("l"), side("t"), side("r"), side("b")])
}

/// A shape's own direct `a:blipFill/a:stretch/a:fillRect` (the DESTINATION rect inset from the shape's own box, the same four Pct1000 values
/// [`bg_blip_fill_fill_rect`] reads for a background, clamped and with a jointly degenerate axis reset the same way), or `None` when the fill
/// authors no `a:fillRect` at all.
#[must_use]
pub fn shape_blip_fill_fill_rect(sp_pr_bag: &UnknownBag) -> Option<BgFillRect> {
    let blip_fill_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"blipFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(blip_fill_bytes).ok()?;
    find_tag_start(text, "fillRect")?;
    Some(parse_fill_rect_from_span(text))
}

/// Find the first recognized color-base element (`a:schemeClr`/
/// `a:srgbClr`/`a:sysClr`/`a:prstClr`, checked in that order â€” only one
/// is ever present per ECMA's `EG_ColorChoice` choice group) anywhere in
/// `text`, and build its [`FillRef`]: the base color plus its ordered
/// transform-child ops ([`color_transform_ops`]). Shared by
/// [`shape_solid_fill`] (scans a `p:spPr/a:solidFill`'s bytes) and
/// [`shape_style_fill_ref`] (scans an `a:fillRef`'s bytes) â€” the same
/// color-choice grammar appears in both places.
/// `pub(crate)`, not private: [`crate::table`]'s own `tc_pr_direct_fill`
/// (a cell's directly-authored `a:tcPr/a:fill/a:solidFill` override, read
/// off the same kind of raw `UnknownBag`-scanned byte span every other
/// caller here already has) reuses this exact function rather than
/// hand-rolling a second copy of the same `EG_ColorChoice` text-scan —
/// see that function's own doc comment for why it still needs its own
/// direct-children walk *around* this call (to avoid false-positiving on
/// a border side's own nested line-color `a:solidFill`).
pub(crate) fn color_ref_in(text: &str) -> Option<FillRef> {
    for tag in ["schemeClr", "srgbClr", "sysClr", "prstClr"] {
        let Some(tag_start) = find_tag_start(text, tag) else {
            continue;
        };
        let Some(tag_end) = find_tag_close(text, tag_start, tag) else {
            continue;
        };
        let base = match tag {
            "schemeClr" => extract_own_attr(text, tag_start, "val").map(FillColorRef::Scheme),
            "srgbClr" => extract_own_attr(text, tag_start, "val")
                .and_then(|v| parse_hex_rgb(&v))
                .map(FillColorRef::Srgb),
            "sysClr" => extract_own_attr(text, tag_start, "lastClr")
                .and_then(|v| parse_hex_rgb(&v))
                .map(FillColorRef::Srgb),
            "prstClr" => extract_own_attr(text, tag_start, "val")
                .and_then(|v| preset_color_rgb(&v))
                .map(FillColorRef::Srgb),
            _ => None,
        };
        let Some(base) = base else {
            // Recognized color-element tag but an unparseable/absent
            // `val` (or `lastClr`) â€” an anomaly, not a different color
            // kind; keep scanning in case a later tag in the priority
            // list also matches (shouldn't happen in conformant XML, but
            // degrading to "unresolved" rather than panicking either way).
            continue;
        };
        let transforms = color_transform_ops(text, tag_start, tag_end);
        return Some(FillRef { base, transforms });
    }
    None
}

/// Scan the inner content of one color element's exact byte span
/// (`text[tag_start..tag_end]`, e.g. `<a:schemeClr val="accent1">
/// <a:lumMod val="60000"/></a:schemeClr>`) for its direct transform-
/// element children, in document order, mapping the LR-A2 op names
/// to [`ColorTransformOp`]. A child element outside the ones that enum
/// lists (`a:comp`, `a:gray`, `a:red`, â€¦) is skipped, not diagnosed â€” see
/// the module docs' scope note. Self-closing color elements (no
/// children at all, e.g. `<a:srgbClr val="FF0000"/>`) return empty.
fn color_transform_ops(text: &str, tag_start: usize, tag_end: usize) -> Vec<ColorTransformOp> {
    let mut ops = Vec::new();
    let Some(gt_rel) = text[tag_start..tag_end].find('>') else {
        return ops;
    };
    let gt = tag_start + gt_rel;
    if text.as_bytes().get(gt.wrapping_sub(1)) == Some(&b'/') {
        return ops; // self-closing: no children
    }
    let mut pos = gt + 1;
    while pos < tag_end {
        let Some(lt_rel) = text[pos..tag_end].find('<') else {
            break;
        };
        let child_start = pos + lt_rel;
        if text.as_bytes().get(child_start + 1) == Some(&b'/') {
            break; // the outer element's own closing tag
        }
        let name_start = child_start + 1;
        let Some(name_end_rel) = text[name_start..tag_end].find([' ', '\t', '\n', '\r', '/', '>'])
        else {
            break;
        };
        let name_end = name_start + name_end_rel;
        let local = text[name_start..name_end]
            .rsplit(':')
            .next()
            .unwrap_or(&text[name_start..name_end]);
        let Some(child_end_rel) = text[child_start..tag_end].find('>') else {
            break;
        };
        let child_end = child_start + child_end_rel;
        // `a:gamma`/`a:invGamma` carry no `@val` at all, so they must be
        // matched before the `val`-bearing arm below (which `continue`s
        // past any child without one).
        match local {
            "gamma" => ops.push(ColorTransformOp::Gamma),
            "invGamma" => ops.push(ColorTransformOp::InvGamma),
            _ => {}
        }
        if let Some(v) = extract_own_attr(text, child_start, "val").and_then(|s| s.parse().ok()) {
            let op = match local {
                "alpha" => Some(ColorTransformOp::Alpha(v)),
                "alphaMod" => Some(ColorTransformOp::AlphaMod(v)),
                "alphaOff" => Some(ColorTransformOp::AlphaOff(v)),
                "tint" => Some(ColorTransformOp::Tint(v)),
                "shade" => Some(ColorTransformOp::Shade(v)),
                "lumMod" => Some(ColorTransformOp::LumMod(v)),
                "lumOff" => Some(ColorTransformOp::LumOff(v)),
                "satMod" => Some(ColorTransformOp::SatMod(v)),
                "hueMod" => Some(ColorTransformOp::HueMod(v)),
                "hueOff" => Some(ColorTransformOp::HueOff(v)),
                "satOff" => Some(ColorTransformOp::SatOff(v)),
                _ => None,
            };
            if let Some(op) = op {
                ops.push(op);
            }
        }
        pos = child_end + 1;
    }
    ops
}

/// [`color_transform_ops`]'s structural sibling: extract a color
/// element's direct transform-child ops (the same nine LR-A2 names, same
/// document-order behavior) by walking an already-parsed [`RawTree`]
/// node's children directly, rather than re-scanning raw text. Used for
/// theme-tree color elements (`a:fmtScheme/{a:fillStyleLst,a:lnStyleLst}`
/// entries' own `<a:schemeClr val="phClr">`), which this module already
/// navigates structurally elsewhere ([`fill_style_slot_is_phclr_solid`]/
/// [`line_style_slot_is_phclr_solid`]'s existing `RawKind::Element`
/// child-walks) â€” unlike shape-side `p:spPr`/`p:style` reads, which only
/// ever have the raw `UnknownBag` byte span available, never a parsed
/// tree, hence [`color_transform_ops`]'s text-scanning approach there.
///
/// `pub(crate)`, not private: `xenon_core::text::resolve_run_color_full`
/// reuses this exact function for a **third** already-parsed-tree case --
/// a run's own direct `a:rPr/a:solidFill` transform chain, read via the
/// lifted [`xenon_model::tree::ColorSpec`]'s own `at.node` provenance
/// (the *only* place those transform-op children still live: unlike
/// `p:spPr`, whose fill choices are all untyped and so keep their full raw
/// byte span in `SpPr::unknown`, `RunProps` types `a:solidFill` into
/// `ColorSpec`, so there is no raw span left in `RunProps::unknown` to
/// rescan the [`color_transform_ops`] way -- see that function's own
/// caller in `text.rs` for the full rationale).
pub(crate) fn color_transform_ops_from_children(
    tree: &RawTree,
    color_node: usize,
) -> Vec<ColorTransformOp> {
    let RawKind::Element { children, .. } = &tree.node(color_node).kind else {
        return Vec::new();
    };
    let mut ops = Vec::new();
    for &child in children {
        let RawKind::Element { name, attrs, .. } = &tree.node(child).kind else {
            continue;
        };
        // `a:gamma`/`a:invGamma` carry no `@val`, so they are matched
        // before the `val`-bearing arm below (which `continue`s past any
        // child without one).
        match local_tag(name) {
            b"gamma" => {
                ops.push(ColorTransformOp::Gamma);
                continue;
            }
            b"invGamma" => {
                ops.push(ColorTransformOp::InvGamma);
                continue;
            }
            _ => {}
        }
        let Some(v) = attrs
            .iter()
            .find(|a| a.name.as_slice() == b"val")
            .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
            .and_then(|s| s.parse::<i64>().ok())
        else {
            continue;
        };
        let op = match local_tag(name) {
            b"alpha" => Some(ColorTransformOp::Alpha(v)),
            b"alphaMod" => Some(ColorTransformOp::AlphaMod(v)),
            b"alphaOff" => Some(ColorTransformOp::AlphaOff(v)),
            b"tint" => Some(ColorTransformOp::Tint(v)),
            b"shade" => Some(ColorTransformOp::Shade(v)),
            b"lumMod" => Some(ColorTransformOp::LumMod(v)),
            b"lumOff" => Some(ColorTransformOp::LumOff(v)),
            b"satMod" => Some(ColorTransformOp::SatMod(v)),
            b"hueMod" => Some(ColorTransformOp::HueMod(v)),
            b"hueOff" => Some(ColorTransformOp::HueOff(v)),
            b"satOff" => Some(ColorTransformOp::SatOff(v)),
            _ => None,
        };
        if let Some(op) = op {
            ops.push(op);
        }
    }
    ops
}

/// Resolve a [`FillColorRef`] base color to a concrete [`Rgb`] (scheme
/// names go through [`resolve_scheme_color_name`]; `Srgb` is already
/// concrete).
fn resolve_fill_color_ref(
    base: &FillColorRef,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Rgb> {
    match base {
        FillColorRef::Srgb(rgb) => Some(*rgb),
        FillColorRef::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme),
    }
}

/// Fully resolve a shape's own solid-fill color, if it has one (see
/// [`shape_solid_fill`] and the module docs for what "own" excludes):
/// base color resolution ([`resolve_fill_color_ref`]) followed by the
/// full LR-A2 transform chain ([`apply_color_transforms`]).
#[must_use]
pub fn resolve_shape_fill(
    sp_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let FillRef { base, transforms } = shape_solid_fill(sp_pr_bag)?;
    let rgb = resolve_fill_color_ref(&base, clr_map, scheme)?;
    Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &transforms))
}

/// A shape's `p:style/a:fillRef`: the style-matrix index it points at
/// (0 = "no fill", per the matrix convention â€” App K/SPEC-04's style-
/// reference recipe) plus the color reference (base + transform chain)
/// declared as its own child (the value that substitutes for `phClr` in
/// the theme's list entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleFillRef {
    /// `a:fillRef@idx`.
    pub idx: u32,
    /// The color `a:fillRef`'s own child declares.
    pub fill: FillRef,
}

/// Scan a shape's *own* [`UnknownBag`] (`p:sp`'s children, not
/// `p:spPr`'s â€” `p:style` is `p:spPr`'s sibling, not its child) for
/// `p:style/a:fillRef` and extract its index + color reference.
#[must_use]
pub fn shape_style_fill_ref(shape_bag: &UnknownBag) -> Option<StyleFillRef> {
    let style_bytes = shape_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"style".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(style_bytes).ok()?;
    let fill_ref_start = find_tag_start(text, "fillRef")?;
    let idx: u32 = extract_own_attr(text, fill_ref_start, "idx").and_then(|s| s.parse().ok())?;
    let fill_ref_end = find_tag_close(text, fill_ref_start, "fillRef")?;
    let fill_ref_text = &text[fill_ref_start..fill_ref_end];
    let fill = color_ref_in(fill_ref_text)?;
    Some(StyleFillRef { idx, fill })
}

/// A shape's `p:style/a:fontRef`: the font-collection slot it names
/// (`@idx`, ECMA `ST_FontCollectionIndex` -- `"major"`/`"minor"`/`"none"`,
/// **not** the numeric `ST_StyleMatrixColumnIndex` [`StyleFillRef::idx`]/
/// [`StyleLineRef::idx`] carry) plus the color reference (base + transform
/// chain) declared as its own child. Kept as a raw string, never parsed
/// into an enum or consulted for color resolution at all -- unlike
/// `a:fillRef`/`a:lnRef`, whose numeric idx selects a `a:fmtScheme` style-
/// list entry that must be composed with the ref's own color
/// ([`resolve_shape_fill_full`]'s own doc comment), `a:fontRef` has no
/// matching style-list to index into; its own child color IS the complete
/// answer, subject only to its own transform chain
/// ([`resolve_shape_font_ref_color`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleFontRef {
    /// `a:fontRef@idx`, verbatim, unconsulted (see this type's own doc
    /// comment for why).
    pub idx: String,
    /// The color `a:fontRef`'s own child declares.
    pub color: FillRef,
}

/// [`shape_style_fill_ref`]'s structural sibling for the text-style
/// category: scan a shape's *own* [`UnknownBag`] for `p:style/a:fontRef`
/// and extract its idx + color reference. This is the run-color style-
/// matrix tier a bare, colorless run (no `a:rPr/a:solidFill` at all, or an
/// `a:rPr` with no `@sz`-sibling color child) falls back to before this
/// engine's own hardcoded terminal default â€” see `xenon_core::text::
/// resolve_run_color_full`'s own doc comment for the full three-tier
/// precedence and the real `poi_pptx2svg.pptx` slide1 "POI" run this
/// closes (`p:style/a:fontRef` names `<a:schemeClr val="lt1"/>`, real
/// PowerPoint's own white "POI" text; this engine previously always fell
/// straight to opaque black for a colorless run, never consulting the
/// shape's own style-ref at all).
#[must_use]
pub fn shape_style_font_ref(shape_bag: &UnknownBag) -> Option<StyleFontRef> {
    let style_bytes = shape_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"style".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(style_bytes).ok()?;
    let font_ref_start = find_tag_start(text, "fontRef")?;
    let idx = extract_own_attr(text, font_ref_start, "idx")?;
    let font_ref_end = find_tag_close(text, font_ref_start, "fontRef")?;
    let font_ref_text = &text[font_ref_start..font_ref_end];
    let color = color_ref_in(font_ref_text)?;
    Some(StyleFontRef { idx, color })
}

/// Fully resolve a shape's `p:style/a:fontRef` color: base color
/// resolution ([`resolve_fill_color_ref`]) followed by the fontRef's own
/// LR-A2 transform chain ([`apply_color_transforms`]) -- **no further
/// style-list indirection** (unlike [`resolve_shape_fill_full`]/
/// [`resolve_shape_line_color_full`], which compose their ref's own ops
/// with a second `a:fmtScheme` list-entry's own ops): see
/// [`StyleFontRef`]'s own doc comment for exactly why `a:fontRef` has no
/// such list to consult in the first place. `None` when the shape has no
/// `p:style` at all, no `a:fontRef` child, an unsupported color kind
/// (`a:hslClr`/`a:scrgbClr`, same narrow-first-slice gap [`color_ref_in`]
/// already has), or an unresolvable scheme name.
#[must_use]
pub fn resolve_shape_font_ref_color(
    shape_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let style_ref = shape_style_font_ref(shape_bag)?;
    let rgb = resolve_fill_color_ref(&style_ref.color.base, clr_map, scheme)?;
    Some(apply_color_transforms(
        (rgb.r, rgb.g, rgb.b),
        &style_ref.color.transforms,
    ))
}

/// [`shape_solid_fill`]'s `a:lstStyle` sibling — the placeholder-chain
/// text-COLOR tier a real `Test_Examples/pptx/poi_themes.pptx` slide1
/// bug needs: the "Subtitle 2" `subTitle` placeholder's own `<p:spPr/>`
/// and `<a:txBody><a:bodyPr/><a:lstStyle/>` are both empty, and its run
/// carries no `a:rPr` color either, so neither [`resolve_shape_fill_full`]-
/// style direct properties nor [`resolve_shape_font_ref_color`]'s
/// `p:style/a:fontRef` (this shape has no `p:style` at all) resolve
/// anything — but the slide's own `slideLayout1.xml`'s **matching**
/// `subTitle idx="1"` placeholder shape's own `p:txBody/a:lstStyle/
/// a:lvl1pPr/a:defRPr/a:solidFill` names `<a:schemeClr val="tx1">
/// <a:tint val="75000"/></a:schemeClr>` — real PowerPoint's own muted
/// gray subtitle color, previously unreachable by any resolver in this
/// crate (`xenon_model::tree::TextBody`'s own doc comment: `a:lstStyle`
/// is not in the P0 typed subset and stays in this exact [`UnknownBag`]).
///
/// Scan `body_bag` (a shape's own `p:txBody`'s bag) for its `a:lstStyle`
/// child, then that child's own `a:lvlNpPr` entry at `level` (`N = level
/// + 1`, ECMA's own convention — the identical clamp-to-`lvl9pPr` posture
/// `xenon_core::text::lvl_ppr_tag` already establishes for the sibling
/// master `p:txStyles` reader; duplicated here as [`lvl_ppr_tag_name`]
/// rather than shared across the crate-internal module boundary, the
/// same tradeoff that function's own doc comment already accepts for
/// [`find_first_by_local_name`]), then that level's own `a:defRPr/
/// a:solidFill`, via the same nested [`find_tag_start`]/[`find_tag_close`]
/// text-scanning idiom [`shape_solid_fill`]/[`shape_style_font_ref`]
/// already use for a shape's own opaque `UnknownBag` children — never a
/// parsed [`RawTree`], since a layout/master placeholder's matched
/// [`xenon_model::tree::Shape`] only ever carries its own captured bytes
/// here, not a tree node index into this shape's *own* originating part.
#[must_use]
pub fn lst_style_level_solid_fill(body_bag: &UnknownBag, level: u8) -> Option<FillRef> {
    let lst_style_bytes = body_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"lstStyle".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(lst_style_bytes).ok()?;
    let lvl_tag = lvl_ppr_tag_name(level);
    let lvl_start = find_tag_start(text, &lvl_tag)?;
    let lvl_end = find_tag_close(text, lvl_start, &lvl_tag)?;
    def_rpr_solid_fill_in(&text[lvl_start..lvl_end])
}

/// The first `a:defRPr`'s own `a:solidFill` color reference (base color +
/// its LR-A2 transform ops) within an arbitrary already-narrowed span.
///
/// Factored out of [`lst_style_level_solid_fill`] (whose `text` is one
/// `a:lvlNpPr` level entry) so the identical `a:defRPr/a:solidFill`
/// navigation can also serve a **paragraph's own `a:pPr/a:defRPr`**
/// ([`resolve_def_rpr_color_in`], used by
/// `crate::text::resolve_run_color_with_para_default`) without a second,
/// drift-prone copy of the same three nested scans. Works for either
/// caller because it locates `a:defRPr` itself first: passing a span that
/// *contains* the element and passing the element's own span both find it
/// (at some offset, and at offset 0, respectively).
fn def_rpr_solid_fill_in(text: &str) -> Option<FillRef> {
    let def_rpr_start = find_tag_start(text, "defRPr")?;
    let def_rpr_end = find_tag_close(text, def_rpr_start, "defRPr")?;
    let def_rpr_text = &text[def_rpr_start..def_rpr_end];
    let solid_fill_start = find_tag_start(def_rpr_text, "solidFill")?;
    let solid_fill_end = find_tag_close(def_rpr_text, solid_fill_start, "solidFill")?;
    color_ref_in(&def_rpr_text[solid_fill_start..solid_fill_end])
}

/// Fully resolve an `a:defRPr/a:solidFill` color out of `text` -- base
/// color ([`resolve_fill_color_ref`]) plus the full LR-A2 transform chain
/// ([`apply_color_transforms`]), exactly as
/// [`resolve_lst_style_level_color`] does for the `a:lstStyle` tier, but
/// for a span the caller has already narrowed itself.
///
/// The caller this exists for is a paragraph's own **`a:pPr/a:defRPr`**
/// (`crate::text::para_def_rpr_text`), which ECMA-376 §21.1.2.2.5 defines
/// as the default run properties for every run in that paragraph that
/// does not override them. `None` under the same conditions its
/// `a:lstStyle` sibling lists (no `a:defRPr`, no `a:solidFill` inside it,
/// an unsupported color kind, an unresolvable scheme name) -- every one
/// degrading to "this tier says nothing", never a fabricated color.
#[must_use]
pub fn resolve_def_rpr_color_in(
    text: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let fill_ref = def_rpr_solid_fill_in(text)?;
    let rgb = resolve_fill_color_ref(&fill_ref.base, clr_map, scheme)?;
    Some(apply_color_transforms(
        (rgb.r, rgb.g, rgb.b),
        &fill_ref.transforms,
    ))
}

/// `a:lvlNpPr`'s own tag name for a 0-based paragraph list level — the
/// same ECMA `N = level + 1` convention, clamped to `lvl9pPr`, as
/// `xenon_core::text::lvl_ppr_tag`. Returns an owned `String` (rather
/// than that function's own fixed `[u8; 7]`) since [`find_tag_start`]/
/// [`find_tag_close`] want a borrowed `&str` tag name to match against,
/// not a byte array.
fn lvl_ppr_tag_name(level: u8) -> String {
    let n = level.saturating_add(1).min(9);
    format!("lvl{n}pPr")
}

/// Fully resolve a shape's own `a:lstStyle` per-level `a:defRPr` color:
/// base color resolution ([`resolve_fill_color_ref`]) followed by the
/// full LR-A2 transform chain ([`apply_color_transforms`]) — the
/// `a:lstStyle` analog of [`resolve_shape_font_ref_color`]. `None` when
/// the shape has no `a:lstStyle` at all, no entry at this exact level, no
/// `a:defRPr/a:solidFill` there, an unsupported color kind, or an
/// unresolvable scheme name — every one of those degrades to "nothing to
/// inherit at this level" (REL-REQ-5: never fabricated), letting a caller
/// walking the placeholder chain ([`xenon_layout::placeholder::
/// resolve_placeholder_property`]) continue to the next level.
#[must_use]
pub fn resolve_lst_style_level_color(
    body_bag: &UnknownBag,
    level: u8,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let fill_ref = lst_style_level_solid_fill(body_bag, level)?;
    let rgb = resolve_fill_color_ref(&fill_ref.base, clr_map, scheme)?;
    Some(apply_color_transforms(
        (rgb.r, rgb.g, rgb.b),
        &fill_ref.transforms,
    ))
}

/// [`crate::text::tx_style_name_for_ph_type`]'s theme.rs-side duplicate —
/// `&str`-keyed (for [`find_tag_start`]/[`find_tag_close`]'s own `&str`
/// needle) rather than that function's byte-slice-keyed original (meant
/// for [`RawTree`]-node navigation via `find_first_by_local_name`) — same
/// "duplicate a small helper rather than share it across the crate-
/// internal module boundary" tradeoff [`lvl_ppr_tag_name`]'s own doc
/// comment already accepts for its sibling. ECMA's own type-class
/// grouping: `title`/`ctrTitle` -> `titleStyle`; `body`/`subTitle`, and an
/// absent `@type` (a `body`-typed placeholder by default) -> `bodyStyle`;
/// every other named type -> `otherStyle`.
fn tx_style_tag_name(ph_type: Option<&str>) -> &'static str {
    match ph_type {
        Some("title" | "ctrTitle") => "titleStyle",
        Some("body" | "subTitle") | None => "bodyStyle",
        Some(_) => "otherStyle",
    }
}

/// The master `p:txStyles` chain's own text-COLOR tier — [`lst_style_
/// level_solid_fill`]'s sibling one tier further out. Reached only when
/// neither a run's own direct color, its shape's `p:style/a:fontRef`, nor
/// the matching layout/master placeholder SHAPE's own `a:lstStyle` (all
/// three already tried first, closest-wins, by [`crate::text::
/// resolve_slide_text_runs_with_chain`]) resolves anything — the real,
/// pixel-verified gap `Test_Examples/pptx/poi_2411-Performance_Up.pptx`
/// slide13's own title run exposes: its `<p:ph type="title"/>` shape's
/// `<p:spPr/>` and `<a:lstStyle/>` are both empty at EVERY level (slide,
/// layout, AND the master's own title placeholder shape), yet real
/// PowerPoint still renders it in a real, non-black color — because that
/// color lives one tier further out still, on the slideMaster's own
/// `<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr><a:solidFill>` (ECMA's
/// *actual* title-color default, distinct from any placeholder SHAPE's
/// own `a:lstStyle`), previously unreached by any resolver in this crate.
///
/// Scans `master_tree`'s own source bytes (the whole slideMaster part —
/// `p:txStyles` sits outside `p:cSld` entirely, structurally unreachable
/// from a per-shape/per-paragraph walk) for its `p:txStyles` child, then
/// the matching `{title,body,other}Style` list ([`tx_style_tag_name`]),
/// then that list's own `a:lvlNpPr` entry at `level` ([`lvl_ppr_tag_name`]),
/// then that level's own `a:defRPr/a:solidFill` — the identical nested
/// [`find_tag_start`]/[`find_tag_close`]/[`color_ref_in`] scan
/// [`lst_style_level_solid_fill`] already uses one tier further in, with
/// two more navigation steps prepended for `p:txStyles`'s own extra
/// nesting. `None` at any missing step (no `p:txStyles` at all, no
/// matching style list, no entry at this exact level, no `a:defRPr/
/// a:solidFill` there, or unresolvable source bytes) — every one of those
/// is "nothing to inherit at this tier", never fabricated.
#[must_use]
pub fn master_tx_style_solid_fill(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
) -> Option<FillRef> {
    let text = std::str::from_utf8(master_tree.src()).ok()?;
    let tx_styles_start = find_tag_start(text, "txStyles")?;
    let tx_styles_end = find_tag_close(text, tx_styles_start, "txStyles")?;
    let tx_styles_text = &text[tx_styles_start..tx_styles_end];
    let style_tag = tx_style_tag_name(ph_type);
    let style_start = find_tag_start(tx_styles_text, style_tag)?;
    let style_end = find_tag_close(tx_styles_text, style_start, style_tag)?;
    let style_text = &tx_styles_text[style_start..style_end];
    let lvl_tag = lvl_ppr_tag_name(level);
    let lvl_start = find_tag_start(style_text, &lvl_tag)?;
    let lvl_end = find_tag_close(style_text, lvl_start, &lvl_tag)?;
    let lvl_text = &style_text[lvl_start..lvl_end];
    let def_rpr_start = find_tag_start(lvl_text, "defRPr")?;
    let def_rpr_end = find_tag_close(lvl_text, def_rpr_start, "defRPr")?;
    let def_rpr_text = &lvl_text[def_rpr_start..def_rpr_end];
    let solid_fill_start = find_tag_start(def_rpr_text, "solidFill")?;
    let solid_fill_end = find_tag_close(def_rpr_text, solid_fill_start, "solidFill")?;
    color_ref_in(&def_rpr_text[solid_fill_start..solid_fill_end])
}

/// Fully resolve [`master_tx_style_solid_fill`]'s own base color + LR-A2
/// transform chain — the master `p:txStyles` analog of
/// [`resolve_lst_style_level_color`]. `None` under the same conditions
/// that function's own doc comment lists.
#[must_use]
pub fn resolve_master_tx_style_color(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let fill_ref = master_tx_style_solid_fill(master_tree, ph_type, level)?;
    let rgb = resolve_fill_color_ref(&fill_ref.base, clr_map, scheme)?;
    Some(apply_color_transforms(
        (rgb.r, rgb.g, rgb.b),
        &fill_ref.transforms,
    ))
}

/// [`crate::text::default_text_style_algn`]'s own text-COLOR sibling --
/// `ppt/presentation.xml`'s `p:defaultTextStyle`, scanned the identical
/// `a:lvlNpPr` -> `a:defRPr` -> `a:solidFill` -> [`color_ref_in`] way
/// [`master_tx_style_solid_fill`] scans a master `p:txStyles` list, minus
/// that function's own leading `{title,body,other}Style` selection step --
/// `p:defaultTextStyle` is one unkeyed `CT_TextListStyle`, not three lists
/// keyed by placeholder type, the same "no `ph_type` argument at all"
/// shape [`default_text_style_algn`]'s own doc comment already establishes
/// for alignment. `None` at any missing step (no `p:defaultTextStyle` at
/// all, no entry at this exact level, no `a:defRPr/a:solidFill` there, an
/// unsupported color kind, or an unresolvable scheme name) -- every one of
/// those is "nothing to inherit at this tier", never fabricated, the same
/// posture every other reader in this chain already takes.
#[must_use]
pub fn default_text_style_solid_fill(presentation_tree: &RawTree, level: u8) -> Option<FillRef> {
    let text = std::str::from_utf8(presentation_tree.src()).ok()?;
    let style_start = find_tag_start(text, "defaultTextStyle")?;
    let style_end = find_tag_close(text, style_start, "defaultTextStyle")?;
    let style_text = &text[style_start..style_end];
    let lvl_tag = lvl_ppr_tag_name(level);
    let lvl_start = find_tag_start(style_text, &lvl_tag)?;
    let lvl_end = find_tag_close(style_text, lvl_start, &lvl_tag)?;
    let lvl_text = &style_text[lvl_start..lvl_end];
    let def_rpr_start = find_tag_start(lvl_text, "defRPr")?;
    let def_rpr_end = find_tag_close(lvl_text, def_rpr_start, "defRPr")?;
    let def_rpr_text = &lvl_text[def_rpr_start..def_rpr_end];
    let solid_fill_start = find_tag_start(def_rpr_text, "solidFill")?;
    let solid_fill_end = find_tag_close(def_rpr_text, solid_fill_start, "solidFill")?;
    color_ref_in(&def_rpr_text[solid_fill_start..solid_fill_end])
}

/// Fully resolve [`default_text_style_solid_fill`]'s own base color +
/// LR-A2 transform chain -- the `p:defaultTextStyle` analog of
/// [`resolve_master_tx_style_color`]. `None` under the same conditions
/// that function's own doc comment lists.
///
/// **ECMA-376's actual terminal color fallback, reached only when a run's
/// own direct color, its shape's `p:style/a:fontRef`, the matching
/// placeholder shape's own `a:lstStyle` chain, AND
/// [`resolve_master_tx_style_color`] all resolve nothing** -- applies
/// identically regardless of placeholder type, or to a shape with none at
/// all ([`crate::text::resolve_shape_text_runs`]'s own `placeholder_color`
/// computation reaches this tier unconditionally, not gated on
/// `shape.ph`, the same "not placeholder-gated" shape
/// [`default_text_style_algn`]'s own doc comment already establishes for
/// alignment).
///
/// **Why this tier, not [`resolve_master_tx_style_color`]'s own
/// `otherStyle`, is the one a genuinely non-placeholder shape must fall
/// through to**: already proven, independently, by
/// [`default_text_style_algn`]'s own fixture
/// (`Test_Examples/pptx/poi_45541_Footer.pptx` slide1) -- that deck's
/// master `p:otherStyle` names `algn="l"` while its own
/// `p:defaultTextStyle` names `algn="ctr"`, and real PowerPoint renders
/// centered, proving a shape with no `p:ph` at all never reaches
/// `p:txStyles`, master-tier or not. `crate::text`'s own
/// `resolve_slide_text_runs_with_chain_does_not_fabricate_a_master_txstyles_color_for_a_non_placeholder_shape`
/// test pins the color half of that same rule directly (asserting
/// [`DEFAULT_TEXT_COLOR`]-equivalent behavior, not a master `otherStyle`
/// color, for exactly this shape).
///
/// **The real, pixel-verified gap this tier itself closes**:
/// `Test_Examples/pptx/lo_sd_tdf123684.pptx` slide1's own "TextBox 3" -- a
/// genuinely non-placeholder shape (`<p:cNvSpPr txBox="1"/>`, no `p:ph`
/// child at all) whose six runs are bare `<a:rPr lang="en-US" .../>`, no
/// color anywhere in their own chain. Real PowerPoint renders them white;
/// this deck's own `ppt/presentation.xml`'s
/// `p:defaultTextStyle/a:lvl1pPr/a:defRPr/a:solidFill` names
/// `<a:schemeClr val="tx1"/>`, which this slide's inverted `p:clrMap`
/// (`bg1="dk1" tx1="lt1"`) resolves to the deck's own "Ion" theme `lt1`
/// slot (`FFFFFF`) -- the exact color real PowerPoint renders. (This
/// fixture's own master `p:otherStyle` happens to name the identical
/// `tx1`/`sz="1800"` pair, so a fix routed through that tier instead would
/// have passed this one deck by coincidence while still failing the
/// general, `poi_45541_Footer.pptx`-proven rule above -- see
/// [`crate::text::default_text_style_sz_centipt`]'s own doc comment for
/// the size-tier half of that same coincidence.)
#[must_use]
pub fn default_text_style_color(
    presentation_tree: &RawTree,
    level: u8,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let fill_ref = default_text_style_solid_fill(presentation_tree, level)?;
    let rgb = resolve_fill_color_ref(&fill_ref.base, clr_map, scheme)?;
    Some(apply_color_transforms(
        (rgb.r, rgb.g, rgb.b),
        &fill_ref.transforms,
    ))
}

/// `a:fmtScheme/a:fillStyleLst`'s `idx`-th entry (1-based, ECMA's
/// convention â€” `idx == 0` always means "no fill" and is never looked up
/// here), as the arena index of its `<a:schemeClr val="phClr">` color
/// child, but **only** when the entry is a plain solid fill whose color
/// is `phClr` â€” the only list-entry shape this slice resolves. Gradient/
/// pattern fills, or a non-`phClr` color, are recorded as present but
/// unsupported (`None`, same as "no such slot" â€” callers that need to
/// tell "unsupported" apart from "absent" would need a richer return
/// type; this slice does not). Shared lookup behind
/// [`fill_style_slot_is_phclr_solid`] (the boolean predicate) and
/// [`fill_style_slot_phclr_ops`] (the ops-extracting sibling that needs
/// the node, not just a yes/no) â€” same "find the idx-th list entry, then
/// decide what to do with it" shape as [`find_ln_style_entry`]'s line-
/// category counterpart.
fn find_fill_style_phclr_node(theme_tree: &RawTree, idx: u32) -> Option<usize> {
    find_phclr_solid_node_in_list(theme_tree, b"fillStyleLst", idx)
}

/// Shared by [`find_fill_style_phclr_node`] (shapes' `a:fillRef`/`a:lnRef`,
/// always `a:fillStyleLst`) and [`find_bg_fill_style_phclr_node`]
/// (`p:bgRef`, `a:fillStyleLst` **or** `a:bgFillStyleLst` depending on its
/// own idx range â€” see [`bg_style_slot_phclr_ops`]) â€” same "find the
/// 1-based idx-th list entry, then check it's a plain `phClr` solid fill"
/// shape, parameterized only on which style-matrix list to search.
fn find_phclr_solid_node_in_list(
    theme_tree: &RawTree,
    list_local_name: &[u8],
    one_based_idx: u32,
) -> Option<usize> {
    let entry = find_style_list_entry(theme_tree, list_local_name, one_based_idx)?;
    let RawKind::Element {
        name,
        children: entry_children,
        ..
    } = &theme_tree.node(entry).kind
    else {
        return None;
    };
    if local_tag(name) != b"solidFill" {
        return None; // gradFill/pattFill/blipFill: not resolved by this slice
    }
    entry_children.iter().copied().find(|&c| {
        let RawKind::Element {
            name: color_name,
            attrs,
            ..
        } = &theme_tree.node(c).kind
        else {
            return false;
        };
        local_tag(color_name) == b"schemeClr"
            && attrs
                .iter()
                .any(|a| a.name.as_slice() == b"val" && a.value_raw == b"phClr")
    })
}

/// The shared "find the 1-based `one_based_idx`-th *element* child of
/// `list_local_name` (`a:fillStyleLst` or `a:bgFillStyleLst`), anywhere
/// under the theme tree's root" step behind both
/// [`find_phclr_solid_node_in_list`] (which further requires the entry be
/// a plain `phClr` solid fill) and [`find_style_list_blip_node`] (which
/// further requires it be a `blipFill`) — factored out once a second kind
/// of style-matrix-entry consumer needed the identical lookup (background
/// `p:bgRef` resolving to a `blipFill`-kind `a:bgFillStyleLst`/
/// `a:fillStyleLst` entry, SPEC-04's "1000-offset" convention,
/// [`bg_style_slot_blip_embed`]). `one_based_idx == 0` is always `None` —
/// ECMA reserves `idx="0"` for "no fill", never a real list position —
/// same posture the solid-fill-only caller already had before this
/// extraction.
fn find_style_list_entry(
    theme_tree: &RawTree,
    list_local_name: &[u8],
    one_based_idx: u32,
) -> Option<usize> {
    if one_based_idx == 0 {
        return None;
    }
    let list_node = find_first_by_local_name(theme_tree, theme_tree.root_index(), list_local_name)?;
    let RawKind::Element { children, .. } = &theme_tree.node(list_node).kind else {
        return None;
    };
    // `children` includes whitespace text nodes between elements (and any
    // comments/PIs) â€” index into *element* children only, matching the
    // 1-based ECMA style-matrix position, not the raw child-node list.
    let element_children: Vec<usize> = children
        .iter()
        .copied()
        .filter(|&c| matches!(theme_tree.node(c).kind, RawKind::Element { .. }))
        .collect();
    element_children.get((one_based_idx - 1) as usize).copied()
}

/// [`find_phclr_solid_node_in_list`]'s `blipFill`-kind sibling: the
/// `one_based_idx`-th entry of `list_local_name` ([`find_style_list_entry`]),
/// only when that entry's own element name is `a:blipFill` — `None` for
/// every other `EG_FillProperties` choice (`solidFill`/`gradFill`/
/// `pattFill`), the same "present but wrong kind, not absent" posture the
/// phClr-solid sibling already has for its own excluded kinds. Returns
/// the `blipFill` element's own node index (not a color/phClr child —
/// unlike the solid-fill sibling there is no single color node to drill
/// into here; [`bg_style_slot_blip_embed`]/[`bg_style_slot_blip_tile`]
/// each read whatever sub-detail they need straight from this node's own
/// raw span, the same "raw span, not further-lifted" posture
/// [`bg_blip_fill`]/[`bg_blip_fill_tile`] already use for the *direct*
/// `p:bgPr/a:blipFill` case).
fn find_style_list_blip_node(
    theme_tree: &RawTree,
    list_local_name: &[u8],
    one_based_idx: u32,
) -> Option<usize> {
    let entry = find_style_list_entry(theme_tree, list_local_name, one_based_idx)?;
    let RawKind::Element { name, .. } = &theme_tree.node(entry).kind else {
        return None;
    };
    (local_tag(name) == b"blipFill").then_some(entry)
}

/// [`find_style_list_blip_node`]'s `gradFill`-kind sibling: the
/// `one_based_idx`-th entry of `list_local_name`
/// ([`find_style_list_entry`]), only when that entry's own element name
/// is `a:gradFill` — `None` for every other `EG_FillProperties` choice,
/// the same "present but wrong kind, not absent" posture both the
/// `phClr`-solid and `blipFill` siblings already have. Returns the
/// `gradFill` element's own node index (not a color child — a gradient
/// has a whole `a:gsLst` of them), since every consumer
/// ([`grad_style_entry_stops_and_angle`], [`bg_style_slot_grad_fill`])
/// scans that entry's own raw span.
///
/// Extracted when the *background* category needed the identical lookup
/// against `a:bgFillStyleLst` rather than `a:fillStyleLst`: the shape
/// category's own [`find_grad_style_entry_node`] had hand-inlined
/// [`find_style_list_entry`]'s body with `fillStyleLst` hardcoded, and
/// now delegates here instead — one lookup, two lists, the same
/// consolidation [`find_style_list_entry`]'s own doc comment already
/// records for the solid/`blipFill` pair.
fn find_style_list_grad_node(
    theme_tree: &RawTree,
    list_local_name: &[u8],
    one_based_idx: u32,
) -> Option<usize> {
    let entry = find_style_list_entry(theme_tree, list_local_name, one_based_idx)?;
    let RawKind::Element { name, .. } = &theme_tree.node(entry).kind else {
        return None;
    };
    (local_tag(name) == b"gradFill").then_some(entry)
}

/// `a:fmtScheme/a:bgFillStyleLst`'s `one_based_idx`-th entry (already
/// offset down from a raw `p:bgRef@idx` > 1000 by the caller, see
/// [`bg_style_slot_phclr_ops`]) â€” the background-only style-matrix list
/// SPEC-04's own "1000-offset `bgFillStyleLst` convention" addresses,
/// distinct from the `a:fillStyleLst` shapes' own `a:fillRef`/`a:lnRef`
/// share. Same "plain `phClr` solid fill only" scope as
/// [`find_fill_style_phclr_node`] â€” gradient/pattern background
/// style-list entries stay present-but-unresolved.
fn find_bg_fill_style_phclr_node(theme_tree: &RawTree, one_based_idx: u32) -> Option<usize> {
    find_phclr_solid_node_in_list(theme_tree, b"bgFillStyleLst", one_based_idx)
}

/// Is `a:fmtScheme/a:fillStyleLst`'s `idx`-th entry a plain solid fill
/// whose color is `a:schemeClr val="phClr"` â€” see
/// [`find_fill_style_phclr_node`] for the shape this resolves.
#[must_use]
pub fn fill_style_slot_is_phclr_solid(theme_tree: &RawTree, idx: u32) -> bool {
    find_fill_style_phclr_node(theme_tree, idx).is_some()
}

/// If `a:fmtScheme/a:fillStyleLst`'s `idx`-th entry is a plain `phClr`
/// solid fill ([`find_fill_style_phclr_node`]), that entry's own
/// `<a:schemeClr val="phClr">` transform-child ops, in document order
/// (empty, not `None`, for a bare `<a:schemeClr val="phClr"/>` with no
/// children â€” `None` means "not a phClr-solid entry at all", distinct
/// from "phClr-solid with zero of its own ops"). These are the ops that
/// compose *after* the `a:fillRef`'s own ops when substituting for the
/// placeholder â€” see the module docs' composition note and
/// [`resolve_shape_fill_full`].
#[must_use]
pub fn fill_style_slot_phclr_ops(theme_tree: &RawTree, idx: u32) -> Option<Vec<ColorTransformOp>> {
    let phclr_node = find_fill_style_phclr_node(theme_tree, idx)?;
    Some(color_transform_ops_from_children(theme_tree, phclr_node))
}

/// Fully resolve a shape's fill color: its own `p:spPr/a:solidFill` first
/// (direct properties always win over style references, ECMA's stated
/// precedence), falling back to `p:style/a:fillRef` when the referenced
/// style-matrix slot is a plain `phClr` solid fill
/// ([`fill_style_slot_phclr_ops`]) â€” composing the `a:fillRef`'s own
/// transform ops (applied first, substituting for `phClr`) with the
/// style-list entry's own ops on that `phClr` placeholder (applied
/// second, on top of the substituted value) as a single ordered chain
/// through one [`apply_color_transforms`] call, per the module docs'
/// composition note.
///
/// **Graceful degrade, mirroring [`resolve_slide_background`]'s posture**:
/// `theme_tree` is `Option<&RawTree>`, not a bare `&RawTree` -- the first,
/// unconditional tier above (a shape's own direct/literal `a:solidFill`,
/// via [`resolve_shape_fill`]) needs no theme at all, so a slide whose
/// slideMaster/theme chain is missing or unresolvable still gets that
/// tier's colors. Only the later `p:style/a:fillRef` style-matrix tier
/// below (which genuinely needs the theme's own `a:fmtScheme/a:fillStyleLst`)
/// is gated on `theme_tree.is_some()`, via the early `?` a few lines down.
#[must_use]
pub fn resolve_shape_fill_full(
    shape_bag: &UnknownBag,
    sp_pr_bag: &UnknownBag,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    parent_group_fill: Option<&ResolvedColor>,
) -> Option<ResolvedColor> {
    if let Some(c) = resolve_shape_fill(sp_pr_bag, clr_map, scheme) {
        return Some(c);
    }
    if shape_has_any_direct_fill(sp_pr_bag) {
        // A direct a:gradFill/a:blipFill/a:pattFill/a:noFill (some kind
        // this function doesn't itself resolve a color from) is still a
        // real, authored EG_FillProperties choice -- ECMA's own
        // precedence is "direct properties win", not "the specific
        // *solid*-fill direct property wins", so p:style/a:fillRef must
        // not be consulted at all here, same as if this function's own
        // solid read had succeeded. `a:grpFill` is the one direct choice
        // this function *can* still resolve a color for -- SPEC-01's own
        // `FillRef::Group` variant ("inherit from group") -- using
        // whatever the caller already resolved for the immediate parent
        // group's own direct fill (never further recursion/style-ref on
        // the group's own side; see `collect_fills`'s own doc comment for
        // why that stays a deliberately narrow first slice).
        if shape_has_direct_grp_fill(sp_pr_bag) {
            return parent_group_fill.copied();
        }
        return None;
    }
    let style_ref = shape_style_fill_ref(shape_bag)?;
    // Graceful degrade (see this function's own doc comment): no theme
    // means no style-matrix tier, not a lost shape -- `resolve_shape_fill`
    // above already had its unconditional chance.
    let theme_tree = theme_tree?;
    let entry_ops = fill_style_slot_phclr_ops(theme_tree, style_ref.idx)?;
    let rgb = resolve_fill_color_ref(&style_ref.fill.base, clr_map, scheme)?;
    let mut ops = style_ref.fill.transforms;
    ops.extend(entry_ops);
    Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &ops))
}

/// `a:theme/a:objectDefaults/a:spDef` -- ECMA's `CT_ObjectStyleDefaults`'
/// shape-category default definition (SPEC-04 LR-A1 step 4, LR-REQ-21).
/// `a:objectDefaults` is a direct child of the theme root (`a:theme`,
/// sibling of `a:themeElements`), searched for recursively only because
/// that is this module's established idiom for "locate a known-unique
/// element somewhere under this root" ([`bg_solid_fill`]'s identical
/// `find_first_by_local_name` use for `p:cSld`); `a:spDef` itself is then
/// read as a strict *direct* child of `a:objectDefaults`
/// ([`direct_child_by_local_name`]), since `a:lnDef`/`a:txDef` are its
/// documented siblings, not nested inside it.
fn object_defaults_sp_def_node(theme_tree: &RawTree) -> Option<usize> {
    object_defaults_def_node(theme_tree, b"spDef")
}

/// [`object_defaults_sp_def_node`] generalized over **which**
/// `CT_ObjectStyleDefaults` child to read: `a:spDef` for shapes,
/// `a:txDef` for text boxes (`a:lnDef`, the third sibling, has no caller
/// here yet).
fn object_defaults_def_node(theme_tree: &RawTree, def_local: &[u8]) -> Option<usize> {
    let root = theme_tree.root_index();
    let object_defaults = find_first_by_local_name(theme_tree, root, b"objectDefaults")?;
    direct_child_by_local_name(theme_tree, object_defaults, def_local)
}

/// Which `a:objectDefaults` child governs a shape: ECMA-376
/// §20.1.6.7 `CT_ObjectStyleDefaults` defines `a:spDef` as the default
/// for **shapes**, `a:txDef` for **text boxes**, and `a:lnDef` for lines.
/// A `p:sp` carrying `<p:cNvSpPr txBox="1"/>` is a text box and therefore
/// takes `a:txDef`, never `a:spDef`.
///
/// **Real, pixel-verified bug this distinction closes**:
/// `Test_Examples/pptx/poi_bug65228.pptx`'s `slideMaster1.xml` holds
/// "TextBox 24" (`p:cNvPr id="8"`), the copyright footer -- a
/// `<p:cNvSpPr txBox="1"/>` with **no fill element and no `p:style`**, so
/// it reaches LR-A1 step 4. That deck's own theme authors **both**
/// `<a:spDef><a:spPr><a:solidFill><a:srgbClr val="000000"/>` and
/// `<a:txDef><a:spPr><a:noFill/>`. Reading `spDef` for it painted a solid
/// black band -- measured at 20335 near-black px spanning
/// `x 1442..2400, y 1369..1395`, whose EMU box
/// (`off(13733929,13044251) ext(9126071,246221)`) matches that shape's
/// own authored `a:xfrm` exactly -- where the real PowerPoint export is
/// plain white with (64,64,64) text. Real PowerPoint paints **zero**
/// black pixels anywhere on that slide.
fn object_defaults_def_local_for(is_text_box: bool) -> &'static [u8] {
    if is_text_box {
        b"txDef"
    } else {
        b"spDef"
    }
}

/// Whether a shape's own `p:nvSpPr/p:cNvSpPr` carries `@txBox="1"` --
/// i.e. whether ECMA considers this `p:sp` a **text box** rather than a
/// shape, which decides between `a:txDef` and `a:spDef`
/// ([`object_defaults_def_local_for`]).
///
/// `p:nvSpPr` is not in the P0 typed subset of `p:sp`
/// (`xenon_model::tree::Shape`'s own doc comment lists it as a preserved
/// unmodeled child), so it is read here straight off the shape's bag with
/// the same nested [`find_tag_start`]/[`extract_own_attr`] text-scan
/// idiom [`shape_style_fill_ref`] already uses for `p:style` -- no model
/// change needed. `@txBox` is an ECMA `xsd:boolean`, so `"1"`/`"true"`
/// both count and anything else (including an absent attribute) is
/// "not a text box", the same strict lexical reading
/// `crate::text`'s own `para_def_rpr_bool` applies.
#[must_use]
pub fn shape_is_text_box(shape_bag: &UnknownBag) -> bool {
    let Some(nv_bytes) = shape_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"nvSpPr".as_slice()))
        .map(|e| e.bytes.as_slice())
    else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(nv_bytes) else {
        return false;
    };
    let Some(c_nv_sp_pr) = find_tag_start(text, "cNvSpPr") else {
        return false;
    };
    matches!(
        extract_own_attr(text, c_nv_sp_pr, "txBox").as_deref(),
        Some("1" | "true")
    )
}

/// [`object_defaults_sp_def_node`]'s own `a:spPr`'s **direct** `a:solidFill`
/// child (LR-A1 step 4's most literal reading: an authored default color,
/// not a style-matrix indirection) -- [`shape_solid_fill`]'s objectDefaults-
/// level sibling, same "one recognized color child, plus its own transform
/// ops" extraction ([`color_ref_in`]) via the node's own exact byte span
/// (this module already has a parsed [`RawTree`] here, unlike the shape-
/// side `UnknownBag` byte-scan case [`shape_solid_fill`] itself needs).
#[must_use]
fn object_defaults_direct_fill(theme_tree: &RawTree) -> Option<FillRef> {
    object_defaults_direct_fill_in(theme_tree, b"spDef")
}

/// [`object_defaults_direct_fill`] over an explicit `a:spDef`/`a:txDef`
/// choice ([`object_defaults_def_local_for`]).
#[must_use]
fn object_defaults_direct_fill_in(theme_tree: &RawTree, def_local: &[u8]) -> Option<FillRef> {
    let def = object_defaults_def_node(theme_tree, def_local)?;
    let sp_pr = direct_child_by_local_name(theme_tree, def, b"spPr")?;
    let solid_fill = direct_child_by_local_name(theme_tree, sp_pr, b"solidFill")?;
    let text = std::str::from_utf8(theme_tree.bytes(theme_tree.node(solid_fill).span)).ok()?;
    color_ref_in(text)
}

/// [`object_defaults_sp_def_node`]'s own `a:style/a:fillRef` -- the
/// style-matrix index + `phClr`-substitute color reference every generic
/// shape without any resolvable direct/style-ref fill of its own (and,
/// once its placeholder chain -- if it has one -- is also exhausted)
/// falls back to. [`shape_style_fill_ref`]'s objectDefaults-level sibling;
/// PowerPoint's own built-in themes' real authoring convention (a bare
/// `a:objectDefaults/a:spDef/a:spPr/a:solidFill` is the rarer case in
/// practice -- most real `a:spDef`s carry only `a:style`'s four style-
/// matrix refs, same shape a shape's own `p:style` element takes).
/// Whether [`object_defaults_sp_def_node`]'s own `a:spPr` carries **any**
/// direct `EG_FillProperties` child ([`EG_FILL_PROPERTIES`]) --
/// [`shape_has_any_direct_fill`]'s objectDefaults-level sibling, reading
/// direct children of the parsed [`RawTree`] instead of an
/// [`UnknownBag`]'s entries, and enforcing the identical ECMA precedence
/// rule on the identical element list.
///
/// **Why `a:spDef` needs this guard too**: an `a:spDef` is itself just a
/// `CT_DefaultShapeDefinition` -- an `a:spPr` plus an `a:style`, exactly
/// the same two-part shape a real `p:sp` has. ECMA's "direct properties
/// win over the style-matrix reference" precedence is a property of that
/// pairing, not of being a slide-level shape, so it applies unchanged
/// inside the theme's own default definition.
#[must_use]
fn object_defaults_sp_def_has_any_direct_fill(theme_tree: &RawTree) -> bool {
    object_defaults_def_has_any_direct_fill(theme_tree, b"spDef")
}

/// [`object_defaults_sp_def_has_any_direct_fill`] over an explicit
/// `a:spDef`/`a:txDef` choice ([`object_defaults_def_local_for`]). The
/// guard matters just as much for `a:txDef`, whose overwhelmingly common
/// real-world authoring is exactly `<a:spPr><a:noFill/>...` -- the shape
/// `poi_bug65228.pptx`'s own theme takes.
#[must_use]
fn object_defaults_def_has_any_direct_fill(theme_tree: &RawTree, def_local: &[u8]) -> bool {
    let Some(def) = object_defaults_def_node(theme_tree, def_local) else {
        return false;
    };
    let Some(sp_pr) = direct_child_by_local_name(theme_tree, def, b"spPr") else {
        return false;
    };
    let RawKind::Element { children, .. } = &theme_tree.node(sp_pr).kind else {
        return false;
    };
    children.iter().copied().any(|c| {
        matches!(&theme_tree.node(c).kind,
            RawKind::Element { name, .. } if EG_FILL_PROPERTIES.contains(&local_tag(name)))
    })
}

#[must_use]
fn object_defaults_style_fill_ref(theme_tree: &RawTree) -> Option<StyleFillRef> {
    object_defaults_style_fill_ref_in(theme_tree, b"spDef")
}

/// [`object_defaults_style_fill_ref`] over an explicit `a:spDef`/`a:txDef`
/// choice ([`object_defaults_def_local_for`]).
#[must_use]
fn object_defaults_style_fill_ref_in(
    theme_tree: &RawTree,
    def_local: &[u8],
) -> Option<StyleFillRef> {
    let sp_def = object_defaults_def_node(theme_tree, def_local)?;
    let style = direct_child_by_local_name(theme_tree, sp_def, b"style")?;
    let fill_ref = direct_child_by_local_name(theme_tree, style, b"fillRef")?;
    let text = std::str::from_utf8(theme_tree.bytes(theme_tree.node(fill_ref).span)).ok()?;
    let fill_ref_start = find_tag_start(text, "fillRef")?;
    let idx: u32 = extract_own_attr(text, fill_ref_start, "idx").and_then(|s| s.parse().ok())?;
    let fill_ref_end = find_tag_close(text, fill_ref_start, "fillRef")?;
    let fill = color_ref_in(&text[fill_ref_start..fill_ref_end])?;
    Some(StyleFillRef { idx, fill })
}

/// SPEC-04 LR-A1 step 4 (LR-REQ-21), fill/line/effect category's fill
/// sub-category: the theme's own `a:objectDefaults/a:spDef` default fill,
/// resolved with exactly the same two-tier composition
/// [`resolve_shape_fill_full`] uses for a shape's own style ref -- direct
/// color first ([`object_defaults_direct_fill`]), falling through (not
/// just on absence but also on an unresolvable base color, same "keep
/// trying the next tier" behavior [`resolve_bg_full`] already established
/// for the background category) to `a:style/a:fillRef`'s style-matrix
/// indirection ([`object_defaults_style_fill_ref`] composed with
/// [`fill_style_slot_phclr_ops`]'s own `phClr`-placeholder ops, identical
/// substitution math). Called once per shape by
/// [`collect_fills_with_chain`], only after every earlier LR-A1 tier
/// (direct and style-ref) has already failed to resolve a color -- and,
/// per that function's own doc comment, only for shapes with **no** `p:ph`
/// placeholder link at all; a placeholder shape's own whole slide->layout->
/// master chain (step 3) is a complete, self-contained resolution in ECMA's
/// own model, with no further theme-wide-default step, so this function is
/// never even called for one, however that chain comes out. `None` when the
/// theme carries no usable `a:objectDefaults/a:spDef` at all (this module's
/// own doc comment records how common that is in real-world themes), in
/// which case the caller's own LR-A1 step 5 engine default applies exactly
/// as before this tier existed.
#[must_use]
pub fn resolve_object_defaults_fill(
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    resolve_object_defaults_fill_for(theme_tree, false, clr_map, scheme)
}

/// [`resolve_object_defaults_fill`] over ECMA's own
/// `CT_ObjectStyleDefaults` category split: `is_text_box` selects
/// `a:txDef` instead of `a:spDef` ([`object_defaults_def_local_for`] has
/// the rule and the real fixture). Every tier below behaves identically;
/// only *which* default definition is read changes.
///
/// **A text box never falls back to `a:spDef`.** When a theme authors no
/// `a:txDef` at all, this resolves `None` (no objectDefaults fill) rather
/// than borrowing the shape category's own default. That is both ECMA's
/// reading -- the two are separate, independently-optional categories,
/// not a chain -- and PowerPoint's own observed behavior: a text box
/// inserted into a deck whose theme has only an `a:spDef` still comes out
/// transparent, never filled with the shape default. Falling back would
/// reintroduce exactly the black-footer bug this split exists to fix, on
/// every deck whose theme happens to omit `a:txDef`.
#[must_use]
pub fn resolve_object_defaults_fill_for(
    theme_tree: &RawTree,
    is_text_box: bool,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let def_local = object_defaults_def_local_for(is_text_box);
    if let Some(FillRef { base, transforms }) = object_defaults_direct_fill_in(theme_tree, def_local)
    {
        if let Some(rgb) = resolve_fill_color_ref(&base, clr_map, scheme) {
            return Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &transforms));
        }
    }
    if object_defaults_def_has_any_direct_fill(theme_tree, def_local) {
        // Same ECMA precedence `resolve_shape_fill_full` already applies
        // to a real shape's own `p:spPr` (see `shape_has_any_direct_fill`):
        // any authored direct `EG_FillProperties` choice -- including a
        // kind this slice resolves no color from -- fully determines the
        // fill, so the sibling `a:style/a:fillRef` must not be consulted.
        //
        // The overwhelmingly common real-world case, and the one this
        // guard was root-caused against: PowerPoint's own exported themes
        // author `<a:spDef><a:spPr><a:noFill/><a:ln><a:noFill/></a:ln>
        // </a:spPr>` *alongside* a boilerplate `<a:style><a:fillRef
        // idx="1"><a:schemeClr val="accent1"/></a:fillRef>...</a:style>`.
        // `a:noFill` is the authored default; the `a:fillRef` is inert
        // under ECMA precedence. Reading the `a:fillRef` anyway painted
        // every fill-less non-placeholder shape in such a deck solid
        // accent1.
        //
        // Pixel-verified on `Test_Examples/pptx/poi_bug64693.pptx`
        // slide1: its "Content Placeholder 2" (`p:cNvPr id="8"`) is a
        // genuinely non-placeholder text box (`<p:cNvSpPr txBox="1"/>`,
        // empty `<p:nvPr/>`) whose `p:spPr` carries only `a:xfrm` +
        // `a:prstGeom`, and which has no `p:style` of its own -- so it
        // reached this tier. That slide's layout5 -> slideMaster3 ->
        // theme3 chain lands on exactly the `a:noFill` + `fillRef idx="1"
        // accent1` spDef above, with `accent1 = E9002F`. Pre-fix, Xenon
        // painted a 10733557x4690459 EMU `E9002F` rectangle over most of
        // the slide (measured: 546420 px of exactly (233,0,47), bbox
        // matching that shape's own authored `a:off`/`a:ext` to within
        // 0.3 px); real PowerPoint leaves it fully transparent.
        return None;
    }
    let style_ref = object_defaults_style_fill_ref_in(theme_tree, def_local)?;
    let entry_ops = fill_style_slot_phclr_ops(theme_tree, style_ref.idx)?;
    let rgb = resolve_fill_color_ref(&style_ref.fill.base, clr_map, scheme)?;
    let mut ops = style_ref.fill.transforms;
    ops.extend(entry_ops);
    Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &ops))
}

/// Whether `sp_pr_bag` has **any** direct `EG_FillProperties` child of
/// its own (`a:noFill`/`a:solidFill`/`a:gradFill`/`a:blipFill`/
/// `a:pattFill`/`a:grpFill` -- ECMA's full choice group) -- used by
/// [`resolve_shape_fill_full`] and [`resolve_shape_gradient_fill_full`]
/// to decide whether `p:style/a:fillRef` should be consulted at all: per
/// ECMA's own precedence, the presence of *any* direct fill element,
/// even one this engine doesn't itself resolve a color from (e.g. a
/// picture/pattern fill), means the shape's fill is fully determined by
/// its own direct properties -- the style-matrix reference must not be
/// consulted, regardless of which specific kind was authored. A real
/// bug this exact check fixes: a shape with a direct `a:solidFill` *and*
/// a `p:style/a:fillRef` pointing at a `gradFill` style-list slot
/// (`poi_54542_cropped_bitmap.pptx` slide1's "Rectangle 5" -- `fillRef
/// idx="3"` there is a real gradient slot in that file's own theme) must
/// render its own solid color, not a phantom style-ref gradient; without
/// this check, [`resolve_shape_gradient_fill_full`]'s own `shape_grad_
/// fill` probe (which looks specifically for `a:gradFill`, not any
/// fill kind) would find no *direct gradient* and incorrectly fall
/// through to the style-ref gradient instead.
fn shape_has_any_direct_fill(sp_pr_bag: &UnknownBag) -> bool {
    sp_pr_bag
        .entries()
        .iter()
        .any(|e| element_local_name(&e.bytes).is_some_and(|n| EG_FILL_PROPERTIES.contains(&n)))
}

/// ECMA-376's full `EG_FillProperties` choice group -- the six mutually
/// exclusive direct fill elements an `a:spPr` may carry. Single source of
/// truth shared by [`shape_has_any_direct_fill`] (a real shape's own
/// `p:spPr`, read out of an [`UnknownBag`]) and
/// [`object_defaults_sp_def_has_any_direct_fill`] (the theme's own
/// `a:objectDefaults/a:spDef/a:spPr`, read out of a [`RawTree`]) so the two
/// sides of the identical "direct properties win over the style-matrix
/// reference" rule can never drift apart.
const EG_FILL_PROPERTIES: [&[u8]; 6] = [
    b"noFill",
    b"solidFill",
    b"gradFill",
    b"blipFill",
    b"pattFill",
    b"grpFill",
];

/// Whether `sp_pr_bag`'s own direct `EG_FillProperties` choice is
/// specifically `<a:grpFill/>` — SPEC-01's own `FillRef` reference
/// enumeration names this variant explicitly ("`Group`, // grpFill:
/// inherit from group"): the shape paints with its **immediate parent
/// group's own fill**, not a color of its own. `a:grpFill` carries no
/// attributes/children (an empty marker element per ECMA's own
/// `CT_GroupFillProperties`), so this is a presence check only, the same
/// shape as [`shape_has_any_direct_fill`]'s own per-tag lookup.
fn shape_has_direct_grp_fill(sp_pr_bag: &UnknownBag) -> bool {
    sp_pr_bag
        .entries()
        .iter()
        .any(|e| element_local_name(&e.bytes) == Some(b"grpFill".as_slice()))
}

// --------------------------------------------------------------- line color
// (`a:lnRef`, `a:fillRef`'s style-matrix sibling â€” see the module docs'
// "Also reads line/stroke color" section)

/// A shape's `p:style/a:lnRef`: the style-matrix index it points at (0 =
/// "no line", same convention as `a:fillRef`) plus the color reference
/// (base + transform chain) declared as its own child.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleLineRef {
    /// `a:lnRef@idx`.
    pub idx: u32,
    /// The color `a:lnRef`'s own child declares.
    pub fill: FillRef,
}

/// Scan a shape's own `p:spPr` [`UnknownBag`] for its `a:ln` child (if
/// any) and extract the line color it declares directly
/// (`a:ln/a:solidFill/{a:schemeClr,a:srgbClr,a:sysClr,a:prstClr}`) via
/// [`color_ref_in`], same grammar as [`shape_solid_fill`]'s
/// `a:solidFill` reading â€” `a:ln` is a distinct bag entry (`p:spPr`'s
/// child, sibling to the shape's own top-level `a:solidFill`), never
/// confused with it. `None` when there is no `a:ln` entry, `a:ln`'s own
/// `EG_LineFillProperties` fill choice is not `a:solidFill` (`a:noFill`,
/// or a real but unsupported `a:gradFill`/`a:pattFill` outline), or that
/// `a:solidFill` has no recognized color child.
///
/// **Real-file-caught regression, the exact `bg_solid_fill` bug one
/// level down**: `a:ln`'s fill choice can genuinely be `a:gradFill` (a
/// gradient-stroked outline, real and reachable -- confirmed on
/// `lo_sd_tdf114848.pptx` slide1) whose own gradient stops are real
/// `a:schemeClr`/`a:srgbClr` elements nested arbitrarily deep inside
/// `<a:gsLst><a:gs>...`. Calling [`color_ref_in`] on `a:ln`'s *whole*
/// span (this function's first draft) found the gradient's first stop's
/// color and mistook it for `a:ln`'s own direct solid color -- this
/// function now finds each `EG_LineFillProperties` candidate tag's own
/// position and only scans for a color when `a:solidFill` genuinely
/// comes first (ECMA's own fill-choice-is-the-first-child sequence),
/// scoped to that `a:solidFill`'s own span, never the whole `a:ln`.
#[must_use]
pub fn shape_line_solid_fill(sp_pr_bag: &UnknownBag) -> Option<FillRef> {
    let ln_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"ln".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(ln_bytes).ok()?;
    let solid_start = find_tag_start(text, "solidFill")?;
    for other in ["gradFill", "pattFill", "noFill"] {
        if find_tag_start(text, other).is_some_and(|p| p < solid_start) {
            return None; // a:ln's real fill choice is not a:solidFill
        }
    }
    let solid_end = find_tag_close(text, solid_start, "solidFill")?;
    color_ref_in(&text[solid_start..solid_end])
}

/// Whether a shape's own `p:spPr/a:ln` has **any** direct
/// `EG_LineFillProperties` fill choice of its own (`a:noFill`/
/// `a:solidFill`/`a:gradFill`/`a:pattFill`) -- [`shape_has_any_direct_
/// fill`]'s line-category sibling, used by [`collect_strokes_with_
/// chain`] to decide whether placeholder-chain line-color inheritance
/// should be attempted at all: a shape whose own `a:ln` has a real
/// (even unsupported) fill choice, e.g. a gradient-stroked outline,
/// must never inherit a placeholder's line color -- that direct
/// property already fully determines the shape's own line, regardless
/// of whether this engine can itself resolve a color from it. `a:ln`
/// with no fill-choice child at all (e.g. only `@w` authored) returns
/// `false`, same as no `a:ln` at all -- both are genuinely "nothing of
/// its own to prefer over inheritance", unlike an authored-but-
/// unsupported fill kind.
fn shape_ln_has_any_direct_fill(sp_pr_bag: &UnknownBag) -> bool {
    let Some(ln_bytes) = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"ln".as_slice()))
        .map(|e| e.bytes.as_slice())
    else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(ln_bytes) else {
        return false;
    };
    ["noFill", "solidFill", "gradFill", "pattFill"]
        .iter()
        .any(|tag| find_tag_start(text, tag).is_some())
}

/// **FIX-PLAN-001 \S2.3 (remaining work item A.1)**: whether a shape has
/// a real, authored line specification *at all* -- a direct `p:spPr/
/// a:ln` element (regardless of whether it carries a fill choice this
/// engine resolves a color from -- even a bare `<a:ln w="19050"/>` with
/// only a dash preset and no fill child counts), or a `p:style/a:lnRef`
/// whose `idx` is non-zero (`idx == 0` is always "no line" by the
/// style-matrix convention, [`find_ln_style_entry`]'s own doc comment).
/// Deliberately independent of whether [`resolve_shape_line_color_full`]
/// actually resolves a color from either: that function conflates two
/// different questions by returning `None` for both "no line exists" and
/// "a real line exists but this engine can't resolve its color" -- this
/// predicate answers only the first question, so a caller can tell them
/// apart and paint a sensible default color for the second case instead
/// of nothing at all (real PowerPoint always paints an authored-but-
/// colorless line in an implicit default color, never omits it).
#[must_use]
fn shape_has_any_real_line(shape_bag: &UnknownBag, sp_pr_bag: &UnknownBag) -> bool {
    let direct_ln = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"ln".as_slice()))
        .map(|e| e.bytes.as_slice());
    // A `<a:ln/>` carrying NO attribute and NO element child authors no
    // line property whatsoever, so it is not a real line -- see
    // [`ln_element_is_bare`]. Any other `a:ln` is (`@w`, `a:prstDash`,
    // a fill choice, ... are all real authored properties).
    if direct_ln.is_some_and(|ln| !ln_element_is_bare(ln)) {
        return true;
    }
    style_line_ref_names_a_line(shape_bag)
}

/// Whether a shape's `p:style/a:lnRef` names a line at all: its `idx` is non-zero. `idx == 0` is ECMA's "no line" slot
/// ([`find_ln_style_entry`]), so a style that carries it states no line colour, and the colourless `a:ln` above it (a width, a dash,
/// a join, line ends) has nothing to draw.
///
/// **Measured against PowerPoint**: `tools/ppt-calibration/gen_line_ref_decks.py` draws twelve rectangles under no style,
/// `lnRef idx="0"`, `"1"` and `"2"`; every `idx="0"` box has no outline in the export whatever its `a:ln` states, and the
/// green `idx="1"`/`"2"` boxes have theirs at the authored width. In the corpus `poi_customGeo.pptx` slide 15's three
/// translucent overlay rectangles (`<a:ln><a:headEnd/><a:tailEnd/></a:ln>` under `lnRef idx="0"`) are drawn without an
/// outline, where this engine painted [`IMPLICIT_LINE_COLOR`] along their top and bottom edges.
#[must_use]
fn style_line_ref_names_a_line(shape_bag: &UnknownBag) -> bool {
    shape_style_line_ref(shape_bag).is_some_and(|r| r.idx != 0)
}

/// Whether an `a:ln` element is **completely empty**: no attributes on
/// its own start tag and no element children at all (`<a:ln/>`, or the
/// equivalent `<a:ln></a:ln>` / whitespace-only form).
///
/// ECMA-376's `CT_LineProperties` makes every one of its attributes and
/// every member of its `EG_LineFillProperties`/`EG_LineDashProperties`
/// groups optional. An `a:ln` with all of them absent therefore states
/// nothing about the line -- it is not "a line exists whose appearance I
/// cannot resolve" (which [`IMPLICIT_LINE_COLOR`] correctly exists for),
/// it is "no line property is specified at this level", identical in
/// meaning to omitting the element. So it must fall through to the
/// style/placeholder chain exactly as an absent `a:ln` does, and paint
/// nothing when that chain yields nothing.
///
/// **Measured, not assumed.** `Test_Examples/pptx/poi_aptia.pptx`
/// slide1's "Rectangle 4" (`p:cNvPr id="5"`, the "Senior Deputy
/// President Acton" text box) authors exactly `<a:noFill/><a:ln/>` and
/// is not a placeholder and has no `p:style`. PowerPoint's own export
/// paints plain slide background (4, 18, 53) along that box's edges;
/// this engine painted a 1px pure-black (0, 0, 0) rectangle there --
/// [`IMPLICIT_LINE_COLOR`] exactly -- because the bare element counted
/// as a real line. Sibling shape "Rectangle 2" on the same slide, whose
/// `p:spPr` omits `a:ln` entirely, was already correct, which is what
/// isolates the empty element as the trigger.
///
/// **Not a one-fixture rule**: a census of every `ppt/slides/slide1.xml`,
/// `ppt/slideLayouts/*` and `ppt/slideMasters/*` part in all 185 corpus
/// decks finds **508 bare `<a:ln/>` occurrences across 12 decks** (of
/// 2349 `a:ln` elements overall), so this is a construct real authoring
/// tools emit routinely, not a quirk of one file.
///
/// Deliberately byte-level on the stored element, matching every other
/// `a:ln` reader in this module ([`shape_ln_has_any_direct_fill`],
/// [`shape_ln_is_explicit_nofill`]): the `UnknownBag` keeps the element
/// verbatim and no parsed view of it exists at this layer. A byte span
/// that is not valid UTF-8, or has no `>` at all, is malformed rather
/// than empty, and returns `false` -- preserving the pre-existing
/// "a real line exists" answer rather than newly suppressing a line on
/// input this function cannot read.
#[must_use]
fn ln_element_is_bare(ln_bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(ln_bytes) else {
        return false;
    };
    let text = text.trim();
    let Some(gt) = text.find('>') else {
        return false;
    };
    // Any attribute at all is a real authored property. Attributes are
    // the only place `=` can appear inside a start tag.
    let start_tag = &text[..gt];
    if start_tag.contains('=') {
        return false;
    }
    // `<a:ln/>` (possibly `<a:ln  />`): self-closing and attribute-free.
    if start_tag.trim_end().ends_with('/') {
        return true;
    }
    // `<a:ln> ... </a:ln>`: bare iff the content holds no child element.
    let rest = &text[gt + 1..];
    let Some(close) = rest.rfind("</") else {
        return false;
    };
    !rest[..close].contains('<')
}

/// **FIX-PLAN-001 \S2.3/\S2.4**: whether a shape's own `p:spPr/a:ln` is
/// an *explicit* `<a:noFill/>` -- the one [`shape_has_any_real_line`]
/// case that must never get [`IMPLICIT_LINE_COLOR`]'s fallback, since an
/// explicit `a:noFill` is itself a real, direct declaration of "no
/// line", not "a line exists but this engine can't resolve its color"
/// (a bare `<a:ln w="..."/>` with no fill child at all, or an
/// `a:gradFill`/`a:pattFill`, both fall the other way -- a real line
/// exists, this engine just can't paint its exact appearance, so the
/// implicit default applies). Distinguishing these three shapes of
/// `a:ln` content is exactly the gap [`shape_ln_has_any_direct_fill`]'s
/// own doc comment already flags as too coarse for this purpose (it
/// treats "no fill child" and "no `a:ln` at all" the same way, which
/// [`shape_has_any_real_line`] exists to correct) -- and coarser still,
/// bundling `noFill` in with `solidFill`/`gradFill`/`pattFill`, which
/// this predicate exists to un-bundle for the one caller that needs to
/// tell `noFill` apart from the other three.
#[must_use]
fn shape_ln_is_explicit_nofill(sp_pr_bag: &UnknownBag) -> bool {
    let Some(ln_bytes) = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"ln".as_slice()))
        .map(|e| e.bytes.as_slice())
    else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(ln_bytes) else {
        return false;
    };
    find_tag_start(text, "noFill").is_some()
}

/// Whether a shape's own `a:ln` declares a fill that is **fully
/// transparent** — every color it names resolving to alpha `0`.
///
/// This is the same kind of "the document explicitly says this line is
/// not visible" declaration [`shape_ln_is_explicit_nofill`] detects, just
/// spelled with an alpha channel instead of `a:noFill`, and it must
/// likewise suppress [`IMPLICIT_LINE_COLOR`]. It matters specifically for
/// the fill kinds [`resolve_shape_line_color_full`] deliberately resolves
/// **no** color from: that function returns `None` for an `a:ln` whose
/// direct fill is an `a:gradFill`, and its caller would then substitute
/// the implicit *opaque black* — turning an invisible line into a heavy
/// black outline.
///
/// Driving case (`Test_Examples/pptx/lo_sd_tdf149588_transparentSolidFill.
/// pptx` slide 1, "Freeform 17"): `<a:ln w="152400" cap="rnd">
/// <a:gradFill ...><a:gsLst><a:gs pos="0"><a:schemeClr val="accent1">
/// <a:lumMod val="60000"/><a:lumOff val="40000"/><a:alpha val="0"/>
/// </a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="accent3">
/// <a:lumMod val="75000"/><a:alpha val="0"/></a:schemeClr></a:gs>
/// </a:gsLst>...</a:gradFill></a:ln>` — both stops fully transparent, so
/// real PowerPoint paints nothing at all. That same slide's other six
/// freeforms author the identical intent as `a:solidFill` instead, and
/// those already resolved correctly (their alpha survives into
/// [`ResolvedColor::a`] and the backend honors it) — which is exactly why
/// only the one `a:gradFill`-lined shape rendered a black box.
///
/// Deliberately narrow: a gradient with *any* non-transparent stop is
/// still "a real line this engine cannot resolve a color from" and keeps
/// its pre-existing [`IMPLICIT_LINE_COLOR`] fallback, unchanged. Only the
/// wholly-invisible case is reclassified.
#[must_use]
fn shape_ln_is_fully_transparent(
    sp_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> bool {
    let Some(ln_bytes) = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"ln".as_slice()))
        .map(|e| e.bytes.as_slice())
    else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(ln_bytes) else {
        return false;
    };
    let is_transparent = |fill: &FillRef| {
        resolve_fill_color_ref(&fill.base, clr_map, scheme)
            .map(|rgb| apply_color_transforms((rgb.r, rgb.g, rgb.b), &fill.transforms))
            .is_some_and(|c| c.a == 0)
    };
    // `a:gradFill`: transparent only when *every* stop is.
    if let Some(grad_start) = find_tag_start(text, "gradFill") {
        let Some(grad_end) = find_tag_close(text, grad_start, "gradFill") else {
            return false;
        };
        return parse_gs_lst(&text[grad_start..grad_end])
            .is_some_and(|stops| stops.iter().all(|s| is_transparent(&s.fill)));
    }
    // `a:solidFill`: the single color decides. (Already handled correctly
    // end-to-end today -- included so this predicate means what its name
    // says rather than silently covering only one fill kind.)
    if let Some(solid_start) = find_tag_start(text, "solidFill") {
        let Some(solid_end) = find_tag_close(text, solid_start, "solidFill") else {
            return false;
        };
        return color_ref_in(&text[solid_start..solid_end]).is_some_and(|f| is_transparent(&f));
    }
    false
}

/// A shape's own `p:spPr/a:ln` whose `EG_LineFillProperties` choice is an
/// `a:gradFill`, collapsed to the one flat color that best stands in for
/// it ([`grad_fill_span_mean_color`]) -- [`shape_line_solid_fill`]'s
/// gradient-category sibling, and the reason a gradient-stroked outline
/// no longer lands on [`IMPLICIT_LINE_COLOR`].
///
/// **Why this is worth an approximation** (`Test_Examples/pptx/
/// lo_sd_tdf114848.pptx` slide 1, "Subtitle 2"): that shape's `a:ln` is a
/// three-stop `accent1` gradient of `a:tint` 66%/44.5%/23.5% -- pale
/// blues, every one of them, over a pale blue gradient-filled box.
/// PowerPoint's own render shows no discernible outline at all. This
/// engine painted [`IMPLICIT_LINE_COLOR`] instead: a hard, opaque **black**
/// rectangle around the box, the single most conspicuous error on that
/// slide. The mean of those three stops is a pale blue that all but
/// disappears against the same box, which is what PowerPoint shows.
///
/// The `a:gradFill`-comes-first guard mirrors [`shape_line_solid_fill`]'s
/// own from the other side: `EG_LineFillProperties` is a choice group with
/// exactly one member, so a span containing both is only honored for
/// whichever element genuinely comes first, never for both.
///
/// `None` when there is no `a:ln`, its fill choice is not `a:gradFill`,
/// the gradient has fewer than two resolvable stops, **or** the mean comes
/// out fully transparent. That last case is deliberate: an all-transparent
/// gradient line is already classified one level up as "the document says
/// this line is not visible" ([`shape_ln_is_fully_transparent`], with its
/// own real fixture and its own end-to-end test). Returning a transparent
/// color here instead would push a stroke entry that paints nothing into
/// tables that previously had no entry at all -- a needless change to a
/// path that is already correct.
#[must_use]
fn shape_ln_gradient_mean_color(
    sp_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let ln_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"ln".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(ln_bytes).ok()?;
    let grad_start = find_tag_start(text, "gradFill")?;
    for other in ["solidFill", "pattFill", "noFill"] {
        if find_tag_start(text, other).is_some_and(|p| p < grad_start) {
            return None; // a:ln's real fill choice is not a:gradFill
        }
    }
    let grad_end = find_tag_close(text, grad_start, "gradFill")?;
    let mean = grad_fill_span_mean_color(&text[grad_start..grad_end], clr_map, scheme)?;
    (mean.a != 0).then_some(mean)
}

/// **FIX-PLAN-001 \S2.3**: real PowerPoint's implicit line color when a
/// real `a:ln` (or a non-zero-`idx` style-ref line) exists but resolves
/// no color of its own through any mechanism this engine understands --
/// matches [`resolve_shape_line_color_full`]'s own black terminal
/// default philosophy for the pre-fix behavior this replaces, now scoped
/// to only the case where a line genuinely exists ([`shape_has_any_real_
/// line`]), never fabricated for a shape with no line at all.
const IMPLICIT_LINE_COLOR: ResolvedColor = ResolvedColor {
    r: 0,
    g: 0,
    b: 0,
    a: 255,
};

/// Scan a shape's own `p:spPr` [`UnknownBag`] for its `a:ln` child and
/// extract its own `@w` (EMU) -- the direct-properties half of stroke
/// *width* resolution, [`shape_line_solid_fill`]'s width-category
/// sibling (same "find the `ln` bag entry" first step, different
/// attribute read afterward -- `@w` is on `a:ln` itself, not one of its
/// children, so this reads the tag's own attributes at position 0
/// rather than scanning for a nested element). `None` when there is no
/// `a:ln` entry or its `@w` is absent/unparseable -- callers fall back
/// further (style-ref, then the spec's own hairline default), never
/// treat `None` as "width zero".
#[must_use]
pub fn shape_ln_width(sp_pr_bag: &UnknownBag) -> Option<i64> {
    let ln_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"ln".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(ln_bytes).ok()?;
    extract_own_attr(text, 0, "w").and_then(|s| s.parse().ok())
}

/// Scan a shape's own `p:spPr` [`UnknownBag`] for its `a:ln` child and
/// extract its `@cap` attribute, its join-choice child element
/// (`a:round`/`a:bevel`/`a:miter`), and its `a:prstDash@val` child --
/// `spec05.tex`'s own data table: `"@cap: flat,round,sq -> butt/round/
/// square caps"`, `"a:round/bevel/miter -> join, miter limit 8.0 fixed"`
/// (the fixed-8 policy is why there is no `lim` read here -- see
/// [`xenon_raster::backend::LineJoin`]'s own doc comment), and the
/// separate "Dash & arrowhead reference" table's eleven-preset pattern
/// vocabulary ([`xenon_raster::backend::DashPattern`]). Direct
/// properties only (no `p:style/a:lnRef` style-ref for this category
/// yet, same incremental order width/color themselves followed, and the
/// same scope cap/join themselves already settled for). `None` only
/// when there is no `a:ln` entry at all; an `a:ln` with none of `@cap`/a
/// recognized join child/a recognized `a:prstDash@val` still resolves to
/// `Some(StrokeStyle::default())` (butt cap, miter join, solid/no dash)
/// -- distinct from "no `a:ln` at all", even though both currently
/// produce the same value.
#[must_use]
pub fn shape_ln_style(sp_pr_bag: &UnknownBag) -> Option<StrokeStyle> {
    let ln_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"ln".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(ln_bytes).ok()?;
    let cap = match extract_own_attr(text, 0, "cap").as_deref() {
        Some("rnd") => LineCap::Round,
        Some("sq") => LineCap::Square,
        _ => LineCap::Butt,
    };
    let join = if find_tag_start(text, "round").is_some() {
        LineJoin::Round
    } else if find_tag_start(text, "bevel").is_some() {
        LineJoin::Bevel
    } else {
        LineJoin::Miter
    };
    let dash = shape_ln_dash_in(text);
    Some(StrokeStyle {
        cap,
        join,
        dash,
        // An authored `a:ln` is an ordinary shape outline: PowerPoint
        // snaps those onto the pixel grid, so this stays `false` (only
        // synthetic table grid lines opt in -- see that field's own doc
        // comment).
        subpixel_position: false,
    })
}

/// `a:prstDash@val` -> [`DashPattern`], read from an `a:ln` element's own
/// raw text span (`text`, the same span [`shape_ln_style`] already has in
/// hand) -- ECMA's own eleven-value vocabulary
/// (`spec05.tex`'s "Dash & arrowhead reference" table), unrecognized
/// values and `val="solid"` both mapping to [`DashPattern::Solid`] (a
/// conformant document never authors an unrecognized value, but this
/// keeps the function total rather than `Option`-wrapping a case with no
/// meaningfully different fallback). `a:custDash` (arbitrary `ds`/`sp`
/// run pairs, Pct1000 of width) is out of scope for this slice -- only
/// `a:prstDash`'s named presets.
pub(crate) fn shape_ln_dash_in(text: &str) -> DashPattern {
    let Some(dash_start) = find_tag_start(text, "prstDash") else {
        return DashPattern::Solid;
    };
    match extract_own_attr(text, dash_start, "val").as_deref() {
        Some("dot") => DashPattern::Dot,
        Some("dash") => DashPattern::Dash,
        Some("lgDash") => DashPattern::LgDash,
        Some("dashDot") => DashPattern::DashDot,
        Some("lgDashDot") => DashPattern::LgDashDot,
        Some("lgDashDotDot") => DashPattern::LgDashDotDot,
        Some("sysDash") => DashPattern::SysDash,
        Some("sysDot") => DashPattern::SysDot,
        Some("sysDashDot") => DashPattern::SysDashDot,
        Some("sysDashDotDot") => DashPattern::SysDashDotDot,
        _ => DashPattern::Solid, // "solid", or an unrecognized value
    }
}

/// Scan a shape's own `p:spPr` [`UnknownBag`] for its `a:ln` child and
/// extract whether its `a:headEnd`/`a:tailEnd` children ([`LineEndArrows`],
/// ECMA-376 §20.1.8.32/.33 `CT_LineEndProperties`) author a paintable
/// arrowhead -- the exact "find `a:ln`'s own text span, scan it for a
/// child tag" shape [`shape_ln_dash_in`] already established one call up,
/// applied to a different child pair. `None` when there is no `a:ln`
/// entry at all -- same "no line, no line-end properties either"
/// convention every other `a:ln`-scoped reader in this module already
/// has; an `a:ln` with neither `a:headEnd` nor `a:tailEnd` (or with one/
/// both present but resolving to something other than `type="triangle"`/
/// `"arrow"`) still resolves to `Some(LineEndArrows::default())` (both
/// `false`), distinct from "no `a:ln` at all" the same way [`shape_ln_
/// style`]'s own `Some(StrokeStyle::default())` case is.
#[must_use]
pub fn shape_ln_end_arrows(sp_pr_bag: &UnknownBag) -> Option<LineEndArrows> {
    let ln_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"ln".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(ln_bytes).ok()?;
    Some(LineEndArrows {
        head: shape_ln_end_is_paintable_arrow(text, "headEnd"),
        tail: shape_ln_end_is_paintable_arrow(text, "tailEnd"),
    })
}

/// `a:ln`'s own raw text span (`text`, the same span [`shape_ln_end_
/// arrows`] already has in hand) -> whether the named end tag (`tag` =
/// `"headEnd"`/`"tailEnd"`) is present and its own `@type` is one of this
/// engine's v1-supported arrowhead types -- `"triangle"` (ECMA-376's own
/// schema enum value) or `"arrow"` (a common non-schema alias real
/// authoring tools emit for the identical filled-triangle appearance;
/// the fixture this feature was built against, `python-pptx_test_
/// slides.pptx`, authors exactly `<a:tailEnd type="arrow"/>`). `false`
/// for an absent tag, an absent `@type`, or any other `@type` value
/// (`"stealth"`/`"diamond"`/`"oval"`/`"none"`) -- [`LineEndArrows`]'s own
/// doc comment has the full disclosed v1 scope.
fn shape_ln_end_is_paintable_arrow(text: &str, tag: &str) -> bool {
    let Some(tag_start) = find_tag_start(text, tag) else {
        return false;
    };
    matches!(
        extract_own_attr(text, tag_start, "type").as_deref(),
        Some("triangle") | Some("arrow")
    )
}

/// Scan a shape's *own* [`UnknownBag`] (`p:style`'s bytes, same source as
/// [`shape_style_fill_ref`]) for `p:style/a:lnRef` and extract its index
/// + color reference.
#[must_use]
pub fn shape_style_line_ref(shape_bag: &UnknownBag) -> Option<StyleLineRef> {
    let style_bytes = shape_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"style".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(style_bytes).ok()?;
    let ln_ref_start = find_tag_start(text, "lnRef")?;
    let idx: u32 = extract_own_attr(text, ln_ref_start, "idx").and_then(|s| s.parse().ok())?;
    let ln_ref_end = find_tag_close(text, ln_ref_start, "lnRef")?;
    let ln_ref_text = &text[ln_ref_start..ln_ref_end];
    let fill = color_ref_in(ln_ref_text)?;
    Some(StyleLineRef { idx, fill })
}

/// `a:fmtScheme/a:lnStyleLst`'s `idx`-th entry (1-based; `idx == 0` is
/// always "no line" by the style-matrix convention and is never looked
/// up), as the arena index of its `a:ln` element. Shared lookup behind
/// [`line_style_slot_is_phclr_solid`] (the color category) and
/// [`line_style_slot_width`] (the width category) -- both need the same
/// "find the idx-th `a:ln` list entry" step before reading different
/// attributes/children off of it.
fn find_ln_style_entry(theme_tree: &RawTree, idx: u32) -> Option<usize> {
    if idx == 0 {
        return None;
    }
    let list_node = find_first_by_local_name(theme_tree, theme_tree.root_index(), b"lnStyleLst")?;
    let RawKind::Element { children, .. } = &theme_tree.node(list_node).kind else {
        return None;
    };
    let element_children: Vec<usize> = children
        .iter()
        .copied()
        .filter(|&c| matches!(theme_tree.node(c).kind, RawKind::Element { .. }))
        .collect();
    let &entry = element_children.get((idx - 1) as usize)?;
    let RawKind::Element { name, .. } = &theme_tree.node(entry).kind else {
        return None;
    };
    if local_tag(name) != b"ln" {
        return None; // not even a line-style entry (shouldn't happen in conformant XML)
    }
    Some(entry)
}

/// `a:fmtScheme/a:lnStyleLst`'s `idx`-th entry's own `a:ln@w` (EMU) --
/// [`find_ln_style_entry`]'s width-category counterpart to
/// [`line_style_slot_is_phclr_solid`]. `None` for `idx == 0`, an
/// out-of-range `idx`, an absent `@w`, or an unparseable one -- callers
/// fall back further, never treat `None` as "width zero".
#[must_use]
pub fn line_style_slot_width(theme_tree: &RawTree, idx: u32) -> Option<i64> {
    let entry = find_ln_style_entry(theme_tree, idx)?;
    let RawKind::Element { attrs, .. } = &theme_tree.node(entry).kind else {
        return None;
    };
    let raw = attrs.iter().find(|a| a.name.as_slice() == b"w")?;
    std::str::from_utf8(&raw.value_raw).ok()?.parse().ok()
}

/// `a:fmtScheme/a:lnStyleLst`'s `idx`-th entry's own `a:ln/a:solidFill`
/// `<a:schemeClr val="phClr">` color child, as an arena index, but
/// **only** when that entry's fill is a plain `phClr` solid fill -- the
/// only line-style-list shape this slice resolves. Unlike
/// `a:fillStyleLst` (whose entries *are* the fill elements directly),
/// `a:lnStyleLst`'s entries are `a:ln` elements one level further in
/// (width/cap/dash properties plus a nested `a:solidFill`), so this looks
/// one level deeper than [`find_fill_style_phclr_node`] before checking
/// the same `phClr` condition. Shared lookup behind
/// [`line_style_slot_is_phclr_solid`] (the boolean predicate) and
/// [`line_style_slot_phclr_ops`] (the ops-extracting sibling).
fn find_ln_style_phclr_node(theme_tree: &RawTree, idx: u32) -> Option<usize> {
    let entry = find_ln_style_entry(theme_tree, idx)?;
    let RawKind::Element {
        children: ln_children,
        ..
    } = &theme_tree.node(entry).kind
    else {
        return None;
    };
    let &solid_fill = ln_children.iter().find(|&&c| {
        matches!(&theme_tree.node(c).kind, RawKind::Element { name, .. } if local_tag(name) == b"solidFill")
    })?; // gradFill/noFill/pattFill (or no fill at all): not resolved by this slice
    let RawKind::Element {
        children: solid_fill_children,
        ..
    } = &theme_tree.node(solid_fill).kind
    else {
        return None;
    };
    solid_fill_children.iter().copied().find(|&c| {
        let RawKind::Element {
            name: color_name,
            attrs,
            ..
        } = &theme_tree.node(c).kind
        else {
            return false;
        };
        local_tag(color_name) == b"schemeClr"
            && attrs
                .iter()
                .any(|a| a.name.as_slice() == b"val" && a.value_raw == b"phClr")
    })
}

/// Is `a:fmtScheme/a:lnStyleLst`'s `idx`-th entry an `a:ln` whose own
/// `a:solidFill` child is a plain `<a:schemeClr val="phClr"/>` -- see
/// [`find_ln_style_phclr_node`] for the shape this resolves.
#[must_use]
pub fn line_style_slot_is_phclr_solid(theme_tree: &RawTree, idx: u32) -> bool {
    find_ln_style_phclr_node(theme_tree, idx).is_some()
}

/// If `a:fmtScheme/a:lnStyleLst`'s `idx`-th entry is a plain `phClr`
/// solid fill ([`find_ln_style_phclr_node`]), that entry's own
/// `<a:schemeClr val="phClr">` transform-child ops, in document order
/// (empty, not `None`, for a bare `<a:schemeClr val="phClr"/>` -- `None`
/// means "not a phClr-solid entry", distinct from "phClr-solid with zero
/// of its own ops") -- [`fill_style_slot_phclr_ops`]'s line-category
/// sibling; see the module docs' composition note and
/// [`resolve_shape_line_color_full`].
#[must_use]
pub fn line_style_slot_phclr_ops(theme_tree: &RawTree, idx: u32) -> Option<Vec<ColorTransformOp>> {
    let phclr_node = find_ln_style_phclr_node(theme_tree, idx)?;
    Some(color_transform_ops_from_children(theme_tree, phclr_node))
}

/// Fully resolve a shape's line/stroke color: its own `p:spPr/a:ln/
/// a:solidFill` first (direct properties win over style references,
/// same ECMA precedence as the fill category), falling back to
/// `p:style/a:lnRef` when the referenced style-matrix slot is a plain
/// `phClr` solid fill ([`line_style_slot_phclr_ops`]) -- composing the
/// `a:lnRef`'s own transform ops with the style-list entry's own ops on
/// its `phClr` placeholder as a single ordered chain, the exact
/// [`resolve_shape_fill_full`] composition this mirrors for the line/
/// stroke category (see the module docs' composition note).
///
/// **FIX-PLAN-001 \S2.4**: an explicit, direct line-fill choice other
/// than `a:solidFill` (`a:noFill`/`a:gradFill`/`a:pattFill`,
/// [`shape_ln_has_any_direct_fill`]) must suppress the line entirely --
/// it must never fall through to `p:style/a:lnRef`, even when that
/// style-ref would otherwise resolve a real color. Direct properties win
/// over style references full stop; a direct `a:noFill` is exactly as
/// much a direct property as a direct `a:solidFill` is. This mirrors the
/// guard [`collect_strokes_with_chain`] already applies before
/// placeholder-chain inheritance -- this function did not previously
/// apply the same guard to its own `p:style/a:lnRef` fallback.
///
/// **Graceful degrade, the line/stroke-category mirror of
/// [`resolve_shape_fill_full`]'s own**: `theme_tree` is `Option<&RawTree>`
/// -- the unconditional first tier above (a shape's own direct
/// `a:ln/a:solidFill`) needs no theme, so it still resolves when the
/// slideMaster/theme chain is missing or unresolvable. Only the
/// `p:style/a:lnRef` style-matrix tier below is gated on
/// `theme_tree.is_some()`, via the early `?` a few lines down.
#[must_use]
pub fn resolve_shape_line_color_full(
    shape_bag: &UnknownBag,
    sp_pr_bag: &UnknownBag,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    if let Some(FillRef { base, transforms }) = shape_line_solid_fill(sp_pr_bag) {
        let rgb = resolve_fill_color_ref(&base, clr_map, scheme)?;
        return Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &transforms));
    }
    // A gradient-stroked outline (`a:ln`'s fill choice is an
    // `a:gradFill`): this engine has no gradient *stroke* -- every
    // gradient method on `RasterBackend` fills, none strokes -- so the
    // gradient collapses to its own axis-mean color
    // (`shape_ln_gradient_mean_color`, whose doc comment carries the
    // real fixture and the reason this beats the alternative). Placed
    // above the `shape_ln_has_any_direct_fill` return below, not
    // instead of it: that return still covers `a:noFill`/`a:pattFill`,
    // and the direct-properties-win precedence it protects is
    // unchanged -- a resolved gradient mean is *more* direct than the
    // `p:style/a:lnRef` fallback it keeps suppressed, not less.
    if let Some(mean) = shape_ln_gradient_mean_color(sp_pr_bag, clr_map, scheme) {
        return Some(mean);
    }
    if shape_ln_has_any_direct_fill(sp_pr_bag) {
        // A real, direct a:noFill/gradFill/pattFill already fully
        // determines this shape's own line (even though this engine
        // cannot itself resolve a color from a gradient/pattern, and
        // explicitly resolves nothing at all from a:noFill) -- falling
        // through to a style-ref color here would let an inherited/
        // referenced color override an explicit direct override, which
        // is backwards.
        return None;
    }
    let style_ref = shape_style_line_ref(shape_bag)?;
    // Graceful degrade (see this function's own doc comment): no theme
    // means no style-matrix tier, not a lost line.
    let theme_tree = theme_tree?;
    let entry_ops = line_style_slot_phclr_ops(theme_tree, style_ref.idx)?;
    let rgb = resolve_fill_color_ref(&style_ref.fill.base, clr_map, scheme)?;
    let mut ops = style_ref.fill.transforms;
    ops.extend(entry_ops);
    Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &ops))
}

/// Every shape's (id, resolved line/stroke color) pair in `tree` that
/// resolves to a color, own `a:ln/a:solidFill` first then `p:style/
/// a:lnRef` ([`resolve_shape_line_color_full`]) â€” descends into groups,
/// same posture as [`resolve_slide_fills`]. **No placeholder-chain
/// inheritance** â€” a placeholder shape with no line color of its own is
/// simply absent here, never falling back to its layout/master
/// placeholder's line color; see [`resolve_slide_strokes_with_chain`] for
/// that.
///
/// **Includes [`ShapeNode::Picture`]**, unlike every fill-category
/// resolver: `p:pic/p:spPr` is the identical `SpPr` type every other P0
/// shape kind's own `p:spPr` is, and a real, authored border around an
/// image (`p:pic/p:spPr/a:ln`) is common in real decks (confirmed by a
/// corpus scan across `Test_Examples/{pptx,google_slides}` before this
/// slice landed — dozens of files, several with 10+ occurrences). D14's
/// "never decode image bytes" posture is about the picture's own
/// *content*, an unrelated concern from this *line/stroke* property â€”
/// there is nothing for a picture's own pixels to stand in for here the
/// way they do for fill, so stroke (color, width, and style â€” all four
/// `collect_*` functions in this category) resolves for pictures exactly
/// like it does for shapes/connectors. Only *fill* stays Picture-excluded
/// (unchanged, still correct: an image's own decoded pixels are its
/// fill, never a solid/gradient color).
#[must_use]
pub fn resolve_slide_strokes(
    tree: &ShapeTree,
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedColor)> {
    let mut out = Vec::new();
    collect_strokes(&tree.shapes, theme_tree, clr_map, scheme, &mut out);
    out
}

fn collect_strokes(
    nodes: &[ShapeNode],
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedColor)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(rgb) = resolve_shape_line_color_full(
                        &s.unknown,
                        &sp_pr.unknown,
                        Some(theme_tree),
                        clr_map,
                        scheme,
                    ) {
                        out.push((s.id, rgb));
                    }
                }
            }
            // See resolve_slide_strokes's own doc comment for why
            // Picture is included here (unlike every fill category).
            ShapeNode::Picture(p) => {
                if let Some(sp_pr) = &p.sp_pr {
                    if let Some(rgb) = resolve_shape_line_color_full(
                        &p.unknown,
                        &sp_pr.unknown,
                        Some(theme_tree),
                        clr_map,
                        scheme,
                    ) {
                        out.push((p.id, rgb));
                    }
                }
            }
            ShapeNode::Group(g) => collect_strokes(&g.children, theme_tree, clr_map, scheme, out),
            ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// Fully resolve a shape's line/stroke *width* in EMU: its own `a:ln@w`
/// first (direct properties win, same ECMA precedence the color category
/// follows), falling back to `p:style/a:lnRef`'s referenced
/// `a:lnStyleLst` entry's own `@w` ([`line_style_slot_width`]) --
/// [`resolve_shape_line_color_full`]'s width-category counterpart, with
/// one structural difference: width is *never* absent. `spec05.tex`'s
/// own data table states the rule plainly -- `a:ln@w` "0/absent =
/// hairline rule: 9525 EMU (1 px at scale 1.0)" -- so an explicit `w="0"`
/// and a missing `a:ln` both degrade to that same documented default
/// (`xenon_layout::math::EMU_PER_PX_AT_SCALE_1`) rather than leaving the
/// caller to invent one; every shape gets a concrete resolved width.
#[must_use]
pub fn resolve_shape_line_width_full(
    shape_bag: &UnknownBag,
    sp_pr_bag: &UnknownBag,
    theme_tree: &RawTree,
) -> i64 {
    if let Some(w) = shape_ln_width(sp_pr_bag).filter(|&w| w > 0) {
        return w;
    }
    if let Some(style_ref) = shape_style_line_ref(shape_bag) {
        if let Some(w) = line_style_slot_width(theme_tree, style_ref.idx).filter(|&w| w > 0) {
            return w;
        }
    }
    EMU_PER_PX_AT_SCALE_1
}

/// Every shape's (id, resolved line/stroke width in EMU) pair in `tree`
/// ([`resolve_shape_line_width_full`], which always resolves to
/// something -- so unlike [`resolve_slide_strokes`]'s color table, this
/// one has an entry for literally every `p:sp` node, descending into
/// groups the same way).
#[must_use]
pub fn resolve_slide_stroke_widths(
    tree: &ShapeTree,
    theme_tree: &RawTree,
) -> Vec<(xenon_model::object_id::ObjectId, i64)> {
    let mut out = Vec::new();
    collect_stroke_widths(&tree.shapes, theme_tree, &mut out);
    out
}

fn collect_stroke_widths(
    nodes: &[ShapeNode],
    theme_tree: &RawTree,
    out: &mut Vec<(xenon_model::object_id::ObjectId, i64)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                let sp_pr_bag = s.sp_pr.as_ref().map(|p| &p.unknown);
                let empty_bag = UnknownBag::new();
                let width = resolve_shape_line_width_full(
                    &s.unknown,
                    sp_pr_bag.unwrap_or(&empty_bag),
                    theme_tree,
                );
                out.push((s.id, width));
            }
            // See resolve_slide_strokes's own doc comment for why
            // Picture is included here (unlike every fill category).
            ShapeNode::Picture(p) => {
                let sp_pr_bag = p.sp_pr.as_ref().map(|sp| &sp.unknown);
                let empty_bag = UnknownBag::new();
                let width = resolve_shape_line_width_full(
                    &p.unknown,
                    sp_pr_bag.unwrap_or(&empty_bag),
                    theme_tree,
                );
                out.push((p.id, width));
            }
            ShapeNode::Group(g) => collect_stroke_widths(&g.children, theme_tree, out),
            ShapeNode::GraphicFrame(_) => {}
        }
    }
}

// ------------------------------------------------------- effect (outer shadow)
// (`a:effectRef`, `a:fillRef`/`a:lnRef`'s style-matrix sibling for the
// *effect* category -- SPEC-04 LR-A1's combined "fill/line/effect"
// property category, LR-REQ-20's "style refs into
// Fill/Line/EffectStyleLists". Only the `a:outerShdw` effect kind is
// resolved -- the overwhelmingly dominant real-world entry (Office's own
// default theme's `a:effectStyleLst` authors nothing else) -- and only
// its `blurRad`/`dist`/`dir`/color; `sx`/`sy`/`kx`/`ky`/`algn`/
// `rotWithShape` skew-scale parameters, and every other effect kind
// (`a:innerShdw`/`a:glow`/`a:reflection`/...), are a disclosed scope gap,
// left unresolved, never guessed.)

/// A shape's `p:style/a:effectRef`: the style-matrix index it points at
/// (0 = "no effect", same convention as `a:fillRef`/`a:lnRef`) plus the
/// color reference (base + transform chain) declared as its own child
/// (the value that substitutes for `phClr` in the theme's list entry).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleEffectRef {
    /// `a:effectRef@idx`.
    pub idx: u32,
    /// The color `a:effectRef`'s own child declares.
    pub color: FillRef,
}

/// Scan a shape's *own* [`UnknownBag`] (`p:sp`'s children, not
/// `p:spPr`'s -- `p:style` is `p:spPr`'s sibling, not its child) for
/// `p:style/a:effectRef` and extract its index + color reference --
/// [`shape_style_fill_ref`]/[`shape_style_line_ref`]'s structural sibling
/// for the effect category.
#[must_use]
pub fn shape_style_effect_ref(shape_bag: &UnknownBag) -> Option<StyleEffectRef> {
    let style_bytes = shape_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"style".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(style_bytes).ok()?;
    let effect_ref_start = find_tag_start(text, "effectRef")?;
    let idx: u32 = extract_own_attr(text, effect_ref_start, "idx").and_then(|s| s.parse().ok())?;
    let effect_ref_end = find_tag_close(text, effect_ref_start, "effectRef")?;
    let effect_ref_text = &text[effect_ref_start..effect_ref_end];
    let color = color_ref_in(effect_ref_text)?;
    Some(StyleEffectRef { idx, color })
}

/// `a:fmtScheme/a:effectStyleLst`'s `idx`-th entry (1-based; `idx == 0`
/// is always "no effect" by the style-matrix convention and is never
/// looked up), as the arena index of its `a:effectStyle` element --
/// [`find_ln_style_entry`]'s effect-category sibling, same 1-based
/// element-children lookup, same local-name verification.
fn find_effect_style_entry(theme_tree: &RawTree, idx: u32) -> Option<usize> {
    if idx == 0 {
        return None;
    }
    let list_node =
        find_first_by_local_name(theme_tree, theme_tree.root_index(), b"effectStyleLst")?;
    let RawKind::Element { children, .. } = &theme_tree.node(list_node).kind else {
        return None;
    };
    let element_children: Vec<usize> = children
        .iter()
        .copied()
        .filter(|&c| matches!(theme_tree.node(c).kind, RawKind::Element { .. }))
        .collect();
    let &entry = element_children.get((idx - 1) as usize)?;
    let RawKind::Element { name, .. } = &theme_tree.node(entry).kind else {
        return None;
    };
    if local_tag(name) != b"effectStyle" {
        return None; // not even an effect-style entry (shouldn't happen in conformant XML)
    }
    Some(entry)
}

/// One fully resolved `a:outerShdw` drop shadow: the resolved color
/// (base + full LR-A2 transform chain, so the authored `a:alpha` lands in
/// [`ResolvedColor::a`]) plus the offset already decomposed into
/// horizontal/vertical EMU components -- `dist * cos(dir)` /
/// `dist * sin(dir)` (`@dir` is sixty-thousandths of a degree, clockwise
/// from +x, so `dir="5400000"` = 90 degrees = straight down = `(0,
/// +dist)`), computed here in `f64` and rounded to EMU once, keeping the
/// trig out of the raster layer entirely -- and the blur radius, still in
/// EMU so the render scale `k` applies at paint time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedOuterShadow {
    /// The resolved shadow color, alpha included.
    pub color: ResolvedColor,
    /// Horizontal offset, EMU (`dist * cos(dir)`, rounded).
    pub dx_emu: i64,
    /// Vertical offset, EMU (`dist * sin(dir)`, rounded; positive =
    /// down, slide coordinates).
    pub dy_emu: i64,
    /// `a:outerShdw@blurRad`, EMU (`0` when unauthored, ECMA's default).
    pub blur_emu: i64,
    /// `a:outerShdw@sy`, Pct1000 (`100_000` = 100%, ECMA's default and the
    /// overwhelmingly common value) -- the shadow silhouette's own vertical
    /// scale about the alignment anchor. `30_000` flattens it to 30% of the
    /// caster's height, which is what "the shadow falls on the ground"
    /// WordArt presets author.
    pub sy_pct1000: i32,
    /// `a:outerShdw@kx`, sixty-thousandths of a degree (`0` = no shear,
    /// ECMA's default) -- the shadow silhouette's own x-shear about the
    /// alignment anchor, applied to the **unscaled** distance from that
    /// anchor (measured; see `xenon_raster::render::paint_glyph_shadow`).
    pub kx_60000ths: i64,
    /// Whether `a:outerShdw@algn`'s vertical half is *bottom* -- `true` for
    /// `b`/`bl`/`br` and for an absent `@algn` (ECMA's own default is `b`).
    ///
    /// Only the vertical half can matter: [`Self::sy_pct1000`] scales `y`
    /// about the anchor and [`Self::kx_60000ths`] shears `x` *as a function
    /// of* `y`, so neither transform has an x-origin at all -- the `l` in
    /// `bl` is geometrically inert here. A non-bottom `@algn` (`t*`/`ctr*`)
    /// is recognized and left unapplied rather than guessed at: no corpus
    /// fixture authors one, so there is nothing to verify an anchor against.
    pub algn_bottom: bool,
}

/// `dist`/`dir` (EMU / sixty-thousandths-of-a-degree, ECMA
/// `ST_PositiveFixedAngle`) -> `(dx, dy)` EMU offset components. The one
/// trig site in this category (see [`ResolvedOuterShadow`]'s own doc
/// comment for why the decomposition happens at the resolver, not the
/// raster layer).
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn shadow_offset_emu(dist_emu: i64, dir_60000ths: i64) -> (i64, i64) {
    let theta_rad = (dir_60000ths as f64) / 60_000.0 * std::f64::consts::PI / 180.0;
    let dx = (dist_emu as f64) * theta_rad.cos();
    let dy = (dist_emu as f64) * theta_rad.sin();
    (dx.round() as i64, dy.round() as i64)
}

/// The `blurRad`/`dist`/`dir` attribute triple off an already-located
/// `a:outerShdw` element's own [`RawAttr`] list, each defaulting to `0`
/// when absent or unparseable (ECMA's own stated defaults for all
/// three) -- shared by the theme-entry reader below; the direct-`p:spPr`
/// reader ([`shape_direct_outer_shadow`]) reads the same triple off raw
/// text via [`extract_own_attr`] instead, since a shape bag has no parsed
/// tree (the same split [`color_transform_ops`]/
/// [`color_transform_ops_from_children`] already embody).
fn outer_shadow_attrs(attrs: &[RawAttr]) -> (i64, i64, i64) {
    let attr_i64 = |name: &[u8]| -> i64 {
        attrs
            .iter()
            .find(|a| a.name.as_slice() == name)
            .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    };
    (attr_i64(b"blurRad"), attr_i64(b"dist"), attr_i64(b"dir"))
}

/// Those of `children` that are an ECMA-376 `EG_ColorChoice` member, in
/// document order — the same four members this module resolves anywhere
/// else (`a:schemeClr`/`a:srgbClr`/`a:sysClr`/`a:prstClr`; `a:hslClr`/
/// `a:scrgbClr` remain unresolved everywhere in this crate, unchanged).
/// Most `EG_ColorChoice`-bearing parents (`a:outerShdw`, `a:solidFill`)
/// permit exactly one; [`bg_style_slot_blip_duotone`]'s own `a:duotone`
/// is the one parent that requires exactly **two**, which is why this
/// returns the whole ordered list rather than just the first match.
fn color_choice_children(tree: &RawTree, children: &[usize]) -> Vec<usize> {
    children
        .iter()
        .copied()
        .filter(|&c| {
            matches!(&tree.node(c).kind, RawKind::Element { name, .. }
                if matches!(local_tag(name), b"schemeClr" | b"srgbClr" | b"sysClr" | b"prstClr"))
        })
        .collect()
}

/// Resolve one already-located `EG_ColorChoice` element node that sits
/// inside a *theme* style-matrix entry, performing the `phClr`
/// substitution against `ref_color` (the referencing site's own color
/// child — a shape's `a:effectRef`/`a:fillRef` color, or a background's
/// `p:bgRef` color). When the node is `<a:schemeClr val="phClr">`,
/// substituting `phClr` means substituting the **entire** reference: its
/// base color, its own transform ops first, then this node's own
/// transform-child ops on top — one ordered chain, the exact composition
/// this module's own top doc comment states and that
/// [`resolve_shape_line_color_full`]/[`resolve_bg_full`] already use for
/// the fill and line categories. A literal `srgbClr`/`sysClr`/`prstClr`,
/// or a non-`phClr` `schemeClr`, resolves entirely on its own and
/// `ref_color` goes unused.
///
/// `None` for a node that is not one of the four resolvable
/// `EG_ColorChoice` members, a missing/malformed `@val`/`@lastClr`, an
/// unknown `a:prstClr` name, or a base color that does not resolve
/// through `clr_map`/`scheme` — an honest unresolved, never a guess.
///
/// Extracted from [`effect_style_slot_outer_shadow`] (its sole original
/// home) when [`bg_style_slot_blip_duotone`] needed the identical
/// `phClr`-substituting resolution for each of an `a:duotone`'s own two
/// color children — one resolver, two callers, rather than a second
/// parallel copy of the substitution rule.
fn resolve_phclr_color_node(
    tree: &RawTree,
    color_node: usize,
    ref_color: &FillRef,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let RawKind::Element {
        name: color_name,
        attrs: color_attrs,
        ..
    } = &tree.node(color_node).kind
    else {
        return None;
    };
    let attr_str = |name: &[u8]| -> Option<String> {
        color_attrs
            .iter()
            .find(|a| a.name.as_slice() == name)
            .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
            .map(str::to_string)
    };
    let entry_ops = color_transform_ops_from_children(tree, color_node);
    let (base, ops) = match local_tag(color_name) {
        b"schemeClr" => {
            let val = attr_str(b"val")?;
            if val == "phClr" {
                let mut ops = ref_color.transforms.clone();
                ops.extend(entry_ops);
                (ref_color.base.clone(), ops)
            } else {
                (FillColorRef::Scheme(val), entry_ops)
            }
        }
        b"srgbClr" => (
            FillColorRef::Srgb(parse_hex_rgb(&attr_str(b"val")?)?),
            entry_ops,
        ),
        b"sysClr" => (
            FillColorRef::Srgb(parse_hex_rgb(&attr_str(b"lastClr")?)?),
            entry_ops,
        ),
        b"prstClr" => (
            FillColorRef::Srgb(preset_color_rgb(&attr_str(b"val")?)?),
            entry_ops,
        ),
        _ => return None,
    };
    let rgb = resolve_fill_color_ref(&base, clr_map, scheme)?;
    Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &ops))
}

/// If `a:fmtScheme/a:effectStyleLst`'s `idx`-th entry authors an
/// `a:effectLst/a:outerShdw`, resolve it fully against `ref_color` (the
/// shape's own `a:effectRef` child color): parse `blurRad`/`dist`/`dir`
/// ([`outer_shadow_attrs`]), then resolve the `a:outerShdw`'s own color
/// child -- when that child is `<a:schemeClr val="phClr">`, substitute
/// the *entire* `ref_color` reference (base plus its own ops) and compose
/// the entry's own transform-child ops on top, ref ops first then entry
/// ops, the exact [`resolve_shape_line_color_full`] composition this
/// mirrors for the effect category (see the module docs' composition
/// note); a literal `srgbClr`/`sysClr`/`prstClr`/non-`phClr` `schemeClr`
/// child (the real Office default theme authors literal
/// `<a:srgbClr val="000000"><a:alpha val="35000"/></a:srgbClr>` here)
/// resolves on its own, `ref_color` unused. `None` for `idx == 0`, an
/// out-of-range `idx`, an entry with no `a:effectLst/a:outerShdw`
/// (including the schema-legal empty `<a:effectLst/>` entry -- a real
/// "no effects" declaration), or an unresolvable color.
#[must_use]
pub fn effect_style_slot_outer_shadow(
    theme_tree: &RawTree,
    idx: u32,
    ref_color: &FillRef,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedOuterShadow> {
    let entry = find_effect_style_entry(theme_tree, idx)?;
    let effect_lst = element_child_by_local_name(theme_tree, entry, b"effectLst")?;
    let outer_shdw = element_child_by_local_name(theme_tree, effect_lst, b"outerShdw")?;
    let RawKind::Element {
        attrs, children, ..
    } = &theme_tree.node(outer_shdw).kind
    else {
        return None;
    };
    let (blur_emu, dist, dir) = outer_shadow_attrs(attrs);
    // The a:outerShdw's own EG_ColorChoice child (required by schema;
    // absent -> unresolvable, not defaulted).
    let color_node = *color_choice_children(theme_tree, children).first()?;
    let color = resolve_phclr_color_node(theme_tree, color_node, ref_color, clr_map, scheme)?;
    let (dx_emu, dy_emu) = shadow_offset_emu(dist, dir);
    // `@sx`/`@sy`/`@kx`/`@ky`/`@algn` are read only on the direct-authoring
    // path (`outer_shadow_in_effect_lst_text`). A theme `a:effectStyleLst`
    // entry authoring a skewed shadow is schema-legal but appears nowhere in
    // the corpus, so this path keeps ECMA's own identity defaults rather than
    // growing a second, unverifiable reader.
    Some(ResolvedOuterShadow {
        color,
        dx_emu,
        dy_emu,
        blur_emu,
        sy_pct1000: 100_000,
        kx_60000ths: 0,
        algn_bottom: true,
    })
}

/// The *direct* element child of `node` whose local name is `local` --
/// unlike [`find_first_by_local_name`] (arbitrary-depth descent), this
/// deliberately looks exactly one level down: an `a:effectStyle` entry's
/// own `a:effectLst` must not be confused with anything nested deeper.
fn element_child_by_local_name(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_tag(name) == local)
    })
}

/// Whether a shape's own `p:spPr` authors a direct `EG_EffectProperties`
/// choice at all (`a:effectLst` or the rarely-authored `a:effectDag`) --
/// [`shape_ln_has_any_direct_fill`]'s effect-category sibling: a direct,
/// authored effect list (even an *empty* `<a:effectLst/>`, a real "no
/// effects" declaration, and even an `a:effectDag` this engine resolves
/// nothing from) fully determines the shape's own effects and must
/// suppress the `p:style/a:effectRef` fallback entirely.
fn sp_pr_has_direct_effect_props(sp_pr_bag: &UnknownBag) -> bool {
    sp_pr_bag.entries().iter().any(|e| {
        matches!(
            element_local_name(&e.bytes),
            Some(b"effectLst") | Some(b"effectDag")
        )
    })
}

/// A shape's own direct `p:spPr/a:effectLst/a:outerShdw`, fully resolved
/// ([`color_ref_in`] on the `a:outerShdw`'s own span for the color,
/// [`extract_own_attr`] for the `blurRad`/`dist`/`dir` triple, ECMA's
/// `0` defaults when absent). `None` when the effect list has no
/// `a:outerShdw` (including the explicit empty `<a:effectLst/>`) or its
/// color doesn't resolve. A `phClr` color here does not resolve (there
/// is no style-matrix substitution source in a direct effect list) --
/// [`resolve_scheme_color_name`] simply finds no `"phClr"` slot, an
/// honest unresolved, not a guess.
fn shape_direct_outer_shadow(
    sp_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedOuterShadow> {
    let effect_lst_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"effectLst".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(effect_lst_bytes).ok()?;
    outer_shadow_in_effect_lst_text(text, clr_map, scheme)
}

/// The shared tail every direct (non-style-matrix) `a:effectLst` reader in
/// this module runs once it has located that element's own text span:
/// find its `a:outerShdw` child, read `blurRad`/`dist`/`dir` off the
/// child's own start tag ([`extract_own_attr`]), and resolve its own
/// `EG_ColorChoice` color child ([`color_ref_in`]) -- the exact body
/// [`shape_direct_outer_shadow`] always ran inline, now shared with three
/// more direct-`a:effectLst` contexts that differ only in how they locate
/// the `a:effectLst` span itself, never in what happens once it is found:
/// a run's own `a:rPr/a:effectLst` (`xenon_core::text`'s run-shadow tier
/// 1, via [`run_direct_outer_shadow`]), a placeholder shape's own
/// `a:lstStyle` level `a:defRPr/a:effectLst` ([`lst_style_level_outer_
/// shadow`], tier 2), and the master `p:txStyles` level `a:defRPr/
/// a:effectLst` ([`master_tx_style_outer_shadow`], tier 3) -- the same
/// three-tier placeholder/master chain [`resolve_lst_style_level_color`]/
/// [`resolve_master_tx_style_color`] already ride for text color, one
/// property category over. `None` when `text` has no `a:outerShdw` at all
/// (including the schema-legal empty `<a:effectLst/>`) or its color
/// doesn't resolve -- never fabricated, same posture every sibling reader
/// in this module already takes. A `phClr` color here does not resolve
/// (there is no style-matrix substitution source at any of these four
/// direct-authoring sites) -- an honest unresolved, not a guess, the same
/// note [`shape_direct_outer_shadow`]'s own doc comment already makes.
fn outer_shadow_in_effect_lst_text(
    text: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedOuterShadow> {
    let shdw_start = find_tag_start(text, "outerShdw")?;
    let shdw_end = find_tag_close(text, shdw_start, "outerShdw")?;
    let attr_i64 = |name: &str| -> i64 {
        extract_own_attr(text, shdw_start, name)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    };
    let (blur_emu, dist, dir) = (attr_i64("blurRad"), attr_i64("dist"), attr_i64("dir"));
    // `@sy`'s ECMA default is 100%, not 0, so it cannot share `attr_i64`'s
    // unwrap_or(0) -- a missing `@sy` means "no scaling", never "collapse
    // this shadow to zero height".
    let attr_i64_or = |name: &str, default: i64| -> i64 {
        extract_own_attr(text, shdw_start, name)
            .and_then(|s| s.parse().ok())
            .unwrap_or(default)
    };
    let FillRef { base, transforms } = color_ref_in(&text[shdw_start..shdw_end])?;
    let rgb = resolve_fill_color_ref(&base, clr_map, scheme)?;
    let color = apply_color_transforms((rgb.r, rgb.g, rgb.b), &transforms);
    let (dx_emu, dy_emu) = shadow_offset_emu(dist, dir);
    Some(ResolvedOuterShadow {
        color,
        dx_emu,
        dy_emu,
        blur_emu,
        sy_pct1000: i32::try_from(attr_i64_or("sy", 100_000)).unwrap_or(100_000),
        kx_60000ths: attr_i64_or("kx", 0),
        algn_bottom: extract_own_attr(text, shdw_start, "algn")
            .is_none_or(|s| s.starts_with('b')),
    })
}

/// A run's own direct `a:rPr/a:effectLst/a:outerShdw`, fully resolved --
/// [`shape_direct_outer_shadow`]'s run-level sibling, tier 1 of
/// `xenon_core::text`'s run-shadow placeholder/master chain (that module's
/// own doc comment has the full three-tier account). `r_pr_bag` is a
/// run's own [`xenon_model::tree::RunProps::unknown`] bag -- that field's
/// own doc comment already lists `a:effectLst`/`a:effectDag` among the
/// unmodeled children preserved there verbatim, exactly the same
/// "unlifted, byte-preserved" posture [`shape_direct_outer_shadow`]'s own
/// `sp_pr_bag` argument already has for a shape's `p:spPr`. Scanned the
/// same way: find the bag's own `a:effectLst` entry, then [`outer_shadow_
/// in_effect_lst_text`]. `None` when the run authors no `a:effectLst` at
/// all, an effect list with no `a:outerShdw` (including the schema-legal
/// empty `<a:effectLst/>`), or an unresolvable color.
///
/// `pub(crate)`, not `pub`: only `xenon_core::text`'s own run-shadow
/// resolver calls this, the identical cross-module-but-same-crate
/// visibility [`color_ref_in`] already has for its own callers one module
/// over.
#[must_use]
pub(crate) fn run_direct_outer_shadow(
    r_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedOuterShadow> {
    let effect_lst_bytes = r_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"effectLst".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(effect_lst_bytes).ok()?;
    outer_shadow_in_effect_lst_text(text, clr_map, scheme)
}

/// A run's own direct `a:rPr/a:gradFill` -- a gradient **text** fill --
/// collapsed to the one flat color that best stands in for it
/// ([`grad_fill_span_mean_color`]). [`run_direct_outer_shadow`]'s
/// fill-category sibling, read the identical way: `a:gradFill` is one of
/// the unmodeled `a:rPr` children [`xenon_model::tree::RunProps::unknown`]
/// preserves verbatim (only `a:solidFill` is lifted into
/// `RunProps::color`), so this finds the bag's own `a:gradFill` entry --
/// which *is* the element, no inner tag search needed -- and hands its
/// span over.
///
/// **Why a flat color and not a gradient**: [`xenon_raster::backend::
/// RasterBackend::fill_glyph_path`] takes an `Rgba8`, not a shader --
/// every gradient method on that trait fills a `QuadPath`, and none of
/// them is reachable from a glyph outline. Painting a true gradient
/// through a run's glyphs is a real backend capability this engine does
/// not have yet; the mean color is what can be resolved correctly today
/// without one.
///
/// **The fixture** (`Test_Examples/pptx/lo_sd_tdf114848.pptx` slide 1,
/// "Rectangle 3"): all three runs of the 54pt bold WordArt title carry
/// `<a:gradFill>` over `accent2` (`C0504D`, a dark red) with `a:satMod`
/// 155% at `pos="25000"` and `a:shade` 45% + `a:satMod` 165% at
/// `pos="100000"`. PowerPoint paints those glyphs red, top-to-bottom
/// bright-to-dark. With no run gradient tier this engine resolved no run
/// color at all and fell through to the terminal black default, painting
/// the largest text on the slide in a color the file never names.
///
/// `None` when the run authors no `a:gradFill`, or its stops do not
/// resolve -- the same `None` cases [`grad_fill_span_mean_color`]
/// documents, leaving the caller's own remaining tiers untouched.
///
/// `pub(crate)`, not `pub`: only `xenon_core::text`'s own run-color
/// resolver calls this, the identical visibility [`run_direct_outer_
/// shadow`] already has for its own caller one module over.
#[must_use]
pub(crate) fn run_direct_gradient_mean_color(
    r_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let grad_bytes = r_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"gradFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(grad_bytes).ok()?;
    grad_fill_span_mean_color(text, clr_map, scheme)
}

/// A run's own `a:rPr/a:gradFill` as the full [`ResolvedGradient`] a shape's fill resolves to -- the same stops, angle and blend law ([`gradient_interpolation_of`]: a
/// two-colour gradient eases on PowerPoint's S-curve, any other blends in plain sRGB) -- for the painter to run over the run's LINE (rule 57 of `docs/PROGRESS.md`:
/// PowerPoint fills gradient text over the line's own box, not glyph by glyph). `None` for a run with no `a:gradFill`, for one whose colours do not resolve, and for an
/// `a:path` gradient, which has no axis: such a run keeps [`run_direct_gradient_mean_color`]'s flat stand-in, as every gradient run did before.
#[must_use]
pub(crate) fn run_direct_gradient(
    r_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedGradient> {
    let grad_bytes = r_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"gradFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(grad_bytes).ok()?;
    if find_tag_start(text, "lin").is_none() {
        return None;
    }
    resolve_gradient_fill(&grad_fill_from_span(text)?, clr_map, scheme)
}

/// [`lst_style_level_solid_fill`]'s effect-category sibling: a
/// placeholder shape's own bag-preserved `a:lstStyle`'s `a:lvlNpPr/
/// a:defRPr/a:effectLst/a:outerShdw` at `level`, fully resolved -- tier 2
/// of `xenon_core::text`'s run-shadow placeholder/master chain (reached
/// only when a run's own direct `a:rPr/a:effectLst`,
/// [`run_direct_outer_shadow`], resolves nothing), walked through the
/// identical [`xenon_layout::placeholder::resolve_placeholder_property`]
/// layout-then-master matching walk the text-COLOR tier
/// ([`resolve_lst_style_level_color`]) already rides. Same nested
/// [`find_tag_start`]/[`find_tag_close`] navigation as [`lst_style_level_
/// solid_fill`] down to the level entry's own `a:defRPr`, with [`outer_
/// shadow_in_effect_lst_text`] standing in for that function's own
/// trailing `a:solidFill`/[`color_ref_in`] step. `None` under the same
/// conditions [`lst_style_level_solid_fill`]'s own doc comment lists (no
/// `a:lstStyle`, no entry at this level, no `a:defRPr/a:effectLst/
/// a:outerShdw` there, or an unresolvable color).
#[must_use]
pub fn lst_style_level_outer_shadow(
    body_bag: &UnknownBag,
    level: u8,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedOuterShadow> {
    let lst_style_bytes = body_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"lstStyle".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(lst_style_bytes).ok()?;
    let lvl_tag = lvl_ppr_tag_name(level);
    let lvl_start = find_tag_start(text, &lvl_tag)?;
    let lvl_end = find_tag_close(text, lvl_start, &lvl_tag)?;
    let lvl_text = &text[lvl_start..lvl_end];
    let def_rpr_start = find_tag_start(lvl_text, "defRPr")?;
    let def_rpr_end = find_tag_close(lvl_text, def_rpr_start, "defRPr")?;
    let def_rpr_text = &lvl_text[def_rpr_start..def_rpr_end];
    let effect_lst_start = find_tag_start(def_rpr_text, "effectLst")?;
    let effect_lst_end = find_tag_close(def_rpr_text, effect_lst_start, "effectLst")?;
    outer_shadow_in_effect_lst_text(
        &def_rpr_text[effect_lst_start..effect_lst_end],
        clr_map,
        scheme,
    )
}

/// [`master_tx_style_solid_fill`]'s effect-category sibling: the master
/// `p:txStyles` chain's own text-SHADOW tier -- tier 3, and the terminal
/// tier, of `xenon_core::text`'s run-shadow placeholder/master chain,
/// reached only when neither a run's own direct `a:rPr/a:effectLst`
/// ([`run_direct_outer_shadow`]) nor the matching layout/master
/// placeholder SHAPE's own `a:lstStyle` ([`lst_style_level_outer_shadow`])
/// resolves anything.
///
/// **The real, pixel-verified gap this tier closes**: `Test_Examples/
/// pptx/poi_45541_Footer.pptx` slide1's own title run (`"Removing
/// financing obstacles through project structuring"`) authors no
/// `a:rPr/a:effectLst` of its own, and its slide/layout/master title
/// placeholder's own `a:lstStyle` is empty at every level too -- yet real
/// PowerPoint still renders the same soft drop shadow behind it that the
/// slide's own directly-shadowed attribution runs (`"Antonio Vives"` and
/// its siblings, each with a real `a:rPr/a:effectLst/a:outerShdw` of their
/// own) already show, because that shadow lives one tier further out
/// still, on the slideMaster's own `<p:txStyles><p:titleStyle>
/// <a:lvl1pPr><a:defRPr><a:effectLst><a:outerShdw blurRad="38100"
/// dist="38100" dir="2700000".../></a:effectLst></a:defRPr></a:lvl1pPr>`
/// -- the identical `blurRad`/`dist`/`dir` triple the direct runs author,
/// confirming this is the same shadow, inherited rather than re-authored.
///
/// Scans `master_tree`'s own source bytes exactly like [`master_tx_style_
/// solid_fill`] (`p:txStyles` -> the matching `{title,body,other}Style`
/// list -> that list's own `a:lvlNpPr` entry at `level` -> that level's
/// own `a:defRPr`), with [`outer_shadow_in_effect_lst_text`] standing in
/// for that function's own trailing `a:solidFill`/[`color_ref_in`] step.
/// `None` at any missing step -- never fabricated.
#[must_use]
pub fn master_tx_style_outer_shadow(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedOuterShadow> {
    let text = std::str::from_utf8(master_tree.src()).ok()?;
    let tx_styles_start = find_tag_start(text, "txStyles")?;
    let tx_styles_end = find_tag_close(text, tx_styles_start, "txStyles")?;
    let tx_styles_text = &text[tx_styles_start..tx_styles_end];
    let style_tag = tx_style_tag_name(ph_type);
    let style_start = find_tag_start(tx_styles_text, style_tag)?;
    let style_end = find_tag_close(tx_styles_text, style_start, style_tag)?;
    let style_text = &tx_styles_text[style_start..style_end];
    let lvl_tag = lvl_ppr_tag_name(level);
    let lvl_start = find_tag_start(style_text, &lvl_tag)?;
    let lvl_end = find_tag_close(style_text, lvl_start, &lvl_tag)?;
    let lvl_text = &style_text[lvl_start..lvl_end];
    let def_rpr_start = find_tag_start(lvl_text, "defRPr")?;
    let def_rpr_end = find_tag_close(lvl_text, def_rpr_start, "defRPr")?;
    let def_rpr_text = &lvl_text[def_rpr_start..def_rpr_end];
    let effect_lst_start = find_tag_start(def_rpr_text, "effectLst")?;
    let effect_lst_end = find_tag_close(def_rpr_text, effect_lst_start, "effectLst")?;
    outer_shadow_in_effect_lst_text(
        &def_rpr_text[effect_lst_start..effect_lst_end],
        clr_map,
        scheme,
    )
}

/// One `a:reflection` TEXT effect (a run's `a:rPr/a:effectLst`, a list-style level's `a:defRPr/a:effectLst`, the master `p:txStyles` level's `a:defRPr/a:effectLst`: the Treck
/// theme's title style), every attribute as authored with ECMA's defaults filled in. PowerPoint mirrors EACH LINE of the run's text about its baseline and fades the copy with a
/// linear alpha ramp (`xenon_raster::render::paint_glyph_reflection`, rule 55 of `docs/PROGRESS.md`); only the downward, un-skewed, bottom-aligned reflection is modelled
/// ([`Self::is_modelled`]), which is what the Reflection presets author, and anything else is recognised and left unpainted rather than guessed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedReflection {
    /// `@blurRad`, EMU (`0` = a hard copy, ECMA's default).
    pub blur_emu: i64,
    /// `@stA`, Pct1000: the alpha at the start of the ramp (`100_000`, ECMA's default).
    pub st_alpha_pct1000: i32,
    /// `@stPos`, Pct1000: where along the reflection the ramp starts (`0`).
    pub st_pos_pct1000: i32,
    /// `@endA`, Pct1000: the alpha at the end of the ramp, held beyond it (`0`).
    pub end_alpha_pct1000: i32,
    /// `@endPos`, Pct1000: where along the reflection the ramp ends (`100_000`).
    pub end_pos_pct1000: i32,
    /// `@dist`, EMU: the gap between the text and its mirror image (`0`).
    pub dist_emu: i64,
    /// `@dir`, sixty-thousandths of a degree (ECMA's default is `0`, to the right; the presets author `5_400_000`, straight down).
    pub dir_60000ths: i64,
    /// `@fadeDir`, sixty-thousandths of a degree (ECMA's default is `5_400_000`, the fade running down).
    pub fade_dir_60000ths: i64,
    /// `@sx`, Pct1000 (`100_000`).
    pub sx_pct1000: i32,
    /// `@sy`, Pct1000 (ECMA's default is `100_000`, an UNflipped copy; a reflection authors a negative value: `-100_000` a mirror of the same height, `-90_000` nine tenths of it).
    pub sy_pct1000: i32,
    /// `@kx` / `@ky`, sixty-thousandths of a degree (`0`): any skew leaves the reflection unmodelled.
    pub skew_60000ths: (i64, i64),
    /// Whether `@algn`'s vertical half is bottom (`b`, `bl`, `br`, and an absent `@algn`, ECMA's default `b`).
    pub algn_bottom: bool,
}

impl ResolvedReflection {
    /// Whether this is the reflection PowerPoint's presets author and the painter models: straight down (`dir` and `fadeDir` both 90 degrees), the mirror flipped (`sy < 0`) and
    /// not stretched sideways (`sx` 100%), un-skewed and bottom-aligned.
    #[must_use]
    pub fn is_modelled(&self) -> bool {
        self.dir_60000ths == 5_400_000
            && self.fade_dir_60000ths == 5_400_000
            && self.sx_pct1000 == 100_000
            && self.sy_pct1000 < 0
            && self.skew_60000ths == (0, 0)
            && self.algn_bottom
    }
}

/// The `a:reflection` child of an `a:effectLst` span, or `None` when the list has none (including the schema-legal empty `<a:effectLst/>`).
fn reflection_in_effect_lst_text(text: &str) -> Option<ResolvedReflection> {
    let start = find_tag_start(text, "reflection")?;
    let attr_i64_or = |name: &str, default: i64| -> i64 {
        extract_own_attr(text, start, name)
            .and_then(|s| s.parse().ok())
            .unwrap_or(default)
    };
    let pct = |name: &str, default: i64| -> i32 {
        i32::try_from(attr_i64_or(name, default)).unwrap_or(i32::try_from(default).unwrap_or(0))
    };
    Some(ResolvedReflection {
        blur_emu: attr_i64_or("blurRad", 0),
        st_alpha_pct1000: pct("stA", 100_000),
        st_pos_pct1000: pct("stPos", 0),
        end_alpha_pct1000: pct("endA", 0),
        end_pos_pct1000: pct("endPos", 100_000),
        dist_emu: attr_i64_or("dist", 0),
        dir_60000ths: attr_i64_or("dir", 0),
        fade_dir_60000ths: attr_i64_or("fadeDir", 5_400_000),
        sx_pct1000: pct("sx", 100_000),
        sy_pct1000: pct("sy", 100_000),
        skew_60000ths: (attr_i64_or("kx", 0), attr_i64_or("ky", 0)),
        algn_bottom: extract_own_attr(text, start, "algn").is_none_or(|s| s.starts_with('b')),
    })
}

/// A run's own `a:rPr/a:effectLst` reflection. The outer `Option` is "this run authors an effect list at all": an `a:effectLst` REPLACES every inherited effect, so
/// `Some(None)` (a list without a reflection, or the empty one) is a final "no reflection" and the placeholder/master tiers must not be consulted; `None` falls through to them.
#[must_use]
pub(crate) fn run_direct_reflection(r_pr_bag: &UnknownBag) -> Option<Option<ResolvedReflection>> {
    let effect_lst_bytes = r_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"effectLst".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(effect_lst_bytes).ok()?;
    Some(reflection_in_effect_lst_text(text))
}

/// [`run_direct_reflection`]'s list-style sibling: a placeholder shape's own `a:lstStyle` level `a:defRPr/a:effectLst` (the same two-level `Option` contract).
#[must_use]
pub fn lst_style_level_reflection(
    body_bag: &UnknownBag,
    level: u8,
) -> Option<Option<ResolvedReflection>> {
    let lst_style_bytes = body_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"lstStyle".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(lst_style_bytes).ok()?;
    let lvl_tag = lvl_ppr_tag_name(level);
    let lvl_start = find_tag_start(text, &lvl_tag)?;
    let lvl_end = find_tag_close(text, lvl_start, &lvl_tag)?;
    let lvl_text = &text[lvl_start..lvl_end];
    let def_rpr_start = find_tag_start(lvl_text, "defRPr")?;
    let def_rpr_end = find_tag_close(lvl_text, def_rpr_start, "defRPr")?;
    let def_rpr_text = &lvl_text[def_rpr_start..def_rpr_end];
    let effect_lst_start = find_tag_start(def_rpr_text, "effectLst")?;
    let effect_lst_end = find_tag_close(def_rpr_text, effect_lst_start, "effectLst")?;
    Some(reflection_in_effect_lst_text(
        &def_rpr_text[effect_lst_start..effect_lst_end],
    ))
}

/// [`run_direct_reflection`]'s master `p:txStyles` sibling: the `{title,body,other}Style` level's `a:defRPr/a:effectLst` (the Treck theme's `p:titleStyle`).
#[must_use]
pub fn master_tx_style_reflection(
    master_tree: &RawTree,
    ph_type: Option<&str>,
    level: u8,
) -> Option<Option<ResolvedReflection>> {
    let text = std::str::from_utf8(master_tree.src()).ok()?;
    let tx_styles_start = find_tag_start(text, "txStyles")?;
    let tx_styles_end = find_tag_close(text, tx_styles_start, "txStyles")?;
    let tx_styles_text = &text[tx_styles_start..tx_styles_end];
    let style_tag = tx_style_tag_name(ph_type);
    let style_start = find_tag_start(tx_styles_text, style_tag)?;
    let style_end = find_tag_close(tx_styles_text, style_start, style_tag)?;
    let style_text = &tx_styles_text[style_start..style_end];
    let lvl_tag = lvl_ppr_tag_name(level);
    let lvl_start = find_tag_start(style_text, &lvl_tag)?;
    let lvl_end = find_tag_close(style_text, lvl_start, &lvl_tag)?;
    let lvl_text = &style_text[lvl_start..lvl_end];
    let def_rpr_start = find_tag_start(lvl_text, "defRPr")?;
    let def_rpr_end = find_tag_close(lvl_text, def_rpr_start, "defRPr")?;
    let def_rpr_text = &lvl_text[def_rpr_start..def_rpr_end];
    let effect_lst_start = find_tag_start(def_rpr_text, "effectLst")?;
    let effect_lst_end = find_tag_close(def_rpr_text, effect_lst_start, "effectLst")?;
    Some(reflection_in_effect_lst_text(
        &def_rpr_text[effect_lst_start..effect_lst_end],
    ))
}

/// Fully resolve a shape's outer drop shadow: its own direct
/// `p:spPr/a:effectLst` first -- **direct properties win full stop**
/// ([`resolve_shape_line_color_full`]'s own guard, mirrored): any
/// authored direct effect choice, including an empty `<a:effectLst/>`
/// (a real "no effects" declaration) or an effect list with no
/// `a:outerShdw`, fully determines the shape's own effects and never
/// falls through to the style reference -- then `p:style/a:effectRef`
/// through the theme's `a:effectStyleLst`
/// ([`effect_style_slot_outer_shadow`]).
///
/// **Graceful degrade, the effect-category mirror of
/// [`resolve_shape_line_color_full`]'s own**: `theme_tree` is
/// `Option<&RawTree>` -- the direct tier needs no theme; only the
/// style-matrix tier is gated on `theme_tree.is_some()` via the early
/// `?`. No placeholder-chain inheritance in this first slice (unlike
/// fill/line) -- a documented scope gap, not an oversight.
#[must_use]
pub fn resolve_shape_effect_shadow_full(
    shape_bag: &UnknownBag,
    sp_pr_bag: &UnknownBag,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedOuterShadow> {
    if sp_pr_has_direct_effect_props(sp_pr_bag) {
        return shape_direct_outer_shadow(sp_pr_bag, clr_map, scheme);
    }
    let style_ref = shape_style_effect_ref(shape_bag)?;
    // Graceful degrade (see this function's own doc comment): no theme
    // means no style-matrix tier, not a fabricated shadow.
    let theme_tree = theme_tree?;
    effect_style_slot_outer_shadow(theme_tree, style_ref.idx, &style_ref.color, clr_map, scheme)
}

/// Every shape's (id, [`ResolvedOuterShadow`]) pair in `tree` that
/// resolves one ([`resolve_shape_effect_shadow_full`]) -- descends into
/// groups exactly as [`collect_strokes`] does; skips
/// [`ShapeNode::Picture`]/[`ShapeNode::GraphicFrame`] (a picture's
/// `p:sp`-style shadow authoring is rare and untested here, a disclosed
/// first-slice scope; a graphic frame has no `p:spPr`/`p:style` at all).
/// **No placeholder-chain inheritance** (unlike the fill/line
/// categories' own `_with_chain` siblings) -- a placeholder shape with no
/// effect of its own is simply absent, a documented v1 scope gap.
#[must_use]
pub fn resolve_slide_shadows(
    tree: &ShapeTree,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedOuterShadow)> {
    let mut out = Vec::new();
    collect_shadows(&tree.shapes, theme_tree, clr_map, scheme, &mut out);
    out
}

fn collect_shadows(
    nodes: &[ShapeNode],
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedOuterShadow)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(shadow) = resolve_shape_effect_shadow_full(
                        &s.unknown,
                        &sp_pr.unknown,
                        theme_tree,
                        clr_map,
                        scheme,
                    ) {
                        out.push((s.id, shadow));
                    }
                }
            }
            ShapeNode::Group(g) => collect_shadows(&g.children, theme_tree, clr_map, scheme, out),
            // See resolve_slide_shadows's own doc comment for the
            // deliberate Picture/GraphicFrame exclusion.
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// One fully resolved `a:softEdge` effect: just the blur radius, in EMU --
/// [`ResolvedOuterShadow`]'s own effect-category sibling, but with no
/// color tier at all (`a:softEdge` has exactly one attribute, `rad`, and
/// no `EG_ColorChoice` child -- there is nothing else here to resolve).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedSoftEdge {
    /// `a:softEdge@rad`, EMU (ECMA's own `0` default when unauthored --
    /// the same "absent attribute -> 0" posture [`outer_shadow_attrs`]'s
    /// own `blurRad`/`dist`/`dir` triple already has).
    pub rad_emu: i64,
}

/// If `a:fmtScheme/a:effectStyleLst`'s `idx`-th entry authors an
/// `a:effectLst/a:softEdge`, resolve it -- [`effect_style_slot_outer_
/// shadow`]'s own effect-category sibling, structurally identical
/// (`find_effect_style_entry` + [`element_child_by_local_name`] down to
/// the sibling effect element) but far simpler: `a:softEdge` has no color
/// child to resolve against a `ref_color`, so this needs no `FillRef`/
/// `ClrMap`/`ColorScheme` parameter at all -- just the one `rad` attribute
/// off the element's own [`RawAttr`] list. `None` for `idx == 0`, an
/// out-of-range `idx`, or an entry with no `a:effectLst/a:softEdge`
/// (including the schema-legal empty `<a:effectLst/>` entry -- a real "no
/// effects" declaration).
#[must_use]
pub fn effect_style_slot_soft_edge(theme_tree: &RawTree, idx: u32) -> Option<ResolvedSoftEdge> {
    let entry = find_effect_style_entry(theme_tree, idx)?;
    let effect_lst = element_child_by_local_name(theme_tree, entry, b"effectLst")?;
    let soft_edge = element_child_by_local_name(theme_tree, effect_lst, b"softEdge")?;
    let RawKind::Element { attrs, .. } = &theme_tree.node(soft_edge).kind else {
        return None;
    };
    let rad_emu = attrs
        .iter()
        .find(|a| a.name.as_slice() == b"rad")
        .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Some(ResolvedSoftEdge { rad_emu })
}

/// A shape's own direct `p:spPr/a:effectLst/a:softEdge`, fully resolved
/// ([`extract_own_attr`] for the one `rad` attribute, ECMA's `0` default
/// when absent) -- [`shape_direct_outer_shadow`]'s own effect-category
/// sibling, minus the color resolution that function needs and this one
/// does not. `None` when the effect list has no `a:softEdge` (including
/// the explicit empty `<a:effectLst/>`).
fn shape_direct_soft_edge(sp_pr_bag: &UnknownBag) -> Option<ResolvedSoftEdge> {
    let effect_lst_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"effectLst".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(effect_lst_bytes).ok()?;
    let se_start = find_tag_start(text, "softEdge")?;
    let rad_emu = extract_own_attr(text, se_start, "rad")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Some(ResolvedSoftEdge { rad_emu })
}

/// Fully resolve a shape's soft edge: its own direct `p:spPr/a:effectLst`
/// first -- **direct properties win full stop**
/// ([`resolve_shape_effect_shadow_full`]'s own guard, mirrored exactly):
/// any authored direct effect choice, including an empty `<a:effectLst/>`
/// (a real "no effects" declaration) or an effect list with no
/// `a:softEdge`, fully determines the shape's own effects and never falls
/// through to the style reference -- then `p:style/a:effectRef` through
/// the theme's `a:effectStyleLst` ([`effect_style_slot_soft_edge`]),
/// reusing [`shape_style_effect_ref`]'s own already-built style-matrix
/// `idx` lookup (its `color` field is simply unused here -- `a:softEdge`
/// has no `phClr` substitution site).
///
/// **Graceful degrade**: `theme_tree` is `Option<&RawTree>` -- the direct
/// tier needs no theme; only the style-matrix tier is gated on
/// `theme_tree.is_some()` via the early `?`, identical to
/// [`resolve_shape_effect_shadow_full`]'s own posture.
#[must_use]
pub fn resolve_shape_soft_edge_full(
    shape_bag: &UnknownBag,
    sp_pr_bag: &UnknownBag,
    theme_tree: Option<&RawTree>,
) -> Option<ResolvedSoftEdge> {
    if sp_pr_has_direct_effect_props(sp_pr_bag) {
        return shape_direct_soft_edge(sp_pr_bag);
    }
    let style_ref = shape_style_effect_ref(shape_bag)?;
    // Graceful degrade (see this function's own doc comment): no theme
    // means no style-matrix tier, not a fabricated soft edge.
    let theme_tree = theme_tree?;
    effect_style_slot_soft_edge(theme_tree, style_ref.idx)
}

/// Every shape's (id, [`ResolvedSoftEdge`]) pair in `tree` that resolves
/// one ([`resolve_shape_soft_edge_full`]) -- [`resolve_slide_shadows`]'s
/// own effect-category sibling, identical descent (groups recursed into,
/// [`ShapeNode::Picture`]/[`ShapeNode::GraphicFrame`] skipped) and
/// identical "no placeholder-chain inheritance" v1 scope gap.
///
/// **The picture exclusion is closed.** It used to read "a picture has
/// no `p:spPr`-style effect authoring tested here", which the corpus
/// disproved, and then "adding the `ShapeNode::Picture` arm here would
/// not fix it on its own" -- true at the time, because feathering a
/// picture means attenuating the image's own alpha toward its edge and
/// the raster backend had no way to do that. It does now
/// (`xenon_raster::image::feather_premultiplied_edges`), so both halves
/// landed together as that note said they had to. The measurement that
/// drove it:
/// `Test_Examples/pptx/lo_sd_croppedTo0.pptx`'s second `p:pic` authors
/// `<a:effectLst><a:softEdge rad="127000"/></a:effectLst>` inside its own
/// `p:spPr`, and PowerPoint's own export feathers that image's edge over
/// roughly 13px where this engine draws it crisp -- 1.981 blur against
/// LibreOffice's 0.454, which does feather it.
///
/// `xenon_raster::render::paint_soft_edge_fill` takes a single solid
/// `Rgba8` and lays down concentric rings of it, which is the right model
/// for a shape fill and no model at all for an image. The image path
/// instead attenuates the decoded buffer's own alpha on the same eight
/// bands that ring stack paints, so the two agree about where a soft
/// edge's falloff sits.
///
/// A graphic frame stays excluded for the original reason, which still
/// holds: it has no `p:spPr`/`p:style` at all.
#[must_use]
pub fn resolve_slide_soft_edges(
    tree: &ShapeTree,
    theme_tree: Option<&RawTree>,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedSoftEdge)> {
    let mut out = Vec::new();
    collect_soft_edges(&tree.shapes, theme_tree, &mut out);
    out
}

fn collect_soft_edges(
    nodes: &[ShapeNode],
    theme_tree: Option<&RawTree>,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedSoftEdge)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(soft_edge) =
                        resolve_shape_soft_edge_full(&s.unknown, &sp_pr.unknown, theme_tree)
                    {
                        out.push((s.id, soft_edge));
                    }
                }
            }
            ShapeNode::Group(g) => collect_soft_edges(&g.children, theme_tree, out),
            // A picture authors `a:softEdge` in its own `p:spPr` exactly
            // as a shape does, and the raster layer can feather an
            // image's alpha now -- see this function's own doc comment
            // for the measured fixture and for why resolving the effect
            // without that capability would have produced a value
            // nothing consumed.
            ShapeNode::Picture(p) => {
                if let Some(sp_pr) = &p.sp_pr {
                    if let Some(soft_edge) =
                        resolve_shape_soft_edge_full(&p.unknown, &sp_pr.unknown, theme_tree)
                    {
                        out.push((p.id, soft_edge));
                    }
                }
            }
            // A graphic frame stays excluded for the original reason,
            // which still holds: it has no `p:spPr`/`p:style` at all.
            ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// One shape's resolved `a:glow` -- ECMA-376 20.1.8.32's "glow", the
/// coloured halo PowerPoint paints OUTSIDE a shape's own silhouette.
///
/// Two fields, because `a:glow` has exactly two things to say: how far
/// the halo reaches (`@rad`) and what colour it is (its own
/// `EG_ColorChoice` child, alpha included). Everything else about how it
/// looks is the renderer's model of the falloff, which
/// `xenon_raster::render::paint_glow` owns and measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedGlow {
    /// The resolved glow colour, alpha included -- the peak coverage
    /// just outside the shape's own edge.
    pub color: ResolvedColor,
    /// `a:glow@rad`, EMU (`0` when unauthored, ECMA's own default --
    /// the same "absent attribute -> 0" posture [`ResolvedSoftEdge`]'s
    /// own `rad_emu` already has). A zero radius is a real, if
    /// degenerate, "no visible glow", not a bug.
    pub rad_emu: i64,
}

/// [`outer_shadow_in_effect_lst_text`]'s glow sibling: find an
/// `a:effectLst` text span's own `a:glow` child, read `@rad` off its
/// start tag, and resolve its own `EG_ColorChoice` colour child through
/// the identical [`color_ref_in`] + [`resolve_fill_color_ref`] +
/// [`apply_color_transforms`] path every other resolved colour in this
/// module takes.
///
/// `None` when `text` has no `a:glow` at all (including the schema-legal
/// empty `<a:effectLst/>`) or its colour child does not resolve -- never
/// a fabricated default glow.
fn glow_in_effect_lst_text(
    text: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedGlow> {
    let glow_start = find_tag_start(text, "glow")?;
    let glow_end = find_tag_close(text, glow_start, "glow")?;
    let rad_emu = extract_own_attr(text, glow_start, "rad")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let FillRef { base, transforms } = color_ref_in(&text[glow_start..glow_end])?;
    let rgb = resolve_fill_color_ref(&base, clr_map, scheme)?;
    let color = apply_color_transforms((rgb.r, rgb.g, rgb.b), &transforms);
    Some(ResolvedGlow { color, rad_emu })
}

/// A shape's own direct `p:spPr/a:effectLst/a:glow`, fully resolved --
/// [`shape_direct_outer_shadow`]'s glow sibling, structurally identical
/// (locate the `a:effectLst` entry in the bag, then hand its text to the
/// shared tail).
fn shape_direct_glow(
    sp_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedGlow> {
    let effect_lst_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"effectLst".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(effect_lst_bytes).ok()?;
    glow_in_effect_lst_text(text, clr_map, scheme)
}

/// Every shape's (id, [`ResolvedGlow`]) pair in `tree` whose own
/// `p:spPr/a:effectLst` authors one -- [`resolve_slide_soft_edges`]'s own
/// effect-category sibling, with the identical descent (groups recursed
/// into, pictures included, [`ShapeNode::GraphicFrame`] skipped because
/// it has no `p:spPr` at all).
///
/// **Direct properties only, deliberately.** Unlike the shadow and
/// soft-edge categories this does not read `p:style/a:effectRef` through
/// the theme's `a:effectStyleLst`, and that is a stated scope boundary
/// rather than an oversight: no deck in this corpus reaches a glow that
/// way (every one of the ten `a:glow` elements here is authored directly
/// in a `p:spPr`, a `a:rPr`, or a diagram part), so a style-matrix tier
/// would be unmeasured code. The direct tier is also the one that WINS
/// wherever both exist, so adding the other later cannot change any
/// answer this gives today.
///
/// **Text glow is not resolved here.** `a:rPr/a:effectLst/a:glow` is a
/// run property, reached through the same placeholder/master chain the
/// run shadow rides, and it belongs with the text runs rather than with
/// the shapes. `Test_Examples/pptx/lo_sd_shape-text-glow-effect.pptx`
/// authors both on one shape, and its own measurement says which matters:
/// correcting the region outside the ellipse is worth 2.409 blur there
/// and correcting the text inside it 0.247, so the shape half landed
/// first and alone.
#[must_use]
pub fn resolve_slide_glows(
    tree: &ShapeTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedGlow)> {
    let mut out = Vec::new();
    collect_glows(&tree.shapes, clr_map, scheme, &mut out);
    out
}

fn collect_glows(
    nodes: &[ShapeNode],
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedGlow)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(glow) = shape_direct_glow(&sp_pr.unknown, clr_map, scheme) {
                        out.push((s.id, glow));
                    }
                }
            }
            ShapeNode::Group(g) => collect_glows(&g.children, clr_map, scheme, out),
            ShapeNode::Picture(p) => {
                if let Some(sp_pr) = &p.sp_pr {
                    if let Some(glow) = shape_direct_glow(&sp_pr.unknown, clr_map, scheme) {
                        out.push((p.id, glow));
                    }
                }
            }
            ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// Every shape's (id, resolved [`StrokeStyle`]) pair in `tree` whose own
/// `a:ln` element resolves one ([`shape_ln_style`], direct properties
/// only -- no `p:style/a:lnRef` style-ref for this category yet, same
/// incremental order the color/width categories themselves followed).
/// Unlike [`resolve_slide_stroke_widths`], this is genuinely partial: a
/// shape with no `a:ln` at all is simply absent, and the raster layer's
/// own default (`StrokeStyle::default()`, butt cap + miter join) applies
/// -- there is no non-obvious "hairline"-style default to force through
/// here the way width had, so the plain `Option`-based, "absent means
/// use the caller's own default" posture (matching
/// [`resolve_slide_strokes`]'s color table) fits better than width's
/// total-function one.
#[must_use]
pub fn resolve_slide_stroke_styles(
    tree: &ShapeTree,
) -> Vec<(xenon_model::object_id::ObjectId, StrokeStyle)> {
    let mut out = Vec::new();
    collect_stroke_styles(&tree.shapes, &mut out);
    out
}

fn collect_stroke_styles(
    nodes: &[ShapeNode],
    out: &mut Vec<(xenon_model::object_id::ObjectId, StrokeStyle)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(style) = shape_ln_style(&sp_pr.unknown) {
                        out.push((s.id, style));
                    }
                }
            }
            // See resolve_slide_strokes's own doc comment for why
            // Picture is included here (unlike every fill category).
            ShapeNode::Picture(p) => {
                if let Some(sp_pr) = &p.sp_pr {
                    if let Some(style) = shape_ln_style(&sp_pr.unknown) {
                        out.push((p.id, style));
                    }
                }
            }
            ShapeNode::Group(g) => collect_stroke_styles(&g.children, out),
            ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// Every connector's (id, resolved [`LineEndArrows`]) pair in `tree`
/// whose own `a:ln` resolves one ([`shape_ln_end_arrows`], direct
/// properties only -- `a:headEnd`/`a:tailEnd` have no `p:style`-level
/// style-matrix indirection in ECMA-376 at all, unlike color/width/dash,
/// so there is no style-ref fallback category to add later the way
/// there is for those). Genuinely partial, same "absent means paint
/// nothing extra" posture [`resolve_slide_stroke_styles`] already has.
///
/// **Scoped to `ShapeNode::Connector` (`p:cxnSp`) only** -- deliberately
/// narrower than [`collect_stroke_styles`]'s own `Shape(s) | Connector(s)`
/// combined arm (and it does not descend into `ShapeNode::Picture`
/// either, unlike every stroke-color/-width/-style category above).
/// `a:headEnd`/`a:tailEnd` are technically legal on any `a:ln`
/// (`CT_LineProperties`, ECMA-376 §20.1.2.2.24), not just a connector's,
/// but this feature's whole premise -- "paint an arrowhead at the line's
/// own resolved endpoint" -- only makes geometric sense for the one-
/// dimensional line a `straightConnector1`-style preset draws; a plain
/// `p:sp`'s stroked quad has no single "endpoint" for a triangle to sit
/// at (`xenon_raster::render::paint_scene`'s own `PathKind::Rect` arm
/// only ever looks up `line_ends` for painting an arrowhead, but keeping
/// the *resolution* scoped here too, not just the paint site, keeps this
/// predicate's own contract narrow and honest: "connector arrowheads",
/// not "line-end decorations on anything"). A `p:sp` with an authored-
/// but-vanishingly-rare arrow end is a disclosed, out-of-scope gap this
/// round, not a silent omission.
#[must_use]
pub fn resolve_slide_stroke_arrow_ends(
    tree: &ShapeTree,
) -> Vec<(xenon_model::object_id::ObjectId, LineEndArrows)> {
    let mut out = Vec::new();
    collect_stroke_arrow_ends(&tree.shapes, &mut out);
    out
}

fn collect_stroke_arrow_ends(
    nodes: &[ShapeNode],
    out: &mut Vec<(xenon_model::object_id::ObjectId, LineEndArrows)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(ends) = shape_ln_end_arrows(&sp_pr.unknown) {
                        if ends.head || ends.tail {
                            out.push((s.id, ends));
                        }
                    }
                }
            }
            ShapeNode::Shape(_) | ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
            ShapeNode::Group(g) => collect_stroke_arrow_ends(&g.children, out),
        }
    }
}

/// Scan a shape-bearing part's raw XML (its whole parsed `RawTree`, not
/// an `UnknownBag` -- `p:bg` lives at `p:cSld`'s level, one step above
/// the shape tree this module's other readers scan) for `p:cSld/p:bg/
/// p:bgPr`'s direct color reference (`a:solidFill/{a:schemeClr,
/// a:srgbClr,a:sysClr,a:prstClr}`), reusing [`color_ref_in`]'s exact
/// grammar by handing it the found `p:bgPr` element's own raw byte span
/// -- the same "read a captured/raw span as text" posture every other
/// reader in this module already uses, just sourced from a `RawTree`
/// node's span instead of an `UnknownBag` entry.
///
/// `p:bgRef`'s style-matrix indirection is a separate reader
/// ([`bg_style_ref`]/[`bg_style_slot_phclr_ops`]), composed by
/// [`resolve_bg_full`] -- kept apart the same way [`shape_style_fill_ref`]
/// stays a distinct reader from [`shape_solid_fill`]. `None` here when
/// there is no `p:bg`/`p:bgPr` at all, `p:bg` uses `p:bgRef` instead, or
/// `p:bgPr` has no recognized color child (a gradient/pattern/picture
/// fill, or `a:noFill`).
#[must_use]
pub fn bg_solid_fill(tree: &RawTree) -> Option<FillRef> {
    let csld = find_first_by_local_name(tree, tree.root_index(), b"cSld")?;
    let bg = find_first_by_local_name(tree, csld, b"bg")?;
    let bg_pr = find_first_by_local_name(tree, bg, b"bgPr")?;
    // p:bgPr's EG_FillProperties choice is exactly one *direct* child
    // (solidFill | gradFill | blipFill | pattFill | grpFill | noFill) --
    // a *direct*-child-only lookup, not `find_first_by_local_name`'s
    // recursive search, is required here: a gradFill's own gradient
    // stops (`a:gsLst/a:gs/a:schemeClr`) are real `a:schemeClr` elements
    // nested arbitrarily deep inside bgPr, and a recursive/whole-span
    // scan would find one of those first and misreport a gradient
    // background as a solid one (caught by a real found file,
    // `poi_backgrounds.pptx` slide2's own gradFill background).
    let solid_fill = direct_child_by_local_name(tree, bg_pr, b"solidFill")?;
    let text = std::str::from_utf8(tree.bytes(tree.node(solid_fill).span)).ok()?;
    color_ref_in(text)
}

/// [`bg_solid_fill`]'s `EG_FillProperties` sibling for the picture-fill
/// choice: `p:cSld/p:bg/p:bgPr/a:blipFill/a:blip/@r:embed` -- the
/// background's own image relationship id, read verbatim, same "raw
/// rel id, not yet resolved to bytes" posture
/// [`xenon_model::tree::Picture::image_rel`] already has for `p:pic`
/// shapes (resolving it to real media-part bytes needs a [`Package`],
/// one layer up: `crate::image::resolve_slide_background_image`).
/// `None` when there is no `p:bg`/`p:bgPr` at all, `p:bg` uses `p:bgRef`
/// instead, `p:bgPr` has some other `EG_FillProperties` choice
/// (`a:solidFill`/`a:gradFill`/`a:pattFill`/`a:noFill`), or the `a:blip`
/// has an `r:link` (externally-linked media) instead of `r:embed` --
/// external background images are out of scope here, the same MEDIA-
/// REQ-6 posture [`crate::image::resolve_slide_images`]'s own doc
/// comment already establishes for `p:pic`.
#[must_use]
pub fn bg_blip_fill(tree: &RawTree) -> Option<String> {
    let csld = find_first_by_local_name(tree, tree.root_index(), b"cSld")?;
    let bg = find_first_by_local_name(tree, csld, b"bg")?;
    let bg_pr = find_first_by_local_name(tree, bg, b"bgPr")?;
    // Same direct-child-only lookup as bg_solid_fill's own, and for the
    // same reason: bgPr's EG_FillProperties choice is exactly one direct
    // child, and a recursive scan risks finding an unrelated nested
    // element first (not actually possible for `blipFill` today, since
    // `a:blip` only ever nests inside `a:blipFill`, but kept consistent
    // with the sibling reader rather than relying on that coincidence).
    let blip_fill = direct_child_by_local_name(tree, bg_pr, b"blipFill")?;
    let text = std::str::from_utf8(tree.bytes(tree.node(blip_fill).span)).ok()?;
    let blip_start = find_tag_start(text, "blip")?;
    extract_own_attr(text, blip_start, "r:embed")
}

/// [`bg_blip_fill`]'s own opacity sibling: a slide background
/// `a:blipFill/a:blip/a:alphaModFix@amt` (`CT_AlphaModulateFixed`,
/// ECMA-376 20.1.8.44), Pct1000 -- `100_000` is fully opaque, and the
/// authored value scales the whole image's alpha uniformly.
///
/// `None` -- the overwhelmingly common case -- when the background is
/// not a picture fill at all, or its `a:blip` authors no
/// `a:alphaModFix`: the image then paints fully opaque, this crate's
/// own pre-existing behaviour for every background picture.
/// `Some(100_000)` for a bare `<a:alphaModFix/>` -- ECMA's own stated
/// default for the absent attribute, which is also a no-op, so the two
/// cases paint identically and the distinction costs nothing.
///
/// **Motivating fixture**: `Test_Examples/pptx/poi_bug68703.pptx`'s own
/// `slideMaster1` authors `<p:bg><p:bgPr><a:blipFill dpi="0"
/// rotWithShape="1"><a:blip r:embed="rId3"><a:alphaModFix amt="46000"/>
/// <a:lum/></a:blip>...` -- a map of Flanders PowerPoint paints at 46%
/// opacity as a pale wash behind the slide's table. Unread, this engine
/// painted it fully opaque: a saturated green covering most of the
/// slide, 14.3 mean absolute channel error against PowerPoint's own
/// export.
///
/// **Scope**: the *direct* `p:bgPr` picture fill only, matching
/// [`bg_blip_fill`] itself. A background reached through `p:bgRef`'s
/// style-matrix indirection ([`bg_style_slot_blip_embed`]) is not read
/// for `a:alphaModFix` here -- a disclosed gap, the same one
/// [`bg_blip_fill`]'s own duotone counterpart states in reverse (that
/// one covers only the style-slot path). No fixture in this corpus
/// authors the style-slot combination; when one appears, this is the
/// function to give a `bg_style_slot_blip_alpha_mod_fix` sibling,
/// never a silently-assumed opacity.
#[must_use]
pub fn bg_blip_alpha_mod_fix(tree: &RawTree) -> Option<i32> {
    let csld = find_first_by_local_name(tree, tree.root_index(), b"cSld")?;
    let bg = find_first_by_local_name(tree, csld, b"bg")?;
    let bg_pr = find_first_by_local_name(tree, bg, b"bgPr")?;
    let blip_fill = direct_child_by_local_name(tree, bg_pr, b"blipFill")?;
    let text = std::str::from_utf8(tree.bytes(tree.node(blip_fill).span)).ok()?;
    let tag_start = find_tag_start(text, "alphaModFix")?;
    // ECMA's own default for an absent/unparsable `amt` is 100%, i.e.
    // fully opaque -- never 0, which would erase the whole background.
    Some(
        extract_own_attr(text, tag_start, "amt")
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(100_000),
    )
}

/// [`bg_blip_fill_tile`]'s own return shape: a background `a:blipFill`'s
/// `a:tile` repeat parameters, read but not yet resolved against any
/// particular canvas size or decoded image (that happens at paint time,
/// `xenon_raster::render::paint_tiled_background`, the only place a
/// concrete device-pixel tile size can be computed — this type carries
/// just the four raw authored numbers — `crate::image`'s own private
/// `to_bg_tile_info` helper converts it field-by-field into that crate's
/// own identically-shaped [`xenon_raster::backend::BgTileInfo`] at the
/// caller boundary, the same "backend-agnostic local type" split
/// `crate::image`'s own private `to_image_crop` already establishes for
/// [`xenon_model::tree::SrcRect`] -> [`xenon_raster::backend::ImageCrop`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgTileInfo {
    /// `a:tile@sx`, `ST_Percentage`/Pct1000 (`100_000` = 100%), defaulting
    /// to `100_000` when absent or unparsable — ECMA's own default,
    /// "tile at the image's own native pixel size."
    pub sx_pct1000: i32,
    /// `a:tile@sy`, the same `sx_pct1000` shape for the vertical axis.
    pub sy_pct1000: i32,
    /// `a:tile@tx`, `ST_Coordinate` EMU, defaulting to `0` when absent or
    /// unparsable — the first tile's own horizontal phase offset.
    pub tx_emu: i64,
    /// `a:tile@ty`, the same `tx_emu` shape for the vertical axis.
    pub ty_emu: i64,
}

/// [`bg_blip_fill_tile`]'s own `a:stretch` sibling: a background
/// `a:blipFill`'s `a:stretch/a:fillRect` inset (ECMA-376 §20.1.8.55's
/// `a:fillRect`, `CT_RelativeRect`) -- the "backend-agnostic local type,
/// read verbatim from the XML" shape [`BgTileInfo`]'s own doc comment
/// already establishes the posture for; `crate::image`'s own private
/// `to_bg_fill_rect` helper converts it field-by-field into
/// `xenon_raster::backend::BgFillRect` at the caller boundary, same split.
///
/// **Not [`xenon_model::tree::SrcRect`]'s own kind of inset**: `a:srcRect`
/// crops the *source image's own pixel bounds* before it is stretched;
/// `a:fillRect` (this type) insets the *destination rectangle* the image
/// is stretched into -- see `xenon_raster::backend::BgFillRect`'s own doc
/// comment for the full distinction and [`crate::render::paint_scene`]'s
/// own consuming branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgFillRect {
    /// `a:fillRect@l`, `ST_Percentage`/Pct1000 (`100_000` = 100%),
    /// defaulting to `0` when absent, unparsable, or negative (`a:fillRect`'s
    /// own `ST_Percentage` domain is non-negative, unlike `a:srcRect`'s
    /// deliberately-signed decal insets -- see [`parse_fill_rect_from_span`]'s
    /// own doc comment for the exact clamping this field goes through).
    pub l_pct1000: i32,
    /// `a:fillRect@t`, the same `l_pct1000` shape for the top edge.
    pub t_pct1000: i32,
    /// `a:fillRect@r`, the same `l_pct1000` shape for the right edge.
    pub r_pct1000: i32,
    /// `a:fillRect@b`, the same `l_pct1000` shape for the bottom edge.
    pub b_pct1000: i32,
}

impl BgFillRect {
    /// No inset -- every side `0` -- ECMA's own default when `a:fillRect`
    /// itself (or its whole `a:stretch` parent, or the whole `a:blipFill`
    /// fill-mode child) is absent: a plain full-canvas stretch.
    pub const ZERO: Self = Self {
        l_pct1000: 0,
        t_pct1000: 0,
        r_pct1000: 0,
        b_pct1000: 0,
    };
}

/// [`bg_blip_fill`]'s own `a:blipFill`, further resolved for its own
/// `EG_FillModeProperties` choice child (`a:tile` | `a:stretch`; ECMA-376
/// §20.1.8.55's own stated default when *neither* is present is
/// stretch-to-fill — exactly this crate's own pre-existing unconditional
/// behavior, so `None` here, for any reason, correctly leaves that
/// behavior unchanged). `Some` only when the child actually present is
/// `a:tile`, carrying `CT_TileInfoProperties`' own repeat parameters —
/// see [`BgTileInfo`]'s own doc comment for each field's exact meaning
/// and default. Each of the four attributes defaults independently,
/// exactly ECMA's own stated default, whenever it is either absent from
/// `<a:tile>` or present but unparsable as its own expected integer type
/// — a garbled single attribute degrades that one field to its default
/// rather than voiding the whole read (unlike [`parse_gs_lst_and_lin`]'s
/// own `pos`, a genuinely required field with no sane default to fall
/// back to; a tile's own scale/offset all have real ECMA-specified
/// defaults, so there is one here).
///
/// **`algn`/`flip` are read nowhere here at all**: `a:tile@algn` (which
/// corner/edge the tile grid is anchored to) and `a:tile@flip`
/// (alternate-tile mirroring) are both real `CT_TileInfoProperties`
/// attributes [`BgTileInfo`] simply does not carry — the paint step
/// (`xenon_raster::render::paint_tiled_background`) always tiles as if
/// `algn="tl"` (both ECMA's own default and this module's real-file
/// motivating case, `Test_Examples/pptx/poi_pptx2svg.pptx` slide1's own
/// authored `algn="tl"`) and never mirrors alternate tiles — a
/// documented, narrower-than-full-`CT_TileInfoProperties` scope, the same
/// "narrow first slice" posture this module's other gaps already take
/// (see this module's own top-of-file doc comment).
#[must_use]
pub fn bg_blip_fill_tile(tree: &RawTree) -> Option<BgTileInfo> {
    let csld = find_first_by_local_name(tree, tree.root_index(), b"cSld")?;
    let bg = find_first_by_local_name(tree, csld, b"bg")?;
    let bg_pr = find_first_by_local_name(tree, bg, b"bgPr")?;
    let blip_fill = direct_child_by_local_name(tree, bg_pr, b"blipFill")?;
    let text = std::str::from_utf8(tree.bytes(tree.node(blip_fill).span)).ok()?;
    parse_tile_info_from_span(text)
}

/// [`bg_blip_fill_tile`]'s own opacity sibling: a slide/layout/master
/// background's `p:cSld/p:bg/p:bgPr/a:blipFill/a:blip/a:alphaModFix@amt`
/// (`CT_AlphaModulateFixed`, ECMA-376 20.1.8.44) in Pct1000 -- `46000` =
/// the background image paints at 46% opacity over the canvas beneath
/// it. Same `p:bgPr` navigation, same direct-child-only `a:blipFill`
/// lookup, and the same "read here, apply once to the decoded
/// premultiplied buffer at paint time" split every other member of this
/// family already has ([`bg_style_slot_blip_duotone`] ->
/// `xenon_raster::image::apply_duotone`; this one ->
/// `xenon_raster::image::apply_alpha_mod_fix`, the identical function a
/// `p:pic`'s and a shape fill's own `a:alphaModFix` already reach).
///
/// Scoped to the `a:blip` element's own span: `a:alphaModFix` belongs to
/// the blip's `EG_ColorTransform` group, and a same-named element
/// elsewhere in the `a:blipFill` (a sibling of `a:blip`) is not one.
///
/// `None` -- fully opaque, and the overwhelmingly common case -- for no
/// `p:bg`/`p:bgPr`/`a:blipFill`/`a:blip`/`a:alphaModFix`, for an
/// `a:alphaModFix` with no `amt` (ECMA defaults it to 100%, which is
/// exactly the no-op this `None` means), for an unparseable `amt`, and
/// for a negative one.
///
/// **Disclosed gap**: the `p:bgRef` style-matrix branch
/// ([`bg_style_slot_blip_embed`]'s tier) is deliberately not read here.
/// No fixture in this corpus authors an `a:alphaModFix` on a theme
/// `a:bgFillStyleLst` `blipFill` entry, so that tier stays unread rather
/// than implemented against no evidence -- the same posture
/// [`bg_blip_fill_fill_rect`] and its style-slot sibling already split
/// along.
///
/// **Motivating fixture**: `Test_Examples/pptx/poi_bug68703.pptx`'s own
/// `slideMaster1`/`slideMaster2` author `<p:bg><p:bgPr><a:blipFill
/// dpi="0" rotWithShape="1"><a:blip r:embed="rId3"><a:alphaModFix
/// amt="46000"/><a:lum/></a:blip>...`. PowerPoint's own export washes
/// that map out to 46% over the white canvas; without this read it
/// painted at full strength.
#[must_use]
pub fn bg_blip_fill_alpha_mod_fix(tree: &RawTree) -> Option<i32> {
    let csld = find_first_by_local_name(tree, tree.root_index(), b"cSld")?;
    let bg = find_first_by_local_name(tree, csld, b"bg")?;
    let bg_pr = find_first_by_local_name(tree, bg, b"bgPr")?;
    let blip_fill = direct_child_by_local_name(tree, bg_pr, b"blipFill")?;
    let text = std::str::from_utf8(tree.bytes(tree.node(blip_fill).span)).ok()?;
    alpha_mod_fix_amt_in_blip_span(text)
}

/// The one shared implementation behind [`bg_blip_fill_alpha_mod_fix`]
/// and [`shape_blip_fill_alpha_mod_fix`]: given an `a:blipFill` element's
/// own bytes as text, the `amt` of the `a:alphaModFix` that sits inside
/// its `a:blip`, in Pct1000.
///
/// The two callers differ only in how they get to those bytes (a
/// `RawTree` node span for a background, an `UnknownBag` entry for a
/// shape); the grammar below the `a:blipFill` is one grammar, so it is
/// read in one place rather than in two copies that could drift.
///
/// `None` for every absence and for any value that is not a
/// non-negative integer -- REL-REQ-5, never a fabricated opacity.
fn alpha_mod_fix_amt_in_blip_span(text: &str) -> Option<i32> {
    let blip_start = find_tag_start(text, "blip")?;
    let blip_end = find_tag_close(text, blip_start, "blip")?;
    let amf_start = find_tag_start(text, "alphaModFix")?;
    if amf_start < blip_start || amf_start >= blip_end {
        return None;
    }
    let amt = extract_own_attr(text, amf_start, "amt")?
        .trim()
        .parse::<i32>()
        .ok()?;
    if amt < 0 {
        return None;
    }
    Some(amt)
}

/// [`bg_solid_fill`]'s `EG_FillProperties` sibling for the gradient-fill
/// choice: `p:cSld/p:bg/p:bgPr/a:gradFill`, read the identical way
/// [`shape_grad_fill`] reads a shape's own direct `p:spPr/a:gradFill` --
/// the same [`parse_gs_lst_and_lin`] grammar (`a:gsLst`'s stops plus
/// `a:lin@ang`), just sourced from `p:bgPr`'s own direct child instead of
/// a shape's `UnknownBag`. Same direct-child-only lookup [`bg_solid_fill`]'s
/// own doc comment already justifies, for the identical reason: a
/// gradient's own stops are real, arbitrarily nested `a:schemeClr`/
/// `a:srgbClr` elements a recursive/whole-span scan could mistake for a
/// direct child (the same real-file regression [`bg_solid_fill`]'s own
/// `bg_solid_fill_none_for_a_gradient_fill_despite_its_own_nested_schemeclr`
/// test guards).
///
/// `None` when there is no `p:bg`/`p:bgPr` at all, `p:bg` uses `p:bgRef`
/// instead (see [`resolve_slide_background_gradient`]'s own doc comment
/// for why that indirection is out of scope here, same as
/// [`shape_grad_fill`]'s own), `p:bgPr` has some other `EG_FillProperties`
/// choice (`a:solidFill`/`a:blipFill`/`a:pattFill`/`a:noFill`), its
/// `a:gsLst` has fewer than two parseable stops, or it uses `a:path`
/// instead of `a:lin` -- radial/rectangular/shape-following background
/// gradients are [`bg_path_grad_fill`]'s kind, not this one's.
#[must_use]
pub fn bg_grad_fill(tree: &RawTree) -> Option<GradientFill> {
    let csld = find_first_by_local_name(tree, tree.root_index(), b"cSld")?;
    let bg = find_first_by_local_name(tree, csld, b"bg")?;
    let bg_pr = find_first_by_local_name(tree, bg, b"bgPr")?;
    let grad_fill = direct_child_by_local_name(tree, bg_pr, b"gradFill")?;
    let text = std::str::from_utf8(tree.bytes(tree.node(grad_fill).span)).ok()?;
    let (stops, angle_60000ths) = parse_gs_lst_and_lin(text)?;
    Some(GradientFill {
        stops,
        angle_60000ths,
        scaled: lin_is_scaled(text),
    })
}

/// [`bg_grad_fill`]'s `EG_ShadeProperties` sibling: the same direct
/// `p:cSld/p:bg/p:bgPr/a:gradFill`, read when its shade geometry is the
/// `a:path` choice rather than the `a:lin` one. The two are mutually
/// exclusive by the schema's own choice, and mechanically so here:
/// [`bg_grad_fill`] requires an `a:lin` ([`parse_gs_lst_and_lin`]) and
/// this one requires an `a:path` ([`parse_path_and_fill_to_rect`]), so a
/// given `p:bgPr` resolves through exactly one of them.
///
/// This is [`shape_path_grad_fill`]'s background-level counterpart
/// exactly as [`bg_grad_fill`] is [`shape_grad_fill`]'s, with one
/// deliberate difference: **no `path="circle"`-only narrowing**. That
/// narrowing exists on the per-shape side because `rect`/`shape` had no
/// device-space geometry anywhere in this engine; for a *background* the
/// outline is always the slide's own rectangle, which is precisely the
/// case `xenon_raster`'s own `rect_path_gradient_tile` is measured
/// against, so all three kinds resolve here.
///
/// `None` when there is no `p:bg`/`p:bgPr` at all, `p:bg` uses `p:bgRef`
/// instead ([`bg_style_slot_grad_fill`]'s own tier), `p:bgPr` has some
/// other `EG_FillProperties` choice, its `a:gsLst` has fewer than two
/// parseable stops, or its `a:gradFill` carries no `a:path` at all
/// ([`bg_grad_fill`]'s own kind).
#[must_use]
pub fn bg_path_grad_fill(tree: &RawTree) -> Option<PathGradientFill> {
    let csld = find_first_by_local_name(tree, tree.root_index(), b"cSld")?;
    let bg = find_first_by_local_name(tree, csld, b"bg")?;
    let bg_pr = find_first_by_local_name(tree, bg, b"bgPr")?;
    let grad_fill = direct_child_by_local_name(tree, bg_pr, b"gradFill")?;
    let text = std::str::from_utf8(tree.bytes(tree.node(grad_fill).span)).ok()?;
    let stops = parse_gs_lst(text)?;
    let (path_kind, fill_to_rect) = parse_path_and_fill_to_rect(text)?;
    Some(PathGradientFill {
        stops,
        path_kind,
        fill_to_rect,
        tile_rect: parse_tile_rect(text),
    })
}

/// `p:cSld/p:bg/p:bgPr@shadeToTitle` on **this one part**
/// (`CT_BackgroundProperties@shadeToTitle`, `xsd:boolean`, ECMA's own
/// default `false` when absent): "specifies whether the background of
/// the slide is shaded to the title".
///
/// **What it actually does, measured against PowerPoint's own export**
/// (`lo_sd_tdf114848.pptx` slide5, the corpus' only occurrence): it
/// **replaces the gradient's own `a:fillToRect` focus rectangle with the
/// slide's resolved title placeholder box**. That slide authors
/// `<a:fillToRect l="50000" t="50000" r="50000" b="50000"/>` — a
/// degenerate focus *point* at the slide's own centre — yet the export's
/// `t = 0` contour is not that point: the gradient's lightest band runs
/// along `y ~= 149` across the full width, and the ramp reaches `t = 1`
/// at `x = 0`, `x = 960`, `y = 0` and `y = 720`. Reading the title
/// placeholder's inherited box off the master (`457200, 274638,
/// 8229600 x 1143000` EMU = device `x 48..912`, `y 28.83..148.83` at this
/// deck's 960x720 export) and using *that* as the focus rectangle
/// reproduces the whole background to within 0.31 of one 8-bit level on
/// average. So it is **not** a no-op for rendering, and it is not a
/// shading *direction* either — it moves the focus.
///
/// Reading the attribute is this function's whole job; which level owns
/// the background, and what the title box is, belong to
/// [`resolve_slide_background_shade_to_title`] and to the renderer
/// respectively — the same "parse one part, resolve the chain elsewhere"
/// split [`bg_grad_fill`]/[`resolve_slide_background_gradient`] already
/// keep. `false` for every absence, for a non-`p:bgPr` background
/// (`p:bgRef` has no such attribute), and for any value other than
/// `xsd:boolean`'s own `1`/`true`.
#[must_use]
pub fn bg_shade_to_title(tree: &RawTree) -> bool {
    let Some(csld) = find_first_by_local_name(tree, tree.root_index(), b"cSld") else {
        return false;
    };
    let Some(bg) = find_first_by_local_name(tree, csld, b"bg") else {
        return false;
    };
    let Some(bg_pr) = find_first_by_local_name(tree, bg, b"bgPr") else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(tree.bytes(tree.node(bg_pr).span)) else {
        return false;
    };
    let Some(start) = find_tag_start(text, "bgPr") else {
        return false;
    };
    matches!(
        extract_own_attr(text, start, "shadeToTitle").as_deref(),
        Some("1" | "true")
    )
}

/// [`bg_shade_to_title`] applied to the level that actually **owns** the
/// slide's background — [`bg_owner_level`]'s own single-owner rule, the
/// same gate [`resolve_slide_background_gradient`] walks the chain under.
/// A deeper level's `shadeToTitle` must not reach a background a
/// shallower level already owns, exactly as a deeper level's gradient
/// must not; sharing `bg_owner_level` is what keeps the two answers from
/// ever coming from different parts.
#[must_use]
pub fn resolve_slide_background_shade_to_title(
    slide_tree: &RawTree,
    layout_tree: Option<&RawTree>,
    master_tree: Option<&RawTree>,
) -> bool {
    let levels = [Some(slide_tree), layout_tree, master_tree];
    bg_owner_level(slide_tree, layout_tree, master_tree)
        .and_then(|i| levels[i])
        .is_some_and(bg_shade_to_title)
}

/// [`bg_blip_fill_tile`]'s own `a:tile`-attribute-extraction body, shared
/// with [`bg_style_slot_blip_tile`] (the style-matrix-indirection
/// counterpart -- a `blipFill` reached through `p:bgRef` has the exact
/// same `EG_FillModeProperties` shape as one authored directly on
/// `p:bgPr`, so the same raw-span parse applies once handed either
/// node's own span text) -- factored out once a second caller needed the
/// identical "find `<a:tile>`, read its four independently-defaulted
/// attributes" logic rather than duplicating it.
fn parse_tile_info_from_span(text: &str) -> Option<BgTileInfo> {
    let tile_start = find_tag_start(text, "tile")?;
    let sx_pct1000 = extract_own_attr(text, tile_start, "sx")
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(100_000);
    let sy_pct1000 = extract_own_attr(text, tile_start, "sy")
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(100_000);
    let tx_emu = extract_own_attr(text, tile_start, "tx")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let ty_emu = extract_own_attr(text, tile_start, "ty")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    Some(BgTileInfo {
        sx_pct1000,
        sy_pct1000,
        tx_emu,
        ty_emu,
    })
}

/// [`bg_blip_fill`]'s own `a:blipFill`, further resolved for its own
/// `EG_FillModeProperties` choice child's `a:stretch/a:fillRect` inset --
/// [`bg_blip_fill_tile`]'s `a:tile` sibling, but for the *other* branch of
/// that same choice. Unlike [`bg_blip_fill_tile`] (`None` whenever the
/// authored child isn't `a:tile`), this always returns `Some` once a
/// `blipFill` is present at all: `a:fillRect`'s own four attributes each
/// have a real ECMA-specified default (`0`, no inset), so "no `a:fillRect`
/// element", "an empty `<a:fillRect/>`", "`<a:stretch/>` with no
/// `a:fillRect` child", and "no `a:stretch` (or `a:tile`) child at all"
/// all correctly resolve to the identical [`BgFillRect::ZERO`] -- the
/// pre-existing, unconditional full-canvas stretch every background
/// image without an authored inset must keep rendering as. A caller only
/// consults this when the *other* branch of the same choice
/// ([`bg_blip_fill_tile`]) is `None` (`a:tile` and `a:stretch` are
/// mutually exclusive per `EG_FillModeProperties`), so returning a
/// meaningful `Some(ZERO)` rather than `None` for the tile case costs
/// nothing in practice.
///
/// Confirmed against this run's own real motivating fixture,
/// `Test_Examples/pptx/lo_sd_n821567.pptx` slide1: `<p:bg><p:bgPr>
/// <a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId2"><a:lum/>
/// </a:blip><a:srcRect/><a:stretch><a:fillRect t="10000" b="10000"/>
/// </a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>` -- `l`/`r`
/// genuinely absent (confirmed directly against this raw XML, not
/// assumed), so only the vertical axis insets; `<a:srcRect/>` is a
/// separate, empty/no-op sibling mechanism this function does not read at
/// all (see [`BgFillRect`]'s own doc comment for why the two are not the
/// same crop).
#[must_use]
pub fn bg_blip_fill_fill_rect(tree: &RawTree) -> Option<BgFillRect> {
    let csld = find_first_by_local_name(tree, tree.root_index(), b"cSld")?;
    let bg = find_first_by_local_name(tree, csld, b"bg")?;
    let bg_pr = find_first_by_local_name(tree, bg, b"bgPr")?;
    let blip_fill = direct_child_by_local_name(tree, bg_pr, b"blipFill")?;
    let text = std::str::from_utf8(tree.bytes(tree.node(blip_fill).span)).ok()?;
    Some(parse_fill_rect_from_span(text))
}

/// [`bg_blip_fill_fill_rect`]'s own `a:fillRect`-attribute-extraction
/// body, shared with [`bg_style_slot_blip_fill_rect`] (the style-matrix-
/// indirection counterpart, [`parse_tile_info_from_span`]'s own exact
/// "one parse, two callers" shape) -- never returns `None`; a missing
/// `<a:fillRect>` tag (or a missing attribute on one that is present)
/// simply defaults that value to `0`, ECMA's own stated default.
///
/// **Clamping (REL-REQ-5: never a negative-size or panicking rect for any
/// input, adversarial or authored)**: each of the four raw attribute
/// values is independently clamped to `[-100_000, 100_000]` first.
///
/// That range used to be `[0, 100_000]`, floored on the stated grounds
/// that a negative percentage is "not a meaningful inset the way
/// `a:srcRect`'s deliberately-signed decal insets are". It is: a negative
/// `a:fillRect` inset means the image *overflows* its destination rect and
/// the shape's own bounds crop the overhang, which is exactly what
/// [`crate::image::fill_rect_as_crop`] has always converted correctly for
/// the *shape* blipFill path. `Test_Examples/pptx/poi_ae.ac.uaeu.faculty_
/// nafaachbili_GeomLec1.pptx` slide1 is the background-path counterpart:
/// `<a:stretch><a:fillRect l="-18000" r="-18000"/></a:stretch>` over a
/// `p:bg` photo that real PowerPoint paints at 136% of the slide width,
/// centred. See `xenon_raster::render::bg_fill_rect_quad` for the measured
/// evidence and the pixel consequence of the old floor.
///
/// The ceiling is unchanged, and the floor is now its mirror image rather
/// than absent -- a bounded magnitude either way, so a garbled attribute
/// cannot demand an unboundedly large paint. Then, independently per axis,
/// a jointly degenerate pair -- `l + r >= 100_000` or `t + b >= 100_000`,
/// each individually in-range but together leaving zero or negative width/
/// height for the stretch destination rect -- resets *both* sides of
/// *that* axis back to `0` rather than clamping one side down to fit: a
/// falls-back-to-"no inset on this axis" rather than fabricating an
/// arbitrary nonzero split between `l`/`r` (or `t`/`b`) the authored XML
/// never actually specified. Two negative insets can never be jointly
/// degenerate (their sum is negative), so that guard is untouched by this
/// widening. The other axis, if it independently resolves fine, is left
/// alone -- a degenerate `t`/`b` pair does not also reset `l`/`r`.
fn parse_fill_rect_from_span(text: &str) -> BgFillRect {
    let Some(rect_start) = find_tag_start(text, "fillRect") else {
        return BgFillRect::ZERO;
    };
    let raw = |attr: &str| -> i32 {
        extract_own_attr(text, rect_start, attr)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0)
            .clamp(-100_000, 100_000)
    };
    let (mut l, mut r) = (raw("l"), raw("r"));
    if l + r >= 100_000 {
        l = 0;
        r = 0;
    }
    let (mut t, mut b) = (raw("t"), raw("b"));
    if t + b >= 100_000 {
        t = 0;
        b = 0;
    }
    BgFillRect {
        l_pct1000: l,
        t_pct1000: t,
        r_pct1000: r,
        b_pct1000: b,
    }
}

/// `node`'s first *direct* child (not a recursive descendant, unlike
/// [`find_first_by_local_name`]) whose local element name is `local`.
fn direct_child_by_local_name(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_tag(name) == local)
    })
}

/// A background's `p:bgRef`: the style-matrix index it points at (App G/
/// App K's `CT_StyleMatrixReference`, the exact same type shapes' own
/// `a:fillRef`/`a:lnRef` use) plus the color reference declared as its own
/// child -- `a:fillRef`'s background-category sibling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleBgRef {
    /// `p:bgRef@idx`. spec04.tex's own "1000-offset `bgFillStyleLst`
    /// convention": `1..=1000` addresses the shared `a:fillStyleLst`
    /// (the same list a shape's own `a:fillRef` indexes into); `>1000`
    /// addresses a dedicated `a:bgFillStyleLst`, at position `idx-1000`.
    pub idx: u32,
    /// The color `p:bgRef`'s own child declares.
    pub fill: FillRef,
}

/// Scan a shape-bearing part's raw XML for `p:cSld/p:bg/p:bgRef` (the
/// direct sibling of [`bg_solid_fill`]'s `p:bgPr`, never both present at
/// once per ECMA's `EG_BackgroundProperties` choice) and extract its
/// index + color reference -- [`shape_style_fill_ref`]'s background-level
/// counterpart, same "find the tag, read `@idx`, read its color child"
/// shape.
#[must_use]
pub fn bg_style_ref(tree: &RawTree) -> Option<StyleBgRef> {
    let csld = find_first_by_local_name(tree, tree.root_index(), b"cSld")?;
    let bg = find_first_by_local_name(tree, csld, b"bg")?;
    let text = std::str::from_utf8(tree.bytes(tree.node(bg).span)).ok()?;
    let bg_ref_start = find_tag_start(text, "bgRef")?;
    let idx: u32 = extract_own_attr(text, bg_ref_start, "idx").and_then(|s| s.parse().ok())?;
    let bg_ref_end = find_tag_close(text, bg_ref_start, "bgRef")?;
    let fill = color_ref_in(&text[bg_ref_start..bg_ref_end])?;
    Some(StyleBgRef { idx, fill })
}

/// [`fill_style_slot_phclr_ops`]'s background-category sibling: routes a
/// raw `p:bgRef@idx` through spec04.tex's own "1000-offset
/// `bgFillStyleLst` convention" before the shared idx-th-entry lookup --
/// `idx <= 1000` addresses `a:fillStyleLst` directly (the same list, same
/// 1-based position, a shape's own `a:fillRef` would use for that idx);
/// `idx > 1000` addresses `a:bgFillStyleLst` at position `idx - 1000`.
/// `None` for `idx == 0` (no fill) or a non-`phClr`-solid entry, same
/// present-but-unsupported posture as the shape-fill category.
#[must_use]
pub fn bg_style_slot_phclr_ops(theme_tree: &RawTree, idx: u32) -> Option<Vec<ColorTransformOp>> {
    let node = if idx > 1000 {
        find_bg_fill_style_phclr_node(theme_tree, idx - 1000)
    } else {
        find_fill_style_phclr_node(theme_tree, idx)
    }?;
    Some(color_transform_ops_from_children(theme_tree, node))
}

/// What a `p:bgRef`-addressed `a:gradFill` style-matrix entry turned out
/// to be ([`bg_style_slot_grad_fill`]), still unresolved: ECMA-376's
/// `CT_GradientFillProperties` carries an `EG_ShadeProperties` choice,
/// and the two branches need genuinely different device-space geometry
/// downstream (an axis angle vs. a center rectangle), so they cannot
/// collapse into one type -- the same split [`ResolvedGradient`] and
/// [`ResolvedPathGradient`] already keep on the resolved side, and
/// [`GradientFill`]/[`PathGradientFill`] on this unresolved one. This
/// enum only says *which of those two* an entry is, reusing both
/// existing types verbatim rather than introducing a third.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BgStyleSlotGradient {
    /// The entry authors `a:lin` -- [`GradientFill`]'s kind.
    Linear(GradientFill),
    /// The entry authors `a:path path="circle"` --
    /// [`PathGradientFill`]'s kind. `rect`/`shape` never reach here (see
    /// [`bg_style_slot_grad_fill`]).
    Path(PathGradientFill),
}

/// [`bg_style_slot_phclr_ops`]'s `gradFill`-kind sibling: the same
/// "1000-offset `bgFillStyleLst` convention" idx-routing (`idx <= 1000`
/// addresses the shared `a:fillStyleLst`; `idx > 1000` addresses
/// `a:bgFillStyleLst` at position `idx - 1000`), but for a `p:bgRef@idx`
/// whose resolved style-matrix entry is a **gradient** fill rather than
/// a solid or picture one. Returns that entry's own stops + shade
/// geometry, still unresolved: its `a:gs` colors are typically the
/// `<a:schemeClr val="phClr"/>` placeholder, which only the referencing
/// `p:bgRef`'s own color child can substitute
/// ([`resolve_bg_gradient_style_ref_full`], via
/// [`compose_style_ref_gradient_stops`]).
///
/// This is the gap this run closes. [`bg_style_slot_phclr_ops`] returns
/// `None` for exactly this entry kind (a `gradFill` is not a `solidFill`
/// -- see [`find_phclr_solid_node_in_list`]'s own doc comment), so
/// before this function existed [`resolve_bg_full`] found nothing at a
/// level authoring such a `p:bgRef` and the background silently fell
/// through to the next chain level, or to the terminal default. Confirmed
/// real fixtures, both with PowerPoint's own export to check against:
///
/// * `Test_Examples/pptx/poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx`
///   slides 2-3, whose `slideLayout4.xml` authors `<p:bg><p:bgRef
///   idx="1002"><a:schemeClr val="bg1"/></p:bgRef></p:bg>` against a theme
///   whose `a:bgFillStyleLst` position 2 is a three-stop `a:gradFill` with
///   `<a:path path="circle"><a:fillToRect l="65000" b="98000"/></a:path>`.
///   That layout also carries a dark `p:clrMapOvr`, so its body text
///   already resolved to white -- white text on a wrongly-white canvas,
///   i.e. those two slides rendered illegible.
/// * `Test_Examples/pptx/poi_themes.pptx` slide3 (the same `path="circle"`
///   shape; that slide's own authored title is literally "Radial Gradient
///   Fill On Slide Layout"), plus slides 4 and 6, whose slideMaster
///   authors `<p:bgRef idx="1002">` against a theme whose position-2
///   entry is an `a:lin` gradient.
///
/// `None` for `idx == 0` (ECMA's "no fill"), an out-of-range idx, an
/// entry of any other `EG_FillProperties` kind
/// ([`find_style_list_grad_node`] -- `solidFill` is
/// [`bg_style_slot_phclr_ops`]'s, `blipFill` is
/// [`bg_style_slot_blip_embed`]'s), an entry whose `a:gsLst` has fewer
/// than two parseable stops, or an `a:path` whose own `@path` is
/// `rect`/`shape` rather than `circle` -- the identical, already-disclosed
/// v1 narrowing [`shape_path_grad_fill`] applies to the per-shape case,
/// applied here for the same reason (neither has real device-space
/// geometry anywhere in this engine yet, and guessing a circle for them
/// would paint something confidently wrong rather than leaving an honest
/// gap).
#[must_use]
pub fn bg_style_slot_grad_fill(theme_tree: &RawTree, idx: u32) -> Option<BgStyleSlotGradient> {
    let node = if idx > 1000 {
        find_style_list_grad_node(theme_tree, b"bgFillStyleLst", idx - 1000)
    } else {
        find_style_list_grad_node(theme_tree, b"fillStyleLst", idx)
    }?;
    let text = std::str::from_utf8(theme_tree.bytes(theme_tree.node(node).span)).ok()?;
    let stops = parse_gs_lst(text)?;
    // `EG_ShadeProperties` is a choice: `a:path` first (its presence is
    // what makes this the non-`a:lin` branch), `a:lin` otherwise -- the
    // same order/precedence `shape_grad_fill` and `shape_path_grad_fill`
    // already split the per-shape case along.
    if let Some((path_kind, fill_to_rect)) = parse_path_and_fill_to_rect(text) {
        if path_kind != GradientPathKind::Circle {
            return None; // rect/shape: recognized, not yet given real geometry
        }
        return Some(BgStyleSlotGradient::Path(PathGradientFill {
            stops,
            path_kind,
            fill_to_rect,
            tile_rect: parse_tile_rect(text),
        }));
    }
    // No `a:path`: the `a:lin` branch, its own `@ang` defaulting to
    // ECMA's `0` ("3 o'clock") when absent. The stop list is the one
    // already parsed above -- `parse_gs_lst_and_lin` would re-scan it for
    // no gain, since only the axis differs between the two branches.
    let lin_start = find_tag_start(text, "lin")?;
    let angle_60000ths: i64 = extract_own_attr(text, lin_start, "ang")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Some(BgStyleSlotGradient::Linear(GradientFill {
        stops,
        angle_60000ths,
        scaled: lin_is_scaled(text),
    }))
}

/// [`bg_style_slot_phclr_ops`]'s `blipFill`-kind sibling: the same
/// "1000-offset `bgFillStyleLst` convention" idx-routing (`idx <= 1000`
/// addresses the shared `a:fillStyleLst`; `idx > 1000` addresses
/// `a:bgFillStyleLst` at position `idx - 1000`), but for a
/// `p:bgRef@idx` whose resolved style-matrix entry is a picture fill
/// rather than a solid one -- the gap this run closes:
/// [`bg_style_slot_phclr_ops`] returns `None` for exactly this entry
/// kind (a `blipFill` is not a `solidFill`, see
/// [`find_phclr_solid_node_in_list`]'s own doc comment), which is why a
/// real fixture whose master authors `<p:bgRef idx="1003"><a:schemeClr
/// val="bg2"/></p:bgRef>` against a theme whose `a:bgFillStyleLst`'s
/// third entry is `a:blipFill` (`Test_Examples/pptx/
/// lo_sd_tdf123684.pptx`'s own slideMaster1/theme1 pair) previously
/// resolved to nothing at every level and fell all the way through
/// [`resolve_slide_background`]'s own chain to the plain-white default.
///
/// Returns the entry's own `a:blip/@r:embed` relationship id, read
/// verbatim -- same "raw rel id, not yet resolved to bytes" posture
/// [`bg_blip_fill`] already has for the *direct* `p:bgPr/a:blipFill`
/// case. **Callers must resolve this id against the theme part's own
/// relationships file, never the slide/layout/master's** -- the
/// `a:blipFill` lives inside `a:theme/a:themeElements/a:fmtScheme/
/// a:bgFillStyleLst` (or `a:fillStyleLst`), a child of the theme part
/// itself, so its `r:embed` is authored relative to `<theme-part>.rels`
/// (confirmed against the motivating fixture's own `ppt/theme/
/// _rels/theme1.xml.rels`, which is exactly where its `rId1` resolves;
/// the slide/layout/master's own rels never carry it at all). See
/// [`crate::image::resolve_slide_background_image`]'s own doc comment
/// for where that theme-part-name plumbing threads through.
///
/// `None` for `idx == 0` (no fill) or a non-`blipFill` entry (a solid/
/// gradient/pattern style-list slot -- [`bg_style_slot_phclr_ops`]'s own
/// job, not this function's), same present-but-wrong-kind posture as
/// that sibling.
///
/// This function reads only the `r:embed` id; the same `a:blip`'s own
/// `a:duotone` recolor child is [`bg_style_slot_blip_duotone`]'s job (a
/// dedicated, independent sibling reader, the same one-reader-per-
/// parameter split [`bg_style_slot_blip_tile`]/
/// [`bg_style_slot_blip_fill_rect`] already have). Other `a:blip` effect
/// children (`a:alphaModFix`, `a:biLevel`, `a:clrChange`, `a:lum`, ...)
/// remain deliberately unread -- disclosed gaps, unchanged by this run.
#[must_use]
pub fn bg_style_slot_blip_embed(theme_tree: &RawTree, idx: u32) -> Option<String> {
    let node = if idx > 1000 {
        find_style_list_blip_node(theme_tree, b"bgFillStyleLst", idx - 1000)
    } else {
        find_style_list_blip_node(theme_tree, b"fillStyleLst", idx)
    }?;
    let text = std::str::from_utf8(theme_tree.bytes(theme_tree.node(node).span)).ok()?;
    let blip_start = find_tag_start(text, "blip")?;
    extract_own_attr(text, blip_start, "r:embed")
}

/// An `a:duotone` blip effect fully resolved to its own two endpoint
/// colors -- ECMA-376 §20.1.8.23. `a:duotone` maps the source image's
/// own *luminance* onto a two-color ramp: a pixel of luminance 0 (black)
/// paints [`ResolvedDuotone::color1`], a pixel of luminance 1 (white)
/// paints [`ResolvedDuotone::color2`], and every value between
/// interpolates linearly, per channel. It is a recolor of the whole
/// image, not a tint applied over it -- the source image's own hues are
/// discarded entirely, only its luminance survives.
///
/// Resolution happens here, at the theme layer, so the raster layer
/// receives two plain sRGB colors and never needs a color resolver of its
/// own -- the same "resolve in core, carry a typed value, apply at paint
/// time" split [`crate::theme::shape_blip_fill_grayscl`] ->
/// `xenon_raster::image::apply_grayscale` already established for
/// `a:grayscl`. `xenon_raster::image::apply_duotone` is the pixel half.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedDuotone {
    /// The `a:duotone`'s **first** color child, fully resolved -- the
    /// color a fully *black* source pixel (luminance 0) paints.
    pub color1: ResolvedColor,
    /// The `a:duotone`'s **second** color child, fully resolved -- the
    /// color a fully *white* source pixel (luminance 255) paints.
    pub color2: ResolvedColor,
}

/// [`bg_style_slot_blip_embed`]'s own `a:duotone` sibling: the same
/// resolved style-matrix `blipFill` entry's `a:blip/a:duotone` recolor
/// effect, both of its color children fully resolved against
/// `ref_color` (the `p:bgRef`'s own color child, the `phClr` substitution
/// source) via [`resolve_phclr_color_node`] -- the identical
/// `phClr`-substitution + transform-op composition
/// [`effect_style_slot_outer_shadow`] performs for the effect category,
/// literally the same function, not a parallel copy.
///
/// The motivating real fixture is `Test_Examples/pptx/
/// lo_sd_tdf123684.pptx`, whose `slideMaster1.xml` authors `<p:bgRef
/// idx="1003"><a:schemeClr val="bg2"/></p:bgRef>` against a theme whose
/// `a:bgFillStyleLst`'s third entry is the `a:blipFill` whose blip reads
/// (confirmed verbatim against that file's own `ppt/theme/theme1.xml`,
/// not assumed):
///
/// ```xml
/// <a:blip r:embed="rId1"><a:duotone>
///   <a:schemeClr val="phClr"><a:shade val="69000"/><a:hueMod val="108000"/>
///     <a:satMod val="164000"/><a:lumMod val="74000"/></a:schemeClr>
///   <a:schemeClr val="phClr"><a:tint val="96000"/><a:hueMod val="88000"/>
///     <a:satMod val="140000"/><a:lumMod val="132000"/></a:schemeClr>
/// </a:duotone></a:blip>
/// ```
///
/// Both children are `phClr`, so both substitute that `p:bgRef`'s own
/// `<a:schemeClr val="bg2"/>` -> `p:clrMap` `bg2="dk2"` -> theme1's own
/// `a:dk2` `<a:srgbClr val="1E5155"/>`, each then running its own
/// four-op chain. Before this run the raw, un-recolored JPEG painted
/// instead, which is why that slide differed from real PowerPoint on
/// essentially every pixel even though its geometry was already right.
///
/// `None` when `idx` addresses a non-`blipFill` entry, when that entry's
/// blip authors no `a:duotone` at all (the overwhelmingly common case --
/// paint the decoded image unrecolored, exactly as before), when the
/// `a:duotone` carries fewer than two resolvable `EG_ColorChoice`
/// children (schema requires exactly two; a malformed one is an honest
/// unresolved, never a half-applied recolor), or when either color fails
/// to resolve.
///
/// **Scope**: the style-matrix-indirected *background* path only. A
/// duotone on a direct `p:bgPr/a:blipFill`, on a shape's own
/// `a:blipFill`, or on a `p:pic`'s blip is not read here -- disclosed,
/// unchanged gaps (a direct, non-style-matrix site also has no `phClr`
/// substitution source at all, so it would need its own literal-color-only
/// contract rather than this function's).
#[must_use]
pub fn bg_style_slot_blip_duotone(
    theme_tree: &RawTree,
    idx: u32,
    ref_color: &FillRef,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedDuotone> {
    let node = if idx > 1000 {
        find_style_list_blip_node(theme_tree, b"bgFillStyleLst", idx - 1000)
    } else {
        find_style_list_blip_node(theme_tree, b"fillStyleLst", idx)
    }?;
    // `a:blip` is a direct child of `a:blipFill`, and `a:duotone` a
    // direct child of that -- direct-child lookups (not a recursive
    // descent) so a sibling fill mode's own nested colors can never be
    // mistaken for the duotone's.
    let blip = element_child_by_local_name(theme_tree, node, b"blip")?;
    let duotone = element_child_by_local_name(theme_tree, blip, b"duotone")?;
    let RawKind::Element { children, .. } = &theme_tree.node(duotone).kind else {
        return None;
    };
    let colors = color_choice_children(theme_tree, children);
    // Exactly two, in document order: first = luminance 0, second =
    // luminance 1. Fewer than two cannot be interpolated between.
    let (&n1, &n2) = (colors.first()?, colors.get(1)?);
    Some(ResolvedDuotone {
        color1: resolve_phclr_color_node(theme_tree, n1, ref_color, clr_map, scheme)?,
        color2: resolve_phclr_color_node(theme_tree, n2, ref_color, clr_map, scheme)?,
    })
}

/// [`bg_style_slot_blip_embed`]'s own `a:tile` sibling -- the same
/// resolved style-matrix `blipFill` entry's `EG_FillModeProperties`
/// repeat parameters, [`bg_blip_fill_tile`]'s style-matrix-indirection
/// counterpart ([`parse_tile_info_from_span`], the exact same parse both
/// share). `Some` only when that entry authors `a:tile`; `None` for
/// `a:stretch`/absent (ECMA's own stretch-to-fill default, matching this
/// crate's pre-existing unconditional full-canvas-stretch paint
/// unchanged -- the motivating fixture's own `a:bgFillStyleLst` entry
/// authors `<a:stretch/>`, so it takes this `None` path) or `idx`
/// addressing anything other than a `blipFill` entry. See
/// [`BgTileInfo`]'s own doc comment for the exact per-field defaulting
/// and the disclosed `algn`/`flip` scope this shares.
#[must_use]
pub fn bg_style_slot_blip_tile(theme_tree: &RawTree, idx: u32) -> Option<BgTileInfo> {
    let node = if idx > 1000 {
        find_style_list_blip_node(theme_tree, b"bgFillStyleLst", idx - 1000)
    } else {
        find_style_list_blip_node(theme_tree, b"fillStyleLst", idx)
    }?;
    let text = std::str::from_utf8(theme_tree.bytes(theme_tree.node(node).span)).ok()?;
    parse_tile_info_from_span(text)
}

/// [`bg_style_slot_blip_tile`]'s own `a:stretch/a:fillRect` sibling --
/// [`bg_blip_fill_fill_rect`]'s style-matrix-indirection counterpart
/// ([`parse_fill_rect_from_span`], the exact same parse both share, same
/// "one parse, two callers" shape [`bg_style_slot_blip_tile`] already has
/// relative to [`bg_blip_fill_tile`]). `None` only when `idx` addresses
/// anything other than a `blipFill` entry (no such entry to read a
/// fill-rect inset from at all); otherwise always `Some`, same
/// "`a:fillRect`'s own defaults make every absent-element case a
/// meaningful zero-inset value, not a missing one" posture
/// [`bg_blip_fill_fill_rect`]'s own doc comment already establishes.
#[must_use]
pub fn bg_style_slot_blip_fill_rect(theme_tree: &RawTree, idx: u32) -> Option<BgFillRect> {
    let node = if idx > 1000 {
        find_style_list_blip_node(theme_tree, b"bgFillStyleLst", idx - 1000)
    } else {
        find_style_list_blip_node(theme_tree, b"fillStyleLst", idx)
    }?;
    let text = std::str::from_utf8(theme_tree.bytes(theme_tree.node(node).span)).ok()?;
    Some(parse_fill_rect_from_span(text))
}

/// Fully resolve one background-bearing level's fill color: `p:bgPr`'s
/// direct color first ([`bg_solid_fill`], direct properties always win),
/// falling back to `p:bgRef`'s style-matrix indirection
/// ([`bg_style_ref`] + [`bg_style_slot_phclr_ops`]) the same composition
/// [`resolve_shape_fill_full`] uses for shapes -- the `bgRef`'s own
/// transform ops (substituting for `phClr`) composed with the style-list
/// entry's own ops on that `phClr` placeholder, applied second, as one
/// ordered chain. `theme_tree` is `None` when no theme resolves for this
/// deck at all, in which case only the direct-color path is tried (a
/// `bgRef` with no theme to look its index up in cannot resolve).
#[must_use]
pub fn resolve_bg_full(
    tree: &RawTree,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    if let Some(FillRef { base, transforms }) = bg_solid_fill(tree) {
        if let Some(rgb) = resolve_fill_color_ref(&base, clr_map, scheme) {
            return Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &transforms));
        }
    }
    let theme_tree = theme_tree?;
    let style_ref = bg_style_ref(tree)?;
    let entry_ops = bg_style_slot_phclr_ops(theme_tree, style_ref.idx)?;
    let rgb = resolve_fill_color_ref(&style_ref.fill.base, clr_map, scheme)?;
    let mut ops = style_ref.fill.transforms;
    ops.extend(entry_ops);
    Some(apply_color_transforms((rgb.r, rgb.g, rgb.b), &ops))
}

/// ECMA-376 `CT_Slide`/`CT_SlideLayout`'s own `@showMasterSp` attribute --
/// directly on the part's root element (`p:sld`/`p:sldLayout`), a sibling
/// of `p:cSld`, not nested under it the way `p:bg` is. Gates whether that
/// part's own slideMaster contributes its own non-placeholder background
/// shapes to the composited scene (`crate::render::
/// resolve_inherited_background_shapes`'s own doc comment has the
/// compositing this flag gates; note the slide's own attribute gates the
/// slideLayout tier too, while a layout's own attribute gates only the
/// master's shapes, never the layout's own) -- the "shape inheritance"
/// half of the
/// distinction [`resolve_slide_background`]'s own doc comment already
/// draws against the unconditional `p:bg` *color* chain below.
///
/// Absent, or present with any value other than the literal `"0"`, means
/// "show" (ECMA's own default) -- this function is total, same "never
/// fail closed on a malformed/absent attribute" posture as every other
/// attribute reader in this module (a malformed root element degrades to
/// `true`, never a panic, REL-REQ-5).
#[must_use]
pub fn show_master_sp(tree: &RawTree) -> bool {
    let RawKind::Element { attrs, .. } = &tree.node(tree.root_index()).kind else {
        return true;
    };
    let Some(attr) = attrs.iter().find(|a| a.name.as_slice() == b"showMasterSp") else {
        return true;
    };
    std::str::from_utf8(&attr.value_raw) != Ok("0")
}

/// SPEC-04's own normative background chain: "slide `p:bg` -> layout
/// `p:bg` -> master `p:bg` -> default (white)" -- the first level whose
/// [`resolve_bg_full`] resolves (direct `p:bgPr` color, or `p:bgRef`'s
/// style-matrix indirection) wins; `showMasterSp="0"` gates *shape*
/// inheritance only, not background inheritance, per that same spec line
/// -- this function has no `showMasterSp` awareness at all, which is the
/// correct behavior, not an oversight. Unlike every shape-level color
/// resolver, this one is total: it always returns a color (opaque white,
/// `Rgba8::WHITE`'s own RGB, when no level in the chain resolves),
/// matching the spec's own explicit default rather than leaving the
/// background unpainted.
///
/// **`p:clrMapOvr`**: `clr_map` here is the slideMaster's own `p:clrMap`
/// -- deliberately the *raw* master map, not the chained one
/// [`crate::render::resolve_slide_scene_with_theme`] hands every other
/// color category, because this function walks the three levels itself
/// and each level must resolve its own authored `p:bg` against its own
/// map: the slide against [`effective_clr_map_chained`]'s result (its own
/// override, else its layout's), the layout against its own override,
/// and the master against `clr_map` directly (`p:sldMaster` has no
/// `p:clrMapOvr` choice in ECMA-376 -- its `p:clrMap` *is* the map).
///
/// The terminal fallback is **not** unconditionally white: when no level
/// authors a `p:bg` at all ([`has_authored_bg`]) the spec's implicit
/// default applies, which is `bg1` through the slide's effective map --
/// still white under the ordinary identity mapping, black under a
/// `bg1="dk1"` override. Opaque white is kept only for the genuinely
/// different "authored but unresolvable" case.
#[must_use]
pub fn resolve_slide_background(
    slide_tree: &RawTree,
    layout_tree: Option<&RawTree>,
    master_tree: Option<&RawTree>,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> ResolvedColor {
    let clr_map_layout = effective_clr_map(layout_tree, clr_map);
    let clr_map_slide = effective_clr_map(Some(slide_tree), &clr_map_layout);
    let levels: [(Option<&RawTree>, &ClrMap); 3] = [
        (Some(slide_tree), &clr_map_slide),
        (layout_tree, &clr_map_layout),
        (master_tree, clr_map),
    ];
    // Exactly one level owns the background ([`bg_owner_level`]); a
    // deeper level's own `p:bg` is inert even when this chain could
    // resolve it and the owner's own fill kind is one it cannot.
    let owner = bg_owner_level(slide_tree, layout_tree, master_tree);
    let any_level_authors_bg = owner.is_some();
    for (i, (tree, level_map)) in levels.into_iter().enumerate() {
        let Some(tree) = tree else { continue };
        if owner != Some(i) {
            continue;
        }
        if let Some(color) = resolve_bg_full(tree, theme_tree, level_map, scheme) {
            return color;
        }
    }
    // Nothing in the chain authors a `p:bg` at all -- the spec's own
    // implicit default, `bg1` through the slide's effective color map
    // ([`has_authored_bg`]'s own doc comment for why this case is kept
    // apart from "authored but unresolvable"). With the ordinary identity
    // master map (`bg1="lt1"`, `lt1` = `window`/`FFFFFF`) this resolves to
    // the exact same opaque white as before, so it is invisible on every
    // deck without a real `bg`-slot color-map override.
    if !any_level_authors_bg {
        if let Some(rgb) = resolve_scheme_color_name("bg1", &clr_map_slide, scheme) {
            return ResolvedColor {
                r: rgb.r,
                g: rgb.g,
                b: rgb.b,
                a: 255,
            };
        }
    }
    ResolvedColor {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    }
}

/// [`resolve_bg_full`]'s own gradient-fill sibling for one background-
/// bearing level: a direct `p:bgPr/a:gradFill` ([`bg_grad_fill`]), each
/// stop's own color reference resolved through the identical two-step
/// [`resolve_shape_gradient_fill`] already uses for a shape's own direct
/// gradient ([`resolve_fill_color_ref`] then [`apply_color_transforms`]),
/// then sorted by `pos` the same stable-sort way. `None` when this level's
/// own `p:bgPr` has no direct `a:gradFill` at all ([`bg_grad_fill`]'s own
/// doc comment has the full list of reasons), or any stop's own color
/// reference fails to resolve (e.g. an unmapped `schemeClr` slot) --
/// [`resolve_slide_background_gradient`]'s own per-level building block,
/// the same relationship [`resolve_bg_full`] has to
/// [`resolve_slide_background`].
#[must_use]
fn resolve_bg_gradient_full(
    tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedGradient> {
    let grad = bg_grad_fill(tree)?;
    let mut stops: Vec<ResolvedGradientStop> = grad
        .stops
        .iter()
        .map(|s| {
            let rgb = resolve_fill_color_ref(&s.fill.base, clr_map, scheme)?;
            Some(ResolvedGradientStop {
                pos: s.pos,
                color: apply_color_transforms((rgb.r, rgb.g, rgb.b), &s.fill.transforms),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    stops.sort_by_key(|s| s.pos);
    Some(ResolvedGradient {
        stops,
        angle_60000ths: grad.angle_60000ths,
        scaled: grad.scaled,
        interpolation: gradient_interpolation_of(&grad.stops),
    })
}

/// [`resolve_bg_gradient_full`]'s `a:path` sibling: the identical
/// per-stop [`resolve_fill_color_ref`] + [`apply_color_transforms`]
/// resolution and `pos` sort, applied to one level's own direct
/// `p:bgPr/a:gradFill` when its shade geometry is `a:path`
/// ([`bg_path_grad_fill`]) instead of `a:lin`. `None` when that level
/// authors no such gradient, or when any stop's base color fails to
/// resolve -- same posture as its `a:lin` sibling.
#[must_use]
fn resolve_bg_path_gradient_full(
    tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedPathGradient> {
    let grad = bg_path_grad_fill(tree)?;
    let mut stops: Vec<ResolvedGradientStop> = grad
        .stops
        .iter()
        .map(|s| {
            let rgb = resolve_fill_color_ref(&s.fill.base, clr_map, scheme)?;
            Some(ResolvedGradientStop {
                pos: s.pos,
                color: apply_color_transforms((rgb.r, rgb.g, rgb.b), &s.fill.transforms),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    stops.sort_by_key(|s| s.pos);
    Some(ResolvedPathGradient {
        stops,
        path_kind: grad.path_kind,
        fill_to_rect: grad.fill_to_rect,
        tile_rect: grad.tile_rect,
        interpolation: path_gradient_interpolation_of(&grad.stops),
    })
}

/// One fully resolved slide background gradient, either shade-geometry
/// kind -- [`resolve_slide_background_gradient`]'s return type.
///
/// The two variants are mutually exclusive by construction:
/// `CT_GradientFillProperties`'s `EG_ShadeProperties` is an XML *choice*,
/// so one `a:gradFill` is `a:lin`-shaped or `a:path`-shaped, never both,
/// and the chain below returns whichever kind the one winning level
/// authored. Modelling that as a single `Option<enum>` (rather than two
/// independent `Option` fields, or two independently-walked chains) is
/// what keeps it impossible for a slide to end up painting a linear
/// background gradient resolved at one level *and* a path one resolved
/// at another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedBgGradient {
    /// `a:lin` -- [`ResolvedGradient`]'s kind, the pre-existing one.
    Linear(ResolvedGradient),
    /// `a:path` of any shade geometry -- [`ResolvedPathGradient`]'s kind.
    /// Unlike the per-shape case (see [`shape_path_grad_fill`]), a
    /// background is not narrowed to `circle`: its outline is always the
    /// slide's own rectangle, which `rect`/`shape` geometry is measured
    /// against (`xenon_raster`'s own `rect_path_gradient_tile`).
    Path(ResolvedPathGradient),
}

/// [`resolve_bg_gradient_full`]'s `p:bgRef` sibling for one background-
/// bearing level: this level's own `p:bg/p:bgRef` ([`bg_style_ref`])
/// resolved through the style matrix to a gradient entry
/// ([`bg_style_slot_grad_fill`]), with that `p:bgRef`'s own color child
/// substituted for each stop's `phClr` placeholder and the two transform
/// chains composed -- ref ops first, then the entry's own ops on top
/// ([`compose_style_ref_gradient_stops`]). This is exactly the
/// composition [`resolve_bg_full`] already performs for the *solid* case
/// (`bg_style_ref` + [`bg_style_slot_phclr_ops`], one
/// [`apply_color_transforms`] call over the concatenated chain), applied
/// per gradient stop instead of to one color.
///
/// `None` when this level authors no `p:bgRef` at all (a direct
/// `p:bgPr` -- [`resolve_bg_gradient_full`]'s own kind, tried first by
/// the chain below), when its idx addresses a non-`gradFill` entry or one
/// this engine does not give geometry to ([`bg_style_slot_grad_fill`]'s
/// own doc comment lists every case), or when any stop's base color fails
/// to resolve.
#[must_use]
fn resolve_bg_gradient_style_ref_full(
    tree: &RawTree,
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedBgGradient> {
    let style_ref = bg_style_ref(tree)?;
    match bg_style_slot_grad_fill(theme_tree, style_ref.idx)? {
        BgStyleSlotGradient::Linear(grad) => {
            let stops =
                compose_style_ref_gradient_stops(&grad.stops, &style_ref.fill, clr_map, scheme)?;
            Some(ResolvedBgGradient::Linear(ResolvedGradient {
                stops,
                angle_60000ths: grad.angle_60000ths,
                scaled: grad.scaled,
                interpolation: gradient_interpolation_of(&grad.stops),
            }))
        }
        BgStyleSlotGradient::Path(grad) => {
            let stops =
                compose_style_ref_gradient_stops(&grad.stops, &style_ref.fill, clr_map, scheme)?;
            Some(ResolvedBgGradient::Path(ResolvedPathGradient {
                stops,
                path_kind: grad.path_kind,
                fill_to_rect: grad.fill_to_rect,
                tile_rect: grad.tile_rect,
                interpolation: path_gradient_interpolation_of(&grad.stops),
            }))
        }
    }
}

/// [`resolve_slide_background`]'s own `EG_FillProperties` sibling for the
/// gradient-fill choice -- mirrors [`crate::image::
/// resolve_slide_background_image`]'s own "dedicated, independent sibling
/// chain" precedent for `a:blipFill` (that function's own doc comment),
/// applied here to `a:gradFill` instead of a picture fill. Walks the
/// identical slide -> layout -> master three levels, in the same order,
/// each against its own [`effective_clr_map`] the same `p:clrMapOvr`-aware
/// way [`resolve_slide_background`] already does -- the first level whose
/// own `p:bg` resolves to a gradient wins, and within a level a **direct**
/// `p:bgPr/a:gradFill` ([`resolve_bg_gradient_full`]) is tried before the
/// `p:bgRef` style-matrix indirection
/// ([`resolve_bg_gradient_style_ref_full`]), ECMA's own "direct properties
/// win over style references" precedence (the two are in fact mutually
/// exclusive per `EG_BackgroundProperties`' choice, so the order is
/// belt-and-braces, matching [`resolve_bg_full`]'s own).
///
/// Returns a [`ResolvedBgGradient`], not a bare [`ResolvedGradient`]:
/// `a:lin` and `a:path path="circle"` need different device-space
/// geometry downstream, and one chain walk returning one enum is what
/// keeps the two kinds from ever both resolving at different levels of
/// the same slide (see that type's own doc comment).
///
/// **Independent of, not integrated with, [`resolve_slide_background`]'s
/// own solid-color chain** -- same disclosed-gap posture
/// [`crate::image::resolve_slide_background_image`]'s own doc comment
/// already states for its own relationship to that same solid-color
/// chain: a slide whose own `p:bg` is a `gradFill` (so the solid-color
/// chain finds nothing at the slide level -- `bg_solid_fill`/`bg_style_ref`
/// both `None` -- and falls through to a layout's/master's own solid
/// color) can therefore end up with *both* a resolved gradient here *and*
/// a resolved, deeper-level solid color from that other chain at the same
/// time; the caller (`crate::render::resolve_slide_scene_with_theme`)
/// applies a fixed priority (background image, when present, painted
/// last/topmost; this gradient next; the total-with-defaults flat color
/// underneath everything -- never more than one of the three *replacing*
/// the others at this level, matching how `background_image` already
/// layers over `background`) rather than this function itself trying to
/// out-rank a shallower level's own solid `p:bg`. Making a real, present
/// `p:bg` at any fill kind fully block a deeper level's inheritance the
/// way ECMA-376 actually specifies (regardless of whether *this*
/// codebase's resolver recognizes that particular fill kind) is that same
/// pre-existing, separate, disclosed gap -- not a new one this function
/// introduces.
///
/// **`p:bgRef` style-matrix indirection** (`theme_tree`, added in the
/// bgRef-gradient-slot run) resolves through
/// [`resolve_bg_gradient_style_ref_full`] -- see
/// [`bg_style_slot_grad_fill`]'s own doc comment for the real fixtures
/// that motivated it and the exact entry kinds still left unresolved. A
/// `None` `theme_tree` (no theme part, or an unreadable one) degrades to
/// the direct-`p:bgPr` behavior this function had before, never a
/// failure -- the same graceful-degrade posture
/// [`resolve_slide_background`] already takes for its own `theme_tree`.
///
/// **Still out of scope, deliberately**: a *direct*
/// `p:bgPr/a:gradFill` that authors `a:path` rather than `a:lin`
/// ([`bg_grad_fill`] returns `None` for it, unchanged). The style-matrix
/// half is what real files in this corpus actually exercise -- a
/// from-scratch scan of all 235 `Test_Examples/pptx` decks, following
/// each slide's own rels chain to its layout/master/theme (676
/// slide-level background resolutions), found exactly one deck authoring
/// a direct `a:path` background gradient, `lo_sd_tdf114848.pptx` slide5,
/// and its `@path` is `"shape"` -- which this engine gives no geometry to
/// at any site (see [`shape_path_grad_fill`]). Wiring the direct-`a:path`
/// parse would therefore change zero pixels today; left for the run that
/// has a fixture to prove it against.
///
/// Real-file motivation for the direct half: `Test_Examples/pptx/poi_45541_Footer.pptx`'s
/// slideMaster1 authors exactly `<p:bg><p:bgPr><a:gradFill><a:gsLst>
/// <a:gs pos="0"><a:schemeClr val="bg1"/></a:gs><a:gs pos="100000">
/// <a:schemeClr val="bg1"><a:gamma/><a:shade val="46275"/><a:invGamma/>
/// </a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="1"/>
/// </a:gradFill>...</p:bgPr></p:bg>` (confirmed against the real part;
/// `p:clrMap bg1="dk2"` and `theme1.xml`'s `dk2` is `srgbClr
/// val="0066CC"`), with neither slide1 nor slideLayout2 authoring a
/// `p:bg` of their own -- before this function existed, `resolve_slide_
/// background`'s own solid-color-only chain found nothing recognizable
/// at any of the three levels (a gradient is invisible to it by design)
/// and fell through to its own hardcoded opaque-white default, painting
/// the entire canvas flat white instead of the top-to-bottom blue
/// gradient real PowerPoint renders. `poi_45541_Header.pptx` and
/// `poi_45545_Comment.pptx` share the identical master-level gradient
/// (same sibling-export family).
#[must_use]
pub fn resolve_slide_background_gradient(
    slide_tree: &RawTree,
    layout_tree: Option<&RawTree>,
    master_tree: Option<&RawTree>,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedBgGradient> {
    let clr_map_slide = effective_clr_map(Some(slide_tree), clr_map);
    let clr_map_layout = effective_clr_map(layout_tree, clr_map);
    let clr_map_slide = effective_clr_map(Some(slide_tree), &clr_map_layout);
    let levels: [(Option<&RawTree>, &ClrMap); 3] = [
        (Some(slide_tree), &clr_map_slide),
        (layout_tree, &clr_map_layout),
        (master_tree, clr_map),
    ];
    // Same single-owner gate the solid chain above applies -- this is
    // the half that actually mis-painted `poi_themes.pptx` slide7, by
    // reaching past the slide's own solid `p:bg` to the master's
    // gradient `p:bgRef` ([`bg_owner_level`]'s own doc comment).
    let owner = bg_owner_level(slide_tree, layout_tree, master_tree);
    for (i, (tree, level_map)) in levels.into_iter().enumerate() {
        let Some(tree) = tree else { continue };
        if owner != Some(i) {
            continue;
        }
        if let Some(grad) = resolve_bg_gradient_full(tree, level_map, scheme) {
            return Some(ResolvedBgGradient::Linear(grad));
        }
        // `resolve_bg_gradient_full`'s own `a:path` sibling, tried at the
        // same level and before the `p:bgRef` tier below: the two read
        // the same direct `p:bgPr/a:gradFill` and are mutually exclusive
        // by `EG_ShadeProperties`' own choice, so the order between them
        // is belt-and-braces rather than a precedence rule.
        if let Some(grad) = resolve_bg_path_gradient_full(tree, level_map, scheme) {
            return Some(ResolvedBgGradient::Path(grad));
        }
        if let Some(theme_tree) = theme_tree {
            if let Some(grad) =
                resolve_bg_gradient_style_ref_full(tree, theme_tree, level_map, scheme)
            {
                return Some(grad);
            }
        }
    }
    None
}

/// Like [`resolve_slide_strokes`], but with line/stroke color
/// **inheritance** through the placeholder chain â€” the exact `resolve_
/// slide_fills_with_chain` sibling for the line/stroke category
/// (SPEC-04 LR-A1 step 3, LR-REQ-20's fill/line/effect property category):
/// a shape with a `p:ph` link and no line color of its own (neither a
/// direct `p:spPr/a:ln/a:solidFill` nor a resolvable `p:style/a:lnRef`,
/// [`resolve_shape_line_color_full`]) looks up the matching layout, then
/// master, placeholder shape
/// ([`xenon_layout::placeholder::resolve_placeholder_property`], the
/// identical LR-REQ-23 matching/level-walk both the geometry and fill
/// categories already use) and resolves *that* placeholder's own line
/// color instead. [`resolve_slide_strokes`] (no chain) is kept unchanged
/// alongside it, same coexistence as `resolve_slide_fills`/`resolve_slide_
/// fills_with_chain`.
///
/// **Scope note, identical to the fill category's own**: a shape's `p:ph`
/// link is matched only against `layout_tree`/`master_tree`'s top-level
/// shapes (placeholders are never nested inside a `p:grpSp`), regardless
/// of how deeply the querying shape is itself nested inside slide-side
/// groups.
///
/// **Graceful degrade**: `theme_tree` is `Option<&RawTree>`, mirroring
/// [`resolve_shape_line_color_full`]'s own -- a missing/unresolvable theme
/// still lets a shape's own direct `a:ln/a:solidFill` (and the implicit-
/// line-color default) resolve, same posture [`resolve_slide_background`]
/// already established for this function's `background` sibling.
#[must_use]
pub fn resolve_slide_strokes_with_chain(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_tree: Option<&ShapeTree>,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedColor)> {
    let mut out = Vec::new();
    collect_strokes_with_chain(
        &tree.shapes,
        layout_tree,
        master_tree,
        theme_tree,
        clr_map,
        scheme,
        &mut out,
    );
    out
}

fn collect_strokes_with_chain(
    nodes: &[ShapeNode],
    layout_tree: Option<&ShapeTree>,
    master_tree: Option<&ShapeTree>,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedColor)>,
) {
    let empty_bag = UnknownBag::new();
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                let own = s.sp_pr.as_ref().and_then(|sp_pr| {
                    resolve_shape_line_color_full(
                        &s.unknown,
                        &sp_pr.unknown,
                        theme_tree,
                        clr_map,
                        scheme,
                    )
                });
                // FIX-PLAN-001 \S2.3: `shape_has_any_real_line`, not
                // `shape_ln_has_any_direct_fill` -- the latter returns
                // `false` for a real `a:ln` with only `@w`/`a:prstDash`
                // and no fill-choice child, which would incorrectly let
                // such a shape fall through to placeholder-chain
                // inheritance below even though it has a real line of
                // its own. A shape's own real line (colorless or not)
                // already fully determines its line -- same "direct
                // properties win" precedence
                // `collect_fills_with_chain`/`collect_gradient_fills_
                // with_chain` already established one category over,
                // now correctly scoped to "a real line exists", not
                // "a real line exists AND resolves a fill this engine
                // understands".
                let has_own_real_line = s
                    .sp_pr
                    .as_ref()
                    .is_some_and(|sp_pr| shape_has_any_real_line(&s.unknown, &sp_pr.unknown));
                // FIX-PLAN-001 \S2.4: an explicit a:noFill is itself a
                // real "no line" declaration -- it must not get the
                // implicit-default fallback below (that fallback is only
                // for "a real line exists but resolves no color", not
                // "a real line explicitly says there is none").
                let own_is_explicit_nofill = s
                    .sp_pr
                    .as_ref()
                    .is_some_and(|sp_pr| shape_ln_is_explicit_nofill(&sp_pr.unknown));
                // A line whose fill is fully transparent is the same
                // "the document says this line is not visible"
                // declaration as an explicit `a:noFill`, and must
                // likewise not receive the implicit opaque-black
                // fallback -- see `shape_ln_is_fully_transparent`.
                let own_is_fully_transparent = s.sp_pr.as_ref().is_some_and(|sp_pr| {
                    shape_ln_is_fully_transparent(&sp_pr.unknown, clr_map, scheme)
                });
                // **The implicit color is for a line whose color the
                // document STATES and this engine cannot read -- not for
                // one that states no color at all.** An `a:ln` carrying
                // only geometry (`@w`, a join, a cap, a dash) and no
                // `EG_LineFillProperties` child says nothing about
                // color, so it defers to the style/placeholder chain and
                // paints nothing when that yields nothing, exactly as a
                // bare `<a:ln/>` already does.
                //
                // **Measured.** `Test_Examples/pptx/
                // lo_sd_slide-sections.pptx`'s master draws its
                // "www.presentationgo.com" watermark and its corner logo
                // as `a:custGeom` letterforms, each with a direct
                // `a:solidFill` and `<a:ln w="12700"><a:miter
                // lim="400000"/></a:ln>` -- a real line, no fill child,
                // no `p:style`. PowerPoint paints those letters solid;
                // this engine outlined every one in implicit black,
                // which at watermark stroke widths left them hollow. In
                // the `ww` of `www.` the export has 6.1% of its pixels
                // at the authored `D3D3D3` and no dark pixel at all,
                // against 2.1% and a full black ramp here.
                let own_line_states_a_color = s
                    .sp_pr
                    .as_ref()
                    .is_some_and(|sp_pr| shape_ln_has_any_direct_fill(&sp_pr.unknown))
                    || style_line_ref_names_a_line(&s.unknown);
                let inherited = own
                    .or_else(|| {
                        (has_own_real_line
                            && own_line_states_a_color
                            && !own_is_explicit_nofill
                            && !own_is_fully_transparent)
                            .then_some(IMPLICIT_LINE_COLOR)
                    })
                    .or_else(|| {
                        if has_own_real_line {
                            return None;
                        }
                        let ph = s.ph.as_ref()?;
                        xenon_layout::placeholder::resolve_placeholder_property(
                            ph,
                            layout_tree,
                            master_tree,
                            |candidate| {
                                let sp_pr_bag =
                                    candidate.sp_pr.as_ref().map_or(&empty_bag, |p| &p.unknown);
                                resolve_shape_line_color_full(
                                    &candidate.unknown,
                                    sp_pr_bag,
                                    theme_tree,
                                    clr_map,
                                    scheme,
                                )
                            },
                        )
                        .map(|(rgb, _level)| rgb)
                    });
                if let Some(rgb) = inherited {
                    out.push((s.id, rgb));
                }
            }
            // See resolve_slide_strokes's own doc comment for why
            // Picture is included in this category (unlike fill) --
            // identical own-then-inherited resolution shape as
            // Shape/Connector just above, `p.ph` reused the same way
            // `Picture::ph`'s own doc comment says it exists for.
            ShapeNode::Picture(p) => {
                let own = p.sp_pr.as_ref().and_then(|sp_pr| {
                    resolve_shape_line_color_full(
                        &p.unknown,
                        &sp_pr.unknown,
                        theme_tree,
                        clr_map,
                        scheme,
                    )
                });
                // See the Shape/Connector arm above for why this is
                // `shape_has_any_real_line`, not `shape_ln_has_any_
                // direct_fill`, and for `own_is_explicit_nofill`
                // (FIX-PLAN-001 \S2.3/\S2.4).
                let has_own_real_line = p
                    .sp_pr
                    .as_ref()
                    .is_some_and(|sp_pr| shape_has_any_real_line(&p.unknown, &sp_pr.unknown));
                let own_is_explicit_nofill = p
                    .sp_pr
                    .as_ref()
                    .is_some_and(|sp_pr| shape_ln_is_explicit_nofill(&sp_pr.unknown));
                // Same fully-transparent-line suppression as the
                // Shape/Connector arm above.
                let own_is_fully_transparent = p.sp_pr.as_ref().is_some_and(|sp_pr| {
                    shape_ln_is_fully_transparent(&sp_pr.unknown, clr_map, scheme)
                });
                // **The implicit color is for a line whose color the
                // document STATES and this engine cannot read -- not for
                // one that states no color at all.** An `a:ln` carrying
                // only geometry (`@w`, a join, a cap, a dash) and no
                // `EG_LineFillProperties` child says nothing about
                // color, so it defers to the style/placeholder chain and
                // paints nothing when that yields nothing, exactly as a
                // bare `<a:ln/>` already does.
                //
                // **Measured.** `Test_Examples/pptx/
                // lo_sd_slide-sections.pptx`'s master draws its
                // "www.presentationgo.com" watermark and its corner logo
                // as `a:custGeom` letterforms, each with a direct
                // `a:solidFill` and `<a:ln w="12700"><a:miter
                // lim="400000"/></a:ln>` -- a real line, no fill child,
                // no `p:style`. PowerPoint paints those letters solid;
                // this engine outlined every one in implicit black,
                // which at watermark stroke widths left them hollow. In
                // the `ww` of `www.` the export has 6.1% of its pixels
                // at the authored `D3D3D3` and no dark pixel at all,
                // against 2.1% and a full black ramp here.
                //
                // Same rule for a picture's own line.
                let own_line_states_a_color = p
                    .sp_pr
                    .as_ref()
                    .is_some_and(|sp_pr| shape_ln_has_any_direct_fill(&sp_pr.unknown))
                    || style_line_ref_names_a_line(&p.unknown);
                let inherited = own
                    .or_else(|| {
                        (has_own_real_line
                            && own_line_states_a_color
                            && !own_is_explicit_nofill
                            && !own_is_fully_transparent)
                            .then_some(IMPLICIT_LINE_COLOR)
                    })
                    .or_else(|| {
                        if has_own_real_line {
                            return None;
                        }
                        let ph = p.ph.as_ref()?;
                        xenon_layout::placeholder::resolve_placeholder_property(
                            ph,
                            layout_tree,
                            master_tree,
                            |candidate| {
                                let sp_pr_bag =
                                    candidate.sp_pr.as_ref().map_or(&empty_bag, |p| &p.unknown);
                                resolve_shape_line_color_full(
                                    &candidate.unknown,
                                    sp_pr_bag,
                                    theme_tree,
                                    clr_map,
                                    scheme,
                                )
                            },
                        )
                        .map(|(rgb, _level)| rgb)
                    });
                if let Some(rgb) = inherited {
                    out.push((p.id, rgb));
                }
            }
            ShapeNode::Group(g) => collect_strokes_with_chain(
                &g.children,
                layout_tree,
                master_tree,
                theme_tree,
                clr_map,
                scheme,
                out,
            ),
            ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// Every shape's (id, resolved fill) pair in `tree` that resolves to a
/// color, own `a:solidFill` first then `p:style/a:fillRef`
/// ([`resolve_shape_fill_full`]) â€” descends into groups (their own fill,
/// if any, is themselves resolved the same way; nested shapes are not
/// tinted by an ancestor group's fill, ECMA has no such inheritance).
#[must_use]
pub fn resolve_slide_fills(
    tree: &ShapeTree,
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedColor)> {
    let mut out = Vec::new();
    collect_fills(&tree.shapes, theme_tree, clr_map, scheme, None, &mut out);
    out
}

/// `parent_group_fill` is the immediate enclosing [`ShapeNode::Group`]'s
/// own resolved direct solid fill, if any — threaded down one level at a
/// time so a child with a direct `<a:grpFill/>` ([`shape_has_direct_
/// grp_fill`]) can use it (SPEC-01's own `FillRef::Group` variant). A
/// deliberately narrow first slice: only the *immediate* parent group's
/// own *direct solid* fill counts — a group whose own fill comes from a
/// style-ref, or is itself `a:grpFill` (recursing further up nested
/// groups), or is a gradient, resolves no group fill here (`None`), the
/// same "not yet, honestly absent" posture every other narrow slice in
/// this module takes rather than fabricating a deeper chase.
fn collect_fills(
    nodes: &[ShapeNode],
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    parent_group_fill: Option<&ResolvedColor>,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedColor)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(rgb) = resolve_shape_fill_full(
                        &s.unknown,
                        &sp_pr.unknown,
                        Some(theme_tree),
                        clr_map,
                        scheme,
                        parent_group_fill,
                    ) {
                        out.push((s.id, rgb));
                    }
                }
            }
            ShapeNode::Group(g) => {
                let own_fill = g
                    .grp_sp_pr
                    .as_ref()
                    .and_then(|pr| resolve_shape_fill(&pr.unknown, clr_map, scheme));
                collect_fills(
                    &g.children,
                    theme_tree,
                    clr_map,
                    scheme,
                    own_fill.as_ref(),
                    out,
                );
            }
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

// --------------------------------------------------------------- gradient fill
// (`a:gradFill`, `a:solidFill`'s `EG_FillProperties` choice-group sibling
// -- linear (`a:lin`) gradients only, direct properties only; see
// [`shape_grad_fill`]'s own doc comment for the exact, deliberately
// narrow scope this slice covers).

/// One `a:gs` gradient stop, unresolved: `@pos` (`ST_Percentage`,
/// Pct1000, `0..=100000` in a conformant document) plus the color
/// reference (base + transform chain) its own color child declares --
/// [`color_ref_in`]'s exact grammar, same as every other color-bearing
/// element this module reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradientStop {
    /// `a:gs@pos`.
    pub pos: u32,
    /// The color `a:gs`'s own child declares.
    pub fill: FillRef,
}

/// A shape's own `p:spPr/a:gradFill`, unresolved: its stop list (document
/// order, not yet sorted -- [`resolve_shape_gradient_fill`] sorts once,
/// after resolution, per spec05.tex's own "ties: document order" rule)
/// plus `a:lin@ang` (spec05.tex's own gradient worked example: "ang in
/// 60000ths clockwise from 3 o'clock").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradientFill {
    /// `a:gsLst/a:gs*`, at least two (fewer is `None` -- see
    /// [`shape_grad_fill`]).
    pub stops: Vec<GradientStop>,
    /// `a:lin@ang`, defaulting to `0` (ECMA's own default, "3 o'clock",
    /// i.e. left-to-right) when `a:lin` is present with no `ang` of its
    /// own.
    pub angle_60000ths: i64,
    /// `a:lin@scaled`: the angle is that of a SQUARE stretched to the shape's box ([`lin_is_scaled`]). `false` when the attribute is absent.
    pub scaled: bool,
}

/// Scan a shape's `p:spPr` [`UnknownBag`] for its `a:gradFill` child and
/// extract its stop list + linear axis angle, direct properties only (no
/// `p:style/a:fillRef` pointing at a gradient style-list slot yet, same
/// incremental order every other fill/line/background category in this
/// module has followed: base color/geometry first, style-ref later).
///
/// **Scope, deliberately narrow** (spec05.tex's own gradient section
/// covers only `a:lin` in any depth; App K's `EG_ShadeProperties` choice
/// also allows `a:path` -- radial/rectangular/shape-following gradients,
/// each needing genuinely different device-space geometry than a linear
/// axis, not just a different formula -- deferred): `None` when there is
/// no `a:gradFill` at all, its `a:gsLst` has fewer than two parseable
/// stops (a gradient needs at least two colors to interpolate between;
/// spec05.tex's own edge-case table separately states "gradient with 1
/// stop -> solid fill of that stop", a real but rare authoring pattern
/// this slice does not special-case), or it uses `a:path` instead of
/// `a:lin`.
#[must_use]
pub fn shape_grad_fill(sp_pr_bag: &UnknownBag) -> Option<GradientFill> {
    let grad_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"gradFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(grad_bytes).ok()?;
    let (stops, angle_60000ths) = parse_gs_lst_and_lin(text)?;
    Some(GradientFill {
        stops,
        angle_60000ths,
        scaled: lin_is_scaled(text),
    })
}

/// Shared by [`shape_grad_fill`] (a shape's own `p:spPr/a:gradFill` span)
/// and [`grad_style_entry_stops_and_angle`] (a theme `a:fillStyleLst`
/// entry's own span) -- both are `<a:gradFill>...<a:gsLst>...</a:gsLst>
/// <a:lin ang="..."/>...</a:gradFill>`-shaped, so the "walk every `a:gs`
/// child, then find `a:lin@ang`" scan is identical either way; only
/// *where* the source span comes from differs. `None` under the same
/// conditions [`shape_grad_fill`]'s own doc comment states (fewer than
/// two parseable stops, or `a:path` instead of `a:lin`).
/// Walk `text`'s own `a:gsLst` child (any `<a:gradFill>...</a:gradFill>`-
/// shaped span, whichever shade-path sibling follows it) and collect
/// every parseable `a:gs` stop, in document order, unsorted -- shared by
/// [`parse_gs_lst_and_lin`] (the `a:lin` axis) and [`shape_path_grad_fill`]
/// (the `a:path` axis, below): `a:gsLst`'s own grammar is identical either
/// way, only what follows it differs. `None` when there is no `a:gsLst`
/// at all, or fewer than two stops parse (a gradient needs at least two
/// colors to interpolate between -- see [`shape_grad_fill`]'s own doc
/// comment for the "1 stop -> solid fill" edge case this module does not
/// special-case).
fn parse_gs_lst(text: &str) -> Option<Vec<GradientStop>> {
    let gs_lst_start = find_tag_start(text, "gsLst")?;
    let gs_lst_end = find_tag_close(text, gs_lst_start, "gsLst")?;
    let mut rest = &text[gs_lst_start..gs_lst_end];
    let mut stops = Vec::new();
    while let Some(gs_start) = find_tag_start(rest, "gs") {
        let Some(pos) = extract_own_attr(rest, gs_start, "pos").and_then(|s| s.parse().ok()) else {
            break;
        };
        let Some(gs_end) = find_tag_close(rest, gs_start, "gs") else {
            break;
        };
        if let Some(fill) = color_ref_in(&rest[gs_start..gs_end]) {
            stops.push(GradientStop { pos, fill });
        }
        rest = &rest[gs_end..];
    }
    if stops.len() < 2 {
        return None;
    }
    Some(stops)
}

fn parse_gs_lst_and_lin(text: &str) -> Option<(Vec<GradientStop>, i64)> {
    let stops = parse_gs_lst(text)?;
    let lin_start = find_tag_start(text, "lin")?; // a:path: shape_path_grad_fill's own kind, not this function's
    let angle_60000ths: i64 = extract_own_attr(text, lin_start, "ang")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Some((stops, angle_60000ths))
}

/// `a:lin@scaled` of the `a:gradFill` span `text`: whether the gradient's angle scales with the shape.
///
/// **What PowerPoint does with it, measured** (`tools/ppt-calibration/gen_gradient_law_decks.py`'s `gradang.pptx`, `report_gradient_angle.py`: one straight ramp at
/// eleven angles in boxes of 4:3, 2:3 and 3:1): with `scaled="1"` the gradient is the one a SQUARE would have, stretched to the box -- its bands run along
/// `(-w sin a, h cos a)`, so a 45 degree gradient's bands follow the box's own diagonal and its axis points `atan2(w sin a, h cos a)`: 53.13 degrees in a 280 x 210
/// box, 71.57 in a 420 x 140 one, 33.69 in a 200 x 300 one, each measured to 0.03 of a degree. (ECMA-376's own wording, the vector `(w cos a, h sin a)`, is the
/// opposite stretch and is 16 to 53 degrees away from what PowerPoint paints.) With `scaled="0"`, and with no `scaled` attribute at all, the axis is the authored
/// angle whatever the box. Either way the ramp runs exactly from one extreme corner of the box to the other along the axis.
fn lin_is_scaled(text: &str) -> bool {
    find_tag_start(text, "lin")
        .and_then(|lin_start| extract_own_attr(text, lin_start, "scaled"))
        .is_some_and(|v| v == "1" || v == "true")
}

/// One [`grad_fill_span_mean_color`] integration step: accumulate the
/// trapezoid `width` Pct1000 units wide spanning `lo`..`hi` into that
/// function's own doubled numerator/denominator pair. Split out as a free
/// function rather than a closure so the accumulators stay plain locals
/// there (no borrow held across the three call sites).
fn accumulate_gradient_segment(
    width: u32,
    lo: ResolvedColor,
    hi: ResolvedColor,
    num: &mut [i128; 4],
    den: &mut i128,
) {
    let chan = |c: ResolvedColor| {
        [
            i128::from(c.r),
            i128::from(c.g),
            i128::from(c.b),
            i128::from(c.a),
        ]
    };
    let w = i128::from(width);
    let (a, b) = (chan(lo), chan(hi));
    for k in 0..4 {
        num[k] += w * (a[k] + b[k]);
    }
    *den += 2 * w;
}

/// The single flat color that stands in for a gradient this engine cannot
/// paint *as* a gradient: the mean color along the gradient's own axis,
/// read off an already-isolated `<a:gradFill>...</a:gradFill>` span via
/// [`parse_gs_lst`] -- the same `a:gs` grammar, and the same two-stop
/// minimum, every other gradient reader in this module uses. Neither
/// `a:lin` nor `a:path` is consulted: an axis *direction* cannot change an
/// axis *mean*, which is exactly why this works for the `a:path` gradients
/// [`parse_gs_lst_and_lin`] itself rejects.
///
/// Each stop resolves through [`resolve_fill_color_ref`] +
/// [`apply_color_transforms`], exactly as [`resolve_gradient_fill`] does.
/// The stops are then sorted by `pos` and the ramp integrated
/// piecewise-linearly across the whole `0..=100000` axis: each authored
/// stop pair contributes the trapezoid its own two endpoint colors span,
/// and the first/last stops' colors extend flat to the axis ends (ECMA's
/// own outside-the-stop-range clamp). Integer arithmetic throughout
/// (ARCH-REQ-18: no float accumulation on a path that decides output
/// bytes), the numerator carrying a factor of two so the trapezoids' own
/// halves stay exact.
///
/// **Gamma, not linear.** The channel values averaged here are the same
/// gamma-sRGB values [`xenon_layout::color::lerp_srgb8_gamma`] itself
/// interpolates between (that function's own doc comment carries the
/// measurement against real PowerPoint), so this mean is the mean of the
/// pixels the gradient would actually have painted. Averaging in linear
/// light would systematically brighten it.
///
/// **A named approximation, not a fidelity claim**: a black-to-white
/// gradient collapses to mid-grey and the ramp is simply gone. It exists
/// because the alternative at both call sites is not a gradient either --
/// it is a *fabricated, unrelated* color ([`IMPLICIT_LINE_COLOR`] for a
/// gradient-stroked outline, the terminal black text default for a run
/// with a gradient text fill) that no stop of the authored gradient is
/// anywhere near.
///
/// `None` when the span has fewer than two parseable stops, or any stop's
/// base color fails to resolve -- the same two cases
/// [`resolve_gradient_fill`] already returns `None` for, so a caller that
/// gets `None` here is in exactly the state it was in before.
#[must_use]
fn grad_fill_span_mean_color(
    span: &str,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let mut stops: Vec<ResolvedGradientStop> = parse_gs_lst(span)?
        .iter()
        .map(|s| {
            let rgb = resolve_fill_color_ref(&s.fill.base, clr_map, scheme)?;
            Some(ResolvedGradientStop {
                pos: s.pos,
                color: apply_color_transforms((rgb.r, rgb.g, rgb.b), &s.fill.transforms),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    stops.sort_by_key(|s| s.pos);
    let (first, last) = (*stops.first()?, *stops.last()?);
    // `num` accumulates `width * (c_lo + c_hi)` and `den` accumulates
    // `2 * width`, so `num / den` is the trapezoid mean with no division
    // until the very end.
    let mut num = [0_i128; 4];
    let mut den = 0_i128;
    // Flat lead-in: the axis origin to the first stop (zero-width for the
    // overwhelmingly common `pos="0"` first stop).
    accumulate_gradient_segment(first.pos, first.color, first.color, &mut num, &mut den);
    for pair in stops.windows(2) {
        accumulate_gradient_segment(
            pair[1].pos.saturating_sub(pair[0].pos),
            pair[0].color,
            pair[1].color,
            &mut num,
            &mut den,
        );
    }
    // Flat run-out: the last stop to the axis end (likewise zero-width for
    // the common `pos="100000"` last stop, and for any out-of-range stop
    // past it -- `saturating_sub`, not a negative width).
    accumulate_gradient_segment(
        GRADIENT_AXIS_END.saturating_sub(last.pos),
        last.color,
        last.color,
        &mut num,
        &mut den,
    );
    if den == 0 {
        // Every stop coincident at `pos="0"` and no run-out either --
        // unreachable for any `pos <= 100000` gradient, defensive rather
        // than expected (REL-REQ-5: degrade, never divide by zero).
        return Some(first.color);
    }
    let mean = |c: i128| -> u8 { ((2 * c + den) / (2 * den)).clamp(0, 255) as u8 };
    Some(ResolvedColor {
        r: mean(num[0]),
        g: mean(num[1]),
        b: mean(num[2]),
        a: mean(num[3]),
    })
}

/// `a:gs@pos`'s own Pct1000 axis end (`100000` = 100%) --
/// [`grad_fill_span_mean_color`]'s integration upper bound, the same
/// `0..=100000` range [`ResolvedGradientStop::pos`]'s own doc comment
/// states a conformant document keeps its stops inside.
const GRADIENT_AXIS_END: u32 = 100_000;

/// Fully resolve a shape's `a:gradFill` ([`shape_grad_fill`]): every
/// stop's base color reference resolved through [`resolve_fill_color_ref`]
/// and [`apply_color_transforms`] (the same two-step every other color
/// resolver in this module uses), then sorted by `pos` (a stable sort,
/// preserving document order on ties -- spec05.tex's own step 1). `None`
/// if [`shape_grad_fill`] itself returns `None`, or any stop's base color
/// fails to resolve (e.g. an unmapped `schemeClr` slot).
#[must_use]
pub fn resolve_shape_gradient_fill(
    sp_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedGradient> {
    resolve_gradient_fill(&shape_grad_fill(sp_pr_bag)?, clr_map, scheme)
}

/// Parse any already-isolated `<a:gradFill>...</a:gradFill>` span into the
/// still-unresolved [`GradientFill`] — [`shape_grad_fill`]'s own body
/// minus the [`UnknownBag`] lookup that locates the span in the first
/// place, so a caller that already *has* the element (e.g.
/// [`crate::diagram`], which walks a parsed [`xenon_xml::rawtree::RawTree`]
/// of a `dsp:drawing` part and can hand over the element's own raw byte
/// span directly) reuses the identical `a:gsLst`/`a:lin` grammar instead
/// of growing a second copy of it. Same `None` cases as
/// [`shape_grad_fill`]: fewer than two parseable stops, or an `a:path`
/// shade instead of `a:lin`.
#[must_use]
pub fn grad_fill_from_span(grad_fill_span: &str) -> Option<GradientFill> {
    let (stops, angle_60000ths) = parse_gs_lst_and_lin(grad_fill_span)?;
    Some(GradientFill {
        stops,
        angle_60000ths,
        scaled: lin_is_scaled(grad_fill_span),
    })
}

/// The resolve half of [`resolve_shape_gradient_fill`], over an already-
/// parsed [`GradientFill`]: every stop's base color reference resolved
/// through [`resolve_fill_color_ref`] and [`apply_color_transforms`] (the
/// same two-step every other color resolver in this module uses), then
/// sorted by `pos` (a stable sort, preserving document order on ties --
/// spec05.tex's own step 1). `None` if any stop's base color fails to
/// resolve (e.g. an unmapped `schemeClr` slot). Factored out so the
/// `dsp:sp` gradient path ([`crate::diagram`]) resolves through the
/// identical arithmetic rather than a drifting copy — the same reason
/// [`crate::render`]'s own `densify_resolved_gradients` is shared.
#[must_use]
pub fn resolve_gradient_fill(
    grad: &GradientFill,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedGradient> {
    let mut stops: Vec<ResolvedGradientStop> = grad
        .stops
        .iter()
        .map(|s| {
            let rgb = resolve_fill_color_ref(&s.fill.base, clr_map, scheme)?;
            Some(ResolvedGradientStop {
                pos: s.pos,
                color: apply_color_transforms((rgb.r, rgb.g, rgb.b), &s.fill.transforms),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    stops.sort_by_key(|s| s.pos);
    Some(ResolvedGradient {
        stops,
        angle_60000ths: grad.angle_60000ths,
        scaled: grad.scaled,
        interpolation: gradient_interpolation_of(&grad.stops),
    })
}

/// A shape's fully resolved gradient fill: two-or-more stops
/// ([`ResolvedGradientStop`]), sorted by `pos`, plus the linear axis
/// angle. Kept as its own type distinct from [`ResolvedColor`] (rather
/// than, say, collapsing to an average color) since a shape's fill is
/// *either* a plain color *or* a gradient (`EG_FillProperties` is a
/// choice group, never both) -- callers thread this table alongside, not
/// instead of, [`resolve_slide_fills`]'s own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedGradient {
    /// Two or more stops, sorted ascending by `pos`.
    pub stops: Vec<ResolvedGradientStop>,
    /// `a:lin@ang`, 60000ths of a degree, clockwise from 3 o'clock.
    pub angle_60000ths: i64,
    /// `a:lin@scaled` ([`lin_is_scaled`]): the angle is a square's, stretched to the shape's box.
    pub scaled: bool,
    /// How the stops blend into one another: [`GradientInterpolation::GammaSigma`] for a two-colour gradient, mirrored or not
    /// ([`gradient_interpolation_of`]), plain sRGB otherwise.
    pub interpolation: GradientInterpolation,
}

/// The blend a gradient's authored stops select: PowerPoint eases a TWO-COLOUR gradient along an erf S-curve in a 2.2-power space
/// ([`GradientInterpolation::GammaSigma`]) and blends every other gradient straight in sRGB. "Two-colour" is structural, and it is the whole rule:
///
/// * exactly two stops, at `pos=0` and `pos=100000`; or
/// * exactly three stops, the outer two at `pos=0` and `pos=100000` carrying the SAME colour and the third anywhere between them -- the mirrored two-colour
///   gradient, each half eased on its own.
///
/// **Measured in PowerPoint** on `tools/ppt-calibration/gen_gradient_law_decks.py` (48 bars 900 px long, `report_gradient_law.py`; each segment's profile against
/// the straight blend and against the eased one, in grey levels): the two-stop 0..100 bars are the eased curve to 0.35 (the straight blend is 38 off) whatever
/// their colours, their order in the XML or the way a colour is written; the mirrored bars with their middle at 40, 50 and 55% are the eased curve to 0.4 - 0.6
/// in both halves. Everything else is the straight blend to 0.3 - 0.6: two stops that do not span the whole gradient (20..100, 0..80, 30..70, 1.25..100,
/// 0..99), three stops of three colours at any positions, a mirrored one whose outer stops are at 10 and 90%, a NEARLY mirrored one (`000000`, `FFFFFF`,
/// `010101`), four, five and six stops, palindromes included.
///
/// **The legacy `a:gamma`/`a:invGamma` wrapper is not what selects it**, though this engine first read it that way: every wrapped gradient of the corpus
/// (`poi_45541_Footer`/`_Header`, `poi_45545_Comment`: two stops end to end, and a mirrored three) is a two-colour one by the rule above, and a wrapped
/// three-colour gradient in the lab is the straight blend. The wrapper is only a colour transform ([`ColorTransformOp::Gamma`]).
///
/// The colours are compared as authored (base and transform chain), which is what makes two `phClr` stops of a style-matrix gradient the same colour. A
/// translucent gradient falls back to the straight blend whatever its stops ([`xenon_layout::color::densify_gradient_stops_with`]).
fn gradient_interpolation_of(raw_stops: &[GradientStop]) -> GradientInterpolation {
    let mut by_pos: Vec<&GradientStop> = raw_stops.iter().collect();
    by_pos.sort_by_key(|s| s.pos);
    let two_colour = match by_pos.as_slice() {
        [a, b] => a.pos == 0 && b.pos == 100_000,
        [a, middle, b] => {
            a.pos == 0
                && b.pos == 100_000
                && middle.pos > 0
                && middle.pos < 100_000
                && a.fill == b.fill
        }
        _ => false,
    };
    if two_colour {
        GradientInterpolation::GammaSigma
    } else {
        GradientInterpolation::Srgb
    }
}

/// [`gradient_interpolation_of`] for an `a:path` gradient. The two-colour rule is the same, and a plain two-stop path gradient is eased like a linear one (the
/// lab's black-to-white circle follows the S-curve to a level); but a MIRRORED one is blended in the 2.2-power space WITHOUT the S-curve
/// ([`GradientInterpolation::Gamma22`], which has the measurement). Three colours and more are the straight sRGB blend, as everywhere.
fn path_gradient_interpolation_of(raw_stops: &[GradientStop]) -> GradientInterpolation {
    match gradient_interpolation_of(raw_stops) {
        GradientInterpolation::GammaSigma if raw_stops.len() == 3 => GradientInterpolation::Gamma22,
        other => other,
    }
}

/// Scan a shape's `p:spPr` [`UnknownBag`] for an `a:effectLst/
/// a:fillOverlay/a:gradFill` and extract its stop list + linear axis
/// angle -- the effect-category cousin of [`shape_grad_fill`]'s own
/// direct-`a:gradFill` scan, reusing the identical
/// [`parse_gs_lst_and_lin`] grammar on the overlay's own inner span
/// (same `None` cases: fewer than two parseable stops, or `a:path`
/// instead of `a:lin`). The overlay's `@blend` mode is deliberately not
/// read -- see [`resolve_slide_fill_overlay_gradients`]'s own doc
/// comment for the v1 approximation this feeds.
#[must_use]
fn shape_fill_overlay_gradient(sp_pr_bag: &UnknownBag) -> Option<GradientFill> {
    let effect_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"effectLst".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(effect_bytes).ok()?;
    let overlay_start = find_tag_start(text, "fillOverlay")?;
    let overlay_end = find_tag_close(text, overlay_start, "fillOverlay")?;
    let overlay_span = &text[overlay_start..overlay_end];
    let grad_start = find_tag_start(overlay_span, "gradFill")?;
    let (stops, angle_60000ths) = parse_gs_lst_and_lin(&overlay_span[grad_start..])?;
    Some(GradientFill {
        stops,
        angle_60000ths,
        scaled: lin_is_scaled(&overlay_span[grad_start..]),
    })
}

/// Every shape in `tree` (descending into groups, `p:sp`/`p:cxnSp` only
/// -- same walk scope as [`resolve_slide_shadows`], the other
/// `a:effectLst` consumer) whose base fill is a direct `a:blipFill` AND
/// whose `a:effectLst` carries an `a:fillOverlay` linear gradient
/// ([`shape_fill_overlay_gradient`]), each overlay resolved to a
/// [`ResolvedGradient`] through the same per-stop
/// [`resolve_fill_color_ref`] + [`apply_color_transforms`] + sort steps
/// [`resolve_shape_gradient_fill`] uses.
///
/// **v1 approximation, disclosed**: real `a:fillOverlay blend="mult"`
/// multiplies the overlay into the shape's own base fill. This engine's
/// paint step has no per-pixel blend compositing yet, so the caller
/// (`crate::render`) paints the resolved overlay gradient IN PLACE OF
/// the shape's image fill. That is gated -- by the `blipFill` condition
/// here, not left to chance -- to exactly the authoring pattern of the
/// driving fixture (`Test_Examples/pptx/
/// poi_aascu.org_workarea_downloadasset.aspx_id=5864.pptx` slide1
/// layout's "Freeform 10": a NEAR-WHITE 50%-alpha paper texture under a
/// `blend="mult"` accent1 gradient), where multiplying the overlay into
/// a near-white base is, to first order, the overlay itself. A shape
/// with a solid/gradient base fill keeps its existing rendering
/// untouched; the tile's own texture modulation is honestly omitted.
/// The `@blend` mode is not read at all in this slice -- `mult` is the
/// only mode in fixture evidence, and every mode would feed the same
/// approximation until real blend compositing exists.
#[must_use]
pub fn resolve_slide_fill_overlay_gradients(
    tree: &ShapeTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedGradient)> {
    let mut out = Vec::new();
    collect_fill_overlay_gradients(&tree.shapes, clr_map, scheme, &mut out);
    out
}

fn collect_fill_overlay_gradients(
    nodes: &[ShapeNode],
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedGradient)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    // The blipFill gate: see this resolver's doc comment.
                    if shape_blip_fill_rid(&sp_pr.unknown).is_none() {
                        continue;
                    }
                    let Some(grad) = shape_fill_overlay_gradient(&sp_pr.unknown) else {
                        continue;
                    };
                    let resolved: Option<Vec<ResolvedGradientStop>> = grad
                        .stops
                        .iter()
                        .map(|stop| {
                            let rgb = resolve_fill_color_ref(&stop.fill.base, clr_map, scheme)?;
                            Some(ResolvedGradientStop {
                                pos: stop.pos,
                                color: apply_color_transforms(
                                    (rgb.r, rgb.g, rgb.b),
                                    &stop.fill.transforms,
                                ),
                            })
                        })
                        .collect();
                    if let Some(mut stops) = resolved {
                        stops.sort_by_key(|stop| stop.pos);
                        out.push((
                            s.id,
                            ResolvedGradient {
                                stops,
                                angle_60000ths: grad.angle_60000ths,
                                scaled: grad.scaled,
                                interpolation: gradient_interpolation_of(&grad.stops),
                            },
                        ));
                    }
                }
            }
            ShapeNode::Group(g) => collect_fill_overlay_gradients(&g.children, clr_map, scheme, out),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// [`find_phclr_solid_node_in_list`]'s gradient-category counterpart:
/// `a:fillStyleLst`'s `one_based_idx`-th entry, but only when that entry
/// is a `gradFill` (not `solidFill`) -- returns the *entry node itself*
/// (not one color child, unlike the solid-fill lookup), since
/// [`grad_style_entry_stops_and_angle`] needs the entry's whole span to
/// scan its `a:gsLst`. `None` for `idx == 0`, an out-of-range idx, or an
/// entry that isn't a `gradFill` (a `solidFill`/`blipFill`/`pattFill`/
/// `noFill` slot referenced by a shape whose own direct fill is absent
/// stays unresolved by this function -- [`fill_style_slot_phclr_ops`] is
/// the solid-fill sibling that handles the `solidFill` case). The
/// shape category always addresses `a:fillStyleLst` (a shape's own
/// `a:fillRef@idx` has no 1000-offset convention -- that is
/// [`bg_style_slot_grad_fill`]'s background-only concern), so this is a
/// thin named wrapper over [`find_style_list_grad_node`] rather than its
/// own lookup.
fn find_grad_style_entry_node(theme_tree: &RawTree, one_based_idx: u32) -> Option<usize> {
    find_style_list_grad_node(theme_tree, b"fillStyleLst", one_based_idx)
}

/// A theme `a:fillStyleLst` gradient entry's own stop list + axis angle
/// ([`parse_gs_lst_and_lin`] applied to the entry node's own raw span,
/// found via [`find_grad_style_entry_node`]). Each stop's color is
/// typically (but not necessarily -- ECMA's `a:gs` color child is any
/// `EG_ColorChoice` member) `<a:schemeClr val="phClr"/>`, the
/// placeholder [`resolve_shape_gradient_fill_full`] substitutes with the
/// referencing `p:style/a:fillRef`'s own color.
#[must_use]
fn grad_style_entry_stops_and_angle(
    theme_tree: &RawTree,
    idx: u32,
) -> Option<(Vec<GradientStop>, i64)> {
    let entry_node = find_grad_style_entry_node(theme_tree, idx)?;
    let text = std::str::from_utf8(theme_tree.bytes(theme_tree.node(entry_node).span)).ok()?;
    parse_gs_lst_and_lin(text)
}

/// [`grad_style_entry_stops_and_angle`]'s entry's own `a:lin@scaled` ([`lin_is_scaled`]); `false` for an entry that is not there.
fn grad_style_entry_scaled(theme_tree: &RawTree, idx: u32) -> bool {
    find_grad_style_entry_node(theme_tree, idx)
        .and_then(|node| std::str::from_utf8(theme_tree.bytes(theme_tree.node(node).span)).ok())
        .is_some_and(lin_is_scaled)
}

/// A shape's own direct `p:spPr/a:gradFill/a:lin@scaled` ([`lin_is_scaled`]); `false` with no such element.
fn shape_grad_fill_local_lin_scaled(sp_pr_bag: &UnknownBag) -> bool {
    sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"gradFill".as_slice()))
        .and_then(|e| std::str::from_utf8(&e.bytes).ok())
        .is_some_and(lin_is_scaled)
}

/// Whether a shape's own direct `p:spPr/a:gradFill` -- if present at all --
/// authors an `a:path` shade (radial/rectangular/shape-following), i.e. is
/// *not* [`shape_grad_fill`]'s own `a:lin` kind. Used to keep the
/// empty-`gsLst` merge below ([`resolve_shape_gradient_fill_full`]) scoped
/// to linear gradients only -- an `a:path`-shaped direct override (with or
/// without its own usable `a:gsLst`) is [`shape_path_grad_fill`]'s territory,
/// a deliberately separate resolver that (per its own doc comment) does not
/// consult `p:style/a:fillRef` at all yet.
fn direct_grad_fill_is_path_shaped(sp_pr_bag: &UnknownBag) -> bool {
    let Some(grad_bytes) = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"gradFill".as_slice()))
        .map(|e| e.bytes.as_slice())
    else {
        return false;
    };
    let Ok(text) = std::str::from_utf8(grad_bytes) else {
        return false;
    };
    find_tag_start(text, "path").is_some()
}

/// A shape's own direct, `a:lin`-shaped `p:spPr/a:gradFill`'s local
/// `a:lin@ang`, when that direct element is present -- regardless of
/// whether its own `a:gsLst` has enough stops to resolve on its own. This
/// is the geometry half of the empty-`gsLst` merge
/// ([`resolve_shape_gradient_fill_full`]'s own doc comment has the ECMA
/// rationale): `Some(None)` when the direct `a:gradFill` is present but
/// authors no `a:lin` of its own at all (a genuinely empty `<a:gradFill/>`,
/// or one carrying only e.g. `<a:tileRect/>`) -- geometry then falls back
/// to the style-ref's own angle, exactly as the stops do; `Some(Some(ang))`
/// when it authors `a:lin` (with or without its own `@ang`, which itself
/// defaults to `0` per ECMA); `None` when there is no direct `a:gradFill`
/// at all, or it is `a:path`-shaped ([`direct_grad_fill_is_path_shaped`] --
/// out of this merge's scope).
fn shape_grad_fill_local_lin_angle(sp_pr_bag: &UnknownBag) -> Option<Option<i64>> {
    let grad_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"gradFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(grad_bytes).ok()?;
    if direct_grad_fill_is_path_shaped(sp_pr_bag) {
        return None; // a:path-shaped: shape_path_grad_fill's own kind
    }
    let angle = find_tag_start(text, "lin").map(|lin_start| {
        extract_own_attr(text, lin_start, "ang")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    });
    Some(angle)
}

/// Compose a theme style-matrix gradient entry's own stops
/// ([`grad_style_entry_stops_and_angle`]/[`bg_style_slot_grad_fill`])
/// with the referencing site's substituted color: for each stop whose
/// color is the `phClr` placeholder, `ref_color`'s own base color +
/// transform ops substitute in, with the entry's own ops on that stop
/// applied *after* (composed, not replaced) -- a stop whose own color is
/// **not** `phClr` (a literal/scheme color the entry authored directly on
/// that one stop, schema-legal though rare in practice) resolves on its
/// own, `ref_color` never applying to it. This is
/// [`resolve_phclr_color_node`]'s exact substitution rule, spelled out
/// here over already-parsed [`GradientStop`]s rather than over a raw
/// color node -- the gradient parsers hand back [`FillRef`]s, not
/// `RawTree` node indices, so the two cannot literally share a body.
///
/// `ref_color` is a bare [`FillRef`] (not a whole [`StyleFillRef`]/
/// [`StyleBgRef`]): the `idx` half is already spent by the time a caller
/// has the entry's stops in hand, and taking only the color lets the
/// shape category (`p:style/a:fillRef`, [`resolve_shape_gradient_fill_full`])
/// and the background category (`p:bg/p:bgRef`,
/// [`resolve_bg_gradient_style_ref_full`]) share one composition instead
/// of a parallel copy each.
///
/// `None` if any stop's base color fails to resolve. Sorted by `pos`
/// (stable, so document-order ties are preserved -- spec05.tex's own
/// step 1, same as [`resolve_shape_gradient_fill`]).
fn compose_style_ref_gradient_stops(
    raw_stops: &[GradientStop],
    ref_color: &FillRef,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<Vec<ResolvedGradientStop>> {
    let mut stops: Vec<ResolvedGradientStop> = raw_stops
        .iter()
        .map(|s| {
            let is_phclr = matches!(&s.fill.base, FillColorRef::Scheme(name) if name == "phClr");
            let (base, own_ops) = if is_phclr {
                (&ref_color.base, ref_color.transforms.as_slice())
            } else {
                (&s.fill.base, [].as_slice())
            };
            let rgb = resolve_fill_color_ref(base, clr_map, scheme)?;
            let mut ops = own_ops.to_vec();
            ops.extend(s.fill.transforms.iter().copied());
            Some(ResolvedGradientStop {
                pos: s.pos,
                color: apply_color_transforms((rgb.r, rgb.g, rgb.b), &ops),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    stops.sort_by_key(|s| s.pos);
    Some(stops)
}

/// Fully resolve a shape's gradient fill: its own direct `p:spPr/
/// a:gradFill` first ([`resolve_shape_gradient_fill`], direct properties
/// always win), falling back to `p:style/a:fillRef` when the referenced
/// style-matrix slot is a `gradFill` entry
/// ([`grad_style_entry_stops_and_angle`]) -- [`resolve_shape_fill_full`]'s
/// gradient-category sibling, stop-substitution composed by
/// [`compose_style_ref_gradient_stops`]. The style-ref path is skipped
/// entirely (not just "no direct gradient") when the shape has *any other*
/// direct fill of its own ([`shape_has_any_direct_fill`] -- a direct
/// `a:solidFill` still fully determines the shape's fill even though it
/// isn't a gradient). `None` if neither the direct nor style-ref path
/// resolves, or any stop's base color fails to resolve.
///
/// **Empty-`gsLst` partial override** (real-file-caught:
/// `poi_63200.pptx` slide1 "Oval 5" -- direct `<a:gradFill flip="none"
/// rotWithShape="1"><a:lin ang="2700000" scaled="1"/><a:tileRect/>
/// </a:gradFill>`, no `a:gsLst`/`a:gs` at all, alongside `<p:style>
/// <a:fillRef idx="3"><a:schemeClr val="accent1"/></a:fillRef>...`
/// whose slot 3 is a real 3-stop `phClr` gradient): ECMA's
/// `CT_GradientFillProperties` makes `a:gsLst` and the `a:lin`/`a:path`
/// shade choice **independently optional** children, and this shape's
/// own rendering in real PowerPoint is a solid mid-blue gradient, not an
/// empty outline -- confirming an absent/short `a:gsLst` on a *direct*
/// override is a **partial** override, not "no fill" (which is what
/// [`shape_has_any_direct_fill`]'s blanket "any direct fill tag present
/// suppresses the style-ref" rule previously produced here: the direct
/// `a:gradFill` element existed, so the whole shape resolved to no fill
/// at all). The fix: when a direct `a:lin`-shaped `a:gradFill` is present
/// ([`shape_grad_fill_local_lin_angle`]) but [`resolve_shape_gradient_fill`]
/// itself returned `None` (meaning that direct element's own `a:gsLst` is
/// absent or has fewer than two stops), resolve stops from the style-ref
/// exactly as the "no direct fill at all" path does, but use the
/// *direct* element's own `a:lin@ang` for geometry -- falling back to the
/// style-ref's own angle only when the direct element authors no `a:lin`
/// of its own either (a genuinely empty `<a:gradFill/>`, ECMA-legal since
/// the shade choice is optional there too). A direct `a:path`-shaped
/// `a:gradFill` is excluded from this merge
/// ([`direct_grad_fill_is_path_shaped`]/[`shape_grad_fill_local_lin_angle`]'s
/// own `None` case) -- out of this ticket's scope, see
/// [`shape_path_grad_fill`]'s own doc comment.
#[must_use]
pub fn resolve_shape_gradient_fill_full(
    shape_bag: &UnknownBag,
    sp_pr_bag: &UnknownBag,
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedGradient> {
    if let Some(g) = resolve_shape_gradient_fill(sp_pr_bag, clr_map, scheme) {
        return Some(g);
    }
    if let Some(local_angle) = shape_grad_fill_local_lin_angle(sp_pr_bag) {
        // A direct a:lin-shaped a:gradFill is present but its own gsLst
        // didn't resolve above -- partial override, see this function's
        // own doc comment. Stops come from the style-ref; geometry from
        // the direct element's own a:lin (or the style-ref's, if that
        // direct element authors none).
        let style_ref = shape_style_fill_ref(shape_bag)?;
        let (raw_stops, style_angle) = grad_style_entry_stops_and_angle(theme_tree, style_ref.idx)?;
        let stops = compose_style_ref_gradient_stops(&raw_stops, &style_ref.fill, clr_map, scheme)?;
        return Some(ResolvedGradient {
            stops,
            angle_60000ths: local_angle.unwrap_or(style_angle),
            // the axis is the direct `a:lin`'s when there is one, flag and all; the style entry's otherwise
            scaled: if local_angle.is_some() {
                shape_grad_fill_local_lin_scaled(sp_pr_bag)
            } else {
                grad_style_entry_scaled(theme_tree, style_ref.idx)
            },
            interpolation: gradient_interpolation_of(&raw_stops),
        });
    }
    if shape_has_any_direct_fill(sp_pr_bag) {
        // See shape_has_any_direct_fill's own doc comment: a direct
        // a:solidFill/a:blipFill/a:pattFill/a:noFill still fully
        // determines this shape's fill -- p:style/a:fillRef must not be
        // consulted, even though it happens to point at a gradFill slot.
        return None;
    }
    let style_ref = shape_style_fill_ref(shape_bag)?;
    let (raw_stops, angle_60000ths) = grad_style_entry_stops_and_angle(theme_tree, style_ref.idx)?;
    let stops = compose_style_ref_gradient_stops(&raw_stops, &style_ref.fill, clr_map, scheme)?;
    Some(ResolvedGradient {
        stops,
        angle_60000ths,
        scaled: grad_style_entry_scaled(theme_tree, style_ref.idx),
        interpolation: gradient_interpolation_of(&raw_stops),
    })
}

/// Every shape's (id, resolved gradient) pair in `tree` that resolves
/// either a direct `p:spPr/a:gradFill` or a `p:style/a:fillRef` pointing
/// at a `gradFill` style-list slot ([`resolve_shape_gradient_fill_full`])
/// -- [`resolve_slide_fills`]'s gradient-category sibling, same recursive
/// group-descent shape. A shape never appears in both this table and
/// `resolve_slide_fills`'s own (the `EG_FillProperties` choice group
/// guarantees at most one fill kind per shape).
#[must_use]
pub fn resolve_slide_gradient_fills(
    tree: &ShapeTree,
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedGradient)> {
    let mut out = Vec::new();
    collect_gradient_fills(&tree.shapes, theme_tree, clr_map, scheme, &mut out);
    out
}

fn collect_gradient_fills(
    nodes: &[ShapeNode],
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedGradient)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(grad) = resolve_shape_gradient_fill_full(
                        &s.unknown,
                        &sp_pr.unknown,
                        theme_tree,
                        clr_map,
                        scheme,
                    ) {
                        out.push((s.id, grad));
                    }
                }
            }
            ShapeNode::Group(g) => {
                collect_gradient_fills(&g.children, theme_tree, clr_map, scheme, out);
            }
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// Like [`resolve_slide_gradient_fills`], but with gradient **inheritance**
/// through the placeholder chain -- [`resolve_slide_fills_with_chain`]'s
/// gradient-category sibling, same LR-A1 step 3 rule and same
/// `xenon_layout::placeholder::resolve_placeholder_property` reuse: a
/// shape with a `p:ph` link and no gradient of its own (neither a direct
/// `p:spPr/a:gradFill` nor a resolvable `p:style/a:fillRef` pointing at a
/// `gradFill` slot, [`resolve_shape_gradient_fill_full`]) looks up the
/// matching layout, then master, placeholder and resolves *that*
/// placeholder's own gradient instead. Same scope note as every other
/// chain resolver in this module: a shape's `p:ph` link is matched only
/// against `layout_tree`/`master_tree`'s top-level shapes, regardless of
/// how deeply the querying shape is itself nested inside slide-side
/// groups.
#[must_use]
pub fn resolve_slide_gradient_fills_with_chain(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_tree: Option<&ShapeTree>,
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedGradient)> {
    let mut out = Vec::new();
    collect_gradient_fills_with_chain(
        &tree.shapes,
        layout_tree,
        master_tree,
        theme_tree,
        clr_map,
        scheme,
        &mut out,
    );
    out
}

fn collect_gradient_fills_with_chain(
    nodes: &[ShapeNode],
    layout_tree: Option<&ShapeTree>,
    master_tree: Option<&ShapeTree>,
    theme_tree: &RawTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedGradient)>,
) {
    let empty_bag = UnknownBag::new();
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                let own = s.sp_pr.as_ref().and_then(|sp_pr| {
                    resolve_shape_gradient_fill_full(
                        &s.unknown,
                        &sp_pr.unknown,
                        theme_tree,
                        clr_map,
                        scheme,
                    )
                });
                // Same guard as collect_fills_with_chain's own (see its
                // doc comment for the real file that caught this): a
                // shape with any direct fill of its own, even an
                // unsupported kind, must never inherit a placeholder's
                // gradient.
                let has_own_direct_fill = s
                    .sp_pr
                    .as_ref()
                    .is_some_and(|sp_pr| shape_has_any_direct_fill(&sp_pr.unknown));
                let inherited = own.or_else(|| {
                    if has_own_direct_fill {
                        return None;
                    }
                    let ph = s.ph.as_ref()?;
                    xenon_layout::placeholder::resolve_placeholder_property(
                        ph,
                        layout_tree,
                        master_tree,
                        |candidate| {
                            let sp_pr_bag =
                                candidate.sp_pr.as_ref().map_or(&empty_bag, |p| &p.unknown);
                            resolve_shape_gradient_fill_full(
                                &candidate.unknown,
                                sp_pr_bag,
                                theme_tree,
                                clr_map,
                                scheme,
                            )
                        },
                    )
                    .map(|(grad, _level)| grad)
                });
                if let Some(grad) = inherited {
                    out.push((s.id, grad));
                }
            }
            ShapeNode::Group(g) => collect_gradient_fills_with_chain(
                &g.children,
                layout_tree,
                master_tree,
                theme_tree,
                clr_map,
                scheme,
                out,
            ),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

// ---------------------------------------------------- path (a:path) gradient fill
// (`a:gradFill`'s `EG_ShadeProperties` choice's *other* branch, the one
// [`shape_grad_fill`]'s own doc comment names as deferred: `a:path
// path="circle"|"rect"|"shape"` instead of `a:lin`. **v1, `circle` only**:
// real-world-caught confirmed bug, `Test_Examples/pptx/
// lo_sd_tdf114848.pptx` slide1's "Subtitle 2" placeholder (visible text
// "Gradient Fill elements") -- its own `p:spPr` authors
// `<a:gradFill flip="none" rotWithShape="1"><a:gsLst>...three stops,
// accent5/accent1(tint)...</a:gsLst><a:path path="circle"><a:fillToRect
// r="100000" b="100000"/></a:path>...</a:gradFill>` directly (no
// `p:style/a:fillRef`, no placeholder inheritance needed -- confirmed by
// reading the shape's own raw XML), which every existing gradient
// resolver above returns `None` for (`parse_gs_lst_and_lin`'s own `let
// lin_start = find_tag_start(text, "lin")?` fails, since this shape has
// no `a:lin` at all), so the shape fell through the placeholder chain,
// found no fillable value anywhere, and rendered fully unfilled --
// verified directly by rendering that fixture's slide 1 through this
// engine's own `xenon render` before this section existed and comparing
// against a real-PowerPoint COM-automation export: Xenon showed plain
// white where PowerPoint shows a real blue-to-white radial gradient.
// `rect`/`shape` path kinds are recognized structurally
// ([`GradientPathKind`]) but [`shape_path_grad_fill`] itself still
// returns `None` for them -- same disclosed-narrower-slice posture this
// whole module has followed from its first line (direct properties
// first, exotic variants later): a true rectangular/shape-following
// gradient needs genuinely different device-space geometry than either
// `a:lin`'s axis or `a:path path="circle"`'s soon-to-be-added
// center+radius, not just a different formula, and no real fixture in
// this corpus has yet forced that work. A **shape's** `p:style/a:fillRef`
// pointing at a `gradFill` style-list slot whose own `a:path` is `circle`
// is also deferred here (mirrors `a:lin`'s own original history:
// direct-only landed well before [`resolve_shape_gradient_fill_full`]'s
// style-ref composition did) -- [`resolve_slide_path_gradient_fills`]
// below is this section's `resolve_slide_gradient_fills` counterpart, not
// its `_full`/`_with_chain` ones. The **background**'s own style-matrix
// reference (`p:bg/p:bgRef`) is a different site with a different
// resolver and is *not* deferred: [`bg_style_slot_grad_fill`] +
// [`resolve_bg_gradient_style_ref_full`] compose it, reusing this
// section's [`PathGradientFill`]/[`ResolvedPathGradient`]/
// [`parse_path_and_fill_to_rect`] verbatim.

/// `a:path@path` -- which shade-path shape a path-based gradient uses.
/// Only [`GradientPathKind::Circle`] gets real geometry anywhere
/// downstream (this section's own doc comment has the reasoning);
/// `Rect`/`Shape` are named so a caller inspecting a [`PathGradientFill`]
/// can tell "a real, authored path gradient this engine doesn't render
/// yet" apart from "no gradient at all" -- though today nothing
/// constructs a [`PathGradientFill`] carrying either of them, since
/// [`shape_path_grad_fill`] itself already filters to `Circle` before
/// returning (kept as real enum variants, not deleted, so that filter is
/// legible as a deliberate choice rather than an oversight, and so a
/// future run extending `Rect`/`Shape` doesn't need to invent the type).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientPathKind {
    /// `a:path path="circle"` -- concentric (elliptical, in this
    /// engine's own v1 approximation -- see `xenon-raster`'s own
    /// `radial_gradient_shader`) shapes growing outward from
    /// `a:fillToRect`'s own center.
    Circle,
    /// `a:path path="rect"` -- concentric rectangles ("picture frame"
    /// nesting), not yet given real geometry anywhere in this engine.
    Rect,
    /// `a:path path="shape"` -- follows the authored shape's own
    /// outline, not yet given real geometry anywhere in this engine.
    Shape,
}

/// `a:fillToRect`, unresolved raw percentages (`ST_Percentage`, Pct1000
/// -- the same `0..=100_000`-typical, sign-and-out-of-range-tolerant
/// integer grammar `a:gs@pos` already uses, parsed the identical
/// `.parse().ok()` way). `l`/`t`/`r`/`b` are edge **insets** from the
/// shape's own bounding box on each respective side (the same
/// `CT_RelativeRect` convention `a:srcRect`/blipFill `a:fillRect`
/// elsewhere in DrawingML already use, not absolute positions) --
/// defaulting to `0` on every side, ECMA's own default when `a:fillToRect`
/// itself is absent (ECMA-376 EG_ShadeProperties' `a:path` child; no
/// section number is cited anywhere in this workspace's own `specs/`
/// archive, which has never covered path gradients -- see `shape_grad_
/// fill`'s own doc comment on why `a:lin` was chosen as the first slice).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FillToRect {
    pub l: i64,
    pub t: i64,
    pub r: i64,
    pub b: i64,
}

/// `a:gradFill/a:tileRect`, unresolved raw percentages -- the same
/// `CT_RelativeRect` grammar, edge-**inset** convention and `.parse().ok()`
/// handling as [`FillToRect`], every edge defaulting to `0` (ECMA's own
/// default, and what an empty `<a:tileRect/>` means: the shape's own box). A
/// **negative** inset grows the tile *outward* past that edge of the box.
///
/// What it is for: an `a:path path="circle"` gradient's last ring is the
/// circle through the corners of this **tile**, not of the shape's own box.
/// That is how PowerPoint -- and LibreOffice's exporter, which copies it --
/// authors a gradient centred on a *corner* of a shape: a focus point at that
/// corner plus a tile grown outward until the corner is the tile's own centre
/// (`poi_minimal-gradient-fill-issue`: `fillToRect l="100000" t="100000"` with
/// `tileRect r="-100000" b="-100000"`). Without the tile there is no telling
/// "rings centred on the focus" from "rings off to one side of it".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TileRect {
    pub l: i64,
    pub t: i64,
    pub r: i64,
    pub b: i64,
}

/// Scan `text` (an `<a:gradFill>...</a:gradFill>` span) for its `a:path`
/// child's `@path` kind plus its own `a:fillToRect` child (if any).
/// `None` when there is no `a:path` at all (this shape's own choice is
/// `a:lin`, [`parse_gs_lst_and_lin`]'s own kind instead), or `@path`
/// itself is absent/unrecognized (a malformed document this function
/// does not guess at).
fn parse_path_and_fill_to_rect(text: &str) -> Option<(GradientPathKind, FillToRect)> {
    let path_start = find_tag_start(text, "path")?; // a:lin: not this function's own kind
    let path_kind = match extract_own_attr(text, path_start, "path").as_deref() {
        Some("circle") => GradientPathKind::Circle,
        Some("rect") => GradientPathKind::Rect,
        Some("shape") => GradientPathKind::Shape,
        _ => return None,
    };
    let path_end = find_tag_close(text, path_start, "path")?;
    let path_span = &text[path_start..path_end];
    let fill_to_rect = match find_tag_start(path_span, "fillToRect") {
        Some(rect_start) => FillToRect {
            l: extract_own_attr(path_span, rect_start, "l")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            t: extract_own_attr(path_span, rect_start, "t")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            r: extract_own_attr(path_span, rect_start, "r")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            b: extract_own_attr(path_span, rect_start, "b")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
        },
        None => FillToRect::default(),
    };
    Some((path_kind, fill_to_rect))
}

/// Scan `text` (an `<a:gradFill>...</a:gradFill>` span) for its `a:tileRect`
/// child. Every edge `0` when there is none or it is the empty
/// `<a:tileRect/>` -- ECMA's own default, the shape's own box.
fn parse_tile_rect(text: &str) -> TileRect {
    let Some(start) = find_tag_start(text, "tileRect") else {
        return TileRect::default();
    };
    let edge = |name: &str| {
        extract_own_attr(text, start, name)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    };
    TileRect {
        l: edge("l"),
        t: edge("t"),
        r: edge("r"),
        b: edge("b"),
    }
}

/// A shape's own `p:spPr/a:gradFill` when it uses `a:path` (unresolved):
/// its stop list (document order, sorted once resolved -- same posture as
/// [`GradientFill`]) plus the path kind + `a:fillToRect`. Always
/// [`GradientPathKind::Circle`] in practice -- see [`shape_path_grad_fill`]'s
/// own doc comment for why `Rect`/`Shape` never reach this far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathGradientFill {
    /// `a:gsLst/a:gs*`, at least two.
    pub stops: Vec<GradientStop>,
    /// `a:path@path`.
    pub path_kind: GradientPathKind,
    /// `a:path/a:fillToRect`, or every edge `0` when absent.
    pub fill_to_rect: FillToRect,
    /// `a:gradFill/a:tileRect`, or every edge `0` when absent.
    pub tile_rect: TileRect,
}

/// Scan a shape's `p:spPr` [`UnknownBag`] for its `a:gradFill` child and extract an `a:path` gradient -- [`shape_grad_fill`]'s own `a:path` sibling (this
/// section's own doc comment has the full scope/motivation). `None` when there is no `a:gradFill` at all, its `a:gsLst` has fewer than two parseable stops, it
/// uses `a:lin` instead of `a:path` ([`shape_grad_fill`]'s own kind), or its `a:path@path` is absent or unrecognized.
///
/// All three kinds: `circle`, and `rect` and `shape`, which the painter draws as concentric rectangles between `a:fillToRect`'s rectangle and the shape's box
/// (`xenon_raster::backend`'s `rect_path_gradient_tile`). A shape used to get only the `circle` kind here and a `rect` or `shape` one painted NOTHING at all,
/// which the first PowerPoint lab of such fills showed (`gen_gradient_law_decks.py`: four boxes left white). For a shape that is not a rectangle `shape`'s
/// contours should follow its outline; they are the box's rectangles here, which keeps the colours of the middle and of the edges where they belong.
#[must_use]
pub fn shape_path_grad_fill(sp_pr_bag: &UnknownBag) -> Option<PathGradientFill> {
    let grad_bytes = sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(b"gradFill".as_slice()))
        .map(|e| e.bytes.as_slice())?;
    let text = std::str::from_utf8(grad_bytes).ok()?;
    let stops = parse_gs_lst(text)?;
    let (path_kind, fill_to_rect) = parse_path_and_fill_to_rect(text)?;
    Some(PathGradientFill {
        stops,
        path_kind,
        fill_to_rect,
        tile_rect: parse_tile_rect(text),
    })
}

/// A shape's fully resolved `a:path path="circle"` gradient: two-or-more
/// stops ([`ResolvedGradientStop`], sorted by `pos`), the path kind
/// (always [`GradientPathKind::Circle`]), plus the `a:fillToRect` used to
/// place the circle/ellipse's own center. [`ResolvedGradient`]'s `a:path`
/// sibling -- kept as its own type since the two axes carry genuinely
/// different geometry (an angle vs. a center rectangle), the same
/// reasoning [`ResolvedGradient`]'s own doc comment gives for not
/// collapsing gradient and solid fill into one type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPathGradient {
    /// Two or more stops, sorted ascending by `pos`.
    pub stops: Vec<ResolvedGradientStop>,
    /// `a:path@path`, always `Circle` (see [`shape_path_grad_fill`]).
    pub path_kind: GradientPathKind,
    /// `a:path/a:fillToRect`, or every edge `0` when absent.
    pub fill_to_rect: FillToRect,
    /// `a:gradFill/a:tileRect`, or every edge `0` when absent.
    pub tile_rect: TileRect,
    /// How the stops blend into one another ([`gradient_interpolation_of`]):
    /// the sigma curve for a two-colour gradient, plain sRGB otherwise.
    pub interpolation: GradientInterpolation,
}

/// Fully resolve a shape's `path="circle"` gradient ([`shape_path_grad_fill`]):
/// every stop's base color resolved through [`resolve_fill_color_ref`] and
/// [`apply_color_transforms`], the same two-step [`resolve_shape_gradient_fill`]
/// uses for `a:lin`, then sorted by `pos`. `None` under the same
/// conditions [`shape_path_grad_fill`]'s own doc comment states, or if any
/// stop's base color fails to resolve.
#[must_use]
pub fn resolve_shape_path_gradient_fill(
    sp_pr_bag: &UnknownBag,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedPathGradient> {
    let grad = shape_path_grad_fill(sp_pr_bag)?;
    let mut stops: Vec<ResolvedGradientStop> = grad
        .stops
        .iter()
        .map(|s| {
            let rgb = resolve_fill_color_ref(&s.fill.base, clr_map, scheme)?;
            Some(ResolvedGradientStop {
                pos: s.pos,
                color: apply_color_transforms((rgb.r, rgb.g, rgb.b), &s.fill.transforms),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    stops.sort_by_key(|s| s.pos);
    Some(ResolvedPathGradient {
        stops,
        path_kind: grad.path_kind,
        fill_to_rect: grad.fill_to_rect,
        tile_rect: grad.tile_rect,
        interpolation: path_gradient_interpolation_of(&grad.stops),
    })
}

/// Every shape's (id, resolved path gradient) pair in `tree` that
/// resolves a **direct** `p:spPr/a:gradFill path="circle"`
/// ([`resolve_shape_path_gradient_fill`]) -- [`resolve_slide_gradient_fills`]'s
/// `a:path` counterpart, but direct-fill-only: no `p:style/a:fillRef`
/// style-list-slot resolution, no placeholder-chain inheritance (this
/// section's own doc comment discloses both as deferred, mirroring
/// `a:lin`'s own original first-slice scope before later runs added
/// those). A shape never appears in both this table and
/// [`resolve_slide_gradient_fills`]'s/[`resolve_slide_fills`]'s own (the
/// `EG_FillProperties`/`EG_ShadeProperties` choice groups guarantee at
/// most one fill/axis kind per shape).
#[must_use]
pub fn resolve_slide_path_gradient_fills(
    tree: &ShapeTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedPathGradient)> {
    let mut out = Vec::new();
    collect_path_gradient_fills(&tree.shapes, clr_map, scheme, &mut out);
    out
}

fn collect_path_gradient_fills(
    nodes: &[ShapeNode],
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedPathGradient)>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(sp_pr) = &s.sp_pr {
                    if let Some(grad) =
                        resolve_shape_path_gradient_fill(&sp_pr.unknown, clr_map, scheme)
                    {
                        out.push((s.id, grad));
                    }
                }
            }
            ShapeNode::Group(g) => collect_path_gradient_fills(&g.children, clr_map, scheme, out),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// Like [`resolve_slide_fills`], but with fill **inheritance** through the
/// placeholder chain â€” LR-A1 step 3's fill/style property category, the
/// natural next step once geometry already inherited
/// ([`xenon_layout::scene::resolve_scene_with_chain`]): a shape with a
/// `p:ph` link and no fill of its own (neither a direct
/// `p:spPr/a:solidFill` nor a resolvable `p:style/a:fillRef`,
/// [`resolve_shape_fill_full`]) looks up the matching placeholder in
/// `layout_tree`, then `master_tree`
/// ([`xenon_layout::placeholder::resolve_placeholder_property`] â€” the
/// *exact* LR-REQ-23 matching/level-walk the geometry category's own
/// `resolve_placeholder_xfrm` uses, reused here rather than a second,
/// parallel lookup; this module supplies its own per-shape fill-resolution
/// closure since that logic â€” and the theme/clrMap it needs â€” is this
/// crate's, not `xenon-layout`'s, to know), and resolves *that*
/// placeholder shape's own fill instead. "First explicit value along
/// slideâ†’layoutâ†’master wins" (LR-A1 step 3), same rule the geometry
/// category already follows.
///
/// **Scope note, same posture as the geometry category's own chain
/// resolution**: placeholders are only ever direct `p:spTree` children
/// (never nested inside a `p:grpSp`), so a shape's `p:ph` link is matched
/// only against `layout_tree`/`master_tree`'s top-level shapes â€” regardless
/// of how deeply the querying shape is itself nested inside slide-side
/// groups (mirrors `xenon_layout::scene::resolve_scene_with_chain`'s
/// identical posture for geometry).
///
/// **LR-A1 step 4 (LR-REQ-21)**: a *non-placeholder* shape whose own fill
/// fails to resolve falls one tier further, to the theme's own
/// `a:objectDefaults/a:spDef` default fill ([`resolve_object_defaults_fill`])
/// â€” see [`collect_fills_with_chain`]'s own doc comment for exactly where
/// that tier sits in the per-shape resolution order. **A placeholder shape
/// (one with a `p:ph` link) never falls to this tier, even once its own
/// whole slide->layout->master chain above resolves nothing** â€” ECMA's
/// placeholder inheritance (step 3) is already a complete, self-contained
/// chain, and `a:objectDefaults/a:spDef` documents the default style for a
/// brand-new *plain* autoshape, not a placeholder fallback; real PowerPoint
/// renders a fill-less placeholder whose entire chain is fill-less as
/// genuinely unfilled, not theme-accent-colored (`collect_fills_with_chain`'s
/// own doc comment has the real-file case that caught this).
///
/// **Graceful degrade**: `theme_tree` is `Option<&RawTree>`, mirroring
/// [`resolve_shape_fill_full`]'s own -- a missing/unresolvable theme still
/// lets a shape's own direct/literal `a:solidFill` resolve (the
/// placeholder-chain and objectDefaults tiers below simply have nothing to
/// consult and are skipped), same posture [`resolve_slide_background`]
/// already established for this function's `background` sibling.
#[must_use]
pub fn resolve_slide_fills_with_chain(
    tree: &ShapeTree,
    layout_tree: Option<&ShapeTree>,
    master_tree: Option<&ShapeTree>,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<(xenon_model::object_id::ObjectId, ResolvedColor)> {
    let mut out = Vec::new();
    collect_fills_with_chain(
        &tree.shapes,
        layout_tree,
        master_tree,
        theme_tree,
        clr_map,
        scheme,
        None,
        &mut out,
    );
    out
}

/// `parent_group_fill`: see [`collect_fills`]'s own doc comment for the
/// exact narrow scope (immediate parent group's own direct solid fill
/// only). Placeholder candidates reached through the layout/master chain
/// (the closure below) always pass `None` for it, not as a scope
/// limitation but because it is structurally correct: `xenon_layout::
/// placeholder::placeholder_candidates` only ever matches **top-level**
/// shapes (its own doc comment), so a placeholder candidate is never
/// itself inside a group in the first place — there is no parent group
/// fill to have propagated to it, `grpFill` or not.
#[allow(clippy::too_many_arguments)] // one more than the existing 7 (theme_tree/clr_map/scheme/
                                     // layout_tree/master_tree/nodes/out) to thread grpFill's
                                     // own parent-group context through the same recursion;
                                     // bundling into a context struct is a larger refactor this
                                     // narrow fix doesn't otherwise need.
fn collect_fills_with_chain(
    nodes: &[ShapeNode],
    layout_tree: Option<&ShapeTree>,
    master_tree: Option<&ShapeTree>,
    theme_tree: Option<&RawTree>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    parent_group_fill: Option<&ResolvedColor>,
    out: &mut Vec<(xenon_model::object_id::ObjectId, ResolvedColor)>,
) {
    let empty_bag = UnknownBag::new();
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                let own = s.sp_pr.as_ref().and_then(|sp_pr| {
                    resolve_shape_fill_full(
                        &s.unknown,
                        &sp_pr.unknown,
                        theme_tree,
                        clr_map,
                        scheme,
                        parent_group_fill,
                    )
                });
                // A shape with its own direct fill of *any* kind (even
                // one this function doesn't itself resolve a color from,
                // e.g. a:blipFill/a:pattFill/a:noFill) must never inherit
                // a placeholder's fill -- the real bug shape_has_any_
                // direct_fill's own doc comment names, one level up: that
                // guard already stops resolve_shape_fill_full's own
                // style-ref fallback, but this chain-level fallback is a
                // *separate* inheritance step needing the identical
                // guard (real-file-caught: poi_backgrounds.pptx slide3's
                // "Content Placeholder 2" has a direct a:blipFill and a
                // p:ph link whose matching layout placeholder has its own
                // real gradFill -- without this check it incorrectly
                // inherited that gradient instead of staying unfilled).
                let has_own_direct_fill = s
                    .sp_pr
                    .as_ref()
                    .is_some_and(|sp_pr| shape_has_any_direct_fill(&sp_pr.unknown));
                let inherited = own.or_else(|| {
                    if has_own_direct_fill {
                        return None;
                    }
                    let ph = s.ph.as_ref()?;
                    xenon_layout::placeholder::resolve_placeholder_property(
                        ph,
                        layout_tree,
                        master_tree,
                        |candidate| {
                            let sp_pr_bag =
                                candidate.sp_pr.as_ref().map_or(&empty_bag, |p| &p.unknown);
                            resolve_shape_fill_full(
                                &candidate.unknown,
                                sp_pr_bag,
                                theme_tree,
                                clr_map,
                                scheme,
                                None,
                            )
                        },
                    )
                    .map(|(rgb, _level)| rgb)
                });
                // **`a:objectDefaults` is authoring-time formatting, not a
                // render-time inheritance tier -- so there is deliberately no
                // LR-A1 "step 4" here at all.** This is where
                // `resolve_object_defaults_fill_for` used to be consulted, as a
                // whole-chain-final fallback for a non-placeholder, non-text-box
                // shape whose own direct and style-ref fills had both resolved
                // nothing. Four real files, each caught independently, say
                // PowerPoint does not do that:
                //
                //  * `oxpt_PB001-Input2.pptx` slide1's "Rectangle 43" -- the
                //    tier's own *designed* case, with no narrowing left to
                //    apply: an ordinary `p:sp`, no `p:ph`, no `p:style`, no
                //    `@txBox`, a `p:spPr` of nothing but `a:xfrm` +
                //    `a:prstGeom`, under a theme whose `a:spDef` authors
                //    `solidFill schemeClr bg2` (-> that master's `clrMap`
                //    `bg2="lt2"` -> `00AEEF`). This engine painted a 10204-px
                //    solid cyan bar behind the slide's heading; the real
                //    PowerPoint export is 10272 px of pure white there and zero
                //    px of that cyan. Proved sourced from this tier and nothing
                //    else by re-rendering a copy of the deck whose `theme1.xml`
                //    differs only in that one `<a:solidFill>` being absent: the
                //    bar goes white, blur 7.802 -> 5.702, SSIM 0.8361 -> 0.8466.
                //  * `lo_sd_tdf89927.pptx` slide1 and `lo_sd_tdf106638.pptx`
                //    slide1 -- fill-less placeholders with fill-less chains,
                //    which PowerPoint renders unfilled. These bought the
                //    `s.ph.is_some()` exclusion this block used to carry.
                //  * `poi_bug65228.pptx`'s master-side `txBox="1"` footer --
                //    whose theme authors `a:spDef` black *and* `a:txDef`
                //    `a:noFill`, a split that only makes sense as per-insert-
                //    category *insertion* defaults. That bought the
                //    `a:txDef`/`a:spDef` selection (`object_defaults_def_local_
                //    for`), and `poi_bug64693.pptx` bought the `a:noFill`-beats-
                //    inert-`a:fillRef` guard.
                //
                // Each of those was read as one more narrowing of a real tier.
                // Together they are the tier: ECMA's `CT_ObjectStyleDefaults`
                // records the formatting PowerPoint's *authoring* UI stamps into
                // a brand-new drawing object's own `p:spPr`/`p:style` at the
                // moment it is inserted -- after which the shape carries its own
                // properties and the theme's defaults are never consulted again.
                // A shape already in a file that authors no fill therefore has
                // no fill, and resolving one for it fabricates a color the
                // document does not contain (REL-REQ-5). LibreOffice reads the
                // same way: `oox` parses `a:spDef`/`a:lnDef`/`a:txDef` into its
                // `Theme` object and its import path never reads them back
                // (consulted read-only to form this hypothesis; nothing taken
                // from it), which is why it too paints no bar on that slide.
                //
                // The readers stay (`resolve_object_defaults_fill`,
                // `resolve_object_defaults_fill_for` and their helpers, with
                // their own unit tests): they parse `a:objectDefaults`
                // correctly, and that parse is what an *authoring*-side
                // consumer -- anything that inserts a shape into a deck -- would
                // need. They are simply not part of fill resolution. **Do not
                // re-wire them here without new evidence that some consumer
                // really does re-apply them at render time**; four fixtures and
                // one independent implementation currently say none does.
                if let Some(rgb) = inherited {
                    out.push((s.id, rgb));
                }
            }
            ShapeNode::Group(g) => {
                let own_fill = g
                    .grp_sp_pr
                    .as_ref()
                    .and_then(|pr| resolve_shape_fill(&pr.unknown, clr_map, scheme));
                collect_fills_with_chain(
                    &g.children,
                    layout_tree,
                    master_tree,
                    theme_tree,
                    clr_map,
                    scheme,
                    own_fill.as_ref(),
                    out,
                );
            }
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// Find and open the theme part reachable from `master_part_name` via
/// its own `.../relationships/theme` rels edge, then read its color
/// scheme. `None` on any missing link or parse failure (best-effort,
/// same posture as [`crate::render::render_slide_png_with_chain`]'s
/// layout/master lookups).
#[must_use]
pub fn read_theme_for_master(
    package: &Package,
    master_part_name: &str,
    xml_limits: &XmlLimits,
) -> Option<ColorScheme> {
    let theme_name = package
        .rel_graph()
        .edges_from(master_part_name)
        .into_iter()
        .find(|e| e.type_uri.ends_with("/theme"))
        .and_then(|e| e.navigable_target())?;
    let part = package.part(theme_name)?;
    let tree = part.xml(xml_limits).ok()?;
    read_color_scheme(tree)
}

// --------------------------------------------------------------- helpers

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

fn local_tag(name: &[u8]) -> &[u8] {
    match name.iter().position(|&b| b == b':') {
        Some(pos) => &name[pos + 1..],
        None => name,
    }
}

/// `<a:srgbClr val="RRGGBB"/>` -> its RGB; `<a:sysClr val="â€¦"
/// lastClr="RRGGBB"/>` -> its `lastClr` RGB; anything else -> `None`.
fn color_element_rgb(tree: &RawTree, node: usize) -> Option<Rgb> {
    let RawKind::Element { name, attrs, .. } = &tree.node(node).kind else {
        return None;
    };
    let attr_name: &[u8] = match local_tag(name) {
        b"srgbClr" => b"val",
        b"sysClr" => b"lastClr",
        _ => return None,
    };
    let raw = attrs.iter().find(|a| a.name.as_slice() == attr_name)?;
    let text = std::str::from_utf8(&raw.value_raw).ok()?;
    parse_hex_rgb(text)
}

/// `pub(crate)`: reused as-is by [`crate::text`]'s own run-color
/// resolution (`a:rPr/a:solidFill/a:srgbClr`) — same hex grammar, no
/// reason for a second parser.
pub(crate) fn parse_hex_rgb(s: &str) -> Option<Rgb> {
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Rgb { r, g, b })
}

/// `a:prstClr@val`'s table (ECMA-376 `ST_PresetColorVal`, ~140 names) --
/// a **documented, deliberately partial subset**: the widely-used named
/// colors this table is confident are correct (verified against the
/// standard CSS/SVG/X11 extended-color-keyword hex values `ST_PresetColorVal`
/// reuses), not a transcription of the full enumeration. `prstClr` is rare
/// in real-world decks compared to `srgbClr`/`schemeClr` (unlike those, it
/// names a color, not a reference to resolve), so this is an honest place
/// to narrow scope rather than risk silent transcription errors across
/// ~140 entries: an unrecognized name (in the table or out of it) resolves
/// to `None` (unresolved, not fabricated), same posture as an unknown
/// `SCHEME_SLOTS` name.
const PRESET_COLORS: &[(&str, Rgb)] = &[
    ("black", Rgb { r: 0, g: 0, b: 0 }),
    (
        "white",
        Rgb {
            r: 0xFF,
            g: 0xFF,
            b: 0xFF,
        },
    ),
    (
        "red",
        Rgb {
            r: 0xFF,
            g: 0,
            b: 0,
        },
    ),
    (
        "green",
        Rgb {
            r: 0,
            g: 0x80,
            b: 0,
        },
    ),
    (
        "blue",
        Rgb {
            r: 0,
            g: 0,
            b: 0xFF,
        },
    ),
    (
        "yellow",
        Rgb {
            r: 0xFF,
            g: 0xFF,
            b: 0,
        },
    ),
    (
        "cyan",
        Rgb {
            r: 0,
            g: 0xFF,
            b: 0xFF,
        },
    ),
    (
        "aqua",
        Rgb {
            r: 0,
            g: 0xFF,
            b: 0xFF,
        },
    ),
    (
        "magenta",
        Rgb {
            r: 0xFF,
            g: 0,
            b: 0xFF,
        },
    ),
    (
        "fuchsia",
        Rgb {
            r: 0xFF,
            g: 0,
            b: 0xFF,
        },
    ),
    (
        "gray",
        Rgb {
            r: 0x80,
            g: 0x80,
            b: 0x80,
        },
    ),
    (
        "grey",
        Rgb {
            r: 0x80,
            g: 0x80,
            b: 0x80,
        },
    ),
    (
        "silver",
        Rgb {
            r: 0xC0,
            g: 0xC0,
            b: 0xC0,
        },
    ),
    (
        "maroon",
        Rgb {
            r: 0x80,
            g: 0,
            b: 0,
        },
    ),
    (
        "olive",
        Rgb {
            r: 0x80,
            g: 0x80,
            b: 0,
        },
    ),
    (
        "purple",
        Rgb {
            r: 0x80,
            g: 0,
            b: 0x80,
        },
    ),
    (
        "teal",
        Rgb {
            r: 0,
            g: 0x80,
            b: 0x80,
        },
    ),
    (
        "navy",
        Rgb {
            r: 0,
            g: 0,
            b: 0x80,
        },
    ),
    (
        "lime",
        Rgb {
            r: 0,
            g: 0xFF,
            b: 0,
        },
    ),
    (
        "orange",
        Rgb {
            r: 0xFF,
            g: 0xA5,
            b: 0,
        },
    ),
    (
        "pink",
        Rgb {
            r: 0xFF,
            g: 0xC0,
            b: 0xCB,
        },
    ),
    (
        "brown",
        Rgb {
            r: 0xA5,
            g: 0x2A,
            b: 0x2A,
        },
    ),
    (
        "gold",
        Rgb {
            r: 0xFF,
            g: 0xD7,
            b: 0,
        },
    ),
    (
        "indigo",
        Rgb {
            r: 0x4B,
            g: 0,
            b: 0x82,
        },
    ),
    (
        "violet",
        Rgb {
            r: 0xEE,
            g: 0x82,
            b: 0xEE,
        },
    ),
    (
        "coral",
        Rgb {
            r: 0xFF,
            g: 0x7F,
            b: 0x50,
        },
    ),
    (
        "salmon",
        Rgb {
            r: 0xFA,
            g: 0x80,
            b: 0x72,
        },
    ),
    (
        "khaki",
        Rgb {
            r: 0xF0,
            g: 0xE6,
            b: 0x8C,
        },
    ),
    (
        "plum",
        Rgb {
            r: 0xDD,
            g: 0xA0,
            b: 0xDD,
        },
    ),
    (
        "orchid",
        Rgb {
            r: 0xDA,
            g: 0x70,
            b: 0xD6,
        },
    ),
    (
        "tan",
        Rgb {
            r: 0xD2,
            g: 0xB4,
            b: 0x8C,
        },
    ),
    (
        "wheat",
        Rgb {
            r: 0xF5,
            g: 0xDE,
            b: 0xB3,
        },
    ),
    (
        "ivory",
        Rgb {
            r: 0xFF,
            g: 0xFF,
            b: 0xF0,
        },
    ),
    (
        "beige",
        Rgb {
            r: 0xF5,
            g: 0xF5,
            b: 0xDC,
        },
    ),
    (
        "lavender",
        Rgb {
            r: 0xE6,
            g: 0xE6,
            b: 0xFA,
        },
    ),
    (
        "crimson",
        Rgb {
            r: 0xDC,
            g: 0x14,
            b: 0x3C,
        },
    ),
    (
        "chocolate",
        Rgb {
            r: 0xD2,
            g: 0x69,
            b: 0x1E,
        },
    ),
    (
        "sienna",
        Rgb {
            r: 0xA0,
            g: 0x52,
            b: 0x2D,
        },
    ),
    (
        "turquoise",
        Rgb {
            r: 0x40,
            g: 0xE0,
            b: 0xD0,
        },
    ),
    (
        "skyBlue",
        Rgb {
            r: 0x87,
            g: 0xCE,
            b: 0xEB,
        },
    ),
    (
        "steelBlue",
        Rgb {
            r: 0x46,
            g: 0x82,
            b: 0xB4,
        },
    ),
    (
        "slateGray",
        Rgb {
            r: 0x70,
            g: 0x80,
            b: 0x90,
        },
    ),
    (
        "darkRed",
        Rgb {
            r: 0x8B,
            g: 0,
            b: 0,
        },
    ),
    (
        "darkGreen",
        Rgb {
            r: 0,
            g: 0x64,
            b: 0,
        },
    ),
    (
        "darkBlue",
        Rgb {
            r: 0,
            g: 0,
            b: 0x8B,
        },
    ),
    (
        "darkGray",
        Rgb {
            r: 0xA9,
            g: 0xA9,
            b: 0xA9,
        },
    ),
    (
        "lightGray",
        Rgb {
            r: 0xD3,
            g: 0xD3,
            b: 0xD3,
        },
    ),
    (
        "lightBlue",
        Rgb {
            r: 0xAD,
            g: 0xD8,
            b: 0xE6,
        },
    ),
    (
        "lightGreen",
        Rgb {
            r: 0x90,
            g: 0xEE,
            b: 0x90,
        },
    ),
    (
        "lightYellow",
        Rgb {
            r: 0xFF,
            g: 0xFF,
            b: 0xE0,
        },
    ),
];

/// [`PRESET_COLORS`] lookup, exact case-sensitive match on the authored
/// `ST_PresetColorVal` token (ECMA's enumeration is itself case-
/// sensitive camelCase, e.g. `skyBlue` not `SkyBlue`/`skyblue`).
///
/// `pub(crate)`: reused as-is by [`crate::text`]'s own run-color
/// resolution (`a:rPr/a:solidFill/a:prstClr`) — same table, no reason
/// for a second copy.
pub(crate) fn preset_color_rgb(name: &str) -> Option<Rgb> {
    PRESET_COLORS
        .iter()
        .find(|&&(n, _)| n == name)
        .map(|&(_, rgb)| rgb)
}

/// The local (prefix-stripped) element name of one `<tag â€¦>`-starting
/// byte span, or `None` if `bytes` does not start with a `<` tag open.
///
/// `pub(crate)`: reused as-is by [`crate::verify`]'s DX-A2 opacity
/// classifier, which makes the identical "which `EG_FillProperties`
/// choice did this `p:spPr` bag actually carry" decision this module's
/// own [`shape_has_any_direct_fill`] makes -- same tag vocabulary, same
/// namespace-prefix-insensitivity, no reason for a second copy.
pub(crate) fn element_local_name(bytes: &[u8]) -> Option<&[u8]> {
    let rest = bytes.strip_prefix(b"<")?;
    let end = rest.iter().position(|&b| {
        b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b'/' || b == b'>'
    })?;
    Some(local_tag(&rest[..end]))
}

/// Byte offset just past `<` for a tag whose local name is `tag`
/// (matches any namespace prefix, e.g. `a:schemeClr` for `tag =
/// "schemeClr"`), or `None` if not found.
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

/// The byte offset of the first unquoted `>` or `/` at or after
/// `tag_start` â€” the end of an opening tag's own attribute list, i.e.
/// the position right before its self-closing `/>` or plain `>`. Shared
/// by [`extract_own_attr`] and [`find_tag_close`], both of which
/// previously computed this with a naive `text[tag_start..].find(['>',
/// '/'])` that stops at the *first* `>` or `/` anywhere in the text,
/// including one that appears **inside a quoted attribute value** â€”
/// wrong whenever an attribute value itself contains a `/`, which a
/// locally-declared XML-namespace URI attribute (`xmlns:r="http://
/// schemas.openxmlformats.org/â€¦"`) always does. Real-file-caught: `Test_
/// Examples/pptx/lo_sd_tdf123684.pptx`'s own `ppt/theme/theme1.xml`
/// declares `xmlns:r` locally on the `a:bgFillStyleLst`'s own `a:blip`
/// element (rather than once on the part's root, the far more common
/// authoring convention every other fixture in this module's own test
/// suite happens to follow) â€” `xmlns:r="http://schemas.
/// openxmlformats.org/officeDocument/2006/relationships"` sits *before*
/// that same element's own `r:embed="rId1"`, so the naive scan stopped
/// at the URI's own first `/`, truncating the tag text before
/// `r:embed` was ever reached and making [`extract_own_attr`] return
/// `None` for a real, present attribute. This version tracks whether
/// the scan is inside a single- or double-quoted attribute value (XML
/// permits either) and only treats `>`/`/` as the tag boundary when
/// unquoted â€” correct XML tag-boundary detection, not a narrower
/// special case for this one attribute.
fn find_attrs_end(text: &str, tag_start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut in_quote: Option<u8> = None;
    let mut i = tag_start;
    while i < bytes.len() {
        let b = bytes[i];
        match in_quote {
            Some(q) => {
                if b == q {
                    in_quote = None;
                }
            }
            None => match b {
                b'"' | b'\'' => in_quote = Some(b),
                b'>' | b'/' => return Some(i),
                _ => {}
            },
        }
        i += 1;
    }
    None
}

/// The value of `attr` on the *opening* tag starting at `tag_start`
/// (as returned by [`find_tag_start`]) â€” an attribute on the tag itself,
/// never one belonging to a descendant.
fn extract_own_attr(text: &str, tag_start: usize, attr: &str) -> Option<String> {
    let attrs_end = find_attrs_end(text, tag_start)?;
    let tag_text = &text[tag_start..attrs_end];
    let needle = format!("{attr}=\"");
    let attr_start = tag_text.find(&needle)? + needle.len();
    let rest = &tag_text[attr_start..];
    let attr_end = rest.find('"')?;
    Some(rest[..attr_end].to_string())
}

/// The byte offset just past the matching close of the tag opened at
/// `tag_start` (self-closing `<tag .../>`, or the paired `</â€¦tag>` â€”
/// prefix-agnostic, same as [`find_tag_start`]). Assumes `tag` does not
/// nest inside itself (true for every leaf ref element this module
/// reads: `a:fillRef`/`a:lnRef`/etc. never contain another of the same
/// name), so a plain first-match search for the close tag is correct.
fn find_tag_close(text: &str, tag_start: usize, tag: &str) -> Option<usize> {
    let attrs_end = find_attrs_end(text, tag_start)?;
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

/// `a:bevelT`'s `@w` and `@h` when it states none (ECMA-376 `CT_Bevel`): 6 pt each.
const BEVEL_DEFAULT_EMU: i64 = 76_200;

/// How a shape under that `a:scene3d` (and `a:sp3d`, when it has one) is lit: the light rig, how far it is turned, the surface material and the top
/// bevel. `None` when PowerPoint would not draw a lit surface seen from the front there:
///
/// * the camera is anything but `orthographicFront`, or is turned by an `a:rot` of its own (another view of the shape altogether: its outline moves);
/// * the rig is not one of `ST_LightRigType`'s;
/// * the material is `legacyWireframe` (an outline, drawn by [`crate::shape_kind::scene3d_wireframe_kind`]) or not a material at all.
///
/// What each part means was measured on PowerPoint's own exports (`tools/ppt-calibration/gen_3d_decks.py`): an `a:scene3d` ALONE already lights the
/// shape, with the default material `warmMatte` (a blue `4F81BD` under the `chilly` rig reads `4F80C6` with nothing but the scene, exactly as with an
/// `a:sp3d` naming `warmMatte`); `a:lightRig@dir` turns the lights about the view axis in eighths of a turn, `t` being the rig as PowerPoint defines it
/// and `r` a quarter turn clockwise; the rig's own `a:rot@rev` is the same kind of turn (`rev` of 180 degrees is `dir="b"` to the pixel). Its `lat`
/// and `lon` tilt the lights instead and are not modelled: they are read as zero.
pub(crate) fn shape3d_from_markup(scene3d: &str, sp3d: Option<&str>) -> Option<Shape3dPaint> {
    let camera = find_tag_start(scene3d, "camera")?;
    if extract_own_attr(scene3d, camera, "prst")? != "orthographicFront" {
        return None;
    }
    let light = find_tag_start(scene3d, "lightRig")?;
    if light < camera {
        return None;
    }
    // an `a:rot` between the camera and the rig is the camera's own
    if let Some(rot) = find_tag_start(&scene3d[camera..light], "rot") {
        let turned = ["lat", "lon", "rev"].iter().any(|attr| {
            extract_own_attr(scene3d, camera + rot, attr)
                .is_some_and(|v| v.trim_start_matches('-') != "0")
        });
        if turned {
            return None;
        }
    }
    let rig = LightRig::from_name(&extract_own_attr(scene3d, light, "rig")?)?;
    let dir_60k: i32 = match extract_own_attr(scene3d, light, "dir").as_deref() {
        Some("tr") => 2_700_000,
        Some("r") => 5_400_000,
        Some("br") => 8_100_000,
        Some("b") => 10_800_000,
        Some("bl") => 13_500_000,
        Some("l") => 16_200_000,
        Some("tl") => 18_900_000,
        _ => 0,
    };
    let rev_60k = find_tag_start(&scene3d[light..], "rot")
        .and_then(|rot| extract_own_attr(scene3d, light + rot, "rev"))
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    let mut material = SurfaceMaterial::default_material();
    let mut bevel = None;
    if let Some(sp3d) = sp3d {
        let own = find_tag_start(sp3d, "sp3d")?;
        if let Some(name) = extract_own_attr(sp3d, own, "prstMaterial") {
            material = SurfaceMaterial::from_name(&name)?;
        }
        if let Some(top) = find_tag_start(sp3d, "bevelT") {
            let emu = |attr: &str| {
                extract_own_attr(sp3d, top, attr)
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(BEVEL_DEFAULT_EMU)
            };
            let preset = extract_own_attr(sp3d, top, "prst")
                .and_then(|p| BevelPreset::from_name(&p))
                .unwrap_or_else(BevelPreset::default_preset);
            let (width_emu, height_emu) = (emu("w"), emu("h"));
            if width_emu > 0 && height_emu > 0 {
                bevel = Some(Bevel3d {
                    preset,
                    width_emu,
                    height_emu,
                });
            }
        }
    }
    Some(Shape3dPaint {
        rig,
        rig_turn_60kdeg: dir_60k.wrapping_add(rev_60k).rem_euclid(21_600_000),
        material,
        bevel,
    })
}

/// One child of `p:spPr` by local name, as text.
fn sp_pr_child_markup<'a>(sp_pr_bag: &'a UnknownBag, name: &[u8]) -> Option<&'a str> {
    sp_pr_bag
        .entries()
        .iter()
        .find(|e| element_local_name(&e.bytes) == Some(name))
        .and_then(|e| std::str::from_utf8(&e.bytes).ok())
}

/// How one shape is lit, from its own `p:spPr/a:scene3d` and `a:sp3d` and from the theme effect style its `p:style/a:effectRef` names.
///
/// The two elements are inherited SEPARATELY, and neither has anything to do with the effect list. Measured on a deck whose theme carries the Office
/// theme's own third effect style -- a shadow, the `threePt` rig and a 5 pt x 2 pt circle bevel (`gen_3d_decks.py`'s `theme3d.pptx`):
///
/// * a shape with nothing of its own is bevelled and lit by the theme;
/// * an empty `a:effectLst` of its own takes the theme's shadow away and leaves the bevel and the light;
/// * an `a:scene3d` of its own (the `harsh` rig) changes the light and KEEPS the theme's bevel;
/// * an `a:sp3d` of its own (an `angle` bevel in `plastic`) replaces the theme's bevel and is lit by the theme's rig; an EMPTY `a:sp3d` of its own
///   takes the theme's bevel away and leaves a flat lit face.
#[must_use]
pub fn resolve_shape_3d(
    shape_bag: &UnknownBag,
    sp_pr_bag: &UnknownBag,
    theme_tree: Option<&RawTree>,
) -> Option<Shape3dPaint> {
    let style = theme_tree.and_then(|tree| {
        shape_style_effect_ref(shape_bag)
            .and_then(|r| find_effect_style_entry(tree, r.idx))
            .map(|entry| (tree, entry))
    });
    let from_style = |name: &[u8]| {
        style.and_then(|(tree, entry)| {
            element_child_by_local_name(tree, entry, name)
                .and_then(|node| std::str::from_utf8(tree.bytes(tree.node(node).span)).ok())
        })
    };
    let scene3d = sp_pr_child_markup(sp_pr_bag, b"scene3d").or_else(|| from_style(b"scene3d"))?;
    let sp3d = sp_pr_child_markup(sp_pr_bag, b"sp3d").or_else(|| from_style(b"sp3d"));
    shape3d_from_markup(scene3d, sp3d)
}

/// `(shape id, how it is lit)` for every shape, connector and picture of a slide that stands under an `a:scene3d` ([`resolve_shape_3d`]): a picture
/// style's bevel is the same markup on `p:pic/p:spPr`, and the picture is lit like any other fill.
#[must_use]
pub fn resolve_slide_shape3d(
    tree: &ShapeTree,
    theme_tree: Option<&RawTree>,
) -> Vec<(xenon_model::object_id::ObjectId, Shape3dPaint)> {
    fn collect(
        nodes: &[ShapeNode],
        theme_tree: Option<&RawTree>,
        out: &mut Vec<(xenon_model::object_id::ObjectId, Shape3dPaint)>,
    ) {
        for node in nodes {
            match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                    if let Some(sp_pr) = &s.sp_pr {
                        if let Some(lit) = resolve_shape_3d(&s.unknown, &sp_pr.unknown, theme_tree)
                        {
                            out.push((s.id, lit));
                        }
                    }
                }
                ShapeNode::Picture(p) => {
                    if let Some(sp_pr) = &p.sp_pr {
                        if let Some(lit) = resolve_shape_3d(&p.unknown, &sp_pr.unknown, theme_tree)
                        {
                            out.push((p.id, lit));
                        }
                    }
                }
                ShapeNode::Group(g) => collect(&g.children, theme_tree, out),
                ShapeNode::GraphicFrame(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    collect(&tree.shapes, theme_tree, &mut out);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_xml::emit::Anchor;

    #[test]
    fn parse_hex_rgb_rejects_malformed_input() {
        assert_eq!(
            parse_hex_rgb("4472C4"),
            Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4
            })
        );
        assert_eq!(parse_hex_rgb("zzzzzz"), None);
        assert_eq!(parse_hex_rgb("ABC"), None);
    }

    // -- read_font_scheme (LR-A1 step 6 / LR-REQ-28 step 4 theme slots) --

    /// Byte-for-byte this project's own real
    /// `corpus/00_smoke/one-title.pptx` theme font scheme (copied out of
    /// its raw `ppt/theme/theme1.xml`, not invented): a real major/minor
    /// latin pair plus the empty `a:ea`/`a:cs` slots PowerPoint writes.
    #[test]
    fn read_font_scheme_reads_the_real_fixtures_major_and_minor_latin_slots() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:fontScheme name="Xenon Minimal">
      <a:majorFont>
        <a:latin typeface="Calibri Light"/>
        <a:ea typeface=""/>
        <a:cs typeface=""/>
      </a:majorFont>
      <a:minorFont>
        <a:latin typeface="Calibri"/>
        <a:ea typeface=""/>
        <a:cs typeface=""/>
      </a:minorFont>
    </a:fontScheme>
  </a:themeElements>
</a:theme>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let scheme = read_font_scheme(&tree);
        assert_eq!(scheme.major_latin.as_deref(), Some("Calibri Light"));
        assert_eq!(scheme.minor_latin.as_deref(), Some("Calibri"));
    }

    /// A theme with no `a:fontScheme` at all degrades to both slots
    /// `None` rather than failing — the same best-effort posture every
    /// other reader in this module takes, and the state that reproduces
    /// the pre-theme-awareness Carlito fallback exactly.
    #[test]
    fn read_font_scheme_returns_empty_slots_when_the_theme_has_no_font_scheme() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements/>
</a:theme>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        assert_eq!(read_font_scheme(&tree), FontScheme::default());
    }

    /// An empty `@typeface` must read as "nothing authored" (`None`), not
    /// as a typeface literally named `""` — PowerPoint writes exactly this
    /// for an unset slot, so a naive reader would resolve an empty-string
    /// font name and substitute off it.
    #[test]
    fn read_font_scheme_treats_an_empty_typeface_attribute_as_absent() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:fontScheme name="t">
      <a:majorFont><a:latin typeface=""/></a:majorFont>
      <a:minorFont><a:latin typeface="Cambria"/></a:minorFont>
    </a:fontScheme>
  </a:themeElements>
</a:theme>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let scheme = read_font_scheme(&tree);
        assert_eq!(scheme.major_latin, None, "empty @typeface is not a name");
        assert_eq!(scheme.minor_latin.as_deref(), Some("Cambria"));
    }

    /// The direct-child-only scan `read_font_scheme`'s own inline comment
    /// justifies: an `a:font` script-override sibling (a legal
    /// `a:majorFont` child) must never be mistaken for the latin slot,
    /// which a recursive descent could otherwise return.
    #[test]
    fn read_font_scheme_ignores_script_override_font_siblings() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:fontScheme name="t">
      <a:majorFont>
        <a:latin typeface="Cambria"/>
        <a:font script="Grek" typeface="Times New Roman"/>
      </a:majorFont>
      <a:minorFont><a:latin typeface="Calibri"/></a:minorFont>
    </a:fontScheme>
  </a:themeElements>
</a:theme>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        assert_eq!(
            read_font_scheme(&tree).major_latin.as_deref(),
            Some("Cambria"),
            "the a:latin slot must win over an a:font script override sibling"
        );
    }

    #[test]
    fn read_color_scheme_reads_srgb_and_syscolor_fallback() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let scheme = read_color_scheme(&tree).expect("clrScheme found");
        assert_eq!(scheme.slot("dk1"), Some(Rgb { r: 0, g: 0, b: 0 }));
        assert_eq!(
            scheme.slot("lt1"),
            Some(Rgb {
                r: 255,
                g: 255,
                b: 255
            })
        );
        assert_eq!(
            scheme.slot("accent1"),
            Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4
            })
        );
        assert_eq!(scheme.slot("nonexistent"), None);
    }

    #[test]
    fn read_clr_map_reads_the_identity_mapping() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let map = read_clr_map(&tree).expect("clrMap found");
        assert_eq!(map.resolve("bg1"), Some("lt1"));
        assert_eq!(map.resolve("tx1"), Some("dk1"));
        assert_eq!(map.resolve("accent3"), Some("accent3"));
    }

    #[test]
    fn read_clr_map_reads_a_dark_slide_style_remapping() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:clrMap bg1="dk1" tx1="lt1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
</p:sldMaster>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        let map = read_clr_map(&tree).expect("clrMap found");
        assert_eq!(map.resolve("bg1"), Some("dk1"));
        assert_eq!(map.resolve("tx1"), Some("lt1"));
    }

    // -- show_master_sp (RD-BG-1's own gate on master/layout background-
    // shape compositing, `crate::render::
    // resolve_inherited_background_shapes`) --

    #[test]
    fn show_master_sp_defaults_true_when_the_attribute_is_absent() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
</p:sld>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        assert!(show_master_sp(&tree));
    }

    #[test]
    fn show_master_sp_is_false_only_for_the_literal_zero_value() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" showMasterSp="0">
  <p:cSld><p:spTree/></p:cSld>
</p:sld>"#;
        let tree = RawTree::parse(xml, &XmlLimits::default()).expect("parses");
        assert!(!show_master_sp(&tree));
    }

    #[test]
    fn show_master_sp_is_true_for_an_explicit_one_and_for_slidelayout_roots() {
        let explicit_one = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" showMasterSp="1">
  <p:cSld><p:spTree/></p:cSld>
</p:sld>"#;
        let tree = RawTree::parse(explicit_one, &XmlLimits::default()).expect("parses");
        assert!(show_master_sp(&tree));

        // Same attribute, same reader, on a slideLayout root -- this
        // function reads whatever root element it is handed, matching
        // ECMA-376's own `CT_SlideLayout@showMasterSp` (a separate,
        // independent gate `crate::render::resolve_slide_scene_with_theme`
        // also consults).
        let layout_zero = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" showMasterSp="0">
  <p:cSld><p:spTree/></p:cSld>
</p:sldLayout>"#;
        let tree = RawTree::parse(layout_zero, &XmlLimits::default()).expect("parses");
        assert!(!show_master_sp(&tree));
    }

    fn scheme_and_map() -> (ColorScheme, ClrMap) {
        let mut scheme = ColorScheme::default();
        scheme.rgb[0] = Some(Rgb { r: 0, g: 0, b: 0 }); // dk1
        scheme.rgb[1] = Some(Rgb {
            r: 255,
            g: 255,
            b: 255,
        }); // lt1
        scheme.rgb[4] = Some(Rgb {
            r: 0x44,
            g: 0x72,
            b: 0xC4,
        }); // accent1
        let mut map = ClrMap::default();
        map.target_slot[0] = Some("lt1"); // bg1 -> lt1
        map.target_slot[1] = Some("dk1"); // tx1 -> dk1
        map.target_slot[4] = Some("accent1"); // accent1 -> accent1 (the common identity mapping)
        (scheme, map)
    }

    #[test]
    fn resolve_scheme_color_name_maps_bg_tx_through_clr_map() {
        let (scheme, map) = scheme_and_map();
        assert_eq!(
            resolve_scheme_color_name("bg1", &map, &scheme),
            Some(Rgb {
                r: 255,
                g: 255,
                b: 255
            })
        );
        assert_eq!(
            resolve_scheme_color_name("tx1", &map, &scheme),
            Some(Rgb { r: 0, g: 0, b: 0 })
        );
    }

    #[test]
    fn resolve_scheme_color_name_resolves_direct_only_slot_names_without_the_map() {
        // dk1/lt1/dk2/lt2 are NOT clrMap attribute names (only
        // bg1/tx1/bg2/tx2/accent1-6/hlink/folHlink are) -- they resolve
        // straight from the scheme, with no clrMap entry required at all.
        let scheme = {
            let mut s = ColorScheme::default();
            s.rgb[0] = Some(Rgb { r: 1, g: 2, b: 3 }); // dk1
            s
        };
        let map = ClrMap::default(); // deliberately empty -- must not be consulted
        assert_eq!(
            resolve_scheme_color_name("dk1", &map, &scheme),
            Some(Rgb { r: 1, g: 2, b: 3 })
        );
    }

    #[test]
    fn resolve_scheme_color_name_routes_accent_through_the_map_not_directly() {
        // accent1 IS a clrMap attribute name (unlike dk1/lt1/dk2/lt2), so
        // it must be resolved via the map's target slot, not treated as
        // already being a scheme slot name that bypasses the map.
        let (scheme, map) = scheme_and_map();
        assert_eq!(
            resolve_scheme_color_name("accent1", &map, &scheme),
            Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4
            })
        );
    }

    #[test]
    fn resolve_scheme_color_name_rejects_phclr_and_unknown_names() {
        let (scheme, map) = scheme_and_map();
        assert_eq!(resolve_scheme_color_name("phClr", &map, &scheme), None);
        assert_eq!(resolve_scheme_color_name("bogus", &map, &scheme), None);
    }

    fn bag_with(xml: &[u8]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        bag.push(Anchor::AtStart, xml.to_vec());
        bag
    }

    #[test]
    fn shape_solid_fill_reads_scheme_color() {
        let bag = bag_with(br#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#);
        assert_eq!(
            shape_solid_fill(&bag),
            Some(FillRef {
                base: FillColorRef::Scheme("accent1".to_string()),
                transforms: vec![],
            })
        );
    }

    #[test]
    fn shape_solid_fill_reads_srgb_color() {
        let bag = bag_with(br#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#);
        assert_eq!(
            shape_solid_fill(&bag),
            Some(FillRef {
                base: FillColorRef::Srgb(Rgb { r: 255, g: 0, b: 0 }),
                transforms: vec![],
            })
        );
    }

    #[test]
    fn shape_solid_fill_reads_sys_and_prst_and_transform_chain() {
        let sys_bag = bag_with(
            br#"<a:solidFill><a:sysClr val="windowText" lastClr="112233"/></a:solidFill>"#,
        );
        assert_eq!(
            shape_solid_fill(&sys_bag),
            Some(FillRef {
                base: FillColorRef::Srgb(Rgb {
                    r: 0x11,
                    g: 0x22,
                    b: 0x33
                }),
                transforms: vec![],
            })
        );

        let prst_bag = bag_with(br#"<a:solidFill><a:prstClr val="red"/></a:solidFill>"#);
        assert_eq!(
            shape_solid_fill(&prst_bag),
            Some(FillRef {
                base: FillColorRef::Srgb(Rgb { r: 255, g: 0, b: 0 }),
                transforms: vec![],
            })
        );

        let chain_bag = bag_with(
            br#"<a:solidFill><a:schemeClr val="accent1"><a:lumMod val="40000"/><a:lumOff val="60000"/></a:schemeClr></a:solidFill>"#,
        );
        assert_eq!(
            shape_solid_fill(&chain_bag),
            Some(FillRef {
                base: FillColorRef::Scheme("accent1".to_string()),
                transforms: vec![
                    ColorTransformOp::LumMod(40_000),
                    ColorTransformOp::LumOff(60_000)
                ],
            })
        );
    }

    #[test]
    fn shape_solid_fill_ignores_unrelated_bag_entries() {
        let mut bag = UnknownBag::new();
        bag.push(
            Anchor::AtStart,
            br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#.to_vec(),
        );
        bag.push(
            Anchor::AfterTyped(0),
            br#"<a:ln><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#.to_vec(),
        );
        // No top-level solidFill entry -- the a:ln's own nested solidFill
        // must not be mistaken for the shape's own fill.
        assert_eq!(shape_solid_fill(&bag), None);
    }

    // -- lst_style_level_solid_fill / resolve_lst_style_level_color --

    /// The real `poi_themes.pptx` slide1 fixture: `ppt/slideLayouts/
    /// slideLayout1.xml`'s own `subTitle idx="1"` placeholder's
    /// `a:lstStyle/a:lvl1pPr/a:defRPr/a:solidFill` verbatim (`<a:schemeClr
    /// val="tx1"><a:tint val="75000"/></a:schemeClr>` — real PowerPoint's
    /// own muted-gray subtitle color, previously unreachable).
    #[test]
    fn lst_style_level_solid_fill_reads_the_real_poi_themes_subtitle_entry() {
        let bag = bag_with(
            br#"<a:lstStyle><a:lvl1pPr marL="0" indent="0" algn="ctr"><a:buNone/><a:defRPr><a:solidFill><a:schemeClr val="tx1"><a:tint val="75000"/></a:schemeClr></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle>"#,
        );
        assert_eq!(
            lst_style_level_solid_fill(&bag, 0),
            Some(FillRef {
                base: FillColorRef::Scheme("tx1".to_string()),
                transforms: vec![ColorTransformOp::Tint(75_000)],
            })
        );
    }

    /// A level with no matching `a:lvlNpPr` entry at all (here, level 1 =
    /// `a:lvl2pPr`, absent from a `<a:lstStyle>` that only authors
    /// `a:lvl1pPr`) resolves to `None` -- "nothing to inherit at this
    /// level", never a fabricated fallback to a different level's entry.
    #[test]
    fn lst_style_level_solid_fill_none_when_the_level_has_no_entry() {
        let bag = bag_with(
            br#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle>"#,
        );
        assert_eq!(lst_style_level_solid_fill(&bag, 1), None);
    }

    /// An empty, self-closing `<a:lstStyle/>` (the real `poi_themes.pptx`
    /// slide1's own two placeholder shapes' own `p:txBody`, and its
    /// layout's `ctrTitle` placeholder too -- see this module's own
    /// `resolve_lst_style_level_color`) has no `a:lvlNpPr` child to find
    /// at all -- `None`, not a panic on the missing nested search.
    #[test]
    fn lst_style_level_solid_fill_none_when_lst_style_is_self_closing() {
        let bag = bag_with(br#"<a:lstStyle/>"#);
        assert_eq!(lst_style_level_solid_fill(&bag, 0), None);
    }

    /// A shape with no `a:lstStyle` child in its bag at all (only unrelated
    /// entries) -- `None`, same "absent means absent" posture
    /// [`shape_solid_fill_ignores_unrelated_bag_entries`] proves for the
    /// sibling `a:solidFill` reader.
    #[test]
    fn lst_style_level_solid_fill_none_when_bag_has_no_lst_style_at_all() {
        let bag = bag_with(br#"<a:bodyPr/>"#);
        assert_eq!(lst_style_level_solid_fill(&bag, 0), None);
    }

    #[test]
    fn resolve_def_rpr_color_in_reads_a_paragraphs_own_ppr_def_rpr() {
        let (scheme, map) = scheme_and_map();
        // The exact `a:pPr/a:defRPr` span `Test_Examples/pptx/
        // poi_bug63290.pptx` slide1 authors (its bag entry is the
        // `a:defRPr` element itself, so the span opens with it).
        let def_rpr = r#"<a:defRPr lang="de-DE" sz="4000" dirty="0" err="1" smtClean="0"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:defRPr>"#;
        assert_eq!(
            resolve_def_rpr_color_in(def_rpr, &map, &scheme),
            Some(ResolvedColor {
                r: 0xFF,
                g: 0x00,
                b: 0x00,
                a: 255
            })
        );
    }

    #[test]
    fn resolve_def_rpr_color_in_applies_the_lr_a2_transform_chain() {
        let (scheme, map) = scheme_and_map();
        // A scheme color plus its own transform op -- proves this shares
        // `resolve_lst_style_level_color`'s composition, not just a raw
        // base-color read.
        let def_rpr = r#"<a:defRPr sz="1800"><a:solidFill><a:schemeClr val="accent1"><a:lumMod val="50000"/></a:schemeClr></a:solidFill></a:defRPr>"#;
        let base = resolve_scheme_color_name("accent1", &map, &scheme).expect("accent1 resolves");
        let expected = apply_color_transforms(
            (base.r, base.g, base.b),
            &[ColorTransformOp::LumMod(50_000)],
        );
        assert_eq!(resolve_def_rpr_color_in(def_rpr, &map, &scheme), Some(expected));
        assert_ne!(
            resolve_def_rpr_color_in(def_rpr, &map, &scheme),
            Some(ResolvedColor {
                r: base.r,
                g: base.g,
                b: base.b,
                a: 255
            }),
            "must not be the untransformed base color"
        );
    }

    #[test]
    fn resolve_def_rpr_color_in_none_when_there_is_nothing_to_read() {
        let (scheme, map) = scheme_and_map();
        // No a:defRPr at all; a size-only a:defRPr (no a:solidFill); and a
        // self-closing one -- all "this tier says nothing", never a
        // fabricated color.
        for span in [
            r#"<a:pPr algn="ctr"/>"#,
            r#"<a:defRPr sz="4000"/>"#,
            r#"<a:defRPr sz="4000"></a:defRPr>"#,
        ] {
            assert_eq!(resolve_def_rpr_color_in(span, &map, &scheme), None, "{span}");
        }
    }

    /// A deeper level (`a:lvl3pPr` = 0-based level 2) resolves its own
    /// distinct color, not level 1's -- proof `lvl_ppr_tag_name` picks the
    /// exact requested level, not just "the first level found".
    #[test]
    fn lst_style_level_solid_fill_reads_the_exact_requested_level() {
        let bag = bag_with(
            br#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="111111"/></a:solidFill></a:defRPr></a:lvl1pPr><a:lvl3pPr><a:defRPr><a:solidFill><a:srgbClr val="333333"/></a:solidFill></a:defRPr></a:lvl3pPr></a:lstStyle>"#,
        );
        assert_eq!(
            lst_style_level_solid_fill(&bag, 2),
            Some(FillRef {
                base: FillColorRef::Srgb(Rgb {
                    r: 0x33,
                    g: 0x33,
                    b: 0x33
                }),
                transforms: vec![],
            })
        );
    }

    #[test]
    fn resolve_lst_style_level_color_applies_the_transform_chain_end_to_end() {
        let (scheme, map) = scheme_and_map();
        // tx1 -> dk1 -> rgb(0,0,0) via `scheme_and_map`'s own identity-ish
        // mapping; a 50% tint of black is a mid-gray, the exact
        // `apply_color_transforms` computation this assertion reuses
        // rather than hand-deriving, same discipline
        // `resolve_run_color_full_applies_the_direct_runs_own_transform_chain`
        // (xenon_core::text) already established for this pattern.
        let bag = bag_with(
            br#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:schemeClr val="tx1"><a:tint val="50000"/></a:schemeClr></a:solidFill></a:defRPr></a:lvl1pPr></a:lstStyle>"#,
        );
        let expected = apply_color_transforms((0, 0, 0), &[ColorTransformOp::Tint(50_000)]);
        assert_eq!(resolve_lst_style_level_color(&bag, 0, &map, &scheme), Some(expected));
        assert_ne!(
            expected,
            ResolvedColor { r: 0, g: 0, b: 0, a: 255 },
            "a real 50% tint must actually lighten black, not resolve to the untransformed base"
        );
    }

    // -- master_tx_style_solid_fill / resolve_master_tx_style_color --

    /// Wraps `tx_styles_xml` (a full `<p:txStyles>...</p:txStyles>` span)
    /// in a minimal, otherwise-empty `p:sldMaster` root, the same "just
    /// enough of the real element shape to exercise the reader" posture
    /// [`fixture_clr_map`] (`xenon_core::text`'s own test module) already
    /// takes for `p:clrMap`.
    fn master_tree_with(tx_styles_xml: &[u8]) -> RawTree {
        let mut xml: Vec<u8> = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree/></p:cSld>"#
            .to_vec();
        xml.extend_from_slice(tx_styles_xml);
        xml.extend_from_slice(b"</p:sldMaster>");
        RawTree::parse(&xml, &XmlLimits::default()).expect("parses")
    }

    /// `Test_Examples/pptx/poi_2411-Performance_Up.pptx`'s own real
    /// `ppt/slideMasters/slideMaster1.xml` `<p:titleStyle><a:lvl1pPr
    /// algn="ctr" ...><a:defRPr sz="4400"><a:solidFill><a:srgbClr
    /// val="276288"/>` verbatim — real PowerPoint's own teal/blue title
    /// color, previously unreachable by any resolver in this crate (see
    /// this function's own doc comment for the full root-cause account).
    #[test]
    fn master_tx_style_solid_fill_reads_the_real_poi_2411_title_style_entry() {
        let master = master_tree_with(
            br#"<p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="4400"><a:solidFill><a:srgbClr val="276288"/></a:solidFill></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle/><p:otherStyle/></p:txStyles>"#,
        );
        assert_eq!(
            master_tx_style_solid_fill(&master, Some("title"), 0),
            Some(FillRef {
                base: FillColorRef::Srgb(Rgb {
                    r: 0x27,
                    g: 0x62,
                    b: 0x88
                }),
                transforms: vec![],
            })
        );
    }

    /// The type-keyed lookup actually distinguishes `titleStyle` from
    /// `bodyStyle` — not just "any txStyles entry at this level" — proven
    /// with two genuinely different colors, the same distinguishing
    /// technique `render_e2e.rs`'s own `..._type_keyed_lookup...` real-
    /// master test uses for the sibling size tier.
    #[test]
    fn master_tx_style_solid_fill_distinguishes_title_from_body() {
        let master = master_tree_with(
            br#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="111111"/></a:solidFill></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="222222"/></a:solidFill></a:defRPr></a:lvl1pPr></p:bodyStyle><p:otherStyle/></p:txStyles>"#,
        );
        assert_eq!(
            master_tx_style_solid_fill(&master, Some("title"), 0).map(|f| f.base),
            Some(FillColorRef::Srgb(Rgb {
                r: 0x11,
                g: 0x11,
                b: 0x11
            }))
        );
        assert_eq!(
            master_tx_style_solid_fill(&master, Some("body"), 0).map(|f| f.base),
            Some(FillColorRef::Srgb(Rgb {
                r: 0x22,
                g: 0x22,
                b: 0x22
            }))
        );
        // An absent `@type` is ECMA's own "a body-typed placeholder by
        // default" rule -- must resolve `bodyStyle`, not `otherStyle`.
        assert_eq!(
            master_tx_style_solid_fill(&master, None, 0).map(|f| f.base),
            Some(FillColorRef::Srgb(Rgb {
                r: 0x22,
                g: 0x22,
                b: 0x22
            }))
        );
    }

    /// A master with no `p:txStyles` element at all (a real, common case —
    /// `corpus/00_smoke/one-title.pptx`'s own master, the hundredth run's
    /// own doc comment already establishes) resolves `None`, never a
    /// panic on the missing top-level search.
    #[test]
    fn master_tx_style_solid_fill_none_when_no_txstyles_at_all() {
        let master = master_tree_with(b"");
        assert_eq!(master_tx_style_solid_fill(&master, Some("title"), 0), None);
    }

    /// A level with no matching `a:lvlNpPr` entry (level 1 requested, only
    /// `a:lvl1pPr` authored) resolves `None` -- "nothing to inherit at
    /// this level", the same posture [`lst_style_level_solid_fill_none_
    /// when_the_level_has_no_entry`] already establishes one tier in.
    #[test]
    fn master_tx_style_solid_fill_none_when_the_level_has_no_entry() {
        let master = master_tree_with(
            br#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="111111"/></a:solidFill></a:defRPr></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        assert_eq!(master_tx_style_solid_fill(&master, Some("title"), 1), None);
    }

    #[test]
    fn resolve_master_tx_style_color_applies_the_transform_chain_end_to_end() {
        let (scheme, map) = scheme_and_map();
        let master = master_tree_with(
            br#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:schemeClr val="tx1"><a:tint val="50000"/></a:schemeClr></a:solidFill></a:defRPr></a:lvl1pPr></p:titleStyle></p:txStyles>"#,
        );
        let expected = apply_color_transforms((0, 0, 0), &[ColorTransformOp::Tint(50_000)]);
        assert_eq!(
            resolve_master_tx_style_color(&master, Some("title"), 0, &map, &scheme),
            Some(expected)
        );
        assert_ne!(
            expected,
            ResolvedColor {
                r: 0,
                g: 0,
                b: 0,
                a: 255
            },
            "a real 50% tint must actually lighten black, not resolve to the untransformed base"
        );
    }

    // -- default_text_style_solid_fill / default_text_style_color --

    /// [`master_tree_with`]'s `p:presentation`/`p:defaultTextStyle`
    /// counterpart -- same minimal-wrapper shape, for this tier's own
    /// tests (`crate::text::tests::presentation_tree_with_default_text_style`
    /// duplicates this again, one module-privacy boundary further out --
    /// same tradeoff `master_tree_with`'s own doc comment already takes).
    fn presentation_tree_with(default_text_style_xml: &[u8]) -> RawTree {
        let mut xml: Vec<u8> = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">"#
            .to_vec();
        xml.extend_from_slice(default_text_style_xml);
        xml.extend_from_slice(b"</p:presentation>");
        RawTree::parse(&xml, &XmlLimits::default()).expect("parses")
    }

    /// `Test_Examples/pptx/lo_sd_tdf123684.pptx`'s own real
    /// `ppt/presentation.xml` `<p:defaultTextStyle><a:lvl1pPr algn="l">
    /// <a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/>` verbatim
    /// (minus the sibling `a:lvl2pPr`..`a:lvl9pPr` entries, irrelevant at
    /// level 0) -- this deck's own non-placeholder `TextBox 3` color,
    /// previously unreachable by any resolver in this crate (see this
    /// function's own doc comment for the full root-cause account).
    #[test]
    fn default_text_style_solid_fill_reads_the_real_lo_sd_tdf123684_entry() {
        let presentation = presentation_tree_with(
            br#"<p:defaultTextStyle><a:lvl1pPr marL="0" algn="l"><a:defRPr sz="1800" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        assert_eq!(
            default_text_style_solid_fill(&presentation, 0),
            Some(FillRef {
                base: FillColorRef::Scheme("tx1".to_string()),
                transforms: vec![],
            })
        );
    }

    /// A presentation part with no `p:defaultTextStyle` element at all (a
    /// real, common case -- most decks in this corpus never explicitly
    /// override PowerPoint's own built-in default) resolves `None`, never
    /// a panic on the missing top-level search -- same posture
    /// [`master_tx_style_solid_fill_none_when_no_txstyles_at_all`] already
    /// establishes for its own master-tier sibling.
    #[test]
    fn default_text_style_solid_fill_none_when_no_default_text_style_at_all() {
        let presentation = presentation_tree_with(b"");
        assert_eq!(default_text_style_solid_fill(&presentation, 0), None);
    }

    /// A level with no matching `a:lvlNpPr` entry (level 1 requested, only
    /// `a:lvl1pPr` authored) resolves `None` -- "nothing to inherit at
    /// this level", same posture
    /// [`master_tx_style_solid_fill_none_when_the_level_has_no_entry`]
    /// already establishes for its own master-tier sibling.
    #[test]
    fn default_text_style_solid_fill_none_when_the_level_has_no_entry() {
        let presentation = presentation_tree_with(
            br#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="111111"/></a:solidFill></a:defRPr></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        assert_eq!(default_text_style_solid_fill(&presentation, 1), None);
    }

    #[test]
    fn default_text_style_color_applies_the_transform_chain_end_to_end() {
        let (scheme, map) = scheme_and_map();
        let presentation = presentation_tree_with(
            br#"<p:defaultTextStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:schemeClr val="tx1"><a:tint val="50000"/></a:schemeClr></a:solidFill></a:defRPr></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        let expected = apply_color_transforms((0, 0, 0), &[ColorTransformOp::Tint(50_000)]);
        assert_eq!(
            default_text_style_color(&presentation, 0, &map, &scheme),
            Some(expected)
        );
        assert_ne!(
            expected,
            ResolvedColor {
                r: 0,
                g: 0,
                b: 0,
                a: 255
            },
            "a real 50% tint must actually lighten black, not resolve to the untransformed base"
        );
    }

    /// The real fixture, end to end: `Test_Examples/pptx/
    /// lo_sd_tdf123684.pptx` slide1's own `p:defaultTextStyle` color
    /// (`<a:schemeClr val="tx1"/>`, no transform), resolved through this
    /// deck's own real, inverted `p:clrMap` (`bg1="dk1" tx1="lt1"` --
    /// [`read_clr_map_reads_a_dark_slide_style_remapping`]'s own identical
    /// mapping) and its "Ion" theme's own `lt1` slot (`FFFFFF`) -- white,
    /// the exact color real PowerPoint renders this slide's six "Test"
    /// runs. Deliberately NOT `tx1`'s usual dk1/black
    /// ([`default_text_style_color_applies_the_transform_chain_end_to_end`]'s
    /// own `scheme_and_map` mapping) -- this test's whole point is the
    /// inverted mapping still resolving correctly through this tier.
    #[test]
    fn default_text_style_color_matches_the_lo_sd_tdf123684_fixture() {
        let mut scheme = ColorScheme::default();
        scheme.rgb[1] = Some(Rgb {
            r: 0xFF,
            g: 0xFF,
            b: 0xFF,
        }); // lt1 (the Ion theme's own real value)
        let mut map = ClrMap::default();
        map.target_slot[1] = Some("lt1"); // tx1 -> lt1, this deck's own inverted mapping
        let presentation = presentation_tree_with(
            br#"<p:defaultTextStyle><a:lvl1pPr algn="l"><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:defaultTextStyle>"#,
        );
        assert_eq!(
            default_text_style_color(&presentation, 0, &map, &scheme),
            Some(ResolvedColor {
                r: 0xFF,
                g: 0xFF,
                b: 0xFF,
                a: 255
            }),
            "tx1, through this deck's own inverted clrMap, must resolve white -- \
             the real fixture's own previously-black \"Test\" runs"
        );
    }

    #[test]
    fn resolve_shape_fill_end_to_end_scheme_and_srgb() {
        let (scheme, map) = scheme_and_map();
        let scheme_bag = bag_with(br#"<a:solidFill><a:schemeClr val="bg1"/></a:solidFill>"#);
        assert_eq!(
            resolve_shape_fill(&scheme_bag, &map, &scheme),
            Some(ResolvedColor {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            })
        );
        let srgb_bag = bag_with(br#"<a:solidFill><a:srgbClr val="123456"/></a:solidFill>"#);
        assert_eq!(
            resolve_shape_fill(&srgb_bag, &map, &scheme),
            Some(ResolvedColor {
                r: 0x12,
                g: 0x34,
                b: 0x56,
                a: 255,
            })
        );
    }

    #[test]
    fn resolve_shape_fill_applies_the_transform_chain() {
        // schemeClr accent1 (theme 4472C4) + lumMod 40000 + lumOff 60000
        // -> B4C7E7, the spec04 vector this run's transform pipeline is
        // pinned against directly (xenon_layout::color's own suite has
        // the full vector table); here it's exercised end-to-end through
        // the raw-XML read path, not just the pure math function.
        let (scheme, map) = scheme_and_map();
        let bag = bag_with(
            br#"<a:solidFill><a:schemeClr val="accent1"><a:lumMod val="40000"/><a:lumOff val="60000"/></a:schemeClr></a:solidFill>"#,
        );
        let resolved = resolve_shape_fill(&bag, &map, &scheme).expect("resolves");
        assert_eq!(
            (resolved.r, resolved.g, resolved.b, resolved.a),
            (0xB4, 0xC7, 0xE7, 255)
        );
    }

    // ---- a:gradFill (direct, a:lin only) --------------------------------

    #[test]
    fn shape_grad_fill_reads_two_stops_and_angle() {
        let bag = bag_with(
            concat!(
                r#"<a:gradFill rotWithShape="1"><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="4472C4"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                r#"</a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>"#,
            )
            .as_bytes(),
        );
        assert_eq!(
            shape_grad_fill(&bag),
            Some(GradientFill {
                stops: vec![
                    GradientStop {
                        pos: 0,
                        fill: FillRef {
                            base: FillColorRef::Srgb(Rgb {
                                r: 0x44,
                                g: 0x72,
                                b: 0xC4
                            }),
                            transforms: vec![],
                        },
                    },
                    GradientStop {
                        pos: 100_000,
                        fill: FillRef {
                            base: FillColorRef::Srgb(Rgb {
                                r: 0xFF,
                                g: 0xFF,
                                b: 0xFF
                            }),
                            transforms: vec![],
                        },
                    },
                ],
                angle_60000ths: 5_400_000,
                scaled: false,
            })
        );
    }

    #[test]
    fn shape_grad_fill_defaults_angle_to_zero_when_lin_has_no_ang() {
        let bag = bag_with(
            concat!(
                r#"<a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                r#"</a:gsLst><a:lin/></a:gradFill>"#,
            )
            .as_bytes(),
        );
        assert_eq!(shape_grad_fill(&bag).map(|g| g.angle_60000ths), Some(0));
    }

    #[test]
    fn shape_grad_fill_none_for_absent_gradfill_or_fewer_than_two_stops() {
        assert_eq!(shape_grad_fill(&UnknownBag::new()), None);
        let one_stop = bag_with(
            concat!(
                r#"<a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
                r#"</a:gsLst><a:lin ang="0"/></a:gradFill>"#,
            )
            .as_bytes(),
        );
        assert_eq!(
            shape_grad_fill(&one_stop),
            None,
            "spec05.tex's own edge case (1 stop = solid) is a deliberately \
             unhandled rare pattern this slice leaves unresolved"
        );
    }

    #[test]
    fn shape_grad_fill_none_for_a_path_gradient_not_linear() {
        let bag = bag_with(concat!(
            r#"<a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
            r#"</a:gsLst><a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill>"#,
        ).as_bytes());
        assert_eq!(
            shape_grad_fill(&bag),
            None,
            "radial/rect/shape path gradients are a deferred, separate ticket"
        );
    }

    #[test]
    fn resolve_shape_gradient_fill_resolves_colors_and_sorts_out_of_order_stops() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4
                                              // Authored out of pos order (100000 before 0) -- must still sort
                                              // ascending, per spec05.tex's own step 1.
        let bag = bag_with(
            concat!(
                r#"<a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                r#"<a:gs pos="0"><a:schemeClr val="accent1"/></a:gs>"#,
                r#"</a:gsLst><a:lin ang="5400000"/></a:gradFill>"#,
            )
            .as_bytes(),
        );
        let grad = resolve_shape_gradient_fill(&bag, &map, &scheme).expect("resolves");
        assert_eq!(grad.angle_60000ths, 5_400_000);
        assert_eq!(grad.stops.len(), 2);
        assert_eq!(grad.stops[0].pos, 0);
        assert_eq!(
            (
                grad.stops[0].color.r,
                grad.stops[0].color.g,
                grad.stops[0].color.b
            ),
            (0x44, 0x72, 0xC4)
        );
        assert_eq!(grad.stops[1].pos, 100_000);
        assert_eq!(
            (
                grad.stops[1].color.r,
                grad.stops[1].color.g,
                grad.stops[1].color.b
            ),
            (0xFF, 0xFF, 0xFF)
        );
    }

    #[test]
    fn resolve_shape_gradient_fill_none_when_a_stop_color_fails_to_resolve() {
        let (scheme, map) = scheme_and_map();
        let bag = bag_with(
            concat!(
                r#"<a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="0"><a:schemeClr val="notAScheme"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                r#"</a:gsLst><a:lin ang="0"/></a:gradFill>"#,
            )
            .as_bytes(),
        );
        assert_eq!(resolve_shape_gradient_fill(&bag, &map, &scheme), None);
    }

    /// The legacy `a:gamma`/`a:invGamma` wrapper is a colour transform and nothing else: this is the `poi_45541` family's master fill, eased because it is a
    /// two-colour gradient ([`gradient_interpolation_of`]), with its wrapped stop resolving to the colour the transform chain says -- `0066CC` shaded by
    /// 46.275% in gamma space is `002F5E`.
    #[test]
    fn resolve_shape_gradient_fill_eases_the_45541_two_colour_gradient_and_shades_its_wrapped_stop()
    {
        let (scheme, map) = scheme_and_map();
        let bag = bag_with(
            concat!(
                r#"<a:gradFill rotWithShape="0"><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="0066CC"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="0066CC"><a:gamma/><a:shade val="46275"/><a:invGamma/></a:srgbClr></a:gs>"#,
                r#"</a:gsLst><a:lin ang="5400000" scaled="1"/></a:gradFill>"#,
            )
            .as_bytes(),
        );
        let grad = resolve_shape_gradient_fill(&bag, &map, &scheme).expect("resolves");
        assert_eq!(grad.interpolation, GradientInterpolation::GammaSigma);
        assert!(grad.scaled, "the fill authors scaled=\"1\"");
        let end = grad.stops[1].color;
        assert_eq!((end.r, end.g, end.b), (0x00, 0x2F, 0x5E));
    }

    /// Three colours are the straight sRGB blend, whatever their stops carry: bare `a:shade` / `a:tint` (the stock Office theme's `fillStyleLst`,
    /// `poi_backgrounds`' three-stop ramp, to within a code value in PowerPoint's own export) AND the legacy `a:gamma` wrapper, which this engine once took
    /// for the mark of the eased blend. PowerPoint's own picture of a wrapped three-colour gradient (`gen_gradient_law_decks.py`, `three_gamma_wrapped`) is
    /// the straight blend to 0.35 grey levels and 6 to 27 from the eased one.
    #[test]
    fn resolve_shape_gradient_fill_leaves_a_three_colour_gradient_on_plain_srgb_wrapper_or_not() {
        let (scheme, map) = scheme_and_map();
        for stop in [
            r#"<a:srgbClr val="0066CC"/>"#,
            r#"<a:srgbClr val="0066CC"><a:shade val="46275"/></a:srgbClr>"#,
            r#"<a:srgbClr val="0066CC"><a:tint val="45000"/><a:satMod val="160000"/></a:srgbClr>"#,
            r#"<a:srgbClr val="0066CC"><a:gamma/></a:srgbClr>"#,
            r#"<a:srgbClr val="0066CC"><a:invGamma/></a:srgbClr>"#,
            r#"<a:srgbClr val="0066CC"><a:gamma/><a:shade val="50000"/><a:invGamma/></a:srgbClr>"#,
        ] {
            let xml = format!(
                concat!(
                    r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                    r#"<a:gs pos="50000"><a:srgbClr val="808080"/></a:gs>"#,
                    r#"<a:gs pos="100000">{}</a:gs></a:gsLst><a:lin ang="0"/></a:gradFill>"#,
                ),
                stop
            );
            let grad = resolve_shape_gradient_fill(&bag_with(xml.as_bytes()), &map, &scheme)
                .expect("resolves");
            assert_eq!(grad.interpolation, GradientInterpolation::Srgb, "{stop}");
            assert!(!grad.scaled, "no scaled attribute is not scaled");
        }
    }

    /// The MIRRORED two-colour gradient: three stops, the outer two at the two ends carrying one colour, the third anywhere between. PowerPoint eases each
    /// half (`gen_gradient_law_decks.py`: the middle at 40, 50 and 55% all follow the S-curve to half a grey level; `poi_aascu...5864` slide 32's
    /// `000076 / 0000FF / 000076` backdrop is this, 13 levels from the straight blend). Not a mirrored one whose ends are not the gradient's ends, nor a
    /// nearly mirrored one: those measure straight.
    #[test]
    fn a_mirrored_two_colour_gradient_is_eased_and_only_an_exact_one() {
        let (scheme, map) = scheme_and_map();
        let interpolation = |stops: &str| {
            let xml = format!(
                r#"<a:gradFill><a:gsLst>{stops}</a:gsLst><a:lin ang="5400000" scaled="1"/></a:gradFill>"#
            );
            resolve_shape_gradient_fill(&bag_with(xml.as_bytes()), &map, &scheme)
                .expect("resolves")
                .interpolation
        };
        let stop = |pos: u32, colour: &str| format!(r#"<a:gs pos="{pos}">{colour}</a:gs>"#);
        let navy = r#"<a:srgbClr val="000076"/>"#;
        let blue = r#"<a:srgbClr val="0000FF"/>"#;
        for middle in [40_000, 50_000, 55_000, 1_000, 99_000] {
            assert_eq!(
                interpolation(&[stop(0, navy), stop(middle, blue), stop(100_000, navy)].concat()),
                GradientInterpolation::GammaSigma,
                "middle at {middle}"
            );
        }
        // in any document order, and with the colour written through a scheme slot and a transform chain
        assert_eq!(
            interpolation(&[stop(50_000, blue), stop(100_000, navy), stop(0, navy)].concat()),
            GradientInterpolation::GammaSigma
        );
        let tinted = r#"<a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr>"#;
        assert_eq!(
            interpolation(&[stop(0, tinted), stop(50_000, blue), stop(100_000, tinted)].concat()),
            GradientInterpolation::GammaSigma
        );
        for (what, stops) in [
            (
                "the outer stops are not the ends",
                [stop(10_000, navy), stop(50_000, blue), stop(90_000, navy)].concat(),
            ),
            (
                "nearly the same colour",
                [
                    stop(0, navy),
                    stop(50_000, blue),
                    stop(100_000, r#"<a:srgbClr val="000077"/>"#),
                ]
                .concat(),
            ),
            (
                "the same colour through another tint",
                [
                    stop(0, tinted),
                    stop(50_000, blue),
                    stop(
                        100_000,
                        r#"<a:schemeClr val="accent1"><a:tint val="41000"/></a:schemeClr>"#,
                    ),
                ]
                .concat(),
            ),
            (
                "a palindrome of five",
                [
                    stop(0, navy),
                    stop(25_000, blue),
                    stop(50_000, navy),
                    stop(75_000, blue),
                    stop(100_000, navy),
                ]
                .concat(),
            ),
        ] {
            assert_eq!(interpolation(&stops), GradientInterpolation::Srgb, "{what}");
        }
    }

    /// `a:lin@scaled` is read wherever a linear gradient is: a shape's own fill, a slide background, a theme style entry reached through `a:fillRef`, and a
    /// direct `a:lin` that keeps the style's stops. Absent is unscaled ([`lin_is_scaled`] has what PowerPoint does with it).
    #[test]
    fn a_linear_gradients_scaled_flag_is_read_at_every_source() {
        let (scheme, map) = scheme_and_map();
        let fill = |lin: &str| {
            let xml = format!(
                r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst>{lin}</a:gradFill>"#
            );
            resolve_shape_gradient_fill(&bag_with(xml.as_bytes()), &map, &scheme).expect("resolves")
        };
        assert!(fill(r#"<a:lin ang="2700000" scaled="1"/>"#).scaled);
        assert!(fill(r#"<a:lin scaled="true" ang="2700000"/>"#).scaled);
        assert!(!fill(r#"<a:lin ang="2700000" scaled="0"/>"#).scaled);
        assert!(!fill(r#"<a:lin ang="2700000"/>"#).scaled);
        let background = |lin: &str| {
            let sld = parse_bytes(&sld_with_bg(&format!(
                r#"<p:bg><p:bgPr><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="0066CC"/></a:gs><a:gs pos="50000"><a:srgbClr val="00488F"/></a:gs><a:gs pos="100000"><a:srgbClr val="002F5E"/></a:gs></a:gsLst>{lin}</a:gradFill></p:bgPr></p:bg>"#
            )));
            match resolve_slide_background_gradient(&sld, None, None, None, &map, &scheme)
                .expect("resolves")
            {
                ResolvedBgGradient::Linear(resolved) => resolved.scaled,
                ResolvedBgGradient::Path(_) => panic!("a linear background"),
            }
        };
        assert!(background(r#"<a:lin ang="2700000" scaled="1"/>"#));
        assert!(!background(r#"<a:lin ang="2700000" scaled="0"/>"#));
        // the Office theme's own second fill style: `ang="16200000" scaled="1"`
        let theme = grad_style_theme_tree();
        assert!(grad_style_entry_scaled(&theme, 2));
        assert!(!grad_style_entry_scaled(&theme, 99), "no such entry");
        assert!(shape_grad_fill_local_lin_scaled(&bag_with(
            br#"<a:gradFill flip="none" rotWithShape="1"><a:lin ang="2700000" scaled="1"/><a:tileRect/></a:gradFill>"#
        )));
        assert!(!shape_grad_fill_local_lin_scaled(&bag_with(
            br#"<a:gradFill/>"#
        )));
        assert!(!shape_grad_fill_local_lin_scaled(&UnknownBag::new()));
    }

    /// A slide **background** gradient takes the same marker: this is the
    /// `poi_45541_Footer` master's `p:bg` verbatim, the largest single
    /// surface the interpolation mode changes.
    #[test]
    fn resolve_slide_background_gradient_marks_the_45541_master_background_gamma_sigma() {
        let (scheme, map) = scheme_and_map();
        let master = parse_bytes(&sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill rotWithShape="0"><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="0066CC"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="0066CC"><a:gamma/><a:shade val="46275"/><a:invGamma/></a:srgbClr></a:gs>"#,
            r#"</a:gsLst><a:lin ang="5400000" scaled="1"/></a:gradFill><a:effectLst/></p:bgPr></p:bg>"#,
        )));
        let ResolvedBgGradient::Linear(resolved) =
            resolve_slide_background_gradient(&master, None, None, None, &map, &scheme)
                .expect("a direct a:lin gradFill resolves")
        else {
            panic!("a direct a:lin gradFill resolves to the Linear variant");
        };
        assert_eq!(resolved.interpolation, GradientInterpolation::GammaSigma);
        let plain = parse_bytes(&sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="0066CC"/></a:gs>"#,
            r#"<a:gs pos="50000"><a:srgbClr val="00488F"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="002F5E"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="5400000"/></a:gradFill></p:bgPr></p:bg>"#,
        )));
        let ResolvedBgGradient::Linear(resolved) =
            resolve_slide_background_gradient(&plain, None, None, None, &map, &scheme)
                .expect("resolves")
        else {
            panic!("Linear");
        };
        assert_eq!(resolved.interpolation, GradientInterpolation::Srgb);
    }

    /// A **two-colour** gradient -- exactly two stops, at `pos=0` and
    /// `pos=100000` -- is sigma-blended with no `a:gamma` marker anywhere
    /// ([`gradient_interpolation_of`] has the measurements). This is
    /// `poi_backgrounds` slide 4's `Rectangle 6` fill verbatim in shape
    /// (`tx2` to `bg1`, `a:lin ang="5400000"`), in either document order.
    #[test]
    fn a_two_colour_gradient_blends_through_the_sigma_curve_without_a_marker() {
        let (scheme, map) = scheme_and_map();
        for stops in [
            concat!(
                r#"<a:gs pos="0"><a:srgbClr val="1F497D"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
            ),
            concat!(
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                r#"<a:gs pos="0"><a:srgbClr val="1F497D"/></a:gs>"#,
            ),
        ] {
            let xml = format!(
                r#"<a:gradFill><a:gsLst>{stops}</a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>"#
            );
            let grad = resolve_shape_gradient_fill(&bag_with(xml.as_bytes()), &map, &scheme)
                .expect("resolves");
            assert_eq!(
                grad.interpolation,
                GradientInterpolation::GammaSigma,
                "{stops}"
            );
        }
    }

    /// ... and only that. Every other stop layout stays plain sRGB: the
    /// two-stop gradient whose first stop is not at the start
    /// (`poi_themes` slide 10: `pos=20000` to `pos=100000`, linear in the
    /// export), a two-stop gradient that stops short of the end, and three or
    /// more stops (`poi_backgrounds` slide 3, `GeomLec1`'s background).
    #[test]
    fn only_two_stops_at_the_two_ends_make_a_two_colour_gradient() {
        let (scheme, map) = scheme_and_map();
        for (what, stops) in [
            (
                "first stop at 20000",
                concat!(
                    r#"<a:gs pos="20000"><a:srgbClr val="A3C3D1"/></a:gs>"#,
                    r#"<a:gs pos="100000"><a:srgbClr val="5194AF"/></a:gs>"#,
                ),
            ),
            (
                "last stop at 80000",
                concat!(
                    r#"<a:gs pos="0"><a:srgbClr val="A3C3D1"/></a:gs>"#,
                    r#"<a:gs pos="80000"><a:srgbClr val="5194AF"/></a:gs>"#,
                ),
            ),
            (
                "three stops",
                concat!(
                    r#"<a:gs pos="0"><a:srgbClr val="A3C3D1"/></a:gs>"#,
                    r#"<a:gs pos="40000"><a:srgbClr val="808080"/></a:gs>"#,
                    r#"<a:gs pos="100000"><a:srgbClr val="5194AF"/></a:gs>"#,
                ),
            ),
            (
                "four stops",
                concat!(
                    r#"<a:gs pos="0"><a:srgbClr val="A3C3D1"/></a:gs>"#,
                    r#"<a:gs pos="30000"><a:srgbClr val="808080"/></a:gs>"#,
                    r#"<a:gs pos="60000"><a:srgbClr val="909090"/></a:gs>"#,
                    r#"<a:gs pos="100000"><a:srgbClr val="5194AF"/></a:gs>"#,
                ),
            ),
        ] {
            let xml = format!(
                r#"<a:gradFill><a:gsLst>{stops}</a:gsLst><a:lin ang="5400000"/></a:gradFill>"#
            );
            let grad = resolve_shape_gradient_fill(&bag_with(xml.as_bytes()), &map, &scheme)
                .expect("resolves");
            assert_eq!(grad.interpolation, GradientInterpolation::Srgb, "{what}");
        }
    }

    /// The rule belongs to the gradient, not its geometry: a two-colour `a:path` gradient (the Office theme's third `bgFillStyleLst` entry, `poi_themes`
    /// slide 3) takes it, and a three-stop one (`GeomLec1`'s second entry) does not. A MIRRORED path gradient is the one difference
    /// ([`path_gradient_interpolation_of`]): blended in the 2.2-power space without the S-curve. And a shape's `rect` and `shape` path gradients resolve like
    /// its `circle` one (they used to resolve to nothing and the shape went unfilled).
    #[test]
    fn a_path_gradient_takes_the_same_two_colour_rule() {
        let (scheme, map) = scheme_and_map();
        for (kind, want) in [
            ("circle", GradientPathKind::Circle),
            ("rect", GradientPathKind::Rect),
            ("shape", GradientPathKind::Shape),
        ] {
            let mirrored = format!(
                concat!(
                    r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="50000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                    r#"<a:gs pos="100000"><a:srgbClr val="000000"/></a:gs></a:gsLst>"#,
                    r#"<a:path path="{}"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill>"#
                ),
                kind
            );
            let resolved =
                resolve_shape_path_gradient_fill(&bag_with(mirrored.as_bytes()), &map, &scheme)
                    .unwrap_or_else(|| panic!("a {kind} path gradient resolves on a shape"));
            assert_eq!(resolved.path_kind, want);
            assert_eq!(
                resolved.interpolation,
                GradientInterpolation::Gamma22,
                "{kind}"
            );
        }
        let (scheme, map) = scheme_and_map();
        let two = bag_with(
            concat!(
                r#"<a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="FCF7DD"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="8F8C7F"/></a:gs></a:gsLst>"#,
                r#"<a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path>"#,
                r#"</a:gradFill>"#,
            )
            .as_bytes(),
        );
        let resolved = resolve_shape_path_gradient_fill(&two, &map, &scheme).expect("resolves");
        assert_eq!(resolved.interpolation, GradientInterpolation::GammaSigma);
        let three = bag_with(
            concat!(
                r#"<a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="B3B3B3"/></a:gs>"#,
                r#"<a:gs pos="40000"><a:srgbClr val="A0A0A0"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="000000"/></a:gs></a:gsLst>"#,
                r#"<a:path path="circle"><a:fillToRect l="65000" b="98000"/></a:path>"#,
                r#"</a:gradFill>"#,
            )
            .as_bytes(),
        );
        let resolved = resolve_shape_path_gradient_fill(&three, &map, &scheme).expect("resolves");
        assert_eq!(resolved.interpolation, GradientInterpolation::Srgb);
    }

    #[test]
    fn resolve_slide_gradient_fills_resolves_only_shapes_with_their_own_gradfill() {
        let (scheme, map) = scheme_and_map();
        let gradient_shape = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#grad"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(
                    concat!(
                        r#"<a:gradFill><a:gsLst>"#,
                        r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
                        r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                        r#"</a:gsLst><a:lin ang="0"/></a:gradFill>"#,
                    )
                    .as_bytes(),
                ),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let solid_shape = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#solid"),
            cnvpr_id: 2,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(br#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![gradient_shape, solid_shape]);

        let theme = fmt_scheme_theme_tree();
        let grads = resolve_slide_gradient_fills(&tree, &theme, &map, &scheme);
        assert_eq!(
            grads.len(),
            1,
            "only the shape with its own a:gradFill gets an entry: {grads:?}"
        );
        assert_eq!(grads[0].0, ObjectId::from_key("s#grad"));
    }

    // ---- a:effectLst/a:fillOverlay gradients (the aascu "Freeform 10"
    // teal-band pattern -- see resolve_slide_fill_overlay_gradients's own
    // doc comment for the disclosed v1 approximation) ---------------------

    fn shape_with_bag(id_key: &str, cnvpr_id: u32, bag_xml: &[u8]) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(bag_xml),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        })
    }

    /// A blip-filled shape's `a:fillOverlay` gradient resolves: stops
    /// through the same schemeClr/transform machinery as a direct
    /// gradFill (a `shade 50000` on accent1 = each channel halved,
    /// `apply_color_transforms`'s own documented arithmetic), angle
    /// carried, sorted. The bag stores blipFill and effectLst as two
    /// separate entries, exactly how `lift_part` banks a real `p:spPr`'s
    /// unmodeled children.
    #[test]
    fn resolve_slide_fill_overlay_gradients_resolves_a_blip_filled_shapes_overlay() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4
        let mut bag = UnknownBag::new();
        bag.push(
            Anchor::AtStart,
            br#"<a:blipFill><a:blip r:embed="rId2"/><a:tile tx="0" ty="0"/></a:blipFill>"#.to_vec(),
        );
        bag.push(
            Anchor::AtStart,
            concat!(
                r#"<a:effectLst><a:fillOverlay blend="mult"><a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                r#"<a:gs pos="0"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:gs>"#,
                r#"</a:gsLst><a:lin ang="450000" scaled="1"/></a:gradFill></a:fillOverlay></a:effectLst>"#,
            )
            .as_bytes()
            .to_vec(),
        );
        let shape = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#band"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag,
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![shape]);

        let overlays = resolve_slide_fill_overlay_gradients(&tree, &map, &scheme);
        assert_eq!(overlays.len(), 1);
        let (id, grad) = &overlays[0];
        assert_eq!(*id, ObjectId::from_key("s#band"));
        assert_eq!(grad.angle_60000ths, 450_000);
        assert_eq!(grad.stops.len(), 2);
        assert_eq!(grad.stops[0].pos, 0, "stops sort ascending by pos");
        // accent1 4472C4 through shade 50000, in the gamma-encoded sRGB
        // space xenon_layout::color's tint/shade ops actually use (real-
        // corpus finding, not linear-light -- see that module's docs);
        // computed live rather than a hardcoded literal so this test
        // tracks the same value the direct-gradFill tests already pin for
        // this exact op, whichever space that turns out to be.
        let expected_stop0 =
            apply_color_transforms((0x44, 0x72, 0xC4), &[ColorTransformOp::Shade(50_000)]);
        assert_eq!(
            (
                grad.stops[0].color.r,
                grad.stops[0].color.g,
                grad.stops[0].color.b
            ),
            (expected_stop0.r, expected_stop0.g, expected_stop0.b)
        );
        assert_eq!(grad.stops[1].pos, 100_000);
    }

    /// The blipFill gate: an identical overlay on a SOLID-filled shape
    /// resolves nothing (that shape's existing rendering stays
    /// untouched), and a blip-filled shape with no overlay resolves
    /// nothing either.
    #[test]
    fn resolve_slide_fill_overlay_gradients_gates_on_a_blip_base_fill() {
        let (scheme, map) = scheme_and_map();
        let solid_with_overlay = shape_with_bag(
            "s#solid",
            1,
            concat!(
                r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#,
                r#"<a:effectLst><a:fillOverlay blend="mult"><a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                r#"</a:gsLst><a:lin ang="0"/></a:gradFill></a:fillOverlay></a:effectLst>"#,
            )
            .as_bytes(),
        );
        let blip_no_overlay = shape_with_bag(
            "s#plain",
            2,
            br#"<a:blipFill><a:blip r:embed="rId2"/></a:blipFill>"#,
        );
        let tree = tree_of_shapes(vec![solid_with_overlay, blip_no_overlay]);
        assert_eq!(
            resolve_slide_fill_overlay_gradients(&tree, &map, &scheme),
            vec![],
            "no blip base fill, or no overlay: no entry either way"
        );
    }

    // ---- p:style/a:fillRef (style-matrix resolution) -------------------

    const FMT_SCHEME_THEME: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs></a:gsLst></a:gradFill>
        <a:solidFill><a:schemeClr val="accent3"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"><a:tint val="50000"/></a:schemeClr></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="12700"><a:solidFill><a:schemeClr val="accent3"/></a:solidFill></a:ln>
        <a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"><a:shade val="50000"/><a:satMod val="80000"/></a:schemeClr></a:solidFill></a:ln>
      </a:lnStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;

    fn fmt_scheme_theme_tree() -> RawTree {
        RawTree::parse(FMT_SCHEME_THEME, &XmlLimits::default()).expect("parses")
    }

    /// Same theme as [`FMT_SCHEME_THEME`] plus a real `a:bgFillStyleLst`
    /// (App G's fourth style-matrix list, background-only) -- kept as a
    /// separate fixture rather than added to the shared one, so every
    /// existing `fill_style_slot_*`/`resolve_shape_fill_full` test's own
    /// `fillStyleLst` index numbering stays untouched. Its third entry
    /// (raw idx 1003) is an `a:blipFill` whose own `a:blip` declares
    /// `xmlns:r` *locally* rather than once on the theme root -- copied
    /// verbatim from the real motivating fixture's own authored shape
    /// (`Test_Examples/pptx/lo_sd_tdf123684.pptx`'s `ppt/theme/theme1.xml`)
    /// specifically so [`bg_style_slot_blip_embed`]'s own tests exercise
    /// the exact XML shape that caught the [`find_attrs_end`] bug (a
    /// `/` inside a quoted `xmlns:r="http://…"` URI attribute value,
    /// authored *before* `r:embed`, was previously mistaken for the
    /// tag's own boundary).
    const BG_FILL_STYLE_THEME: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
      </a:lnStyleLst>
      <a:bgFillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"><a:shade val="30000"/></a:schemeClr></a:solidFill>
        <a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs></a:gsLst></a:gradFill>
        <a:blipFill rotWithShape="1"><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="rId9"><a:duotone><a:schemeClr val="phClr"><a:shade val="69000"/></a:schemeClr><a:schemeClr val="phClr"><a:tint val="96000"/></a:schemeClr></a:duotone></a:blip><a:stretch/></a:blipFill>
      </a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;

    /// A theme whose `fillStyleLst` mirrors Office's own real default
    /// theme structure (hand-verified against `poi_backgrounds.pptx`'s
    /// actual `theme1.xml`, App K/App G's own style-matrix convention):
    /// slot 1 solid/phClr, slot 2 a realistic 3-stop gradient (all
    /// phClr, tint+satMod ops, `ang=16200000`/`scaled="1"`), slot 3 a
    /// gradient with one stop's own literal (non-`phClr`) color mixed in
    /// -- the schema-legal-but-rare case
    /// [`resolve_shape_gradient_fill_full`]'s own doc comment names.
    fn grad_style_theme_tree() -> RawTree {
        const GRAD_STYLE_THEME: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:gradFill rotWithShape="1"><a:gsLst>
          <a:gs pos="0"><a:schemeClr val="phClr"><a:tint val="50000"/><a:satMod val="300000"/></a:schemeClr></a:gs>
          <a:gs pos="35000"><a:schemeClr val="phClr"><a:tint val="37000"/><a:satMod val="300000"/></a:schemeClr></a:gs>
          <a:gs pos="100000"><a:schemeClr val="phClr"><a:tint val="15000"/><a:satMod val="350000"/></a:schemeClr></a:gs>
        </a:gsLst><a:lin ang="16200000" scaled="1"/></a:gradFill>
        <a:gradFill><a:gsLst>
          <a:gs pos="0"><a:srgbClr val="336699"/></a:gs>
          <a:gs pos="100000"><a:schemeClr val="phClr"/></a:gs>
        </a:gsLst><a:lin ang="0"/></a:gradFill>
      </a:fillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;
        RawTree::parse(GRAD_STYLE_THEME, &XmlLimits::default()).expect("parses")
    }

    #[test]
    fn find_grad_style_entry_node_none_for_a_solid_slot_or_out_of_range() {
        let theme = grad_style_theme_tree();
        assert_eq!(find_grad_style_entry_node(&theme, 0), None);
        assert_eq!(
            find_grad_style_entry_node(&theme, 1),
            None,
            "slot 1 is solidFill"
        );
        assert!(
            find_grad_style_entry_node(&theme, 2).is_some(),
            "slot 2 is gradFill"
        );
        assert_eq!(find_grad_style_entry_node(&theme, 99), None);
    }

    #[test]
    fn grad_style_entry_stops_and_angle_reads_a_real_three_stop_office_default_entry() {
        let theme = grad_style_theme_tree();
        let (stops, angle) = grad_style_entry_stops_and_angle(&theme, 2).expect("slot 2 resolves");
        assert_eq!(angle, 16_200_000);
        assert_eq!(stops.len(), 3);
        assert_eq!(stops[1].pos, 35_000);
        assert_eq!(
            stops[2].fill.transforms,
            vec![
                ColorTransformOp::Tint(15_000),
                ColorTransformOp::SatMod(350_000)
            ]
        );
    }

    #[test]
    fn shape_grad_fill_local_lin_angle_reads_the_angle_when_gs_lst_is_absent() {
        let sp_pr_bag = bag_with(
            br#"<a:gradFill flip="none" rotWithShape="1"><a:lin ang="2700000" scaled="1"/><a:tileRect/></a:gradFill>"#,
        );
        assert_eq!(
            shape_grad_fill_local_lin_angle(&sp_pr_bag),
            Some(Some(2_700_000))
        );
    }

    #[test]
    fn shape_grad_fill_local_lin_angle_some_none_for_a_gradfill_with_no_lin_of_its_own() {
        let sp_pr_bag = bag_with(br#"<a:gradFill/>"#);
        assert_eq!(
            shape_grad_fill_local_lin_angle(&sp_pr_bag),
            Some(None),
            "present but no a:lin at all -- caller falls back to the style-ref's own angle"
        );
    }

    #[test]
    fn shape_grad_fill_local_lin_angle_none_for_no_direct_gradfill_or_a_path_shaped_one() {
        assert_eq!(
            shape_grad_fill_local_lin_angle(&UnknownBag::new()),
            None,
            "no direct a:gradFill at all"
        );
        let path_bag = bag_with(br#"<a:gradFill><a:path path="circle"/></a:gradFill>"#);
        assert_eq!(
            shape_grad_fill_local_lin_angle(&path_bag),
            None,
            "a:path-shaped: shape_path_grad_fill's own kind, out of this merge's scope"
        );
    }

    #[test]
    fn direct_grad_fill_is_path_shaped_true_only_for_an_a_path_child() {
        assert!(!direct_grad_fill_is_path_shaped(&UnknownBag::new()));
        assert!(!direct_grad_fill_is_path_shaped(&bag_with(
            br#"<a:gradFill><a:lin ang="0"/></a:gradFill>"#
        )));
        assert!(direct_grad_fill_is_path_shaped(&bag_with(
            br#"<a:gradFill><a:path path="circle"/></a:gradFill>"#
        )));
    }

    #[test]
    fn resolve_shape_gradient_fill_full_substitutes_phclr_and_composes_ops_from_a_style_ref() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4
        let theme = grad_style_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="2"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let grad =
            resolve_shape_gradient_fill_full(&shape_bag, &UnknownBag::new(), &theme, &map, &scheme)
                .expect("resolves via the style-ref path (no direct a:gradFill present)");
        assert_eq!(grad.angle_60000ths, 16_200_000);
        assert_eq!(grad.stops.len(), 3);
        // Cross-check the first stop (phClr + tint 50000 + satMod 300000
        // on accent1/4472C4) against the pure math function directly, the
        // same "exercised end-to-end through the raw-XML path, pinned
        // against the pure function" posture other composition tests in
        // this module already use.
        let expected = apply_color_transforms(
            (0x44, 0x72, 0xC4),
            &[
                ColorTransformOp::Tint(50_000),
                ColorTransformOp::SatMod(300_000),
            ],
        );
        assert_eq!(grad.stops[0].color, expected);
    }

    #[test]
    fn resolve_shape_gradient_fill_full_prefers_a_direct_gradfill_over_the_style_ref() {
        let (scheme, map) = scheme_and_map();
        let theme = grad_style_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="2"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(
            concat!(
                r#"<a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                r#"</a:gsLst><a:lin ang="0"/></a:gradFill>"#,
            )
            .as_bytes(),
        );
        let grad = resolve_shape_gradient_fill_full(&shape_bag, &sp_pr_bag, &theme, &map, &scheme)
            .expect("resolves via the direct path");
        assert_eq!(
            grad.stops.len(),
            2,
            "the direct 2-stop gradFill, not the style-ref's 3-stop entry"
        );
        assert_eq!(
            (
                grad.stops[0].color.r,
                grad.stops[0].color.g,
                grad.stops[0].color.b
            ),
            (0, 0, 0)
        );
    }

    #[test]
    fn resolve_shape_gradient_fill_full_a_non_phclr_stop_ignores_the_fillrefs_own_color() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4
        let theme = grad_style_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="3"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let grad =
            resolve_shape_gradient_fill_full(&shape_bag, &UnknownBag::new(), &theme, &map, &scheme)
                .expect("resolves via the style-ref path");
        // Slot 3's own stop 0 is a literal <a:srgbClr val="336699"/>, not
        // phClr -- the fillRef's own accent1 must not apply to it.
        assert_eq!(
            (
                grad.stops[0].color.r,
                grad.stops[0].color.g,
                grad.stops[0].color.b
            ),
            (0x33, 0x66, 0x99)
        );
        // Stop 1 IS phClr, so it substitutes accent1 (no ops on either
        // side).
        assert_eq!(
            (
                grad.stops[1].color.r,
                grad.stops[1].color.g,
                grad.stops[1].color.b
            ),
            (0x44, 0x72, 0xC4)
        );
    }

    /// Real-file-caught: `poi_63200.pptx` slide1 "Oval 5" -- direct
    /// `<a:gradFill flip="none" rotWithShape="1"><a:lin ang="2700000"
    /// scaled="1"/><a:tileRect/></a:gradFill>`, no `a:gsLst` at all,
    /// alongside `<p:style><a:fillRef idx="2">...`. Before this fix,
    /// `shape_has_any_direct_fill` saw the direct `a:gradFill` tag and
    /// suppressed the style-ref path entirely, so this shape resolved to
    /// no fill at all (an empty outline) even though real PowerPoint
    /// paints the style-ref's own gradient with the shape's own angle.
    #[test]
    fn resolve_shape_gradient_fill_full_empty_gs_lst_inherits_stops_from_style_but_keeps_its_own_angle(
    ) {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4
        let theme = grad_style_theme_tree(); // slot 2: 3-stop phClr gradient, a:lin ang=16200000
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="2"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(
            br#"<a:gradFill flip="none" rotWithShape="1"><a:lin ang="2700000" scaled="1"/><a:tileRect/></a:gradFill>"#,
        );
        let grad = resolve_shape_gradient_fill_full(&shape_bag, &sp_pr_bag, &theme, &map, &scheme)
            .expect("merges the style-ref's stops with the direct element's own angle");
        assert_eq!(
            grad.angle_60000ths, 2_700_000,
            "the direct a:lin@ang overrides the style-ref's own 16200000"
        );
        assert_eq!(
            grad.stops.len(),
            3,
            "stops come from the style-ref's 3-stop entry, not the empty direct gsLst"
        );
        // Same stop-substitution arithmetic as the plain style-ref test
        // (resolve_shape_gradient_fill_full_substitutes_phclr_and_composes_ops_from_a_style_ref)
        // -- only the angle differs between the two.
        let expected = apply_color_transforms(
            (0x44, 0x72, 0xC4),
            &[
                ColorTransformOp::Tint(50_000),
                ColorTransformOp::SatMod(300_000),
            ],
        );
        assert_eq!(grad.stops[0].color, expected);
    }

    /// Edge case flagged in the ticket: a direct `<a:gradFill/>` with
    /// *no* `a:lin`/`a:path` of its own at all (not even an empty one) --
    /// geometry then falls back to the style-ref's own angle too, exactly
    /// as if there had been no direct override, while the direct
    /// element's mere presence still (correctly) routes through the
    /// style-ref rather than `resolve_shape_gradient_fill`'s own `None`.
    #[test]
    fn resolve_shape_gradient_fill_full_a_fully_empty_gradfill_falls_back_to_the_styles_own_angle_too(
    ) {
        let (scheme, map) = scheme_and_map();
        let theme = grad_style_theme_tree(); // slot 2: a:lin ang=16200000
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="2"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(br#"<a:gradFill/>"#);
        let grad = resolve_shape_gradient_fill_full(&shape_bag, &sp_pr_bag, &theme, &map, &scheme)
            .expect("still resolves via the style-ref's stops");
        assert_eq!(
            grad.angle_60000ths, 16_200_000,
            "no local a:lin at all -- angle falls back to the style-ref's own"
        );
        assert_eq!(grad.stops.len(), 3);
    }

    /// The empty-`gsLst` merge is scoped to `a:lin`-shaped direct
    /// overrides only ([`direct_grad_fill_is_path_shaped`]'s own doc
    /// comment): a direct `a:path`-shaped `a:gradFill` with no usable
    /// `a:gsLst` must NOT merge with the style-ref here -- that shade
    /// kind is `shape_path_grad_fill`'s own separate, deliberately
    /// non-style-ref-aware resolver, out of this ticket's scope.
    #[test]
    fn resolve_shape_gradient_fill_full_a_path_shaped_direct_override_does_not_merge_with_the_style_ref(
    ) {
        let (scheme, map) = scheme_and_map();
        let theme = grad_style_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="2"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(br#"<a:gradFill><a:path path="circle"/></a:gradFill>"#);
        assert_eq!(
            resolve_shape_gradient_fill_full(&shape_bag, &sp_pr_bag, &theme, &map, &scheme),
            None,
            "a:path-shaped direct overrides stay out of this merge's scope"
        );
    }

    #[test]
    fn resolve_shape_gradient_fill_full_none_when_neither_direct_nor_style_ref_resolves() {
        let (scheme, map) = scheme_and_map();
        let theme = grad_style_theme_tree();
        assert_eq!(
            resolve_shape_gradient_fill_full(
                &UnknownBag::new(),
                &UnknownBag::new(),
                &theme,
                &map,
                &scheme
            ),
            None
        );
        // fillRef idx=1 points at a solidFill slot, not gradFill.
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        assert_eq!(
            resolve_shape_gradient_fill_full(&shape_bag, &UnknownBag::new(), &theme, &map, &scheme),
            None
        );
    }

    /// Real-file-caught regression: `poi_54542_cropped_bitmap.pptx`
    /// slide1's "Rectangle 5" has a direct `<a:solidFill><a:srgbClr
    /// val="3333CC"/></a:solidFill>` on its own `p:spPr` *and* a
    /// `<p:style><a:fillRef idx="3">...` whose slot 3, in that file's own
    /// real theme, is a genuine `a:gradFill` entry. Per ECMA's own
    /// precedence ("direct properties win"), this shape must render its
    /// own direct solid, never the style-ref's gradient -- before the
    /// `shape_has_any_direct_fill` guard, `resolve_shape_gradient_fill_
    /// full`'s own `shape_grad_fill` probe found no *direct gradient*
    /// specifically (the shape has a solid, not a gradient) and
    /// incorrectly fell through to the style-ref path anyway.
    #[test]
    fn resolve_shape_gradient_fill_full_none_when_the_shape_has_a_direct_solid_fill_instead() {
        let (scheme, map) = scheme_and_map();
        let theme = grad_style_theme_tree(); // slot 2 is a real gradFill entry
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="2"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(br#"<a:solidFill><a:srgbClr val="3333CC"/></a:solidFill>"#);
        assert_eq!(
            resolve_shape_gradient_fill_full(&shape_bag, &sp_pr_bag, &theme, &map, &scheme),
            None,
            "a direct a:solidFill must suppress the style-ref gradient entirely, not just \
             the style-ref's own idx==0 case"
        );
    }

    /// The symmetric fix on the *solid*-resolution side: a shape with a
    /// direct `a:gradFill` (not `a:solidFill`) and a `p:style/a:fillRef`
    /// pointing at a *solid* style-list slot must resolve no solid color
    /// at all here (its real fill is the gradient,
    /// `resolve_shape_gradient_fill_full`'s job, not this function's).
    #[test]
    fn resolve_shape_fill_full_none_when_the_shape_has_a_direct_gradient_fill_instead() {
        let (scheme, map) = scheme_and_map();
        let theme = grad_style_theme_tree(); // slot 1 is solidFill/phClr
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(
            concat!(
                r#"<a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                r#"</a:gsLst><a:lin ang="0"/></a:gradFill>"#,
            )
            .as_bytes(),
        );
        assert_eq!(
            resolve_shape_fill_full(&shape_bag, &sp_pr_bag, Some(&theme), &map, &scheme, None),
            None,
            "a direct a:gradFill must suppress the style-ref solid entirely"
        );
    }

    #[test]
    fn fill_style_slot_is_phclr_solid_true_for_a_plain_phclr_entry() {
        let tree = fmt_scheme_theme_tree();
        assert!(fill_style_slot_is_phclr_solid(&tree, 1)); // slot 1: solidFill/phClr
    }

    #[test]
    fn fill_style_slot_is_phclr_solid_false_for_gradient_and_non_phclr_entries() {
        let tree = fmt_scheme_theme_tree();
        assert!(!fill_style_slot_is_phclr_solid(&tree, 2)); // slot 2: gradFill
        assert!(!fill_style_slot_is_phclr_solid(&tree, 3)); // slot 3: solidFill/accent3 (not phClr)
    }

    #[test]
    fn fill_style_slot_is_phclr_solid_false_for_idx_zero_and_out_of_range() {
        let tree = fmt_scheme_theme_tree();
        assert!(!fill_style_slot_is_phclr_solid(&tree, 0)); // 0 = "no fill" by convention
        assert!(!fill_style_slot_is_phclr_solid(&tree, 99));
    }

    // ---- fill_style_slot_phclr_ops (the entry's own ops on its phClr) --

    #[test]
    fn fill_style_slot_phclr_ops_is_empty_for_a_bare_phclr_entry() {
        let tree = fmt_scheme_theme_tree();
        assert_eq!(fill_style_slot_phclr_ops(&tree, 1), Some(vec![])); // bare <a:schemeClr val="phClr"/>
    }

    #[test]
    fn fill_style_slot_phclr_ops_reads_the_entrys_own_transform_children() {
        let tree = fmt_scheme_theme_tree();
        // slot 4: <a:schemeClr val="phClr"><a:tint val="50000"/></a:schemeClr>
        assert_eq!(
            fill_style_slot_phclr_ops(&tree, 4),
            Some(vec![ColorTransformOp::Tint(50_000)])
        );
    }

    #[test]
    fn fill_style_slot_phclr_ops_none_for_unsupported_or_out_of_range() {
        let tree = fmt_scheme_theme_tree();
        assert_eq!(fill_style_slot_phclr_ops(&tree, 0), None); // "no fill" marker
        assert_eq!(fill_style_slot_phclr_ops(&tree, 2), None); // gradFill
        assert_eq!(fill_style_slot_phclr_ops(&tree, 3), None); // solidFill/accent3, not phClr
        assert_eq!(fill_style_slot_phclr_ops(&tree, 99), None); // out of range
    }

    #[test]
    fn shape_style_fill_ref_reads_idx_and_scheme_color() {
        let bag = bag_with(
            br#"<p:style><a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#,
        );
        let style_ref = shape_style_fill_ref(&bag).expect("fillRef found");
        assert_eq!(style_ref.idx, 1);
        assert_eq!(
            style_ref.fill,
            FillRef {
                base: FillColorRef::Scheme("accent1".to_string()),
                transforms: vec![],
            }
        );
    }

    #[test]
    fn shape_style_fill_ref_reads_its_own_transform_chain() {
        // A `shade` on the *fillRef's* own color child (not the lnRef's)
        // must be captured -- real POI/PowerPoint decks commonly shade/
        // tint a style-matrix reference's substituted color this way.
        let bag = bag_with(
            br#"<p:style><a:lnRef idx="2"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="3"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:fillRef></p:style>"#,
        );
        let style_ref = shape_style_fill_ref(&bag).expect("fillRef found");
        assert_eq!(style_ref.idx, 3);
        assert_eq!(
            style_ref.fill,
            FillRef {
                base: FillColorRef::Scheme("accent1".to_string()),
                transforms: vec![ColorTransformOp::Shade(50_000)],
            }
        );
    }

    #[test]
    fn shape_style_fill_ref_reads_idx_zero_as_no_fill_marker() {
        let bag = bag_with(
            br#"<p:style><a:fillRef idx="0"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let style_ref = shape_style_fill_ref(&bag).expect("fillRef found");
        assert_eq!(style_ref.idx, 0);
    }

    #[test]
    fn shape_style_fill_ref_none_without_a_style_element() {
        let bag = bag_with(br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(shape_style_fill_ref(&bag), None);
    }

    #[test]
    fn resolve_shape_fill_full_prefers_direct_solid_fill_over_style() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(br#"<a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>"#);
        assert_eq!(
            resolve_shape_fill_full(&shape_bag, &sp_pr_bag, Some(&theme), &map, &scheme, None),
            Some(ResolvedColor {
                r: 0,
                g: 255,
                b: 0,
                a: 255
            }),
            "direct spPr solidFill must win over the style reference"
        );
    }

    #[test]
    fn resolve_shape_fill_full_falls_back_to_style_fill_ref_via_phclr_slot() {
        let scheme = {
            let mut s = ColorScheme::default();
            s.rgb[4] = Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4,
            }); // accent1
            s
        };
        let mut map = ClrMap::default();
        map.target_slot[4] = Some("accent1");
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let empty_sp_pr = UnknownBag::new();
        assert_eq!(
            resolve_shape_fill_full(&shape_bag, &empty_sp_pr, Some(&theme), &map, &scheme, None),
            Some(ResolvedColor {
                r: 0x44,
                g: 0x72,
                b: 0xC4,
                a: 255
            })
        );
    }

    #[test]
    fn resolve_shape_fill_full_applies_the_style_refs_own_transform_chain() {
        let scheme = {
            let mut s = ColorScheme::default();
            s.rgb[4] = Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4,
            }); // accent1
            s
        };
        let mut map = ClrMap::default();
        map.target_slot[4] = Some("accent1");
        let theme = fmt_scheme_theme_tree();
        // idx=1 is the plain phClr solid-fill slot; the fillRef's own
        // shade transform on accent1 must still apply.
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="1"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:fillRef></p:style>"#,
        );
        let empty_sp_pr = UnknownBag::new();
        let resolved =
            resolve_shape_fill_full(&shape_bag, &empty_sp_pr, Some(&theme), &map, &scheme, None)
                .expect("resolves");
        // shade 50% on 4472C4, in the gamma-encoded sRGB space
        // xenon_layout::color's tint/shade ops actually use (real-corpus
        // finding, not linear-light -- see that module's docs).
        let expected =
            apply_color_transforms((0x44, 0x72, 0xC4), &[ColorTransformOp::Shade(50_000)]);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (expected.r, expected.g, expected.b)
        );
    }

    #[test]
    fn resolve_shape_fill_full_none_when_style_slot_is_unsupported_or_no_fill() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let empty_sp_pr = UnknownBag::new();

        // idx=2 is a gradFill slot -- present but unsupported.
        let gradient_bag = bag_with(
            br#"<p:style><a:fillRef idx="2"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        assert_eq!(
            resolve_shape_fill_full(
                &gradient_bag,
                &empty_sp_pr,
                Some(&theme),
                &map,
                &scheme,
                None
            ),
            None
        );

        // idx=0 is the "no fill" marker.
        let no_fill_bag = bag_with(
            br#"<p:style><a:fillRef idx="0"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        assert_eq!(
            resolve_shape_fill_full(
                &no_fill_bag,
                &empty_sp_pr,
                Some(&theme),
                &map,
                &scheme,
                None
            ),
            None
        );
    }

    #[test]
    fn resolve_shape_fill_full_composes_the_fillrefs_own_ops_with_the_entrys_own_ops_in_order() {
        // idx=4's fillStyleLst entry is <a:schemeClr val="phClr"><a:tint
        // val="50000"/></a:schemeClr> (this run's own addition to the
        // fixture, see FMT_SCHEME_THEME). The fillRef's own child also
        // carries a shade -- both must land in the final color, the
        // fillRef's own op first (substituting for phClr), then the
        // entry's own op on top, not just one or the other and not the
        // reverse order (shade-then-tint differs measurably from tint-
        // then-shade for this base color, verified independently before
        // writing this assertion).
        let scheme = {
            let mut s = ColorScheme::default();
            s.rgb[4] = Some(Rgb {
                r: 0x44,
                g: 0x72,
                b: 0xC4,
            }); // accent1
            s
        };
        let mut map = ClrMap::default();
        map.target_slot[4] = Some("accent1");
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:fillRef idx="4"><a:schemeClr val="accent1"><a:shade val="30000"/></a:schemeClr></a:fillRef></p:style>"#,
        );
        let empty_sp_pr = UnknownBag::new();
        let resolved =
            resolve_shape_fill_full(&shape_bag, &empty_sp_pr, Some(&theme), &map, &scheme, None)
                .expect("resolves");

        let composed_in_authored_order = apply_color_transforms(
            (0x44, 0x72, 0xC4),
            &[
                ColorTransformOp::Shade(30_000),
                ColorTransformOp::Tint(50_000),
            ],
        );
        let composed_in_reverse_order = apply_color_transforms(
            (0x44, 0x72, 0xC4),
            &[
                ColorTransformOp::Tint(50_000),
                ColorTransformOp::Shade(30_000),
            ],
        );
        assert_ne!(
            (composed_in_authored_order.r, composed_in_authored_order.g, composed_in_authored_order.b),
            (composed_in_reverse_order.r, composed_in_reverse_order.g, composed_in_reverse_order.b),
            "sanity check: order must actually matter for this pair of ops, or this test proves nothing"
        );
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (
                composed_in_authored_order.r,
                composed_in_authored_order.g,
                composed_in_authored_order.b
            ),
            "the fillRef's own shade must apply before the fillStyleLst entry's own tint, not after"
        );
    }

    // ---- a:objectDefaults (SPEC-04 LR-A1 step 4, LR-REQ-21) -------------

    /// [`FMT_SCHEME_THEME`] plus a bare self-closing `<a:objectDefaults/>`
    /// -- this project's own real `Test_Examples/pptx` corpus scan found
    /// this is the overwhelmingly common real-world shape (LibreOffice's
    /// own exporter's convention): an `a:objectDefaults` element present,
    /// but with no `a:spDef` (or any other child) of its own at all.
    const OBJECT_DEFAULTS_EMPTY_THEME: &[u8] =
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
  <a:objectDefaults/>
</a:theme>"#;

    fn object_defaults_empty_theme_tree() -> RawTree {
        RawTree::parse(OBJECT_DEFAULTS_EMPTY_THEME, &XmlLimits::default()).expect("parses")
    }

    /// Same `a:clrScheme`/`a:fmtScheme` as [`FMT_SCHEME_THEME`] (identical
    /// `fillStyleLst`, so idx-4's entry is the same phClr+tint-50000 slot
    /// the composition test above already exercises), plus a real
    /// `a:objectDefaults/a:spDef` whose `a:spPr` is present but empty (no
    /// direct fill of its own) and whose `a:style/a:fillRef` points at that
    /// idx-4 slot with its own `a:shade` op -- PowerPoint's own real
    /// authoring convention (a style-matrix reference, not a bare direct
    /// color).
    const OBJECT_DEFAULTS_STYLE_REF_THEME: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs></a:gsLst></a:gradFill>
        <a:solidFill><a:schemeClr val="accent3"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"><a:tint val="50000"/></a:schemeClr></a:solidFill>
      </a:fillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
  <a:objectDefaults>
    <a:spDef>
      <a:spPr/>
      <a:bodyPr/>
      <a:lstStyle/>
      <a:style>
        <a:fillRef idx="4"><a:schemeClr val="accent1"><a:shade val="30000"/></a:schemeClr></a:fillRef>
      </a:style>
    </a:spDef>
  </a:objectDefaults>
</a:theme>"#;

    fn object_defaults_style_ref_theme_tree() -> RawTree {
        RawTree::parse(OBJECT_DEFAULTS_STYLE_REF_THEME, &XmlLimits::default()).expect("parses")
    }

    /// [`OBJECT_DEFAULTS_STYLE_REF_THEME`] plus a real direct
    /// `a:spDef/a:spPr/a:solidFill` alongside its own `a:style/a:fillRef`
    /// -- both present at once, to prove precedence (direct wins), not
    /// just that either one alone resolves.
    const OBJECT_DEFAULTS_DIRECT_AND_STYLE_REF_THEME: &[u8] =
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
  <a:objectDefaults>
    <a:spDef>
      <a:spPr><a:solidFill><a:srgbClr val="AABBCC"/></a:solidFill></a:spPr>
      <a:bodyPr/>
      <a:lstStyle/>
      <a:style>
        <a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef>
      </a:style>
    </a:spDef>
  </a:objectDefaults>
</a:theme>"#;

    fn object_defaults_direct_and_style_ref_theme_tree() -> RawTree {
        RawTree::parse(
            OBJECT_DEFAULTS_DIRECT_AND_STYLE_REF_THEME,
            &XmlLimits::default(),
        )
        .expect("parses")
    }

    /// The shape **PowerPoint's own exporter actually authors**, and the
    /// one `Test_Examples/pptx/poi_bug64693.pptx`'s `ppt/theme/theme3.xml`
    /// carries verbatim: an `a:spDef` whose `a:spPr` declares `a:noFill`
    /// while its sibling `a:style/a:fillRef` still names the boilerplate
    /// `idx="1"` + `accent1`. Under ECMA precedence the `a:noFill` wins
    /// and the `a:fillRef` is inert -- so the whole objectDefaults tier
    /// must resolve to "no fill", never to accent1.
    ///
    /// `{FILL_KIND}` is substituted to also cover the "direct kind this
    /// slice resolves no color from" half of the same rule.
    fn object_defaults_no_fill_theme_xml(fill_kind: &str) -> Vec<u8> {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
  <a:objectDefaults>
    <a:spDef>
      <a:spPr>{fill_kind}<a:ln><a:noFill/></a:ln></a:spPr>
      <a:bodyPr/>
      <a:lstStyle/>
      <a:style>
        <a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef>
      </a:style>
    </a:spDef>
  </a:objectDefaults>
</a:theme>"#
        )
        .into_bytes()
    }

    fn object_defaults_no_fill_theme_tree(fill_kind: &str) -> RawTree {
        RawTree::parse(
            &object_defaults_no_fill_theme_xml(fill_kind),
            &XmlLimits::default(),
        )
        .expect("parses")
    }

    #[test]
    fn object_defaults_sp_def_node_none_when_object_defaults_is_empty_or_absent() {
        assert_eq!(
            object_defaults_sp_def_node(&object_defaults_empty_theme_tree()),
            None
        );
        assert_eq!(object_defaults_sp_def_node(&fmt_scheme_theme_tree()), None);
    }

    #[test]
    fn object_defaults_style_fill_ref_reads_the_style_matrix_index_and_color() {
        let theme = object_defaults_style_ref_theme_tree();
        assert_eq!(
            object_defaults_style_fill_ref(&theme),
            Some(StyleFillRef {
                idx: 4,
                fill: FillRef {
                    base: FillColorRef::Scheme("accent1".to_string()),
                    transforms: vec![ColorTransformOp::Shade(30_000)],
                },
            })
        );
        // No `a:style/a:fillRef` present at all -- must not fabricate one.
        assert_eq!(
            object_defaults_style_fill_ref(&object_defaults_empty_theme_tree()),
            None
        );
    }

    #[test]
    fn object_defaults_direct_fill_reads_the_spprs_own_solid_fill() {
        let theme = object_defaults_direct_and_style_ref_theme_tree();
        assert_eq!(
            object_defaults_direct_fill(&theme),
            Some(FillRef {
                base: FillColorRef::Srgb(Rgb {
                    r: 0xAA,
                    g: 0xBB,
                    b: 0xCC
                }),
                transforms: vec![],
            })
        );
        // An empty `<a:spPr/>` (no `a:solidFill` child) must not fabricate
        // a color.
        let style_ref_only = object_defaults_style_ref_theme_tree();
        assert_eq!(object_defaults_direct_fill(&style_ref_only), None);
    }

    #[test]
    fn object_defaults_sp_def_has_any_direct_fill_spots_every_eg_fill_properties_choice() {
        // Every ECMA `EG_FillProperties` choice counts, not just the
        // `a:solidFill` this module resolves a color from.
        for kind in [
            "<a:noFill/>",
            "<a:solidFill><a:srgbClr val=\"AABBCC\"/></a:solidFill>",
            "<a:gradFill><a:gsLst/></a:gradFill>",
            "<a:blipFill><a:stretch/></a:blipFill>",
            "<a:pattFill prst=\"pct5\"/>",
            "<a:grpFill/>",
        ] {
            assert!(
                object_defaults_sp_def_has_any_direct_fill(&object_defaults_no_fill_theme_tree(
                    kind
                )),
                "{kind} is a direct EG_FillProperties choice and must suppress the style ref"
            );
        }
        // An `a:spPr` with no fill child at all, and a theme with no
        // `a:spDef` at all, are both "no direct fill" -- the style ref
        // stays live for them.
        assert!(!object_defaults_sp_def_has_any_direct_fill(
            &object_defaults_style_ref_theme_tree()
        ));
        assert!(!object_defaults_sp_def_has_any_direct_fill(
            &object_defaults_empty_theme_tree()
        ));
        // An `a:ln/a:noFill` is a *line* property nested one level down --
        // it must not be mistaken for the shape's own direct fill (this
        // predicate reads direct children only). Substituting the empty
        // string leaves exactly `<a:spPr><a:ln><a:noFill/></a:ln></a:spPr>`.
        assert!(
            !object_defaults_sp_def_has_any_direct_fill(&object_defaults_no_fill_theme_tree("")),
            "a:ln/a:noFill is a line property, not the shape's own direct fill"
        );
    }

    /// Regression: `Test_Examples/pptx/poi_bug64693.pptx`'s own theme3
    /// shape -- `a:spDef/a:spPr/a:noFill` alongside a boilerplate
    /// `a:style/a:fillRef idx="1" accent1`. Pre-fix this returned accent1
    /// and painted a solid rectangle over most of that deck's slide 1.
    #[test]
    fn resolve_object_defaults_fill_honors_a_spdefs_own_no_fill_over_its_style_ref() {
        let (scheme, map) = scheme_and_map();
        let theme = object_defaults_no_fill_theme_tree("<a:noFill/>");

        // Sanity check: the style ref really would resolve to accent1 if
        // consulted -- otherwise this test proves nothing.
        assert_eq!(
            object_defaults_style_fill_ref(&theme),
            Some(StyleFillRef {
                idx: 1,
                fill: FillRef {
                    base: FillColorRef::Scheme("accent1".to_string()),
                    transforms: vec![],
                },
            }),
            "the inert fillRef must still be present, or the guard is untested"
        );

        assert_eq!(
            resolve_object_defaults_fill(&theme, &map, &scheme),
            None,
            "a:spPr/a:noFill is the authored default; the sibling a:fillRef must not be consulted"
        );
    }

    #[test]
    fn resolve_object_defaults_fill_suppresses_the_style_ref_for_unresolvable_direct_kinds() {
        let (scheme, map) = scheme_and_map();
        // A direct `a:blipFill`/`a:pattFill` is a real authored choice this
        // slice resolves no color from -- it must still fully determine the
        // fill, exactly as `resolve_shape_fill_full` treats a shape's own.
        for kind in [
            "<a:blipFill><a:stretch/></a:blipFill>",
            "<a:pattFill prst=\"pct5\"/>",
            "<a:gradFill><a:gsLst/></a:gradFill>",
        ] {
            assert_eq!(
                resolve_object_defaults_fill(
                    &object_defaults_no_fill_theme_tree(kind),
                    &map,
                    &scheme
                ),
                None,
                "{kind} must suppress the style-matrix fallback, not fall through to accent1"
            );
        }
    }

    #[test]
    fn resolve_object_defaults_fill_still_uses_the_style_ref_when_sppr_authors_no_fill_child() {
        // The guard must not disable the tier wholesale: an `a:spDef` whose
        // `a:spPr` carries no `EG_FillProperties` child still resolves
        // through `a:style/a:fillRef` exactly as before.
        let (scheme, map) = scheme_and_map();
        assert!(
            resolve_object_defaults_fill(&object_defaults_style_ref_theme_tree(), &map, &scheme)
                .is_some(),
            "an empty a:spPr must leave the style-matrix tier live"
        );
    }

    /// `poi_bug65228.pptx`'s own theme shape, transcribed: `a:spDef` with
    /// a black `a:solidFill`, `a:txDef` with `a:noFill`. A text box must
    /// read `a:txDef` (no fill); a shape must read `a:spDef` (black).
    fn object_defaults_sp_and_tx_theme_tree() -> RawTree {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:clrScheme name="t">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="44546A"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
      <a:accent2><a:srgbClr val="ED7D31"/></a:accent2>
      <a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>
      <a:accent4><a:srgbClr val="FFC000"/></a:accent4>
      <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5>
      <a:accent6><a:srgbClr val="70AD47"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
  <a:objectDefaults>
    <a:spDef>
      <a:spPr><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:ln w="12700"><a:noFill/></a:ln></a:spPr>
    </a:spDef>
    <a:txDef>
      <a:spPr><a:noFill/><a:ln w="12700"><a:noFill/></a:ln></a:spPr>
    </a:txDef>
  </a:objectDefaults>
</a:theme>"#;
        RawTree::parse(xml, &XmlLimits::default()).expect("parses")
    }

    #[test]
    fn shape_is_text_box_reads_p_cnvsppr_tx_box() {
        for (xml, want) in [
            (
                &br#"<p:nvSpPr><p:cNvPr id="8" name="TextBox 24"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>"#[..],
                true,
            ),
            (
                &br#"<p:nvSpPr><p:cNvPr id="8" name="T"/><p:cNvSpPr txBox="true"/><p:nvPr/></p:nvSpPr>"#[..],
                true,
            ),
            // A plain shape: `p:cNvSpPr` present but no `@txBox`.
            (
                &br#"<p:nvSpPr><p:cNvPr id="9" name="Oval 5"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>"#[..],
                false,
            ),
            // Explicitly off.
            (
                &br#"<p:nvSpPr><p:cNvPr id="9" name="S"/><p:cNvSpPr txBox="0"/><p:nvPr/></p:nvSpPr>"#[..],
                false,
            ),
            // `noGrp` lock present, no txBox -- must not be confused by
            // other attributes on a nested element.
            (
                &br#"<p:nvSpPr><p:cNvPr id="2" name="S"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr>"#[..],
                false,
            ),
        ] {
            assert_eq!(shape_is_text_box(&bag_with(xml)), want, "{:?}", std::str::from_utf8(xml));
        }
        // No `p:nvSpPr` in the bag at all.
        assert!(!shape_is_text_box(&UnknownBag::new()));
    }

    /// The regression itself: same theme, same tier, opposite answers for
    /// a text box and a shape.
    #[test]
    fn resolve_object_defaults_fill_reads_tx_def_for_a_text_box_and_sp_def_for_a_shape() {
        let (scheme, map) = scheme_and_map();
        let theme = object_defaults_sp_and_tx_theme_tree();

        assert_eq!(
            resolve_object_defaults_fill_for(&theme, false, &map, &scheme),
            Some(ResolvedColor {
                r: 0,
                g: 0,
                b: 0,
                a: 255
            }),
            "a plain shape takes a:spDef's own black solidFill"
        );
        assert_eq!(
            resolve_object_defaults_fill_for(&theme, true, &map, &scheme),
            None,
            "a text box takes a:txDef's own a:noFill -- painting spDef's \
             black here is the poi_bug65228 copyright-footer bug"
        );
        // The default-arg entry point must still mean "shape".
        assert_eq!(
            resolve_object_defaults_fill(&theme, &map, &scheme),
            resolve_object_defaults_fill_for(&theme, false, &map, &scheme),
        );
    }

    /// A text box in a theme with **no** `a:txDef` must resolve nothing --
    /// never borrow `a:spDef`, which would reinstate the bug wherever a
    /// theme omits the text-box category.
    #[test]
    fn a_text_box_never_falls_back_to_sp_def_when_tx_def_is_absent() {
        let (scheme, map) = scheme_and_map();
        // This theme has an a:spDef (direct AABBCC solid) and no a:txDef.
        let theme = object_defaults_direct_and_style_ref_theme_tree();
        assert!(
            resolve_object_defaults_fill_for(&theme, false, &map, &scheme).is_some(),
            "sanity: the shape category really does resolve here"
        );
        assert_eq!(
            resolve_object_defaults_fill_for(&theme, true, &map, &scheme),
            None,
            "absent a:txDef means no objectDefaults fill for a text box"
        );
    }

    #[test]
    fn resolve_object_defaults_fill_none_when_object_defaults_is_empty_or_absent() {
        let (scheme, map) = scheme_and_map();
        assert_eq!(
            resolve_object_defaults_fill(&object_defaults_empty_theme_tree(), &map, &scheme),
            None
        );
        assert_eq!(
            resolve_object_defaults_fill(&fmt_scheme_theme_tree(), &map, &scheme),
            None
        );
    }

    #[test]
    fn resolve_object_defaults_fill_resolves_via_the_style_matrix_when_no_direct_fill_exists() {
        let (scheme, map) = scheme_and_map();
        let theme = object_defaults_style_ref_theme_tree();
        let resolved =
            resolve_object_defaults_fill(&theme, &map, &scheme).expect("resolves via a:fillRef");

        // Same composition rule as `resolve_shape_fill_full`'s own
        // fillRef/entry-ops test above: the fillRef's own shade (30000)
        // applies first (substituting for phClr), then idx-4's own entry
        // tint (50000) on top -- not just one op or the reverse order.
        let composed_in_authored_order = apply_color_transforms(
            (0x44, 0x72, 0xC4),
            &[
                ColorTransformOp::Shade(30_000),
                ColorTransformOp::Tint(50_000),
            ],
        );
        let composed_in_reverse_order = apply_color_transforms(
            (0x44, 0x72, 0xC4),
            &[
                ColorTransformOp::Tint(50_000),
                ColorTransformOp::Shade(30_000),
            ],
        );
        assert_ne!(
            (composed_in_authored_order.r, composed_in_authored_order.g, composed_in_authored_order.b),
            (composed_in_reverse_order.r, composed_in_reverse_order.g, composed_in_reverse_order.b),
            "sanity check: order must actually matter for this pair of ops, or this test proves nothing"
        );
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (
                composed_in_authored_order.r,
                composed_in_authored_order.g,
                composed_in_authored_order.b
            )
        );
    }

    #[test]
    fn resolve_object_defaults_fill_prefers_the_direct_fill_over_the_style_matrix_ref() {
        let (scheme, map) = scheme_and_map();
        let theme = object_defaults_direct_and_style_ref_theme_tree();
        let resolved = resolve_object_defaults_fill(&theme, &map, &scheme).expect("resolves");
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (0xAA, 0xBB, 0xCC),
            "a:spDef's own direct a:spPr/a:solidFill must win over its own a:style/a:fillRef, \
             not the reverse and not a fabricated blend of both"
        );
    }

    // ---- a:ln/a:solidFill (direct line color) --------------------------

    #[test]
    fn shape_line_solid_fill_reads_the_lns_own_color() {
        let bag = bag_with(br#"<a:ln><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#);
        assert_eq!(
            shape_line_solid_fill(&bag),
            Some(FillRef {
                base: FillColorRef::Srgb(Rgb { r: 0, g: 255, b: 0 }),
                transforms: vec![],
            })
        );
    }

    #[test]
    fn shape_line_solid_fill_ignores_the_shapes_own_top_level_fill() {
        // A top-level a:solidFill entry (the *shape's* fill, not the
        // line's) must never be mistaken for a:ln's color -- the mirror
        // image of shape_solid_fill_ignores_unrelated_bag_entries.
        let bag = bag_with(br#"<a:solidFill><a:srgbClr val="FF00FF"/></a:solidFill>"#);
        assert_eq!(shape_line_solid_fill(&bag), None);
    }

    #[test]
    fn shape_line_solid_fill_none_for_nofill_or_absent_ln() {
        assert_eq!(shape_line_solid_fill(&UnknownBag::new()), None);
        let no_fill_bag = bag_with(br#"<a:ln><a:noFill/></a:ln>"#);
        assert_eq!(shape_line_solid_fill(&no_fill_bag), None);
    }

    /// Real-file-caught regression (`lo_sd_tdf114848.pptx` slide1): a
    /// gradient-stroked outline's own gradient stops are real
    /// `a:schemeClr`/`a:srgbClr` elements, nested arbitrarily deep inside
    /// `a:gradFill`'s own `a:gsLst` -- a whole-`a:ln`-span color scan must
    /// not mistake the gradient's first stop for `a:ln`'s own direct
    /// color. The exact `bg_solid_fill_none_for_a_gradient_fill_despite_
    /// its_own_nested_schemeclr` bug, one level down.
    #[test]
    fn shape_line_solid_fill_none_for_a_gradient_outline_despite_its_own_nested_schemeclr() {
        let bag = bag_with(concat!(
            r#"<a:ln><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:schemeClr val="accent1"><a:tint val="66000"/></a:schemeClr></a:gs>"#,
            r#"<a:gs pos="100000"><a:schemeClr val="accent1"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="5400000"/></a:gradFill></a:ln>"#,
        )
        .as_bytes());
        assert_eq!(
            shape_line_solid_fill(&bag),
            None,
            "a gradient-stroked outline must not resolve as if it were a solid line color"
        );
    }

    #[test]
    fn shape_line_solid_fill_none_for_a_pattern_outline() {
        let bag = bag_with(
            concat!(
                r#"<a:ln><a:pattFill prst="pct5">"#,
                r#"<a:fgClr><a:schemeClr val="accent1"/></a:fgClr>"#,
                r#"<a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr>"#,
                r#"</a:pattFill></a:ln>"#,
            )
            .as_bytes(),
        );
        assert_eq!(shape_line_solid_fill(&bag), None);
    }

    #[test]
    fn shape_ln_width_reads_the_lns_own_attribute() {
        let bag = bag_with(
            br#"<a:ln w="38100"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#,
        );
        assert_eq!(shape_ln_width(&bag), Some(38_100));
    }

    #[test]
    fn shape_ln_width_none_for_absent_ln_or_absent_w() {
        assert_eq!(shape_ln_width(&UnknownBag::new()), None);
        let no_w_bag =
            bag_with(br#"<a:ln><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#);
        assert_eq!(shape_ln_width(&no_w_bag), None);
    }

    #[test]
    fn shape_ln_style_reads_cap_and_join() {
        let round_cap_round_join = bag_with(
            br#"<a:ln w="12700" cap="rnd"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill><a:round/></a:ln>"#,
        );
        assert_eq!(
            shape_ln_style(&round_cap_round_join),
            Some(StrokeStyle {
                cap: LineCap::Round,
                join: LineJoin::Round,
                dash: DashPattern::Solid,
                subpixel_position: false,
            })
        );

        let square_cap_bevel_join = bag_with(br#"<a:ln cap="sq"><a:bevel/></a:ln>"#);
        assert_eq!(
            shape_ln_style(&square_cap_bevel_join),
            Some(StrokeStyle {
                cap: LineCap::Square,
                join: LineJoin::Bevel,
                dash: DashPattern::Solid,
                subpixel_position: false,
            })
        );

        let explicit_miter = bag_with(br#"<a:ln><a:miter lim="800000"/></a:ln>"#);
        assert_eq!(
            shape_ln_style(&explicit_miter),
            Some(StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::Solid,
                subpixel_position: false,
            }),
            "the miter limit itself is a fixed engine policy, not read from @lim"
        );
    }

    #[test]
    fn shape_ln_style_defaults_to_butt_and_miter_when_ln_has_neither() {
        let bare_ln =
            bag_with(br#"<a:ln><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#);
        assert_eq!(
            shape_ln_style(&bare_ln),
            Some(StrokeStyle {
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                dash: DashPattern::Solid,
                subpixel_position: false,
            })
        );
    }

    #[test]
    fn shape_ln_style_none_for_absent_ln() {
        assert_eq!(shape_ln_style(&UnknownBag::new()), None);
    }

    /// Every one of `spec05.tex`'s eleven `a:prstDash@val` presets reads
    /// to its matching [`DashPattern`] variant, plus `solid` and an
    /// absent `a:prstDash` (both `Solid`) and an unrecognized `val`
    /// (degrades to `Solid` rather than propagating a parse failure).
    #[test]
    fn shape_ln_style_reads_every_prst_dash_preset() {
        let cases: &[(&str, DashPattern)] = &[
            ("solid", DashPattern::Solid),
            ("dot", DashPattern::Dot),
            ("dash", DashPattern::Dash),
            ("lgDash", DashPattern::LgDash),
            ("dashDot", DashPattern::DashDot),
            ("lgDashDot", DashPattern::LgDashDot),
            ("lgDashDotDot", DashPattern::LgDashDotDot),
            ("sysDash", DashPattern::SysDash),
            ("sysDot", DashPattern::SysDot),
            ("sysDashDot", DashPattern::SysDashDot),
            ("sysDashDotDot", DashPattern::SysDashDotDot),
        ];
        for &(val, expected) in cases {
            let xml = format!(r#"<a:ln w="9525"><a:prstDash val="{val}"/></a:ln>"#);
            let bag = bag_with(xml.as_bytes());
            assert_eq!(
                shape_ln_style(&bag).map(|s| s.dash),
                Some(expected),
                "val={val}"
            );
        }
    }

    #[test]
    fn shape_ln_style_dash_absent_prst_dash_and_unrecognized_val_both_default_to_solid() {
        let no_prst_dash = bag_with(br#"<a:ln w="9525"><a:round/></a:ln>"#);
        assert_eq!(
            shape_ln_style(&no_prst_dash).map(|s| s.dash),
            Some(DashPattern::Solid)
        );

        let unrecognized = bag_with(br#"<a:ln w="9525"><a:prstDash val="madeUp"/></a:ln>"#);
        assert_eq!(
            shape_ln_style(&unrecognized).map(|s| s.dash),
            Some(DashPattern::Solid)
        );
    }

    // ---- a:ln/a:headEnd, a:tailEnd (connector arrowhead end types) -----

    /// The real fixture this feature was built against
    /// (`Test_Examples/pptx/python-pptx_test_slides.pptx` slide 1's
    /// "Straight Arrow Connector 14"): only `a:tailEnd type="arrow"`,
    /// no `a:headEnd` at all.
    #[test]
    fn shape_ln_end_arrows_reads_a_tail_only_arrow() {
        let bag = bag_with(br#"<a:ln><a:tailEnd type="arrow"/></a:ln>"#);
        assert_eq!(
            shape_ln_end_arrows(&bag),
            Some(LineEndArrows {
                head: false,
                tail: true,
            })
        );
    }

    /// `type="triangle"` (ECMA-376's own schema enum spelling) is
    /// recognized identically to the `"arrow"` alias, on both ends at
    /// once.
    #[test]
    fn shape_ln_end_arrows_reads_triangle_on_both_ends() {
        let bag =
            bag_with(br#"<a:ln><a:headEnd type="triangle"/><a:tailEnd type="triangle"/></a:ln>"#);
        assert_eq!(
            shape_ln_end_arrows(&bag),
            Some(LineEndArrows {
                head: true,
                tail: true,
            })
        );
    }

    /// v1's disclosed scope: `stealth`/`diamond`/`oval`/`none` end types
    /// all resolve to `false` -- not implemented, not silently painted as
    /// a triangle anyway.
    #[test]
    fn shape_ln_end_arrows_unsupported_types_resolve_to_false() {
        for ty in ["stealth", "diamond", "oval", "none"] {
            let xml = format!(r#"<a:ln><a:headEnd type="{ty}"/><a:tailEnd type="{ty}"/></a:ln>"#);
            let bag = bag_with(xml.as_bytes());
            assert_eq!(
                shape_ln_end_arrows(&bag),
                Some(LineEndArrows::default()),
                "type={ty}"
            );
        }
    }

    #[test]
    fn shape_ln_end_arrows_some_default_for_a_bare_ln_with_no_end_children() {
        let bag = bag_with(br#"<a:ln w="9525"/>"#);
        assert_eq!(shape_ln_end_arrows(&bag), Some(LineEndArrows::default()));
    }

    #[test]
    fn shape_ln_end_arrows_none_for_absent_ln() {
        assert_eq!(shape_ln_end_arrows(&UnknownBag::new()), None);
    }

    // ---- p:style/a:lnRef (style-matrix line-color resolution) ----------

    #[test]
    fn line_style_slot_is_phclr_solid_true_for_a_plain_phclr_entry() {
        let tree = fmt_scheme_theme_tree();
        assert!(line_style_slot_is_phclr_solid(&tree, 1)); // slot 1: ln/solidFill/phClr
    }

    #[test]
    fn line_style_slot_is_phclr_solid_false_for_a_non_phclr_entry() {
        let tree = fmt_scheme_theme_tree();
        assert!(!line_style_slot_is_phclr_solid(&tree, 2)); // slot 2: ln/solidFill/accent3
    }

    #[test]
    fn line_style_slot_is_phclr_solid_false_for_idx_zero_and_out_of_range() {
        let tree = fmt_scheme_theme_tree();
        assert!(!line_style_slot_is_phclr_solid(&tree, 0)); // 0 = "no line" by convention
        assert!(!line_style_slot_is_phclr_solid(&tree, 99));
    }

    // ---- line_style_slot_phclr_ops (the entry's own ops on its phClr) --

    #[test]
    fn line_style_slot_phclr_ops_is_empty_for_a_bare_phclr_entry() {
        let tree = fmt_scheme_theme_tree();
        assert_eq!(line_style_slot_phclr_ops(&tree, 1), Some(vec![])); // bare <a:schemeClr val="phClr"/>
    }

    #[test]
    fn line_style_slot_phclr_ops_reads_the_entrys_own_transform_children() {
        let tree = fmt_scheme_theme_tree();
        // slot 3: <a:schemeClr val="phClr"><a:shade val="50000"/><a:satMod
        // val="80000"/></a:schemeClr>
        assert_eq!(
            line_style_slot_phclr_ops(&tree, 3),
            Some(vec![
                ColorTransformOp::Shade(50_000),
                ColorTransformOp::SatMod(80_000)
            ])
        );
    }

    #[test]
    fn line_style_slot_phclr_ops_none_for_unsupported_or_out_of_range() {
        let tree = fmt_scheme_theme_tree();
        assert_eq!(line_style_slot_phclr_ops(&tree, 0), None); // "no line" marker
        assert_eq!(line_style_slot_phclr_ops(&tree, 2), None); // solidFill/accent3, not phClr
        assert_eq!(line_style_slot_phclr_ops(&tree, 99), None); // out of range
    }

    #[test]
    fn line_style_slot_width_reads_the_entrys_own_w() {
        let tree = fmt_scheme_theme_tree();
        assert_eq!(line_style_slot_width(&tree, 1), Some(6350));
        assert_eq!(line_style_slot_width(&tree, 2), Some(12_700));
    }

    #[test]
    fn line_style_slot_width_none_for_idx_zero_and_out_of_range() {
        let tree = fmt_scheme_theme_tree();
        assert_eq!(line_style_slot_width(&tree, 0), None);
        assert_eq!(line_style_slot_width(&tree, 99), None);
    }

    #[test]
    fn shape_style_line_ref_reads_idx_and_its_own_transform_chain() {
        // The real p:style block this run found in Test_Examples/pptx/
        // poi_shapes.pptx (verbatim, see render_e2e.rs's real-file test).
        let bag = bag_with(
            br#"<p:style><a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef></p:style>"#,
        );
        let style_ref = shape_style_line_ref(&bag).expect("lnRef found");
        assert_eq!(style_ref.idx, 2);
        assert_eq!(
            style_ref.fill,
            FillRef {
                base: FillColorRef::Scheme("accent1".to_string()),
                transforms: vec![ColorTransformOp::Shade(50_000)],
            }
        );
    }

    #[test]
    fn shape_style_line_ref_none_without_a_style_element() {
        let bag = bag_with(br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(shape_style_line_ref(&bag), None);
    }

    /// `Test_Examples/pptx/lo_sd_tdf149588_transparentSolidFill.pptx`
    /// slide 1's "Freeform 17": an `a:ln` whose `a:gradFill` stops are
    /// *all* `<a:alpha val="0"/>`. `resolve_shape_line_color_full`
    /// deliberately resolves no color from a gradient line, and its
    /// caller would then substitute `IMPLICIT_LINE_COLOR` -- turning an
    /// invisible line into a 12pt opaque black outline. This predicate
    /// is what stops that.
    #[test]
    fn shape_ln_is_fully_transparent_detects_an_all_alpha_zero_grad_fill() {
        let (scheme, map) = scheme_and_map();
        let sp_pr = bag_with(
            br#"<a:ln w="152400" cap="rnd"><a:gradFill flip="none" rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="accent1"><a:alpha val="0"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="accent1"><a:lumMod val="75000"/><a:alpha val="0"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="0" scaled="1"/></a:gradFill><a:round/></a:ln>"#,
        );
        assert!(shape_ln_is_fully_transparent(&sp_pr, &map, &scheme));
    }

    /// The narrowing that keeps this fix from swallowing real lines: a
    /// gradient with even one non-transparent stop is still "a real line
    /// this engine cannot resolve a color from", so it keeps its
    /// pre-existing `IMPLICIT_LINE_COLOR` fallback.
    #[test]
    fn shape_ln_is_fully_transparent_is_false_when_any_grad_stop_is_opaque() {
        let (scheme, map) = scheme_and_map();
        let sp_pr = bag_with(
            br#"<a:ln w="152400"><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="accent1"><a:alpha val="0"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="accent1"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill></a:ln>"#,
        );
        assert!(!shape_ln_is_fully_transparent(&sp_pr, &map, &scheme));
    }

    /// The same slide's other six freeforms spell the identical intent as
    /// `a:solidFill`; those already resolved correctly end-to-end (their
    /// alpha survives into `ResolvedColor::a`), but the predicate must
    /// still mean what its name says for that fill kind too.
    #[test]
    fn shape_ln_is_fully_transparent_covers_solid_fill_and_ignores_opaque_lines() {
        let (scheme, map) = scheme_and_map();
        let transparent = bag_with(
            br#"<a:ln w="152400"><a:solidFill><a:schemeClr val="accent1"><a:lumMod val="60000"/><a:alpha val="0"/></a:schemeClr></a:solidFill></a:ln>"#,
        );
        assert!(shape_ln_is_fully_transparent(&transparent, &map, &scheme));
        let opaque = bag_with(
            br#"<a:ln w="152400"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln>"#,
        );
        assert!(!shape_ln_is_fully_transparent(&opaque, &map, &scheme));
        // A partially transparent line is still a visible line.
        let half = bag_with(
            br#"<a:ln w="152400"><a:solidFill><a:schemeClr val="accent1"><a:alpha val="20000"/></a:schemeClr></a:solidFill></a:ln>"#,
        );
        assert!(!shape_ln_is_fully_transparent(&half, &map, &scheme));
        // No a:ln at all, and an a:ln with no fill child: neither is a
        // transparency declaration.
        assert!(!shape_ln_is_fully_transparent(&UnknownBag::new(), &map, &scheme));
        let bare = bag_with(br#"<a:ln w="152400"><a:prstDash val="solid"/></a:ln>"#);
        assert!(!shape_ln_is_fully_transparent(&bare, &map, &scheme));
    }

    #[test]
    fn resolve_shape_line_color_full_prefers_direct_ln_over_style_ref() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style>"#,
        );
        let sp_pr_bag =
            bag_with(br#"<a:ln><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#);
        assert_eq!(
            resolve_shape_line_color_full(&shape_bag, &sp_pr_bag, Some(&theme), &map, &scheme),
            Some(ResolvedColor {
                r: 0,
                g: 255,
                b: 0,
                a: 255
            }),
            "the shape's own direct a:ln solidFill must win over the style reference"
        );
    }

    #[test]
    fn resolve_shape_line_color_full_falls_back_to_lnref_via_phclr_slot() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4, mapped identity
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style>"#,
        );
        let empty_sp_pr = UnknownBag::new();
        assert_eq!(
            resolve_shape_line_color_full(&shape_bag, &empty_sp_pr, Some(&theme), &map, &scheme),
            Some(ResolvedColor {
                r: 0x44,
                g: 0x72,
                b: 0xC4,
                a: 255
            })
        );
    }

    #[test]
    fn resolve_shape_line_color_full_applies_the_lnrefs_own_transform_chain() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4, mapped identity
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:lnRef idx="1"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:lnRef></p:style>"#,
        );
        let empty_sp_pr = UnknownBag::new();
        let resolved =
            resolve_shape_line_color_full(&shape_bag, &empty_sp_pr, Some(&theme), &map, &scheme)
                .expect("resolves");
        let expected =
            apply_color_transforms((0x44, 0x72, 0xC4), &[ColorTransformOp::Shade(50_000)]);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (expected.r, expected.g, expected.b)
        );
    }

    #[test]
    fn resolve_shape_line_color_full_none_when_style_slot_is_unsupported_or_no_line() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let empty_sp_pr = UnknownBag::new();

        // idx=2 is a non-phClr (accent3) slot -- present but unsupported.
        let non_phclr_bag = bag_with(
            br#"<p:style><a:lnRef idx="2"><a:schemeClr val="accent1"/></a:lnRef></p:style>"#,
        );
        assert_eq!(
            resolve_shape_line_color_full(
                &non_phclr_bag,
                &empty_sp_pr,
                Some(&theme),
                &map,
                &scheme
            ),
            None
        );

        // idx=0 is the "no line" marker.
        let no_line_bag = bag_with(
            br#"<p:style><a:lnRef idx="0"><a:schemeClr val="accent1"/></a:lnRef></p:style>"#,
        );
        assert_eq!(
            resolve_shape_line_color_full(&no_line_bag, &empty_sp_pr, Some(&theme), &map, &scheme),
            None
        );
    }

    #[test]
    fn resolve_shape_line_color_full_composes_the_lnrefs_own_ops_with_the_entrys_own_ops_in_order()
    {
        // idx=3's lnStyleLst entry is <a:schemeClr val="phClr"><a:shade
        // val="50000"/><a:satMod val="80000"/></a:schemeClr> (this run's
        // own addition to the fixture). The lnRef's own child also
        // carries a tint -- the lnRef's own op must apply first
        // (substituting for phClr), then the entry's two ops on top, in
        // the entry's own authored order.
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4, mapped identity
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:lnRef idx="3"><a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr></a:lnRef></p:style>"#,
        );
        let empty_sp_pr = UnknownBag::new();
        let resolved =
            resolve_shape_line_color_full(&shape_bag, &empty_sp_pr, Some(&theme), &map, &scheme)
                .expect("resolves");

        let expected = apply_color_transforms(
            (0x44, 0x72, 0xC4),
            &[
                ColorTransformOp::Tint(40_000),
                ColorTransformOp::Shade(50_000),
                ColorTransformOp::SatMod(80_000),
            ],
        );
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (expected.r, expected.g, expected.b),
            "the lnRef's own tint must apply before the lnStyleLst entry's own shade+satMod"
        );
    }

    // ---- effect (a:effectRef / a:effectStyleLst / a:outerShdw) ----

    /// A theme whose `a:effectStyleLst` copies the real
    /// `Test_Examples/pptx/poi_54542_cropped_bitmap.pptx` theme1.xml's
    /// own first two entries byte-for-byte (Office's long-standing
    /// default effect style matrix: entry 2 is the `blurRad="40000"
    /// dist="23000" dir="5400000"` 35%-black `a:outerShdw` the whole
    /// slide's shapes reference), plus two hand-authored entries this
    /// suite needs: entry 3 swaps the literal color for
    /// `<a:schemeClr val="phClr">` with its own op (the substitution
    /// case, with real `a:scene3d`/`a:sp3d` siblings to prove the
    /// `a:effectLst` descent isn't confused by them); entry 4 is the
    /// schema-legal empty `<a:effectLst/>` (a real "no effects" entry).
    /// Kept separate from [`FMT_SCHEME_THEME`] so no existing test's own
    /// list numbering is disturbed.
    fn effect_style_theme_tree() -> RawTree {
        const EFFECT_STYLE_THEME: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
      </a:lnStyleLst>
      <a:effectStyleLst>
        <a:effectStyle><a:effectLst><a:outerShdw blurRad="40000" dist="20000" dir="5400000" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="38000"/></a:srgbClr></a:outerShdw></a:effectLst></a:effectStyle>
        <a:effectStyle><a:effectLst><a:outerShdw blurRad="40000" dist="23000" dir="5400000" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="35000"/></a:srgbClr></a:outerShdw></a:effectLst></a:effectStyle>
        <a:effectStyle><a:effectLst><a:outerShdw blurRad="40000" dist="23000" dir="5400000" rotWithShape="0"><a:schemeClr val="phClr"><a:alpha val="40000"/></a:schemeClr></a:outerShdw></a:effectLst><a:scene3d><a:camera prst="orthographicFront"><a:rot lat="0" lon="0" rev="0"/></a:camera><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d><a:bevelT w="63500" h="25400"/></a:sp3d></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
      </a:effectStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;
        RawTree::parse(EFFECT_STYLE_THEME, &XmlLimits::default()).expect("parses")
    }

    #[test]
    fn shape_style_effect_ref_reads_idx_and_color_from_the_real_fixture_style_bytes() {
        // The exact p:style block all six p:sp of
        // Test_Examples/pptx/poi_54542_cropped_bitmap.pptx slide1 carry
        // (verbatim, see render_e2e.rs's real-file test).
        let bag = bag_with(
            br#"<p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="3"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="2"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#,
        );
        let style_ref = shape_style_effect_ref(&bag).expect("effectRef found");
        assert_eq!(style_ref.idx, 2);
        assert_eq!(
            style_ref.color,
            FillRef {
                base: FillColorRef::Scheme("accent1".to_string()),
                transforms: vec![],
            }
        );
    }

    #[test]
    fn shape_style_effect_ref_none_without_a_style_element() {
        let bag = bag_with(br#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
        assert_eq!(shape_style_effect_ref(&bag), None);
    }

    #[test]
    fn effect_style_slot_outer_shadow_resolves_the_real_office_default_entry() {
        let (scheme, map) = scheme_and_map();
        let theme = effect_style_theme_tree();
        // The effectRef's own accent1 child is unused for a literal
        // srgbClr entry -- passed anyway, exactly as the fixture authors.
        let ref_color = FillRef {
            base: FillColorRef::Scheme("accent1".to_string()),
            transforms: vec![],
        };
        let shadow = effect_style_slot_outer_shadow(&theme, 2, &ref_color, &map, &scheme)
            .expect("entry 2 resolves");
        assert_eq!(
            (
                shadow.color.r,
                shadow.color.g,
                shadow.color.b,
                shadow.color.a
            ),
            (0, 0, 0, 89),
            "srgbClr 000000 at alpha 35000 -> 35% of 255 = 89"
        );
        assert_eq!(
            (shadow.dx_emu, shadow.dy_emu, shadow.blur_emu),
            (0, 23_000, 40_000),
            "dir=5400000 (90 deg, straight down) decomposes dist=23000 to (0, +23000)"
        );
    }

    #[test]
    fn effect_style_slot_outer_shadow_none_for_idx_zero_out_of_range_or_effectless_entry() {
        let (scheme, map) = scheme_and_map();
        let theme = effect_style_theme_tree();
        let ref_color = FillRef {
            base: FillColorRef::Scheme("accent1".to_string()),
            transforms: vec![],
        };
        // idx=0 is the "no effect" marker.
        assert_eq!(
            effect_style_slot_outer_shadow(&theme, 0, &ref_color, &map, &scheme),
            None
        );
        // Out of range.
        assert_eq!(
            effect_style_slot_outer_shadow(&theme, 99, &ref_color, &map, &scheme),
            None
        );
        // Entry 4 is the schema-legal empty <a:effectLst/> -- a real "no
        // effects" entry, not an error.
        assert_eq!(
            effect_style_slot_outer_shadow(&theme, 4, &ref_color, &map, &scheme),
            None
        );
    }

    #[test]
    fn effect_style_slot_outer_shadow_substitutes_phclr_composing_ref_ops_then_entry_ops() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4, mapped identity
        let theme = effect_style_theme_tree();
        // Entry 3's own color child is <a:schemeClr val="phClr"><a:alpha
        // val="40000"/></a:schemeClr> (plus real scene3d/sp3d siblings
        // after the a:effectLst). The effectRef's own child carries a
        // shade -- the ref's op must apply first (substituting for
        // phClr), then the entry's own alpha on top.
        let ref_color = FillRef {
            base: FillColorRef::Scheme("accent1".to_string()),
            transforms: vec![ColorTransformOp::Shade(50_000)],
        };
        let shadow = effect_style_slot_outer_shadow(&theme, 3, &ref_color, &map, &scheme)
            .expect("entry 3 resolves via phClr substitution");
        let expected = apply_color_transforms(
            (0x44, 0x72, 0xC4),
            &[
                ColorTransformOp::Shade(50_000),
                ColorTransformOp::Alpha(40_000),
            ],
        );
        assert_eq!(
            shadow.color, expected,
            "the effectRef's own shade must apply before the entry's own alpha"
        );
        assert_eq!((shadow.dx_emu, shadow.dy_emu, shadow.blur_emu), (0, 23_000, 40_000));
    }

    #[test]
    fn resolve_shape_effect_shadow_full_direct_effectlst_wins_over_the_style_ref() {
        let (scheme, map) = scheme_and_map();
        let theme = effect_style_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:effectRef idx="2"><a:schemeClr val="accent1"/></a:effectRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(
            br#"<a:effectLst><a:outerShdw blurRad="12700" dist="10000" dir="0"><a:srgbClr val="FF0000"><a:alpha val="50000"/></a:srgbClr></a:outerShdw></a:effectLst>"#,
        );
        let shadow = resolve_shape_effect_shadow_full(
            &shape_bag,
            &sp_pr_bag,
            Some(&theme),
            &map,
            &scheme,
        )
        .expect("the direct a:effectLst resolves");
        assert_eq!(
            (
                shadow.color.r,
                shadow.color.g,
                shadow.color.b,
                shadow.color.a
            ),
            (255, 0, 0, 128),
            "the direct outerShdw's own red at 50% -- not the style entry's black"
        );
        assert_eq!(
            (shadow.dx_emu, shadow.dy_emu, shadow.blur_emu),
            (10_000, 0, 12_700),
            "dir=0 decomposes dist=10000 to (+10000, 0)"
        );
    }

    #[test]
    fn resolve_shape_effect_shadow_full_empty_direct_effectlst_suppresses_the_style_ref() {
        let (scheme, map) = scheme_and_map();
        let theme = effect_style_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:effectRef idx="2"><a:schemeClr val="accent1"/></a:effectRef></p:style>"#,
        );
        // An explicit, empty effect list is a real "no effects"
        // declaration -- direct properties win full stop, the style ref
        // must never resurrect a shadow.
        let sp_pr_bag = bag_with(br#"<a:effectLst/>"#);
        assert_eq!(
            resolve_shape_effect_shadow_full(&shape_bag, &sp_pr_bag, Some(&theme), &map, &scheme),
            None
        );
    }

    #[test]
    fn resolve_shape_effect_shadow_full_falls_back_to_the_style_ref_and_degrades_without_a_theme()
    {
        let (scheme, map) = scheme_and_map();
        let theme = effect_style_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:effectRef idx="2"><a:schemeClr val="accent1"/></a:effectRef></p:style>"#,
        );
        let empty_sp_pr = UnknownBag::new();
        let shadow = resolve_shape_effect_shadow_full(
            &shape_bag,
            &empty_sp_pr,
            Some(&theme),
            &map,
            &scheme,
        )
        .expect("no direct effects: the style ref's entry 2 resolves");
        assert_eq!(
            (
                shadow.color.r,
                shadow.color.g,
                shadow.color.b,
                shadow.color.a,
                shadow.dx_emu,
                shadow.dy_emu,
                shadow.blur_emu
            ),
            (0, 0, 0, 89, 0, 23_000, 40_000)
        );
        // Graceful degrade: no theme tree means no style-matrix tier --
        // None, never a panic, never a fabricated shadow.
        assert_eq!(
            resolve_shape_effect_shadow_full(&shape_bag, &empty_sp_pr, None, &map, &scheme),
            None
        );
    }

    // -- run_direct_outer_shadow / lst_style_level_outer_shadow /
    //    master_tx_style_outer_shadow (the run-level text-shadow chain) --

    /// `Test_Examples/pptx/poi_45541_Footer.pptx` slide1's own attribution
    /// run (`"Antonio Vives"`, and every sibling run in that text box)
    /// carries this exact `a:rPr/a:effectLst` verbatim -- tier 1 of the
    /// run-shadow chain, and the real fixture proof for
    /// [`run_direct_outer_shadow`] itself.
    #[test]
    fn run_direct_outer_shadow_reads_the_real_poi_45541_footer_attribution_run_entry() {
        let (scheme, map) = scheme_and_map();
        let bag = bag_with(
            br#"<a:effectLst><a:outerShdw blurRad="38100" dist="38100" dir="2700000" algn="tl"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst>"#,
        );
        let shadow = run_direct_outer_shadow(&bag, &map, &scheme)
            .expect("the run's own direct a:effectLst resolves");
        assert_eq!(
            (shadow.color.r, shadow.color.g, shadow.color.b, shadow.color.a),
            (0, 0, 0, 255),
            "opaque black, the real fixture's own literal srgbClr"
        );
        // Cross-checked against the same trusted trig primitive every
        // other shadow reader in this module already delegates to, not
        // hand-rounded -- dir=2700000 (45 degrees) has no exact integer
        // decomposition, unlike the dir=0/dir=5400000 fixtures this
        // module's other shadow tests use.
        assert_eq!(
            (shadow.dx_emu, shadow.dy_emu, shadow.blur_emu),
            (
                shadow_offset_emu(38_100, 2_700_000).0,
                shadow_offset_emu(38_100, 2_700_000).1,
                38_100
            )
        );
    }

    /// A run whose `a:rPr` bag has no `a:effectLst` entry at all (the real
    /// fixture's own title run, `"Removing financing obstacles..."`, whose
    /// `a:rPr` authors only `a:solidFill`/`a:cs`) -- `None`, "nothing
    /// authored here", not a fabricated shadow; this is exactly the case
    /// the placeholder/master chain (`xenon_core::text`) must fall through
    /// on.
    #[test]
    fn run_direct_outer_shadow_none_when_the_run_authors_no_effectlst() {
        let (scheme, map) = scheme_and_map();
        let bag = bag_with(
            br#"<a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:cs typeface="Times New Roman"/>"#,
        );
        assert_eq!(run_direct_outer_shadow(&bag, &map, &scheme), None);
    }

    /// An authored-but-empty `<a:effectLst/>` is a real, explicit "no
    /// effects" declaration -- `None`, same posture
    /// [`shape_direct_outer_shadow`]'s own empty-list case already takes,
    /// and (unlike the no-`a:effectLst`-at-all case above) this one must
    /// NOT let the placeholder/master chain continue past it once threaded
    /// through `xenon_core::text` -- direct properties win full stop.
    #[test]
    fn run_direct_outer_shadow_none_for_an_explicit_empty_effectlst() {
        let (scheme, map) = scheme_and_map();
        let bag = bag_with(br#"<a:effectLst/>"#);
        assert_eq!(run_direct_outer_shadow(&bag, &map, &scheme), None);
    }

    #[test]
    fn lst_style_level_outer_shadow_reads_a_placeholder_lst_style_level_entry() {
        let (scheme, map) = scheme_and_map();
        let bag = bag_with(
            br#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:effectLst><a:outerShdw blurRad="12700" dist="10000" dir="0"><a:srgbClr val="FF0000"><a:alpha val="50000"/></a:srgbClr></a:outerShdw></a:effectLst></a:defRPr></a:lvl1pPr></a:lstStyle>"#,
        );
        let shadow = lst_style_level_outer_shadow(&bag, 0, &map, &scheme)
            .expect("the placeholder's own lstStyle level entry resolves");
        assert_eq!(
            (
                shadow.color.r,
                shadow.color.g,
                shadow.color.b,
                shadow.color.a,
                shadow.dx_emu,
                shadow.dy_emu,
                shadow.blur_emu
            ),
            (255, 0, 0, 128, 10_000, 0, 12_700),
            "dir=0 decomposes dist=10000 to (+10000, 0), same as this module's own \
             shape-level outerShdw tests"
        );
    }

    /// A level with no matching `a:lvlNpPr` entry resolves `None` --
    /// "nothing to inherit at this level", the identical posture every
    /// sibling `lst_style_level_*` reader in this module already takes.
    #[test]
    fn lst_style_level_outer_shadow_none_when_the_level_has_no_entry() {
        let (scheme, map) = scheme_and_map();
        let bag = bag_with(
            br#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:effectLst><a:outerShdw blurRad="100" dist="100" dir="0"><a:srgbClr val="111111"/></a:outerShdw></a:effectLst></a:defRPr></a:lvl1pPr></a:lstStyle>"#,
        );
        assert_eq!(lst_style_level_outer_shadow(&bag, 1, &map, &scheme), None);
    }

    /// `Test_Examples/pptx/poi_45541_Footer.pptx` slide1's own title run
    /// (`"Removing financing obstacles through project structuring"`)
    /// authors no `a:rPr/a:effectLst` of its own, and its slide/layout/
    /// master title placeholder's own `a:lstStyle` is empty at every
    /// level -- yet real PowerPoint still renders the same shadow behind
    /// it as the slide's own directly-shadowed attribution runs, because
    /// this exact `<p:titleStyle><a:lvl1pPr><a:defRPr><a:effectLst>` entry
    /// (verbatim from the real `ppt/slideMasters/slideMaster1.xml`, same
    /// `blurRad`/`dist`/`dir` triple the direct runs author) is where it
    /// actually lives. The real, pixel-verified root cause this whole
    /// chain closes.
    #[test]
    fn master_tx_style_outer_shadow_reads_the_real_poi_45541_footer_title_style_entry() {
        let (scheme, map) = scheme_and_map();
        let master = master_tree_with(
            br#"<p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="4400"><a:effectLst><a:outerShdw blurRad="38100" dist="38100" dir="2700000" algn="tl"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle/><p:otherStyle/></p:txStyles>"#,
        );
        let shadow = master_tx_style_outer_shadow(&master, Some("title"), 0, &map, &scheme)
            .expect("the master titleStyle's own lvl1 entry resolves");
        assert_eq!(
            (shadow.color.r, shadow.color.g, shadow.color.b, shadow.color.a),
            (0, 0, 0, 255)
        );
        assert_eq!(shadow.blur_emu, 38_100);
        // A `ctrTitle`-typed placeholder shares the same `titleStyle`
        // list (LR-A1's own type-equivalence class) -- `body` must not.
        assert_eq!(
            master_tx_style_outer_shadow(&master, Some("ctrTitle"), 0, &map, &scheme)
                .map(|s| s.blur_emu),
            Some(38_100)
        );
        assert_eq!(
            master_tx_style_outer_shadow(&master, Some("body"), 0, &map, &scheme),
            None,
            "bodyStyle authors no effectLst in this fixture -- must not leak titleStyle's"
        );
    }

    /// A master with no `p:txStyles` element at all resolves `None`, never
    /// a panic -- the identical posture [`master_tx_style_solid_fill_none_
    /// when_no_txstyles_at_all`] already establishes for the color tier.
    #[test]
    fn master_tx_style_outer_shadow_none_when_no_txstyles_at_all() {
        let (scheme, map) = scheme_and_map();
        let master = master_tree_with(b"");
        assert_eq!(
            master_tx_style_outer_shadow(&master, Some("title"), 0, &map, &scheme),
            None
        );
    }

    // ---- gradient text fill (a:gradFill in a run's a:rPr) ----

    /// A run's own linear gradient resolves to the same [`ResolvedGradient`] a shape's fill does: five stops in the shape of `lo_sd_tdf114848` slide 2's (light, light, dark,
    /// light, light at 0 / 9 / 50 / 79 / 100 %) blend in plain sRGB, two stops end to end ease on PowerPoint's S-curve, and an `a:path` gradient (no axis) or a solid fill is
    /// no linear gradient at all, so the run keeps its flat mean colour.
    #[test]
    fn run_direct_gradient_reads_a_runs_linear_gradient_and_declines_a_path_one() {
        let (scheme, map) = scheme_and_map();
        let five = run_direct_gradient(&bag_with(br#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="C8C8C8"/></a:gs><a:gs pos="9000"><a:srgbClr val="B0B0B0"/></a:gs><a:gs pos="50000"><a:srgbClr val="202020"/></a:gs><a:gs pos="79000"><a:srgbClr val="B0B0B0"/></a:gs><a:gs pos="100000"><a:srgbClr val="C8C8C8"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill>"#), &map, &scheme)
            .expect("a linear gradient");
        assert_eq!(five.angle_60000ths, 5_400_000);
        assert_eq!(
            five.stops.iter().map(|s| s.pos).collect::<Vec<_>>(),
            vec![0, 9_000, 50_000, 79_000, 100_000]
        );
        assert_eq!(
            (
                five.stops[2].color.r,
                five.stops[2].color.g,
                five.stops[2].color.b
            ),
            (0x20, 0x20, 0x20)
        );
        assert_eq!(five.interpolation, GradientInterpolation::Srgb);
        let two = run_direct_gradient(&bag_with(br#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill>"#), &map, &scheme)
            .expect("a linear gradient");
        assert_eq!(
            (two.angle_60000ths, two.interpolation),
            (0, GradientInterpolation::GammaSigma)
        );
        assert_eq!(run_direct_gradient(&bag_with(br#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:path path="circle"/></a:gradFill>"#), &map, &scheme), None);
        assert_eq!(
            run_direct_gradient(
                &bag_with(br#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#),
                &map,
                &scheme
            ),
            None
        );
    }

    // ---- text reflection (a:reflection in a run's / list level's / master title style's a:effectLst) ----

    /// The Treck theme's title style, verbatim from `Test_Examples/pptx/poi_themes.pptx`'s `ppt/slideMasters/slideMaster5.xml`: a `p:titleStyle` whose level-1 `a:defRPr` carries
    /// `<a:reflection blurRad="12700" stA="48000" endA="300" endPos="55000" dir="5400000" sy="-90000" algn="bl" rotWithShape="0"/>`. Every attribute not authored takes ECMA's default
    /// (`stPos` 0, `dist` 0, `fadeDir` 90 degrees, `sx` 100%, no skew), `dir` and `sy` are authored because their defaults (0 degrees, +100%) would be a right-hand, unflipped copy.
    #[test]
    fn master_tx_style_reflection_reads_the_real_poi_themes_title_style_entry() {
        let master = master_tree_with(
            br#"<p:txStyles><p:titleStyle><a:lvl1pPr algn="l" rtl="0"><a:spcBef><a:spcPct val="0"/></a:spcBef><a:buNone/><a:defRPr kumimoji="0" sz="3600" kern="1200" cap="all" baseline="0"><a:solidFill><a:schemeClr val="tx2"/></a:solidFill><a:effectLst><a:reflection blurRad="12700" stA="48000" endA="300" endPos="55000" dir="5400000" sy="-90000" algn="bl" rotWithShape="0"/></a:effectLst><a:latin typeface="+mj-lt"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr sz="2000"/></a:lvl1pPr></p:bodyStyle></p:txStyles>"#,
        );
        let reflection = master_tx_style_reflection(&master, Some("title"), 0)
            .expect("the master titleStyle's level-1 entry authors an effect list")
            .expect("and the list holds a reflection");
        assert_eq!(
            reflection,
            ResolvedReflection {
                blur_emu: 12_700,
                st_alpha_pct1000: 48_000,
                st_pos_pct1000: 0,
                end_alpha_pct1000: 300,
                end_pos_pct1000: 55_000,
                dist_emu: 0,
                dir_60000ths: 5_400_000,
                fade_dir_60000ths: 5_400_000,
                sx_pct1000: 100_000,
                sy_pct1000: -90_000,
                skew_60000ths: (0, 0),
                algn_bottom: true,
            }
        );
        assert!(reflection.is_modelled());
        assert_eq!(
            master_tx_style_reflection(&master, Some("ctrTitle"), 0).flatten(),
            Some(reflection),
            "a ctrTitle shares the title list"
        );
        assert_eq!(
            master_tx_style_reflection(&master, Some("body"), 0),
            None,
            "the bodyStyle authors no effect list: the title's must not leak into it, and the search goes on"
        );
    }

    /// A reflection whose `@dir` / `@sy` stay at ECMA's defaults is a right-hand, unflipped copy: recognised, never modelled (the painter only draws the downward mirror image).
    #[test]
    fn a_reflection_with_default_direction_and_scale_is_not_modelled() {
        let reflection = reflection_in_effect_lst_text(r#"<a:effectLst><a:reflection blurRad="6350" stA="52000" endPos="35000"/></a:effectLst>"#)
            .expect("parses");
        assert_eq!(
            (reflection.dir_60000ths, reflection.sy_pct1000),
            (0, 100_000)
        );
        assert!(!reflection.is_modelled());
        let skewed = reflection_in_effect_lst_text(
            r#"<a:effectLst><a:reflection dir="5400000" sy="-100000" kx="-2000000" algn="bl"/></a:effectLst>"#,
        )
        .expect("parses");
        assert!(!skewed.is_modelled(), "a skewed reflection is not modelled");
        let top = reflection_in_effect_lst_text(
            r#"<a:effectLst><a:reflection dir="5400000" sy="-100000" algn="tl"/></a:effectLst>"#,
        )
        .expect("parses");
        assert!(
            !top.is_modelled(),
            "a top-aligned reflection is not modelled"
        );
        assert_eq!(reflection_in_effect_lst_text("<a:effectLst/>"), None);
    }

    /// The run's own effect list ends the search: an `a:effectLst` REPLACES every inherited effect (`Some(None)` = "this run has a list and it holds no reflection"), where no list at all
    /// (`None`) lets the placeholder and master tiers speak.
    #[test]
    fn run_direct_reflection_tells_no_list_from_an_empty_one_from_a_reflection() {
        assert_eq!(
            run_direct_reflection(&bag_with(
                br#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#
            )),
            None
        );
        assert_eq!(
            run_direct_reflection(&bag_with(br#"<a:effectLst/>"#)),
            Some(None)
        );
        assert_eq!(
            run_direct_reflection(&bag_with(br#"<a:effectLst><a:outerShdw blurRad="1" dist="1" dir="0"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst>"#)),
            Some(None),
            "a shadow-only list holds no reflection and still replaces the inherited one"
        );
        let own = run_direct_reflection(&bag_with(
            br#"<a:effectLst><a:reflection blurRad="0" stA="60000" endPos="40000" dist="25400" dir="5400000" sy="-100000" algn="bl"/></a:effectLst>"#,
        ))
        .expect("a list")
        .expect("with a reflection");
        assert_eq!(
            (own.st_alpha_pct1000, own.end_pos_pct1000, own.dist_emu),
            (60_000, 40_000, 25_400)
        );
        assert!(own.is_modelled());
    }

    /// A placeholder shape's own list-style level carries it the same way.
    #[test]
    fn lst_style_level_reflection_reads_a_placeholder_lst_style_level_entry() {
        let bag = bag_with(
            br#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:effectLst><a:reflection stA="30000" dir="5400000" sy="-100000" algn="bl"/></a:effectLst></a:defRPr></a:lvl1pPr><a:lvl2pPr><a:defRPr/></a:lvl2pPr></a:lstStyle>"#,
        );
        let reflection = lst_style_level_reflection(&bag, 0)
            .expect("level 1 authors a list")
            .expect("with a reflection");
        assert_eq!(reflection.st_alpha_pct1000, 30_000);
        assert_eq!(
            lst_style_level_reflection(&bag, 1),
            None,
            "level 2 has a defRPr and no effect list"
        );
        assert_eq!(lst_style_level_reflection(&bag, 5), None, "no entry at all");
    }

    // ---- soft edge (a:softEdge@rad direct / p:style/a:effectRef) ----

    /// A dedicated `a:effectStyleLst` fixture for the soft-edge tests below
    /// -- [`effect_style_theme_tree`]'s own sibling, since that fixture's
    /// four entries author only `a:outerShdw` (or an empty `<a:effectLst/>`),
    /// none of them `a:softEdge`. Entry 1 authors a soft edge (`rad =
    /// 127000`, LibreOffice's own `lo_sd_shape-soft-edges.pptx` rectangle
    /// value); entry 2 is the schema-legal empty `<a:effectLst/>` -- a real
    /// "no effects" entry, not an error.
    fn soft_edge_theme_tree() -> RawTree {
        const SOFT_EDGE_THEME: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
      </a:lnStyleLst>
      <a:effectStyleLst>
        <a:effectStyle><a:effectLst><a:softEdge rad="127000"/></a:effectLst></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
      </a:effectStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;
        RawTree::parse(SOFT_EDGE_THEME, &XmlLimits::default()).expect("parses")
    }

    #[test]
    fn effect_style_slot_soft_edge_resolves_the_rad_attribute() {
        let theme = soft_edge_theme_tree();
        let soft_edge = effect_style_slot_soft_edge(&theme, 1).expect("entry 1 resolves");
        assert_eq!(soft_edge.rad_emu, 127_000);
    }

    #[test]
    fn effect_style_slot_soft_edge_none_for_idx_zero_out_of_range_or_effectless_entry() {
        let theme = soft_edge_theme_tree();
        // idx=0 is the "no effect" marker.
        assert_eq!(effect_style_slot_soft_edge(&theme, 0), None);
        // Out of range.
        assert_eq!(effect_style_slot_soft_edge(&theme, 99), None);
        // Entry 2 is the schema-legal empty <a:effectLst/> -- a real "no
        // effects" entry, not an error.
        assert_eq!(effect_style_slot_soft_edge(&theme, 2), None);
    }

    /// `a:glow`'s two attributes, read off the fixture that drove the
    /// effect in: `Test_Examples/pptx/lo_sd_shape-text-glow-effect.pptx`
    /// slide1's ellipse authors `<a:glow rad="381000">` in `accent2` at
    /// 95% alpha, directly in its own `p:spPr/a:effectLst`.
    #[test]
    fn shape_direct_glow_reads_its_radius_and_its_resolved_colour() {
        let (scheme, clr_map) = scheme_and_map();
        let sp_pr_bag = bag_with(
            br#"<a:effectLst><a:glow rad="381000"><a:schemeClr val="accent1"><a:alpha val="95000"/></a:schemeClr></a:glow></a:effectLst>"#,
        );
        let glow = shape_direct_glow(&sp_pr_bag, &clr_map, &scheme).expect("resolves");
        assert_eq!(glow.rad_emu, 381_000, "@rad straight through, still EMU");
        assert_eq!(
            (glow.color.r, glow.color.g, glow.color.b),
            (0x44, 0x72, 0xC4),
            "the scheme colour through the colour map: {glow:?}"
        );
        assert_eq!(
            glow.color.a, 242,
            "95% alpha -> 242/255, the halo's own peak coverage: {glow:?}"
        );
    }

    /// An absent `@rad` is ECMA's own `0`, not a guessed radius, and a
    /// glow with no resolvable colour child is no glow at all rather
    /// than a fabricated black one (REL-REQ-5). An `a:effectLst` with no
    /// `a:glow` in it -- including the schema-legal empty one -- is
    /// likewise `None`, never a default.
    #[test]
    fn shape_direct_glow_fabricates_nothing() {
        let (scheme, clr_map) = scheme_and_map();
        let radless = bag_with(
            br#"<a:effectLst><a:glow><a:schemeClr val="accent1"/></a:glow></a:effectLst>"#,
        );
        assert_eq!(
            shape_direct_glow(&radless, &clr_map, &scheme)
                .expect("still a glow")
                .rad_emu,
            0,
            "absent @rad is zero -- a real, if degenerate, no-visible-glow"
        );
        for xml in [
            br#"<a:effectLst><a:glow rad="381000"/></a:effectLst>"#.as_slice(),
            br#"<a:effectLst/>"#.as_slice(),
            br#"<a:effectLst><a:outerShdw blurRad="38100"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst>"#.as_slice(),
        ] {
            assert!(
                shape_direct_glow(&bag_with(xml), &clr_map, &scheme).is_none(),
                "no glow must resolve from {}",
                String::from_utf8_lossy(xml)
            );
        }
        // No `a:effectLst` entry in the bag at all.
        assert!(shape_direct_glow(&UnknownBag::default(), &clr_map, &scheme).is_none());
    }

    #[test]
    fn resolve_shape_soft_edge_full_direct_effectlst_wins_over_the_style_ref() {
        let theme = soft_edge_theme_tree();
        // Style ref points at entry 1 (rad=127000); the shape's own direct
        // effect list authors a different radius -- direct must win.
        let shape_bag = bag_with(
            br#"<p:style><a:effectRef idx="1"><a:schemeClr val="accent1"/></a:effectRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(br#"<a:effectLst><a:softEdge rad="228600"/></a:effectLst>"#);
        let soft_edge =
            resolve_shape_soft_edge_full(&shape_bag, &sp_pr_bag, Some(&theme))
                .expect("the direct a:effectLst resolves");
        assert_eq!(
            soft_edge.rad_emu, 228_600,
            "the direct softEdge's own radius -- not the style entry's 127000"
        );
    }

    #[test]
    fn resolve_shape_soft_edge_full_empty_direct_effectlst_suppresses_the_style_ref() {
        let theme = soft_edge_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:effectRef idx="1"><a:schemeClr val="accent1"/></a:effectRef></p:style>"#,
        );
        // An explicit, empty effect list is a real "no effects"
        // declaration -- direct properties win full stop, the style ref
        // must never resurrect a soft edge.
        let sp_pr_bag = bag_with(br#"<a:effectLst/>"#);
        assert_eq!(
            resolve_shape_soft_edge_full(&shape_bag, &sp_pr_bag, Some(&theme)),
            None
        );
    }

    #[test]
    fn resolve_shape_soft_edge_full_falls_back_to_the_style_ref_and_degrades_without_a_theme() {
        let theme = soft_edge_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:effectRef idx="1"><a:schemeClr val="accent1"/></a:effectRef></p:style>"#,
        );
        let empty_sp_pr = UnknownBag::new();
        let soft_edge = resolve_shape_soft_edge_full(&shape_bag, &empty_sp_pr, Some(&theme))
            .expect("no direct effects: the style ref's entry 1 resolves");
        assert_eq!(soft_edge.rad_emu, 127_000);
        // Graceful degrade: no theme tree means no style-matrix tier --
        // None, never a panic, never a fabricated soft edge.
        assert_eq!(
            resolve_shape_soft_edge_full(&shape_bag, &empty_sp_pr, None),
            None
        );
    }

    #[test]
    fn resolve_shape_soft_edge_full_none_without_any_effect_authored_at_all() {
        // No p:style, no p:spPr/a:effectLst -- the ordinary "shape has no
        // effects" case, same REL-REQ-5 "absent, never fabricated" posture
        // every other resolver in this module already has.
        let shape_bag = UnknownBag::new();
        let empty_sp_pr = UnknownBag::new();
        assert_eq!(
            resolve_shape_soft_edge_full(&shape_bag, &empty_sp_pr, None),
            None
        );
    }

    // ---- stroke width (a:ln@w direct / p:style/a:lnRef, hairline default) ----

    #[test]
    fn resolve_shape_line_width_full_prefers_direct_ln_over_style_ref() {
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style>"#,
        );
        let sp_pr_bag = bag_with(
            br#"<a:ln w="19050"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#,
        );
        assert_eq!(
            resolve_shape_line_width_full(&shape_bag, &sp_pr_bag, &theme),
            19_050,
            "the shape's own direct a:ln@w must win over the style reference"
        );
    }

    #[test]
    fn resolve_shape_line_width_full_falls_back_to_lnrefs_own_width_even_off_a_non_phclr_slot() {
        // idx=2's color (accent3) is unsupported by the color category
        // (not phClr), but width resolution reads a:ln@w directly and
        // does not care about the fill type at all -- a genuine
        // divergence from the color category's own fallback rule.
        let theme = fmt_scheme_theme_tree();
        let shape_bag = bag_with(
            br#"<p:style><a:lnRef idx="2"><a:schemeClr val="accent1"/></a:lnRef></p:style>"#,
        );
        let empty_sp_pr = UnknownBag::new();
        assert_eq!(
            resolve_shape_line_width_full(&shape_bag, &empty_sp_pr, &theme),
            12_700
        );
    }

    #[test]
    fn resolve_shape_line_width_full_defaults_to_the_hairline_constant() {
        let theme = fmt_scheme_theme_tree();
        let empty_sp_pr = UnknownBag::new();

        // No a:ln, no p:style at all.
        assert_eq!(
            resolve_shape_line_width_full(&UnknownBag::new(), &empty_sp_pr, &theme),
            EMU_PER_PX_AT_SCALE_1
        );

        // idx=0 is the "no line" marker -- falls through to the same default.
        let no_line_bag = bag_with(
            br#"<p:style><a:lnRef idx="0"><a:schemeClr val="accent1"/></a:lnRef></p:style>"#,
        );
        assert_eq!(
            resolve_shape_line_width_full(&no_line_bag, &empty_sp_pr, &theme),
            EMU_PER_PX_AT_SCALE_1
        );
    }

    #[test]
    fn resolve_shape_line_width_full_treats_an_explicit_zero_as_the_hairline_default_too() {
        // spec05.tex's own table: "0/absent = hairline rule" -- an
        // authored w="0" is not "invisible line", it is the same
        // documented default as no a:ln@w at all.
        let theme = fmt_scheme_theme_tree();
        let sp_pr_bag =
            bag_with(br#"<a:ln w="0"><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#);
        assert_eq!(
            resolve_shape_line_width_full(&UnknownBag::new(), &sp_pr_bag, &theme),
            EMU_PER_PX_AT_SCALE_1
        );
    }

    #[test]
    fn resolve_slide_strokes_resolves_direct_and_style_ref_and_descends_into_groups() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let direct = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#direct"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(
                    br#"<a:ln><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:ln>"#,
                ),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let unresolved = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#none"),
            cnvpr_id: 2,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::new(),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let inner = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#g#styled"),
            cnvpr_id: 3,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::new(),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: bag_with(
                br#"<p:style><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef></p:style>"#,
            ),
            at: cr(),
        });
        let group = ShapeNode::Group(GroupShape {
            id: ObjectId::from_key("s#g"),
            cnvpr_id: 4,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![inner],
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![direct, unresolved, group]);

        let strokes = resolve_slide_strokes(&tree, &theme, &map, &scheme);
        assert_eq!(
            strokes.len(),
            2,
            "only the two resolvable shapes appear: {strokes:?}"
        );
        let direct_stroke = strokes
            .iter()
            .find(|(id, _)| *id == ObjectId::from_key("s#direct"))
            .expect("direct stroke present");
        assert_eq!(
            (direct_stroke.1.r, direct_stroke.1.g, direct_stroke.1.b),
            (0x11, 0x22, 0x33)
        );
        let group_stroke = strokes
            .iter()
            .find(|(id, _)| *id == ObjectId::from_key("s#g#styled"))
            .expect("group-descended style-ref stroke present");
        assert_eq!(
            (group_stroke.1.r, group_stroke.1.g, group_stroke.1.b),
            (0x44, 0x72, 0xC4)
        );
    }

    /// `ShapeNode::Connector` (`p:cxnSp`) resolves fill/stroke exactly like
    /// `ShapeNode::Shape` -- both wrap the identical `Shape` struct and every
    /// collector in this module matches them with the same `Shape(s) |
    /// Connector(s)` arm (see that variant's own doc comment). This is a
    /// real behavioral check, not just a compile check: a real found file
    /// (`lo_oox_connectorConnection.pptx`) has exactly this shape --
    /// `p:cxnSp` with a direct `a:ln/a:solidFill` and a `p:style/a:fillRef`
    /// -- so both categories must resolve for a connector the same way they
    /// already do for a generic shape.
    #[test]
    fn resolve_slide_fills_and_strokes_treat_a_connector_exactly_like_a_shape() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        // Two separate top-level `p:spPr` children -- real capture puts
        // each in its own bag entry (`bag_with`'s single-entry helper
        // would glue them into one blob instead, which `shape_solid_fill`'s
        // own entry-by-entry scan would then simply not recognize).
        let mut sp_pr_bag = UnknownBag::new();
        sp_pr_bag.push(
            Anchor::AtStart,
            br#"<a:ln><a:solidFill><a:srgbClr val="112233"/></a:solidFill></a:ln>"#.to_vec(),
        );
        sp_pr_bag.push(
            Anchor::AtStart,
            br#"<a:solidFill><a:srgbClr val="445566"/></a:solidFill>"#.to_vec(),
        );
        let connector = ShapeNode::Connector(Shape {
            id: ObjectId::from_key("cxn#direct"),
            cnvpr_id: 7,
            name: String::from("Connector: Elbow 6"),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: sp_pr_bag,
                at: cr(),
            }),
            // A real p:cxnSp never has a p:txBody -- pinned here too, not
            // just asserted by the lift path.
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![connector]);

        let fills = resolve_slide_fills(&tree, &theme, &map, &scheme);
        assert_eq!(fills.len(), 1, "the connector's direct solidFill resolves");
        assert_eq!(
            (fills[0].0, (fills[0].1.r, fills[0].1.g, fills[0].1.b)),
            (ObjectId::from_key("cxn#direct"), (0x44, 0x55, 0x66))
        );

        let strokes = resolve_slide_strokes(&tree, &theme, &map, &scheme);
        assert_eq!(
            strokes.len(),
            1,
            "the connector's direct line color resolves"
        );
        assert_eq!(
            (
                strokes[0].0,
                (strokes[0].1.r, strokes[0].1.g, strokes[0].1.b)
            ),
            (ObjectId::from_key("cxn#direct"), (0x11, 0x22, 0x33))
        );

        // The width/style/kind categories descend the same or-pattern arm
        // too; a quick total-function sanity check that they don't panic
        // or silently skip the connector.
        assert_eq!(resolve_slide_stroke_widths(&tree, &theme).len(), 1);
        assert!(
            crate::shape_kind::slide_path_kinds(&tree).0.is_empty(),
            "no prstGeom on this fixture -> default Rect, not listed"
        );
    }

    /// `ShapeNode::Picture` (`p:pic`) resolves stroke color/width/style
    /// exactly like `ShapeNode::Shape` -- see `resolve_slide_strokes`'s own
    /// doc comment for why Picture is included in every stroke-category
    /// collector (unlike fill, which stays Picture-excluded: a picture's
    /// own decoded pixels are its fill, but its `p:spPr/a:ln` border is the
    /// identical `SpPr` type every other P0 shape kind's own line lives on).
    #[test]
    fn resolve_slide_strokes_treats_a_picture_like_a_shape_for_stroke_but_not_fill() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let mut sp_pr_bag = UnknownBag::new();
        sp_pr_bag.push(
            Anchor::AtStart,
            br#"<a:ln w="19050" cap="rnd"><a:solidFill><a:srgbClr val="112233"/></a:solidFill><a:round/></a:ln>"#.to_vec(),
        );
        // A picture's own fill is its decoded image, never a solid color --
        // this direct solidFill must never surface through the fill
        // category below, even though it would for a plain Shape.
        sp_pr_bag.push(
            Anchor::AtStart,
            br#"<a:solidFill><a:srgbClr val="445566"/></a:solidFill>"#.to_vec(),
        );
        let picture = ShapeNode::Picture(Picture {
            id: ObjectId::from_key("pic#direct"),
            cnvpr_id: 9,
            name: String::from("Picture 1"),
            ph: None,
            image_rel: None,
            image_link: None,
            src_rect: SrcRect::default(),
            grayscale: false,
            alpha_mod_fix_pct1000: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: sp_pr_bag,
                at: cr(),
            }),
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![picture]);

        assert!(
            resolve_slide_fills(&tree, &theme, &map, &scheme).is_empty(),
            "a picture's own a:solidFill must never resolve as a fill color"
        );

        let strokes = resolve_slide_strokes(&tree, &theme, &map, &scheme);
        assert_eq!(
            strokes.len(),
            1,
            "a picture's own direct a:ln color resolves: {strokes:?}"
        );
        assert_eq!(
            (
                strokes[0].0,
                (strokes[0].1.r, strokes[0].1.g, strokes[0].1.b)
            ),
            (ObjectId::from_key("pic#direct"), (0x11, 0x22, 0x33))
        );

        let widths = resolve_slide_stroke_widths(&tree, &theme);
        assert_eq!(widths.len(), 1, "a picture's own direct a:ln@w resolves");
        assert_eq!(widths[0], (ObjectId::from_key("pic#direct"), 19050));

        let styles = resolve_slide_stroke_styles(&tree);
        assert_eq!(
            styles,
            vec![(
                ObjectId::from_key("pic#direct"),
                StrokeStyle {
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    dash: DashPattern::Solid,
                    subpixel_position: false,
                }
            )],
            "a picture's own direct a:ln cap/join resolves: {styles:?}"
        );
    }

    #[test]
    fn resolve_slide_stroke_widths_resolves_every_shape_including_the_hairline_default() {
        let theme = fmt_scheme_theme_tree();

        let direct = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#direct"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(br#"<a:ln w="19050"/>"#),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        // No a:ln at all -- must still get an entry, the hairline default.
        let defaulted = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#defaulted"),
            cnvpr_id: 2,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::new(),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![direct, defaulted]);

        let widths = resolve_slide_stroke_widths(&tree, &theme);
        assert_eq!(
            widths.len(),
            2,
            "every shape gets a width entry: {widths:?}"
        );
        assert_eq!(
            widths
                .iter()
                .find(|(id, _)| *id == ObjectId::from_key("s#direct"))
                .map(|&(_, w)| w),
            Some(19_050)
        );
        assert_eq!(
            widths
                .iter()
                .find(|(id, _)| *id == ObjectId::from_key("s#defaulted"))
                .map(|&(_, w)| w),
            Some(EMU_PER_PX_AT_SCALE_1)
        );
    }

    #[test]
    fn resolve_slide_stroke_styles_resolves_only_shapes_with_their_own_ln() {
        let styled = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#styled"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(br#"<a:ln cap="rnd"><a:round/></a:ln>"#),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let unstyled = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#none"),
            cnvpr_id: 2,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::new(),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![styled, unstyled]);

        let styles = resolve_slide_stroke_styles(&tree);
        assert_eq!(
            styles,
            vec![(
                ObjectId::from_key("s#styled"),
                StrokeStyle {
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    dash: DashPattern::Solid,
                    subpixel_position: false,
                }
            )],
            "only the shape with its own a:ln gets an entry: {styles:?}"
        );
    }

    #[test]
    fn resolve_slide_stroke_styles_resolves_a_shapes_own_prst_dash() {
        let dashed = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#dashed"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(
                    br#"<a:ln w="25400"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:prstDash val="dash"/></a:ln>"#,
                ),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![dashed]);
        let styles = resolve_slide_stroke_styles(&tree);
        assert_eq!(
            styles,
            vec![(
                ObjectId::from_key("s#dashed"),
                StrokeStyle {
                    cap: LineCap::Butt,
                    join: LineJoin::Miter,
                    dash: DashPattern::Dash,
                    subpixel_position: false,
                }
            )],
            "a direct a:ln/a:prstDash resolves through to the styles table: {styles:?}"
        );
    }

    /// The Shape-only coverage above (`resolve_slide_stroke_styles_
    /// resolves_a_shapes_own_prst_dash`) never proved a non-default
    /// `a:prstDash` resolves for a `ShapeNode::Picture` specifically --
    /// flagged as a real, narrow test-coverage gap by the fifty-fourth run
    /// (`docs/PROGRESS.md`) since `collect_stroke_styles` reaches `Picture`
    /// through the exact same `shape_ln_style` call the `Shape`/`Connector`
    /// arm uses (see that function's own `ShapeNode::Picture` match arm and
    /// its doc comment for why Picture is included here unlike every fill
    /// category). Same shared code path, so no production behavior change
    /// is expected -- this closes the coverage gap itself.
    #[test]
    fn resolve_slide_stroke_styles_resolves_a_pictures_own_prst_dash() {
        let dashed = ShapeNode::Picture(Picture {
            id: ObjectId::from_key("pic#dashed"),
            cnvpr_id: 1,
            name: String::from("Picture 1"),
            ph: None,
            image_rel: None,
            image_link: None,
            src_rect: SrcRect::default(),
            grayscale: false,
            alpha_mod_fix_pct1000: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(
                    br#"<a:ln w="25400"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:prstDash val="lgDashDotDot"/></a:ln>"#,
                ),
                at: cr(),
            }),
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![dashed]);
        let styles = resolve_slide_stroke_styles(&tree);
        assert_eq!(
            styles,
            vec![(
                ObjectId::from_key("pic#dashed"),
                StrokeStyle {
                    cap: LineCap::Butt,
                    join: LineJoin::Miter,
                    dash: DashPattern::LgDashDotDot,
                    subpixel_position: false,
                }
            )],
            "a picture's own direct a:ln/a:prstDash resolves through to the styles table, not just its cap/join: {styles:?}"
        );
    }

    // ---- a:ln/a:headEnd, a:tailEnd (connector arrowhead resolution) ----

    /// [`resolve_slide_stroke_arrow_ends`]'s own disclosed narrower scope
    /// (unlike every stroke color/width/style category above): a
    /// `ShapeNode::Connector` with a real arrow end resolves, but a
    /// plain `ShapeNode::Shape` authoring the byte-identical `a:ln/
    /// a:tailEnd type="arrow"` XML does not -- and a connector with no
    /// `a:ln` at all, or one whose `a:headEnd`/`a:tailEnd` resolve to
    /// neither end being a supported arrow type, is simply absent, same
    /// "genuinely partial" posture every other category in this module
    /// already has.
    #[test]
    fn resolve_slide_stroke_arrow_ends_resolves_only_connectors_with_a_real_arrow() {
        let arrow_xml = br#"<a:ln><a:tailEnd type="arrow"/></a:ln>"#;
        let connector_with_arrow = ShapeNode::Connector(Shape {
            id: ObjectId::from_key("cxn#arrow"),
            cnvpr_id: 1,
            name: String::from("Straight Arrow Connector 14"),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(arrow_xml),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let plain_shape_same_xml = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("s#not-a-connector"),
            cnvpr_id: 2,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(arrow_xml),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let connector_no_arrow = ShapeNode::Connector(Shape {
            id: ObjectId::from_key("cxn#none"),
            cnvpr_id: 3,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(br#"<a:ln w="9525"/>"#),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![
            connector_with_arrow,
            plain_shape_same_xml,
            connector_no_arrow,
        ]);

        let arrow_ends = resolve_slide_stroke_arrow_ends(&tree);
        assert_eq!(
            arrow_ends,
            vec![(
                ObjectId::from_key("cxn#arrow"),
                LineEndArrows {
                    head: false,
                    tail: true,
                }
            )],
            "only the connector with a real, supported arrow end appears: {arrow_ends:?}"
        );
    }

    /// Same recursion shape [`collect_stroke_styles`] already proves for
    /// the style category: a connector nested inside a `p:grpSp` still
    /// resolves.
    #[test]
    fn resolve_slide_stroke_arrow_ends_descends_into_groups() {
        let nested = ShapeNode::Connector(Shape {
            id: ObjectId::from_key("cxn#nested"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: bag_with(br#"<a:ln><a:headEnd type="triangle"/></a:ln>"#),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let group = ShapeNode::Group(GroupShape {
            id: ObjectId::from_key("g#1"),
            cnvpr_id: 2,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![nested],
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let tree = tree_of_shapes(vec![group]);

        assert_eq!(
            resolve_slide_stroke_arrow_ends(&tree),
            vec![(
                ObjectId::from_key("cxn#nested"),
                LineEndArrows {
                    head: true,
                    tail: false,
                }
            )]
        );
    }

    // ---- slide background (p:cSld/p:bg/p:bgPr, slide->layout->master->white) --

    fn sld_with_bg(bg_xml: &str) -> Vec<u8> {
        format!(
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
                "<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
                "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">",
                "<p:cSld>{}<p:spTree/></p:cSld></p:sld>"
            ),
            bg_xml
        )
        .into_bytes()
    }

    fn parse_bytes(xml: &[u8]) -> RawTree {
        RawTree::parse(xml, &XmlLimits::default()).expect("parses")
    }

    #[test]
    fn bg_solid_fill_reads_bgprs_own_color() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:bgPr></p:bg>"#,
        );
        let tree = parse_bytes(&xml);
        assert_eq!(
            bg_solid_fill(&tree),
            Some(FillRef {
                base: FillColorRef::Srgb(Rgb {
                    r: 0x33,
                    g: 0x66,
                    b: 0x99
                }),
                transforms: vec![],
            })
        );
    }

    #[test]
    fn bg_solid_fill_none_for_bgref_no_bg_or_nofill() {
        assert_eq!(bg_solid_fill(&parse_bytes(&sld_with_bg(""))), None);
        let bgref_xml = sld_with_bg(
            r#"<p:bg><p:bgRef idx="1001"><a:schemeClr val="accent1"/></p:bgRef></p:bg>"#,
        );
        assert_eq!(
            bg_solid_fill(&parse_bytes(&bgref_xml)),
            None,
            "p:bgRef is bg_solid_fill's direct-only sibling's job -- see bg_style_ref"
        );
        let nofill_xml = sld_with_bg(r#"<p:bg><p:bgPr><a:noFill/></p:bgPr></p:bg>"#);
        assert_eq!(bg_solid_fill(&parse_bytes(&nofill_xml)), None);
    }

    // ---- p:bgPr/a:blipFill (background picture fill's own embed rel id) --

    #[test]
    fn bg_blip_fill_reads_the_blips_own_r_embed() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/><a:tile/></a:blipFill>
               <a:effectLst/></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_fill(&parse_bytes(&xml)), Some("rId2".to_string()));
    }

    #[test]
    fn bg_blip_fill_none_for_solid_fill_bgref_no_bg_or_external_link() {
        assert_eq!(bg_blip_fill(&parse_bytes(&sld_with_bg(""))), None);
        let solid_xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_fill(&parse_bytes(&solid_xml)), None);
        let bgref_xml = sld_with_bg(
            r#"<p:bg><p:bgRef idx="1001"><a:schemeClr val="accent1"/></p:bgRef></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill(&parse_bytes(&bgref_xml)),
            None,
            "p:bgRef never carries a blipFill of its own"
        );
        let link_xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:link="rId9"/></a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill(&parse_bytes(&link_xml)),
            None,
            "r:link (external media) is out of scope, same MEDIA-REQ-6 posture as p:pic"
        );
    }

    // ---- p:bgPr/a:blipFill/a:blip/a:alphaModFix (the same background
    // blipFill's own uniform opacity) ---------------------------------------

    /// `Test_Examples/pptx/poi_bug68703.pptx`'s own `slideMaster1`
    /// background, verbatim: a map painted at 46% opacity as a pale wash.
    /// Unread, it painted fully opaque -- a saturated green over most of
    /// the slide.
    #[test]
    fn bg_blip_alpha_mod_fix_reads_the_real_files_own_amt() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1">
               <a:blip r:embed="rId3"><a:alphaModFix amt="46000"/><a:lum/></a:blip>
               <a:srcRect/><a:stretch><a:fillRect t="34000" b="11000"/></a:stretch>
               </a:blipFill><a:effectLst/></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_alpha_mod_fix(&parse_bytes(&xml)), Some(46_000));
    }

    /// A bare `<a:alphaModFix/>` means ECMA's own default `amt`, 100% --
    /// fully opaque. Defaulting it to `0` instead would erase the whole
    /// background, so this is pinned explicitly rather than left to the
    /// reader. `poi_bug68703.pptx`'s own logo `p:pic` authors exactly this
    /// bare form.
    #[test]
    fn bg_blip_alpha_mod_fix_defaults_a_bare_element_to_fully_opaque() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"><a:alphaModFix/>
               </a:blip><a:stretch/></a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_alpha_mod_fix(&parse_bytes(&xml)), Some(100_000));
    }

    /// `None` -- meaning "paint opaque, unchanged" -- for a picture
    /// background whose `a:blip` authors no `a:alphaModFix` at all, for a
    /// non-picture background, and for no `p:bg` whatsoever. All three are
    /// the common case; none may fabricate an opacity.
    #[test]
    fn bg_blip_alpha_mod_fix_is_none_without_an_authored_alpha_mod_fix() {
        let plain_blip = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/><a:stretch/>
               </a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_alpha_mod_fix(&parse_bytes(&plain_blip)), None);

        let solid = sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>
               </p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_alpha_mod_fix(&parse_bytes(&solid)), None);

        assert_eq!(bg_blip_alpha_mod_fix(&parse_bytes(&sld_with_bg(""))), None);
    }

    // ---- p:bgPr/a:blipFill/a:tile (the same background blipFill's own
    // tile-repeat parameters) ----------------------------------------------

    /// `Test_Examples/pptx/poi_pptx2svg.pptx` slide1's own real, exact
    /// `a:tile` -- every attribute explicitly authored, none defaulted.
    #[test]
    fn bg_blip_fill_tile_reads_the_real_files_own_explicit_attributes() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill rotWithShape="1"><a:blip r:embed="rId2"/>
               <a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/>
               </a:blipFill><a:effectLst/></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_tile(&parse_bytes(&xml)),
            Some(BgTileInfo {
                sx_pct1000: 100_000,
                sy_pct1000: 100_000,
                tx_emu: 0,
                ty_emu: 0,
            })
        );
    }

    /// A non-default, non-zero authored tile -- confirms every one of the
    /// four numeric fields (not just the real file's own all-defaults-
    /// anyway values above) is actually read, not hardcoded.
    #[test]
    fn bg_blip_fill_tile_reads_non_default_scale_and_phase() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/>
               <a:tile tx="45720" ty="-91440" sx="50000" sy="200000"/>
               </a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_tile(&parse_bytes(&xml)),
            Some(BgTileInfo {
                sx_pct1000: 50_000,
                sy_pct1000: 200_000,
                tx_emu: 45_720,
                ty_emu: -91_440,
            })
        );
    }

    /// `<a:tile/>` with no attributes of its own at all -- every field
    /// must independently fall back to ECMA's own stated default
    /// (`sx`/`sy` 100%, `tx`/`ty` 0), not `None` outright (the element
    /// itself is still genuinely present, just fully defaulted).
    #[test]
    fn bg_blip_fill_tile_defaults_every_attribute_when_the_tile_element_has_none() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/><a:tile/></a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_tile(&parse_bytes(&xml)),
            Some(BgTileInfo {
                sx_pct1000: 100_000,
                sy_pct1000: 100_000,
                tx_emu: 0,
                ty_emu: 0,
            })
        );
    }

    /// `a:stretch` instead of `a:tile` -- ECMA's `EG_FillModeProperties`
    /// choice, the sibling this reader must not mistake for its own
    /// child. Also covers no `p:bg` at all and a solid-fill background
    /// (no `blipFill`/`tile` anywhere to find).
    #[test]
    fn bg_blip_fill_tile_none_for_stretch_no_bg_or_solid_fill() {
        let stretch_xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_tile(&parse_bytes(&stretch_xml)),
            None,
            "a:stretch is bg_blip_fill_tile's own EG_FillModeProperties sibling, not a tile"
        );
        assert_eq!(bg_blip_fill_tile(&parse_bytes(&sld_with_bg(""))), None);
        let solid_xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_fill_tile(&parse_bytes(&solid_xml)), None);
    }

    // ---- p:bgPr/a:blipFill/a:stretch/a:fillRect (the same background
    // blipFill's own destination-rect inset) -------------------------------

    /// `Test_Examples/pptx/lo_sd_n821567.pptx` slide1's own real, exact
    /// `a:fillRect` -- root-caused against a real PowerPoint COM-automation
    /// export (43% whole-slide pixel diff before this fix): only `t`/`b`
    /// authored, `l`/`r` genuinely absent (confirmed directly against this
    /// fixture's own raw XML, not assumed) -- horizontal must stay `0`.
    #[test]
    fn bg_blip_fill_fill_rect_reads_the_real_lo_sd_n821567_fixtures_own_vertical_only_inset() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1">
               <a:blip r:embed="rId2"><a:lum/></a:blip><a:srcRect/>
               <a:stretch><a:fillRect t="10000" b="10000"/></a:stretch>
               </a:blipFill><a:effectLst/></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_fill_rect(&parse_bytes(&xml)),
            Some(BgFillRect {
                l_pct1000: 0,
                t_pct1000: 10_000,
                r_pct1000: 0,
                b_pct1000: 10_000,
            })
        );
    }

    /// A non-default, all-four-sides authored inset -- confirms every one
    /// of the four fields (not just the real file's own vertical-only
    /// case above) is actually read, not hardcoded.
    #[test]
    fn bg_blip_fill_fill_rect_reads_all_four_sides_when_authored() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/>
               <a:stretch><a:fillRect l="5000" t="10000" r="15000" b="20000"/></a:stretch>
               </a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_fill_rect(&parse_bytes(&xml)),
            Some(BgFillRect {
                l_pct1000: 5_000,
                t_pct1000: 10_000,
                r_pct1000: 15_000,
                b_pct1000: 20_000,
            })
        );
    }

    /// `<a:fillRect/>` with no attributes of its own, `<a:stretch/>` with
    /// no `a:fillRect` child at all, and no fill-mode child whatsoever
    /// (ECMA's own stretch-to-fill default) all resolve identically to
    /// [`BgFillRect::ZERO`] -- a real, meaningful "no inset" value, not
    /// `None`, since the `blipFill` itself is genuinely present in every
    /// case (see this function's own doc comment for why that distinction
    /// matters).
    #[test]
    fn bg_blip_fill_fill_rect_defaults_to_zero_when_absent_at_any_level() {
        let empty_fill_rect = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/>
               <a:stretch><a:fillRect/></a:stretch></a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_fill_rect(&parse_bytes(&empty_fill_rect)),
            Some(BgFillRect::ZERO)
        );
        let no_fill_rect_child = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/>
               <a:stretch/></a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_fill_rect(&parse_bytes(&no_fill_rect_child)),
            Some(BgFillRect::ZERO)
        );
        let tile_xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/><a:tile/></a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_fill_rect(&parse_bytes(&tile_xml)),
            Some(BgFillRect::ZERO),
            "a:tile has no fillRect of its own -- still Some(ZERO), not None, since the \
             blipFill itself is present (the paint step only ever consults this when the \
             sibling a:tile branch is None, so this value is simply never used in that case)"
        );
    }

    #[test]
    fn bg_blip_fill_fill_rect_none_for_no_bg_or_solid_fill() {
        assert_eq!(bg_blip_fill_fill_rect(&parse_bytes(&sld_with_bg(""))), None);
        let solid_xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_fill_fill_rect(&parse_bytes(&solid_xml)), None);
    }

    /// A negative value is **kept** -- it means the image overflows its own
    /// destination rect on that side, and the canvas crops the overhang
    /// (see [`parse_fill_rect_from_span`]) -- while an out-of-range value
    /// is bounded to the nearer end of `[-100_000, 100_000]`, each
    /// independently. `l`/`r` stay small enough here that that axis's sum
    /// does not reach the jointly-degenerate `>= 100_000` threshold,
    /// isolating the plain per-attribute bound from the joint-pair reset
    /// the next test exercises.
    ///
    /// This test used to assert the opposite for `l` and `b` -- that a
    /// negative floors to `0`. That floor is what painted
    /// `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide1's
    /// background at 73.5% of its correct width.
    #[test]
    fn bg_blip_fill_fill_rect_keeps_a_negative_inset_and_bounds_an_out_of_range_one() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/>
               <a:stretch><a:fillRect l="-5000" r="30000" t="90000" b="-1"/></a:stretch>
               </a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_fill_rect(&parse_bytes(&xml)),
            Some(BgFillRect {
                l_pct1000: -5_000, // kept: l + r = 25_000, not degenerate
                t_pct1000: 90_000,
                r_pct1000: 30_000,
                b_pct1000: -1, // kept: t + b = 89_999, not degenerate
            })
        );
    }

    /// The magnitude bound holds at *both* ends now that the floor is no
    /// longer `0`: an absurd negative bounds to `-100_000` rather than
    /// demanding an unboundedly large paint, and an absurd positive still
    /// ceils to `100_000`.
    ///
    /// The vertical axis here also shows the structural interaction the
    /// original doc comment spelled out and this widening does not change:
    /// a lone side that ceils to exactly `100_000` can never *survive* as
    /// `100_000` once paired with any non-negative partner, because their
    /// sum is then trivially `>= 100_000` and the joint guard resets both.
    /// The horizontal axis shows why two negatives can never trip that
    /// guard -- their sum is negative.
    #[test]
    fn bg_blip_fill_fill_rect_bounds_absurd_percentages_at_both_ends() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/>
               <a:stretch><a:fillRect l="-2000000" r="-2000000" t="150000"/></a:stretch>
               </a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_fill_rect(&parse_bytes(&xml)),
            Some(BgFillRect {
                l_pct1000: -100_000, // bounded; l + r = -200_000, never degenerate
                t_pct1000: 0,        // ceils to 100_000, then t + b >= 100_000 resets both
                r_pct1000: -100_000,
                b_pct1000: 0,
            })
        );
    }

    /// The real `poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide1
    /// background, verbatim: symmetric negative horizontal insets and no
    /// vertical inset at all. `1 - (-0.18) - (-0.18) = 1.36`, so real
    /// PowerPoint stretches that photo across 136% of the slide width,
    /// centred, and crops the overhang off both sides. Preserving these two
    /// values is the entire point of widening the clamp.
    #[test]
    fn bg_blip_fill_fill_rect_reads_the_real_geomlec1_negative_horizontal_overflow() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1">
               <a:blip r:embed="rId2" cstate="print"><a:lum/></a:blip><a:srcRect/>
               <a:stretch><a:fillRect l="-18000" r="-18000"/></a:stretch>
               </a:blipFill><a:effectLst/></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_fill_rect(&parse_bytes(&xml)),
            Some(BgFillRect {
                l_pct1000: -18_000,
                t_pct1000: 0,
                r_pct1000: -18_000,
                b_pct1000: 0,
            })
        );
    }

    /// REL-REQ-5: a jointly degenerate `l + r`/`t + b >= 100_000` pair
    /// (each side individually a syntactically valid, in-range percentage
    /// -- this is the ticket's own "authored, not adversarial" degenerate
    /// case, e.g. a typo'd `l="60000" r="60000"`) must never produce a
    /// negative- or zero-width/height destination rect -- both sides of
    /// *that* axis reset to `0` (falling back to "no inset on this axis")
    /// rather than fabricating an arbitrary nonzero split, per axis
    /// independently: a degenerate horizontal pair does not also reset a
    /// perfectly fine vertical one, and vice versa.
    #[test]
    fn bg_blip_fill_fill_rect_resets_a_jointly_degenerate_axis_to_zero_independently() {
        let vertical_degenerate = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/>
               <a:stretch><a:fillRect l="10000" t="70000" r="20000" b="40000"/></a:stretch>
               </a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_fill_rect(&parse_bytes(&vertical_degenerate)),
            Some(BgFillRect {
                l_pct1000: 10_000, // horizontal axis untouched (l+r = 30_000)
                t_pct1000: 0,      // vertical axis reset: 70_000 + 40_000 >= 100_000
                r_pct1000: 20_000,
                b_pct1000: 0,
            })
        );
        let horizontal_degenerate = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/>
               <a:stretch><a:fillRect l="60000" r="60000" t="10000" b="20000"/></a:stretch>
               </a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_blip_fill_fill_rect(&parse_bytes(&horizontal_degenerate)),
            Some(BgFillRect {
                l_pct1000: 0, // horizontal axis reset: 60_000 + 60_000 >= 100_000
                t_pct1000: 10_000,
                r_pct1000: 0,
                b_pct1000: 20_000, // vertical axis untouched
            })
        );
    }

    // ---- p:bgRef (style-matrix background indirection, the 1000-offset
    // bgFillStyleLst convention) -----------------------------------------

    #[test]
    fn bg_style_ref_reads_idx_and_color() {
        let xml =
            sld_with_bg(r#"<p:bg><p:bgRef idx="3"><a:schemeClr val="accent3"/></p:bgRef></p:bg>"#);
        assert_eq!(
            bg_style_ref(&parse_bytes(&xml)),
            Some(StyleBgRef {
                idx: 3,
                fill: FillRef {
                    base: FillColorRef::Scheme("accent3".to_string()),
                    transforms: vec![],
                },
            })
        );
    }

    #[test]
    fn bg_style_ref_none_for_bgpr_or_no_bg() {
        assert_eq!(bg_style_ref(&parse_bytes(&sld_with_bg(""))), None);
        let bgpr_xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_style_ref(&parse_bytes(&bgpr_xml)), None);
    }

    #[test]
    fn bg_style_slot_phclr_ops_idx_at_or_under_1000_addresses_the_shared_fill_style_lst() {
        let theme = fmt_scheme_theme_tree();
        // slot 1: <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>, no ops.
        assert_eq!(bg_style_slot_phclr_ops(&theme, 1), Some(vec![]));
        // slot 3: solidFill/accent3 -- not phClr, so not resolved by this slice.
        assert_eq!(bg_style_slot_phclr_ops(&theme, 3), None);
        // slot 4: <a:schemeClr val="phClr"><a:tint val="50000"/></a:schemeClr>.
        assert_eq!(
            bg_style_slot_phclr_ops(&theme, 4),
            Some(vec![ColorTransformOp::Tint(50_000)])
        );
    }

    #[test]
    fn bg_style_slot_phclr_ops_idx_over_1000_addresses_bg_fill_style_lst_at_the_offset_position() {
        let theme = RawTree::parse(BG_FILL_STYLE_THEME, &XmlLimits::default()).expect("parses");
        // bgFillStyleLst slot 1 (raw idx 1001): phClr + shade 30000.
        assert_eq!(
            bg_style_slot_phclr_ops(&theme, 1001),
            Some(vec![ColorTransformOp::Shade(30_000)])
        );
        // bgFillStyleLst slot 2 (raw idx 1002): gradFill -- unsupported.
        assert_eq!(bg_style_slot_phclr_ops(&theme, 1002), None);
        // fillStyleLst is untouched by a >1000 idx -- slot 1's own phClr
        // (no ops) must not leak through when the caller meant bgFillStyleLst.
        assert_ne!(
            bg_style_slot_phclr_ops(&theme, 1001),
            bg_style_slot_phclr_ops(&theme, 1)
        );
    }

    /// [`BG_FILL_STYLE_THEME`]'s `gradFill`-slot counterpart, kept
    /// separate for the same reason that one is (no existing test's own
    /// list numbering disturbed). Its `a:bgFillStyleLst` entries are, in
    /// order: (1) a plain `phClr` `solidFill`, so the "wrong kind" case
    /// is a real neighbour rather than an absence; (2) the **verbatim**
    /// `a:gradFill` from `Test_Examples/pptx/
    /// poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx`'s own
    /// `ppt/theme/theme1.xml` (three `phClr` stops, `a:path path="circle"`
    /// with `<a:fillToRect l="65000" b="98000"/>`) -- the entry
    /// `slideLayout4.xml`'s `<p:bgRef idx="1002">` actually addresses;
    /// (3) an `a:lin` gradient, the other `EG_ShadeProperties` branch;
    /// (4) an `a:path path="rect"` gradient, recognized-but-unsupported;
    /// (5) a `blipFill`, a third wrong kind. The `a:fillStyleLst` holds a
    /// lone `solidFill` so a `<= 1000` idx can be shown not to reach the
    /// background list.
    fn bg_grad_style_theme_tree() -> RawTree {
        const BG_GRAD_STYLE_THEME: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:fmtScheme name="t">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
      <a:bgFillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"><a:tint val="55000"/><a:satMod val="300000"/></a:schemeClr></a:gs><a:gs pos="40000"><a:schemeClr val="phClr"><a:tint val="65000"/><a:satMod val="300000"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:shade val="65000"/><a:satMod val="300000"/></a:schemeClr></a:gs></a:gsLst><a:path path="circle"><a:fillToRect l="65000" b="98000"/></a:path></a:gradFill>
        <a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:tint val="50000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>
        <a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"/></a:gs></a:gsLst><a:path path="rect"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill>
        <a:blipFill rotWithShape="1"><a:blip r:embed="rId9" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/><a:stretch/></a:blipFill>
      </a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;
        RawTree::parse(BG_GRAD_STYLE_THEME, &XmlLimits::default()).expect("parses")
    }

    /// The real `GeomLec1` entry, read straight off the style matrix:
    /// [`bg_style_slot_grad_fill`] must route `idx=1002` to
    /// `a:bgFillStyleLst` position 2, recognize its `a:path path="circle"`
    /// branch, and hand back both the stop list (unresolved -- every base
    /// color is still the `phClr` placeholder at this layer) and the
    /// `a:fillToRect`, `t`/`r` defaulting to ECMA's own `0` since that
    /// entry authors only `l` and `b`.
    #[test]
    fn bg_style_slot_grad_fill_reads_the_real_geom_lec1_path_circle_entry() {
        let theme = bg_grad_style_theme_tree();
        let Some(BgStyleSlotGradient::Path(grad)) = bg_style_slot_grad_fill(&theme, 1002) else {
            panic!("bgFillStyleLst position 2 is an a:path path=\"circle\" gradFill");
        };
        assert_eq!(grad.path_kind, GradientPathKind::Circle);
        assert_eq!(
            grad.fill_to_rect,
            FillToRect {
                l: 65_000,
                t: 0,
                r: 0,
                b: 98_000,
            }
        );
        assert_eq!(
            grad.stops.iter().map(|s| s.pos).collect::<Vec<_>>(),
            vec![0, 40_000, 100_000]
        );
        assert_eq!(
            grad.stops[0].fill,
            FillRef {
                base: FillColorRef::Scheme("phClr".to_string()),
                transforms: vec![
                    ColorTransformOp::Tint(55_000),
                    ColorTransformOp::SatMod(300_000),
                ],
            },
            "the entry's own per-stop op chain, in document order, still \
             unsubstituted at this layer"
        );
    }

    /// The other `EG_ShadeProperties` branch: an `a:lin` slot must come
    /// back as [`BgStyleSlotGradient::Linear`] carrying the axis angle,
    /// not as a path gradient with guessed geometry.
    #[test]
    fn bg_style_slot_grad_fill_reads_an_a_lin_entry_as_the_linear_variant() {
        let theme = bg_grad_style_theme_tree();
        let Some(BgStyleSlotGradient::Linear(grad)) = bg_style_slot_grad_fill(&theme, 1003) else {
            panic!("bgFillStyleLst position 3 is an a:lin gradFill");
        };
        assert_eq!(grad.angle_60000ths, 5_400_000);
        assert_eq!(
            grad.stops.iter().map(|s| s.pos).collect::<Vec<_>>(),
            vec![0, 100_000]
        );
    }

    /// Every "not this function's business" case, in one place: the three
    /// other `EG_FillProperties` kinds, ECMA's reserved `idx == 0`, an
    /// out-of-range position, a `<= 1000` idx (which must address
    /// `a:fillStyleLst` and so must not reach the background list at all),
    /// and the `a:path path="rect"` branch this engine recognizes
    /// structurally but gives no device-space geometry to -- `None`
    /// rather than a silently-guessed circle.
    #[test]
    fn bg_style_slot_grad_fill_none_for_other_kinds_zero_out_of_range_and_a_rect_path() {
        let theme = bg_grad_style_theme_tree();
        assert_eq!(
            bg_style_slot_grad_fill(&theme, 1001),
            None,
            "solidFill slot"
        );
        assert_eq!(bg_style_slot_grad_fill(&theme, 1005), None, "blipFill slot");
        assert_eq!(
            bg_style_slot_grad_fill(&theme, 1004),
            None,
            "a:path path=\"rect\": recognized, no geometry, honest None"
        );
        assert_eq!(
            bg_style_slot_grad_fill(&theme, 0),
            None,
            "ECMA's no-fill idx"
        );
        assert_eq!(bg_style_slot_grad_fill(&theme, 1099), None, "out of range");
        assert_eq!(
            bg_style_slot_grad_fill(&theme, 1),
            None,
            "idx <= 1000 addresses a:fillStyleLst, whose only entry here is a solidFill"
        );
    }

    /// The composition this slice exists for, at the chain level: a
    /// *layout* whose `p:bg` is `<p:bgRef idx="1002"><a:schemeClr
    /// val="bg1"/></p:bgRef>` against the real `GeomLec1` style-matrix
    /// entry, with `bg1 -> dk1 -> 000000` (that layout's own dark
    /// `p:clrMapOvr` mapping, supplied here directly since this unit test
    /// hands the resolver the map it should use). Each stop's `phClr`
    /// takes the `p:bgRef`'s own color, then the entry's own ops compose
    /// on top -- the identical arithmetic [`resolve_bg_full`] performs for
    /// a solid slot.
    ///
    /// The two endpoint colors are decidable from the XML plus
    /// [`apply_color_transforms`]' own documented, corpus-verified op
    /// semantics: `tint` blends toward white in **linear light**, so black
    /// at 55% is linear 0.45, sRGB-encoded to 179; `satMod` cannot move an
    /// achromatic color; `shade` on black stays black. PowerPoint's own
    /// export of this fixture's slide2 peaks at exactly 179 in the
    /// `a:fillToRect` region (see `render_e2e.rs`).
    #[test]
    fn resolve_slide_background_gradient_composes_a_layout_bg_ref_to_a_path_circle_slot() {
        let mut scheme = ColorScheme::default();
        scheme.rgb[0] = Some(Rgb { r: 0, g: 0, b: 0 }); // dk1
        let mut map = ClrMap::default();
        map.target_slot[0] = Some("dk1"); // bg1 -> dk1, the layout's dark override

        let theme = bg_grad_style_theme_tree();
        let slide = parse_bytes(&sld_with_bg(""));
        let layout = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgRef idx="1002"><a:schemeClr val="bg1"/></p:bgRef></p:bg>"#,
        ));

        let Some(ResolvedBgGradient::Path(grad)) = resolve_slide_background_gradient(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        ) else {
            panic!("the layout's bgRef must resolve to the path-circle variant");
        };
        assert_eq!(grad.path_kind, GradientPathKind::Circle);
        assert_eq!(
            grad.fill_to_rect,
            FillToRect {
                l: 65_000,
                t: 0,
                r: 0,
                b: 98_000,
            }
        );
        assert_eq!(grad.stops.len(), 3);
        assert_eq!(
            (
                grad.stops[0].color.r,
                grad.stops[0].color.g,
                grad.stops[0].color.b
            ),
            (179, 179, 179),
            "pos 0: black + tint 55000 (linear-light) + satMod 300000"
        );
        assert_eq!(
            (
                grad.stops[2].color.r,
                grad.stops[2].color.g,
                grad.stops[2].color.b
            ),
            (0, 0, 0),
            "pos 100000: black + shade 65000 is still black"
        );
    }

    /// Both halves of the within-level ordering, plus the cross-level
    /// one: a *direct* `p:bgPr/a:gradFill` at a shallower level outranks a
    /// deeper level's `p:bgRef` slot, and a level's own `p:bgRef` is only
    /// consulted once that level has no direct gradient of its own.
    #[test]
    fn resolve_slide_background_gradient_prefers_a_shallower_direct_grad_fill_over_a_deeper_bg_ref()
    {
        let (scheme, mut map) = scheme_and_map();
        map.target_slot[0] = Some("dk1"); // bg1 -> dk1 -> black
        let theme = bg_grad_style_theme_tree();

        let direct_slide = parse_bytes(&sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="000000"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="0"/></a:gradFill></p:bgPr></p:bg>"#,
        )));
        let bg_ref_layout = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgRef idx="1002"><a:schemeClr val="bg1"/></p:bgRef></p:bg>"#,
        ));

        // Slide's own direct a:lin wins over the layout's bgRef slot.
        let Some(ResolvedBgGradient::Linear(grad)) = resolve_slide_background_gradient(
            &direct_slide,
            Some(&bg_ref_layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        ) else {
            panic!("the slide's own direct gradFill must win, as the Linear variant");
        };
        assert_eq!(
            (
                grad.stops[0].color.r,
                grad.stops[0].color.g,
                grad.stops[0].color.b
            ),
            (0xFF, 0, 0)
        );

        // With no direct gradient anywhere, the same layout's bgRef slot
        // is what resolves -- and with no theme at all, nothing does
        // (graceful degrade to the pre-existing direct-only behavior).
        let empty = parse_bytes(&sld_with_bg(""));
        assert!(matches!(
            resolve_slide_background_gradient(
                &empty,
                Some(&bg_ref_layout),
                None,
                Some(&theme),
                &map,
                &scheme,
            ),
            Some(ResolvedBgGradient::Path(_))
        ));
        assert_eq!(
            resolve_slide_background_gradient(
                &empty,
                Some(&bg_ref_layout),
                None,
                None,
                &map,
                &scheme
            ),
            None,
            "no theme part: the style-matrix tier degrades to nothing, never a panic"
        );
    }

    /// [`bg_style_slot_phclr_ops`]'s `blipFill`-kind sibling this run adds
    /// -- the gap that let `Test_Examples/pptx/lo_sd_tdf123684.pptx`'s
    /// slideMaster1 `p:bgRef idx="1003"` resolve to nothing at all before
    /// this fix (its own `a:bgFillStyleLst[3]` is exactly this kind of
    /// entry, not a solid one). Same idx-routing as
    /// `bg_style_slot_phclr_ops_idx_over_1000_addresses_bg_fill_style_lst_at_the_offset_position`,
    /// against the same fixture theme's own third `a:bgFillStyleLst`
    /// entry, `BG_FILL_STYLE_THEME`'s own doc comment has the exact
    /// `xmlns:r`-locally-declared shape this pins.
    #[test]
    fn bg_style_slot_blip_embed_idx_over_1000_reads_the_bg_fill_style_lst_blip_entrys_r_embed() {
        let theme = RawTree::parse(BG_FILL_STYLE_THEME, &XmlLimits::default()).expect("parses");
        // bgFillStyleLst slot 3 (raw idx 1003): a:blipFill, r:embed="rId9".
        assert_eq!(
            bg_style_slot_blip_embed(&theme, 1003),
            Some("rId9".to_string())
        );
        // bgFillStyleLst slot 1 (raw idx 1001) is a solidFill, not a
        // blipFill -- present but the wrong kind, same posture as
        // bg_style_slot_phclr_ops's own gradFill/blipFill exclusion.
        assert_eq!(bg_style_slot_blip_embed(&theme, 1001), None);
        // bgFillStyleLst slot 2 (raw idx 1002) is a gradFill, also not a
        // blipFill.
        assert_eq!(bg_style_slot_blip_embed(&theme, 1002), None);
        // idx == 0 ("no fill") and idx <= 1000 (fillStyleLst, whose one
        // slot in this fixture is a solidFill, never a blipFill) both
        // resolve nothing either.
        assert_eq!(bg_style_slot_blip_embed(&theme, 0), None);
        assert_eq!(bg_style_slot_blip_embed(&theme, 1), None);
    }

    /// [`bg_style_slot_blip_embed`]'s own `a:tile` sibling -- the
    /// motivating fixture's own real entry authors `<a:stretch/>`, not
    /// `<a:tile>`, so `None` here is the *correct*, fixture-accurate
    /// result (ECMA's own stretch-to-fill default), not an unresolved
    /// gap; [`bg_blip_fill_tile`]'s own existing tests already cover a
    /// real authored `a:tile` for the *direct* `p:bgPr/a:blipFill`
    /// case, and this function shares that exact parse
    /// ([`parse_tile_info_from_span`]), so a synthetic `a:tile`-bearing
    /// entry here would only re-test that same shared parse a third
    /// time.
    #[test]
    fn bg_style_slot_blip_tile_is_none_for_the_fixtures_own_stretch_entry() {
        let theme = RawTree::parse(BG_FILL_STYLE_THEME, &XmlLimits::default()).expect("parses");
        assert_eq!(bg_style_slot_blip_tile(&theme, 1003), None);
    }

    /// [`bg_style_slot_blip_tile`]'s own `a:fillRect` sibling: the
    /// fixture's own slot 1003 entry authors a bare `<a:stretch/>` with no
    /// `a:fillRect` child at all, so [`BgFillRect::ZERO`] is the correct,
    /// fixture-accurate result -- same "`Some`, meaningfully zero, not
    /// `None`" posture [`bg_blip_fill_fill_rect`]'s own doc comment
    /// establishes for the direct (non-indirected) reader.
    #[test]
    fn bg_style_slot_blip_fill_rect_is_zero_for_the_fixtures_own_bare_stretch_entry() {
        let theme = RawTree::parse(BG_FILL_STYLE_THEME, &XmlLimits::default()).expect("parses");
        assert_eq!(
            bg_style_slot_blip_fill_rect(&theme, 1003),
            Some(BgFillRect::ZERO)
        );
        // idx == 0 / a non-blipFill slot: no entry to read a fill-rect
        // inset from at all.
        assert_eq!(bg_style_slot_blip_fill_rect(&theme, 0), None);
        assert_eq!(bg_style_slot_blip_fill_rect(&theme, 1001), None); // solidFill, not blipFill
    }

    /// [`find_attrs_end`]'s own real-file-motivated regression case,
    /// isolated from the fuller `bg_style_slot_blip_embed` composition
    /// above: an attribute value that itself contains `/` characters
    /// *before* the attribute actually being extracted, on the same tag
    /// -- `extract_own_attr`'s pre-fix naive `find(['>', '/'])` stopped at
    /// the URI's own first `/`, truncating the tag text before `r:embed`
    /// was ever reached.
    #[test]
    fn extract_own_attr_skips_over_slashes_inside_an_earlier_quoted_attribute_value() {
        let text = r#"<a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="rId1"/>"#;
        let tag_start = find_tag_start(text, "blip").expect("finds the tag");
        assert_eq!(
            extract_own_attr(text, tag_start, "r:embed"),
            Some("rId1".to_string()),
            "r:embed must resolve even though the preceding xmlns:r attribute's own \
             URI value contains multiple '/' characters"
        );
        // The attribute this bug never actually affected (it comes first,
        // before any '/' in the text) must keep resolving too -- this is
        // a widened scan, not a narrower one.
        assert_eq!(
            extract_own_attr(text, tag_start, "xmlns:r"),
            Some("http://schemas.openxmlformats.org/officeDocument/2006/relationships".to_string())
        );
    }

    #[test]
    fn resolve_bg_full_falls_back_to_bgref_when_no_direct_bgpr() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        // idx=4's fillStyleLst entry is phClr+tint50000; bgRef substitutes
        // accent1 (4472C4) for phClr with no ops of its own.
        let xml =
            sld_with_bg(r#"<p:bg><p:bgRef idx="4"><a:schemeClr val="accent1"/></p:bgRef></p:bg>"#);
        let resolved = resolve_bg_full(&parse_bytes(&xml), Some(&theme), &map, &scheme)
            .expect("resolves via bgRef");
        let expected =
            apply_color_transforms((0x44, 0x72, 0xC4), &[ColorTransformOp::Tint(50_000)]);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (expected.r, expected.g, expected.b)
        );
    }

    #[test]
    fn resolve_bg_full_none_when_bgref_present_but_no_theme_supplied() {
        let (scheme, map) = scheme_and_map();
        let xml =
            sld_with_bg(r#"<p:bg><p:bgRef idx="1"><a:schemeClr val="accent1"/></p:bgRef></p:bg>"#);
        assert_eq!(
            resolve_bg_full(&parse_bytes(&xml), None, &map, &scheme),
            None,
            "a bgRef with no theme to look its index up in cannot resolve"
        );
    }

    #[test]
    fn resolve_slide_background_resolves_a_real_bgref_through_the_full_chain() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let slide = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgRef idx="4"><a:schemeClr val="accent1"/></p:bgRef></p:bg>"#,
        ));
        let resolved = resolve_slide_background(&slide, None, None, Some(&theme), &map, &scheme);
        let expected =
            apply_color_transforms((0x44, 0x72, 0xC4), &[ColorTransformOp::Tint(50_000)]);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (expected.r, expected.g, expected.b)
        );
    }

    /// Real-file-caught regression: a gradient background's own gradient
    /// stops are real `a:schemeClr` elements nested inside `a:gradFill`
    /// (`poi_backgrounds.pptx` slide2's actual shape: `<a:gradFill><a:
    /// gsLst><a:gs pos="73000"><a:schemeClr val="accent3">...`) -- a
    /// direct-child-only lookup must not mistake the gradient's own first
    /// stop color for a solid background.
    #[test]
    fn bg_solid_fill_none_for_a_gradient_fill_despite_its_own_nested_schemeclr() {
        let grad_xml = sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="73000"><a:schemeClr val="accent3"><a:lumMod val="75000"/></a:schemeClr></a:gs>"#,
            r#"</a:gsLst></a:gradFill><a:effectLst/></p:bgPr></p:bg>"#,
        ));
        assert_eq!(
            bg_solid_fill(&parse_bytes(&grad_xml)),
            None,
            "a gradFill background must not resolve as if it were a solidFill"
        );
    }

    #[test]
    fn resolve_slide_background_prefers_slide_over_layout_over_master() {
        let (scheme, map) = scheme_and_map();
        let slide = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:bgPr></p:bg>"#,
        ));
        let layout = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></p:bgPr></p:bg>"#,
        ));
        let resolved = resolve_slide_background(&slide, Some(&layout), None, None, &map, &scheme);
        assert_eq!((resolved.r, resolved.g, resolved.b), (0xFF, 0, 0));
    }

    #[test]
    fn resolve_slide_background_falls_through_slide_and_layout_to_master() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4
        let slide = parse_bytes(&sld_with_bg(""));
        let layout = parse_bytes(&sld_with_bg(""));
        let master = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></p:bgPr></p:bg>"#,
        ));
        let resolved =
            resolve_slide_background(&slide, Some(&layout), Some(&master), None, &map, &scheme);
        assert_eq!((resolved.r, resolved.g, resolved.b), (0x44, 0x72, 0xC4));
    }

    #[test]
    fn resolve_slide_background_defaults_to_white_when_nothing_resolves() {
        let (scheme, map) = scheme_and_map();
        let slide = parse_bytes(&sld_with_bg(""));
        let resolved = resolve_slide_background(&slide, None, None, None, &map, &scheme);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b, resolved.a),
            (255, 255, 255, 255)
        );
    }

    // ---- p:bgPr/a:gradFill (bg_grad_fill, resolve_slide_background_gradient) --

    #[test]
    fn bg_grad_fill_reads_bgprs_own_two_stop_gradient_and_linear_angle() {
        let xml = sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="0066CC"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="00305F"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="5400000" scaled="1"/></a:gradFill></p:bgPr></p:bg>"#,
        ));
        let grad = bg_grad_fill(&parse_bytes(&xml)).expect("reads the direct gradFill");
        assert_eq!(grad.angle_60000ths, 5_400_000);
        assert_eq!(
            grad.stops,
            vec![
                GradientStop {
                    pos: 0,
                    fill: FillRef {
                        base: FillColorRef::Srgb(Rgb {
                            r: 0x00,
                            g: 0x66,
                            b: 0xCC
                        }),
                        transforms: vec![],
                    },
                },
                GradientStop {
                    pos: 100_000,
                    fill: FillRef {
                        base: FillColorRef::Srgb(Rgb {
                            r: 0x00,
                            g: 0x30,
                            b: 0x5F
                        }),
                        transforms: vec![],
                    },
                },
            ]
        );
    }

    /// The real `lo_sd_tdf114848.pptx` slide5 `p:bg`, verbatim: a direct
    /// `p:bgPr/a:gradFill` whose shade geometry is `a:path path="shape"`.
    /// Before this run it resolved to nothing at all -- `bg_grad_fill`
    /// requires an `a:lin` and nothing else read a background's `a:path`
    /// -- so the slide painted the terminal white default while
    /// PowerPoint painted a cream-to-tan ramp over the whole canvas.
    fn tdf114848_slide5_bg() -> &'static str {
        concat!(
            r#"<p:bg><p:bgPr shadeToTitle="1"><a:gradFill flip="none" rotWithShape="1">"#,
            r#"<a:gsLst><a:gs pos="0"><a:schemeClr val="bg1"/></a:gs>"#,
            r#"<a:gs pos="64999"><a:srgbClr val="F0EBD5"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="D1C39F"/></a:gs></a:gsLst>"#,
            r#"<a:path path="shape"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/>"#,
            r#"</a:path><a:tileRect/></a:gradFill><a:effectLst/></p:bgPr></p:bg>"#,
        )
    }

    #[test]
    fn bg_path_grad_fill_reads_the_real_tdf114848_shape_path_background() {
        let tree = parse_bytes(&sld_with_bg(tdf114848_slide5_bg()));
        let grad = bg_path_grad_fill(&tree).expect("reads the direct a:path gradFill");
        assert_eq!(grad.path_kind, GradientPathKind::Shape);
        assert_eq!(
            grad.fill_to_rect,
            FillToRect {
                l: 50_000,
                t: 50_000,
                r: 50_000,
                b: 50_000,
            }
        );
        assert_eq!(grad.stops.len(), 3);
        assert_eq!(grad.stops[1].pos, 64_999);
        assert_eq!(
            bg_grad_fill(&tree),
            None,
            "the a:lin reader must stay blind to it -- EG_ShadeProperties \
             is a choice, so exactly one of the two may claim a p:bgPr"
        );
    }

    /// `a:tileRect` rides along with the shade geometry. The verbatim
    /// `lo_sd_tdf114848.pptx` slide4 "corner" gradient: the focus is the
    /// shape's top-right corner (`fillToRect l="100000" b="100000"`) and the
    /// tile grows up and to the right until that corner is the tile's own
    /// centre (`tileRect t="-100000" r="-100000"`; `l`/`b` default to `0`).
    #[test]
    fn shape_path_grad_fill_reads_the_tile_rect_a_corner_gradient_authors() {
        let bag = bag_with(
            concat!(
                r#"<a:gradFill flip="none" rotWithShape="1"><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst>"#,
                r#"<a:path path="circle"><a:fillToRect l="100000" b="100000"/></a:path>"#,
                r#"<a:tileRect t="-100000" r="-100000"/></a:gradFill>"#,
            )
            .as_bytes(),
        );
        let grad = shape_path_grad_fill(&bag).expect("reads the a:path gradFill");
        assert_eq!(
            grad.tile_rect,
            TileRect {
                l: 0,
                t: -100_000,
                r: -100_000,
                b: 0,
            }
        );
        let (scheme, map) = scheme_and_map();
        let resolved = resolve_shape_path_gradient_fill(&bag, &map, &scheme).expect("resolves");
        assert_eq!(
            resolved.tile_rect, grad.tile_rect,
            "resolution must carry the tile through"
        );
    }

    /// No `a:tileRect` at all, and the empty `<a:tileRect/>` PowerPoint writes
    /// for "the shape's own box", both mean every edge `0`.
    #[test]
    fn shape_path_grad_fill_tile_rect_defaults_to_the_shapes_own_box() {
        let stops = concat!(
            r#"<a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst>"#,
            r#"<a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path>"#,
        );
        for tail in ["", "<a:tileRect/>"] {
            let bag = bag_with(format!("<a:gradFill>{stops}{tail}</a:gradFill>").as_bytes());
            let grad = shape_path_grad_fill(&bag).expect("reads the a:path gradFill");
            assert_eq!(grad.tile_rect, TileRect::default(), "tail {tail:?}");
        }
    }

    /// The background tiers carry it too: the style-matrix entry GeomLec1's
    /// layout points at authors none, and a direct `p:bgPr` gradient with an
    /// explicit tile reads it.
    #[test]
    fn background_path_gradients_carry_their_tile_rect() {
        let theme = bg_grad_style_theme_tree();
        let Some(BgStyleSlotGradient::Path(grad)) = bg_style_slot_grad_fill(&theme, 1002) else {
            panic!("bgFillStyleLst position 2 is an a:path path=\"circle\" gradFill");
        };
        assert_eq!(grad.tile_rect, TileRect::default());

        let tree = parse_bytes(&sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst>"#,
            r#"<a:path path="circle"><a:fillToRect l="100000" t="100000"/></a:path>"#,
            r#"<a:tileRect r="-100000" b="-100000"/></a:gradFill></p:bgPr></p:bg>"#,
        )));
        let grad = bg_path_grad_fill(&tree).expect("reads the direct a:path gradFill");
        assert_eq!(
            grad.tile_rect,
            TileRect {
                l: 0,
                t: 0,
                r: -100_000,
                b: -100_000,
            }
        );
    }

    #[test]
    fn bg_path_grad_fill_none_for_a_linear_background_or_no_background() {
        assert_eq!(bg_path_grad_fill(&parse_bytes(&sld_with_bg(""))), None);
        let lin = sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="0066CC"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="00305F"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="5400000"/></a:gradFill></p:bgPr></p:bg>"#,
        ));
        assert_eq!(
            bg_path_grad_fill(&parse_bytes(&lin)),
            None,
            "an a:lin background is bg_grad_fill's kind, not this one's"
        );
    }

    #[test]
    fn resolve_slide_background_gradient_resolves_a_direct_path_shape_bgpr() {
        let (scheme, map) = scheme_and_map();
        let slide = parse_bytes(&sld_with_bg(tdf114848_slide5_bg()));
        let Some(ResolvedBgGradient::Path(grad)) =
            resolve_slide_background_gradient(&slide, None, None, None, &map, &scheme)
        else {
            panic!("a direct p:bgPr/a:gradFill with a:path must resolve, and as the Path variant");
        };
        assert_eq!(grad.path_kind, GradientPathKind::Shape);
        assert_eq!(grad.stops.len(), 3);
        assert_eq!(
            (
                grad.stops[0].color.r,
                grad.stops[0].color.g,
                grad.stops[0].color.b
            ),
            (255, 255, 255),
            "pos 0 is schemeClr bg1, which this clrMap sends to lt1 = white"
        );
        assert_eq!(
            (
                grad.stops[2].color.r,
                grad.stops[2].color.g,
                grad.stops[2].color.b
            ),
            (0xD1, 0xC3, 0x9F)
        );
    }

    #[test]
    fn bg_shade_to_title_reads_the_attribute_and_defaults_to_false() {
        assert!(bg_shade_to_title(&parse_bytes(&sld_with_bg(
            tdf114848_slide5_bg()
        ))));
        assert!(
            !bg_shade_to_title(&parse_bytes(&sld_with_bg(
                r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:bgPr></p:bg>"#
            ))),
            "absent is ECMA's own false, never a fabricated true"
        );
        assert!(!bg_shade_to_title(&parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgPr shadeToTitle="0"><a:noFill/></p:bgPr></p:bg>"#
        ))));
        assert!(
            !bg_shade_to_title(&parse_bytes(&sld_with_bg(
                r#"<p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>"#
            ))),
            "p:bgRef carries no such attribute"
        );
        assert!(!bg_shade_to_title(&parse_bytes(&sld_with_bg(""))));
    }

    /// `shadeToTitle` must come from the level that *owns* the
    /// background, under the same single-owner rule the gradient chain
    /// itself walks: a master's own flag must not reach a background the
    /// slide already owns.
    #[test]
    fn resolve_slide_background_shade_to_title_only_asks_the_owning_level() {
        let shaded = sld_with_bg(tdf114848_slide5_bg());
        let plain = sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:bgPr></p:bg>"#,
        );
        let no_bg = sld_with_bg("");

        assert!(resolve_slide_background_shade_to_title(
            &parse_bytes(&shaded),
            None,
            None
        ));
        assert!(
            resolve_slide_background_shade_to_title(
                &parse_bytes(&no_bg),
                Some(&parse_bytes(&shaded)),
                None
            ),
            "the layout owns the background here, so its flag is the one that counts"
        );
        assert!(
            !resolve_slide_background_shade_to_title(
                &parse_bytes(&plain),
                None,
                Some(&parse_bytes(&shaded))
            ),
            "the slide owns the background, so the master's flag must not reach it"
        );
        assert!(!resolve_slide_background_shade_to_title(
            &parse_bytes(&no_bg),
            None,
            None
        ));
    }

    #[test]
    fn bg_grad_fill_none_for_solid_fill_bgref_no_bg_or_a_single_stop() {
        assert_eq!(bg_grad_fill(&parse_bytes(&sld_with_bg(""))), None);
        let solid_xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(
            bg_grad_fill(&parse_bytes(&solid_xml)),
            None,
            "a solidFill background must not resolve as if it were a gradFill"
        );
        let bgref_xml = sld_with_bg(
            r#"<p:bg><p:bgRef idx="1001"><a:schemeClr val="accent1"/></p:bgRef></p:bg>"#,
        );
        assert_eq!(
            bg_grad_fill(&parse_bytes(&bgref_xml)),
            None,
            "p:bgRef never carries a direct gradFill of its own"
        );
        // A single stop is schema-legal but unresolvable here -- see
        // bg_solid_fill_none_for_a_gradient_fill_despite_its_own_nested_schemeclr's
        // own doc comment for the identical one-stop fixture on the
        // solid-fill side; parse_gs_lst needs at least two.
        let one_stop_xml = sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="73000"><a:schemeClr val="accent3"><a:lumMod val="75000"/></a:schemeClr></a:gs>"#,
            r#"</a:gsLst></a:gradFill><a:effectLst/></p:bgPr></p:bg>"#,
        ));
        assert_eq!(bg_grad_fill(&parse_bytes(&one_stop_xml)), None);
    }

    #[test]
    fn resolve_slide_background_gradient_prefers_slide_over_layout_over_master() {
        let (scheme, map) = scheme_and_map();
        let slide = parse_bytes(&sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="000000"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="0"/></a:gradFill></p:bgPr></p:bg>"#,
        )));
        let layout = parse_bytes(&sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="00FF00"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="000000"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="0"/></a:gradFill></p:bgPr></p:bg>"#,
        )));
        let ResolvedBgGradient::Linear(resolved) =
            resolve_slide_background_gradient(&slide, Some(&layout), None, None, &map, &scheme)
                .expect("the slide's own direct gradFill resolves")
        else {
            panic!("a direct a:lin gradFill resolves to the Linear variant");
        };
        assert_eq!(
            (
                resolved.stops[0].color.r,
                resolved.stops[0].color.g,
                resolved.stops[0].color.b
            ),
            (0xFF, 0, 0),
            "the slide's own gradient must win over the layout's"
        );
    }

    /// The real `poi_themes.pptx` slide7 shape, the worst slide in the
    /// 3,383-point measured corpus before this gate existed: the slide
    /// authors its own solid `p:bg` while its master authors a `p:bgRef`
    /// that the style matrix resolves to a **gradient**. Because the
    /// solid and gradient chains each walked all three levels looking
    /// only for their own fill kind, both resolved -- at different
    /// levels -- and the renderer painted the master's gradient straight
    /// over the slide's own flat colour. PowerPoint paints a flat
    /// [189 239 87] top to bottom; this engine ramped [193 241 94] ->
    /// [128 163 61] (blur_abs 28.044, the corpus's number-one error).
    ///
    /// `p:cSld/p:bg` is one element carrying one `EG_Background` choice,
    /// so the shallowest level that authors one owns the background
    /// outright ([`bg_owner_level`]).
    #[test]
    fn a_slides_own_solid_bg_blocks_its_masters_gradient_bg_ref() {
        let (scheme, map) = scheme_and_map();
        let theme = bg_grad_style_theme_tree();
        let slide = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="BDEF57"/></a:solidFill></p:bgPr></p:bg>"#,
        ));
        // bgFillStyleLst position 3 (raw idx 1003) is an `a:lin` gradFill.
        let master = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgRef idx="1003"><a:schemeClr val="accent1"/></p:bgRef></p:bg>"#,
        ));

        assert_eq!(
            bg_owner_level(&slide, None, Some(&master)),
            Some(0),
            "the slide authors a p:bg, so it owns the background"
        );
        // The master's gradient is real and would resolve on its own --
        // this test would pass vacuously if it did not.
        assert!(
            resolve_slide_background_gradient(&master, None, None, Some(&theme), &map, &scheme)
                .is_some(),
            "fixture check: the master's own bgRef does resolve to a gradient"
        );
        assert_eq!(
            resolve_slide_background_gradient(
                &slide,
                None,
                Some(&master),
                Some(&theme),
                &map,
                &scheme
            ),
            None,
            "the slide's own p:bg must block the master's gradient entirely"
        );
        let flat =
            resolve_slide_background(&slide, None, Some(&master), Some(&theme), &map, &scheme);
        assert_eq!((flat.r, flat.g, flat.b), (0xBD, 0xEF, 0x57));
    }

    /// The converse direction, so the gate is not silently one-sided: a
    /// slide authoring a *gradient* `p:bg` must equally block a master's
    /// own solid `p:bg`, rather than leaving that solid colour resolved
    /// underneath it from a deeper level.
    #[test]
    fn a_slides_own_gradient_bg_blocks_its_masters_solid_bg() {
        let (scheme, map) = scheme_and_map();
        let slide = parse_bytes(&sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="000000"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="0"/></a:gradFill></p:bgPr></p:bg>"#,
        )));
        let master = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></p:bgPr></p:bg>"#,
        ));
        // Fixture check: that master solid resolves on its own.
        let alone = resolve_slide_background(&master, None, None, None, &map, &scheme);
        assert_eq!((alone.r, alone.g, alone.b), (0x44, 0x72, 0xC4));

        let flat = resolve_slide_background(&slide, None, Some(&master), None, &map, &scheme);
        assert_eq!(
            (flat.r, flat.g, flat.b),
            (255, 255, 255),
            "the slide owns the background, so the master's accent1 is inert; \
             the flat tier degrades to its authored-but-unresolvable white, \
             not to a colour inherited past an authored p:bg"
        );
    }

    /// The gate keys on "authors a `p:bg` element", not "authors one this
    /// engine resolves" -- and it must not fire when a level authors no
    /// `p:bg` at all, which is what keeps every ordinary single-`p:bg`
    /// deck byte-identical (3,382 of the 3,383 measured slides were).
    #[test]
    fn bg_owner_level_picks_the_shallowest_level_authoring_a_bg_at_all() {
        let with_bg = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:bgPr></p:bg>"#,
        ));
        // A fill kind this engine gives no geometry to still *owns* the
        // background -- PowerPoint blocks the master here too.
        let opaque_kind = parse_bytes(&sld_with_bg(r#"<p:bg><p:bgPr><a:noFill/></p:bgPr></p:bg>"#));
        let no_bg = parse_bytes(&sld_with_bg(""));

        assert_eq!(bg_owner_level(&with_bg, Some(&no_bg), Some(&no_bg)), Some(0));
        assert_eq!(bg_owner_level(&no_bg, Some(&with_bg), Some(&with_bg)), Some(1));
        assert_eq!(bg_owner_level(&no_bg, Some(&no_bg), Some(&with_bg)), Some(2));
        assert_eq!(bg_owner_level(&no_bg, None, Some(&with_bg)), Some(2));
        assert_eq!(
            bg_owner_level(&opaque_kind, None, Some(&with_bg)),
            Some(0),
            "an authored but unresolvable p:bg still blocks the master"
        );
        assert_eq!(
            bg_owner_level(&no_bg, Some(&no_bg), Some(&no_bg)),
            None,
            "no level authors a p:bg -- every chain stays empty and the \
             spec's implicit bg1 default applies"
        );
    }

    #[test]
    fn resolve_slide_background_gradient_none_when_nothing_resolves() {
        let (scheme, map) = scheme_and_map();
        let slide = parse_bytes(&sld_with_bg(""));
        assert_eq!(
            resolve_slide_background_gradient(&slide, None, None, None, &map, &scheme),
            None,
            "unlike resolve_slide_background, this chain has no white-default -- \
             None here correctly leaves SlideSceneWithFills::background_gradient \
             absent so the flat background color underneath keeps showing through"
        );
    }

    /// Real-file-caught regression, the fix this test pins: `Test_Examples/
    /// pptx/poi_45541_Footer.pptx` (and its sibling exports
    /// `poi_45541_Header.pptx`/`poi_45545_Comment.pptx`) author no `p:bg` on
    /// either slide1 or slideLayout2, and slideMaster1's own `p:bg` is a
    /// two-stop `a:gradFill`/`a:lin` (`bg1` at `pos="0"`, `bg1` shaded to
    /// `46275%` at `pos="100000"`, `ang="5400000"` -- confirmed against the
    /// real part). Before `resolve_slide_background_gradient` existed,
    /// `resolve_slide_background`'s own solid-color-only chain found
    /// nothing recognizable at any of the three levels (a gradient is
    /// invisible to it by design) and fell through to its own hardcoded
    /// opaque-white default -- this fixture rendered a flat white canvas
    /// instead of the top-to-bottom blue gradient real PowerPoint shows.
    #[test]
    fn resolve_slide_background_gradient_resolves_the_real_poi_45541_master_gradient_through_the_full_chain(
    ) {
        // bg1 -> dk2 -> 0066CC, the real fixture's own p:clrMap/theme1.xml
        // mapping (scheme_and_map()'s own bg1 -> lt1 -> white default does
        // not match this real file, so this test builds its own).
        let mut scheme = ColorScheme::default();
        scheme.rgb[2] = Some(Rgb {
            r: 0x00,
            g: 0x66,
            b: 0xCC,
        }); // dk2
        let mut map = ClrMap::default();
        map.target_slot[0] = Some("dk2"); // bg1 -> dk2

        let slide = parse_bytes(&sld_with_bg(""));
        let layout = parse_bytes(&sld_with_bg(""));
        let master = parse_bytes(&sld_with_bg(concat!(
            r#"<p:bg><p:bgPr><a:gradFill rotWithShape="0"><a:gsLst>"#,
            r#"<a:gs pos="0"><a:schemeClr val="bg1"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:schemeClr val="bg1"><a:gamma/><a:shade val="46275"/><a:invGamma/></a:schemeClr></a:gs>"#,
            r#"</a:gsLst><a:lin ang="5400000" scaled="1"/></a:gradFill><a:effectLst/></p:bgPr></p:bg>"#,
        )));

        let ResolvedBgGradient::Linear(resolved) = resolve_slide_background_gradient(
            &slide,
            Some(&layout),
            Some(&master),
            None,
            &map,
            &scheme,
        )
        .expect("the master's own direct gradFill resolves through the full chain") else {
            panic!("a direct a:lin gradFill resolves to the Linear variant");
        };

        assert_eq!(resolved.angle_60000ths, 5_400_000);
        assert_eq!(resolved.stops.len(), 2);
        assert_eq!(resolved.stops[0].pos, 0);
        assert_eq!(
            (
                resolved.stops[0].color.r,
                resolved.stops[0].color.g,
                resolved.stops[0].color.b
            ),
            (0x00, 0x66, 0xCC),
            "the first stop's own bg1, unshaded, must resolve to dk2's 0066CC"
        );
        assert_eq!(resolved.stops[1].pos, 100_000);
        // The master authors this stop as the legacy triple
        // `<a:gamma/><a:shade val="46275"/><a:invGamma/>`, so all three
        // ops must survive into the resolved chain in document order --
        // `a:gamma`/`a:invGamma` are NOT no-ops around a linear-light
        // `a:shade`; they are exactly what makes this stop render as a
        // plain gamma-space multiply (`L(D(L(D(c))*v)) = c*v`). See
        // xenon_layout::color's module docs.
        let expected_second_stop = apply_color_transforms(
            (0x00, 0x66, 0xCC),
            &[
                ColorTransformOp::Gamma,
                ColorTransformOp::Shade(46_275),
                ColorTransformOp::InvGamma,
            ],
        );
        // ...and that net effect is the direct gamma-space multiply real
        // PowerPoint's own export shows at this stop (measured
        // (0, 16.2, 31.4) at the shaded end of master "Rectangle 5",
        // whose identically-shaped chain uses val=15294).
        assert_eq!(
            (
                expected_second_stop.r,
                expected_second_stop.g,
                expected_second_stop.b
            ),
            (0x00, 0x2F, 0x5E),
            "gamma+shade+invGamma must collapse to c*v = (0, 102*0.46275, 204*0.46275)"
        );
        assert_eq!(
            (
                resolved.stops[1].color.r,
                resolved.stops[1].color.g,
                resolved.stops[1].color.b
            ),
            (
                expected_second_stop.r,
                expected_second_stop.g,
                expected_second_stop.b
            ),
            "the second stop's own bg1 shaded 46275% must resolve through the same \
             apply_color_transforms path a shape's own gradient stops already use \
             with a:gamma/a:invGamma now READ and APPLIED rather than skipped. \
             Those two ops are the whole reason this fixture family \
             (poi_45541_Footer/Header.pptx, poi_45545_Comment.pptx) renders its \
             shaded stops as a plain gamma-space multiply: a:shade itself is \
             linear-light (B.7's literal text, confirmed per-pixel against real \
             PowerPoint on a *bare* a:shade in python-pptx_test_slides.pptx), and \
             the legacy <a:gamma/>...<a:invGamma/> wrapper PowerPoint's own \
             binary-.ppt converter emits collapses it to c*v. Treating the wrapper \
             as a no-op and making a:shade itself gamma-space reproduces this \
             fixture byte-identically but breaks every bare a:shade in the corpus \
             -- see xenon_layout::color's module docs' \"gamma-space, \
             not linear-light\" note for the corpus pixel evidence)"
        );
    }

    // ---- p:clrMapOvr (SPEC-04 LR-REQ-16) -------------------------------

    #[test]
    fn read_clr_map_ovr_reads_a_real_override() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>
</p:sldLayout>"#;
        let tree = parse_bytes(xml);
        let map = read_clr_map_ovr(&tree).expect("overrideClrMapping present");
        assert_eq!(map.resolve("bg1"), Some("dk1"));
        assert_eq!(map.resolve("tx1"), Some("lt1"));
    }

    #[test]
    fn read_clr_map_ovr_none_for_master_clr_mapping() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sldLayout>"#;
        let tree = parse_bytes(xml);
        assert!(
            read_clr_map_ovr(&tree).is_none(),
            "<a:masterClrMapping/> means \"no override\", same as the element being absent"
        );
    }

    #[test]
    fn read_clr_map_ovr_none_when_absent() {
        let tree = parse_bytes(&sld_with_bg(""));
        assert!(read_clr_map_ovr(&tree).is_none());
    }

    #[test]
    fn effective_clr_map_falls_back_to_the_master_map_when_no_override_present() {
        let (_, master_map) = scheme_and_map();
        let tree = parse_bytes(&sld_with_bg(""));
        let effective = effective_clr_map(Some(&tree), &master_map);
        assert_eq!(effective.resolve("bg1"), master_map.resolve("bg1"));
        assert_eq!(effective.resolve("tx1"), master_map.resolve("tx1"));
    }

    #[test]
    fn effective_clr_map_falls_back_to_the_master_map_when_tree_is_none() {
        let (_, master_map) = scheme_and_map();
        let effective = effective_clr_map(None, &master_map);
        assert_eq!(effective.resolve("bg1"), master_map.resolve("bg1"));
    }

    #[test]
    fn effective_clr_map_prefers_the_parts_own_override() {
        let (_, master_map) = scheme_and_map(); // master: bg1 -> lt1
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>
</p:sldLayout>"#;
        let tree = parse_bytes(xml);
        let effective = effective_clr_map(Some(&tree), &master_map);
        assert_eq!(
            effective.resolve("bg1"),
            Some("dk1"),
            "the layout's own override (bg1 -> dk1) must win over the master's own \
             mapping (bg1 -> lt1)"
        );
    }
    /// The layout carries the override and the slide explicitly declares
    /// `<a:masterClrMapping/>` -- **exactly** the shape of
    /// `Test_Examples/pptx/lo_sd_layout-clrmap-override.pptx`, whose real
    /// PowerPoint rendering (`agent2/ppt_png` ground truth) paints that
    /// slide's own `bg1`-filled rectangle black and its `tx1` text white.
    /// So `<a:masterClrMapping/>` means "I declare no override of my own",
    /// and the slide inherits its *layout's* -- it does not reach past the
    /// layout and bind to the master. The pre-existing per-part
    /// [`effective_clr_map`] would have returned the master map here.
    #[test]
    fn effective_clr_map_chained_falls_through_a_master_clr_mapping_slide_to_its_layouts_override(
    ) {
        let (_, master_map) = scheme_and_map(); // master: bg1 -> lt1
        let slide = parse_bytes(
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sld>"#,
        );
        let layout = parse_bytes(
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>
</p:sldLayout>"#,
        );
        let chained = effective_clr_map_chained(Some(&slide), Some(&layout), &master_map);
        assert_eq!(chained.resolve("bg1"), Some("dk1"));
        assert_eq!(chained.resolve("tx1"), Some("lt1"));
        assert_eq!(
            chained.resolve("accent1"),
            Some("accent1"),
            "slots the override leaves identity stay identity -- the fixture's \
             own built-in control, pixel-correct before and after"
        );
    }

    /// A slide that declares a real override of its own outranks its
    /// layout's (ECMA-376's nearest-wins chain, same shape as every other
    /// slide -> layout -> master property chain in this module).
    #[test]
    fn effective_clr_map_chained_prefers_the_slides_own_override_over_its_layouts() {
        let (_, master_map) = scheme_and_map();
        let slide = parse_bytes(
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMapOvr><a:overrideClrMapping bg1="lt2" tx1="dk2" bg2="lt1" tx2="dk1" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>
</p:sld>"#,
        );
        let layout = parse_bytes(
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>
</p:sldLayout>"#,
        );
        let chained = effective_clr_map_chained(Some(&slide), Some(&layout), &master_map);
        assert_eq!(chained.resolve("bg1"), Some("lt2"));
        assert_eq!(chained.resolve("tx1"), Some("dk2"));
    }

    /// Regression guard for the overwhelmingly common real-world case:
    /// neither part declares an override, so the chain must reproduce the
    /// master's own `p:clrMap` exactly -- this is what keeps the change
    /// byte-invisible on every deck that authors no override.
    #[test]
    fn effective_clr_map_chained_falls_back_to_the_master_map_when_neither_part_overrides() {
        let (_, master_map) = scheme_and_map();
        let slide = parse_bytes(&sld_with_bg(""));
        let layout = parse_bytes(&sld_with_bg(""));
        let chained = effective_clr_map_chained(Some(&slide), Some(&layout), &master_map);
        assert_eq!(chained.resolve("bg1"), master_map.resolve("bg1"));
        assert_eq!(chained.resolve("tx1"), master_map.resolve("tx1"));
        assert_eq!(chained.resolve("accent1"), master_map.resolve("accent1"));
        let no_layout = effective_clr_map_chained(Some(&slide), None, &master_map);
        assert_eq!(no_layout.resolve("bg1"), master_map.resolve("bg1"));
    }

    /// No level in the chain authors a `p:bg` at all -- `lo_sd_layout-
    /// clrmap-override.pptx`'s exact situation. PowerPoint paints the
    /// implicit default, `bg1` through the slide's effective map, which the
    /// layout's override sends to `dk1` (black); the old unconditional
    /// `Rgba8::WHITE` fallback painted white, inverting the whole slide.
    #[test]
    fn resolve_slide_background_defaults_to_bg1_through_the_effective_map_when_no_level_authors_a_bg(
    ) {
        let (scheme, master_map) = scheme_and_map(); // bg1 -> lt1 (white), dk1 = black
        let slide = parse_bytes(&sld_with_bg(""));
        let layout = parse_bytes(
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree/></p:cSld>
  <p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>
</p:sldLayout>"#,
        );
        let resolved =
            resolve_slide_background(&slide, Some(&layout), None, None, &master_map, &scheme);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b, resolved.a),
            (0, 0, 0, 255),
            "no p:bg anywhere -> the spec default bg1, through the layout's own \
             override (bg1 -> dk1 -> black), not a literal white"
        );
    }

    /// The other half of the [`has_authored_bg`] split: a `p:bg` **is**
    /// authored, but this renderer cannot resolve it (here a `p:bgRef` with
    /// no theme tree to look its index up in). That is an honest
    /// "unresolved", not the spec's implicit default, so opaque white stays
    /// the conservative placeholder even under a dark override -- never a
    /// guessed color for a background PowerPoint actually paints as
    /// something else entirely (a picture or gradient style-list slot).
    #[test]
    fn resolve_slide_background_keeps_defaulting_to_white_when_an_authored_bg_fails_to_resolve() {
        let (scheme, master_map) = scheme_and_map();
        let slide = parse_bytes(&sld_with_bg(""));
        let layout = parse_bytes(
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:bg><p:bgRef idx="1003"><a:schemeClr val="bg2"/></p:bgRef></p:bg><p:spTree/></p:cSld>
  <p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>
</p:sldLayout>"#,
        );
        let resolved =
            resolve_slide_background(&slide, Some(&layout), None, None, &master_map, &scheme);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b, resolved.a),
            (255, 255, 255, 255)
        );
    }

    /// Hand-built fixture for one specific level of the composition: a
    /// layout that authors *both* a `p:bg` and an override resolves that
    /// `p:bg`'s own `a:schemeClr` through its own override, not the
    /// master's plain map. (The doc here previously claimed no found file
    /// exercised a visible `clrMapOvr` difference; `render_e2e.rs`'s
    /// `real_world_layout_clr_map_ovr_inverts_the_slides_own_bg_and_tx_
    /// colors` is that file, and this is no longer the only proof.)
    #[test]
    fn resolve_slide_background_uses_the_layouts_own_clr_map_override_not_the_masters() {
        let (scheme, master_map) = scheme_and_map(); // master: bg1 -> lt1 (white)
        let slide = parse_bytes(&sld_with_bg(""));
        let layout_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill></p:bgPr></p:bg><p:spTree/></p:cSld>
  <p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>
</p:sldLayout>"#;
        let layout = parse_bytes(layout_xml);
        let resolved =
            resolve_slide_background(&slide, Some(&layout), None, None, &master_map, &scheme);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (0, 0, 0),
            "the layout's own bg1 must resolve through its own override (bg1 -> dk1 \
             -> black), not the master's plain map (bg1 -> lt1 -> white) -- before this \
             run's fix this incorrectly returned white"
        );
    }

    #[test]
    fn resolve_slide_background_still_uses_the_master_map_when_the_layout_has_no_override() {
        // Regression guard: the overwhelmingly common real-world case
        // (no p:clrMapOvr at all, or an explicit <a:masterClrMapping/>) must
        // resolve exactly as before this run's change.
        let (scheme, master_map) = scheme_and_map(); // master: bg1 -> lt1 (white)
        let slide = parse_bytes(&sld_with_bg(""));
        let layout = parse_bytes(&sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill></p:bgPr></p:bg>"#,
        ));
        let resolved =
            resolve_slide_background(&slide, Some(&layout), None, None, &master_map, &scheme);
        assert_eq!(
            (resolved.r, resolved.g, resolved.b),
            (255, 255, 255),
            "no clrMapOvr anywhere -- must still resolve via the master's own map, \
             unchanged from before this run"
        );
    }

    // ---- resolve_slide_fills_with_chain: placeholder fill inheritance --

    use xenon_model::object_id::ObjectId;
    use xenon_model::tree::{ChildRef, GroupShape, PhRef, Picture, Shape, SpPr, SrcRect};

    fn cr() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn shape_node_with_ph(
        key: &str,
        ph_type: Option<&str>,
        idx: Option<u32>,
        sp_pr_fill_xml: Option<&[u8]>,
    ) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(key),
            cnvpr_id: 1,
            name: String::new(),
            ph: Some(PhRef {
                ph_type: ph_type.map(String::from),
                idx,
            }),
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: sp_pr_fill_xml.map_or_else(UnknownBag::new, bag_with),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        })
    }

    /// [`shape_node_with_ph`]'s exact `ShapeNode::Picture` sibling --
    /// `p:pic`'s own placeholder link + `p:spPr` line, for the
    /// stroke-category placeholder-chain tests below (`Picture::ph` is
    /// resolved through the identical `p:sp`-candidate machinery
    /// `Shape::ph` uses -- see `Picture::ph`'s own doc comment).
    fn picture_node_with_ph(
        key: &str,
        ph_type: Option<&str>,
        idx: Option<u32>,
        sp_pr_line_xml: Option<&[u8]>,
    ) -> ShapeNode {
        ShapeNode::Picture(Picture {
            id: ObjectId::from_key(key),
            cnvpr_id: 1,
            name: String::new(),
            ph: Some(PhRef {
                ph_type: ph_type.map(String::from),
                idx,
            }),
            image_rel: None,
            image_link: None,
            src_rect: SrcRect::default(),
            grayscale: false,
            alpha_mod_fix_pct1000: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: sp_pr_line_xml.map_or_else(UnknownBag::new, bag_with),
                at: cr(),
            }),
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        })
    }

    fn tree_of_shapes(shapes: Vec<ShapeNode>) -> ShapeTree {
        ShapeTree {
            shapes,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: cr(),
        }
    }

    #[test]
    fn resolve_slide_fills_with_chain_inherits_a_placeholder_fill_from_the_layout() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4, mapped identity
        let theme = fmt_scheme_theme_tree();

        // Slide: a title placeholder with no fill of its own.
        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            None,
        )]);
        // Layout: the matching title placeholder, with a direct solidFill.
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(br#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#),
        )]);

        let fills = resolve_slide_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].0, ObjectId::from_key("slide#title"));
        assert_eq!(
            (fills[0].1.r, fills[0].1.g, fills[0].1.b, fills[0].1.a),
            (0x44, 0x72, 0xC4, 255)
        );
    }

    #[test]
    fn resolve_slide_fills_with_chain_prefers_the_shapes_own_fill_over_inherited() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            Some(br#"<a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>"#),
        )]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(br#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#),
        )]);

        let fills = resolve_slide_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(fills.len(), 1);
        assert_eq!(
            (fills[0].1.r, fills[0].1.g, fills[0].1.b),
            (0, 255, 0),
            "the shape's own solidFill must win over the inherited placeholder fill"
        );
    }

    #[test]
    fn resolve_slide_fills_with_chain_falls_through_to_master_when_the_layout_placeholder_has_no_fill(
    ) {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            None,
        )]);
        // Layout has a matching placeholder, but it has no fill of its own
        // -- "skip missing level", same rule the geometry category uses.
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            None,
        )]);
        let master = tree_of_shapes(vec![shape_node_with_ph(
            "master#title",
            Some("title"),
            None,
            Some(br#"<a:solidFill><a:srgbClr val="123456"/></a:solidFill>"#),
        )]);

        let fills = resolve_slide_fills_with_chain(
            &slide,
            Some(&layout),
            Some(&master),
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(fills.len(), 1);
        assert_eq!(
            (fills[0].1.r, fills[0].1.g, fills[0].1.b),
            (0x12, 0x34, 0x56)
        );
    }

    #[test]
    fn resolve_slide_fills_with_chain_does_not_fabricate_a_fill_for_non_placeholder_shapes() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let plain_shape = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("slide#plain"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::new(),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let slide = tree_of_shapes(vec![plain_shape]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(br#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#),
        )]);

        let fills = resolve_slide_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert!(
            fills.is_empty(),
            "a shape with no p:ph link must never inherit a placeholder's fill"
        );
    }

    // ---- resolve_slide_fills_with_chain: a:objectDefaults is NOT a
    // ---- render-time tier (the disproven LR-A1 "step 4", LR-REQ-21) ----

    /// **Flipped from `..._falls_back_to_object_defaults_for_a_non_
    /// placeholder_shape_with_no_fill`**, which asserted the exact
    /// opposite: that this plain shape resolves the theme's own
    /// `a:objectDefaults/a:spDef/a:style/a:fillRef` color. Real PowerPoint
    /// does not do that -- `oxpt_PB001-Input2.pptx` slide1's "Rectangle 43"
    /// is this test's literal shape in a real file (no `p:ph`, no
    /// `p:style`, a `p:spPr` of nothing but `a:xfrm`/`a:prstGeom`, under a
    /// theme whose `a:spDef` authors a fill) and the COM export leaves it
    /// completely unfilled. `a:objectDefaults` is the formatting
    /// PowerPoint's authoring UI stamps into a shape when the shape is
    /// *inserted*, not an inheritance tier re-applied at render time; see
    /// `collect_fills_with_chain`'s own doc comment for all four fixtures
    /// and `real_world_oxpt_pb001_input2_a_plain_rect_never_takes_the_
    /// themes_object_defaults_fill` in `render_e2e.rs` for the pixels.
    #[test]
    fn resolve_slide_fills_with_chain_never_falls_to_object_defaults_for_a_plain_shape() {
        let (scheme, map) = scheme_and_map();
        // A theme with a real a:objectDefaults/a:spDef/a:style/a:fillRef
        // (idx 4, accent1+shade30000, composed with the fillStyleLst
        // entry's own tint50000) -- the pure-function tests above still
        // pin that this tree *reads* as that color.
        let theme = object_defaults_style_ref_theme_tree();

        // A plain shape: no p:ph link at all, no fill of its own.
        let plain_shape = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("slide#plain"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::new(),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let slide = tree_of_shapes(vec![plain_shape]);

        let fills = resolve_slide_fills_with_chain(&slide, None, None, Some(&theme), &map, &scheme);
        assert!(
            fills.is_empty(),
            "a shape that authors no fill has no fill -- the theme's own \
             a:objectDefaults must never supply one at render time \
             (PowerPoint-verified, oxpt_PB001-Input2.pptx slide1): {fills:?}"
        );
    }

    #[test]
    fn resolve_slide_fills_with_chain_prefers_the_placeholder_chain_over_object_defaults() {
        let (scheme, map) = scheme_and_map();
        let theme = object_defaults_style_ref_theme_tree();

        // Slide: a title placeholder with no fill of its own.
        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            None,
        )]);
        // Layout: the matching placeholder, with its own direct fill --
        // LR-A1 step 3, which must still win over step 4's objectDefaults.
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(br#"<a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>"#),
        )]);

        let fills = resolve_slide_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(fills.len(), 1);
        assert_eq!(
            (fills[0].1.r, fills[0].1.g, fills[0].1.b),
            (0, 255, 0),
            "the placeholder chain (LR-A1 step 3) must win over the theme's own \
             objectDefaults (step 4), not the reverse: {fills:?}"
        );
    }

    #[test]
    /// **Flipped from its original assertion on real-PowerPoint
    /// evidence**: this test originally pinned "objectDefaults must still
    /// apply once the placeholder chain itself resolves nothing" — but a
    /// real PowerPoint render proves the opposite for placeholders.
    /// `Test_Examples/pptx/lo_sd_tdf106638.pptx` slide1's `ctrTitle` and
    /// `subTitle` placeholders have exhausted slide→layout→master fill
    /// chains while the deck's theme authors `a:objectDefaults/a:spDef/
    /// a:spPr/a:solidFill schemeClr accent1` (`BBE0E3`, a pale cyan) —
    /// PowerPoint's own 960x720 PNG export paints **both placeholders
    /// completely unfilled** (the pre-fix render painted two huge BBE0E3
    /// blocks, ~420k px of a 65.61% whole-slide diff). ECMA-376's
    /// `objectDefaults` is the default formatting for newly-inserted
    /// drawing objects; a placeholder's formatting comes from its
    /// layout/master prototype chain alone. Independently re-confirmed
    /// against a second real fixture, `Test_Examples/pptx/
    /// lo_sd_tdf89927.pptx` slide1 (a `p:ph type="title"` whose own
    /// `p:spPr` carries only `a:xfrm`, with an equally fill-less matching
    /// placeholder in both `slideLayout23.xml` and `slideMaster1.xml`) —
    /// same real-PowerPoint-verified "stays genuinely unfilled" result.
    fn resolve_slide_fills_with_chain_placeholders_never_fall_to_object_defaults() {
        let (scheme, map) = scheme_and_map();
        let theme = object_defaults_style_ref_theme_tree();

        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            None,
        )]);
        // Layout has the matching placeholder, but it has no fill of its
        // own either -- no master supplied at all, so the whole
        // slide->layout->master chain is exhausted with nothing found.
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            None,
        )]);

        let fills = resolve_slide_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert!(
            fills.is_empty(),
            "a placeholder whose whole chain resolves nothing stays unfilled -- \
             objectDefaults never applies to placeholders (PowerPoint-verified, \
             lo_sd_tdf106638.pptx and lo_sd_tdf89927.pptx): {fills:?}"
        );
    }

    /// **Repurposed from `..._a_plain_shape_still_falls_to_object_
    /// defaults`**, which existed only to keep the tier pinned for the
    /// "surviving real purpose" the placeholder exclusion left it. That
    /// purpose is now disproven too (see the flipped sibling above), so
    /// asserting it again would just duplicate that test's negative.
    /// What is worth pinning instead is that the tier was **unwired, not
    /// broken**: [`resolve_object_defaults_fill`] still parses and
    /// resolves `a:objectDefaults` exactly as before -- that reader is
    /// what an authoring-side consumer would need -- while the fill
    /// resolution path deliberately never consults it. If someone
    /// re-wires it, the first half of this test keeps passing and the
    /// second half fails, which is the right place for the failure.
    #[test]
    fn resolve_slide_fills_with_chain_never_consults_object_defaults_though_the_reader_resolves_it()
    {
        let (scheme, map) = scheme_and_map();
        let theme = object_defaults_style_ref_theme_tree();

        // The reader still works: this theme does resolve to a color.
        let expected = apply_color_transforms(
            (0x44, 0x72, 0xC4),
            &[
                ColorTransformOp::Shade(30_000),
                ColorTransformOp::Tint(50_000),
            ],
        );
        let read = resolve_object_defaults_fill(&theme, &map, &scheme)
            .expect("the a:objectDefaults reader itself is unchanged");
        assert_eq!(
            (read.r, read.g, read.b),
            (expected.r, expected.g, expected.b),
            "resolve_object_defaults_fill must still resolve this theme's spDef"
        );

        // A genuinely placeholder-less shape: `shape_node_with_ph` always
        // builds a `Some(PhRef)` (even from `None` parts), which is
        // exactly what this test must NOT have -- build the literal
        // directly with `ph: None`.
        let plain = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("slide#plain"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::new(),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let slide = tree_of_shapes(vec![plain]);

        // ...and fill resolution still must not use it.
        let fills = resolve_slide_fills_with_chain(&slide, None, None, Some(&theme), &map, &scheme);
        assert!(
            fills.is_empty(),
            "the reader resolving a color is not a licence to paint it: \
             a:objectDefaults is authoring-time formatting: {fills:?}"
        );
    }

    #[test]
    fn resolve_slide_fills_with_chain_object_defaults_never_overrides_a_direct_unsupported_fill() {
        let (scheme, map) = scheme_and_map();
        let theme = object_defaults_style_ref_theme_tree();

        // A direct a:blipFill (present but unsupported) must suppress
        // *every* fallback tier, including the new objectDefaults one --
        // the same rule `resolve_slide_fills_with_chain_a_direct_
        // unsupported_fill_suppresses_inheritance` already proves for the
        // placeholder-chain tier.
        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#body",
            None,
            Some(1),
            Some(br#"<a:blipFill><a:blip r:embed="rId1"/></a:blipFill>"#),
        )]);

        let fills = resolve_slide_fills_with_chain(&slide, None, None, Some(&theme), &map, &scheme);
        assert!(
            fills.is_empty(),
            "a direct a:blipFill must suppress objectDefaults too, not just placeholder \
             inheritance: {fills:?}"
        );
    }

    #[test]
    fn resolve_slide_fills_with_chain_descends_into_groups() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let inner = shape_node_with_ph("slide#g#title", Some("title"), None, None);
        let group = ShapeNode::Group(GroupShape {
            id: ObjectId::from_key("slide#g"),
            cnvpr_id: 2,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![inner],
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let slide = tree_of_shapes(vec![group]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(br#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#),
        )]);

        let fills = resolve_slide_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].0, ObjectId::from_key("slide#g#title"));
    }

    // ---- a:grpFill: SPEC-01's own FillRef::Group ("inherit from group")
    // variant -- a child shape's direct <a:grpFill/> resolves to its
    // immediate parent group's own direct solid fill. ----

    /// A plain (non-placeholder) shape whose own `p:spPr` bag is exactly
    /// `sp_pr_xml` -- the group-child shape [`shape_node_with_ph`] can't
    /// build (it always sets a `p:ph` link).
    fn plain_shape_node(key: &str, sp_pr_xml: Option<&[u8]>) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: sp_pr_xml.map_or_else(UnknownBag::new, bag_with),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        })
    }

    /// A [`GroupShape`] with `grp_sp_pr` (if `Some`) set to `grp_sp_pr_xml`
    /// and `children`.
    fn group_node(key: &str, grp_sp_pr_xml: Option<&[u8]>, children: Vec<ShapeNode>) -> ShapeNode {
        ShapeNode::Group(GroupShape {
            id: ObjectId::from_key(key),
            cnvpr_id: 2,
            name: String::new(),
            grp_sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: grp_sp_pr_xml.map_or_else(UnknownBag::new, bag_with),
                at: cr(),
            }),
            children,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        })
    }

    #[test]
    fn shape_has_direct_grp_fill_reads_the_marker() {
        assert!(shape_has_direct_grp_fill(&bag_with(b"<a:grpFill/>")));
        assert!(!shape_has_direct_grp_fill(&bag_with(
            br#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#
        )));
        assert!(!shape_has_direct_grp_fill(&UnknownBag::new()));
    }

    #[test]
    fn resolve_slide_fills_with_chain_a_direct_grp_fill_child_inherits_the_parent_groups_own_fill()
    {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4, mapped identity
        let theme = fmt_scheme_theme_tree();

        let child = plain_shape_node("slide#g#child", Some(b"<a:grpFill/>"));
        let group = group_node(
            "slide#g",
            Some(br#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#),
            vec![child],
        );
        let slide = tree_of_shapes(vec![group]);

        let fills = resolve_slide_fills_with_chain(&slide, None, None, Some(&theme), &map, &scheme);
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].0, ObjectId::from_key("slide#g#child"));
        assert_eq!(
            (fills[0].1.r, fills[0].1.g, fills[0].1.b),
            (0x44, 0x72, 0xC4)
        );

        // resolve_slide_fills (the non-chain-aware sibling) must resolve
        // the identical color through the identical mechanism.
        let fills_no_chain = resolve_slide_fills(&slide, &theme, &map, &scheme);
        assert_eq!(fills_no_chain, fills);
    }

    #[test]
    fn resolve_slide_fills_with_chain_a_grp_fill_child_resolves_to_nothing_when_the_group_has_no_own_fill(
    ) {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        // The group itself has no p:grpSpPr fill at all (relies on
        // whatever its own ancestor/style chain might say -- out of this
        // slice's own narrow scope, see collect_fills's doc comment).
        let child = plain_shape_node("slide#g#child", Some(b"<a:grpFill/>"));
        let group = group_node("slide#g", None, vec![child]);
        let slide = tree_of_shapes(vec![group]);

        let fills = resolve_slide_fills_with_chain(&slide, None, None, Some(&theme), &map, &scheme);
        assert!(
            fills.is_empty(),
            "no fabricated color when the parent group itself has no resolvable direct fill: {fills:?}"
        );
    }

    // ---- resolve_slide_gradient_fills_with_chain: placeholder gradient
    // inheritance (the fill category's own chain-inheritance sibling) ----

    fn two_stop_grad_xml() -> Vec<u8> {
        concat!(
            r#"<a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:schemeClr val="accent1"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="0"/></a:gradFill>"#,
        )
        .as_bytes()
        .to_vec()
    }

    #[test]
    fn resolve_slide_gradient_fills_with_chain_inherits_a_placeholder_gradient_from_the_layout() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4, mapped identity
        let theme = fmt_scheme_theme_tree();
        let grad_xml = two_stop_grad_xml();

        // Slide: a title placeholder with no gradient of its own.
        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            None,
        )]);
        // Layout: the matching title placeholder, with a direct gradFill.
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(&grad_xml),
        )]);

        let grads = resolve_slide_gradient_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            &theme,
            &map,
            &scheme,
        );
        assert_eq!(grads.len(), 1);
        assert_eq!(grads[0].0, ObjectId::from_key("slide#title"));
        assert_eq!(grads[0].1.stops.len(), 2);
        assert_eq!(
            (
                grads[0].1.stops[0].color.r,
                grads[0].1.stops[0].color.g,
                grads[0].1.stops[0].color.b
            ),
            (0x44, 0x72, 0xC4)
        );
    }

    #[test]
    fn resolve_slide_gradient_fills_with_chain_prefers_the_shapes_own_gradient_over_inherited() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let own_grad_xml = concat!(
            r#"<a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="00FF00"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="0"/></a:gradFill>"#,
        )
        .as_bytes();
        let layout_grad_xml = two_stop_grad_xml();

        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            Some(own_grad_xml),
        )]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(&layout_grad_xml),
        )]);

        let grads = resolve_slide_gradient_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            &theme,
            &map,
            &scheme,
        );
        assert_eq!(grads.len(), 1);
        assert_eq!(
            (
                grads[0].1.stops[1].color.r,
                grads[0].1.stops[1].color.g,
                grads[0].1.stops[1].color.b
            ),
            (0, 255, 0),
            "the shape's own gradFill must win over the inherited placeholder gradient"
        );
    }

    #[test]
    fn resolve_slide_gradient_fills_with_chain_falls_through_to_master_when_the_layout_placeholder_has_no_gradient(
    ) {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let master_grad_xml = concat!(
            r#"<a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="123456"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="ABCDEF"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="0"/></a:gradFill>"#,
        )
        .as_bytes();

        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            None,
        )]);
        // Layout has a matching placeholder, but it has no gradient of
        // its own -- "skip missing level", same rule the fill category
        // uses.
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            None,
        )]);
        let master = tree_of_shapes(vec![shape_node_with_ph(
            "master#title",
            Some("title"),
            None,
            Some(master_grad_xml),
        )]);

        let grads = resolve_slide_gradient_fills_with_chain(
            &slide,
            Some(&layout),
            Some(&master),
            &theme,
            &map,
            &scheme,
        );
        assert_eq!(grads.len(), 1);
        assert_eq!(
            (
                grads[0].1.stops[0].color.r,
                grads[0].1.stops[0].color.g,
                grads[0].1.stops[0].color.b
            ),
            (0x12, 0x34, 0x56)
        );
    }

    #[test]
    fn resolve_slide_gradient_fills_with_chain_does_not_fabricate_a_gradient_for_non_placeholder_shapes(
    ) {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let grad_xml = two_stop_grad_xml();

        let plain_shape = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("slide#plain"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::new(),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let slide = tree_of_shapes(vec![plain_shape]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(&grad_xml),
        )]);

        let grads = resolve_slide_gradient_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            &theme,
            &map,
            &scheme,
        );
        assert!(
            grads.is_empty(),
            "a shape with no p:ph link must never inherit a placeholder's gradient"
        );
    }

    /// Real-file-caught regression: `poi_backgrounds.pptx` slide3's
    /// "Content Placeholder 2" has a direct `a:blipFill` (a picture
    /// tile fill this engine doesn't resolve a color from) *and* a
    /// `p:ph` link whose matching layout placeholder has its own real
    /// `a:gradFill`. Before this fix, `resolve_shape_gradient_fill_full`
    /// correctly returned `None` for this shape (no gradient of its own,
    /// direct or style-ref), but the chain-level `.or_else` fallback
    /// only checked "did `resolve_shape_gradient_fill_full` return
    /// `None`", not "does this shape have *any* direct fill of its own"
    /// -- so it incorrectly inherited the layout's gradient anyway. The
    /// fix is the same `shape_has_any_direct_fill` guard
    /// `resolve_shape_gradient_fill_full`'s own style-ref fallback
    /// already uses, applied one level up at the chain-inheritance step.
    #[test]
    fn resolve_slide_gradient_fills_with_chain_a_direct_unsupported_fill_suppresses_inheritance() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let grad_xml = two_stop_grad_xml();

        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#body",
            None,
            Some(1),
            Some(br#"<a:blipFill><a:blip r:embed="rId1"/></a:blipFill>"#),
        )]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#body",
            None,
            Some(1),
            Some(&grad_xml),
        )]);

        let grads = resolve_slide_gradient_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            &theme,
            &map,
            &scheme,
        );
        assert!(
            grads.is_empty(),
            "a direct a:blipFill (unsupported but real) must suppress gradient inheritance \
             entirely, not just the style-ref fallback: {grads:?}"
        );
    }

    /// The same bug's fix, on the fill-category side (the pre-existing,
    /// many-runs-old `collect_fills_with_chain` had the identical shape).
    #[test]
    fn resolve_slide_fills_with_chain_a_direct_unsupported_fill_suppresses_inheritance() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#body",
            None,
            Some(1),
            Some(br#"<a:blipFill><a:blip r:embed="rId1"/></a:blipFill>"#),
        )]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#body",
            None,
            Some(1),
            Some(br#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#),
        )]);

        let fills = resolve_slide_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert!(
            fills.is_empty(),
            "a direct a:blipFill must suppress solid-fill inheritance entirely: {fills:?}"
        );
    }

    #[test]
    fn resolve_slide_gradient_fills_with_chain_descends_into_groups() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let grad_xml = two_stop_grad_xml();

        let inner = shape_node_with_ph("slide#g#title", Some("title"), None, None);
        let group = ShapeNode::Group(GroupShape {
            id: ObjectId::from_key("slide#g"),
            cnvpr_id: 2,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![inner],
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let slide = tree_of_shapes(vec![group]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(&grad_xml),
        )]);

        let grads = resolve_slide_gradient_fills_with_chain(
            &slide,
            Some(&layout),
            None,
            &theme,
            &map,
            &scheme,
        );
        assert_eq!(grads.len(), 1);
        assert_eq!(grads[0].0, ObjectId::from_key("slide#g#title"));
    }

    #[test]
    fn resolve_slide_strokes_with_chain_inherits_a_placeholder_line_color_from_the_layout() {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4, mapped identity
        let theme = fmt_scheme_theme_tree();

        // Slide: a title placeholder with no line color of its own.
        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            None,
        )]);
        // Layout: the matching title placeholder, with a direct a:ln solidFill.
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(br#"<a:ln><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln>"#),
        )]);

        let strokes = resolve_slide_strokes_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(strokes.len(), 1);
        assert_eq!(strokes[0].0, ObjectId::from_key("slide#title"));
        assert_eq!(
            (
                strokes[0].1.r,
                strokes[0].1.g,
                strokes[0].1.b,
                strokes[0].1.a
            ),
            (0x44, 0x72, 0xC4, 255)
        );
    }

    #[test]
    fn resolve_slide_strokes_with_chain_prefers_the_shapes_own_line_color_over_inherited() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            Some(br#"<a:ln><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#),
        )]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(br#"<a:ln><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln>"#),
        )]);

        let strokes = resolve_slide_strokes_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(strokes.len(), 1);
        assert_eq!(
            (strokes[0].1.r, strokes[0].1.g, strokes[0].1.b),
            (0, 255, 0),
            "the shape's own a:ln solidFill must win over the inherited placeholder line color"
        );
    }

    #[test]
    fn resolve_slide_strokes_with_chain_falls_through_to_master_when_the_layout_placeholder_has_no_line_color(
    ) {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            None,
        )]);
        // Layout has a matching placeholder, but it has no line color of its
        // own -- "skip missing level", same rule the geometry/fill
        // categories use.
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            None,
        )]);
        let master = tree_of_shapes(vec![shape_node_with_ph(
            "master#title",
            Some("title"),
            None,
            Some(br#"<a:ln><a:solidFill><a:srgbClr val="123456"/></a:solidFill></a:ln>"#),
        )]);

        let strokes = resolve_slide_strokes_with_chain(
            &slide,
            Some(&layout),
            Some(&master),
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(strokes.len(), 1);
        assert_eq!(
            (strokes[0].1.r, strokes[0].1.g, strokes[0].1.b),
            (0x12, 0x34, 0x56)
        );
    }

    #[test]
    fn resolve_slide_strokes_with_chain_does_not_fabricate_a_line_color_for_non_placeholder_shapes()
    {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let plain_shape = ShapeNode::Shape(Shape {
            id: ObjectId::from_key("slide#plain"),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::new(),
                at: cr(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let slide = tree_of_shapes(vec![plain_shape]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(br#"<a:ln><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln>"#),
        )]);

        let strokes = resolve_slide_strokes_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert!(
            strokes.is_empty(),
            "a shape with no p:ph link must never inherit a placeholder's line color"
        );
    }

    /// `ln_element_is_bare` must separate "this element states nothing"
    /// from "this element states a property I cannot resolve a colour
    /// from". Getting it backwards in either direction is a visible bug:
    /// too eager and a real `<a:ln w="19050"/>` stops painting, too shy
    /// and a bare `<a:ln/>` keeps painting spurious black.
    #[test]
    fn ln_element_is_bare_separates_an_empty_element_from_a_real_one() {
        for bare in [
            &b"<a:ln/>"[..],
            &b"<a:ln />"[..],
            &b"<a:ln></a:ln>"[..],
            &b"<a:ln>\r\n   </a:ln>"[..],
        ] {
            assert!(
                ln_element_is_bare(bare),
                "{} states no line property at all",
                String::from_utf8_lossy(bare)
            );
        }
        for real in [
            // An attribute is a real authored property ...
            &b"<a:ln w=\"19050\"/>"[..],
            &b"<a:ln cap=\"rnd\"></a:ln>"[..],
            // ... and so is any element child.
            &b"<a:ln><a:noFill/></a:ln>"[..],
            &b"<a:ln><a:prstDash val=\"dash\"/></a:ln>"[..],
            &b"<a:ln><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:ln>"[..],
        ] {
            assert!(
                !ln_element_is_bare(real),
                "{} authors a real line property",
                String::from_utf8_lossy(real)
            );
        }
        // Unreadable/malformed input keeps the pre-existing "a real line
        // exists" answer rather than newly suppressing a line.
        assert!(!ln_element_is_bare(&[0xFF, 0xFE, 0xFD]));
        assert!(!ln_element_is_bare(b"<a:ln"));
    }

    /// `Test_Examples/pptx/poi_aptia.pptx` slide1's "Rectangle 4",
    /// reduced to its load-bearing parts: a non-placeholder text box
    /// whose `p:spPr` is `<a:noFill/><a:ln/>`, with no `p:style`.
    ///
    /// PowerPoint paints no border there. This engine painted a 1px pure
    /// black (0,0,0) rectangle -- `IMPLICIT_LINE_COLOR` -- because the
    /// empty `a:ln` counted as a real line and so took the
    /// authored-but-colourless fallback. 1510 spurious pixels on that one
    /// slide, every one of which now matches PowerPoint.
    ///
    /// The sibling assertion is what keeps this honest: an `a:ln` that
    /// authors a real property but no resolvable colour must STILL get
    /// the implicit fallback. That is the behaviour `IMPLICIT_LINE_COLOR`
    /// exists for, and this change must not have weakened it.
    #[test]
    fn resolve_slide_strokes_with_chain_paints_no_line_for_a_bare_empty_ln() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        // Each element must be its OWN bag entry: `element_local_name`
        // reads only the FIRST element of an entry's bytes, so pushing
        // `<a:noFill/><a:ln/>` as one entry would name it `noFill` and no
        // `a:ln` entry would exist at all -- the stroke resolver would
        // then find no line for a reason that has nothing to do with what
        // this test is about, and pass vacuously.
        let shape_with = |key: &str, ln_xml: &[u8]| {
            let mut bag = UnknownBag::new();
            bag.push(Anchor::AtStart, b"<a:noFill/>".to_vec());
            bag.push(Anchor::AtStart, ln_xml.to_vec());
            ShapeNode::Shape(Shape {
                id: ObjectId::from_key(key),
                cnvpr_id: 1,
                name: String::new(),
                ph: None,
                sp_pr: Some(SpPr {
                    xfrm: None,
                    unknown_attrs: vec![],
                    unknown: bag,
                    at: cr(),
                }),
                body: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::new(),
                at: cr(),
            })
        };

        let bare = tree_of_shapes(vec![shape_with("slide#aptia-rect4", br#"<a:ln/>"#)]);
        let strokes =
            resolve_slide_strokes_with_chain(&bare, None, None, Some(&theme), &map, &scheme);
        assert!(
            strokes.is_empty(),
            "an empty <a:ln/> authors no line property, so nothing may be \
             painted -- got {strokes:?}"
        );

        // A line that carries only GEOMETRY states no colour either, and
        // a real export says so. `Test_Examples/pptx/
        // lo_sd_slide-sections.pptx`'s master draws its watermark and
        // corner logo as `a:custGeom` letterforms with a direct
        // `a:solidFill` and `<a:ln w="12700"><a:miter lim="400000"/>
        // </a:ln>`, no `p:style`. PowerPoint paints those letters solid
        // with no outline at all; this engine outlined every one in
        // implicit black. In the `ww` of `www.` the export has 11.3% of
        // its pixels at the authored `D3D3D3` and **0.0%** dark, against
        // 3.1% and 11.2% here before this narrowed.
        //
        // That measurement contradicts FIX-PLAN-001 2.3 A.1's premise
        // that "real PowerPoint always paints an authored-but-colourless
        // line in an implicit default colour". Across all 3 383
        // ground-truth points, narrowing it improved 9 slides and
        // regressed none, so the premise is not what this corpus shows.
        let real = tree_of_shapes(vec![shape_with(
            "slide#real-colourless-line",
            br#"<a:ln w="19050"/>"#,
        )]);
        let strokes =
            resolve_slide_strokes_with_chain(&real, None, None, Some(&theme), &map, &scheme);
        assert!(
            strokes.is_empty(),
            "<a:ln w=...> states a width, not a colour: it defers to the \
             style chain and paints nothing when that yields nothing -- \
             got {strokes:?}"
        );

        // **The case `IMPLICIT_LINE_COLOR` really exists for**, kept
        // under direct test: a line whose colour IS stated and simply
        // cannot be read by this engine. `a:pattFill` is exactly that --
        // a real `EG_LineFillProperties` choice with no solid colour to
        // extract -- and it must still paint rather than vanish.
        let unreadable = tree_of_shapes(vec![shape_with(
            "slide#unreadable-line-colour",
            br#"<a:ln w="19050"><a:pattFill prst="pct50"/></a:ln>"#,
        )]);
        let strokes =
            resolve_slide_strokes_with_chain(&unreadable, None, None, Some(&theme), &map, &scheme);
        assert_eq!(
            strokes.len(),
            1,
            "a stated-but-unreadable line colour must still take the \
             implicit-default fallback -- got {strokes:?}"
        );
        assert_eq!(
            (
                strokes[0].1.r,
                strokes[0].1.g,
                strokes[0].1.b,
                strokes[0].1.a
            ),
            (
                IMPLICIT_LINE_COLOR.r,
                IMPLICIT_LINE_COLOR.g,
                IMPLICIT_LINE_COLOR.b,
                IMPLICIT_LINE_COLOR.a
            )
        );
    }

    /// `Test_Examples/pptx/poi_customGeo.pptx` slide 15's "Rectangle 7", "8" and "9": translucent rectangles laid over a
    /// screenshot, each authoring `<a:ln><a:headEnd .../><a:tailEnd .../></a:ln>` (geometry only, no colour) under a
    /// `p:style` whose `a:lnRef idx="0"` is ECMA's "no line" slot. PowerPoint draws no outline on them; this engine
    /// painted a 1 px pure black one along every top and bottom edge (rows 237, 253, 254, 270, 371, ... of the
    /// export, each a full-width black row against the export's picture pixels).
    ///
    /// Probed against PowerPoint with `tools/ppt-calibration/gen_line_ref_decks.py` (twelve rectangles, `a:ln`
    /// carrying a width, a dash, a join or only line ends, under no style, `lnRef idx="0"`, `"1"` and `"2"`): every
    /// `idx="0"` box has no outline in the export, whatever the `a:ln` states about geometry, while a green `idx="1"`
    /// or `"2"` box has its green outline at the authored width.
    #[test]
    fn a_style_line_ref_of_index_zero_names_no_colour_so_a_colourless_ln_paints_nothing() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();
        let shape_with = |key: &str, style_idx: u32, ln_xml: &[u8]| {
            let style = format!(
                r#"<p:style><a:lnRef idx="{style_idx}"><a:schemeClr val="accent2"/></a:lnRef></p:style>"#
            );
            let mut sp_pr = UnknownBag::new();
            sp_pr.push(Anchor::AtStart, ln_xml.to_vec());
            ShapeNode::Shape(Shape {
                id: ObjectId::from_key(key),
                cnvpr_id: 1,
                name: String::new(),
                ph: None,
                sp_pr: Some(SpPr {
                    xfrm: None,
                    unknown_attrs: vec![],
                    unknown: sp_pr,
                    at: cr(),
                }),
                body: None,
                unknown_attrs: vec![],
                unknown: bag_with(style.as_bytes()),
                at: cr(),
            })
        };
        let ends: &[u8] = br#"<a:ln><a:headEnd type="none" w="med" len="med"/><a:tailEnd type="none" w="med" len="med"/></a:ln>"#;
        let colourless_lines: [(&str, &[u8]); 4] = [
            ("line ends only", ends),
            ("width only", br#"<a:ln w="38100"/>"#),
            (
                "width and dash",
                br#"<a:ln w="38100"><a:prstDash val="dash"/></a:ln>"#,
            ),
            ("width and join", br#"<a:ln w="38100"><a:round/></a:ln>"#),
        ];
        for (label, ln) in colourless_lines {
            let tree = tree_of_shapes(vec![shape_with("slide#no-line-slot", 0, ln)]);
            let strokes =
                resolve_slide_strokes_with_chain(&tree, None, None, Some(&theme), &map, &scheme);
            assert!(
                strokes.is_empty(),
                "{label}: `lnRef idx=\"0\"` is the \"no line\" slot, so a colourless a:ln has \
                 nothing to draw -- got {strokes:?}"
            );
        }

        // The sibling that must survive: a style slot that DOES name a line, whose colour this engine cannot read
        // (the fixture's idx 2 is a fixed accent3 solid, not a `phClr` one), still takes the implicit fallback.
        let tree = tree_of_shapes(vec![shape_with("slide#unreadable-slot", 2, ends)]);
        let strokes =
            resolve_slide_strokes_with_chain(&tree, None, None, Some(&theme), &map, &scheme);
        assert_eq!(
            strokes,
            vec![(
                ObjectId::from_key("slide#unreadable-slot"),
                IMPLICIT_LINE_COLOR
            )],
            "a non-zero style slot names a real line even when its colour cannot be read"
        );
    }

    #[test]
    fn resolve_slide_strokes_with_chain_descends_into_groups() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let inner = shape_node_with_ph("slide#g#title", Some("title"), None, None);
        let group = ShapeNode::Group(GroupShape {
            id: ObjectId::from_key("slide#g"),
            cnvpr_id: 2,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![inner],
            unknown_attrs: vec![],
            unknown: UnknownBag::new(),
            at: cr(),
        });
        let slide = tree_of_shapes(vec![group]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(br#"<a:ln><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln>"#),
        )]);

        let strokes = resolve_slide_strokes_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(strokes.len(), 1);
        assert_eq!(strokes[0].0, ObjectId::from_key("slide#g#title"));
    }

    /// A fourth instance of the same "narrow condition instead of
    /// any-direct-property" bug family the thirty-eighth run already
    /// fixed twice for fills/gradients, found by deliberately checking
    /// the line/stroke category's own chain resolver for the analogous
    /// gap: a shape with a direct but unsupported `a:ln` fill (a
    /// gradient-stroked outline, real ECMA content -- confirmed on
    /// `poi_backgrounds.pptx` slide2's own "Title 1", `lo_sd_
    /// tdf114848.pptx` slide1's own shape) and a `p:ph` link must not
    /// inherit a placeholder's line color, the same "direct properties
    /// win, even an unsupported direct property" precedence
    /// `shape_has_any_direct_fill` already established for fills. No
    /// real corpus file happens to combine this exact shape with an
    /// ancestor placeholder that has its own resolvable line color (both
    /// real hits checked by hand resolve to zero inherited strokes
    /// either way), so this is a hand-built fixture, same honest
    /// posture the seventeenth/twenty-first runs' own inheritance tests
    /// used when no real file exercised those gaps either.
    ///
    /// **FIX-PLAN-001 \S2.3 update, since superseded**: this shape's own
    /// gradient-stroked `a:ln` is a real, direct line --
    /// [`shape_has_any_real_line`] correctly says so -- so it still must
    /// not inherit the layout's own `accent1` line color. That is
    /// unchanged, and it remains the whole point of this test. What the
    /// line resolves *to* has now moved twice: first to
    /// [`IMPLICIT_LINE_COLOR`] (real PowerPoint never omits an authored
    /// line just because this engine cannot resolve its exact color), and
    /// now to the gradient's own axis-mean color
    /// ([`shape_ln_gradient_mean_color`]). The discriminating assertion is
    /// unchanged in kind either way: the color must come from *this
    /// shape's own* direct property, never from the layout placeholder.
    ///
    /// The expected value is the plain midpoint of the two stops, which is
    /// what [`grad_fill_span_mean_color`] computes when they are authored
    /// at `pos="0"` and `pos="100000"` (no flat lead-in or run-out to
    /// weight either end): `accent1` `(68, 114, 196)` and white
    /// `(255, 255, 255)` average to `(162, 185, 226)`.
    #[test]
    fn resolve_slide_strokes_with_chain_a_direct_unsupported_line_fill_suppresses_inheritance() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let slide = tree_of_shapes(vec![shape_node_with_ph(
            "slide#title",
            Some("title"),
            None,
            Some(
                concat!(
                    r#"<a:ln><a:gradFill><a:gsLst>"#,
                    r#"<a:gs pos="0"><a:schemeClr val="accent1"/></a:gs>"#,
                    r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                    r#"</a:gsLst><a:lin ang="0"/></a:gradFill></a:ln>"#,
                )
                .as_bytes(),
            ),
        )]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#title",
            Some("title"),
            None,
            Some(br#"<a:ln><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln>"#),
        )]);

        let strokes = resolve_slide_strokes_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        let stop_midpoint = ResolvedColor {
            r: 162,
            g: 185,
            b: 226,
            a: 255,
        };
        assert_eq!(
            strokes,
            vec![(ObjectId::from_key("slide#title"), stop_midpoint)],
            "a direct (gradient-stroked) a:ln fill must suppress line-color inheritance \
             -- never the layout's own accent1 (68, 114, 196) -- and must resolve this \
             shape's own gradient to its axis-mean color instead: {strokes:?}"
        );
    }

    /// [`grad_fill_span_mean_color`]'s own integration, on the shape the
    /// plain midpoint would get wrong: a first stop authored at
    /// `pos="25000"` means the first quarter of the axis carries that
    /// stop *flat*, so the mean is `0.625 * c0 + 0.375 * c1`, not
    /// `0.5 * c0 + 0.5 * c1`. Black at 25% and white at 100% give
    /// `0.375 * 255 = 95.625 -> 96`; the plain midpoint would be 128.
    /// This is the whole reason the function integrates rather than
    /// averaging the stop list.
    #[test]
    fn grad_fill_span_mean_color_weights_a_flat_lead_in_by_its_own_width() {
        let (scheme, map) = scheme_and_map();
        let span = concat!(
            r#"<a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="25000"><a:srgbClr val="000000"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="5400000"/></a:gradFill>"#,
        );
        let mean = grad_fill_span_mean_color(span, &map, &scheme).expect("two stops resolve");
        assert_eq!(
            (mean.r, mean.g, mean.b, mean.a),
            (96, 96, 96, 255),
            "a stop at pos=25000 must carry the first quarter of the axis flat"
        );
    }

    /// End stops at `pos="0"`/`pos="100000"` leave no flat lead-in or
    /// run-out to weight either end, so the same integration collapses to
    /// the plain midpoint -- the degenerate case the test above
    /// deliberately is not.
    #[test]
    fn grad_fill_span_mean_color_is_the_plain_midpoint_for_end_to_end_stops() {
        let (scheme, map) = scheme_and_map();
        let span = concat!(
            r#"<a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="0"/></a:gradFill>"#,
        );
        let mean = grad_fill_span_mean_color(span, &map, &scheme).expect("two stops resolve");
        assert_eq!((mean.r, mean.g, mean.b), (128, 128, 128));
    }

    /// The claim in [`grad_fill_span_mean_color`]'s own doc comment that
    /// it never reads `a:lin`/`a:path` -- an axis *direction* cannot
    /// change an axis *mean* -- made checkable. This is
    /// `lo_sd_tdf114848.pptx` slide1 "Subtitle 2"'s real `a:ln` gradient,
    /// which uses `a:path path="rect"` and would therefore resolve
    /// nothing at all through [`parse_gs_lst_and_lin`].
    #[test]
    fn grad_fill_span_mean_color_reads_an_a_path_gradient_that_has_no_a_lin() {
        let (scheme, map) = scheme_and_map();
        let span = concat!(
            r#"<a:gradFill flip="none" rotWithShape="1"><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
            r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
            r#"</a:gsLst><a:path path="rect">"#,
            r#"<a:fillToRect l="50000" t="50000" r="50000" b="50000"/>"#,
            r#"</a:path><a:tileRect/></a:gradFill>"#,
        );
        assert!(
            parse_gs_lst_and_lin(span).is_none(),
            "precondition: this span has no a:lin, so the a:lin reader must decline it"
        );
        let mean = grad_fill_span_mean_color(span, &map, &scheme)
            .expect("the mean needs stops, not an axis");
        assert_eq!((mean.r, mean.g, mean.b), (128, 128, 128));
    }

    /// A single-stop `a:gsLst` is below [`parse_gs_lst`]'s own two-stop
    /// minimum, so this resolves nothing and every caller keeps whatever
    /// behavior it had before -- the "a caller that gets `None` here is in
    /// exactly the state it was in before" contract, made explicit.
    #[test]
    fn grad_fill_span_mean_color_none_below_the_two_stop_minimum() {
        let (scheme, map) = scheme_and_map();
        let span = concat!(
            r#"<a:gradFill><a:gsLst>"#,
            r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
            r#"</a:gsLst><a:lin ang="0"/></a:gradFill>"#,
        );
        assert_eq!(grad_fill_span_mean_color(span, &map, &scheme), None);
    }

    /// The real `lo_sd_tdf114848.pptx` slide1 "Rectangle 3" title run,
    /// verbatim, except that its `<a:schemeClr val="accent2"/>` stops are
    /// spelled as the `C0504D` that deck's own theme resolves `accent2`
    /// to -- identical input to [`apply_color_transforms`] either way, and
    /// it keeps this test free of a scheme fixture.
    ///
    /// `(200, 42, 37)` is the color render paints those glyphs today.
    /// Checked against the PowerPoint COM ground truth: PowerPoint's own
    /// ramp over the same glyphs runs `(222, 50, 44)` at the cap height
    /// down to `(150, 28, 25)` at the baseline, so this flat mean sits
    /// inside the authored range -- which is the entire claim the
    /// approximation makes. Before this tier existed the run resolved no
    /// color at all and painted the terminal black default.
    #[test]
    fn run_direct_gradient_mean_color_reads_the_real_tdf114848_wordart_title_run() {
        let (scheme, map) = scheme_and_map();
        let bag = bag_with(
            concat!(
                r#"<a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="25000"><a:srgbClr val="C0504D">"#,
                r#"<a:satMod val="155000"/></a:srgbClr></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="C0504D">"#,
                r#"<a:shade val="45000"/><a:satMod val="165000"/></a:srgbClr></a:gs>"#,
                r#"</a:gsLst><a:lin ang="5400000"/></a:gradFill>"#,
            )
            .as_bytes(),
        );
        let mean = run_direct_gradient_mean_color(&bag, &map, &scheme).expect("resolves");
        assert_eq!(
            (mean.r, mean.g, mean.b, mean.a),
            (200, 42, 37, 255),
            "the WordArt title's gradient text fill must resolve red, not black"
        );
    }

    /// A run with an `a:ln` (a text outline) and an `a:effectLst` but no
    /// `a:gradFill` of its own resolves nothing here -- the bag lookup
    /// must key on the `a:gradFill` entry specifically, not on "this run
    /// has some fill-shaped child somewhere". The `a:ln` below carries its
    /// own nested `a:solidFill`, exactly the shape that would trip a
    /// whole-bag color scan.
    #[test]
    fn run_direct_gradient_mean_color_none_for_a_run_with_only_an_outline() {
        let (scheme, map) = scheme_and_map();
        let bag = bag_with(
            concat!(
                r#"<a:ln w="18415" cmpd="sng"><a:solidFill>"#,
                r#"<a:srgbClr val="FFFFFF"/></a:solidFill></a:ln>"#,
            )
            .as_bytes(),
        );
        assert_eq!(run_direct_gradient_mean_color(&bag, &map, &scheme), None);
    }

    /// [`shape_ln_gradient_mean_color`]'s own deliberate `None`: a
    /// gradient-stroked `a:ln` whose stops are *all* fully transparent
    /// stays classified by [`shape_ln_is_fully_transparent`] one level up
    /// ("the document says this line is not visible"), rather than
    /// becoming a transparent stroke entry in tables that had no entry at
    /// all. This is what keeps `lo_sd_tdf149588_transparentSolidFill.pptx`
    /// rendering byte-identically.
    #[test]
    fn shape_ln_gradient_mean_color_none_for_an_all_transparent_gradient() {
        let (scheme, map) = scheme_and_map();
        let sp_pr = bag_with(
            br#"<a:ln w="152400" cap="rnd"><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="accent1"><a:alpha val="0"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="accent1"><a:alpha val="0"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill></a:ln>"#,
        );
        assert_eq!(shape_ln_gradient_mean_color(&sp_pr, &map, &scheme), None);
        assert!(
            shape_ln_is_fully_transparent(&sp_pr, &map, &scheme),
            "and the predicate that does classify it still does"
        );
    }

    /// `EG_LineFillProperties` is a choice group with exactly one member,
    /// so an `a:ln` whose `a:solidFill` genuinely comes first is a solid
    /// line -- this reader must decline it and leave it to
    /// [`shape_line_solid_fill`], the mirror of that function's own
    /// gradient guard.
    #[test]
    fn shape_ln_gradient_mean_color_none_when_solid_fill_comes_first() {
        let (scheme, map) = scheme_and_map();
        let sp_pr = bag_with(
            concat!(
                r#"<a:ln><a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#,
                r#"<a:gradFill><a:gsLst>"#,
                r#"<a:gs pos="0"><a:srgbClr val="000000"/></a:gs>"#,
                r#"<a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs>"#,
                r#"</a:gsLst><a:lin ang="0"/></a:gradFill></a:ln>"#,
            )
            .as_bytes(),
        );
        assert_eq!(shape_ln_gradient_mean_color(&sp_pr, &map, &scheme), None);
    }

    /// `ShapeNode::Picture`'s own placeholder-chain line-color inheritance
    /// -- `resolve_slide_strokes_with_chain`'s `Picture` arm is a
    /// deliberate structural mirror of the `Shape`/`Connector` arm just
    /// above (own line wins; absent that, walk layout then master via the
    /// shared `p:sp`-candidate `resolve_placeholder_property` machinery
    /// `Picture::ph` reuses -- see that field's own doc comment for why a
    /// picture placeholder's *candidate* in the layout/master is always a
    /// `p:sp`, never a `p:pic`).
    #[test]
    fn resolve_slide_strokes_with_chain_inherits_a_placeholder_line_color_from_the_layout_for_a_picture(
    ) {
        let (scheme, map) = scheme_and_map(); // accent1 = 4472C4, mapped identity
        let theme = fmt_scheme_theme_tree();

        // Slide: a picture placeholder with no line color of its own.
        let slide = tree_of_shapes(vec![picture_node_with_ph(
            "slide#pic",
            Some("pic"),
            None,
            None,
        )]);
        // Layout: the matching placeholder (a p:sp prompt, per Picture::ph's
        // own doc comment), with a direct a:ln solidFill.
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#pic",
            Some("pic"),
            None,
            Some(br#"<a:ln><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln>"#),
        )]);

        let strokes = resolve_slide_strokes_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(
            strokes.len(),
            1,
            "the picture inherits the layout placeholder's line color: {strokes:?}"
        );
        assert_eq!(strokes[0].0, ObjectId::from_key("slide#pic"));
        assert_eq!(
            (strokes[0].1.r, strokes[0].1.g, strokes[0].1.b),
            (0x44, 0x72, 0xC4)
        );
    }

    #[test]
    fn resolve_slide_strokes_with_chain_prefers_a_pictures_own_line_color_over_inherited() {
        let (scheme, map) = scheme_and_map();
        let theme = fmt_scheme_theme_tree();

        let slide = tree_of_shapes(vec![picture_node_with_ph(
            "slide#pic",
            Some("pic"),
            None,
            Some(br#"<a:ln><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:ln>"#),
        )]);
        let layout = tree_of_shapes(vec![shape_node_with_ph(
            "layout#pic",
            Some("pic"),
            None,
            Some(br#"<a:ln><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln>"#),
        )]);

        let strokes = resolve_slide_strokes_with_chain(
            &slide,
            Some(&layout),
            None,
            Some(&theme),
            &map,
            &scheme,
        );
        assert_eq!(strokes.len(), 1);
        assert_eq!(
            (strokes[0].1.r, strokes[0].1.g, strokes[0].1.b),
            (0, 255, 0),
            "the picture's own a:ln solidFill must win over the inherited placeholder line color"
        );
    }

    /// `a:blipFill/a:blip/a:alphaModFix@amt` on a shape's own `p:spPr`,
    /// the exact XML `Test_Examples/pptx/poi_backgrounds.pptx` slide3's
    /// "Isosceles Triangle 3" authors. Pct1000, so `52000` is 52%.
    #[test]
    fn shape_blip_fill_alpha_mod_fix_reads_the_authored_amt() {
        let mut bag = UnknownBag::new();
        bag.push(
            Anchor::AtStart,
            br#"<a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId3"><a:alphaModFix amt="52000"/></a:blip><a:srcRect/><a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/></a:blipFill>"#.to_vec(),
        );
        assert_eq!(shape_blip_fill_alpha_mod_fix(&bag), Some(52_000));
    }

    /// The overwhelmingly common case, and the one that must stay a
    /// no-op: a blip fill with no `a:alphaModFix` at all paints fully
    /// opaque. `None` here is what the caller turns into
    /// `ImageCrop::NONE.alpha_pct1000` (`100_000`), so a wrong `Some(0)`
    /// would make every ordinary picture-filled shape invisible.
    #[test]
    fn shape_blip_fill_alpha_mod_fix_is_none_without_the_element() {
        let mut bag = UnknownBag::new();
        bag.push(
            Anchor::AtStart,
            br#"<a:blipFill><a:blip r:embed="rId2"/><a:tile tx="0" ty="0"/></a:blipFill>"#.to_vec(),
        );
        assert_eq!(shape_blip_fill_alpha_mod_fix(&bag), None);
    }

    /// `<a:alphaModFix/>` with no `amt`: ECMA leaves the attribute
    /// defaulted, and a defaulted `CT_Percentage` here is 100% -- exactly
    /// the no-op `None` already means. `poi_bug68703.pptx`'s own
    /// slideMaster logo authors precisely this bare form, so the case is
    /// real corpus XML, not a hypothetical.
    #[test]
    fn shape_blip_fill_alpha_mod_fix_is_none_for_a_bare_element_with_no_amt() {
        let mut bag = UnknownBag::new();
        bag.push(
            Anchor::AtStart,
            br#"<a:blipFill><a:blip r:embed="rId4"><a:alphaModFix/></a:blip><a:stretch/></a:blipFill>"#.to_vec(),
        );
        assert_eq!(shape_blip_fill_alpha_mod_fix(&bag), None);
    }

    /// A negative `amt` is not a percentage; reject it rather than
    /// letting it reach the paint side, the same posture
    /// `xenon_model::lift::mine_blip_alpha_mod_fix` takes for a `p:pic`.
    #[test]
    fn shape_blip_fill_alpha_mod_fix_rejects_a_negative_amt() {
        let mut bag = UnknownBag::new();
        bag.push(
            Anchor::AtStart,
            br#"<a:blipFill><a:blip r:embed="rId3"><a:alphaModFix amt="-1"/></a:blip></a:blipFill>"#.to_vec(),
        );
        assert_eq!(shape_blip_fill_alpha_mod_fix(&bag), None);
    }

    /// The scoping guard: `a:alphaModFix` is a member of the *blip's*
    /// own `EG_ColorTransform` group. A same-named element that is a
    /// sibling of `a:blip` rather than a child of it is not one, and
    /// must not be mistaken for one -- otherwise a shape that authored
    /// no opacity at all would paint translucent.
    #[test]
    fn shape_blip_fill_alpha_mod_fix_ignores_an_element_outside_the_blips_own_span() {
        let mut bag = UnknownBag::new();
        bag.push(
            Anchor::AtStart,
            br#"<a:blipFill><a:blip r:embed="rId3"/><a:alphaModFix amt="52000"/></a:blipFill>"#
                .to_vec(),
        );
        assert_eq!(shape_blip_fill_alpha_mod_fix(&bag), None);
    }

    /// No `a:blipFill` in the bag at all (a solid-filled shape): `None`,
    /// never a fabricated value.
    #[test]
    fn shape_blip_fill_alpha_mod_fix_is_none_without_a_blip_fill() {
        let mut bag = UnknownBag::new();
        bag.push(
            Anchor::AtStart,
            br#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#.to_vec(),
        );
        assert_eq!(shape_blip_fill_alpha_mod_fix(&bag), None);
    }

    /// The background half of the same `a:alphaModFix` read, on the exact
    /// `p:bg/p:bgPr/a:blipFill` XML `poi_bug68703.pptx`'s own
    /// `slideMaster1` authors -- `amt="46000"` plus a bare `<a:lum/>`
    /// sibling inside the same `a:blip`, which must not confuse the scan.
    #[test]
    fn bg_blip_fill_alpha_mod_fix_reads_the_authored_amt() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId3">
               <a:alphaModFix amt="46000"/><a:lum/></a:blip><a:srcRect/>
               <a:stretch><a:fillRect t="34000" b="11000"/></a:stretch>
               </a:blipFill><a:effectLst/></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_fill_alpha_mod_fix(&parse_bytes(&xml)), Some(46_000));
    }

    /// A background blip fill with no `a:alphaModFix` at all -- the
    /// overwhelmingly common case, and the one that must stay a no-op.
    #[test]
    fn bg_blip_fill_alpha_mod_fix_is_none_without_the_element() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill rotWithShape="1"><a:blip r:embed="rId2"/>
               <a:tile tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl"/>
               </a:blipFill><a:effectLst/></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_fill_alpha_mod_fix(&parse_bytes(&xml)), None);
    }

    /// Same scoping guard the shape-side reader has: an `a:alphaModFix`
    /// that is a sibling of `a:blip` rather than a child of it is not a
    /// member of the blip's own `EG_ColorTransform` group and must not
    /// count -- otherwise a background that authored no opacity would
    /// paint translucent across the whole canvas.
    #[test]
    fn bg_blip_fill_alpha_mod_fix_ignores_an_element_outside_the_blips_own_span() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/>
               <a:alphaModFix amt="46000"/></a:blipFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_fill_alpha_mod_fix(&parse_bytes(&xml)), None);
    }

    /// A solid-color background reaches no blip fill at all: `None`,
    /// never a fabricated opacity.
    #[test]
    fn bg_blip_fill_alpha_mod_fix_is_none_for_a_solid_fill_background() {
        let xml = sld_with_bg(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:bgPr></p:bg>"#,
        );
        assert_eq!(bg_blip_fill_alpha_mod_fix(&parse_bytes(&xml)), None);
    }

    /// The Office theme's own third effect style, as `gen_3d_decks.py`'s `theme3d.pptx` carries it: a shadow, the `threePt` rig turned 20 degrees and
    /// a 5 pt x 2 pt circle bevel.
    fn theme_with_a_3d_effect_style() -> RawTree {
        const THEME: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="t">
  <a:themeElements>
    <a:fmtScheme name="t">
      <a:effectStyleLst>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst><a:outerShdw blurRad="40000" dist="23000" dir="5400000" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="35000"/></a:srgbClr></a:outerShdw></a:effectLst><a:scene3d><a:camera prst="orthographicFront"><a:rot lat="0" lon="0" rev="0"/></a:camera><a:lightRig rig="threePt" dir="t"><a:rot lat="0" lon="0" rev="1200000"/></a:lightRig></a:scene3d><a:sp3d><a:bevelT w="63500" h="25400"/></a:sp3d></a:effectStyle>
      </a:effectStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;
        RawTree::parse(THEME, &XmlLimits::default()).expect("parses")
    }

    fn bag_of(entries: &[&[u8]]) -> UnknownBag {
        let mut bag = UnknownBag::new();
        for bytes in entries {
            bag.push(xenon_xml::emit::Anchor::AtEnd, bytes.to_vec());
        }
        bag
    }

    const FRONT: &str = r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="chilly" dir="t"/></a:scene3d>"#;

    /// What each part of the markup becomes -- every one of them measured on PowerPoint's own exports (`gen_3d_decks.py`).
    #[test]
    fn shape3d_from_markup_reads_the_rig_its_turn_the_material_and_the_bevel() {
        // the scene alone lights the shape, in the default material, with no bevel
        let plain = shape3d_from_markup(FRONT, None).expect("lit");
        assert_eq!(plain.rig, LightRig::from_name("chilly").unwrap());
        assert_eq!(plain.material, SurfaceMaterial::default_material());
        assert_eq!((plain.rig_turn_60kdeg, plain.bevel), (0, None));
        // `customGeo` slide 47's header boxes, verbatim
        let header = shape3d_from_markup(FRONT, Some(r#"<a:sp3d prstMaterial="translucentPowder"><a:bevelT w="127000" h="25400" prst="softRound"/></a:sp3d>"#)).expect("lit");
        assert_eq!(
            header.material,
            SurfaceMaterial::from_name("translucentPowder").unwrap()
        );
        assert_eq!(
            header.bevel,
            Some(Bevel3d {
                preset: BevelPreset::from_name("softRound").unwrap(),
                width_emu: 127_000,
                height_emu: 25_400
            })
        );
        // a bevel that says nothing is the circle, 6 pt by 6 pt; a bottom bevel alone is no top bevel; an empty `a:sp3d` is the default material
        let bare = shape3d_from_markup(FRONT, Some("<a:sp3d><a:bevelT/></a:sp3d>")).expect("lit");
        assert_eq!(
            bare.bevel,
            Some(Bevel3d {
                preset: BevelPreset::default_preset(),
                width_emu: 76_200,
                height_emu: 76_200
            })
        );
        assert_eq!(
            shape3d_from_markup(FRONT, Some(r#"<a:sp3d><a:bevelB w="1" h="1"/></a:sp3d>"#))
                .expect("lit")
                .bevel,
            None
        );
        assert_eq!(shape3d_from_markup(FRONT, Some("<a:sp3d/>")), Some(plain));
        assert_eq!(
            shape3d_from_markup(
                FRONT,
                Some(r#"<a:sp3d><a:bevelT w="0" h="25400"/></a:sp3d>"#)
            )
            .expect("lit")
            .bevel,
            None
        );
        // the rig's `dir` is an eighth of a turn a step, clockwise from `t`; its own `rev` adds to it; `lat` and `lon` are read as zero
        let turned = |dir: &str, rot: &str| {
            shape3d_from_markup(&format!(r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="{dir}">{rot}</a:lightRig></a:scene3d>"#), None)
                .expect("lit")
                .rig_turn_60kdeg
        };
        assert_eq!(turned("t", ""), 0);
        assert_eq!(turned("r", ""), 5_400_000);
        assert_eq!(turned("b", ""), 10_800_000);
        assert_eq!(turned("l", ""), 16_200_000);
        assert_eq!(turned("tl", ""), 18_900_000);
        assert_eq!(
            turned("t", r#"<a:rot lat="0" lon="0" rev="1200000"/>"#),
            1_200_000
        );
        assert_eq!(
            turned("l", r#"<a:rot lat="0" lon="0" rev="5400000"/>"#),
            0,
            "a whole turn is no turn"
        );
        assert_eq!(
            turned("t", r#"<a:rot lat="1800000" lon="600000" rev="0"/>"#),
            0
        );
    }

    /// What is NOT a lit surface seen from the front: another camera, a turned camera, a rig or a material PowerPoint does not have, the wireframe.
    #[test]
    fn shape3d_from_markup_declines_what_is_not_a_front_view_of_a_lit_surface() {
        let scene = |camera: &str| {
            format!(
                r#"<a:scene3d>{camera}<a:lightRig rig="threePt" dir="t"><a:rot lat="0" lon="0" rev="1200000"/></a:lightRig></a:scene3d>"#
            )
        };
        assert!(shape3d_from_markup(&scene(r#"<a:camera prst="orthographicFront"><a:rot lat="0" lon="0" rev="0"/></a:camera>"#), None).is_some(), "an unturned camera, as the Office theme writes it");
        assert_eq!(
            shape3d_from_markup(&scene(r#"<a:camera prst="isometricRightUp"/>"#), None),
            None
        );
        assert_eq!(
            shape3d_from_markup(&scene(r#"<a:camera prst="perspectiveFront"/>"#), None),
            None
        );
        assert_eq!(
            shape3d_from_markup(
                &scene(
                    r#"<a:camera prst="orthographicFront"><a:rot lat="0" lon="5400000" rev="0"/></a:camera>"#
                ),
                None
            ),
            None
        );
        assert_eq!(
            shape3d_from_markup(
                r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="disco" dir="t"/></a:scene3d>"#,
                None
            ),
            None
        );
        assert_eq!(
            shape3d_from_markup(
                r#"<a:scene3d><a:camera prst="orthographicFront"/></a:scene3d>"#,
                None
            ),
            None,
            "no rig at all"
        );
        assert_eq!(
            shape3d_from_markup(
                FRONT,
                Some(r#"<a:sp3d extrusionH="1828800" prstMaterial="legacyWireframe"/>"#)
            ),
            None
        );
        assert_eq!(
            shape3d_from_markup(FRONT, Some(r#"<a:sp3d prstMaterial="cheese"/>"#)),
            None
        );
    }

    /// `a:scene3d` and `a:sp3d` are inherited from the theme's effect style SEPARATELY, and an effect list of the shape's own takes neither away: the
    /// nine boxes of `theme3d.pptx`, as PowerPoint draws them.
    #[test]
    fn resolve_shape_3d_inherits_the_scene_and_the_surface_separately_from_the_theme() {
        let theme = theme_with_a_3d_effect_style();
        const STYLE_3: &[u8] = br#"<p:style><a:lnRef idx="0"><a:srgbClr val="000000"/></a:lnRef><a:fillRef idx="0"><a:srgbClr val="000000"/></a:fillRef><a:effectRef idx="3"><a:srgbClr val="000000"/></a:effectRef><a:fontRef idx="minor"><a:srgbClr val="000000"/></a:fontRef></p:style>"#;
        let styled = bag_of(&[STYLE_3]);
        let office = Shape3dPaint {
            rig: LightRig::from_name("threePt").unwrap(),
            rig_turn_60kdeg: 1_200_000,
            material: SurfaceMaterial::default_material(),
            bevel: Some(Bevel3d {
                preset: BevelPreset::default_preset(),
                width_emu: 63_500,
                height_emu: 25_400,
            }),
        };
        // nothing of its own: the theme's light and bevel
        assert_eq!(
            resolve_shape_3d(&styled, &bag_of(&[]), Some(&theme)),
            Some(office)
        );
        // an effect list of its own, empty or not, changes neither
        assert_eq!(
            resolve_shape_3d(&styled, &bag_of(&[b"<a:effectLst/>"]), Some(&theme)),
            Some(office)
        );
        // a scene of its own: its light, the theme's bevel
        let own_scene = resolve_shape_3d(&styled, &bag_of(&[br#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="harsh" dir="t"/></a:scene3d>"#]), Some(&theme)).expect("lit");
        assert_eq!(
            (own_scene.rig, own_scene.rig_turn_60kdeg, own_scene.bevel),
            (LightRig::from_name("harsh").unwrap(), 0, office.bevel)
        );
        // a surface of its own: the theme's light, its bevel and material
        let own_surface = resolve_shape_3d(&styled, &bag_of(&[br#"<a:sp3d prstMaterial="plastic"><a:bevelT w="190500" h="76200" prst="angle"/></a:sp3d>"#]), Some(&theme)).expect("lit");
        assert_eq!(
            (own_surface.rig, own_surface.rig_turn_60kdeg),
            (office.rig, 1_200_000)
        );
        assert_eq!(
            own_surface.material,
            SurfaceMaterial::from_name("plastic").unwrap()
        );
        assert_eq!(
            own_surface.bevel.map(|b| (b.preset, b.width_emu)),
            Some((BevelPreset::from_name("angle").unwrap(), 190_500))
        );
        // an EMPTY surface of its own takes the theme's bevel away and leaves the lit face
        assert_eq!(
            resolve_shape_3d(&styled, &bag_of(&[b"<a:sp3d/>"]), Some(&theme)),
            Some(Shape3dPaint {
                bevel: None,
                ..office
            })
        );
        // a style slot without 3-D, no style at all, no theme: nothing -- and a surface with no scene anywhere is inert
        const STYLE_2: &[u8] = br#"<p:style><a:lnRef idx="0"><a:srgbClr val="000000"/></a:lnRef><a:fillRef idx="0"><a:srgbClr val="000000"/></a:fillRef><a:effectRef idx="2"><a:srgbClr val="000000"/></a:effectRef><a:fontRef idx="minor"><a:srgbClr val="000000"/></a:fontRef></p:style>"#;
        assert_eq!(
            resolve_shape_3d(&bag_of(&[STYLE_2]), &bag_of(&[]), Some(&theme)),
            None
        );
        assert_eq!(
            resolve_shape_3d(&bag_of(&[]), &bag_of(&[]), Some(&theme)),
            None
        );
        assert_eq!(resolve_shape_3d(&styled, &bag_of(&[]), None), None);
        assert_eq!(
            resolve_shape_3d(
                &bag_of(&[]),
                &bag_of(&[
                    br#"<a:sp3d prstMaterial="plastic"><a:bevelT w="190500" h="76200"/></a:sp3d>"#
                ]),
                Some(&theme)
            ),
            None
        );
        // a scene of its own needs no theme
        assert!(resolve_shape_3d(&bag_of(&[]), &bag_of(&[FRONT.as_bytes()]), None).is_some());
    }
}
