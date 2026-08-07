//! CO-REQ-9: the synthetic fixture generator.
//!
//! spec13.tex's CO-REQ-9 asks for "a seeded, deterministic generator
//! producing decks over the layout grid: slide counts {1, 20, 200, 500};
//! shape densities; text scripts (Latin/RTL/CJK/Devanagari mixes); autofit
//! permutations; group nesting; theme/override permutations; animation
//! trees over the typed set + exotics; malformed variants (each SPEC-14
//! fuzz-seed class). Same seed => byte-identical fixture."
//!
//! This module implements a real slice of that axis grid, not the whole
//! thing -- see [`FixtureSpec`]'s own doc comment for exactly which axes
//! are covered and which are honestly still open. What *is* here:
//!
//! - **slide count**: any `u32 >= 1` (the {1, 20, 200, 500} presets are
//!   just specific values of this parameter -- see `tests/generator.rs`
//!   for a test that actually drives all four);
//! - **shape density**: [`Density`] scales shapes-per-slide;
//! - **text scripts**: [`Script`] selects real Latin/Arabic (RTL)/Chinese
//!   (CJK)/Devanagari/mixed vocabulary, not just an ignored label -- see
//!   the `*_WORDS` tables;
//! - **group nesting**: `group_nesting_depth` wraps a slide's non-title
//!   shapes in that many nested `<p:grpSp>` levels;
//! - **theme/override permutation**: [`FixtureSpec::theme_variant`] seeds
//!   a distinct accent-color theme per fixture, and every third slide
//!   flips its `<p:clrMapOvr>` from `<a:masterClrMapping/>` to a real
//!   `<a:overrideClrMapping>` -- a genuine structural permutation, not a
//!   cosmetic label;
//! - **autofit permutations**: [`FixtureSpec::autofit`] selects one of
//!   [`Autofit::None`]/[`Autofit::Shrink`]/[`Autofit::Resize`], threaded
//!   into every real text body's own `<a:bodyPr>` -- the slide title and
//!   every generated `TextBox` shape (see [`Autofit`]'s own doc comment
//!   for exactly which OOXML child each variant emits, and why the
//!   empty-bodied `AutoShape` shapes are deliberately left unaffected).
//!
//! What is **not** here (left for a future slice, flagged rather than
//! silently skipped): animation trees (no `<p:timing>` at all), and
//! malformed variants (the SPEC-14 fuzz-seed classes -- this generator
//! only ever emits well-formed OOXML). PowerPoint capture / oracle
//! runners (CO-REQ-10/11) are explicitly out of scope for this
//! environment (no licensed Windows PowerPoint install here).

use crate::rng::Rng;
use crate::zip_writer::{write_zip, ZipEntry};

// --------------------------------------------------------------- scripts

/// Plain, common nouns -- not creative or copyrighted text, chosen purely
/// for genuine, correctly-blocked Unicode codepoints in each script so a
/// generated fixture's text really does exercise that script's shaping
/// path, rather than silently falling back to Latin regardless of the
/// caller's choice.
const LATIN_WORDS: &[&str] = &[
    "harbor", "signal", "cobalt", "ledger", "summit", "canopy", "meridian", "ember",
];
/// Arabic (right-to-left): book, city, sun, sea, mountain, star.
const RTL_WORDS: &[&str] = &["كتاب", "مدينة", "شمس", "بحر", "جبل", "نجمة"];
/// Chinese (CJK Unified Ideographs): book, city, sun, sea, mountain, star.
const CJK_WORDS: &[&str] = &["书", "城市", "太阳", "大海", "高山", "星星"];
/// Hindi (Devanagari): book, city, sun, sea, mountain, star.
const DEVANAGARI_WORDS: &[&str] = &["किताब", "शहर", "सूरज", "समुद्र", "पहाड़", "तारा"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Latin,
    Rtl,
    Cjk,
    Devanagari,
    /// Rotates through all four scripts by slot index -- the "mixes" half
    /// of CO-REQ-9's "text scripts (Latin/RTL/CJK/Devanagari mixes)".
    Mixed,
}

impl Script {
    fn word(self, slot: usize) -> &'static str {
        match self {
            Script::Latin => LATIN_WORDS[slot % LATIN_WORDS.len()],
            Script::Rtl => RTL_WORDS[slot % RTL_WORDS.len()],
            Script::Cjk => CJK_WORDS[slot % CJK_WORDS.len()],
            Script::Devanagari => DEVANAGARI_WORDS[slot % DEVANAGARI_WORDS.len()],
            Script::Mixed => match slot % 4 {
                0 => LATIN_WORDS[slot % LATIN_WORDS.len()],
                1 => RTL_WORDS[slot % RTL_WORDS.len()],
                2 => CJK_WORDS[slot % CJK_WORDS.len()],
                _ => DEVANAGARI_WORDS[slot % DEVANAGARI_WORDS.len()],
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Density {
    Sparse,
    Medium,
    Dense,
}

/// CO-REQ-9's "autofit permutations" axis: which `<a:bodyPr>` autofit
/// child, if any, every real text body in the fixture carries.
///
/// Applied uniformly to the slide title and every generated `TextBox`
/// shape (both carry real `<a:t>` text runs); deliberately **not** applied
/// to the empty-bodied `AutoShape` shapes (`<p:txBody><a:bodyPr/><a:p/>`,
/// no text at all) -- PowerPoint schema-permits an autofit child there
/// too, but shrink-to-fit/resize-to-fit are meaningless on a body with no
/// text to measure, so leaving those bodies alone keeps the axis a real,
/// attributable permutation rather than noise on shapes it can't affect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autofit {
    /// No autofit child element at all -- today's pre-existing baseline.
    /// Every caller that predates this axis (and every existing test that
    /// does not care about it) uses this value and gets byte-identical
    /// output to before this axis existed: `<a:bodyPr wrap="square"/>`,
    /// self-closed, exactly as it always was.
    None,
    /// `<a:normAutofit fontScale="62500" lnSpcReduction="20000"/>` --
    /// PowerPoint's "Shrink text on overflow". The two attribute values
    /// are fixed constants (a real, valid, non-default `Pct1000` pair --
    /// 62.5% font scale, 20% line-spacing reduction) rather than randomly
    /// varied: CO-REQ-9's own acceptance bar is determinism and structural
    /// correctness, not attribute-value diversity, and a fixed pair keeps
    /// every consuming test's expected value a literal constant instead of
    /// a seed-derived one.
    Shrink,
    /// `<a:spAutoFit/>` -- PowerPoint's "Resize shape to fit text".
    Resize,
}

impl Autofit {
    /// The `<a:bodyPr>` autofit child XML for this variant, or the empty
    /// string for [`Autofit::None`] (see `text_box_xml`'s own handling of
    /// the empty case, which keeps the tag self-closed rather than opening
    /// an empty `<a:bodyPr wrap="square"></a:bodyPr>` pair).
    fn child_xml(self) -> &'static str {
        match self {
            Autofit::None => "",
            Autofit::Shrink => r#"<a:normAutofit fontScale="62500" lnSpcReduction="20000"/>"#,
            Autofit::Resize => "<a:spAutoFit/>",
        }
    }
}

impl Density {
    pub fn shape_count(self) -> u32 {
        match self {
            Density::Sparse => 1,
            Density::Medium => 4,
            Density::Dense => 9,
        }
    }
}

// ----------------------------------------------------------------- shapes

#[derive(Debug, Clone)]
pub enum ShapeKind {
    TextBox {
        text: String,
    },
    AutoShape {
        preset: &'static str,
        color_hex: String,
    },
}

const PRESETS: &[&str] = &[
    "rect",
    "ellipse",
    "roundRect",
    "triangle",
    "diamond",
    "pentagon",
    "hexagon",
    "star5",
];

#[derive(Debug, Clone)]
pub struct ShapeSpec {
    pub id: u32,
    pub kind: ShapeKind,
    pub x: i64,
    pub y: i64,
    pub cx: i64,
    pub cy: i64,
}

impl ShapeSpec {
    /// `autofit` applies only to the `TextBox` variant -- see [`Autofit`]'s
    /// own doc comment for why `AutoShape`'s empty body is left alone.
    pub fn to_xml(&self, autofit: Autofit) -> String {
        match &self.kind {
            ShapeKind::TextBox { text } => {
                text_box_xml(self.id, self.x, self.y, self.cx, self.cy, text, autofit)
            }
            ShapeKind::AutoShape { preset, color_hex } => {
                auto_shape_xml(self.id, preset, self.x, self.y, self.cx, self.cy, color_hex)
            }
        }
    }
}

fn build_shape(rng: &mut Rng, id: u32, index: u32, word: &str) -> ShapeSpec {
    let col = i64::from(index % 4);
    let row = i64::from(index / 4);
    let x = 400_000 + col * 1_900_000;
    let y = 400_000 + row * 2_000_000;
    let (cx, cy) = (1_600_000, 1_600_000);
    if index.is_multiple_of(2) {
        ShapeSpec {
            id,
            kind: ShapeKind::TextBox {
                text: word.to_string(),
            },
            x,
            y,
            cx,
            cy,
        }
    } else {
        let hue = rng.next_range(360) as f64;
        let preset = PRESETS[rng.next_index(PRESETS.len())];
        ShapeSpec {
            id,
            kind: ShapeKind::AutoShape {
                preset,
                color_hex: hsl_to_hex(hue, 0.6, 0.5),
            },
            x,
            y,
            cx,
            cy,
        }
    }
}

// ------------------------------------------------------------ slide plan

/// One slide's content plan before XML rendering.
///
/// `set_title` and `set_theme_override` are **overwriting** setters (the
/// second call replaces the first, it does not accumulate) -- see
/// `tests/generator.rs`'s
/// `setting_the_title_twice_keeps_only_the_second_call`, which exists
/// specifically to catch the "overwriting an already-populated value" bug
/// class this project's standing rules call out (a generator that
/// accidentally *pushed* a new title onto a list instead of replacing the
/// field would silently emit two `<a:t>` runs, both surviving into the
/// fixture).
#[derive(Debug, Clone, Default)]
pub struct SlidePlan {
    pub title: Option<String>,
    pub shapes: Vec<ShapeSpec>,
    pub theme_override: bool,
}

impl SlidePlan {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_title(&mut self, text: impl Into<String>) -> &mut Self {
        self.title = Some(text.into());
        self
    }

    /// Appends a shape. Unlike `set_title`, this is deliberately
    /// accumulating -- a slide legitimately holds many shapes -- but order
    /// matters: shapes render in the exact order they were added (see
    /// `tests/generator.rs`'s
    /// `shapes_render_in_insertion_order_not_reordered`).
    pub fn add_shape(&mut self, shape: ShapeSpec) -> &mut Self {
        self.shapes.push(shape);
        self
    }

    pub fn set_theme_override(&mut self, on: bool) -> &mut Self {
        self.theme_override = on;
        self
    }
}

/// Renders one `<p:sld>` document: the title (if set) first, then every
/// shape in insertion order, the shapes wrapped in `group_nesting_depth`
/// nested `<p:grpSp>` levels (0 = flat, no group at all). `autofit` is
/// threaded into the title's and every `TextBox` shape's own `<a:bodyPr>`
/// (see [`Autofit`]'s own doc comment).
pub fn render_slide_xml(plan: &SlidePlan, group_nesting_depth: u32, autofit: Autofit) -> String {
    let mut next_id = 2u32;
    let mut top_level = String::new();

    if let Some(title) = &plan.title {
        top_level.push_str(&text_box_xml(
            next_id, 685_800, 685_800, 8_000_000, 900_000, title, autofit,
        ));
        next_id += 1;
    }

    let mut shapes_xml = String::new();
    for shape in &plan.shapes {
        shapes_xml.push_str(&shape.to_xml(autofit));
    }
    top_level.push_str(&wrap_in_groups(&shapes_xml, group_nesting_depth, next_id));

    let clr_map_ovr = if plan.theme_override {
        r#"<p:clrMapOvr><a:overrideClrMapping bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent2" accent2="accent1" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>"#
    } else {
        r#"<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>"#
    };

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
    <p:grpSpPr/>
    {top_level}
  </p:spTree></p:cSld>
  {clr_map_ovr}
</p:sld>"#
    )
}

/// Wraps `inner_xml` in `depth` nested `<p:grpSp>` group shapes (innermost
/// first, so `depth == 0` returns `inner_xml` unchanged). Group ids start
/// at `id_start` and increase outward, so ids never collide with the
/// shapes already placed inside.
fn wrap_in_groups(inner_xml: &str, depth: u32, id_start: u32) -> String {
    let mut xml = inner_xml.to_string();
    for level in 0..depth {
        let id = id_start + level;
        xml = format!(
            r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{id}" name="Group {id}"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="9144000" cy="6858000"/><a:chOff x="0" y="0"/><a:chExt cx="9144000" cy="6858000"/></a:xfrm></p:grpSpPr>{xml}</p:grpSp>"#
        );
    }
    xml
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

fn text_box_xml(id: u32, x: i64, y: i64, cx: i64, cy: i64, text: &str, autofit: Autofit) -> String {
    // Autofit::None keeps the tag self-closed -- byte-identical to this
    // function's own pre-autofit-axis output -- rather than opening an
    // empty `<a:bodyPr wrap="square"></a:bodyPr>` pair for no reason.
    let body_pr = match autofit.child_xml() {
        "" => r#"<a:bodyPr wrap="square"/>"#.to_string(),
        child => format!(r#"<a:bodyPr wrap="square">{child}</a:bodyPr>"#),
    };
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="TextBox {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody>{body_pr}<a:p><a:r><a:rPr lang="en-US" sz="1800"/><a:t>{}</a:t></a:r></a:p></p:txBody></p:sp>"#,
        escape_xml(text)
    )
}

fn auto_shape_xml(
    id: u32,
    preset: &str,
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
    color_hex: &str,
) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{color_hex}"/></a:solidFill></p:spPr><p:txBody><a:bodyPr/><a:p/></p:txBody></p:sp>"#
    )
}

fn hsl_to_hex(h: f64, s: f64, l: f64) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r1, g1, b1) = if hp < 1.0 {
        (c, x, 0.0)
    } else if hp < 2.0 {
        (x, c, 0.0)
    } else if hp < 3.0 {
        (0.0, c, x)
    } else if hp < 4.0 {
        (0.0, x, c)
    } else if hp < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let m = l - c / 2.0;
    let r = ((r1 + m) * 255.0).round() as u8;
    let g = ((g1 + m) * 255.0).round() as u8;
    let b = ((b1 + m) * 255.0).round() as u8;
    format!("{r:02X}{g:02X}{b:02X}")
}

// ------------------------------------------------------------ theme parts

fn theme_accents(variant: u32) -> [String; 6] {
    let base_hue = (variant * 37) % 360;
    std::array::from_fn(|k| {
        let h = f64::from((base_hue + (k as u32) * 60) % 360);
        hsl_to_hex(h, 0.55, 0.48)
    })
}

fn theme_xml(accents: &[String; 6], variant: u32) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Synthetic Theme {variant}">
  <a:themeElements>
    <a:clrScheme name="Synthetic Theme {variant}">
      <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
      <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="{a0}"/></a:dk2>
      <a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>
      <a:accent1><a:srgbClr val="{a0}"/></a:accent1>
      <a:accent2><a:srgbClr val="{a1}"/></a:accent2>
      <a:accent3><a:srgbClr val="{a2}"/></a:accent3>
      <a:accent4><a:srgbClr val="{a3}"/></a:accent4>
      <a:accent5><a:srgbClr val="{a4}"/></a:accent5>
      <a:accent6><a:srgbClr val="{a5}"/></a:accent6>
      <a:hlink><a:srgbClr val="0563C1"/></a:hlink>
      <a:folHlink><a:srgbClr val="954F72"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Synthetic Theme {variant}">
      <a:majorFont><a:latin typeface="Calibri Light"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>
      <a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Synthetic Theme {variant}">
      <a:fillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:fillStyleLst>
      <a:lnStyleLst>
        <a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
        <a:ln w="19050"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>
      </a:lnStyleLst>
      <a:effectStyleLst>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
        <a:effectStyle><a:effectLst/></a:effectStyle>
      </a:effectStyleLst>
      <a:bgFillStyleLst>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
        <a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
      </a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#,
        variant = variant,
        a0 = accents[0],
        a1 = accents[1],
        a2 = accents[2],
        a3 = accents[3],
        a4 = accents[4],
        a5 = accents[5],
    )
}

// ------------------------------------------------------------ static parts

const DOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

const SLIDE_MASTER_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>
  <p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>
  </p:spTree></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>
</p:sldMaster>"#;

const SLIDE_MASTER_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;

const SLIDE_LAYOUT_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld name="Layout 1"><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>
  <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>
</p:sldLayout>"#;

const SLIDE_LAYOUT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;

const SLIDE_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#;

fn content_types_xml(slide_count: u32) -> String {
    let mut overrides = String::new();
    overrides.push_str(r#"<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>"#);
    overrides.push_str(r#"<Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>"#);
    overrides.push_str(r#"<Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>"#);
    for s in 1..=slide_count {
        overrides.push_str(&format!(r#"<Override PartName="/ppt/slides/slide{s}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#));
    }
    overrides.push_str(r#"<Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>"#);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  {overrides}
</Types>"#
    )
}

fn presentation_xml(slide_count: u32) -> String {
    let mut sld_ids = String::new();
    for s in 0..slide_count {
        sld_ids.push_str(&format!(
            r#"<p:sldId id="{}" r:id="rId{}"/>"#,
            256 + s,
            2 + s
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>
  <p:sldIdLst>{sld_ids}</p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
  <p:notesSz cx="6858000" cy="9144000"/>
</p:presentation>"#
    )
}

fn presentation_rels_xml(slide_count: u32) -> String {
    let mut rels = String::new();
    rels.push_str(r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>"#);
    for s in 1..=slide_count {
        rels.push_str(&format!(
            r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{s}.xml"/>"#,
            1 + s
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  {rels}
</Relationships>"#
    )
}

// ---------------------------------------------------------------- top level

/// The full CO-REQ-9 axis selection for one fixture. See the module doc
/// comment for exactly which spec axes each field covers.
#[derive(Debug, Clone)]
pub struct FixtureSpec {
    /// The whole generator is a pure function of this seed (plus the other
    /// fields, which callers can also think of as "part of the seed" in
    /// the sense that identical fields always produce identical bytes).
    pub seed: u64,
    pub slide_count: u32,
    pub script: Script,
    pub density: Density,
    pub group_nesting_depth: u32,
    /// Selects a distinct theme accent palette (see `theme_accents`);
    /// distinct values are not required to be distinct colors forever,
    /// only to be a pure, deterministic function of this field.
    pub theme_variant: u32,
    /// CO-REQ-9's "autofit permutations" axis -- see [`Autofit`]'s own doc
    /// comment for exactly which text bodies this reaches.
    pub autofit: Autofit,
}

/// Generates one fixture's full `.pptx` bytes. Deterministic: identical
/// `spec` fields always produce byte-identical output (CO-REQ-9's own
/// acceptance bar; see `tests/generator.rs`'s
/// `same_spec_produces_byte_identical_fixture`).
pub fn generate_fixture(spec: &FixtureSpec) -> Result<Vec<u8>, String> {
    if spec.slide_count == 0 {
        return Err("slide_count must be >= 1".to_string());
    }

    let mut rng = Rng::new(spec.seed);
    let accents = theme_accents(spec.theme_variant);

    let mut entries = vec![
        ZipEntry::new(
            "[Content_Types].xml",
            content_types_xml(spec.slide_count).into_bytes(),
        ),
        ZipEntry::new("_rels/.rels", DOT_RELS.as_bytes().to_vec()),
        ZipEntry::new(
            "ppt/presentation.xml",
            presentation_xml(spec.slide_count).into_bytes(),
        ),
        ZipEntry::new(
            "ppt/_rels/presentation.xml.rels",
            presentation_rels_xml(spec.slide_count).into_bytes(),
        ),
        ZipEntry::new(
            "ppt/slideMasters/slideMaster1.xml",
            SLIDE_MASTER_XML.as_bytes().to_vec(),
        ),
        ZipEntry::new(
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            SLIDE_MASTER_RELS_XML.as_bytes().to_vec(),
        ),
        ZipEntry::new(
            "ppt/slideLayouts/slideLayout1.xml",
            SLIDE_LAYOUT_XML.as_bytes().to_vec(),
        ),
        ZipEntry::new(
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            SLIDE_LAYOUT_RELS_XML.as_bytes().to_vec(),
        ),
    ];

    for s in 1..=spec.slide_count {
        let mut plan = SlidePlan::new();
        let title_word = spec.script.word(rng.next_index(4096));
        plan.set_title(format!("Slide {s}: {title_word}"));
        for i in 0..spec.density.shape_count() {
            let word = spec.script.word(rng.next_index(4096));
            plan.add_shape(build_shape(&mut rng, 3 + i, i, word));
        }
        // A real theme/override permutation: not every slide, not none.
        plan.set_theme_override(s.is_multiple_of(3));

        let slide_xml = render_slide_xml(&plan, spec.group_nesting_depth, spec.autofit);
        entries.push(ZipEntry::new(
            format!("ppt/slides/slide{s}.xml"),
            slide_xml.into_bytes(),
        ));
        entries.push(ZipEntry::new(
            format!("ppt/slides/_rels/slide{s}.xml.rels"),
            SLIDE_RELS_XML.as_bytes().to_vec(),
        ));
    }

    entries.push(ZipEntry::new(
        "ppt/theme/theme1.xml",
        theme_xml(&accents, spec.theme_variant).into_bytes(),
    ));

    write_zip(&entries)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn base_spec() -> FixtureSpec {
        FixtureSpec {
            seed: 12345,
            slide_count: 3,
            script: Script::Latin,
            density: Density::Medium,
            group_nesting_depth: 0,
            theme_variant: 1,
            autofit: Autofit::None,
        }
    }

    #[test]
    fn zero_slide_count_is_rejected() {
        let mut spec = base_spec();
        spec.slide_count = 0;
        assert!(generate_fixture(&spec).is_err());
    }

    #[test]
    fn setting_the_title_twice_keeps_only_the_second_call() {
        let mut plan = SlidePlan::new();
        plan.set_title("first");
        plan.set_title("second");
        let xml = render_slide_xml(&plan, 0, Autofit::None);
        assert!(xml.contains("<a:t>second</a:t>"), "{xml}");
        assert!(!xml.contains("first"), "{xml}");
        // Exactly one run, not two -- the accumulation bug this test
        // exists to catch would leave both.
        assert_eq!(xml.matches("<a:t>").count(), 1, "{xml}");
    }

    #[test]
    fn shapes_render_in_insertion_order_not_reordered() {
        let mut plan = SlidePlan::new();
        plan.add_shape(ShapeSpec {
            id: 10,
            kind: ShapeKind::TextBox {
                text: "alpha".to_string(),
            },
            x: 0,
            y: 0,
            cx: 1,
            cy: 1,
        });
        plan.add_shape(ShapeSpec {
            id: 20,
            kind: ShapeKind::TextBox {
                text: "beta".to_string(),
            },
            x: 0,
            y: 0,
            cx: 1,
            cy: 1,
        });
        let xml = render_slide_xml(&plan, 0, Autofit::None);
        let pos_10 = xml.find("id=\"10\"").expect("shape 10 present");
        let pos_20 = xml.find("id=\"20\"").expect("shape 20 present");
        assert!(
            pos_10 < pos_20,
            "shape 10 must render before shape 20:\n{xml}"
        );
    }

    #[test]
    fn group_nesting_depth_produces_exactly_that_many_nested_groups() {
        let mut plan = SlidePlan::new();
        plan.add_shape(ShapeSpec {
            id: 10,
            kind: ShapeKind::TextBox {
                text: "inner".to_string(),
            },
            x: 0,
            y: 0,
            cx: 1,
            cy: 1,
        });
        for depth in 0..=4u32 {
            let xml = render_slide_xml(&plan, depth, Autofit::None);
            let opens = xml.matches("<p:grpSp>").count();
            let closes = xml.matches("</p:grpSp>").count();
            assert_eq!(opens, depth as usize, "depth {depth} opens:\n{xml}");
            assert_eq!(closes, depth as usize, "depth {depth} closes:\n{xml}");
            // Every open tag must precede the shape, and every close must
            // follow it -- real nesting, not sibling tags that merely
            // happen to appear the right number of times.
            if depth > 0 {
                let last_open = xml.rfind("<p:grpSp>").unwrap();
                let shape_pos = xml.find("id=\"10\"").unwrap();
                let first_close = xml.find("</p:grpSp>").unwrap();
                assert!(
                    last_open < shape_pos,
                    "innermost group must open before the shape"
                );
                assert!(
                    shape_pos < first_close,
                    "shape must close before any group closes"
                );
            }
        }
    }

    #[test]
    fn theme_override_alternates_every_third_slide() {
        let mut spec = base_spec();
        spec.slide_count = 6;
        let bytes = generate_fixture(&spec).unwrap();
        let entries = crate::zip_writer::read_zip(&bytes).unwrap();
        for s in 1..=6u32 {
            let name = format!("ppt/slides/slide{s}.xml");
            let (_, data) = entries.iter().find(|(n, _)| n == &name).unwrap();
            let xml = String::from_utf8(data.clone()).unwrap();
            if s % 3 == 0 {
                assert!(
                    xml.contains("overrideClrMapping"),
                    "slide {s} should carry an override:\n{xml}"
                );
            } else {
                assert!(
                    xml.contains("masterClrMapping"),
                    "slide {s} should inherit the master mapping:\n{xml}"
                );
            }
        }
    }

    #[test]
    fn each_script_produces_codepoints_in_its_own_unicode_block() {
        let in_range =
            |s: &str, lo: u32, hi: u32| s.chars().any(|c| (lo..=hi).contains(&(c as u32)));

        for (script, lo, hi) in [
            (Script::Rtl, 0x0600, 0x06FF),
            (Script::Cjk, 0x4E00, 0x9FFF),
            (Script::Devanagari, 0x0900, 0x097F),
        ] {
            let mut spec = base_spec();
            spec.script = script;
            spec.slide_count = 1;
            let bytes = generate_fixture(&spec).unwrap();
            let entries = crate::zip_writer::read_zip(&bytes).unwrap();
            let (_, data) = entries
                .iter()
                .find(|(n, _)| n == "ppt/slides/slide1.xml")
                .unwrap();
            let xml = String::from_utf8(data.clone()).unwrap();
            assert!(
                in_range(&xml, lo, hi),
                "{script:?} fixture missing its script's codepoints:\n{xml}"
            );
        }
    }

    #[test]
    fn shape_density_axis_scales_shape_count_exactly() {
        for (density, expected) in [
            (Density::Sparse, 1u32),
            (Density::Medium, 4),
            (Density::Dense, 9),
        ] {
            let mut spec = base_spec();
            spec.density = density;
            spec.slide_count = 1;
            let bytes = generate_fixture(&spec).unwrap();
            let entries = crate::zip_writer::read_zip(&bytes).unwrap();
            let (_, data) = entries
                .iter()
                .find(|(n, _)| n == "ppt/slides/slide1.xml")
                .unwrap();
            let xml = String::from_utf8(data.clone()).unwrap();
            // Title is one extra <p:sp>; every autoshape/textbox shape is
            // also a <p:sp> -- so total <p:sp> count is shapes + 1 title.
            let sp_count = xml.matches("<p:sp>").count();
            assert_eq!(sp_count, expected as usize + 1, "{density:?}:\n{xml}");
        }
    }

    #[test]
    fn same_spec_produces_byte_identical_fixture() {
        let spec = base_spec();
        let a = generate_fixture(&spec).unwrap();
        let b = generate_fixture(&spec).unwrap();
        assert_eq!(a, b);
        assert_eq!(crate::sha256::sha256_hex(&a), crate::sha256::sha256_hex(&b));
    }

    #[test]
    fn different_seed_produces_different_fixture() {
        let mut spec_a = base_spec();
        let mut spec_b = base_spec();
        spec_a.seed = 1;
        spec_b.seed = 2;
        let a = generate_fixture(&spec_a).unwrap();
        let b = generate_fixture(&spec_b).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn slide_count_axis_presets_all_generate_valid_packages() {
        // CO-REQ-9's own named axis points: {1, 20, 200, 500}.
        for &count in &[1u32, 20, 200, 500] {
            let mut spec = base_spec();
            spec.slide_count = count;
            let bytes = generate_fixture(&spec).unwrap();
            let entries = crate::zip_writer::read_zip(&bytes).unwrap();
            let slide_files = entries
                .iter()
                .filter(|(n, _)| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
                .count();
            assert_eq!(slide_files, count as usize, "count={count}");
        }
    }

    #[test]
    fn no_duplicate_member_names_for_any_slide_count() {
        // A regression guard for exactly the "off-by-one loop silently
        // produces two slideN.xml / drops one" bug class: every member
        // name across the whole package must be unique (write_zip already
        // enforces this at write time -- this test proves generate_fixture
        // never hits that Err path in the first place, for a range of
        // slide counts, not just one lucky value).
        for count in [1u32, 2, 3, 7, 20] {
            let mut spec = base_spec();
            spec.slide_count = count;
            assert!(generate_fixture(&spec).is_ok(), "count={count}");
        }
    }

    // ------------------------------------------------------ autofit axis

    #[test]
    fn autofit_none_keeps_body_pr_self_closed_with_no_child() {
        let mut plan = SlidePlan::new();
        plan.set_title("t");
        let xml = render_slide_xml(&plan, 0, Autofit::None);
        assert!(
            xml.contains(r#"<a:bodyPr wrap="square"/>"#),
            "Autofit::None must keep the pre-existing self-closed tag:\n{xml}"
        );
        assert!(!xml.contains("normAutofit"), "{xml}");
        assert!(!xml.contains("spAutoFit"), "{xml}");
    }

    #[test]
    fn autofit_shrink_emits_normautofit_as_the_bodypr_childs_own_content() {
        let mut plan = SlidePlan::new();
        plan.set_title("t");
        let xml = render_slide_xml(&plan, 0, Autofit::Shrink);
        // Structure/order, not just substring presence: normAutofit must
        // sit strictly between bodyPr's own open and close tags, and the
        // whole bodyPr element must precede the paragraph content --
        // proves it's a real bodyPr child, not text appended elsewhere.
        let body_open = xml
            .find(r#"<a:bodyPr wrap="square">"#)
            .expect("open bodyPr tag");
        let autofit_pos = xml.find("<a:normAutofit").expect("normAutofit present");
        let body_close = xml.find("</a:bodyPr>").expect("close bodyPr tag");
        let para_pos = xml.find("<a:p>").expect("paragraph present");
        assert!(
            body_open < autofit_pos && autofit_pos < body_close && body_close < para_pos,
            "expected bodyPr-open < normAutofit < bodyPr-close < paragraph:\n{xml}"
        );
        assert!(
            xml.contains(r#"<a:normAutofit fontScale="62500" lnSpcReduction="20000"/>"#),
            "{xml}"
        );
        assert!(!xml.contains("spAutoFit"), "{xml}");
    }

    #[test]
    fn autofit_resize_emits_spautofit_as_the_bodypr_childs_own_content() {
        let mut plan = SlidePlan::new();
        plan.set_title("t");
        let xml = render_slide_xml(&plan, 0, Autofit::Resize);
        let body_open = xml
            .find(r#"<a:bodyPr wrap="square">"#)
            .expect("open bodyPr tag");
        let autofit_pos = xml.find("<a:spAutoFit").expect("spAutoFit present");
        let body_close = xml.find("</a:bodyPr>").expect("close bodyPr tag");
        let para_pos = xml.find("<a:p>").expect("paragraph present");
        assert!(
            body_open < autofit_pos && autofit_pos < body_close && body_close < para_pos,
            "expected bodyPr-open < spAutoFit < bodyPr-close < paragraph:\n{xml}"
        );
        assert!(!xml.contains("normAutofit"), "{xml}");
    }

    #[test]
    fn autofit_reaches_title_and_every_textbox_shape_but_no_autoshape() {
        // Density::Dense's own 9-shape layout alternates TextBox/AutoShape
        // by index parity (see `build_shape`): 5 TextBox + 4 AutoShape.
        // Autofit must land on the title + all 5 TextBox bodies (6 total)
        // and on precisely zero of the 4 AutoShape bodies.
        let mut spec = base_spec();
        spec.slide_count = 1;
        spec.density = Density::Dense;
        spec.autofit = Autofit::Shrink;
        let bytes = generate_fixture(&spec).unwrap();
        let entries = crate::zip_writer::read_zip(&bytes).unwrap();
        let (_, data) = entries
            .iter()
            .find(|(n, _)| n == "ppt/slides/slide1.xml")
            .unwrap();
        let xml = String::from_utf8(data.clone()).unwrap();

        assert_eq!(
            xml.matches("<a:normAutofit").count(),
            6,
            "expected 1 title + 5 TextBox shapes to carry normAutofit:\n{xml}"
        );

        // Per-shape structural check: split into individual `<p:sp>`
        // blocks and confirm every AutoShape block (identified by its own
        // `<a:solidFill>`, which only `auto_shape_xml` emits) is entirely
        // free of normAutofit -- not just a global count coincidence.
        let mut autoshape_blocks = 0;
        for block in xml.split("<p:sp>").skip(1) {
            if block.contains("<a:solidFill>") {
                autoshape_blocks += 1;
                assert!(
                    !block.contains("normAutofit"),
                    "an AutoShape block must never carry normAutofit:\n{block}"
                );
            }
        }
        assert_eq!(autoshape_blocks, 4, "expected 4 AutoShape shapes:\n{xml}");
    }

    #[test]
    fn switching_autofit_variant_never_leaks_the_previous_variant() {
        // Overwrite semantics, not accumulation/leakage: three back-to-back
        // calls with the same plan but different Autofit values must each
        // reflect only their own call's variant -- a naive implementation
        // caching or reusing state across calls would let a prior
        // variant's child element bleed into a later call's output.
        let mut plan = SlidePlan::new();
        plan.set_title("t");
        for (autofit, must_contain, must_not_contain) in [
            (Autofit::Shrink, "normAutofit", "spAutoFit"),
            (Autofit::Resize, "spAutoFit", "normAutofit"),
            (Autofit::None, "", "normAutofit"),
        ] {
            let xml = render_slide_xml(&plan, 0, autofit);
            if !must_contain.is_empty() {
                assert!(
                    xml.contains(must_contain),
                    "{autofit:?} must contain {must_contain:?}:\n{xml}"
                );
            }
            assert!(
                !xml.contains(must_not_contain),
                "{autofit:?} must not contain {must_not_contain:?}:\n{xml}"
            );
            // Autofit::None's own extra check: neither child ever appears.
            if autofit == Autofit::None {
                assert!(!xml.contains("spAutoFit"), "{xml}");
            }
        }
    }

    #[test]
    fn autofit_axis_is_part_of_the_determinism_and_seed_contracts() {
        // Same spec (including the same autofit variant) => byte-identical,
        // matching `same_spec_produces_byte_identical_fixture`'s own bar
        // for every pre-existing axis.
        let mut spec = base_spec();
        spec.autofit = Autofit::Shrink;
        let a = generate_fixture(&spec).unwrap();
        let b = generate_fixture(&spec).unwrap();
        assert_eq!(a, b);

        // Flipping *only* the autofit field (seed held fixed) must change
        // the output -- proves the field genuinely drives generation
        // rather than being accepted and silently ignored.
        let mut spec_none = base_spec();
        spec_none.autofit = Autofit::None;
        let mut spec_shrink = base_spec();
        spec_shrink.autofit = Autofit::Shrink;
        let mut spec_resize = base_spec();
        spec_resize.autofit = Autofit::Resize;
        let none_bytes = generate_fixture(&spec_none).unwrap();
        let shrink_bytes = generate_fixture(&spec_shrink).unwrap();
        let resize_bytes = generate_fixture(&spec_resize).unwrap();
        assert_ne!(none_bytes, shrink_bytes);
        assert_ne!(none_bytes, resize_bytes);
        assert_ne!(shrink_bytes, resize_bytes);
    }
}
