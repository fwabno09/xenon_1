//! Synthetic, corpus-independent coverage for the two invariants
//! `docs/Gaps.md` §5.2 gestures at but names wrongly: an `a:pPr` edit must
//! not disturb that same `a:pPr`'s own already-authored `a:lnSpc`/`a:tabLst`,
//! and an edit anywhere on a slide must leave a real `a:tbl` byte-identical.
//!
//! **Why this file exists at all, stated plainly.** `docs/Gaps.md` §5.2
//! asserts that six `xenon_model::edit` functions — `insert_table_row`,
//! `delete_table_row`, `insert_table_column`, `delete_table_column`,
//! `set_paragraph_line_spacing`, `set_paragraph_tab_stops` — "have zero test
//! coverage anywhere in the entire workspace", and that the last two are
//! "worse than merely untested" because their supporting types
//! (`LineSpacing`, `PctOrPts`, `TabAlignKind`) are said to be imported into
//! `edit.rs` with no `#[allow(unused_imports)]` hiding the tell. Verified
//! directly rather than taken on trust, both halves of that claim are false:
//! none of the six functions exists anywhere in this workspace (a full
//! `git log --all -S` pickaxe over `crates/` finds the first four in no
//! commit that has ever existed, and the last two only inside a `lift.rs`
//! COMMENT), and none of those three type names appears in `edit.rs` at all,
//! in any position — there is no import to be unused. They are not untested
//! primitives; they are primitives that were never written. Writing a test
//! against them is impossible, and writing a hollow one that pretends
//! otherwise would be worse than writing none.
//!
//! What IS real, and what this file therefore covers instead: the two
//! invariants those six absent primitives would have had to respect, both
//! reachable today through primitives that DO exist.
//!
//! 1. **`a:pPr`-level edits must not disturb sibling spacing/tab content.**
//!    `set_paragraph_alignment_and_reserialize` rebuilds a target `a:pPr`'s
//!    own start tag and re-wraps its original content
//!    (`crate::emit::emit_para_props_align` → `original_run_props_content`).
//!    Every existing test of that primitive
//!    (`crates/xenon-model/tests/edit.rs`) runs against an `a:pPr` that is
//!    either absent entirely or carries nothing but `@algn`, so the
//!    "rebuild the start tag, keep every child" half has never actually
//!    been asked to keep a child. The `a:lnSpc`/`a:tabLst` ordering case
//!    that IS covered there
//!    (`set_paragraph_bullet_fresh_insert_into_an_existing_ppr_lands_between_bu_font_and_tab_lst`)
//!    exercises a different emitter entirely
//!    (`emit_para_props_with_bullet`), on a different code path, and proves
//!    nothing about this one.
//!
//! 2. **A real `a:tbl` must survive an unrelated edit byte-for-byte.**
//!    xenon-model's `GraphicFrame` additionally mines a table's own
//!    grid/row-height/cell-text shape into a typed `Table` as of Gaps.md
//!    §10 (`crates/xenon-model/src/tree.rs`'s own `Table`/`GraphicFrame::
//!    table` doc comments) — but that mining is read-only, a copy taken
//!    from the same bytes the bag already holds, never a serialization
//!    source; internals otherwise stay entirely bag-preserved, exactly as
//!    `GraphicFrame`'s own doc comment already stated before `Table`
//!    existed. That verbatim-preservation invariant is the one thing any
//!    future row/column primitive would build on, and it is exactly what
//!    the four absent table primitives would have had to not break. It has
//!    real
//!    coverage today only in
//!    `crates/xenon-model/tests/graphicframe_table_bag_preservation.rs`,
//!    which reads `Test_Examples/pptx/lo_oox_table-shadow.pptx` — an ad hoc,
//!    untracked, not-rights-cleared local corpus that its own doc comment
//!    says degrades to a loud `SKIPPED:` no-op on a fresh checkout or CI.
//!    So on every machine that does not happen to have that folder
//!    populated, table preservation is proven by nothing at all, and it is
//!    proven nowhere at all across an EDIT (that file only lifts; it never
//!    reserializes). This file closes both halves with a hand-built
//!    fixture that needs no corpus.
//!
//! Deliberately a standalone file rather than an addition to
//! `crates/xenon-model/tests/edit.rs` — the same reasoning
//! `edit_xfrm_attr_overwrite.rs`'s own doc comment records: that file is
//! 365 KB and carries unrelated concurrent in-flight work, and this
//! coverage needs to land without touching it or anything under
//! `crates/xenon-model/src/`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_model::edit::set_paragraph_alignment_and_reserialize;
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{AlignKind, ParaProps, PctOrPts, ShapeNode, TabAlignKind};
use xenon_opc::container::{read_inventory, read_member_raw_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

// ------------------------------------------------------- synthetic fixture

/// The smallest-package-that-opens hand-built ZIP pattern this crate's own
/// `tests/package_read.rs`, `tests/edit.rs` and
/// `tests/edit_xfrm_attr_overwrite.rs` already establish (Stored, method 0 —
/// compression method is irrelevant to what is under test here).
fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, data) in members {
        let lho = u32::try_from(out.len()).expect("small archive");
        let size = u32::try_from(data.len()).expect("small member");
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x0021u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0x0021u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&lho.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).expect("small archive");
    let cd_size = u32::try_from(cd.len()).expect("small archive");
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&(members.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

const CT_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
</Types>"#;

const PKG_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

const PRESENTATION_XML: &[u8] =
    br#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;

const SLIDE_PART: &str = "/ppt/slides/slide1.xml";

/// `a:graphicData@uri` for a DrawingML table, the value a real PowerPoint
/// table frame carries (matches
/// `tests/graphicframe_table_bag_preservation.rs`'s own `TABLE_URI`).
const TABLE_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/table";

/// A real, complete two-row/two-column `a:tbl`, held as its own constant so
/// the tests below can assert this EXACT byte sequence survives an edit —
/// not merely "something table-ish is still there". Carries the pieces a
/// naive re-emitter is most likely to lose independently of one another:
/// a table-style GUID, a two-`a:gridCol` grid, per-row heights, real cell
/// text in every cell, and one explicitly-authored cell border
/// (`a:lnL`) with its own nested solid fill.
const TABLE_TBL: &str = concat!(
    r#"<a:tbl>"#,
    r#"<a:tblPr firstRow="1" bandRow="1">"#,
    r#"<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>"#,
    r#"</a:tblPr>"#,
    r#"<a:tblGrid><a:gridCol w="2000000"/><a:gridCol w="3000000"/></a:tblGrid>"#,
    r#"<a:tr h="370840">"#,
    r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>R1C1</a:t></a:r></a:p></a:txBody>"#,
    r#"<a:tcPr><a:lnL w="12700"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnL></a:tcPr></a:tc>"#,
    r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>R1C2</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"#,
    r#"</a:tr>"#,
    r#"<a:tr h="370840">"#,
    r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>R2C1</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"#,
    r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>R2C2</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"#,
    r#"</a:tr>"#,
    r#"</a:tbl>"#,
);

/// `a:pPr`'s own spacing/tab content, in ECMA `CT_TextParagraphProperties`
/// sequence order (`lnSpc?, spcBef?, spcAft?, …, tabLst?`) — held as its own
/// constant for the same reason [`TABLE_TBL`] is: the tests assert these
/// exact bytes survive, and assert `a:lnSpc` still precedes `a:tabLst`
/// afterwards.
const PPR_LNSPC: &str = r#"<a:lnSpc><a:spcPct val="150000"/></a:lnSpc>"#;
const PPR_SPCBEF: &str = r#"<a:spcBef><a:spcPts val="600"/></a:spcBef>"#;
const PPR_TABLST: &str =
    r#"<a:tabLst><a:tab pos="914400" algn="l"/><a:tab pos="1828800" algn="r"/></a:tabLst>"#;

/// Three shapes on one `p:spTree`:
///
/// - `id="2"` `SpacedTabbedNoAlign`: one paragraph whose `a:pPr` already
///   authors real `a:lnSpc`/`a:spcBef`/`a:tabLst` but NO `@algn` — the
///   fresh-attribute-onto-an-existing-`a:pPr` case, where the start tag is
///   rebuilt and every child must be carried across untouched.
/// - `id="3"` `SpacedTabbedPreAligned`: the same spacing/tab content, but
///   with `@algn="ctr"` already authored — the attribute-REMOVAL case
///   (`align: None`), which rebuilds the same start tag in the opposite
///   direction and must still carry every child across.
/// - `id="4"` `Table 1`: a `p:graphicFrame` wrapping [`TABLE_TBL`], present
///   purely as the blast-radius subject — no test edits it, and every test
///   asserts it came through byte-identical.
fn slide_xml() -> Vec<u8> {
    format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            r#"<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#,
            r#" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">"#,
            r#"<p:cSld><p:spTree>"#,
            r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#,
            // id=2 -- existing a:pPr, no @algn yet
            r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="SpacedTabbedNoAlign"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>"#,
            r#"<p:spPr/><p:txBody><a:bodyPr/><a:p>"#,
            r#"<a:pPr>{lnspc}{spcbef}{tablst}</a:pPr>"#,
            r#"<a:r><a:rPr lang="en-US"/><a:t>Alpha</a:t></a:r>"#,
            r#"</a:p></p:txBody></p:sp>"#,
            // id=3 -- existing a:pPr, @algn="ctr" already authored
            r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="SpacedTabbedPreAligned"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>"#,
            r#"<p:spPr/><p:txBody><a:bodyPr/><a:p>"#,
            r#"<a:pPr algn="ctr">{lnspc}{spcbef}{tablst}</a:pPr>"#,
            r#"<a:r><a:rPr lang="en-US"/><a:t>Beta</a:t></a:r>"#,
            r#"</a:p></p:txBody></p:sp>"#,
            // id=4 -- the table frame, never edited by any test here
            r#"<p:graphicFrame>"#,
            r#"<p:nvGraphicFramePr><p:cNvPr id="4" name="Table 1"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>"#,
            r#"<p:xfrm><a:off x="838200" y="1825625"/><a:ext cx="5000000" cy="741680"/></p:xfrm>"#,
            r#"<a:graphic><a:graphicData uri="{uri}">{tbl}</a:graphicData></a:graphic>"#,
            r#"</p:graphicFrame>"#,
            r#"</p:spTree></p:cSld></p:sld>"#,
        ),
        lnspc = PPR_LNSPC,
        spcbef = PPR_SPCBEF,
        tablst = PPR_TABLST,
        uri = TABLE_URI,
        tbl = TABLE_TBL,
    )
    .into_bytes()
}

fn tiny_pkg() -> Vec<u8> {
    build_zip(&[
        ("[Content_Types].xml", CT_XML),
        ("_rels/.rels", PKG_RELS),
        ("ppt/presentation.xml", PRESENTATION_XML),
        ("ppt/slides/slide1.xml", &slide_xml()),
    ])
}

// --------------------------------------------------------------- oracles

/// Every part other than `edited_part` must be byte-identical between
/// `before` and `after` — the same check `tests/edit.rs`'s own
/// `assert_only_named_part_changed` performs, duplicated here rather than
/// shared so this file needs no `tests/common` module (the posture
/// `edit_xfrm_attr_overwrite.rs` already established for the identical
/// helper).
fn assert_only_named_part_changed(before: &[u8], after: &[u8], edited_part: &str) {
    let limits = OpcLimits::default();
    let before_inv = read_inventory(before, &limits).expect("read_inventory(before)");
    let after_inv = read_inventory(after, &limits).expect("read_inventory(after)");
    assert_eq!(
        before_inv.members.len(),
        after_inv.members.len(),
        "member count must not change"
    );
    for (b, a) in before_inv.members.iter().zip(after_inv.members.iter()) {
        assert_eq!(b.name_raw, a.name_raw, "member order/name must not change");
        if b.part_name().as_deref() == Some(edited_part) {
            continue; // the one part we intentionally changed
        }
        let b_raw = read_member_raw_bytes(before, b, &limits).expect("raw bytes (before)");
        let a_raw = read_member_raw_bytes(after, a, &limits).expect("raw bytes (after)");
        assert_eq!(
            b_raw.bytes,
            a_raw.bytes,
            "{:?}: bytes changed",
            b.part_name()
        );
    }
}

/// Re-open `pptx_bytes` through the engine's own real read path
/// (`Package::open` + `lift_part`) — never a special-cased inspection of the
/// writer's own output — and return the named shape's first paragraph's
/// freshly-lifted [`ParaProps`].
fn resolve_para_props_via_engine(pptx_bytes: &[u8], cnvpr_id: u32) -> ParaProps {
    let shape_id = ObjectId::derive_shape(SLIDE_PART, cnvpr_id);
    let package = Package::open(pptx_bytes, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes must still open as a package");
    assert!(
        package.diagnostics().is_empty(),
        "unexpected package-open diagnostics: {:?}",
        package.diagnostics()
    );
    let part = package.part(SLIDE_PART).expect("slide part present");
    let tree = RawTree::parse(part.bytes(), &XmlLimits::default()).expect("slide parses as XML");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, SLIDE_PART, &mut diags)
        .expect("lift_part must not hit E_INTERNAL")
        .expect("part must still be shape-bearing after the edit");
    assert!(diags.is_empty(), "unexpected lift diagnostics: {diags:?}");
    let shape = lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            ShapeNode::Shape(s) if s.id == shape_id => Some(s),
            _ => None,
        })
        .expect("target shape still present after the edit");
    shape
        .body
        .as_ref()
        .expect("shape still has p:txBody")
        .paragraphs
        .first()
        .expect("shape still has its paragraph")
        .props
        .clone()
        .expect("the paragraph's a:pPr must still lift as typed properties")
}

fn slide_text(pptx_bytes: &[u8]) -> String {
    let package = Package::open(pptx_bytes, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes open");
    String::from_utf8_lossy(package.part(SLIDE_PART).expect("part present").bytes()).into_owned()
}

/// The three spacing/tab assertions every test below repeats, factored out
/// so each test states only what is unique to it. Checks BOTH halves the
/// module doc comment promises: the typed model reads the same values back,
/// AND the raw bytes still carry the exact authored element text in ECMA
/// sequence order.
fn assert_spacing_and_tabs_survived(pptx_bytes: &[u8], cnvpr_id: u32, ctx: &str) {
    let props = resolve_para_props_via_engine(pptx_bytes, cnvpr_id);
    assert_eq!(
        props.line_spacing.map(|s| s.value),
        Some(PctOrPts::Pct(150_000)),
        "{ctx}: a:lnSpc must still resolve to its authored 150% after the edit"
    );
    assert_eq!(
        props.space_before.map(|s| s.value),
        Some(PctOrPts::Pts(600)),
        "{ctx}: a:spcBef must still resolve to its authored 6pt after the edit"
    );
    let tabs = &props
        .tab_lst
        .as_ref()
        .expect("a:tabLst must still lift as typed after the edit")
        .stops;
    assert_eq!(tabs.len(), 2, "{ctx}: both authored tab stops must survive");
    assert_eq!(tabs[0].pos, 914_400, "{ctx}: first tab stop position");
    assert_eq!(
        tabs[0].algn,
        Some(TabAlignKind::Left),
        "{ctx}: first tab stop alignment"
    );
    assert_eq!(tabs[1].pos, 1_828_800, "{ctx}: second tab stop position");
    assert_eq!(
        tabs[1].algn,
        Some(TabAlignKind::Right),
        "{ctx}: second tab stop alignment"
    );

    let text = slide_text(pptx_bytes);
    let lnspc_at = text
        .find(PPR_LNSPC)
        .unwrap_or_else(|| panic!("{ctx}: the exact authored a:lnSpc bytes must survive: {text}"));
    assert!(
        text.contains(PPR_SPCBEF),
        "{ctx}: the exact authored a:spcBef bytes must survive: {text}"
    );
    let tablst_at = text
        .find(PPR_TABLST)
        .unwrap_or_else(|| panic!("{ctx}: the exact authored a:tabLst bytes must survive: {text}"));
    assert!(
        lnspc_at < tablst_at,
        "{ctx}: ECMA CT_TextParagraphProperties orders lnSpc before tabLst; got \
         lnSpc={lnspc_at} tabLst={tablst_at} in: {text}"
    );
}

/// The table half of the same promise: the whole `a:tbl` subtree must come
/// through byte-identical, AND still lift the way xenon-model claims it does
/// (`uri` mined typed, grid/row-height/cell-text ALSO mined typed as of
/// Gaps.md §10's `xenon_model::tree::Table` — both are read-only mined
/// copies, never a serialization source — and every remaining byte,
/// including the ones `Table` itself was mined from, still bag-preserved
/// verbatim; see `Table`'s own doc comment, `crates/xenon-model/src/tree.rs`,
/// for the exact typed-vs-opaque split).
fn assert_table_survived(pptx_bytes: &[u8], ctx: &str) {
    let text = slide_text(pptx_bytes);
    assert!(
        text.contains(TABLE_TBL),
        "{ctx}: the ENTIRE authored a:tbl must survive byte-identical; it did not appear \
         verbatim in: {text}"
    );

    let package = Package::open(pptx_bytes, &OpcLimits::default(), &XmlLimits::default())
        .expect("edited bytes open");
    let part = package.part(SLIDE_PART).expect("part present");
    let tree = RawTree::parse(part.bytes(), &XmlLimits::default()).expect("slide parses");
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, SLIDE_PART, &mut diags)
        .expect("no internal lift error")
        .expect("still shape-bearing");
    let gf = lifted
        .tree
        .shapes
        .iter()
        .find_map(|n| match n {
            ShapeNode::GraphicFrame(gf) => Some(gf),
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!("{ctx}: the p:graphicFrame must still be present after the edit")
        });
    assert_eq!(
        gf.graphic_ref.as_ref().map(|g| g.uri.as_str()),
        Some(TABLE_URI),
        "{ctx}: a:graphicData@uri must still be mined verbatim"
    );
    // The typed Table mining (Gaps.md §10) must also still resolve
    // correctly post-edit -- TABLE_TBL is a real 2x2 grid with real cell
    // text in every cell, so this exercises the same mining this file's
    // sibling (`graphicframe_table_bag_preservation.rs`) proves against a
    // real corpus file, here against a hand-built fixture that needs none.
    let table = gf
        .table
        .as_ref()
        .unwrap_or_else(|| panic!("{ctx}: a:tbl must still mine to Some(Table) after the edit"));
    assert_eq!(
        table.col_widths_emu,
        vec![2_000_000, 3_000_000],
        "{ctx}: col_widths_emu must still be mined verbatim from a:tblGrid/a:gridCol@w"
    );
    assert_eq!(table.rows.len(), 2, "{ctx}: TABLE_TBL has two a:tr");
    for row in &table.rows {
        assert_eq!(
            row.height_emu, 370_840,
            "{ctx}: each a:tr@h must still be mined verbatim"
        );
    }
    let cell_text =
        |r: usize, c: usize| -> &str { table.rows[r].cells[c].paragraphs[0][0].text.as_str() };
    assert_eq!(cell_text(0, 0), "R1C1", "{ctx}: row 0 cell 0 text");
    assert_eq!(cell_text(0, 1), "R1C2", "{ctx}: row 0 cell 1 text");
    assert_eq!(cell_text(1, 0), "R2C1", "{ctx}: row 1 cell 0 text");
    assert_eq!(cell_text(1, 1), "R2C2", "{ctx}: row 1 cell 1 text");

    let bag_text: String = gf
        .unknown
        .entries()
        .iter()
        .map(|e| String::from_utf8_lossy(&e.bytes))
        .collect::<Vec<_>>()
        .join("");
    assert!(
        bag_text.contains(TABLE_TBL),
        "{ctx}: the whole a:tbl must still sit verbatim in the frame's UnknownBag, byte-for-\
         byte, unaffected by Table's own additional typed mining above; bag was: {bag_text:?}"
    );
}

// ------------------------------------------------- a:pPr attribute insert

/// Adding `@algn` to an `a:pPr` that already authors real
/// `a:lnSpc`/`a:spcBef`/`a:tabLst` must set the attribute and carry every
/// one of those children across untouched — the "rebuild the start tag,
/// keep the content" contract `crate::emit::emit_para_props_align`'s own
/// doc comment states, exercised for the first time against an `a:pPr` that
/// actually HAS content to keep.
#[test]
fn adding_alignment_preserves_an_already_authored_lnspc_spcbef_and_tablst() {
    let original = tiny_pkg();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    // Fixture precondition, checked live rather than assumed: this
    // paragraph really does start with all three, and with no @algn.
    let before = resolve_para_props_via_engine(&original, 2);
    assert_eq!(
        before.line_spacing.map(|s| s.value),
        Some(PctOrPts::Pct(150_000)),
        "fixture precondition: a:lnSpc authored before the edit"
    );
    assert!(
        before.tab_lst.is_some(),
        "fixture precondition: a:tabLst authored before the edit"
    );
    assert_eq!(
        before.align, None,
        "fixture precondition: no @algn before the edit"
    );

    let edited = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        Some(AlignKind::Center),
    )
    .expect("edit must succeed");

    let after = resolve_para_props_via_engine(&edited, 2);
    assert_eq!(
        after.align,
        Some(AlignKind::Center),
        "the requested alignment must actually resolve after the edit"
    );
    assert!(
        slide_text(&edited).contains(r#"algn="ctr""#),
        "the new @algn must appear in the edited part's raw bytes"
    );

    assert_spacing_and_tabs_survived(&edited, 2, "align insert");
    assert_table_survived(&edited, "align insert");
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

// ------------------------------------------------ a:pPr attribute removal

/// The mirror case: REMOVING an already-authored `@algn` (`align: None`)
/// rebuilds the same start tag in the opposite direction, and must still
/// carry `a:lnSpc`/`a:spcBef`/`a:tabLst` across. Covered separately from
/// the insert case above because it is a different branch of
/// `crate::emit::build_para_align_start_tag`, and a start-tag rebuild that
/// dropped content would be equally invisible in either direction.
#[test]
fn removing_alignment_preserves_an_already_authored_lnspc_spcbef_and_tablst() {
    let original = tiny_pkg();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 3);

    let before = resolve_para_props_via_engine(&original, 3);
    assert_eq!(
        before.align,
        Some(AlignKind::Center),
        "fixture precondition: @algn=\"ctr\" authored before the edit"
    );
    assert!(
        before.tab_lst.is_some(),
        "fixture precondition: a:tabLst authored before the edit"
    );

    let edited = set_paragraph_alignment_and_reserialize(&original, SLIDE_PART, shape_id, 0, None)
        .expect("edit must succeed");

    let after = resolve_para_props_via_engine(&edited, 3);
    assert_eq!(
        after.align, None,
        "the alignment must actually be gone after the edit, not silently kept"
    );

    assert_spacing_and_tabs_survived(&edited, 3, "align removal");
    assert_table_survived(&edited, "align removal");
    assert_only_named_part_changed(&original, &edited, SLIDE_PART);
}

// ------------------------------------------------------ table blast radius

/// An edit aimed at a completely unrelated shape must leave the table frame
/// byte-identical. This is the invariant the four absent table primitives
/// (`insert_table_row`/`delete_table_row`/`insert_table_column`/
/// `delete_table_column`, `docs/Gaps.md` §5.2) would have had to build on,
/// and — unlike
/// `tests/graphicframe_table_bag_preservation.rs`, which needs the
/// untracked `Test_Examples/` corpus and never reserializes — it is proven
/// here across a real write, on a fixture every checkout has.
#[test]
fn an_unrelated_paragraph_edit_leaves_a_real_table_byte_identical() {
    let original = tiny_pkg();
    let shape_id = ObjectId::derive_shape(SLIDE_PART, 2);

    // Precondition: the fixture's table really is intact to begin with, so
    // a post-edit pass cannot be explained by the table never having been
    // there in the recognizable form asserted.
    assert_table_survived(&original, "fixture precondition");

    let edited = set_paragraph_alignment_and_reserialize(
        &original,
        SLIDE_PART,
        shape_id,
        0,
        Some(AlignKind::Right),
    )
    .expect("edit must succeed");

    assert_table_survived(&edited, "after an unrelated paragraph edit");

    // Stronger than "the bytes are present somewhere": exactly one copy.
    // A re-emitter that rebuilt the frame from a partially-understood model
    // could plausibly emit the preserved bag content ALONGSIDE a
    // regenerated subtree; that would still satisfy a bare `contains`, and
    // would still produce a file PowerPoint rejects.
    let text = slide_text(&edited);
    let occurrences = text.matches(TABLE_TBL).count();
    assert_eq!(
        occurrences, 1,
        "the table must appear exactly once -- not duplicated by the edit, and not \
         partially rewritten into a second near-copy"
    );
}
