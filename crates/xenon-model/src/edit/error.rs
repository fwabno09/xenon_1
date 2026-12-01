//! Why an edit was refused: [`EditError`], and how each reason reads.

use crate::lift::LiftError;
use crate::object_id::ObjectId;
use crate::tree::FillChoiceKind;
use xenon_opc::changeset::ChangeSetError;
use xenon_opc::container::ContainerError;
use xenon_opc::writer::WriteError;
use xenon_xml::rawtree::XmlError;

/// Failures from [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)/
/// [`set_run_color_and_reserialize`](super::run_style::set_run_color_and_reserialize). Distinct from every
/// other `*Error` enum in this crate (own small catalog, not the frozen
/// SPEC-07 16-code catalog — this function sits outside it, see the
/// module doc comment) since a first-slice standalone function is not the
/// API boundary those codes describe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The container layer refused the input bytes or a member's data.
    Container(ContainerError),
    /// The named part's bytes did not parse as XML.
    Xml(XmlError),
    /// [`lift_part`](crate::lift::lift_part) hit its detected-impossible class.
    Lift(LiftError),
    /// No package member has this part name.
    PartNotFound {
        name: String,
    },
    /// The named part exists but has no `p:cSld/p:spTree` spine (not a
    /// shape-bearing part), or [`lift_part`](crate::lift::lift_part) otherwise returned `None`
    /// (e.g. a DM-REQ-19 bag-ceiling breach).
    PartNotShapeBearing {
        name: String,
    },
    /// No node reachable under the CALLING PRIMITIVE's own target-kind and
    /// depth rules has this derived id — this variant is shared across
    /// every locate step in this module, so its exact reach (which
    /// `ShapeNode` kinds count, and how deep into `p:grpSp` nesting the
    /// search goes) depends on which entry point raised it; see that
    /// function's own doc comment for its own stated rule rather than
    /// re-deriving every one of them here (every entry point in this
    /// module states its own target-kind/depth scope explicitly under its
    /// own "Scope, precisely" heading). The ORIGINAL, narrowest reading
    /// still applies unchanged to every MUTATE-in-place entry point
    /// ([`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize)/[`set_run_color_and_reserialize`](super::run_style::set_run_color_and_reserialize)/
    /// [`set_run_text_and_reserialize`](super::run_text::set_run_text_and_reserialize)/[`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize)):
    /// no `p:sp`/`p:cxnSp` anywhere in this part's `p:spTree` — top-level
    /// or nested inside any depth of `p:grpSp` — has this derived id
    /// (includes: it exists but is a `p:pic`/`p:grpSp`/`p:graphicFrame`,
    /// none of which are ever a valid MUTATE target, at any depth — see
    /// the module doc comment). [`delete_shape_and_reserialize`](super::shape_lifecycle::delete_shape_and_reserialize)/
    /// [`duplicate_shape_and_reserialize`](super::shape_copy::duplicate_shape_and_reserialize) each state their own, different
    /// target-kind/depth rule under their own doc comments.
    ShapeNotFound {
        shape_id: ObjectId,
    },
    /// The shape was found but has no `p:txBody` at all.
    ShapeHasNoTextBody {
        shape_id: ObjectId,
    },
    /// `paragraph_index` is not a valid index into the shape's paragraphs.
    ParagraphIndexOutOfRange {
        shape_id: ObjectId,
        paragraph_index: u32,
    },
    /// `run_index` is not a valid index into the paragraph's runs.
    RunIndexOutOfRange {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// The target run has no `a:rPr` at all (out of scope, module doc).
    RunHasNoProperties {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// `edit.size_centipt` was `Some` but outside
    /// [`crate::tree::RunProps::SZ_CENTIPT_RANGE`] (ECMA `ST_TextFontSize`,
    /// SPEC-01's `CharacterProps.*` field-table row: `100..=400_000`
    /// centipoints, 1pt through 4000pt) —
    /// [`crate::tree::RunProps::set_size_centipt`] returned `false`,
    /// reported here as a named error rather than silently ignored or
    /// clamped (REL-REQ-5: reject a nonsensical value cleanly, never
    /// fabricate a substitute). Checked *before* any field of `edit` is
    /// applied, the same "an invalid identity/value fails the whole call,
    /// never a partial apply" posture every other validation in this
    /// function follows.
    InvalidFontSize {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        centipt: i32,
    },
    /// [`ParaPropsEdit::level`](crate::emit::ParaPropsEdit::level) was above ECMA's own 0-8 outline depth
    /// (`ST_TextIndentLevelType`). Unlike the EMU magnitudes beside it,
    /// this attribute HAS a stated range, and a deck carrying `lvl="12"`
    /// is one PowerPoint refuses to open -- so the value is rejected
    /// rather than written, the same "invalid value fails the whole call"
    /// posture [`EditError::InvalidFontSize`] takes one field over.
    ///
    /// Note this is a WRITE-side guard only: a level outside 0-8 that was
    /// already authored in the document still lifts and still round-trips
    /// verbatim ([`crate::tree::ParaProps::level`]'s own doc comment --
    /// "type the lexical space, don't range-validate at lift"). This
    /// primitive declines to ADD one, which is a different question from
    /// declining to read one.
    ParagraphLevelOutOfRange {
        shape_id: ObjectId,
        paragraph_index: u32,
        level: u8,
    },
    /// [`ShapeGradientEdit`](super::fill::ShapeGradientEdit) described a gradient this primitive will not
    /// write: too few or too many stops, or a stop position outside
    /// ECMA's `ST_PositiveFixedPercentage`.
    ///
    /// Separate from [`EditError::InvalidFillColor`], which stays the
    /// answer for a stop whose COLOUR is malformed -- the two are
    /// different mistakes and a caller fixes them differently.
    InvalidGradient {
        shape_id: ObjectId,
        /// What specifically was wrong, already phrased for a reader.
        detail: String,
    },
    /// The bytes handed to
    /// [`set_shape_picture_fill_and_reserialize_recording`](super::picture::set_shape_picture_fill_and_reserialize_recording) are not
    /// something it will embed: empty, or past
    /// [`MAX_EMBEDDED_IMAGE_BYTES`](super::picture::MAX_EMBEDDED_IMAGE_BYTES).
    ///
    /// Note this says nothing about whether the bytes are a valid image
    /// of the format claimed — this crate does not decode images, and a
    /// corrupt PNG is a problem for whatever renders the deck, not a
    /// problem with the package it sits in.
    InvalidImage {
        shape_id: ObjectId,
        /// What specifically was wrong, already phrased for a reader.
        detail: String,
    },
    /// A part that must reference a relationship does not declare the
    /// relationships namespace, so there is no prefix to write `r:embed`
    /// with.
    ///
    /// The part-level counterpart of
    /// [`EditError::PresentationMissingNamespaceDeclaration`], which
    /// says the same thing about `presentation.xml` specifically.
    PartMissingNamespaceDeclaration {
        part_name: String,
    },
    /// A slide-lifecycle primitive was handed an index past the end of
    /// `p:sldIdLst`. Carries the real count so a caller learns the bound
    /// rather than only that it missed.
    SlideIndexOutOfRange {
        /// The index asked for, 0-based in presentation order.
        index: u32,
        /// How many slides the deck actually has.
        count: u32,
    },
    /// [`delete_slide_and_reserialize_recording`](super::slide_lifecycle::delete_slide_and_reserialize_recording) was asked to remove the
    /// only slide in the deck.
    ///
    /// `CT_SlideIdList` requires at least one `p:sldId`, so an empty deck
    /// is not a document this crate can write — and a caller wanting to
    /// start over wants a NEW deck, not a malformed one. Refused rather
    /// than produced.
    CannotDeleteLastSlide,
    /// A `p:sldId` entry names a relationship that is not in
    /// `presentation.xml.rels`, or one whose target does not resolve to a
    /// part in the package.
    ///
    /// The deck is internally inconsistent. Every slide-lifecycle
    /// primitive refuses on it rather than guessing which part was meant:
    /// a wrong guess here deletes or copies the wrong slide.
    SlideRelationshipBroken {
        /// The `r:id` that did not resolve.
        rid: String,
    },
    /// [`set_body_props_and_reserialize_recording`](super::body::set_body_props_and_reserialize_recording)'s target shape has a
    /// `p:txBody` with no `a:bodyPr` in it — or one whose typed attributes
    /// failed their lift trial ([`crate::tree::TextBody::body_pr`]'s own
    /// doc comment: both collapse to `None` there).
    ///
    /// `CT_TextBody` makes the element REQUIRED, so this is a malformed
    /// source rather than a shape that merely has not been styled. The
    /// primitive refuses instead of synthesizing one, on the same ground
    /// as [`EditError::ParagraphHasUnparseableProperties`]: silently
    /// authoring an element over something that failed to parse would
    /// discard whatever was actually there.
    ShapeHasNoBodyProps {
        shape_id: ObjectId,
    },
    /// [`RunStyleEdit`](super::run_style::RunStyleEdit) passed to [`set_run_style_and_reserialize`](super::run_style::set_run_style_and_reserialize) had
    /// every field `None` — no actual change requested. REL-REQ-5's
    /// "degrade gracefully" posture is read here as "report a real, named
    /// condition", not "silently do nothing and return `Ok`": calling an
    /// *edit* function is itself evidence the caller intended some change,
    /// so an edit that would touch zero bytes is treated as a caller
    /// error to surface, not a no-op success to swallow.
    NoStyleChangeRequested {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// [`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize)'s target shape was found
    /// (`ShapeNotFound` did not fire) but its own [`crate::tree::Shape::sp_pr`]
    /// is `None` entirely — no `p:spPr` at all. This function never
    /// synthesizes `p:spPr` itself from nothing (only `a:xfrm` within an
    /// *existing* `p:spPr` is ever freshly inserted — see
    /// [`crate::tree::SpPr::xfrm_or_insert`]'s own doc comment). In
    /// practice every real, schema-valid `p:sp`/`p:cxnSp` has `p:spPr` (a
    /// required child per ECMA-376 `CT_Shape`/`CT_Connector`), so this is a
    /// defensive, REL-REQ-5-motivated guard against adversarial/malformed
    /// input, not an expected real-world case.
    ShapeHasNoSpPr {
        shape_id: ObjectId,
    },
    /// `set_shape_adjust` was asked for a shape whose `p:spPr` carries
    /// no `a:prstGeom` — a custom-geometry shape, or one with no
    /// geometry child at all. Adjustment guides belong to a PRESET's own
    /// parameterization, so there is nothing here to adjust; refused
    /// rather than given a geometry it never had.
    ShapeHasNoPresetGeometry {
        shape_id: ObjectId,
    },
    /// `set_slide_size` was given a non-positive extent. ECMA makes
    /// `p:sldSz@cx`/`@cy` `ST_SlideSizeCoordinate`, which is bounded
    /// well away from zero; a deck of no width is not a deck.
    InvalidSlideSize {
        cx_emu: i64,
        cy_emu: i64,
    },
    /// `/ppt/presentation.xml` carries no `p:sldSz`. ECMA makes it a
    /// required child of `p:presentation`, so this is malformed input
    /// rather than an expected case.
    PresentationHasNoSlideSize {
        part_name: String,
    },
    /// A slide part carries no `p:cSld`. Required by ECMA, so again
    /// malformed input.
    SlideHasNoCSld {
        part_name: String,
    },
    /// Speaker-notes text containing a character XML 1.0 cannot carry --
    /// the same rule [`EditError::InvalidRunText`] applies to slide text.
    InvalidNotesText {
        slide_index: u32,
    },
    /// A notes master had to be created and the deck offers no theme to
    /// give it: neither `presentation.xml` nor its first slide master
    /// relates one. ECMA requires a notes master to have a theme, and
    /// inventing one would put colours and fonts in the file the deck
    /// never chose.
    PresentationHasNoTheme,
    /// A transparency outside `0..=100_000` (thousandths of a percent of
    /// opacity -- ECMA's `ST_PositiveFixedPercentage`, which is where the
    /// bound comes from).
    InvalidAlpha {
        shape_id: ObjectId,
        alpha_pct1000: i64,
    },
    /// [`set_shape_alpha_and_reserialize_recording`](super::fill::set_shape_alpha_and_reserialize_recording) was asked for a
    /// shape with no solid colour of its OWN in that slot: a theme-style
    /// or inherited fill, a gradient, a picture, or no fill at all.
    /// Making it transparent would first mean inventing a colour the
    /// shape does not author, so it is refused instead.
    ShapeHasNoSolidColor {
        shape_id: ObjectId,
        /// `true` for the outline (`a:ln`), `false` for the fill.
        line: bool,
    },
    /// `set_shape_soft_edge` was given a negative radius. ECMA makes
    /// `a:softEdge@rad` a `ST_PositiveCoordinate`, so this is the
    /// format's own bound rather than one invented here -- the same
    /// posture [`EditError::InvalidShadowBlur`] takes one effect over.
    InvalidSoftEdgeRadius {
        shape_id: ObjectId,
        radius_emu: i64,
    },
    /// `set_picture_crop` named an object that is not a picture
    /// (`p:pic`). A shape filled with a picture keeps its crop in a
    /// different place, and this op does not reach it.
    NotAPicture {
        shape_id: ObjectId,
    },
    /// `set_picture_crop` was given a crop that leaves nothing of the
    /// picture (the two sides of one axis meet), or reaches more than
    /// ten times the picture's own size past an edge.
    InvalidCrop {
        shape_id: ObjectId,
        l: i32,
        t: i32,
        r: i32,
        b: i32,
    },
    /// `set_picture_crop` on a TILED picture (`a:tile`). There a source
    /// rectangle does not cut the picture's edges the way a crop is
    /// understood to, so it is refused rather than written.
    PictureIsTiled {
        shape_id: ObjectId,
    },
    /// `set_shape_adjust` named a guide the shape's own preset does not
    /// define. Written, it would be a `<a:gd>` no consumer reads; this
    /// engine says so instead of reporting a success nothing acts on.
    AdjustGuideNotOnPreset {
        shape_id: ObjectId,
        /// The preset the shape actually carries.
        preset: String,
        /// The guide the caller named.
        guide: String,
        /// The guides that preset does define; empty for a preset with
        /// no adjustment handles at all.
        defined: &'static [&'static str],
    },
    /// `edit.ext` was `Some((cx, cy))` but `cx < 0 || cy < 0` —
    /// [`crate::tree::Xfrm::set_ext`] returned `false`
    /// ([`crate::tree::Xfrm::set_ext`]'s own doc comment: `a:ext`'s
    /// `cx`/`cy` are ECMA `ST_PositiveCoordinate`, non-negative by the
    /// format's own schema, unlike `a:off`'s signed `x`/`y`), reported
    /// here as a named error rather than silently ignored or clamped
    /// (REL-REQ-5), the same posture [`EditError::InvalidFontSize`]
    /// already takes for its own out-of-range value. Checked *before* the
    /// bytes this call would otherwise return are ever produced — an
    /// invalid extent fails the whole call, never a partial apply on the
    /// bytes a caller actually receives (any `a:off` mutation already
    /// applied to the in-memory, about-to-be-discarded lifted tree before
    /// this check runs is harmless: it never reaches `emit_edited_part` or
    /// the bytes returned to the caller, the same "checked-after-some-
    /// in-memory-mutation, but before any bytes are written" posture
    /// [`EditError::InvalidFontSize`]'s own doc comment already documents
    /// for `bold`/`italic`/`underline`).
    InvalidExtent {
        shape_id: ObjectId,
        cx: i64,
        cy: i64,
    },
    /// [`ShapeTransformEdit`](super::transform::ShapeTransformEdit) passed to
    /// [`set_shape_transform_and_reserialize`](super::transform::set_shape_transform_and_reserialize) had every field `None` — no
    /// actual change requested. Same REL-REQ-5 "report a real, named
    /// condition, not a silent no-op `Ok`" posture
    /// [`EditError::NoStyleChangeRequested`]'s own doc comment already
    /// gives for the run-style entry point.
    NoTransformChangeRequested {
        shape_id: ObjectId,
    },
    /// `new_text` passed to [`set_run_text_and_reserialize`](super::run_text::set_run_text_and_reserialize) contains a
    /// character XML 1.0's own `Char` production
    /// (<https://www.w3.org/TR/xml/#charsets>) excludes from text content
    /// entirely: every C0 control character except tab (`\u{9}`), LF
    /// (`\u{A}`), and CR (`\u{D}`) — i.e. any `char` in `'\u{0}'..='\u{8}'`,
    /// `'\u{B}'..='\u{C}'`, or `'\u{E}'..='\u{1F}'`. Rust's own `String`
    /// already guarantees valid UTF-8 with no unpaired surrogates (XML's
    /// own surrogate exclusion is automatically satisfied), but does *not*
    /// reject these — a caller could otherwise construct a `String`
    /// containing e.g. a raw NUL or vertical-tab character, and naively
    /// writing that into `<a:t>` content (even correctly `&`/`<`/`>`-
    /// escaped, [`xenon_xml::text::escape_text`]'s only concern) would
    /// still produce a document no conformant XML parser can read. Not
    /// itself cited anywhere in this repo's own `specs/*.tex` files
    /// (confirmed by grep before writing this check) — flagged here as a
    /// general, well-established XML-spec constraint, not derived from
    /// this repo's own spec derivation, the same "don't invent a local
    /// citation that doesn't exist" honesty posture
    /// [`crate::tree::Xfrm::set_ext`]'s own doc comment already takes for
    /// ECMA's `ST_PositiveCoordinate`. Checked, and reported here as a
    /// named error, *before* the model is mutated or `pptx_bytes` is even
    /// opened — REL-REQ-5: reject a nonsensical value cleanly rather than
    /// writing malformed XML, the same posture
    /// [`EditError::InvalidFontSize`]/[`EditError::InvalidExtent`] already
    /// take for their own out-of-range values.
    InvalidRunText {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// [`NewShapeSpec::ext`](super::shape_lifecycle::NewShapeSpec::ext) passed to [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize) had
    /// `cx < 0 || cy < 0` — the create-path counterpart of
    /// [`EditError::InvalidExtent`] (identical ECMA `a:ext`/
    /// `ST_PositiveCoordinate` reasoning, [`crate::tree::Xfrm::set_ext`]'s
    /// own doc comment; see that variant's own doc comment rather than
    /// repeating the citation here). Carries `cx`/`cy` only, **no**
    /// `shape_id` — unlike every mutate-path error in this catalog, there
    /// is no shape identity to report yet: this is checked before the
    /// container is even opened or any id minted (the same earliest-
    /// possible "reject before writing anything" point
    /// [`EditError::InvalidRunText`]'s own doc comment already
    /// establishes), so no shape has been named, found, or created at the
    /// point this variant can fire.
    InvalidShapeExtent {
        cx: i64,
        cy: i64,
    },
    /// [`NewShapeSpec::text`](super::shape_lifecycle::NewShapeSpec::text) passed to [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize) was
    /// `Some` and failed [`contains_illegal_xml_char`](super::run_text::contains_illegal_xml_char) — the create-path
    /// counterpart of [`EditError::InvalidRunText`] (identical XML 1.0
    /// `Char`-production reasoning; see that variant's own doc comment for
    /// the full citation). No `shape_id`/`paragraph_index`/`run_index`
    /// fields, for the same "checked before anything exists to name" reason
    /// [`EditError::InvalidShapeExtent`]'s own doc comment gives.
    InvalidShapeText,
    /// [`NewShapeSpec::name`](super::shape_lifecycle::NewShapeSpec::name) passed to [`add_shape_and_reserialize`](super::shape_lifecycle::add_shape_and_reserialize) was
    /// `Some` and failed [`contains_illegal_xml_char`](super::run_text::contains_illegal_xml_char) — same reasoning as
    /// [`EditError::InvalidShapeText`], applied to the shape's own cosmetic
    /// `p:cNvPr@name` instead of its initial text run (this function's own
    /// other fresh, open, caller-supplied string field that gets spliced
    /// into the output XML — see [`crate::emit::synthesize_new_shape_xml`]'s
    /// own doc comment for where each of the two actually lands).
    InvalidShapeName,
    /// `text` passed to [`insert_paragraph_and_reserialize`](super::paragraph::insert_paragraph_and_reserialize) failed
    /// [`contains_illegal_xml_char`](super::run_text::contains_illegal_xml_char) — the paragraph-insert-path
    /// counterpart of [`EditError::InvalidRunText`]/[`EditError::InvalidShapeText`]
    /// (identical guard, identical XML 1.0 `Char`-production citation; see
    /// [`EditError::InvalidRunText`]'s own doc comment rather than
    /// repeating it a third time). Carries `at_index` alongside `shape_id`
    /// — both echoed straight from the caller's own parameters, the same
    /// "checked before this identity is even resolved" posture
    /// [`EditError::InvalidRunText`]'s own doc comment already documents —
    /// rather than a `paragraph_index`/`run_index` pair: there is no
    /// paragraph/run identity to report yet, since this whole call is what
    /// would CREATE one.
    InvalidParagraphText {
        shape_id: ObjectId,
        at_index: u32,
    },
    /// `at_index` passed to [`insert_paragraph_and_reserialize`](super::paragraph::insert_paragraph_and_reserialize) is outside
    /// `0..=body.paragraphs.len()` — the splice-insert counterpart of
    /// [`EditError::ParagraphIndexOutOfRange`], a deliberately SEPARATE
    /// variant rather than a reuse of that one: `ParagraphIndexOutOfRange`'s
    /// own established meaning (every existing call site) is "not a valid
    /// index into the shape's EXISTING paragraphs", `0..len()` — the exact
    /// range every `get`/`get_mut`-style read/edit call in this module
    /// already uses. An INSERT's own `at_index` legitimately allows the
    /// one-PAST-the-end position `len()` itself (append — this variant's
    /// own doc comment states the splice semantics precisely), a genuinely
    /// wider valid range that reusing the same variant would blur.
    ParagraphInsertIndexOutOfRange {
        shape_id: ObjectId,
        at_index: u32,
    },
    /// [`delete_paragraph_and_reserialize`](super::paragraph::delete_paragraph_and_reserialize)'s target shape's `p:txBody` has
    /// exactly one paragraph left, and `paragraph_index` (already confirmed
    /// in range — [`EditError::ParagraphIndexOutOfRange`]'s own check runs
    /// first) names it. ECMA-376's own `CT_TextBody` complex type
    /// (`a:bodyPr` required, then `a:p` with `minOccurs="1"` — confirmed
    /// against the schema directly; not itself cited anywhere in this
    /// repo's own `specs/*.tex` files, confirmed by grep before writing
    /// this check, the same "flag a general ECMA constraint honestly
    /// rather than invent a local citation that doesn't exist" posture
    /// [`crate::tree::Xfrm::set_ext`]'s own doc comment already takes for
    /// `ST_PositiveCoordinate`) requires AT LEAST one `a:p` child on every
    /// `p:txBody` — removing the last one would produce a `p:txBody` with
    /// zero, schema-invalid output no conformant consumer (including this
    /// engine's own future re-read of the file) could rely on. REL-REQ-5:
    /// reject a nonsensical value cleanly rather than write malformed XML,
    /// the same posture every other pre-write guard in this module already
    /// takes.
    CannotDeleteLastParagraph {
        shape_id: ObjectId,
    },
    /// [`split_run_and_reserialize_recording`](super::run_text::split_run_and_reserialize_recording) found the run but cannot
    /// split it there: it is a line break or a field, or the split point
    /// is not strictly inside its text.
    RunNotSplittable {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        reason: &'static str,
    },
    /// [`copy_shape_to_part_and_reserialize_recording`](super::shape_copy::copy_shape_to_part_and_reserialize_recording) found the shape but
    /// cannot carry it to another slide: it is a picture or a frame, it
    /// refers to a relationship of its own slide, or it uses a namespace
    /// prefix the destination does not declare the same way. `reason` is
    /// the sentence for the person who asked.
    ShapeNotCopyable {
        shape_id: ObjectId,
        reason: &'static str,
    },
    /// [`group_shapes_and_reserialize`](super::group::group_shapes_and_reserialize)'s own `shape_ids` had fewer than 2
    /// entries — ECMA's own `p:grpSp` is meaningless around fewer than two
    /// children (a "group" of zero or one shape is not a real grouping
    /// operation), and this module's own "calling an edit function is
    /// itself evidence of an intended change" posture
    /// ([`EditError::NoStyleChangeRequested`]'s own doc comment) applies
    /// here too: a caller passing fewer than 2 ids gets a named, actionable
    /// error rather than either a silent no-op or a degenerate one-shape
    /// group.
    TooFewGroupTargets {
        count: usize,
    },
    /// [`group_shapes_and_reserialize`](super::group::group_shapes_and_reserialize)'s own `shape_ids` contained the
    /// same [`ObjectId`] more than once — an ambiguous request (would this
    /// shape appear once or twice inside the new group's own children?)
    /// rejected outright rather than silently deduplicated, the same
    /// "reject a nonsensical value cleanly" REL-REQ-5 posture every other
    /// validation in this module already takes.
    DuplicateGroupTarget {
        shape_id: ObjectId,
    },
    /// One of [`group_shapes_and_reserialize`](super::group::group_shapes_and_reserialize)'s own `shape_ids` does not
    /// resolve to any [`crate::tree::ShapeNode`] among the named part's own
    /// TOP-LEVEL `p:spTree` children at all — either it does not exist
    /// anywhere in this part's shape tree, or (same "includes: wrong kind"
    /// posture [`EditError::ShapeNotFound`]'s own doc comment already
    /// takes) it does, but only somewhere OTHER than top level — see
    /// [`EditError::GroupTargetNotTopLevel`] for that second, more
    /// specific and more common real-world case, checked and reported
    /// separately since it is actionable in a way "not found at all" is
    /// not (the caller can simply ungroup the containing group first).
    GroupTargetNotFound {
        shape_id: ObjectId,
    },
    /// One of [`group_shapes_and_reserialize`](super::group::group_shapes_and_reserialize)'s own `shape_ids` resolves
    /// to a real [`crate::tree::ShapeNode`] somewhere in the named part's
    /// shape tree, but not as a direct child of `p:spTree` — it is nested
    /// inside some (possibly deeply nested) `p:grpSp` already. v1 scope,
    /// stated plainly (module doc comment): grouping an already-nested
    /// shape into a SECOND, different group is out of scope for this
    /// slice — [`ungroup_shapes_and_reserialize`](super::group::ungroup_shapes_and_reserialize) the shape's own current
    /// containing group first if this is truly what is wanted.
    GroupTargetNotTopLevel {
        shape_id: ObjectId,
    },
    /// One of [`group_shapes_and_reserialize`](super::group::group_shapes_and_reserialize)'s own `shape_ids` has no
    /// `a:xfrm` of its own — typically a placeholder that inherits its
    /// position from its layout.
    ///
    /// **Refused because accepting it did two wrong things at once**, both
    /// found by composing ops rather than by reading this function:
    ///
    /// 1. **It wrote a fabricated coordinate into the document.** The
    ///    group's box is the union of its members' boxes, and
    ///    `node_off_ext` answers `(0, 0)` with zero extent for a node with
    ///    no transform. That point is not where the member is; it is where
    ///    a missing value defaults to. A group containing a title placeholder
    ///    therefore got an `a:off`/`a:chOff` stretched to the slide's
    ///    top-left corner, written as though it were measured.
    /// 2. **It made a group nothing could dissolve.**
    ///    [`ungroup_shapes_and_reserialize`](super::group::ungroup_shapes_and_reserialize) must remap every child's
    ///    `a:xfrm` from child space back to slide space, and refuses a child
    ///    that has none ([`EditError::UngroupChildHasNoXfrm`]). That guard's
    ///    own doc comment calls such a child "adversarial/malformed input" —
    ///    true of a file off the wire, false of a group this crate's own
    ///    grouping op had just built. Group then ungroup was a one-way trip.
    ///
    /// Refusing here restores the pair's symmetry: anything this op accepts,
    /// `ungroup_shapes_and_reserialize` can take apart again. It narrows the
    /// accepted input and changes nothing about any group this op still
    /// builds, so no existing successful call's output moves.
    ///
    /// A caller who wants the placeholder grouped gives it an explicit
    /// position first (`set_shape_transform` writes an `a:xfrm`), after
    /// which it is an ordinary positioned shape and groups normally.
    GroupTargetHasNoXfrm {
        shape_id: ObjectId,
    },
    /// [`ungroup_shapes_and_reserialize`](super::group::ungroup_shapes_and_reserialize)'s own `group_id` does not resolve
    /// to a [`crate::tree::ShapeNode::Group`] among the named part's own
    /// TOP-LEVEL `p:spTree` children — either no node with this id exists
    /// there at all, or one does but it is some other `ShapeNode` kind (a
    /// `p:sp`/`p:pic`/`p:cxnSp`/`p:graphicFrame` is never a group, same
    /// "includes: wrong kind" posture [`EditError::ShapeNotFound`]'s own
    /// doc comment already takes). See
    /// [`EditError::UngroupTargetNotTopLevel`] for the separate, more
    /// specific case where `group_id` resolves to a REAL `p:grpSp`, just
    /// not at top level.
    UngroupTargetNotFound {
        group_id: ObjectId,
    },
    /// [`ungroup_shapes_and_reserialize`](super::group::ungroup_shapes_and_reserialize)'s own `group_id` resolves to a
    /// real `p:grpSp` somewhere in the named part's shape tree, but not as
    /// a direct child of `p:spTree` — it is nested inside some other
    /// `p:grpSp` already. v1 scope, stated plainly (module doc comment,
    /// this crate's own task description's own "reject nested, name it"):
    /// a nested group cannot be dissolved directly by this slice —
    /// [`ungroup_shapes_and_reserialize`](super::group::ungroup_shapes_and_reserialize) the OUTER group first, then this
    /// one, if a full flatten is truly what is wanted.
    UngroupTargetNotTopLevel {
        group_id: ObjectId,
    },
    /// [`ungroup_shapes_and_reserialize`](super::group::ungroup_shapes_and_reserialize)'s own target group was found (its
    /// own [`EditError::UngroupTargetNotFound`]/
    /// [`EditError::UngroupTargetNotTopLevel`] checks both passed) but its
    /// own [`crate::tree::GroupShape::grp_sp_pr`] is `None`, or is `Some`
    /// with [`crate::tree::SpPr::xfrm`] itself `None` — no `a:xfrm` at all
    /// to invert. Every real, schema-valid `p:grpSp` authors `p:grpSpPr`
    /// (`CT_GroupShapeNonVisual`'s own required sibling), and in practice
    /// always gives it a real `a:xfrm` too (a group with no defined
    /// position/size or child-coordinate space is not a meaningful group
    /// to have authored), so this is a defensive, REL-REQ-5-motivated guard
    /// against adversarial/malformed input, the same posture
    /// [`EditError::ShapeHasNoSpPr`]'s own doc comment already states for
    /// its own analogous case one level down.
    UngroupGroupHasNoXfrm {
        group_id: ObjectId,
    },
    /// [`ungroup_shapes_and_reserialize`](super::group::ungroup_shapes_and_reserialize)'s own target group's own
    /// `a:xfrm` carries a `rot`/`flipH`/`flipV` not at ECMA's own default
    /// (identity — `rot` normalizing to exactly `0`, `flipH`/`flipV` both
    /// `false`) — out of v1 scope, stated plainly (this module's own doc
    /// comment: composing a rotated/flipped group wrapper with its own
    /// children's transforms while also inverting the child-coordinate
    /// remap is real, correct behavior a later slice can add, not
    /// attempted here). Every group [`group_shapes_and_reserialize`](super::group::group_shapes_and_reserialize)
    /// itself creates always has identity `rot`/`flipH`/`flipV` (never
    /// synthesizes a rotated fresh group), so this never fires against
    /// this crate's own output — only against a real, externally-authored
    /// group that was additionally rotated/flipped as a whole after
    /// grouping.
    UngroupUnsupportedGroupTransform {
        group_id: ObjectId,
    },
    /// [`ungroup_shapes_and_reserialize`](super::group::ungroup_shapes_and_reserialize)'s own target group's own
    /// child-coordinate remap (`a:ext.cx / a:chExt.cx` vs. `a:ext.cy /
    /// a:chExt.cy`, computed in the exact fixed-point terms
    /// `xenon_layout::affine::child_remap_transform` itself would use — see
    /// this module's own doc comment) is not a UNIFORM, strictly positive
    /// scale across both axes — either axis' own `a:chExt` component is
    /// `<= 0` (LR-A6's own degenerate rule: the renderer itself clamps that
    /// axis' scale to zero, collapsing every child to a single point along
    /// it — never a position-preserving inversion), or the two axes'
    /// resolved scale factors are unequal. Out of v1 scope, stated plainly
    /// (this module's own doc comment): a non-uniform axis scale composed
    /// with either the group's own or a child's own rotation is a real
    /// case ECMA's `a:xfrm` model cannot represent exactly without
    /// introducing shear — rejected outright rather than silently
    /// approximated. Every group [`group_shapes_and_reserialize`](super::group::group_shapes_and_reserialize) itself
    /// creates always has `a:chOff == a:off` and `a:chExt == a:ext`
    /// exactly (scale exactly 1 on both axes, trivially uniform), so this
    /// never fires against this crate's own output either.
    UngroupUnsupportedChildScale {
        group_id: ObjectId,
    },
    /// One child of [`ungroup_shapes_and_reserialize`](super::group::ungroup_shapes_and_reserialize)'s own target group
    /// has no `a:xfrm` to rewrite at all — for a `p:sp`/`p:cxnSp`/`p:pic`
    /// child, its own [`crate::tree::Shape::sp_pr`]/
    /// [`crate::tree::Picture::sp_pr`] is `None`, or is `Some` with
    /// [`crate::tree::SpPr::xfrm`] itself `None`; for a `p:graphicFrame`
    /// child, its own [`crate::tree::GraphicFrame::xfrm`] is `None`
    /// directly (no `p:spPr` wrapper at all — [`crate::tree::GraphicFrame`]'s
    /// own doc comment); for a nested `p:grpSp` child, the same
    /// [`EditError::UngroupGroupHasNoXfrm`] condition one level up, applied
    /// to this child instead of the outer target. A position genuinely
    /// declared in child-coordinate space cannot be remapped to top-level
    /// space without a value to remap FROM — a defensive,
    /// REL-REQ-5-motivated guard against adversarial/malformed input, the
    /// same posture [`EditError::ShapeHasNoSpPr`]'s own doc comment already
    /// states.
    UngroupChildHasNoXfrm {
        group_id: ObjectId,
        child_id: ObjectId,
    },
    /// [`SlideBackgroundEdit::Solid`](super::background::SlideBackgroundEdit::Solid)'s own `rgb_hex` failed
    /// [`parse_rgb_hex`](super::background::parse_rgb_hex)'s six-hex-digit lexical space (ECMA
    /// `ST_HexColorRGB`) -- the background-edit counterpart of
    /// [`EditError::InvalidRunText`]/[`EditError::InvalidExtent`]'s own
    /// "reject a nonsensical value cleanly, never fabricate a substitute"
    /// posture (REL-REQ-5). Checked, and reported here as a named error,
    /// *before* `pptx_bytes` is even opened -- the earliest possible
    /// "reject before writing anything" point, the same one
    /// [`EditError::InvalidRunText`]/[`EditError::InvalidShapeExtent`]'s
    /// own doc comments already establish as this module's standing
    /// discipline.
    InvalidBackgroundHex {
        rgb_hex: String,
    },
    /// [`ShapeFillEdit::Solid`](super::fill::ShapeFillEdit::Solid)'s own `rgb_hex` failed [`parse_rgb_hex`](super::background::parse_rgb_hex)'s
    /// six-hex-digit lexical space (ECMA `ST_HexColorRGB`) -- the
    /// shape-fill counterpart of [`EditError::InvalidBackgroundHex`],
    /// checked *before* `pptx_bytes` is even opened, same posture.
    InvalidFillColor {
        shape_id: ObjectId,
        rgb_hex: String,
    },
    /// [`set_shape_fill_and_reserialize`](super::fill::set_shape_fill_and_reserialize)'s target shape's `p:spPr`
    /// already carries a fill choice this primitive does not recognize/
    /// replace in v1 (`a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`
    /// -- see [`ShapeFillEdit`](super::fill::ShapeFillEdit)'s own doc comment) -- rejected rather than
    /// silently overwritten/corrupted (REL-REQ-5), the same posture
    /// [`EditError::UngroupChildHasNoXfrm`]'s own doc comment already
    /// states for its own adversarial-input guard.
    UnsupportedExistingFill {
        shape_id: ObjectId,
        kind: FillChoiceKind,
    },
    /// [`ShapeLineEdit`](super::line::ShapeLineEdit) passed to [`set_shape_line_and_reserialize`](super::line::set_shape_line_and_reserialize) had
    /// both fields `None` -- no actual change requested. Same REL-REQ-5
    /// "report a real, named condition, not a silent no-op `Ok`" posture
    /// [`EditError::NoStyleChangeRequested`]/
    /// [`EditError::NoTransformChangeRequested`] already establish.
    NoLineChangeRequested {
        shape_id: ObjectId,
    },
    /// [`ShapeLineEdit::rgb_hex`](super::line::ShapeLineEdit::rgb_hex) failed [`parse_rgb_hex`](super::background::parse_rgb_hex) -- the
    /// line-level counterpart of [`EditError::InvalidFillColor`].
    InvalidLineColor {
        shape_id: ObjectId,
        rgb_hex: String,
    },
    /// [`ShapeLineEdit::width_emu`](super::line::ShapeLineEdit::width_emu) was `Some(w)` with `w < 0` --
    /// `a:ln@w` is ECMA `ST_LineWidth` (an alias of the 32-bit
    /// `ST_Coordinate32`), matching [`EditError::InvalidExtent`]'s own
    /// established "reject negative only, no narrower upper bound"
    /// precedent -- see that variant's own doc comment for the full
    /// reasoning, which applies here unchanged.
    InvalidLineWidth {
        shape_id: ObjectId,
        width_emu: i64,
    },
    /// [`set_shape_line_and_reserialize`](super::line::set_shape_line_and_reserialize)'s target shape already has an
    /// `a:ln` whose own nested fill choice is not `a:noFill`/
    /// `a:solidFill` -- the line-level counterpart of
    /// [`EditError::UnsupportedExistingFill`], one schema level deeper.
    UnsupportedExistingLineFill {
        shape_id: ObjectId,
        kind: FillChoiceKind,
    },
    /// [`ShapeShadowEdit::rgb_hex`](super::shadow::ShapeShadowEdit::rgb_hex) failed [`parse_rgb_hex`](super::background::parse_rgb_hex) -- the
    /// shadow-color counterpart of [`EditError::InvalidFillColor`]/
    /// [`EditError::InvalidLineColor`].
    InvalidShadowColor {
        shape_id: ObjectId,
        rgb_hex: String,
    },
    /// [`ShapeShadowEdit::alpha_pct1000`](super::shadow::ShapeShadowEdit::alpha_pct1000) was `> 100_000` -- ECMA
    /// `a:alpha@val` is `ST_PositiveFixedPercentage`, `0..=100_000`
    /// thousandths of a percent (100`000` = 100%); `u32` already excludes
    /// negative, so this is the only bound left to reject, the same
    /// "reject a nonsensical value cleanly rather than write malformed XML"
    /// posture (REL-REQ-5) every numeric guard in this module already
    /// takes.
    InvalidShadowAlpha {
        shape_id: ObjectId,
        alpha_pct1000: u32,
    },
    /// [`ShapeShadowEdit::blur_emu`](super::shadow::ShapeShadowEdit::blur_emu) was negative -- `a:outerShdw@blurRad`
    /// is ECMA `ST_PositiveCoordinate`, matching
    /// [`EditError::InvalidExtent`]/[`EditError::InvalidLineWidth`]'s own
    /// established "reject negative only, no narrower upper bound"
    /// precedent -- see [`EditError::InvalidLineWidth`]'s own doc comment
    /// for the full reasoning, which applies here unchanged.
    InvalidShadowBlur {
        shape_id: ObjectId,
        blur_emu: i64,
    },
    /// [`ShapeShadowEdit::dist_emu`](super::shadow::ShapeShadowEdit::dist_emu) was negative -- `a:outerShdw@dist` is
    /// also ECMA `ST_PositiveCoordinate`; same reasoning as
    /// [`EditError::InvalidShadowBlur`], the other of `a:outerShdw`'s two
    /// coordinate attributes.
    InvalidShadowDistance {
        shape_id: ObjectId,
        dist_emu: i64,
    },
    /// [`ShapeShadowEdit::direction_60kdeg`](super::shadow::ShapeShadowEdit::direction_60kdeg) was `>= 21_600_000`
    /// (`360 * 60000`, [`FULL_CIRCLE_60K_LOCAL`](super::group::FULL_CIRCLE_60K_LOCAL)) -- `a:outerShdw@dir` is
    /// ECMA `ST_PositiveFixedAngle`, a genuinely NARROWER type than
    /// `a:xfrm@rot`'s own `ST_Angle` (any `i32`, unbounded --
    /// [`crate::tree::Xfrm::set_rotation`]'s own doc comment) despite both
    /// sharing the same 60,000ths-of-a-degree unit -- so this primitive
    /// does NOT mirror `set_rotation`'s own unbounded-accept posture here
    /// (checked and rejected honestly per REL-REQ-5, rather than silently
    /// writing a `dir` value ECMA's own schema does not admit); `u32`
    /// already excludes negative, so `0..21_600_000` is the accepted range.
    InvalidShadowDirection {
        shape_id: ObjectId,
        direction_60kdeg: u32,
    },
    /// [`set_shape_shadow_and_reserialize`](super::shadow::set_shape_shadow_and_reserialize)'s target shape's `p:spPr`
    /// already has an `a:effectDag` occupying the `EG_EffectProperties`
    /// slot this primitive writes into -- ECMA's OTHER `EG_EffectProperties`
    /// choice (`CT_EffectContainer`, a general effect-composition tree),
    /// which this crate does not parse at all (unlike `a:effectLst`, whose
    /// identity alone is exactly what this primitive understands and
    /// replaces). Rejected -- for both a `Some(shadow)` write AND a `None`
    /// removal request alike -- rather than silently destroyed, the same
    /// REL-REQ-5 posture [`EditError::UnsupportedExistingFill`]/
    /// [`EditError::UnsupportedExistingLineFill`] already establish one
    /// schema slot each earlier; unlike those two, there is no `kind` field
    /// here to distinguish -- `EG_EffectProperties` is a strict two-way
    /// choice and this primitive already understands the other one, so
    /// "unsupported" only ever means `a:effectDag`.
    UnsupportedExistingEffect {
        shape_id: ObjectId,
    },
    /// [`add_slide_and_reserialize`](super::slide_add::add_slide_and_reserialize)'s own target `/ppt/presentation.xml`
    /// has no `p:sldIdLst` element at all among its root's own direct
    /// children -- v1 scope, stated plainly (that function's own doc
    /// comment): ECMA's `CT_Presentation` makes `p:sldIdLst` itself
    /// optional (`minOccurs="0"`), and synthesizing a brand-new one in the
    /// schema-correct position among `p:presentation`'s own other optional
    /// children (`p:sldMasterIdLst`, `p:notesMasterIdLst?`,
    /// `p:handoutMasterIdLst?`, then `p:sldIdLst?`) is a real, separate
    /// concern this primitive does not attempt -- every deck this
    /// primitive is actually meant for (one already carrying at least one
    /// slide, the whole "add ANOTHER slide" scenario) already has a real
    /// `p:sldIdLst` housing that existing slide's own entry, so this is a
    /// defensive guard against adversarial/degenerate input, not an
    /// expected real-world case, the same posture
    /// [`EditError::ShapeHasNoSpPr`]'s own doc comment already states for
    /// its own analogous guard one level down.
    PresentationHasNoSldIdLst {
        part_name: String,
    },
    /// [`add_slide_and_reserialize`](super::slide_add::add_slide_and_reserialize)'s own target `/ppt/presentation.xml`
    /// root has no `xmlns`/`xmlns:*` declaration at all for the
    /// presentationml namespace, or (checked separately, same variant) for
    /// the relationships namespace ([`crate::lift::NS_PML`]/
    /// [`crate::lift::NS_REL`], either the Transitional or Strict
    /// spelling) -- this primitive needs the file's OWN chosen prefix for
    /// each to author a namespace-consistent new `p:sldId`/`r:id`, and
    /// refuses to fabricate a substitute (REL-REQ-5: "never fabricate a
    /// substitute", the same posture [`EditError::InvalidFontSize`]'s own
    /// doc comment already establishes) rather than guess `"p"`/`"r"` and
    /// risk emitting a reference to an undeclared prefix. Every real
    /// `p:presentation` part declares both (confirmed against every
    /// `corpus/00_smoke/*.pptx` fixture before writing this primitive), so
    /// this is a defensive guard against adversarial/malformed input, not
    /// an expected real-world case.
    PresentationMissingNamespaceDeclaration {
        part_name: String,
    },
    /// [`add_slide_and_reserialize`](super::slide_add::add_slide_and_reserialize)'s own `/ppt/slides/_rels/slide1.xml.rels`
    /// parses, but none of its own `Relationship` rows has a `Type` whose
    /// last `/`-separated path segment is `slideLayout` -- this primitive
    /// always reuses slide 1's own layout relationship for the freshly
    /// created slide (v1 scope, stated plainly in that function's own doc
    /// comment: choosing a *different* layout is out of scope), so it has
    /// nothing to copy when slide 1 itself has none. Every real,
    /// schema-valid slide has exactly one (`CT_Slide`'s own required
    /// `p:sld` -> layout relationship), so this is a defensive guard
    /// against adversarial/malformed input, not an expected real-world
    /// case.
    Slide1HasNoLayoutRelationship,
    /// [`add_slide_and_reserialize`](super::slide_add::add_slide_and_reserialize)'s own freshly-minted part name (or its
    /// own `.rels` sibling) already names an existing package member --
    /// believed UNREACHABLE against any package this crate's own
    /// primitives could have produced (this primitive's own
    /// [`mint_next_slide_number`](super::slide_add::mint_next_slide_number) always mints one past the highest
    /// existing `/ppt/slides/slideN.xml`, and no primitive in this crate
    /// deletes a slide part yet, so no gap-then-reuse scenario a future
    /// delete-slide primitive might introduce can arise today) -- checked
    /// and reported rather than silently overwriting a real, unrelated
    /// existing part, the same REL-REQ-5 "checked rather than assumed"
    /// posture this crate's read side already takes throughout
    /// `xenon_model::lift` for facts just as apparently obvious.
    NewPartNameCollision {
        name: String,
    },
    /// [`set_paragraph_alignment_and_reserialize`](super::paragraph::set_paragraph_alignment_and_reserialize)'s target paragraph has a
    /// real `a:pPr` element in the source XML, but [`crate::lift::lift_part`]'s
    /// own attribute trial failed on it (an unrecognized `@algn`, or a
    /// non-numeric `@lvl`/`@marL`/`@marR`/`@indent`/`@defTabSz`, or a
    /// non-boolean `@rtl`) -- [`crate::tree::Paragraph::props`] reads
    /// `None` in this case too, the SAME value a genuinely `a:pPr`-less
    /// paragraph produces (that struct's own doc comment states the
    /// ambiguity plainly), so this primitive re-checks the raw XML
    /// directly ([`crate::lift::paragraph_has_ppr_element`]) before ever
    /// treating `None` as "safe to fresh-insert into". Synthesizing a
    /// brand-new `<a:pPr algn="..."/>` here regardless would produce a
    /// second, schema-invalid `a:pPr` sibling to the one already preserved
    /// verbatim in [`crate::tree::Paragraph::unknown`] -- rejected outright
    /// instead (REL-REQ-5: preserve the authored value, never write
    /// malformed XML around it). Only ever raised when `align` is actually
    /// `Some` -- a `None` request (clear/ensure-absent) is satisfied by
    /// leaving the preserved-verbatim `a:pPr` alone, so it never needs this
    /// guard (see [`set_paragraph_alignment_and_reserialize`](super::paragraph::set_paragraph_alignment_and_reserialize)'s own doc
    /// comment).
    ParagraphHasUnparseableProperties {
        shape_id: ObjectId,
        paragraph_index: u32,
    },
    /// `text` passed to [`add_title_and_reserialize`](super::title::add_title_and_reserialize) contains an XML 1.0
    /// `Char`-illegal character -- the title-path counterpart of
    /// [`EditError::InvalidShapeText`]/[`EditError::InvalidParagraphText`]
    /// (identical guard, identical citation; see
    /// [`EditError::InvalidRunText`]'s own doc comment rather than
    /// repeating it again). No shape identity carried -- checked before
    /// `pptx_bytes` is even opened, before either the existing-title
    /// lookup or a fresh id could exist to name, the same earliest-
    /// possible "reject before writing anything" point every other
    /// create/insert path in this module already establishes.
    InvalidTitleText,
    /// [`add_title_and_reserialize`](super::title::add_title_and_reserialize)'s target slide's own `slideLayout`
    /// relationship could not be resolved to a real, shape-bearing layout
    /// part -- collapses every mechanical sub-failure into one named
    /// condition (no `.rels` part for the slide at all; the `.rels` part
    /// has no `slideLayout`-typed relationship; the relationship's own
    /// `Target` does not resolve to a real member of this package; the
    /// resolved part has no `p:cSld/p:spTree` spine), the same "collapse
    /// defensive sub-cases a caller cannot usefully act on differently"
    /// posture [`EditError::PartNotShapeBearing`]'s own doc comment
    /// already takes for its own "or `lift_part` otherwise returned
    /// `None`" clause. A real container/XML-parse failure reading either
    /// part instead surfaces as [`EditError::Container`]/
    /// [`EditError::Xml`]/[`EditError::Lift`] (via `?`, unchanged, generic,
    /// undifferentiated-by-part meaning) -- this variant means "no usable
    /// layout could be identified at all", not "a part's bytes were
    /// corrupt".
    SlideLayoutNotFound {
        part_name: String,
    },
    /// [`add_title_and_reserialize`](super::title::add_title_and_reserialize)'s target slide's own layout WAS
    /// resolved (unlike [`EditError::SlideLayoutNotFound`]) and lifted
    /// successfully, but its top-level `p:spTree` has no shape carrying
    /// `p:nvSpPr/p:nvPr/p:ph[@type="title"]` at all -- this primitive
    /// never fabricates a placeholder position with nothing in the layout
    /// chain to inherit from (see that function's own doc comment).
    /// `layout_part_name` names the layout actually checked, so a caller
    /// can go look at exactly the part this error is about, not just the
    /// slide that references it.
    LayoutHasNoTitlePlaceholder {
        part_name: String,
        layout_part_name: String,
    },
    /// [`crate::emit::emit_edited_part`] returned `None` against the same
    /// identity [`locate_run_props_mut`](super::locate::locate_run_props_mut)/`set_shape_transform_and_reserialize`'s
    /// own shape lookup just successfully mutated — a detected internal
    /// inconsistency between the two path-walks, never expected to fire;
    /// reported rather than panicked (REL-REQ-5).
    /// [`ParagraphBulletEdit::Char`](super::bullet::ParagraphBulletEdit::Char) passed to
    /// [`set_paragraph_bullet_and_reserialize`](super::bullet::set_paragraph_bullet_and_reserialize) contains a character XML
    /// 1.0's own `Char` production (<https://www.w3.org/TR/xml/#charsets>)
    /// excludes from content entirely -- the same C0-control-range test
    /// [`EditError::InvalidRunText`]'s own doc comment fully cites, applied
    /// to a single `char` rather than a `String` (every legal `char` value
    /// outside that excluded range, tab/LF/CR included, is written
    /// attribute-escaped by [`crate::emit::render_bullet_xml`] instead of
    /// rejected -- see that function's own doc comment for why an
    /// ATTRIBUTE value, unlike `a:t`'s own element content, additionally
    /// needs `&`/`<`/`>`/quote escaping and a numeric-character-reference
    /// fallback for literal tab/LF/CR). Checked *before* `pptx_bytes` is
    /// even opened, the same earliest-possible "reject before writing
    /// anything" point [`EditError::InvalidRunText`]'s own doc comment
    /// already establishes.
    InvalidBulletChar {
        shape_id: ObjectId,
        paragraph_index: u32,
        ch: char,
    },
    /// [`ParagraphBulletEdit::AutoNum`](super::bullet::ParagraphBulletEdit::AutoNum)'s own `scheme` is not one of ECMA
    /// `ST_TextAutonumberScheme`'s 41 named values (`a:buAutoNum@type`'s
    /// own closed vocabulary -- see `AUTONUM_SCHEMES`'s own doc comment
    /// for where that list is transcribed and cross-checked) -- rejected
    /// outright rather than written verbatim (REL-REQ-5: this attribute's
    /// own ECMA type is a closed enumeration, not an open lexical space
    /// like [`parse_rgb_hex`](super::background::parse_rgb_hex)'s six-hex-digit pattern, so anything outside
    /// the 41 named values would be schema-invalid output). Checked, and
    /// reported here as a named error, *before* `pptx_bytes` is even
    /// opened, the same earliest-possible "reject before writing anything"
    /// point [`EditError::InvalidRunText`]'s own doc comment already
    /// establishes. Case-sensitive, exact-match only -- ECMA's own
    /// `xsd:token`/`xsd:enumeration` base gives no case-insensitivity rule,
    /// so `"ArabicPeriod"` is rejected exactly like any other non-member
    /// string, not silently folded to `"arabicPeriod"`.
    InvalidAutoNumScheme {
        shape_id: ObjectId,
        paragraph_index: u32,
        scheme: String,
    },
    /// [`set_paragraph_bullet_and_reserialize`](super::bullet::set_paragraph_bullet_and_reserialize)'s target paragraph has a
    /// real `a:pPr` element in the source XML, but [`crate::lift::lift_part`]'s
    /// own attribute trial failed on it -- [`crate::tree::Paragraph::props`]
    /// reads `None` in this case too, the SAME value a genuinely
    /// `a:pPr`-less paragraph produces, so this primitive re-checks the raw
    /// XML directly ([`crate::lift::paragraph_has_ppr_element`]) before
    /// ever treating `None` as "safe to fresh-insert into" -- the identical
    /// ambiguity, identical guard, and identical citation
    /// [`EditError::ParagraphHasUnparseableProperties`]'s own doc comment
    /// already gives for [`set_paragraph_alignment_and_reserialize`](super::paragraph::set_paragraph_alignment_and_reserialize)'s own
    /// analogous case one primitive over; kept as this primitive's own
    /// separate variant rather than reusing that one directly -- matching
    /// this catalog's own established "one variant per call site" posture
    /// even for a structurally identical check (e.g.
    /// [`EditError::InvalidRunText`]/[`EditError::InvalidParagraphText`]/
    /// [`EditError::InvalidShapeText`], three separate variants for the
    /// same [`contains_illegal_xml_char`](super::run_text::contains_illegal_xml_char) guard at three call sites).
    /// Unlike that align-path guard, this one fires UNCONDITIONALLY
    /// whenever it applies -- [`ParagraphBulletEdit`](super::bullet::ParagraphBulletEdit) has no "leave `a:pPr`
    /// alone" variant the way `align: None` is for that primitive; every
    /// one of this primitive's three variants writes something into
    /// `a:pPr`, so there is no edit shape here that stays safe merely by
    /// leaving a preserved-verbatim, unparseable `a:pPr` untouched.
    ParagraphBulletHasUnparseableProperties {
        shape_id: ObjectId,
        paragraph_index: u32,
    },
    /// [`set_run_hyperlink_and_reserialize`](super::hyperlink::set_run_hyperlink_and_reserialize)'s own `url` was `Some(u)` with
    /// `u` empty, or containing a character XML 1.0's own `Char`
    /// production excludes (the same C0-control-character set
    /// [`EditError::InvalidRunText`]'s own doc comment cites in full —
    /// that production applies equally to attribute values, not just text
    /// content, and `u` becomes `a:Relationship@Target`, an attribute
    /// value). Checked, and reported here as a named error, *before*
    /// `pptx_bytes` is even opened — the same earliest-possible
    /// "reject before writing anything" point every other fresh-string
    /// validation in this module already establishes. **Full URL syntax
    /// validation is explicitly out of scope** — stated plainly, not
    /// silently assumed: this check only guards against a value that
    /// would corrupt the surrounding XML or violate XML 1.0's own
    /// character set; a syntactically well-formed-XML-safe string that is
    /// nonetheless not a real, resolvable URL (`"not a url"`, `"@@@"`,
    /// …) is accepted as-is, matching REL-REQ-5's "preserve the caller's
    /// authored value, never second-guess it beyond what correctness
    /// requires" posture.
    InvalidHyperlinkUrl {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// [`set_run_hyperlink_and_reserialize`](super::hyperlink::set_run_hyperlink_and_reserialize)'s own `url` was `None` but
    /// the target run already has no `a:hlinkClick` at all (neither typed
    /// into [`crate::tree::RunProps::hlink_click`] nor present-but-
    /// unsupported — [`EditError::UnsupportedExistingHyperlink`] fires
    /// first for that second case) — no actual change requested. Same
    /// REL-REQ-5 "report a real, named condition, not a silent no-op
    /// `Ok`" posture [`EditError::NoStyleChangeRequested`]/
    /// [`EditError::NoTransformChangeRequested`]/
    /// [`EditError::NoLineChangeRequested`] already establish. Unlike
    /// those three, only the REMOVE direction (`url: None`) can ever
    /// trigger this — a `url: Some(...)` call always mints a fresh `r:id`
    /// and writes, even when the new URL string happens to equal an
    /// already-authored one (this primitive never compares URL text, the
    /// same "always writes, never diffs against the prior value" posture
    /// [`set_run_color_and_reserialize`](super::run_style::set_run_color_and_reserialize)'s own repeated-color call already
    /// takes).
    NoHyperlinkChangeRequested {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// [`set_run_hyperlink_and_reserialize`](super::hyperlink::set_run_hyperlink_and_reserialize)'s target run's `a:rPr` has a
    /// real `a:hlinkClick` child in the source XML, but
    /// [`crate::lift::hlink_click_fields`]'s own trial failed on it
    /// (missing `@r:id`, or carrying an `a:snd`/`a:extLst` child neither
    /// this primitive nor the read side decomposes) — so
    /// [`crate::tree::RunProps::hlink_click`] reads `None`, the SAME value
    /// a genuinely hyperlink-less run produces. Detected via
    /// [`crate::lift::scan_rpr_has_hlink_click`]'s own raw re-check before
    /// EITHER a `url: Some(...)` insert (which would otherwise splice in a
    /// SECOND, schema-invalid `a:hlinkClick` sibling to the one already
    /// preserved verbatim in [`crate::tree::RunProps::unknown`]) or a
    /// `url: None` "remove" request (which would otherwise misreport
    /// [`EditError::NoHyperlinkChangeRequested`] when a hyperlink-shaped
    /// element genuinely IS present, just not one this primitive
    /// understands) is attempted — rejected outright instead (REL-REQ-5:
    /// preserve the authored value, never write malformed XML around it,
    /// never silently misreport what is actually there).
    UnsupportedExistingHyperlink {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    Internal {
        detail: String,
    },
    /// The final ZIP assembly failed (format-limit class — see
    /// [`WriteError`]).
    Write(WriteError),
    /// This mutation's own IO-REQ-22 declaration could not be recorded
    /// because the log refused to grow (Appendix H A17's op-count ceiling
    /// — see [`ChangeSetError`]).
    ///
    /// Unreachable through this module's *current* entry points, and
    /// deliberately so rather than accidentally: every recording primitive
    /// here builds a **fresh** [`ChangeSet`](xenon_opc::changeset::ChangeSet) per call and puts at most
    /// seven records in it, so it cannot approach a 65,536-record ceiling.
    /// The variant exists because the ceiling is enforced by the type on
    /// every growth path rather than by convention at each call site — the
    /// only arrangement under which a *future* primitive that records
    /// per-shape or per-run (where the record count scales with document
    /// content rather than being a small constant) inherits the protection
    /// instead of having to remember it. Propagating rather than
    /// unwrapping is what keeps that future honest: a breach surfaces as a
    /// refused edit, never as a panic and never as a log that silently
    /// stopped recording (which `xenon_opc::package_loss` would then read
    /// as an *unexplained* delta — the exact zero-silent-loss failure
    /// IO-A4 exists to prevent).
    ChangeSet(ChangeSetError),
}

impl core::fmt::Display for EditError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            EditError::Container(e) => write!(f, "{e}"),
            EditError::Xml(e) => write!(f, "{e}"),
            EditError::Lift(e) => write!(f, "{e}"),
            EditError::PartNotFound { name } => write!(f, "no such part: {name}"),
            EditError::PartNotShapeBearing { name } => {
                write!(f, "part has no shape tree: {name}")
            }
            EditError::ShapeNotFound { shape_id } => {
                write!(f, "no shape with id {}", shape_id.to_hex())
            }
            EditError::ShapeHasNoTextBody { shape_id } => {
                write!(f, "shape {} has no p:txBody", shape_id.to_hex())
            }
            EditError::ParagraphIndexOutOfRange {
                shape_id,
                paragraph_index,
            } => write!(
                f,
                "shape {}: paragraph_index {paragraph_index} out of range",
                shape_id.to_hex()
            ),
            EditError::RunIndexOutOfRange {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run_index {run_index} out of range",
                shape_id.to_hex()
            ),
            EditError::RunHasNoProperties {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index} has no a:rPr",
                shape_id.to_hex()
            ),
            EditError::InvalidFontSize {
                shape_id,
                paragraph_index,
                run_index,
                centipt,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index}: font size {centipt} \
                 centipt out of range ({:?})",
                shape_id.to_hex(),
                crate::tree::RunProps::SZ_CENTIPT_RANGE
            ),
            EditError::ParagraphLevelOutOfRange {
                shape_id,
                paragraph_index,
                level,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}: outline level {level} out of range (0..=8)",
                shape_id.to_hex()
            ),
            EditError::InvalidImage { shape_id, detail } => write!(
                f,
                "shape {}: {detail}",
                shape_id.to_hex()
            ),
            EditError::PartMissingNamespaceDeclaration { part_name } => write!(
                f,
                "{part_name} does not declare the relationships namespace, so a picture \
                 fill has no prefix to reference its image with"
            ),
            EditError::InvalidGradient { shape_id, detail } => write!(
                f,
                "shape {}: {detail}",
                shape_id.to_hex()
            ),
            EditError::SlideIndexOutOfRange { index, count } => write!(
                f,
                "slide index {index} is out of range (deck has {count} slide(s), 0-based)"
            ),
            EditError::CannotDeleteLastSlide => write!(
                f,
                "cannot delete the only slide: a presentation must keep at least one"
            ),
            EditError::SlideRelationshipBroken { rid } => write!(
                f,
                "p:sldId names relationship {rid}, which does not resolve to a slide part"
            ),
            EditError::ShapeHasNoBodyProps { shape_id } => write!(
                f,
                "shape {}: text body has no usable a:bodyPr to edit",
                shape_id.to_hex()
            ),
            EditError::NoStyleChangeRequested {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index}: RunStyleEdit had no \
                 fields set -- nothing to do",
                shape_id.to_hex()
            ),
            EditError::ShapeHasNoSpPr { shape_id } => {
                write!(f, "shape {} has no p:spPr", shape_id.to_hex())
            }
            EditError::ShapeHasNoPresetGeometry { shape_id } => write!(
                f,
                "shape {} has no a:prstGeom, so it has no adjustment handles",
                shape_id.to_hex()
            ),
            EditError::InvalidSlideSize { cx_emu, cy_emu } => write!(
                f,
                "slide size cx={cx_emu} cy={cy_emu} invalid -- both must be positive"
            ),
            EditError::PresentationHasNoSlideSize { part_name } => {
                write!(f, "{part_name} has no p:sldSz")
            }
            EditError::SlideHasNoCSld { part_name } => {
                write!(f, "{part_name} has no p:cSld")
            }
            EditError::InvalidNotesText { slide_index } => write!(
                f,
                "slide {slide_index}: the notes contain a character XML cannot store"
            ),
            EditError::PresentationHasNoTheme => write!(
                f,
                "the presentation relates no theme, so a notes master cannot be created"
            ),
            EditError::InvalidAlpha {
                shape_id,
                alpha_pct1000,
            } => write!(
                f,
                "shape {}: opacity {alpha_pct1000} is outside 0..=100000 (thousandths of \
                 a percent; 100000 is fully opaque)",
                shape_id.to_hex()
            ),
            EditError::ShapeHasNoSolidColor { shape_id, line } => write!(
                f,
                "shape {} has no solid {} colour of its own to make transparent",
                shape_id.to_hex(),
                if *line { "outline" } else { "fill" }
            ),
            EditError::NotAPicture { shape_id } => write!(
                f,
                "object {} is not a picture (p:pic), so it has no crop of its own",
                shape_id.to_hex()
            ),
            EditError::InvalidCrop {
                shape_id,
                l,
                t,
                r,
                b,
            } => write!(
                f,
                "picture {}: crop l={l} t={t} r={r} b={b} (thousandths of a percent) leaves \
                 nothing of the picture or reaches more than ten times its size past an edge",
                shape_id.to_hex()
            ),
            EditError::PictureIsTiled { shape_id } => write!(
                f,
                "picture {} is tiled (a:tile); a crop is not written to a tiled picture",
                shape_id.to_hex()
            ),
            EditError::InvalidSoftEdgeRadius {
                shape_id,
                radius_emu,
            } => write!(
                f,
                "shape {}: soft-edge radius {radius_emu} is negative -- a:softEdge@rad is \
                 ECMA ST_PositiveCoordinate",
                shape_id.to_hex()
            ),
            EditError::AdjustGuideNotOnPreset {
                shape_id,
                preset,
                guide,
                defined,
            } => {
                if defined.is_empty() {
                    write!(
                        f,
                        "shape {}: preset {preset:?} has no adjustment handles (asked for {guide:?})",
                        shape_id.to_hex()
                    )
                } else {
                    write!(
                        f,
                        "shape {}: preset {preset:?} defines {defined:?}, not {guide:?}",
                        shape_id.to_hex()
                    )
                }
            }
            EditError::InvalidExtent { shape_id, cx, cy } => write!(
                f,
                "shape {}: extent cx={cx} cy={cy} invalid -- a:ext's cx/cy are ECMA \
                 ST_PositiveCoordinate, both must be >= 0",
                shape_id.to_hex()
            ),
            EditError::NoTransformChangeRequested { shape_id } => write!(
                f,
                "shape {}: ShapeTransformEdit had no fields set -- nothing to do",
                shape_id.to_hex()
            ),
            EditError::InvalidRunText {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index}: new_text contains an \
                 illegal XML C0 control character (only tab/LF/CR are legal among \
                 U+0000..U+001F)",
                shape_id.to_hex()
            ),
            EditError::InvalidShapeExtent { cx, cy } => write!(
                f,
                "add_shape: extent cx={cx} cy={cy} invalid -- a:ext's cx/cy are ECMA \
                 ST_PositiveCoordinate, both must be >= 0"
            ),
            EditError::InvalidShapeText => write!(
                f,
                "add_shape: spec.text contains an illegal XML C0 control character (only \
                 tab/LF/CR are legal among U+0000..U+001F)"
            ),
            EditError::InvalidShapeName => write!(
                f,
                "add_shape: spec.name contains an illegal XML C0 control character (only \
                 tab/LF/CR are legal among U+0000..U+001F)"
            ),
            EditError::InvalidParagraphText { shape_id, at_index } => write!(
                f,
                "shape {}: insert_paragraph at_index {at_index}: text contains an illegal XML \
                 C0 control character (only tab/LF/CR are legal among U+0000..U+001F)",
                shape_id.to_hex()
            ),
            EditError::ParagraphInsertIndexOutOfRange { shape_id, at_index } => write!(
                f,
                "shape {}: at_index {at_index} out of range for paragraph insertion (valid \
                 range is 0..=len())",
                shape_id.to_hex()
            ),
            EditError::RunNotSplittable {
                shape_id,
                paragraph_index,
                run_index,
                reason,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index} cannot be split -- {reason}",
                shape_id.to_hex()
            ),
            EditError::ShapeNotCopyable { shape_id, reason } => write!(
                f,
                "shape {}: cannot be copied to another slide -- {reason}",
                shape_id.to_hex()
            ),
            EditError::CannotDeleteLastParagraph { shape_id } => write!(
                f,
                "shape {}: cannot delete its only remaining paragraph -- ECMA-376 CT_TextBody \
                 requires a:p minOccurs=1",
                shape_id.to_hex()
            ),
            EditError::TooFewGroupTargets { count } => write!(
                f,
                "group: {count} shape id(s) given -- at least 2 are required to form a group"
            ),
            EditError::DuplicateGroupTarget { shape_id } => write!(
                f,
                "group: shape id {} was given more than once",
                shape_id.to_hex()
            ),
            EditError::GroupTargetNotFound { shape_id } => {
                write!(f, "group: no top-level shape with id {}", shape_id.to_hex())
            }
            EditError::GroupTargetNotTopLevel { shape_id } => write!(
                f,
                "group: shape {} exists but is already nested inside another group",
                shape_id.to_hex()
            ),
            EditError::GroupTargetHasNoXfrm { shape_id } => write!(
                f,
                "group: shape {} has no a:xfrm of its own (it inherits its position, \
                 e.g. from a layout placeholder), so it cannot be placed in a group -- \
                 and a group containing it could never be ungrouped; give it an explicit \
                 position with set_shape_transform first",
                shape_id.to_hex()
            ),
            EditError::UngroupTargetNotFound { group_id } => write!(
                f,
                "ungroup: no top-level group with id {}",
                group_id.to_hex()
            ),
            EditError::UngroupTargetNotTopLevel { group_id } => write!(
                f,
                "ungroup: group {} exists but is nested inside another group",
                group_id.to_hex()
            ),
            EditError::UngroupGroupHasNoXfrm { group_id } => write!(
                f,
                "ungroup: group {} has no p:grpSpPr/a:xfrm to invert",
                group_id.to_hex()
            ),
            EditError::UngroupUnsupportedGroupTransform { group_id } => write!(
                f,
                "ungroup: group {}'s own rot/flipH/flipV is not the ECMA default -- unsupported \
                 in v1",
                group_id.to_hex()
            ),
            EditError::UngroupUnsupportedChildScale { group_id } => write!(
                f,
                "ungroup: group {}'s own child-coordinate remap is not a uniform positive scale \
                 -- unsupported in v1",
                group_id.to_hex()
            ),
            EditError::UngroupChildHasNoXfrm { group_id, child_id } => write!(
                f,
                "ungroup: group {}'s child {} has no a:xfrm to rewrite",
                group_id.to_hex(),
                child_id.to_hex()
            ),
            EditError::InvalidBackgroundHex { rgb_hex } => write!(
                f,
                "set_slide_background: rgb_hex {rgb_hex:?} invalid -- must be exactly six ASCII \
                 hex digits (ECMA ST_HexColorRGB), no '#' prefix"
            ),
            EditError::InvalidFillColor { shape_id, rgb_hex } => write!(
                f,
                "shape {}: rgb_hex {rgb_hex:?} invalid -- must be exactly six ASCII hex digits \
                 (ECMA ST_HexColorRGB), no '#' prefix",
                shape_id.to_hex()
            ),
            EditError::UnsupportedExistingFill { shape_id, kind } => write!(
                f,
                "shape {}: p:spPr already has a fill choice ({kind:?}) this primitive will \
                 not overwrite, because it cannot read all of it. a:noFill and a:solidFill \
                 are always replaceable; an a:gradFill is replaceable only when every part \
                 of it is one this engine itself writes (sRGB stops, a:lin or a:path), and an a:blipFill likewise (a plain stretched image, no crop, tile or effects); \
                 a:pattFill/a:grpFill never are",
                shape_id.to_hex()
            ),
            EditError::NoLineChangeRequested { shape_id } => write!(
                f,
                "shape {}: ShapeLineEdit had no fields set -- nothing to do",
                shape_id.to_hex()
            ),
            EditError::InvalidLineColor { shape_id, rgb_hex } => write!(
                f,
                "shape {}: rgb_hex {rgb_hex:?} invalid -- must be exactly six ASCII hex digits \
                 (ECMA ST_HexColorRGB), no '#' prefix",
                shape_id.to_hex()
            ),
            EditError::InvalidLineWidth {
                shape_id,
                width_emu,
            } => write!(
                f,
                "shape {}: line width {width_emu} invalid -- a:ln@w is ECMA ST_LineWidth, must \
                 be >= 0",
                shape_id.to_hex()
            ),
            EditError::UnsupportedExistingLineFill { shape_id, kind } => write!(
                f,
                "shape {}: a:ln already has a nested fill choice ({kind:?}) this primitive does \
                 not recognize/replace in v1 -- only a:noFill/a:solidFill are supported",
                shape_id.to_hex()
            ),
            EditError::InvalidShadowColor { shape_id, rgb_hex } => write!(
                f,
                "shape {}: rgb_hex {rgb_hex:?} invalid -- must be exactly six ASCII hex digits \
                 (ECMA ST_HexColorRGB), no '#' prefix",
                shape_id.to_hex()
            ),
            EditError::InvalidShadowAlpha {
                shape_id,
                alpha_pct1000,
            } => write!(
                f,
                "shape {}: shadow alpha {alpha_pct1000} invalid -- a:alpha@val is ECMA \
                 ST_PositiveFixedPercentage, must be <= 100000",
                shape_id.to_hex()
            ),
            EditError::InvalidShadowBlur { shape_id, blur_emu } => write!(
                f,
                "shape {}: shadow blur {blur_emu} invalid -- a:outerShdw@blurRad is ECMA \
                 ST_PositiveCoordinate, must be >= 0",
                shape_id.to_hex()
            ),
            EditError::InvalidShadowDistance { shape_id, dist_emu } => write!(
                f,
                "shape {}: shadow distance {dist_emu} invalid -- a:outerShdw@dist is ECMA \
                 ST_PositiveCoordinate, must be >= 0",
                shape_id.to_hex()
            ),
            EditError::InvalidShadowDirection {
                shape_id,
                direction_60kdeg,
            } => write!(
                f,
                "shape {}: shadow direction {direction_60kdeg} invalid -- a:outerShdw@dir is \
                 ECMA ST_PositiveFixedAngle, must be in 0..21600000",
                shape_id.to_hex()
            ),
            EditError::UnsupportedExistingEffect { shape_id } => write!(
                f,
                "shape {}: p:spPr already has an a:effectDag this primitive does not \
                 recognize/replace -- only a:effectLst is supported",
                shape_id.to_hex()
            ),
            EditError::PresentationHasNoSldIdLst { part_name } => write!(
                f,
                "{part_name}: no p:sldIdLst among p:presentation's own direct children"
            ),
            EditError::PresentationMissingNamespaceDeclaration { part_name } => write!(
                f,
                "{part_name}: root is missing an xmlns/xmlns:* declaration for the \
                 presentationml or relationships namespace"
            ),
            EditError::Slide1HasNoLayoutRelationship => write!(
                f,
                "/ppt/slides/_rels/slide1.xml.rels: no Relationship with a slideLayout Type"
            ),
            EditError::NewPartNameCollision { name } => {
                write!(f, "{name}: a package member with this name already exists")
            }
            EditError::ParagraphHasUnparseableProperties {
                shape_id,
                paragraph_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index} has an a:pPr this crate could not type -- \
                 refusing to fresh-insert a second one",
                shape_id.to_hex()
            ),
            EditError::InvalidTitleText => write!(
                f,
                "add_title: text contains an illegal XML C0 control character (only tab/LF/CR \
                 are legal among U+0000..U+001F)"
            ),
            EditError::SlideLayoutNotFound { part_name } => write!(
                f,
                "add_title: {part_name}'s own slideLayout relationship could not be resolved to \
                 a usable, shape-bearing layout part"
            ),
            EditError::LayoutHasNoTitlePlaceholder {
                part_name,
                layout_part_name,
            } => write!(
                f,
                "add_title: {part_name}'s own layout {layout_part_name} has no \
                 p:ph@type=\"title\" placeholder to inherit position/size from"
            ),
            EditError::InvalidBulletChar {
                shape_id,
                paragraph_index,
                ch,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}: bullet char {ch:?} is an illegal XML C0 \
                 control character (only tab/LF/CR are legal among U+0000..U+001F)",
                shape_id.to_hex()
            ),
            EditError::InvalidAutoNumScheme {
                shape_id,
                paragraph_index,
                scheme,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}: autonum scheme {scheme:?} is not one of \
                 ECMA ST_TextAutonumberScheme's 41 named values",
                shape_id.to_hex()
            ),
            EditError::ParagraphBulletHasUnparseableProperties {
                shape_id,
                paragraph_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index} has an a:pPr this crate could not type -- \
                 refusing to fresh-insert a second one",
                shape_id.to_hex()
            ),
            EditError::InvalidHyperlinkUrl {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index}: url is empty or \
                 contains an illegal XML C0 control character (only tab/LF/CR are legal among \
                 U+0000..U+001F)",
                shape_id.to_hex()
            ),
            EditError::NoHyperlinkChangeRequested {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index}: url was None but this \
                 run already has no hyperlink -- nothing to do",
                shape_id.to_hex()
            ),
            EditError::UnsupportedExistingHyperlink {
                shape_id,
                paragraph_index,
                run_index,
            } => write!(
                f,
                "shape {}: paragraph {paragraph_index}, run {run_index}: a:rPr already has an \
                 a:hlinkClick this primitive does not recognize/replace (missing @r:id, or \
                 carrying a:snd/a:extLst)",
                shape_id.to_hex()
            ),
            EditError::Internal { detail } => write!(f, "E_INTERNAL: {detail}"),
            EditError::Write(e) => write!(f, "{e}"),
            EditError::ChangeSet(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for EditError {}

impl From<ContainerError> for EditError {
    fn from(e: ContainerError) -> Self {
        EditError::Container(e)
    }
}

impl From<XmlError> for EditError {
    fn from(e: XmlError) -> Self {
        EditError::Xml(e)
    }
}

impl From<LiftError> for EditError {
    fn from(e: LiftError) -> Self {
        EditError::Lift(e)
    }
}

impl From<WriteError> for EditError {
    fn from(e: WriteError) -> Self {
        EditError::Write(e)
    }
}

impl From<ChangeSetError> for EditError {
    fn from(e: ChangeSetError) -> Self {
        EditError::ChangeSet(e)
    }
}
