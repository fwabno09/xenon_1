//! The paragraph-bullet edit path.

use super::error::EditError;
use super::locate::find_shape;
use super::package::reassemble_with_edited_part;
use super::recording::paragraph_props_node_path;
use super::run_text::contains_illegal_xml_char;
use crate::emit::{
    emit_part_with_paragraph_bullet_op, render_bullet_xml, BulletWrite, ParagraphBulletOp,
};
use crate::lift::lift_part;
use crate::object_id::ObjectId;
use xenon_opc::changeset::ChangeSet;
use xenon_opc::container::{read_inventory, read_member_bytes, OpcLimits};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::RawTree;

/// ECMA-376 `ST_TextAutonumberScheme`'s complete, closed enumeration -- 41
/// named values, `a:buAutoNum@type`'s own lexical space (ECMA-376 Part 1
/// 20.1.10.55, `dml-textBullet.xsd`'s own `ST_TextAutonumberScheme`
/// `xsd:enumeration`; the schema's own `EG_TextBullet` group -- `buNone` /
/// `buAutoNum` / `buChar` / `buBlip` -- is the same choice group
/// [`ParagraphBulletEdit`]'s own doc comment cites). Cross-checked against
/// two independent sources before transcribing (a mirrored copy of the
/// real `dml-textBullet.xsd` schema file, and `openpyxl`'s own
/// independently-authored `AutonumberBullet.type` enumeration -- an
/// unrelated OOXML implementation, not derived from this crate or from
/// each other); both agree on this exact 41-member set (in different
/// orderings), cross-checked member-for-member before transcribing here.
/// This is a CLOSED vocabulary [`ParagraphBulletEdit::AutoNum`] must reject
/// anything outside of -- unlike [`parse_rgb_hex`](super::background::parse_rgb_hex)'s own OPEN, six-hex-digit
/// LEXICAL SPACE (any value matching a pattern is legal), this is closed
/// MEMBERSHIP (a value must be exactly one of these 41 strings, verbatim,
/// case-sensitive -- ECMA's own `xsd:token`/`xsd:enumeration` base gives no
/// case-insensitivity rule).
const AUTONUM_SCHEMES: &[&str] = &[
    "alphaLcParenBoth",
    "alphaUcParenBoth",
    "alphaLcParenR",
    "alphaUcParenR",
    "alphaLcPeriod",
    "alphaUcPeriod",
    "arabicParenBoth",
    "arabicParenR",
    "arabicPeriod",
    "arabicPlain",
    "romanLcParenBoth",
    "romanUcParenBoth",
    "romanLcParenR",
    "romanUcParenR",
    "romanLcPeriod",
    "romanUcPeriod",
    "circleNumDbPlain",
    "circleNumWdBlackPlain",
    "circleNumWdWhitePlain",
    "arabicDbPeriod",
    "arabicDbPlain",
    "ea1ChsPeriod",
    "ea1ChsPlain",
    "ea1ChtPeriod",
    "ea1ChtPlain",
    "ea1JpnChsDbPeriod",
    "ea1JpnKorPlain",
    "ea1JpnKorPeriod",
    "arabic1Minus",
    "arabic2Minus",
    "hebrew2Minus",
    "thaiAlphaPeriod",
    "thaiAlphaParenR",
    "thaiAlphaParenBoth",
    "thaiNumPeriod",
    "thaiNumParenR",
    "thaiNumParenBoth",
    "hindiAlphaPeriod",
    "hindiNumPeriod",
    "hindiNumParenR",
    "hindiAlpha1Period",
];

/// Membership test against [`AUTONUM_SCHEMES`] -- see that constant's own
/// doc comment for the closed-vocabulary reasoning.
fn is_valid_autonum_scheme(s: &str) -> bool {
    AUTONUM_SCHEMES.contains(&s)
}

/// One paragraph's bullet-choice-group edit request for
/// [`set_paragraph_bullet_and_reserialize`] -- ECMA `EG_TextBullet`'s own
/// choice of exactly one (`a:buNone`/`a:buAutoNum`/`a:buChar`/`a:buBlip`),
/// narrowed to the first three -- `a:buBlip` (a picture bullet) is out of
/// v1 scope, the same "narrower than the full addressable surface, stated
/// honestly" posture every other primitive in this module already takes.
/// Deliberately a plain three-variant enum, not an all-`Option` struct like
/// [`RunStyleEdit`](super::run_style::RunStyleEdit)/[`ShapeTransformEdit`](super::transform::ShapeTransformEdit) -- the same "no partial edit to
/// combine, a single ECMA choice-group slot" reasoning
/// [`ShapeFillEdit`](super::fill::ShapeFillEdit)/[`SlideBackgroundEdit`](super::background::SlideBackgroundEdit)'s own doc comments already
/// give one schema level up: calling this function at all is itself the
/// requested change, so there is no all-`None`/`is_empty` state and no
/// matching [`EditError`] variant for "nothing was requested" the way
/// [`RunStyleEdit`](super::run_style::RunStyleEdit)/[`ShapeLineEdit`](super::line::ShapeLineEdit) each have one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParagraphBulletEdit {
    /// `a:buNone` -- an EXPLICIT "this paragraph has no bullet", written as
    /// a real, authored `<a:buNone/>` marker. **Not** the same thing as
    /// leaving `a:pPr` without any bullet-choice child at all (which means
    /// "inherit from the paragraph/list-style/placeholder/layout/master
    /// chain" -- [`crate::tree::ParaProps::bullet`]'s own doc comment):
    /// this variant is the one v1 write shape for a paragraph that
    /// currently shows an inherited bullet and should show none, an
    /// explicit override this primitive can express but never removes on
    /// its own (there is no "clear the bullet-choice child entirely, fall
    /// back to inherited" primitive in this crate yet, the same "v1 has no
    /// primitive for removing this choice-group slot entirely" posture
    /// [`SlideBackgroundEdit::None`](super::background::SlideBackgroundEdit::None)'s own doc comment already states one
    /// schema level up for `p:bg`'s fill choice).
    None,
    /// `a:buChar@char` -- a literal bullet glyph, the common bullet-point
    /// case (e.g. `'\u{2022}'`, `'-'`, `'*'`). A single [`char`] (one
    /// Unicode scalar value) rather than [`crate::tree::BulletKind::Char`]'s
    /// own richer `String` (which that type's own doc comment states is
    /// deliberately wider, "an authored glyph may be more than one Unicode
    /// scalar, e.g. a combining sequence") -- a deliberate v1 narrowing,
    /// the same "real, disciplined, unrepresentable-by-construction input
    /// shape over a fully general one" posture
    /// [`crate::tree::RunProps::set_solid_fill_rgb`]'s own `r`/`g`/`b: u8`
    /// channels already take over a pre-formatted hex string. `ch` outside
    /// XML 1.0's own `Char` production fails the whole call with
    /// [`EditError::InvalidBulletChar`]; every other `char` value,
    /// including `'&'`/`'<'`/`'"'`/tab/LF/CR, is legal and written
    /// attribute-escaped ([`crate::emit::render_bullet_xml`]'s own doc
    /// comment).
    Char {
        /// The bullet glyph.
        ch: char,
    },
    /// `a:buAutoNum@type` -- an auto-numbered bullet (e.g. `"1."`, `"2."`,
    /// ... for `"arabicPeriod"`). `scheme` must be exactly one of ECMA
    /// `ST_TextAutonumberScheme`'s 41 named values
    /// ([`AUTONUM_SCHEMES`], case-sensitive) or the whole call fails with
    /// [`EditError::InvalidAutoNumScheme`] -- REL-REQ-5: this attribute's
    /// own ECMA type is a closed enumeration, so anything else would be
    /// schema-invalid output, rejected rather than written. `@startAt` is
    /// never written by this primitive (always absent, ECMA's own default
    /// of `1` applies) -- out of v1 scope, the same "narrower than the full
    /// addressable surface" posture
    /// [`crate::tree::BulletKind::AutoNum`]'s own `start_at` field doc
    /// comment already states is a real, legal, but here-unexposed field.
    AutoNum {
        /// The auto-number scheme name, verbatim.
        scheme: String,
    },
}

/// **Paragraph-level CHOICE-GROUP primitive** -- see this module's own doc
/// comment for the general "mutate a value, then re-save" posture every
/// entry point in this module shares, and for how this one fits alongside
/// [`set_paragraph_alignment_and_reserialize`](super::paragraph::set_paragraph_alignment_and_reserialize) (same `(shape_id,
/// paragraph_index)` identity, same `a:pPr` target, but a CHILD ELEMENT
/// choice group rather than a single attribute) and
/// [`insert_paragraph_and_reserialize`](super::paragraph::insert_paragraph_and_reserialize)/[`delete_paragraph_and_reserialize`](super::paragraph::delete_paragraph_and_reserialize)
/// (siblings one tree level up, whole `a:p` lifecycle rather than one
/// paragraph's own `a:pPr` content).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module uses), walks its shape tree (at any nesting depth inside zero or
/// more `p:grpSp` ancestors, [`find_shape`]'s own doc comment) to the
/// `p:sp`/`p:cxnSp` identified by `shape_id`, confirms it has a `p:txBody`
/// ([`EditError::ShapeHasNoTextBody`] otherwise), and validates
/// `paragraph_index` against `0..body.paragraphs.len()`
/// ([`EditError::ParagraphIndexOutOfRange`] otherwise) -- a purely
/// READ-ONLY validation walk, the identical posture
/// [`set_paragraph_alignment_and_reserialize`](super::paragraph::set_paragraph_alignment_and_reserialize)'s own doc comment already
/// states for its own analogous walk: this primitive never mutates any
/// EXISTING model field either. `bullet` is rendered to `bullet_bytes` --
/// the new bullet child's own complete bytes -- by
/// [`crate::emit::render_bullet_xml`] up front, before `pptx_bytes` is even
/// opened, then threaded straight through to
/// [`crate::emit::emit_part_with_paragraph_bullet_op`] as
/// [`crate::emit::ParagraphBulletOp::bullet_bytes`]; that function's own
/// leaf, `crate::emit::emit_paragraph_with_bullet_op`, re-derives "existing
/// `a:pPr` to rebuild" vs. "none at all" by reading
/// [`crate::tree::Paragraph::props`] itself at emit time -- see that
/// function's own doc comment for why no model mutation, and no threaded
/// pre-existing-state signal, is needed here.
///
/// Routed through [`crate::emit::ParagraphBulletOp`] and its own
/// group-aware descent ([`crate::emit::emit_part_with_paragraph_bullet_op`])
/// rather than one more [`crate::emit::EditKind`] variant reusing
/// [`crate::emit::emit_edited_part`] directly (the path
/// [`set_paragraph_alignment_and_reserialize`](super::paragraph::set_paragraph_alignment_and_reserialize) itself takes one primitive
/// over) -- see [`crate::emit::ParagraphBulletOp`]'s own doc comment for
/// why: `bullet_bytes` is a genuinely fresh byte buffer with no
/// [`crate::tree::Bullet`] object behind it in the general case, and giving
/// [`crate::emit::EditKind`] a lifetime parameter purely to carry a
/// borrowed slice through this one new variant would touch every other
/// existing [`crate::emit::EditKind`]-typed signature in this module, a far
/// more invasive change than one small, independent sibling type -- the
/// same [`crate::emit::ParagraphOp`]/[`crate::emit::RunOp`] precedent this
/// module's own doc comment already establishes twice.
///
/// **The same `a:pPr`-ambiguity guard
/// [`set_paragraph_alignment_and_reserialize`](super::paragraph::set_paragraph_alignment_and_reserialize) already established**:
/// [`crate::tree::Paragraph::props`] reads `None` both when the source
/// genuinely has no `a:pPr` at all AND when a real `a:pPr` element exists
/// but [`lift_part`]'s own attribute trial failed on it (preserved
/// verbatim in [`crate::tree::Paragraph::unknown`] instead) -- fresh-
/// inserting a brand-new `a:pPr` in the second case would produce a
/// second, schema-invalid `a:pPr` sibling to the one already there. This
/// primitive re-checks the raw XML directly
/// ([`crate::lift::paragraph_has_ppr_element`]) and fails with
/// [`EditError::ParagraphBulletHasUnparseableProperties`] rather than risk
/// it. **Unlike** that align-path guard (only reached when `align` is
/// `Some`), this one fires UNCONDITIONALLY whenever it applies: every
/// [`ParagraphBulletEdit`] variant, `None` included, writes something into
/// `a:pPr` (this primitive has no "leave `a:pPr` alone" edit shape at all
/// -- [`ParagraphBulletEdit::None`]'s own doc comment), so there is no
/// request this primitive can satisfy merely by leaving a preserved-
/// verbatim, unparseable `a:pPr` untouched.
///
/// # Errors
///
/// [`EditError::InvalidBulletChar`]/[`EditError::InvalidAutoNumScheme`] for
/// an invalid [`ParagraphBulletEdit::Char`]/[`ParagraphBulletEdit::AutoNum`]
/// value, checked *before* `pptx_bytes` is even opened -- the same
/// earliest-possible "reject before writing anything" point
/// [`EditError::InvalidRunText`]'s own doc comment already establishes.
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name`; [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree, at any
/// `p:grpSp` nesting depth; [`EditError::ShapeHasNoTextBody`] when the
/// found shape has no `p:txBody` at all;
/// [`EditError::ParagraphIndexOutOfRange`] when `paragraph_index` is not a
/// valid index into the shape's paragraphs;
/// [`EditError::ParagraphBulletHasUnparseableProperties`] per the guard
/// stated above.
pub fn set_paragraph_bullet_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    bullet: ParagraphBulletEdit,
) -> Result<Vec<u8>, EditError> {
    set_paragraph_bullet_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        bullet,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`set_paragraph_bullet_and_reserialize`]'s own implementation,
/// additionally returning the IO-REQ-22 [`ChangeSet`] declaring what it
/// touched.
///
/// **One touch on the paragraph's bullet-choice slot, for all three
/// variants.** [`ParagraphBulletEdit::None`] writes an explicit
/// `<a:buNone/>` rather than removing the slot, so it is as much a write as
/// a glyph or an auto-number — the same "paint nothing" vs. "say nothing"
/// distinction [`set_shape_fill_and_reserialize_recording`](super::fill::set_shape_fill_and_reserialize_recording) records on the
/// fill side.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`set_paragraph_bullet_and_reserialize`]'s own.
pub fn set_paragraph_bullet_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    bullet: ParagraphBulletEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let write = match &bullet {
        ParagraphBulletEdit::None => BulletWrite::None,
        ParagraphBulletEdit::Char { ch } => {
            let mut buf = [0u8; 4];
            if contains_illegal_xml_char(ch.encode_utf8(&mut buf)) {
                return Err(EditError::InvalidBulletChar {
                    shape_id,
                    paragraph_index,
                    ch: *ch,
                });
            }
            BulletWrite::Char(*ch)
        }
        ParagraphBulletEdit::AutoNum { scheme } => {
            if !is_valid_autonum_scheme(scheme) {
                return Err(EditError::InvalidAutoNumScheme {
                    shape_id,
                    paragraph_index,
                    scheme: scheme.clone(),
                });
            }
            BulletWrite::AutoNum(scheme.clone())
        }
    };
    let bullet_bytes = render_bullet_xml(&write);

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(part_name))
        .ok_or_else(|| EditError::PartNotFound {
            name: part_name.to_string(),
        })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let mut diags = Vec::new();
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let shape =
        find_shape(&lifted.tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_ref()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    let para = body.paragraphs.get(paragraph_index as usize).ok_or(
        EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index,
        },
    )?;

    // Read-only, on-demand raw-XML re-check -- see
    // EditError::ParagraphBulletHasUnparseableProperties's own doc comment
    // for why this is needed at all, and
    // set_paragraph_alignment_and_reserialize's own identical guard above
    // for why calling this here (rather than inside the emit-side descent)
    // is safe and deliberate. Unlike that guard, reached UNCONDITIONALLY --
    // every ParagraphBulletEdit variant writes something into a:pPr, this
    // primitive's own doc comment states why.
    if para.props.is_none() && crate::lift::paragraph_has_ppr_element(&tree, para.at.node) {
        return Err(EditError::ParagraphBulletHasUnparseableProperties {
            shape_id,
            paragraph_index,
        });
    }

    let op = ParagraphBulletOp {
        paragraph_index,
        bullet_bytes: &bullet_bytes,
    };

    let new_part_bytes = emit_part_with_paragraph_bullet_op(&tree, &lifted, shape_id, op)
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: paragraph identity resolved during validation but not during \
                 re-emit"
            ),
        })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(
        part_name,
        Some(paragraph_props_node_path(
            shape_id,
            paragraph_index,
            "/bullet",
        )),
    )?;
    Ok((final_bytes, changeset))
}
