//! **First-slice proof of the "mutate a value, then re-save a valid
//! .pptx" primitive** — not SPEC-07's real transactional writer.
//!
//! [`set_run_style_and_reserialize`] is a standalone function scoped to
//! exactly one run's own direct properties — color, bold, italic,
//! underline, font size, any subset of the five combinable in one call/one
//! re-save (not five separate open-edit-save round trips) — deliberately **not**
//! wired into the frozen `Engine::apply_transaction` op set (`set_run_text`
//! / `set_shape_transform` / `reset_all` — CLAUDE.md's own frozen-surfaces
//! list). [`set_run_color_and_reserialize`] is its original, still-shipped
//! single-property entry point (commit c01b897): a thin wrapper now, so
//! the splice logic behind both lives in exactly one place. Turning either
//! into that real API still needs, at minimum:
//!
//! - a spec-registry amendment adding these ops to SPEC-07's op set
//!   (this function invents no new op id / error code — it sits entirely
//!   outside that catalog);
//! - engine **handles** (this function takes and returns whole `.pptx`
//!   byte buffers, not an `XnHandle` against live in-memory state);
//! - `ChangeSet`/loss-detector integration (SPEC-03's dirty-tracking and
//!   fidelity-loss reporting machinery — this function's own "everything
//!   else byte-identical" guarantee is proven by test, not by a detector
//!   that would catch a regression automatically);
//! - atomicity/undo (this function either returns a whole new buffer or
//!   an error; there is no in-place mutation of caller state to roll
//!   back, but there is also no undo/redo stack, multi-op transactions,
//!   or partial-apply semantics).
//!
//! Scope, precisely: one part, one run, identified by the same
//! `(shape_id, paragraph_index, run_index)` key space `xenon-core`'s own
//! text resolvers already use (`xenon_core::text::resolve_slide_run_styles`
//! / `resolve_slide_text_runs`). The target run must already have an
//! `a:rPr` (an `a:r`/`a:br`/`a:fld` with no `a:rPr` at all is out of scope
//! — [`EditError::RunHasNoProperties`]); the target shape must be a
//! `p:sp`/`p:cxnSp` on the named part's own `p:spTree`, at any nesting
//! depth inside zero or more `p:grpSp` ancestors — an earlier slice
//! restricted this to top-level shapes only; that limitation is closed as
//! of this slice, see [`find_shape_mut`]'s own doc comment for the
//! recursive walk and [`crate::emit`]'s own doc comment for the matching
//! recursive splice.
//!
//! [`set_shape_transform_and_reserialize`] is this module's second entry
//! point (as of the slice that added it) — the same
//! "mutate a value, then re-save" primitive lifted one level up, from one
//! run's own `a:rPr` to one shape's own `p:spPr/a:xfrm`. Scope, precisely:
//! one part, one shape, identified by `shape_id` alone (no
//! `paragraph_index`/`run_index` — a shape-transform edit never descends
//! into `p:txBody` at all); `a:off` (position), `a:ext` (size), and (as of
//! a later slice, see [`ShapeTransformEdit::rot_60kdeg`]/
//! [`ShapeTransformEdit::flip_h`]/[`ShapeTransformEdit::flip_v`]) `a:xfrm`'s
//! own `rot`/`flipH`/`flipV` *attributes* — the original slice that added
//! this function left those three deliberately out of scope (a
//! `build_run_props_start_tag`-style attribute rewrite was needed for
//! them, which [`crate::emit::build_xfrm_start_tag`] now is); the target
//! shape must be a `p:sp`/`p:cxnSp` on
//! the named part's own `p:spTree`, at any nesting depth inside zero or
//! more `p:grpSp` ancestors, same scope as
//! [`set_run_style_and_reserialize`] — **not** `p:pic`/`p:graphicFrame`
//! (both also place shapes but neither shares `p:sp`/`p:cxnSp`'s exact
//! `p:spPr`-wrapped-`a:xfrm` shape — `p:pic` does have a `p:spPr` but is
//! simply not in this round's scope; `p:graphicFrame`'s own `p:xfrm` is a
//! **direct child**, no `p:spPr` wrapper at all, a structurally different
//! case) and **not** `p:grpSp` (a group's own `p:grpSpPr/a:xfrm` is
//! child-coordinate-space, `chOff`/`chExt`-bearing, a different concern —
//! see [`crate::tree::GroupShape`]'s own doc comment). This shape-kind
//! scope statement is stated plainly here rather than silently assumed,
//! matching this crate's own established "narrower than the full
//! addressable surface, stated honestly" posture.
//!
//! [`set_run_text_and_reserialize`] is this module's third entry point (as
//! of this slice) — the same "mutate a value, then re-save" primitive,
//! back down at the RUN level like [`set_run_style_and_reserialize`], but
//! targeting a run's own TEXT CONTENT (`a:t`, the literal characters) —
//! not its styling — the standalone precursor to the frozen `set_run_text`
//! op this module's own doc comment already names above. Scope, precisely:
//! one part, one run, identified by the same `(shape_id, paragraph_index,
//! run_index)` key space every other run-level entry point in this module
//! uses — but, unlike [`set_run_style_and_reserialize`], the target run is
//! **not** required to have an `a:rPr` at all: ECMA's own
//! `CT_RegularTextRun` makes `a:rPr` `minOccurs="0"`, so a text edit works
//! on a bare `a:r`/`a:fld` with no properties whatsoever — see
//! [`find_run_mut`]'s own doc comment for the run-locating walk this
//! function uses instead of [`locate_run_props_mut`]'s stricter one. The
//! one genuinely new validation this op needs that no prior setter in this
//! module needed — [`EditError::InvalidRunText`], XML 1.0's own `Char`
//! production excluding most C0 control characters from text content
//! entirely — is checked before `pptx_bytes` is even opened, the earliest
//! "reject before writing anything" point any entry point in this module
//! reaches.
//!
//! [`add_shape_and_reserialize`] is this module's fourth entry point (as
//! of this slice) — and its first CREATE primitive: every entry point
//! above this one only ever MUTATES a run/shape that already exists (this
//! module's own opening sentence); this one instead hand-synthesizes a
//! brand-new `p:sp` (a text box, rectangle, or ellipse — see
//! [`NewShapeKind`]) from scratch and appends it as the named part's own
//! `p:spTree`'s new last top-level child, returning the freshly-minted
//! shape's own [`ObjectId`] alongside the new package bytes — the one
//! entry point in this module that must, since (unlike every
//! mutate-something-existing sibling, whose caller already supplies the
//! `shape_id` it targets) this function's own caller has nothing to
//! supply yet: the thing being addressed does not exist until this call
//! returns. This is deliberately the first of a three-stage plan (bare
//! shape insertion here; a title-placeholder convenience next; a
//! whole-new-slide primitive after that) — see
//! [`add_shape_and_reserialize`]'s own doc comment for the full "Scope,
//! precisely" boundary statement (three shape kinds, top-level insertion
//! only, required position/size, at most one plain-text run, no fill/
//! line) — every one of those boundaries stated plainly there, not
//! silently dropped, the same posture every earlier paragraph of this
//! module doc already takes for its own entry point.
//!
//! [`reorder_shape_z_order_and_reserialize`] is this module's fifth entry
//! point (as of this slice) — and the first that changes no field, text,
//! or child content anywhere at all: every entry point above this one
//! (run-style, run-text, shape-transform; even
//! [`add_shape_and_reserialize`]'s own brand-new element) mutates or
//! inserts CONTENT; this one only ever changes ORDER — one shape's
//! position among its own immediate siblings ([`ZOrderMove::Forward`]/
//! [`ZOrderMove::Backward`]/[`ZOrderMove::ToFront`]/[`ZOrderMove::ToBack`],
//! the four relative moves every real authoring tool's own "send
//! backward / bring forward / send to back / bring to front" menu already
//! offers), never anything about the shape itself or any other shape's
//! own bytes. Z-order has no dedicated ECMA-376 attribute at all: it is
//! document order within whichever `p:spTree`/`p:grpSp` element directly
//! parents the shape, later paints over earlier — confirmed against this
//! engine's own render pipeline before writing this primitive, not
//! assumed (see [`ZOrderMove`]'s own doc comment for the exact call
//! sites read to confirm it). Deliberately generic over every
//! [`crate::tree::ShapeNode`] variant (`Shape`/`Connector`/`Picture`/
//! `Group`/`GraphicFrame` alike) — **broader** than every mutate-path
//! entry point above it in this module, each scoped to `p:sp`/`p:cxnSp`
//! only ([`find_shape_mut`]'s own doc comment): that narrower scope is
//! specific to what those functions reach INTO (`p:txBody`/`p:spPr`,
//! `p:sp`/`p:cxnSp`-shaped concerns); a z-order move never looks inside
//! the shape at all, only at its position among siblings, a property
//! every paintable child shares alike, so restricting this one to two of
//! the five kinds would be an arbitrary narrowing, not a reasoned scope
//! boundary. Scoped to whichever single list (top-level `p:spTree`, or
//! one `p:grpSp`'s own `children`) the target's own immediate parent
//! already is — reordering ACROSS a group boundary (moving a shape INTO
//! or OUT OF a group) is out of scope for v1; see
//! [`reorder_shape_z_order_and_reserialize`]'s own "Scope, precisely"
//! section. Forward/Backward at an already-first/last position (and
//! ToFront/ToBack when already there) are documented NO-OPS, not errors.
//!
//! [`insert_paragraph_and_reserialize`]/[`delete_paragraph_and_reserialize`]
//! are this module's sixth and seventh entry points (as of this slice) —
//! the "paragraph lifecycle" pair: together they let a caller add or
//! remove a whole `a:p` from an EXISTING shape's `p:txBody`, one level up
//! from [`set_run_text_and_reserialize`]'s own RUN-level text edit and one
//! level down from [`add_shape_and_reserialize`]'s own whole-SHAPE
//! creation. [`insert_paragraph_and_reserialize`] shares
//! [`add_shape_and_reserialize`]'s own CREATE character (this module's own
//! opening sentence: every mutate-path entry point above it only ever
//! changes something that already exists) — the freshly-spliced
//! `<a:p><a:r><a:t>…</a:t></a:r></a:p>` has no source span in `pptx_bytes`
//! at all, hand-synthesized the identical way [`add_shape_and_reserialize`]'s
//! own new `<p:sp>` is ([`crate::emit::synthesize_new_paragraph_xml`],
//! reusing [`xenon_xml::text::escape_text`] the same way
//! [`crate::emit::synthesize_new_shape_xml`]'s own `<a:t>` synthesis
//! already does) — but unlike that function, the TARGET is an EXISTING
//! shape identified by `shape_id`, the same identity every mutate-path
//! entry point above it already resolves, so this one genuinely straddles
//! both families: CREATE at the paragraph level, against a MUTATE-style
//! existing-shape identity. [`delete_paragraph_and_reserialize`] is this
//! module's first DELETE primitive — no earlier entry point ever removes
//! anything; it simply omits the target `a:p`'s own
//! [`crate::emit::RawTypedChild`] from the re-emitted `p:txBody`'s typed
//! children, letting [`xenon_xml::emit::emit_children`]'s own documented
//! anchor-projection rule (App K B.47: "deletions handled as a
//! projection") re-anchor any unknown sibling that had been anchored to
//! the deleted paragraph's own ordinal, with nothing extra needed on this
//! module's own part.
//!
//! Scope, precisely: one part, one shape, identified by `shape_id` alone
//! (no `run_index` — a paragraph-lifecycle edit never descends into an
//! individual run), the same "any nesting depth inside zero or more
//! `p:grpSp` ancestors" reach every mutate-path entry point above it
//! already established (unlike [`add_shape_and_reserialize`], deliberately
//! top-level-insertion-only by its own "Scope, precisely" section — a
//! paragraph insert/delete targets a shape that ALREADY exists, wherever
//! it sits, not a brand-new top-level sibling). Both are routed through a
//! small [`crate::emit::ParagraphOp`] enum and its own group-aware descent
//! ([`crate::emit::emit_part_with_paragraph_op`]) that is deliberately
//! **separate** from [`crate::emit::EditKind`]/[`emit_edited_part`]'s own —
//! see [`crate::emit::ParagraphOp`]'s own doc comment for the concrete
//! reason (an owned `Vec<u8>` payload would strip [`crate::emit::EditKind`]'s
//! required `Copy`-ness and break its own existing, actively-shared
//! group-descent functions).
//! [`insert_paragraph_and_reserialize`]'s own new paragraph is always
//! exactly one plain-text run, no `a:pPr`/`a:rPr` at all — the identical
//! "no bold/italic/underline/color/size choice in v1" boundary
//! [`add_shape_and_reserialize`]'s own "Scope, precisely" section already
//! states for its initial shape text, restated here for the paragraph
//! case: a caller wanting a styled first run calls
//! [`set_run_style_and_reserialize`] against `(shape_id, at_index, 0)`
//! afterward, the same "layer an existing primitive on top" composability
//! every entry point in this module already promises.
//! [`delete_paragraph_and_reserialize`] refuses to delete a shape's own
//! LAST remaining paragraph ([`EditError::CannotDeleteLastParagraph`]) —
//! ECMA-376's `CT_TextBody` (`a:bodyPr` required, then `a:p` with
//! `minOccurs="1"`, confirmed against the schema directly — not itself
//! cited anywhere in this repo's own `specs/*.tex` files, confirmed by
//! grep before writing this check, the same "flag a general ECMA
//! constraint honestly rather than invent a local citation that doesn't
//! exist" posture [`crate::tree::Xfrm::set_ext`]'s own doc comment already
//! takes for `ST_PositiveCoordinate`) requires AT LEAST one `a:p` child on
//! every `p:txBody` — emptying one down to zero paragraphs would be
//! schema-invalid output this module refuses to produce (REL-REQ-5), the
//! same posture every other pre-write guard in this module already takes.
//! **Honest limitation, stated plainly**: neither function renumbers a
//! caller's own OTHER already-held paragraph indices — inserting at index
//! `k` shifts every existing paragraph at or after `k` one position later;
//! deleting index `k` shifts every existing paragraph after `k` one
//! position earlier; a caller juggling several stored indices into the
//! same `p:txBody` across calls is responsible for accounting for that
//! shift itself, the same "the model never renumbers anything on a
//! caller's behalf" posture [`ObjectId`]'s own module doc comment already
//! takes for a duplicated `cNvPr@id`'s `:dup` suffix.
//!
//! [`group_shapes_and_reserialize`]/[`ungroup_shapes_and_reserialize`] are
//! this module's own group-lifecycle pair (as of this slice) — the
//! shape-tree-structural counterpart of the paragraph-lifecycle pair just
//! above, one level up: together they let a caller fold 2 or more
//! EXISTING top-level shapes into one freshly-synthesized `p:grpSp`, or
//! dissolve an existing top-level `p:grpSp` back into its own children.
//! [`group_shapes_and_reserialize`] shares [`add_shape_and_reserialize`]'s
//! own CREATE character (a brand-new `p:grpSp` with no source span at
//! all, hand-synthesized the identical way — [`crate::emit::synthesize_new_shape_xml`]'s
//! own "genuinely new bytes" posture, one level up) but, unlike that
//! function, never invents any CONTENT: every target shape's own byte span
//! moves into the new wrapper completely unmodified — the only genuinely
//! new bytes are the wrapper's own `p:nvGrpSpPr`/`p:grpSpPr` shell. Getting
//! that shell's own `a:xfrm` right — so every moved child's own untouched
//! `a:off`/`a:ext` still resolves to the same absolute position it had
//! before grouping — is solved by giving the new group's own `a:chOff`/
//! `a:chExt` the SAME numeric values as its own `a:off`/`a:ext` (the
//! authoring-tool convention for an unrotated fresh group), which collapses
//! the renderer's own child-coordinate remap
//! (`xenon_layout::affine::child_remap_transform`'s own `off + (p -
//! chOff) * (ext / chExt)`) to the identity transform for any positive
//! extent — no child xfrm value needs touching at all.
//! [`ungroup_shapes_and_reserialize`]
//! is the mathematical inverse: it MUST invert that same remap formula for
//! real, since an arbitrary real-world group (not necessarily one this
//! crate's own [`group_shapes_and_reserialize`] created) may have
//! `a:chOff`/`a:chExt` genuinely different from its own `a:off`/`a:ext`.
//! Both are scoped to TOP-LEVEL shapes/groups only in v1 (a target already
//! nested inside another `p:grpSp` is rejected either direction,
//! [`EditError::GroupTargetNotTopLevel`]/[`EditError::UngroupTargetNotTopLevel`])
//! — see each function's own doc comment for the fuller arithmetic
//! reasoning and stated scope boundary, most notably
//! [`ungroup_shapes_and_reserialize`]'s own "v1 only inverts an identity
//! group rotation with a uniform child-remap scale" limitation, stated
//! plainly there rather than silently claimed general.
//!
//! [`delete_shape_and_reserialize`] is this module's shape-lifecycle
//! DELETE primitive (paired with [`duplicate_shape_and_reserialize`]
//! immediately below it) — removes the `p:sp`/`p:cxnSp`/`p:pic`/
//! `p:grpSp`/`p:graphicFrame` node identified by `shape_id` from its
//! parent's own children (`p:spTree` directly, or nested inside a
//! `p:grpSp` at any depth) and reserializes. Deliberately generic over
//! every [`crate::tree::ShapeNode`] variant — **broader** than every
//! MUTATE-in-place entry point above it in this module (`p:sp`/`p:cxnSp`
//! only), the same "a property every kind shares alike, so restricting
//! this to two of the five would be an arbitrary narrowing" reasoning
//! [`reorder_shape_z_order_and_reserialize`]'s own doc comment already
//! gives for its own equally-generic reach — deletion, like reordering,
//! needs no typed field to reach INTO the target at all. Reuses
//! [`crate::emit::shape_or_subtree_contains`] for its own locate step —
//! the exact same containment predicate [`crate::emit::emit_part_with_deleted_shape`]
//! itself uses to decide where to recurse, so the two can never disagree
//! about what "found" means. Unlike every mutate-in-place entry point,
//! this function never mutates [`crate::tree::LiftedPart`] in memory at
//! all (there is no field to change, only a node to leave out of the
//! re-emit), so its own `lifted` binding stays immutable — see that
//! function's own doc comment for the full v1 scope statement, most
//! notably: an ancestor `p:grpSp` left EMPTY by the deletion is left in
//! place, never itself recursively removed.
//!
//! [`duplicate_shape_and_reserialize`] is this module's shape-lifecycle
//! CREATE-FROM-EXISTING primitive, paired with
//! [`delete_shape_and_reserialize`] since both needed the same "locate a
//! node at any `p:grpSp` depth" concern [`add_shape_and_reserialize`]'s
//! own append path never needed (it only ever appends at the slide's own
//! top level). Unlike delete, duplicate is deliberately NARROWER:
//! TOP-LEVEL `p:sp`/`p:cxnSp` only — see that function's own "Scope,
//! precisely" section for why cloning a `p:grpSp` (which would mean
//! recursively re-minting a fresh id for every one of its own
//! descendants too) is a deliberately separate, later concern, not an
//! oversight. Clones the target's own complete byte span verbatim except
//! its own freshly-minted `p:cNvPr@id`
//! ([`crate::emit::clone_shape_with_new_id`] — a direct source-span
//! splice, not a walk through [`crate::emit`]'s own typed-child/anchor
//! machinery, since `p:cNvPr` is not itself a typed child at any level
//! this crate's model captures), inserts it as the target's own new next
//! sibling, and returns the newly-minted shape's own [`ObjectId`]
//! alongside the new package bytes — the same "caller has nothing to
//! address until this call returns" shape [`add_shape_and_reserialize`]'s
//! own doc comment already establishes for its own CREATE primitive.

//!
//! [`insert_run_and_reserialize`]/[`delete_run_and_reserialize`] are two
//! more entry points this module offers (as of this slice) -- the
//! sibling-insertion/removal counterpart of
//! [`set_run_text_and_reserialize`], which only ever REPLACES an
//! EXISTING run's own text and can neither grow nor shrink a paragraph's
//! own run count. [`insert_run_and_reserialize`] shares
//! [`add_shape_and_reserialize`]'s own CREATE character (a brand-new
//! `<a:r><a:t>...</a:t></a:r>` with no source span at all, hand-
//! synthesized the identical way -- [`crate::emit::synthesize_new_run_xml`],
//! reusing [`xenon_xml::text::escape_text`] the same way
//! [`crate::emit::synthesize_new_shape_xml`]'s own `<a:t>` synthesis
//! already does) spliced at a caller-chosen position among an EXISTING
//! paragraph's own runs, `0..=runs.len()` splice semantics (append past
//! the last run is legal and, unlike every interior position, needs its
//! own emit-side care -- see [`crate::emit::emit_paragraph_with_appended_run`]'s
//! own doc comment). The new run never carries `a:rPr` -- a caller
//! wanting a styled run calls [`set_run_style_and_reserialize`] against
//! `(shape_id, paragraph_index, at_run_index)` afterward, the same
//! "layer an existing primitive on top" composability
//! [`add_shape_and_reserialize`]'s own doc comment already promises for
//! its own freshly-created shape. [`delete_run_and_reserialize`] is this
//! module's second DELETE primitive (after
//! [`crate::edit::reorder_shape_z_order_and_reserialize`]'s own sibling
//! cluster, if landed first this session, or otherwise this module's
//! first) -- no earlier run-level entry point ever removes anything; it
//! simply omits the target `a:r`/`a:br`/`a:fld`'s own
//! [`crate::emit::RawTypedChild`] from the re-emitted paragraph, letting
//! [`xenon_xml::emit::emit_children`]'s own documented anchor-projection
//! rule (App K B.47: "deletions handled as a projection") re-anchor any
//! unknown sibling that had been anchored to the deleted run's own
//! ordinal, with nothing extra needed on this module's own part. Deleting
//! a paragraph's own LAST remaining run is legal, not rejected -- ECMA-376
//! `CT_TextParagraph`'s own `(EG_TextRun)*` group is `minOccurs="0"`,
//! confirmed against the schema directly before writing this (not assumed
//! symmetric with any paragraph-level deletion primitive elsewhere in
//! this module, whose own `a:p+` cardinality on `CT_TextBody` is a
//! genuinely different, stricter constraint).
//!
//! Both are routed through a small [`crate::emit::RunOp`] enum and its
//! own group-aware descent ([`crate::emit::emit_part_with_run_op`]) that
//! is deliberately **separate** from [`crate::emit::EditKind`]/
//! [`emit_edited_part`]'s own -- see [`crate::emit::RunOp`]'s own doc
//! comment for the concrete reason (an owned `Vec<u8>` payload would
//! strip [`crate::emit::EditKind`]'s required `Copy`-ness and break its
//! own existing, actively-shared group-descent functions). Scope,
//! precisely: one part, one paragraph, identified by the same
//! `(shape_id, paragraph_index)` prefix every run-level entry point in
//! this module already uses, at any `p:grpSp` nesting depth (unchanged
//! reach from every mutate-path entry point above these two). Neither
//! function renumbers a caller's own OTHER already-held run indices --
//! inserting at index `k` shifts every existing run at or after `k` one
//! position later; deleting index `k` shifts every existing run after
//! `k` one position earlier -- a caller juggling several stored indices
//! into the same paragraph across calls is responsible for accounting
//! for that shift itself, the same posture this module already takes
//! wherever an earlier slice's own doc comment states it (e.g.
//! [`ObjectId`]'s own module doc comment, for a duplicated `cNvPr@id`'s
//! `:dup` suffix).
//!
//! [`set_slide_background_and_reserialize`] is architecturally different
//! from every entry point above it: it is the first to touch `p:cSld`'s
//! OWN direct children rather than reaching into `p:spTree` at all.
//! `p:cSld/p:bg` (ECMA-376 `CT_Background`) is a SIBLING of `p:spTree`
//! (`CT_CommonSlideData`'s own fixed sequence: `bg?, spTree, custDataLst?,
//! controls?, extLst?`), not a descendant of it — so this function takes
//! no `shape_id`/`paragraph_index`/`run_index` at all, addressing the
//! part as a whole instead. Scope, precisely: [`SlideBackgroundEdit`]
//! offers exactly two v1 write shapes, `Solid { rgb_hex }` (`p:bgPr/
//! a:solidFill/a:srgbClr`) and `None` (`p:bgPr/a:noFill`) — never
//! `a:gradFill`/`a:blipFill`/`a:pattFill`, and never a `p:bgRef`
//! (style-matrix reference) WRITE path, though an existing `p:bgRef` is a
//! legal thing this function reads past and replaces (see
//! [`SlideBackgroundEdit::None`]'s own doc comment for exactly what
//! "replace" means for that case). Every call replaces `p:bg`'s entire
//! content wholesale, never a partial edit of whatever fill/`p:bgRef` was
//! there before — ECMA's own `CT_Background` choice group (`p:bgPr` XOR
//! `p:bgRef`) makes anything else incoherent. See
//! [`crate::tree::LiftedPart::bg`]/[`crate::emit::emit_part_with_bg`]'s
//! own doc comments for how `p:bg` was promoted into this crate's typed
//! subset and spliced/synthesized at the `p:cSld` level.

use xenon_opc::container::{
    read_inventory, read_member_bytes, read_member_raw_bytes, ContainerError, OpcLimits,
};
use xenon_opc::writer::{compress_member, write_zip, RawMember, WriteError};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawTree, XmlError};

use crate::emit::{
    clone_shape_with_new_id, emit_edited_part, emit_part_with_appended_shape, emit_part_with_bg,
    emit_part_with_deleted_shape, emit_part_with_duplicated_shape, emit_part_with_new_group,
    emit_part_with_paragraph_op, emit_part_with_reordered_shape, emit_part_with_run_op,
    emit_part_with_ungrouped_group, shape_or_subtree_contains, synthesize_bg_pr_xml,
    synthesize_new_paragraph_xml, synthesize_new_run_xml, synthesize_new_shape_xml, ColorEdit,
    EditKind, FillWrite, LnWrite, ParagraphOp, RunOp, TextEdit, XfrmAttrsEdit, XfrmChildEdit,
    XfrmEdit,
};
use crate::lift::{lift_part, LiftError};
use crate::object_id::ObjectId;
use crate::tree::{
    FillChoiceKind, Paragraph, PointEmu, Run, RunProps, Shape, ShapeNode, ShapeTree, SizeEmu, Xfrm,
};
use xenon_opc::container::PartInventory;

/// Failures from [`set_run_style_and_reserialize`]/
/// [`set_run_color_and_reserialize`]. Distinct from every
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
    /// [`lift_part`] hit its detected-impossible class.
    Lift(LiftError),
    /// No package member has this part name.
    PartNotFound { name: String },
    /// The named part exists but has no `p:cSld/p:spTree` spine (not a
    /// shape-bearing part), or [`lift_part`] otherwise returned `None`
    /// (e.g. a DM-REQ-19 bag-ceiling breach).
    PartNotShapeBearing { name: String },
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
    /// ([`set_run_style_and_reserialize`]/[`set_run_color_and_reserialize`]/
    /// [`set_run_text_and_reserialize`]/[`set_shape_transform_and_reserialize`]):
    /// no `p:sp`/`p:cxnSp` anywhere in this part's `p:spTree` — top-level
    /// or nested inside any depth of `p:grpSp` — has this derived id
    /// (includes: it exists but is a `p:pic`/`p:grpSp`/`p:graphicFrame`,
    /// none of which are ever a valid MUTATE target, at any depth — see
    /// the module doc comment). [`delete_shape_and_reserialize`]/
    /// [`duplicate_shape_and_reserialize`] each state their own, different
    /// target-kind/depth rule under their own doc comments.
    ShapeNotFound { shape_id: ObjectId },
    /// The shape was found but has no `p:txBody` at all.
    ShapeHasNoTextBody { shape_id: ObjectId },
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
    /// [`RunStyleEdit`] passed to [`set_run_style_and_reserialize`] had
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
    /// [`set_shape_transform_and_reserialize`]'s target shape was found
    /// (`ShapeNotFound` did not fire) but its own [`crate::tree::Shape::sp_pr`]
    /// is `None` entirely — no `p:spPr` at all. This function never
    /// synthesizes `p:spPr` itself from nothing (only `a:xfrm` within an
    /// *existing* `p:spPr` is ever freshly inserted — see
    /// [`crate::tree::SpPr::xfrm_or_insert`]'s own doc comment). In
    /// practice every real, schema-valid `p:sp`/`p:cxnSp` has `p:spPr` (a
    /// required child per ECMA-376 `CT_Shape`/`CT_Connector`), so this is a
    /// defensive, REL-REQ-5-motivated guard against adversarial/malformed
    /// input, not an expected real-world case.
    ShapeHasNoSpPr { shape_id: ObjectId },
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
    /// [`ShapeTransformEdit`] passed to
    /// [`set_shape_transform_and_reserialize`] had every field `None` — no
    /// actual change requested. Same REL-REQ-5 "report a real, named
    /// condition, not a silent no-op `Ok`" posture
    /// [`EditError::NoStyleChangeRequested`]'s own doc comment already
    /// gives for the run-style entry point.
    NoTransformChangeRequested { shape_id: ObjectId },
    /// `new_text` passed to [`set_run_text_and_reserialize`] contains a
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
    /// [`NewShapeSpec::ext`] passed to [`add_shape_and_reserialize`] had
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
    InvalidShapeExtent { cx: i64, cy: i64 },
    /// [`NewShapeSpec::text`] passed to [`add_shape_and_reserialize`] was
    /// `Some` and failed [`contains_illegal_xml_char`] — the create-path
    /// counterpart of [`EditError::InvalidRunText`] (identical XML 1.0
    /// `Char`-production reasoning; see that variant's own doc comment for
    /// the full citation). No `shape_id`/`paragraph_index`/`run_index`
    /// fields, for the same "checked before anything exists to name" reason
    /// [`EditError::InvalidShapeExtent`]'s own doc comment gives.
    InvalidShapeText,
    /// [`NewShapeSpec::name`] passed to [`add_shape_and_reserialize`] was
    /// `Some` and failed [`contains_illegal_xml_char`] — same reasoning as
    /// [`EditError::InvalidShapeText`], applied to the shape's own cosmetic
    /// `p:cNvPr@name` instead of its initial text run (this function's own
    /// other fresh, open, caller-supplied string field that gets spliced
    /// into the output XML — see [`crate::emit::synthesize_new_shape_xml`]'s
    /// own doc comment for where each of the two actually lands).
    InvalidShapeName,
    /// `text` passed to [`insert_paragraph_and_reserialize`] failed
    /// [`contains_illegal_xml_char`] — the paragraph-insert-path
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
    InvalidParagraphText { shape_id: ObjectId, at_index: u32 },
    /// `at_index` passed to [`insert_paragraph_and_reserialize`] is outside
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
    ParagraphInsertIndexOutOfRange { shape_id: ObjectId, at_index: u32 },
    /// [`delete_paragraph_and_reserialize`]'s target shape's `p:txBody` has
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
    CannotDeleteLastParagraph { shape_id: ObjectId },
    /// [`group_shapes_and_reserialize`]'s own `shape_ids` had fewer than 2
    /// entries — ECMA's own `p:grpSp` is meaningless around fewer than two
    /// children (a "group" of zero or one shape is not a real grouping
    /// operation), and this module's own "calling an edit function is
    /// itself evidence of an intended change" posture
    /// ([`EditError::NoStyleChangeRequested`]'s own doc comment) applies
    /// here too: a caller passing fewer than 2 ids gets a named, actionable
    /// error rather than either a silent no-op or a degenerate one-shape
    /// group.
    TooFewGroupTargets { count: usize },
    /// [`group_shapes_and_reserialize`]'s own `shape_ids` contained the
    /// same [`ObjectId`] more than once — an ambiguous request (would this
    /// shape appear once or twice inside the new group's own children?)
    /// rejected outright rather than silently deduplicated, the same
    /// "reject a nonsensical value cleanly" REL-REQ-5 posture every other
    /// validation in this module already takes.
    DuplicateGroupTarget { shape_id: ObjectId },
    /// One of [`group_shapes_and_reserialize`]'s own `shape_ids` does not
    /// resolve to any [`crate::tree::ShapeNode`] among the named part's own
    /// TOP-LEVEL `p:spTree` children at all — either it does not exist
    /// anywhere in this part's shape tree, or (same "includes: wrong kind"
    /// posture [`EditError::ShapeNotFound`]'s own doc comment already
    /// takes) it does, but only somewhere OTHER than top level — see
    /// [`EditError::GroupTargetNotTopLevel`] for that second, more
    /// specific and more common real-world case, checked and reported
    /// separately since it is actionable in a way "not found at all" is
    /// not (the caller can simply ungroup the containing group first).
    GroupTargetNotFound { shape_id: ObjectId },
    /// One of [`group_shapes_and_reserialize`]'s own `shape_ids` resolves
    /// to a real [`crate::tree::ShapeNode`] somewhere in the named part's
    /// shape tree, but not as a direct child of `p:spTree` — it is nested
    /// inside some (possibly deeply nested) `p:grpSp` already. v1 scope,
    /// stated plainly (module doc comment): grouping an already-nested
    /// shape into a SECOND, different group is out of scope for this
    /// slice — [`ungroup_shapes_and_reserialize`] the shape's own current
    /// containing group first if this is truly what is wanted.
    GroupTargetNotTopLevel { shape_id: ObjectId },
    /// [`ungroup_shapes_and_reserialize`]'s own `group_id` does not resolve
    /// to a [`crate::tree::ShapeNode::Group`] among the named part's own
    /// TOP-LEVEL `p:spTree` children — either no node with this id exists
    /// there at all, or one does but it is some other `ShapeNode` kind (a
    /// `p:sp`/`p:pic`/`p:cxnSp`/`p:graphicFrame` is never a group, same
    /// "includes: wrong kind" posture [`EditError::ShapeNotFound`]'s own
    /// doc comment already takes). See
    /// [`EditError::UngroupTargetNotTopLevel`] for the separate, more
    /// specific case where `group_id` resolves to a REAL `p:grpSp`, just
    /// not at top level.
    UngroupTargetNotFound { group_id: ObjectId },
    /// [`ungroup_shapes_and_reserialize`]'s own `group_id` resolves to a
    /// real `p:grpSp` somewhere in the named part's shape tree, but not as
    /// a direct child of `p:spTree` — it is nested inside some other
    /// `p:grpSp` already. v1 scope, stated plainly (module doc comment,
    /// this crate's own task description's own "reject nested, name it"):
    /// a nested group cannot be dissolved directly by this slice —
    /// [`ungroup_shapes_and_reserialize`] the OUTER group first, then this
    /// one, if a full flatten is truly what is wanted.
    UngroupTargetNotTopLevel { group_id: ObjectId },
    /// [`ungroup_shapes_and_reserialize`]'s own target group was found (its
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
    UngroupGroupHasNoXfrm { group_id: ObjectId },
    /// [`ungroup_shapes_and_reserialize`]'s own target group's own
    /// `a:xfrm` carries a `rot`/`flipH`/`flipV` not at ECMA's own default
    /// (identity — `rot` normalizing to exactly `0`, `flipH`/`flipV` both
    /// `false`) — out of v1 scope, stated plainly (this module's own doc
    /// comment: composing a rotated/flipped group wrapper with its own
    /// children's transforms while also inverting the child-coordinate
    /// remap is real, correct behavior a later slice can add, not
    /// attempted here). Every group [`group_shapes_and_reserialize`]
    /// itself creates always has identity `rot`/`flipH`/`flipV` (never
    /// synthesizes a rotated fresh group), so this never fires against
    /// this crate's own output — only against a real, externally-authored
    /// group that was additionally rotated/flipped as a whole after
    /// grouping.
    UngroupUnsupportedGroupTransform { group_id: ObjectId },
    /// [`ungroup_shapes_and_reserialize`]'s own target group's own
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
    /// approximated. Every group [`group_shapes_and_reserialize`] itself
    /// creates always has `a:chOff == a:off` and `a:chExt == a:ext`
    /// exactly (scale exactly 1 on both axes, trivially uniform), so this
    /// never fires against this crate's own output either.
    UngroupUnsupportedChildScale { group_id: ObjectId },
    /// One child of [`ungroup_shapes_and_reserialize`]'s own target group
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
    /// [`SlideBackgroundEdit::Solid`]'s own `rgb_hex` failed
    /// [`parse_rgb_hex`]'s six-hex-digit lexical space (ECMA
    /// `ST_HexColorRGB`) -- the background-edit counterpart of
    /// [`EditError::InvalidRunText`]/[`EditError::InvalidExtent`]'s own
    /// "reject a nonsensical value cleanly, never fabricate a substitute"
    /// posture (REL-REQ-5). Checked, and reported here as a named error,
    /// *before* `pptx_bytes` is even opened -- the earliest possible
    /// "reject before writing anything" point, the same one
    /// [`EditError::InvalidRunText`]/[`EditError::InvalidShapeExtent`]'s
    /// own doc comments already establish as this module's standing
    /// discipline.
    InvalidBackgroundHex { rgb_hex: String },
    /// [`ShapeFillEdit::Solid`]'s own `rgb_hex` failed [`parse_rgb_hex`]'s
    /// six-hex-digit lexical space (ECMA `ST_HexColorRGB`) -- the
    /// shape-fill counterpart of [`EditError::InvalidBackgroundHex`],
    /// checked *before* `pptx_bytes` is even opened, same posture.
    InvalidFillColor { shape_id: ObjectId, rgb_hex: String },
    /// [`set_shape_fill_and_reserialize`]'s target shape's `p:spPr`
    /// already carries a fill choice this primitive does not recognize/
    /// replace in v1 (`a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`
    /// -- see [`ShapeFillEdit`]'s own doc comment) -- rejected rather than
    /// silently overwritten/corrupted (REL-REQ-5), the same posture
    /// [`EditError::UngroupChildHasNoXfrm`]'s own doc comment already
    /// states for its own adversarial-input guard.
    UnsupportedExistingFill {
        shape_id: ObjectId,
        kind: FillChoiceKind,
    },
    /// [`ShapeLineEdit`] passed to [`set_shape_line_and_reserialize`] had
    /// both fields `None` -- no actual change requested. Same REL-REQ-5
    /// "report a real, named condition, not a silent no-op `Ok`" posture
    /// [`EditError::NoStyleChangeRequested`]/
    /// [`EditError::NoTransformChangeRequested`] already establish.
    NoLineChangeRequested { shape_id: ObjectId },
    /// [`ShapeLineEdit::rgb_hex`] failed [`parse_rgb_hex`] -- the
    /// line-level counterpart of [`EditError::InvalidFillColor`].
    InvalidLineColor { shape_id: ObjectId, rgb_hex: String },
    /// [`ShapeLineEdit::width_emu`] was `Some(w)` with `w < 0` --
    /// `a:ln@w` is ECMA `ST_LineWidth` (an alias of the 32-bit
    /// `ST_Coordinate32`), matching [`EditError::InvalidExtent`]'s own
    /// established "reject negative only, no narrower upper bound"
    /// precedent -- see that variant's own doc comment for the full
    /// reasoning, which applies here unchanged.
    InvalidLineWidth { shape_id: ObjectId, width_emu: i64 },
    /// [`set_shape_line_and_reserialize`]'s target shape already has an
    /// `a:ln` whose own nested fill choice is not `a:noFill`/
    /// `a:solidFill` -- the line-level counterpart of
    /// [`EditError::UnsupportedExistingFill`], one schema level deeper.
    UnsupportedExistingLineFill {
        shape_id: ObjectId,
        kind: FillChoiceKind,
    },
    /// [`crate::emit::emit_edited_part`] returned `None` against the same
    /// identity [`locate_run_props_mut`]/`set_shape_transform_and_reserialize`'s
    /// own shape lookup just successfully mutated — a detected internal
    /// inconsistency between the two path-walks, never expected to fire;
    /// reported rather than panicked (REL-REQ-5).
    Internal { detail: String },
    /// The final ZIP assembly failed (format-limit class — see
    /// [`WriteError`]).
    Write(WriteError),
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
                "shape {}: p:spPr already has a fill choice ({kind:?}) this primitive does not \
                 recognize/replace in v1 -- only a:noFill/a:solidFill are supported",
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
            EditError::Internal { detail } => write!(f, "E_INTERNAL: {detail}"),
            EditError::Write(e) => write!(f, "{e}"),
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

/// Recursive shape lookup: `p:sp`/`p:cxnSp` at any nesting depth inside
/// zero or more `p:grpSp` ancestors. An earlier slice restricted this to
/// top-level shapes only ("nested inside a `p:grpSp` is out of scope");
/// this task closes that limitation.
///
/// Single pre-order, document-order pass over `shapes`: for each node in
/// turn, a direct `Shape`/`Connector` match returns immediately; a
/// [`ShapeNode::Group`] recurses into its own `children` (in the same
/// document order) before moving to the next sibling — the exact traversal
/// shape [`crate::index::ModelIndex::build`]'s own `walk` helper and
/// `xenon_layout::scene`'s own group-walking code already use elsewhere in
/// this codebase, matched here rather than inventing a different order.
/// [`ShapeNode`] ids are unique within a lifted part
/// (`lift::Ctx::alloc_id`'s own `seen` check), so there is never more than
/// one node this function could match — the traversal order only affects
/// how many comparisons finding it costs, never which one is found.
fn find_shape_mut(shapes: &mut [ShapeNode], shape_id: ObjectId) -> Option<&mut Shape> {
    for node in shapes.iter_mut() {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => {
                return Some(s);
            }
            ShapeNode::Group(group) => {
                if let Some(found) = find_shape_mut(&mut group.children, shape_id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Recursive shape lookup, the read-only counterpart of [`find_shape_mut`]
/// — identical traversal (see that function's own doc comment), needed by
/// [`insert_paragraph_and_reserialize`]/[`delete_paragraph_and_reserialize`],
/// neither of which mutates any EXISTING model field the way every earlier
/// entry point in this module does: the paragraph
/// [`insert_paragraph_and_reserialize`] splices in is genuinely fresh
/// bytes with no corresponding model struct at all (the module doc
/// comment's own "straddles both families" paragraph — the same shape
/// [`crate::emit::synthesize_new_shape_xml`] already established for a
/// freshly-created SHAPE, one level up), and
/// [`delete_paragraph_and_reserialize`] simply omits an existing
/// paragraph's own [`crate::emit::RawTypedChild`] at emit time rather than
/// mutating any field of it — so both only ever need to READ `shape.body`'s
/// structure (its paragraph count, to range-check `at_index`/
/// `paragraph_index`), never a `&mut Shape`.
fn find_shape(shapes: &[ShapeNode], shape_id: ObjectId) -> Option<&Shape> {
    for node in shapes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => {
                return Some(s);
            }
            ShapeNode::Group(group) => {
                if let Some(found) = find_shape(&group.children, shape_id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Walk to the target run itself, validating every step (module doc's
/// error catalog) but — unlike [`locate_run_props_mut`] — **without**
/// requiring `a:rPr` to be present: the sibling locator
/// [`set_run_text_and_reserialize`] needs, since a text edit is legal on a
/// run with no `a:rPr` at all (module doc comment). [`locate_run_props_mut`]
/// itself is a thin wrapper over this walk, adding only its own extra
/// `run.r_pr.as_mut().ok_or(RunHasNoProperties)` step at the end — so the
/// walk down to the run exists in exactly one place, and
/// [`set_run_style_and_reserialize`]'s own existing behavior/error
/// conditions stay byte-for-byte identical to before this function
/// existed.
fn find_run_mut(
    tree: &mut ShapeTree,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
) -> Result<&mut Run, EditError> {
    let shape =
        find_shape_mut(&mut tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_mut()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    let para = body.paragraphs.get_mut(paragraph_index as usize).ok_or(
        EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index,
        },
    )?;
    para.runs
        .get_mut(run_index as usize)
        .ok_or(EditError::RunIndexOutOfRange {
            shape_id,
            paragraph_index,
            run_index,
        })
}

/// Walk to the target run's `a:rPr`, validating every step (module doc's
/// error catalog) — [`find_run_mut`]'s own walk, plus this function's own
/// additional requirement that `a:rPr` actually be present
/// ([`EditError::RunHasNoProperties`], module doc comment: a run-style
/// edit is out of scope for a run with no properties at all, unlike a
/// run-text edit).
fn locate_run_props_mut(
    tree: &mut ShapeTree,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
) -> Result<&mut RunProps, EditError> {
    let run = find_run_mut(tree, shape_id, paragraph_index, run_index)?;
    run.r_pr.as_mut().ok_or(EditError::RunHasNoProperties {
        shape_id,
        paragraph_index,
        run_index,
    })
}

/// One run's stylistic edit request: any subset of these four fields, all
/// combinable in a single [`set_run_style_and_reserialize`] call/one
/// re-save — the user-facing shape this module's own doc comment
/// describes ("simultaneously or just alone"). `Default` gives the
/// all-`None` "nothing selected" starting point, which
/// [`set_run_style_and_reserialize`] itself treats as
/// [`EditError::NoStyleChangeRequested`], not a silent no-op success —
/// see that variant's own doc comment for the REL-REQ-5 reasoning.
#[derive(Debug, Clone, Copy, Default)]
pub struct RunStyleEdit {
    /// New RGB color ([`crate::tree::RunProps::set_solid_fill_rgb`]'s own
    /// `(r, g, b)` channel shape); `None` leaves color untouched.
    pub color_rgb: Option<(u8, u8, u8)>,
    /// New bold state ([`crate::tree::RunProps::set_bold`]); `None` leaves
    /// bold untouched.
    pub bold: Option<bool>,
    /// New italic state ([`crate::tree::RunProps::set_italic`]); `None`
    /// leaves italic untouched.
    pub italic: Option<bool>,
    /// New underline on/off state
    /// ([`crate::tree::RunProps::set_underline`]'s own simple boolean
    /// convenience shape — [`crate::tree::UnderlineKind`]'s full 18-value
    /// vocabulary is not exposed at this orchestrator layer, same posture `bold`/
    /// `italic`'s own plain booleans already take); `None` leaves
    /// underline untouched.
    pub underline: Option<bool>,
    /// New font size in centipoints
    /// ([`crate::tree::RunProps::set_size_centipt`]); `None` leaves size
    /// untouched. A value outside
    /// [`crate::tree::RunProps::SZ_CENTIPT_RANGE`] fails the whole call
    /// with [`EditError::InvalidFontSize`], the same "invalid value fails
    /// the whole call" posture every other field of this orchestrator
    /// already follows for invalid *identity* (unlike `bold`/`italic`/
    /// `underline`, whose `bool`/simple-on-off shapes have no invalid
    /// value to reject in the first place).
    pub size_centipt: Option<i32>,
}

impl RunStyleEdit {
    /// True when every field is `None` — no actual change requested.
    fn is_empty(&self) -> bool {
        self.color_rgb.is_none()
            && self.bold.is_none()
            && self.italic.is_none()
            && self.underline.is_none()
            && self.size_centipt.is_none()
    }
}

/// **First-slice proof-of-primitive** — see this module's own doc comment
/// for the full scope/limits statement. The general orchestrator behind
/// both this function and [`set_run_color_and_reserialize`] (its original,
/// single-property, still-shipped entry point — a thin wrapper over this
/// one as of this slice, so the splice logic exists in exactly one place).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, walks its shape tree to the run identified by
/// `(shape_id, paragraph_index, run_index)`, applies whichever fields of
/// `edit` are `Some` (any subset of the five, including all five, in one
/// call — [`RunProps::set_solid_fill_rgb`]/[`RunProps::set_bold`]/
/// [`RunProps::set_italic`]/[`RunProps::set_underline`]/
/// [`RunProps::set_size_centipt`]), re-emits that one part's bytes via
/// [`emit_edited_part`] (every byte outside the touched `a:rPr` unchanged
/// from the original — [`crate::emit`]'s own contract), and reassembles
/// the whole package: the edited part freshly Deflate-6-compressed
/// ([`compress_member`]), every other part **raw-copied at the ZIP-member
/// level** (original compressed bytes, method, and CRC32 untouched —
/// [`read_member_raw_bytes`], the same IO-REQ-7 clean-part rule
/// `xenon_opc::writer::reserialize_unedited` already follows), in the
/// original member order ([`xenon_opc::container::read_inventory`]'s own
/// central-directory order, IO-INV-5).
///
/// `edit.is_empty()` (every field `None`) is
/// [`EditError::NoStyleChangeRequested`] rather than a quiet `Ok` no-op —
/// see that variant's own doc comment. Every other identity-resolution
/// failure (`part_name`/`shape_id`/`paragraph_index`/`run_index`) is
/// checked and reported *before* any field of `edit` is applied to the
/// returned bytes — an invalid identity, or an out-of-range
/// `edit.size_centipt` ([`EditError::InvalidFontSize`]), fails the whole
/// call: the function only ever returns a freshly re-serialized whole
/// package on `Ok`, never a partial apply of some fields and not others on
/// the bytes a caller actually receives.
pub fn set_run_style_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    edit: RunStyleEdit,
) -> Result<Vec<u8>, EditError> {
    if edit.is_empty() {
        return Err(EditError::NoStyleChangeRequested {
            shape_id,
            paragraph_index,
            run_index,
        });
    }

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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let color_edit = {
        let run_props =
            locate_run_props_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?;

        let color_edit = match edit.color_rgb {
            Some(rgb) => {
                let existing = run_props.color.as_ref().map(|c| c.at.ordinal);
                run_props.set_solid_fill_rgb(rgb.0, rgb.1, rgb.2);
                match existing {
                    Some(ordinal) => ColorEdit::Replaced { ordinal },
                    None => ColorEdit::Inserted,
                }
            }
            None => ColorEdit::Untouched,
        };
        if let Some(bold) = edit.bold {
            run_props.set_bold(bold);
        }
        if let Some(italic) = edit.italic {
            run_props.set_italic(italic);
        }
        if let Some(underline) = edit.underline {
            run_props.set_underline(underline);
        }
        if let Some(centipt) = edit.size_centipt {
            if !run_props.set_size_centipt(centipt) {
                return Err(EditError::InvalidFontSize {
                    shape_id,
                    paragraph_index,
                    run_index,
                    centipt,
                });
            }
        }
        color_edit
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        EditKind::RunStyle {
            paragraph_index,
            run_index,
            color_edit,
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: run identity resolved during mutation but not during re-emit"
        ),
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

/// Reassemble a whole `.pptx` ZIP with exactly one part's bytes replaced —
/// the shared reassembly tail both [`set_run_style_and_reserialize`] and
/// [`set_shape_transform_and_reserialize`] use: the edited part freshly
/// Deflate-6-compressed ([`compress_member`]), every other part
/// **raw-copied at the ZIP-member level** (original compressed bytes,
/// method, and CRC32 untouched — [`read_member_raw_bytes`], the same
/// IO-REQ-7 clean-part rule `xenon_opc::writer::reserialize_unedited`
/// already follows), in the original member order
/// ([`xenon_opc::container::read_inventory`]'s own central-directory
/// order, IO-INV-5). Factored out once both entry points needed the exact
/// same tail, rather than duplicated a second time.
fn reassemble_with_edited_part(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    part_name: &str,
    new_part_bytes: &[u8],
) -> Result<Vec<u8>, EditError> {
    let mut members = Vec::with_capacity(inventory.members.len());
    for entry in &inventory.members {
        if entry.part_name().as_deref() == Some(part_name) {
            members.push(compress_member(entry.name_raw.clone(), new_part_bytes));
        } else {
            let raw = read_member_raw_bytes(pptx_bytes, entry, opc_limits)?;
            members.push(RawMember {
                name: entry.name_raw.clone(),
                method: entry.method,
                crc32: entry.crc32,
                compressed: raw.bytes,
                uncompressed_size: entry.uncompressed_size,
            });
        }
    }
    Ok(write_zip(&members)?)
}

/// Original, single-property entry point (commit c01b897) — kept with its
/// public signature completely unchanged; now a thin wrapper over
/// [`set_run_style_and_reserialize`] with only `color_rgb` set, so the
/// splice logic exists in exactly one place, not duplicated. See that
/// function's own doc comment for the real scope/behavior statement.
pub fn set_run_color_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    rgb: (u8, u8, u8),
) -> Result<Vec<u8>, EditError> {
    set_run_style_and_reserialize(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
        RunStyleEdit {
            color_rgb: Some(rgb),
            ..RunStyleEdit::default()
        },
    )
}

// ------------------------------------------------------- run-text edit path

/// XML 1.0's own `Char` production (<https://www.w3.org/TR/xml/#charsets>)
/// excludes most C0 control characters from text content entirely — only
/// U+0009 (tab), U+000A (LF), and U+000D (CR) are legal among the C0
/// range. [`set_run_text_and_reserialize`]'s own pre-write guard;
/// see [`EditError::InvalidRunText`]'s own doc comment for the full
/// citation and reasoning.
fn contains_illegal_xml_char(s: &str) -> bool {
    s.chars()
        .any(|c| matches!(c, '\u{0}'..='\u{8}' | '\u{B}'..='\u{C}' | '\u{E}'..='\u{1F}'))
}

/// **First-slice proof-of-primitive** — see this module's own doc comment
/// for the full scope/limits statement (the run-level counterpart of
/// [`set_shape_transform_and_reserialize`], targeting `a:t` instead of
/// `a:xfrm`). Reached through [`crate::emit::EditKind::RunText`] rather
/// than [`crate::emit::EditKind::RunStyle`] (see that enum's own doc
/// comment for why the two are never combined in one
/// [`crate::emit::emit_edited_part`] call).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, walks its shape tree to the run identified by
/// `(shape_id, paragraph_index, run_index)` via [`find_run_mut`] (unlike
/// [`set_run_style_and_reserialize`]'s own [`locate_run_props_mut`], this
/// walk does **not** require the run to already have an `a:rPr`), sets
/// [`crate::tree::Run::text`] directly to `new_text` — there is no setter
/// method to call here the way every `RunProps`/`Xfrm` field this module's
/// other two entry points mutate through has one; `Run.text` is already
/// the fully-decoded value, so a text edit really is just `run.text =
/// new_value` — re-emits that one part's bytes via [`emit_edited_part`]
/// (every byte outside the touched `a:t` unchanged from the original —
/// [`crate::emit`]'s own contract), and reassembles the whole package
/// ([`reassemble_with_edited_part`] — identical reassembly discipline to
/// [`set_run_style_and_reserialize`]'s own, see that function's own doc
/// comment).
///
/// `new_text` is checked against [`contains_illegal_xml_char`]
/// ([`EditError::InvalidRunText`] — see that variant's own doc comment for
/// the full XML 1.0 `Char`-production citation) *before* `pptx_bytes` is
/// even opened — the earliest "reject before writing anything" point any
/// entry point in this module reaches, since (unlike `RunStyleEdit`'s
/// `size_centipt`/`ShapeTransformEdit`'s `ext`) this validation depends on
/// nothing this function would otherwise need to open the container or
/// lift the part to learn. Every other identity-resolution failure
/// (`part_name`/`shape_id`/`paragraph_index`/`run_index`) is still checked
/// and reported before the returned bytes are produced: the function only
/// ever returns a freshly re-serialized whole package on `Ok`, never a
/// partial write on the bytes a caller actually receives. Setting a run's
/// text to the empty string is accepted, not rejected — a run legitimately
/// holding `""` text is modeled as valid ([`crate::tree::Run::text`]'s own
/// doc comment), so this is a real, supported edit, not a special case.
///
/// **Honest limitation, stated plainly (not silently claimed correct):**
/// this function does not check [`crate::tree::Run::kind`] before editing.
/// For [`crate::tree::RunKind::Text`]/[`crate::tree::RunKind::Field`] this
/// is always correct (`a:r`/`a:fld` both allow an `a:t` child per ECMA).
/// For [`crate::tree::RunKind::LineBreak`] (`a:br`) it is not: ECMA's own
/// `CT_TextLineBreak` allows only an optional `a:rPr`, no `a:t` at all, so
/// calling this function against a break run would splice a schema-invalid
/// `<a:t>` into an `<a:br>` (still well-formed XML — it would still parse
/// — just not ECMA-376-conformant). A caller is expected to only ever
/// target a real text-bearing run (the same `(shape_id, paragraph_index,
/// run_index)` key space this module's other run-level entry points
/// already assume points at a real run worth editing); adding a dedicated
/// rejection for this one adversarial-input case was judged out of scope
/// for this slice, whose one new validation is
/// [`EditError::InvalidRunText`] alone — flagged here honestly instead of
/// silently left undocumented.
pub fn set_run_text_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    new_text: impl Into<String>,
) -> Result<Vec<u8>, EditError> {
    let new_text = new_text.into();
    if contains_illegal_xml_char(&new_text) {
        return Err(EditError::InvalidRunText {
            shape_id,
            paragraph_index,
            run_index,
        });
    }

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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let text_edit = {
        let run = find_run_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?;
        // Snapshot prior state BEFORE mutating -- the same "capture, then
        // mutate" discipline set_run_style_and_reserialize's own ColorEdit
        // capture already follows for RunProps::color's prior ordinal.
        let text_edit = if run.t.is_some() {
            TextEdit::Replaced
        } else {
            TextEdit::Inserted
        };
        run.text = new_text;
        text_edit
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        EditKind::RunText {
            paragraph_index,
            run_index,
            text_edit,
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: run identity resolved during mutation but not during re-emit"
        ),
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

// ------------------------------------------------ shape-transform edit path

/// One shape's transform edit request: any subset of these two fields, both
/// combinable in a single [`set_shape_transform_and_reserialize`] call/one
/// re-save — the same "simultaneously or just alone" shape
/// [`RunStyleEdit`] already establishes for run-level edits, one level up.
/// `Default` gives the all-`None` "nothing selected" starting point, which
/// [`set_shape_transform_and_reserialize`] itself treats as
/// [`EditError::NoTransformChangeRequested`], not a silent no-op success —
/// see that variant's own doc comment for the REL-REQ-5 reasoning.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShapeTransformEdit {
    /// New position, `(x, y)` in EMU
    /// ([`crate::tree::Xfrm::set_off`]'s own `(x, y)` shape); `None`
    /// leaves position untouched.
    pub off: Option<(i64, i64)>,
    /// New size, `(cx, cy)` in EMU ([`crate::tree::Xfrm::set_ext`]'s own
    /// `(cx, cy)` shape); `None` leaves size untouched. A negative `cx`/
    /// `cy` fails the whole call with [`EditError::InvalidExtent`] — see
    /// that variant's own doc comment ([`crate::tree::Xfrm::set_ext`]'s
    /// own ECMA `ST_PositiveCoordinate` reasoning), the same "invalid
    /// value fails the whole call" posture
    /// [`RunStyleEdit::size_centipt`]'s own doc comment already documents
    /// for its own out-of-range case (unlike `off`, whose plain `(i64,
    /// i64)` shape has no invalid value to reject in the first place —
    /// [`crate::tree::Xfrm::set_off`] is infallible).
    pub ext: Option<(i64, i64)>,
    /// New rotation, in 1/60000 degree
    /// ([`crate::tree::Xfrm::set_rotation`]'s own unit); `None` leaves
    /// `@rot` untouched. Infallible, same reasoning as `off` — see
    /// [`crate::tree::Xfrm::set_rotation`]'s own doc comment for why every
    /// `i32` (including negative) is accepted.
    pub rot_60kdeg: Option<i32>,
    /// New horizontal-flip flag ([`crate::tree::Xfrm::set_flip_h`]);
    /// `None` leaves `@flipH` untouched.
    pub flip_h: Option<bool>,
    /// New vertical-flip flag ([`crate::tree::Xfrm::set_flip_v`]); `None`
    /// leaves `@flipV` untouched.
    pub flip_v: Option<bool>,
}

impl ShapeTransformEdit {
    /// True when every field is `None` — no actual change requested.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.off.is_none()
            && self.ext.is_none()
            && self.rot_60kdeg.is_none()
            && self.flip_h.is_none()
            && self.flip_v.is_none()
    }
}

/// **First-slice proof-of-primitive** — see this module's own doc comment
/// for the full scope/limits statement (the shape-level counterpart of
/// [`set_run_style_and_reserialize`]'s own run-level one). This is the
/// first SHAPE-level (not run-level) entry point this module ships: every
/// prior mutation this crate offers targets one text run's own `a:rPr`;
/// this one targets one shape's own `p:spPr/a:xfrm` instead — a genuinely
/// different tree level, reached through
/// [`crate::emit::EditKind::ShapeTransform`] rather than
/// [`crate::emit::EditKind::RunStyle`] (see that enum's own doc comment
/// for why the two are never combined in one [`crate::emit::emit_edited_part`]
/// call).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, walks its shape tree (at any nesting depth inside zero
/// or more `p:grpSp` ancestors, [`find_shape_mut`]'s own doc comment) to
/// the `p:sp`/`p:cxnSp` identified by `shape_id`, applies whichever fields
/// of `edit` are `Some`
/// (any subset of position/size/rotation/flipH/flipV, in one call —
/// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`]/
/// [`crate::tree::Xfrm::set_rotation`]/[`crate::tree::Xfrm::set_flip_h`]/
/// [`crate::tree::Xfrm::set_flip_v`], reached through
/// [`crate::tree::SpPr::xfrm_or_insert`]), re-emits that one part's bytes
/// via [`emit_edited_part`] (every byte outside the touched `a:xfrm`
/// unchanged from the original — [`crate::emit`]'s own contract), and
/// reassembles the whole package
/// ([`reassemble_with_edited_part`] — identical reassembly discipline to
/// [`set_run_style_and_reserialize`]'s own, see that function's own doc
/// comment).
///
/// `edit.is_empty()` (every field `None`) is
/// [`EditError::NoTransformChangeRequested`] rather than a quiet `Ok`
/// no-op — see that variant's own doc comment. Every other
/// identity-resolution failure (`part_name`/`shape_id`, and
/// [`EditError::ShapeHasNoSpPr`] when the found shape has no `p:spPr` at
/// all) is checked and reported *before* any field of `edit` is applied to
/// the returned bytes — an invalid identity, or an out-of-range
/// `edit.ext` ([`EditError::InvalidExtent`]), fails the whole call: the
/// function only ever returns a freshly re-serialized whole package on
/// `Ok`, never a partial apply of some fields and not others on the bytes
/// a caller actually receives.
pub fn set_shape_transform_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: ShapeTransformEdit,
) -> Result<Vec<u8>, EditError> {
    if edit.is_empty() {
        return Err(EditError::NoTransformChangeRequested { shape_id });
    }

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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let xfrm_edit = {
        let shape = find_shape_mut(&mut lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_mut()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;

        // Snapshot prior state BEFORE mutating -- the same "capture, then
        // mutate" discipline set_run_style_and_reserialize's own ColorEdit
        // capture above already follows for RunProps::color's prior
        // ordinal.
        let xfrm_ordinal = sp_pr.xfrm.as_ref().map(|x| x.at.ordinal);
        let prior_off_ordinal = sp_pr
            .xfrm
            .as_ref()
            .and_then(|x| x.off.as_ref())
            .map(|p| p.at.ordinal);
        let prior_ext_ordinal = sp_pr
            .xfrm
            .as_ref()
            .and_then(|x| x.ext.as_ref())
            .map(|s| s.at.ordinal);

        let xfrm = sp_pr.xfrm_or_insert();

        let off_edit = match edit.off {
            None => XfrmChildEdit::Untouched,
            Some((x, y)) => {
                xfrm.set_off(x, y);
                match prior_off_ordinal {
                    Some(ordinal) => XfrmChildEdit::Replaced { ordinal },
                    None => XfrmChildEdit::Inserted,
                }
            }
        };

        let ext_edit = match edit.ext {
            None => XfrmChildEdit::Untouched,
            Some((cx, cy)) => {
                if !xfrm.set_ext(cx, cy) {
                    return Err(EditError::InvalidExtent { shape_id, cx, cy });
                }
                match prior_ext_ordinal {
                    Some(ordinal) => XfrmChildEdit::Replaced { ordinal },
                    None => XfrmChildEdit::Inserted,
                }
            }
        };

        // rot/flipH/flipV are a:xfrm's own ATTRIBUTES, not child elements
        // -- infallible (Xfrm::set_rotation/set_flip_h/set_flip_v all take
        // plain values with nothing to reject), so unlike off/ext there is
        // no ordinal to snapshot beforehand and no error path here; the
        // only signal emit.rs needs is "did this call touch this
        // attribute at all" (XfrmAttrsEdit's own doc comment explains why
        // that can't be read back out of Xfrm's own current value).
        let mut attrs_edit = XfrmAttrsEdit::default();
        if let Some(rot) = edit.rot_60kdeg {
            xfrm.set_rotation(rot);
            attrs_edit.rot = true;
        }
        if let Some(flip_h) = edit.flip_h {
            xfrm.set_flip_h(flip_h);
            attrs_edit.flip_h = true;
        }
        if let Some(flip_v) = edit.flip_v {
            xfrm.set_flip_v(flip_v);
            attrs_edit.flip_v = true;
        }

        XfrmEdit {
            off: off_edit,
            ext: ext_edit,
            attrs: attrs_edit,
            xfrm_ordinal,
        }
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        EditKind::ShapeTransform { xfrm_edit },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during mutation but not during re-emit"
        ),
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

// ----------------------------------------------------------- add-shape path

/// Which of this crate's three v1 insertable shape kinds
/// [`add_shape_and_reserialize`] should synthesize.
///
/// **No fourth `Line` variant, deliberately** — see
/// [`add_shape_and_reserialize`]'s own "Scope, precisely" section for the
/// full reasoning: a line is ECMA `p:cxnSp` (`CT_Connector`), a
/// structurally different element from `p:sp` (`CT_Shape`) entirely (no
/// `p:txBody`, a different non-visual-properties wrapper), not a
/// `prstGeom` variant of the same element the way `Rectangle`/`Ellipse`
/// are of each other — folding it into this enum would misrepresent it as
/// "just another preset geometry", which it structurally is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewShapeKind {
    /// `p:cNvSpPr@txBox="1"` + `a:prstGeom@prst="rect"` — ECMA's own
    /// convention for a dedicated text box (a rectangle whose non-visual
    /// properties explicitly flag it as text-first), the same shape every
    /// PowerPoint-authored text box already uses.
    TextBox,
    /// `a:prstGeom@prst="rect"`, no `txBox` flag — a plain rectangle
    /// autoshape. May still carry text (`NewShapeSpec::text` applies to
    /// all three kinds identically), exactly like any real autoshape can,
    /// but is not flagged as a dedicated text box.
    Rectangle,
    /// `a:prstGeom@prst="ellipse"`, no `txBox` flag.
    Ellipse,
}

/// One new shape's full creation request for [`add_shape_and_reserialize`]
/// — the "what to create" counterpart of [`RunStyleEdit`]/
/// [`ShapeTransformEdit`]'s own "what to change" shape, one step further
/// removed: those two structs describe a DELTA against a run/shape that
/// already exists, so an all-`None` value is a meaningful ("touch
/// nothing") starting point worth its own [`EditError::NoStyleChangeRequested`]/
/// [`EditError::NoTransformChangeRequested`] guard. This struct has no
/// prior state to describe a delta against at all — every field here is
/// the new shape's own STARTING value, not an `Option`-shaped "touch this
/// or leave it alone" signal — so there is nothing to "leave alone", no
/// all-empty state, and (deliberately) no `is_empty`/`NoChangeRequested`-
/// style guard to match: calling [`add_shape_and_reserialize`] at all is
/// itself the requested change, never a possible no-op. `off`/`ext` are
/// plain required tuples rather than `Option<(i64, i64)>` for the same
/// reason — a freshly-created shape needs SOME position/size to be
/// meaningful; there is no pre-existing `a:xfrm` a partial value could
/// inherit the rest from.
#[derive(Debug, Clone)]
pub struct NewShapeSpec {
    /// Which of the three v1 shape kinds to synthesize.
    pub kind: NewShapeKind,
    /// `a:off@x,y` in EMU — required (see this struct's own doc comment).
    /// Signed, never rejected: [`crate::tree::Xfrm::set_off`]'s own doc
    /// comment already establishes why a shape may legitimately be
    /// authored partially off-slide.
    pub off: (i64, i64),
    /// `a:ext@cx,cy` in EMU — required. Rejected with
    /// [`EditError::InvalidShapeExtent`] when either component is
    /// negative (ECMA `a:ext`'s own `ST_PositiveCoordinate`,
    /// non-negative by the format's own schema —
    /// [`crate::tree::Xfrm::set_ext`]'s own doc comment cites this in
    /// full).
    pub ext: (i64, i64),
    /// Optional initial text: at most one paragraph, at most one plain
    /// run, no bold/italic/color/size choice in v1 (this struct's own
    /// "Scope" note; [`add_shape_and_reserialize`]'s own doc comment
    /// gives the fuller reasoning). `None` omits `p:txBody` entirely
    /// (ECMA marks it optional on `CT_Shape`); `Some("")` is a legal,
    /// deliberately-empty run, not a special case (mirrors
    /// [`crate::tree::Run::text`]'s own "`""` is a legal empty run"
    /// posture). Rejected with [`EditError::InvalidShapeText`] when it
    /// contains an XML-1.0-illegal C0 control character
    /// ([`contains_illegal_xml_char`], the identical guard
    /// [`EditError::InvalidRunText`] already establishes).
    pub text: Option<String>,
    /// Optional cosmetic `p:cNvPr@name`. `None` defaults to
    /// [`default_shape_name`]'s own PowerPoint-style auto-name
    /// (`"TextBox {id}"`/`"Rectangle {id}"`/`"Oval {id}"`); `Some(s)` uses
    /// `s` verbatim, even when `s` is `""` (`p:cNvPr@name=""` is legal —
    /// [`crate::tree::Shape::name`]'s own doc comment: `""` allowed, not
    /// identity). Rejected with [`EditError::InvalidShapeName`] under the
    /// same illegal-control-character guard as `text`.
    pub name: Option<String>,
}

/// Recursively finds the maximum `p:cNvPr@id` across every [`ShapeNode`]
/// in `shapes` — INCLUDING inside nested [`ShapeNode::Group`] children at
/// any depth (ECMA `p:cNvPr@id` is unique across the WHOLE slide, not
/// merely among top-level shapes — a group's own [`crate::tree::GroupShape::cnvpr_id`]
/// and every one of its [`crate::tree::GroupShape::children`]'s own ids
/// all share the one id-numbering space with every top-level sibling) —
/// and mints one strictly greater than every id found, the "pick
/// strictly-greater-than-every-existing-id, not just count + 1" contract
/// [`add_shape_and_reserialize`]'s own doc comment promises (a real deck
/// may have non-contiguous/gappy ids after shape deletions; `count + 1`
/// would risk colliding with a surviving higher id).
///
/// When `shapes` is empty (a rare but real case — e.g. a title-only
/// layout with no `p:sp` yet, `corpus/00_smoke/minimal.pptx` and
/// `corpus/00_smoke/three-slides.pptx` both being genuine, currently-
/// tracked examples), this mints `2`, never `1` — checked directly
/// against this repo's own `corpus/00_smoke/*.pptx` fixtures before
/// writing this function (every one of `ascii-text.pptx`/`minimal.pptx`/
/// `one-title.pptx`/`three-slides.pptx` authors `<p:cNvPr id="1" .../>` on
/// the tree ROOT's own `p:nvGrpSpPr`, with every real shape numbered `2`
/// upward), not assumed. That root id is **not** itself visible to this
/// function — `p:nvGrpSpPr`/`p:grpSpPr` stay in [`ShapeTree::unknown`]
/// wholesale, outside this crate's own P0 typed subset
/// ([`ShapeTree`]'s own doc comment) — so this `2` fallback is a fixed,
/// convention-based floor this function cannot actually derive from the
/// typed model alone, stated honestly rather than silently assumed to be
/// safe.
fn mint_next_cnvpr_id(shapes: &[ShapeNode]) -> u32 {
    fn max_cnvpr_id(shapes: &[ShapeNode], acc: &mut Option<u32>) {
        for node in shapes {
            let this_id = match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.cnvpr_id,
                ShapeNode::Picture(p) => p.cnvpr_id,
                ShapeNode::GraphicFrame(gf) => gf.cnvpr_id,
                ShapeNode::Group(g) => {
                    max_cnvpr_id(&g.children, acc);
                    g.cnvpr_id
                }
            };
            *acc = Some(acc.map_or(this_id, |m| m.max(this_id)));
        }
    }
    let mut max_id: Option<u32> = None;
    max_cnvpr_id(shapes, &mut max_id);
    // saturating_add: REL-REQ-5 total-not-panicking posture (debug builds
    // panic on overflow) against an already-absurd u32::MAX-shapes input
    // no real deck could ever reach.
    max_id.map_or(2, |m| m.saturating_add(1))
}

/// `p:cNvPr@name`'s PowerPoint-style auto-name for a freshly-minted shape
/// with no caller-supplied [`NewShapeSpec::name`] — `"TextBox {id}"`/
/// `"Rectangle {id}"`/`"Oval {id}"`, mirroring PowerPoint's own real
/// auto-naming convention for these three shape kinds (`"Oval"`, not
/// `"Ellipse"`, is PowerPoint's own actual name for `prstGeom
/// prst="ellipse"` — a deliberate, verified naming choice, not a typo).
fn default_shape_name(kind: NewShapeKind, cnvpr_id: u32) -> String {
    match kind {
        NewShapeKind::TextBox => format!("TextBox {cnvpr_id}"),
        NewShapeKind::Rectangle => format!("Rectangle {cnvpr_id}"),
        NewShapeKind::Ellipse => format!("Oval {cnvpr_id}"),
    }
}

/// **First-slice CREATE primitive** — the shape-insertion counterpart of
/// every other entry point in this module, all of which only ever MUTATE
/// something that already exists (this module's own opening sentence).
/// See this module's own doc comment for how this fits the larger
/// three-stage plan (bare shape insertion here; a title-placeholder
/// convenience and a whole-new-slide primitive are later, separate
/// slices, not attempted by this one).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same [`read_inventory`]/[`read_member_bytes`]/
/// [`RawTree::parse`]/[`lift_part`] pipeline shape every other entry point
/// in this module already uses), mints a fresh `p:cNvPr@id` strictly
/// greater than every `cNvPr@id` already present anywhere in the part's
/// shape tree ([`mint_next_cnvpr_id`] — at any `p:grpSp` nesting depth,
/// not just top-level), hand-synthesizes a brand-new `<p:sp>` element from
/// `spec` and that minted id
/// ([`crate::emit::synthesize_new_shape_xml`] — genuinely new bytes with
/// no prior source span to slice, unlike every other write path in this
/// crate), and appends it as the part's shape tree's own new LAST
/// top-level child ([`crate::emit::emit_part_with_appended_shape`] — an
/// unconditional append needing no "find the target" step at all, so
/// unlike [`emit_edited_part`] this path is INFALLIBLE once the part
/// itself is confirmed shape-bearing; see that function's own doc
/// comment). The whole package is reassembled exactly the same way every
/// other entry point in this module does
/// ([`reassemble_with_edited_part`]).
///
/// Returns the newly-created shape's own [`ObjectId`]
/// (`ObjectId::derive_shape(part_name, minted_id)`) ALONGSIDE the new
/// package bytes — the one entry point in this module that must, since
/// (unlike every mutate-something-existing sibling, whose caller already
/// supplies the `shape_id` it targets) the caller has no way to name the
/// thing it just asked this function to create; the returned id is what a
/// follow-up [`set_run_text_and_reserialize`]/
/// [`set_shape_transform_and_reserialize`]/[`set_run_style_and_reserialize`]
/// call would target next — this is the concrete proof (exercised by this
/// module's own test suite) that the new shape is a genuinely
/// first-class, addressable member of the model, not merely bytes that
/// happen to parse.
///
/// `spec.ext`/`spec.text`/`spec.name` are each validated — see
/// [`EditError::InvalidShapeExtent`]/[`EditError::InvalidShapeText`]/
/// [`EditError::InvalidShapeName`]'s own doc comments — entirely before
/// `pptx_bytes` is even opened, the same earliest-possible "reject before
/// writing anything" point [`set_run_text_and_reserialize`]'s own doc
/// comment already establishes as this module's standing discipline.
/// `spec.off` is never rejected, the same "may legitimately be authored
/// partially off-slide" reason [`crate::tree::Xfrm::set_off`]'s own doc
/// comment already gives.
///
/// # Scope, precisely (v1 boundaries — stated plainly, not silently
/// dropped, matching every other module in this crate's own "narrower
/// than the full addressable surface" posture)
///
/// - **Three shape kinds only** ([`NewShapeKind`]): `TextBox`/`Rectangle`/
///   `Ellipse`. A **line** is deliberately NOT a fourth kind — see
///   [`NewShapeKind`]'s own doc comment: ECMA models a line as `p:cxnSp`
///   (`CT_Connector`), a structurally different element from `p:sp`
///   (`CT_Shape`) entirely, not a `prstGeom` variant of the same element.
///   Connector-shape insertion is a real, separate feature for a later
///   slice.
/// - **Top-level insertion only.** The new shape always becomes a new
///   DIRECT child of the named part's own `p:spTree` — never inserted
///   into an existing `p:grpSp` group's own `children`. A caller wanting
///   a shape inside a group has no primitive for that yet in this crate.
/// - **Position and size are both required, both in EMU**
///   ([`NewShapeSpec::off`]/[`NewShapeSpec::ext`]) — see that struct's own
///   doc comment for why there is no partial/`Option` form here the way
///   [`ShapeTransformEdit`] has for an EDIT.
/// - **At most one paragraph, one run, of plain text**
///   ([`NewShapeSpec::text`]) — no bold/italic/underline/color/size
///   choice for that initial text in v1; a caller wanting styled initial
///   text calls [`set_run_style_and_reserialize`] against the returned
///   `ObjectId` afterward (`paragraph_index: 0, run_index: 0`), layering
///   that primitive on top exactly as composably as this whole module's
///   own doc comment already promises for every other combination.
/// - **No fill or line color/width.** The synthesized `p:spPr` carries
///   only `a:xfrm`/`a:prstGeom` — no `a:solidFill`/`a:ln`/`p:style` at
///   all. How any given downstream consumer paints an un-filled, unstyled
///   shape is that consumer's own concern, entirely outside this crate's
///   own layering (SPEC-02: `xenon-model` sits below `xenon-layout`/
///   `xenon-raster` and knows nothing about how either paints).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::InvalidShapeExtent`]/
/// [`EditError::InvalidShapeText`]/[`EditError::InvalidShapeName`] for the
/// three pre-flight checks above. There is no `ShapeNotFound`-shaped
/// error here at all — this function never looks for a PRE-EXISTING
/// shape, so that whole class of failure cannot occur.
pub fn add_shape_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    spec: NewShapeSpec,
) -> Result<(Vec<u8>, ObjectId), EditError> {
    if spec.ext.0 < 0 || spec.ext.1 < 0 {
        return Err(EditError::InvalidShapeExtent {
            cx: spec.ext.0,
            cy: spec.ext.1,
        });
    }
    if spec.text.as_deref().is_some_and(contains_illegal_xml_char) {
        return Err(EditError::InvalidShapeText);
    }
    if spec.name.as_deref().is_some_and(contains_illegal_xml_char) {
        return Err(EditError::InvalidShapeName);
    }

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

    let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);
    let name = spec
        .name
        .clone()
        .unwrap_or_else(|| default_shape_name(spec.kind, minted_id));
    let is_text_box = matches!(spec.kind, NewShapeKind::TextBox);
    let prst = match spec.kind {
        NewShapeKind::TextBox | NewShapeKind::Rectangle => "rect",
        NewShapeKind::Ellipse => "ellipse",
    };

    let new_shape_bytes = synthesize_new_shape_xml(
        minted_id,
        &name,
        is_text_box,
        prst,
        spec.off,
        spec.ext,
        spec.text.as_deref(),
    );

    let new_part_bytes = emit_part_with_appended_shape(&tree, &lifted, new_shape_bytes);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    Ok((final_bytes, ObjectId::derive_shape(part_name, minted_id)))
}

// ----------------------------------------------------- paragraph-lifecycle path

/// **Paragraph-lifecycle CREATE primitive** — see this module's own doc
/// comment for the full "straddles both families" scope/limits statement.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module uses), locates the target shape via [`find_shape`] (read-only —
/// this function never mutates an existing model field, module doc
/// comment), confirms it has a `p:txBody`
/// ([`EditError::ShapeHasNoTextBody`] otherwise), validates `at_index`
/// against `0..=body.paragraphs.len()`
/// ([`EditError::ParagraphInsertIndexOutOfRange`] otherwise), hand-
/// synthesizes a brand-new `<a:p>` from `text`
/// ([`crate::emit::synthesize_new_paragraph_xml`] — genuinely new bytes
/// with no prior source span to slice, the same shape
/// [`add_shape_and_reserialize`]'s own new `<p:sp>` already has), and
/// splices it into the target `p:txBody` at `at_index`
/// ([`crate::emit::emit_part_with_paragraph_op`], `0..=len()` splice
/// semantics — `at_index == body.paragraphs.len()` appends as the new
/// last paragraph). The whole package is reassembled exactly the same way
/// every other entry point in this module does
/// ([`reassemble_with_edited_part`]).
///
/// `text` is checked against [`contains_illegal_xml_char`]
/// ([`EditError::InvalidParagraphText`]) *before* `pptx_bytes` is even
/// opened — the same earliest-possible "reject before writing anything"
/// point [`set_run_text_and_reserialize`]'s own doc comment already
/// establishes as this module's standing discipline. Every other
/// identity-resolution failure (`part_name`/`shape_id`/`at_index`) is
/// still checked and reported before the returned bytes are produced: the
/// function only ever returns a freshly re-serialized whole package on
/// `Ok`, never a partial write on the bytes a caller actually receives.
/// Setting `text` to the empty string is accepted, not rejected — a
/// paragraph legitimately holding a run with `""` text is modeled as
/// valid ([`crate::tree::Run::text`]'s own doc comment), so this is a
/// real, supported call, not a special case.
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::InvalidParagraphText`]
/// for an illegal `text`; [`EditError::ShapeNotFound`] when `shape_id`
/// does not resolve anywhere in the part's shape tree, at any `p:grpSp`
/// nesting depth; [`EditError::ShapeHasNoTextBody`] when the found shape
/// has no `p:txBody` at all (out of scope for v1 — module doc comment);
/// [`EditError::ParagraphInsertIndexOutOfRange`] when `at_index` is
/// outside `0..=body.paragraphs.len()`.
pub fn insert_paragraph_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    at_index: u32,
    text: String,
) -> Result<Vec<u8>, EditError> {
    if contains_illegal_xml_char(&text) {
        return Err(EditError::InvalidParagraphText { shape_id, at_index });
    }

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
    if at_index as usize > body.paragraphs.len() {
        return Err(EditError::ParagraphInsertIndexOutOfRange { shape_id, at_index });
    }

    let new_paragraph_bytes = synthesize_new_paragraph_xml(&text);

    let new_part_bytes = emit_part_with_paragraph_op(
        &tree,
        &lifted,
        shape_id,
        ParagraphOp::Insert {
            at_index,
            new_paragraph_bytes: &new_paragraph_bytes,
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during validation but not during re-emit"
        ),
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

/// **Paragraph-lifecycle DELETE primitive** — see this module's own doc
/// comment for the full scope/limits statement.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, locates the target shape via [`find_shape`] (read-only
/// — this function never mutates an existing model field either;
/// deletion happens entirely at emit time by omission, module doc
/// comment), confirms it has a `p:txBody`
/// ([`EditError::ShapeHasNoTextBody`] otherwise), validates
/// `paragraph_index` against `0..body.paragraphs.len()`
/// ([`EditError::ParagraphIndexOutOfRange`] otherwise), refuses to remove
/// a shape's own LAST remaining paragraph
/// ([`EditError::CannotDeleteLastParagraph`] — see that variant's own doc
/// comment for the ECMA-376 `CT_TextBody` `a:p minOccurs="1"` reasoning),
/// and re-emits the whole part via
/// [`crate::emit::emit_part_with_paragraph_op`] with the target
/// paragraph's own [`crate::emit::RawTypedChild`] simply never pushed
/// (module doc comment: `emit_children`'s own documented anchor-
/// projection rule handles the rest). The whole package is reassembled
/// exactly the same way every other entry point in this module does
/// ([`reassemble_with_edited_part`]).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself; [`EditError::ShapeNotFound`]
/// when `shape_id` does not resolve anywhere in the part's shape tree, at
/// any `p:grpSp` nesting depth; [`EditError::ShapeHasNoTextBody`] when the
/// found shape has no `p:txBody` at all;
/// [`EditError::ParagraphIndexOutOfRange`] when `paragraph_index` is
/// outside `0..body.paragraphs.len()`;
/// [`EditError::CannotDeleteLastParagraph`] when `body.paragraphs.len() ==
/// 1` (checked only once `paragraph_index` is already confirmed to name
/// that one remaining paragraph).
pub fn delete_paragraph_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
) -> Result<Vec<u8>, EditError> {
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
    if paragraph_index as usize >= body.paragraphs.len() {
        return Err(EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index,
        });
    }
    if body.paragraphs.len() == 1 {
        return Err(EditError::CannotDeleteLastParagraph { shape_id });
    }

    let new_part_bytes = emit_part_with_paragraph_op(
        &tree,
        &lifted,
        shape_id,
        ParagraphOp::Delete { paragraph_index },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during validation but not during re-emit"
        ),
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

// ---------------------------------------------------------- z-order edit path

/// Which of one shape's four relative z-order moves
/// [`reorder_shape_z_order_and_reserialize`] performs. ECMA-376 gives
/// z-order no dedicated attribute at all: it is document order within
/// whichever `p:spTree`/`p:grpSp` element directly parents the shape —
/// confirmed against this engine's own render pipeline before writing
/// this type, not assumed: `xenon_layout::scene::resolve_scene`'s own
/// `walk` flattens `ShapeTree::shapes`/`GroupShape::children` in plain
/// array order with no re-sorting step, `xenon_layout::scene::ResolvedScene::shapes`'s
/// own doc comment states the consequence plainly ("every resolved
/// shape, in z-order (document order after flattening)"), and
/// `xenon_raster::render`'s own paint loop
/// (`render_scene_png_core`'s `for node in paint_order(&scene)`) paints
/// that exact sequence in order — so a LATER sibling paints OVER an
/// EARLIER one, the "later paints on top" rule this whole primitive
/// relies on. All four variants are relative moves against the shape's
/// own CURRENT position among its own immediate siblings only — there is
/// no "move to absolute index N" or "move directly above/below shape X"
/// primitive here, matching every real authoring tool's own "send
/// backward / bring forward / send to back / bring to front" menu
/// exactly (never a numeric z-index the user types in).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZOrderMove {
    /// Swap with the next LATER sibling (paints one step closer to the
    /// top). A documented no-op, not an error, when the shape is already
    /// its parent's LAST child.
    Forward,
    /// Swap with the next EARLIER sibling (paints one step closer to the
    /// bottom). A documented no-op, not an error, when the shape is
    /// already its parent's FIRST child.
    Backward,
    /// Move to the very END of its own parent's children — paints on top
    /// of every sibling in that same list. A no-op when already there.
    ToFront,
    /// Move to the very START of its own parent's children — paints
    /// underneath every sibling in that same list. A no-op when already
    /// there.
    ToBack,
}

/// Recursively locates `shape_id` among `shapes` (searching nested
/// [`ShapeNode::Group`] children at any depth — the same "ids unique
/// within a lifted part" guarantee [`find_shape_mut`]'s own doc comment
/// already cites, so there is never more than one node this could match)
/// and moves it within its own immediate parent's sibling list per
/// `direction` — **never** into a different list: a shape found nested
/// `k` levels deep only ever reorders among that ONE `p:grpSp`'s own
/// `children`, the "scoped to whichever list the target's own immediate
/// parent is" v1 boundary
/// [`reorder_shape_z_order_and_reserialize`]'s own doc comment states.
///
/// Deliberately generic over every [`ShapeNode`] variant (`Shape`/
/// `Connector`/`Picture`/`Group`/`GraphicFrame` alike, via
/// [`ShapeNode::id`]'s own already-generic match) — see
/// [`reorder_shape_z_order_and_reserialize`]'s own doc comment for why
/// that is a deliberately broader scope than every mutate-path entry
/// point above it in this module, not an oversight.
///
/// Returns `true` once `shape_id` is found and processed anywhere in
/// `shapes` (even when `direction` turned out to be a boundary no-op —
/// "found" and "actually moved" are different questions, see
/// [`apply_z_order_move`]'s own doc comment); `false` when no
/// [`ShapeNode`] anywhere in `shapes`, at any depth, carries this id.
fn reorder_shape_in_place(
    shapes: &mut [ShapeNode],
    shape_id: ObjectId,
    direction: ZOrderMove,
) -> bool {
    if let Some(idx) = shapes.iter().position(|n| n.id() == shape_id) {
        apply_z_order_move(shapes, idx, direction);
        return true;
    }
    for node in shapes.iter_mut() {
        if let ShapeNode::Group(group) = node {
            if reorder_shape_in_place(&mut group.children, shape_id, direction) {
                return true;
            }
        }
    }
    false
}

/// Moves the child at `idx` within `shapes` per `direction`, in place.
/// `idx` must be a valid index into `shapes` — every call site just
/// found it via `position`.
///
/// [`ZOrderMove::Forward`]/[`ZOrderMove::Backward`] swap `idx` with its
/// immediate array neighbor, guarded so a boundary position (already
/// last/first) is silently skipped rather than swapping out of bounds
/// (`[T]::swap` panics on an out-of-range index; there is no clamping
/// variant) — the concrete mechanism behind
/// [`reorder_shape_z_order_and_reserialize`]'s own documented "a no-op,
/// not an error" contract for those two variants.
///
/// [`ZOrderMove::ToFront`]/[`ZOrderMove::ToBack`] rotate the sub-slice
/// from `idx` to the relevant end by one: `shapes[idx..].rotate_left(1)`
/// moves the element at `idx` to the very end of `shapes` while shifting
/// every later sibling one step earlier, preserving their own relative
/// order — exactly "bring to front" (last = paints on top,
/// [`ZOrderMove`]'s own doc comment); `shapes[..=idx].rotate_right(1)` is
/// its mirror for "send to back". Both are already safe, allocation-free
/// no-ops when `idx` is already at the relevant end (`[T]::rotate_left`/
/// `rotate_right` never panic for a shift amount within the slice's own
/// length, which a 1-element sub-slice always satisfies), so neither arm
/// needs its own explicit boundary guard the way `Forward`/`Backward` do.
fn apply_z_order_move(shapes: &mut [ShapeNode], idx: usize, direction: ZOrderMove) {
    match direction {
        ZOrderMove::Forward => {
            if idx + 1 < shapes.len() {
                shapes.swap(idx, idx + 1);
            }
        }
        ZOrderMove::Backward => {
            if idx > 0 {
                shapes.swap(idx, idx - 1);
            }
        }
        ZOrderMove::ToFront => shapes[idx..].rotate_left(1),
        ZOrderMove::ToBack => shapes[..=idx].rotate_right(1),
    }
}

/// **First-slice z-order primitive** — this module's fifth entry point
/// (as of this slice); see the module doc comment's own paragraph for
/// this function for the fuller "changes order, never content" framing.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module uses), then calls [`reorder_shape_in_place`] against the
/// lifted part's own top-level `shapes` list — recursing into nested
/// [`ShapeNode::Group`] children exactly as far as needed to find
/// `shape_id`, at any depth, and reordering it within whichever list
/// (top-level `p:spTree`, or one specific `p:grpSp`'s own `children`) is
/// its own immediate parent, per `direction`.
/// [`EditError::ShapeNotFound`] when no [`ShapeNode`] anywhere in the
/// part's shape tree carries this id. Re-emits the whole part via
/// [`emit_part_with_reordered_shape`] (every child's own bytes reused
/// 100% verbatim — a reorder never touches a single byte belonging to
/// any shape's own content, only which array position each one's
/// already-existing span gets concatenated at) and reassembles the whole
/// package exactly the same way every other entry point in this module
/// does ([`reassemble_with_edited_part`]).
///
/// # Scope, precisely (v1 boundary — stated plainly, matching every other
/// module in this crate's own "narrower than the full addressable
/// surface" posture)
///
/// - **Never crosses a group boundary.** All four [`ZOrderMove`]
///   variants are scoped to whichever single list (top-level `p:spTree`,
///   or one `p:grpSp`'s own `children`) the target shape's own immediate
///   parent already is — [`ZOrderMove::ToFront`] on a shape nested inside
///   a group moves it to the end of THAT GROUP's own children, never out
///   of the group and on top of the whole slide. A caller wanting to
///   move a shape INTO or OUT OF a group (a structural re-parenting, not
///   a same-list reorder) has no primitive for that yet in this crate.
/// - **No absolute-position or relative-to-another-shape move.** Only
///   the four ECMA-authoring-tool-equivalent relative moves
///   ([`ZOrderMove`]'s own doc comment) — never "move to index N" or
///   "move directly above/below shape X".
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree, at any
/// depth. Forward/Backward at an already-last/first position (and
/// ToFront/ToBack when already there) are documented NO-OPS, not
/// errors — this function still returns `Ok` with a freshly
/// re-serialized (content-identical) part in that case, the same
/// "identity resolved, nothing rejected" posture every successful call
/// carries.
pub fn reorder_shape_z_order_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    direction: ZOrderMove,
) -> Result<Vec<u8>, EditError> {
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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    if !reorder_shape_in_place(&mut lifted.tree.shapes, shape_id, direction) {
        return Err(EditError::ShapeNotFound { shape_id });
    }

    let new_part_bytes =
        emit_part_with_reordered_shape(&tree, &lifted, shape_id).ok_or_else(|| {
            EditError::Internal {
                detail: format!(
                    "{part_name}: shape identity resolved during mutation but not during re-emit"
                ),
            }
        })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

// -------------------------------------------------------- background edit path

/// ECMA `ST_HexColorRGB`'s own lexical space -- exactly six ASCII hex
/// digits (`[0-9A-Fa-f]{6}`), no `#` prefix (unlike CSS) -- the same
/// canonical shape [`crate::tree::RunProps::set_solid_fill_rgb`]'s own
/// `{r:02X}{g:02X}{b:02X}` formatting already commits every `a:srgbClr@val`
/// this crate ever WRITES to. Case-insensitive on input (`"ff0000"` and
/// `"FF0000"` both accepted), always normalized to uppercase for output --
/// matching that same existing convention exactly, so a caller mixing this
/// primitive with [`set_run_color_and_reserialize`]/
/// [`set_run_style_and_reserialize`] sees one consistent hex spelling
/// across every color this crate ever emits, never two different
/// conventions for what is, underneath, the exact same `a:srgbClr@val`
/// ECMA construct at two different tree levels. `None` when `s` is not
/// exactly six hex digits (no `#` prefix, no 3-digit CSS shorthand, no
/// 8-digit alpha form).
fn parse_rgb_hex(s: &str) -> Option<String> {
    if s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(s.to_ascii_uppercase())
    } else {
        None
    }
}

/// One slide's background-fill edit request for
/// [`set_slide_background_and_reserialize`] -- mirrors the shape-fill
/// cluster's own `Solid { rgb_hex: String }` / `None` shape (checked
/// against this module for a landed `ShapeFillEdit`-shaped type before
/// designing this one; none existed yet as of this slice, so this is this
/// crate's own FIRST fill-edit-shaped type -- a future `ShapeFillEdit`
/// should converge on the identical `rgb_hex` validation rule this type
/// already commits to, [`parse_rgb_hex`]'s own doc comment).
///
/// Deliberately a plain two-variant enum, not an all-`Option` struct like
/// [`RunStyleEdit`]/[`ShapeTransformEdit`] -- there is no partial
/// background edit to combine ("set the color AND clear the fill" is
/// incoherent for a single ECMA `EG_FillProperties` choice slot), so
/// unlike those two types there is no all-`None`/`is_empty` state and no
/// matching [`EditError`] variant for "nothing was requested" -- the same
/// "calling this function at all is itself the requested change, never a
/// possible no-op" posture [`NewShapeSpec`]'s own doc comment already
/// states for a CREATE call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlideBackgroundEdit {
    /// `p:bgPr/a:solidFill/a:srgbClr@val` -- a flat RGB fill, ECMA
    /// `CT_SolidColorFillProperties` wrapping `CT_SRgbColor`. `rgb_hex`
    /// must be exactly six hex digits ([`parse_rgb_hex`]); anything else
    /// fails the whole call with [`EditError::InvalidBackgroundHex`],
    /// checked before `pptx_bytes` is even opened.
    Solid {
        /// Six-hex-digit RGB, case-insensitive on input (see
        /// [`parse_rgb_hex`]'s own doc comment for the exact accepted
        /// lexical space and its output normalization).
        rgb_hex: String,
    },
    /// `p:bgPr/a:noFill` -- ECMA `CT_NoFillProperties`, an explicit,
    /// empty "no direct fill on this level" state. **Not** the same thing
    /// as deleting `p:bg` outright: this primitive never removes `p:bg`,
    /// only ever replaces or inserts its content, so a slide that never
    /// had a `p:bg` at all and one whose `p:bg/p:bgPr` is explicitly
    /// `a:noFill` are two different authored states, both legal -- this
    /// variant only ever produces the second (a caller wanting "no
    /// explicit override at all, fall back to the layout/master chain"
    /// has no primitive for REMOVING `p:bg` entirely yet in this crate).
    ///
    /// Also the v1 answer for "remove an existing `p:bgRef`": ECMA's own
    /// `CT_Background` choice group permits exactly one of `p:bgPr`/
    /// `p:bgRef`, so there is no way to "clear" a style-matrix reference
    /// other than replacing it with a `p:bgPr` -- `None` is the one v1
    /// write shape that does not also assert a color, so it is what this
    /// crate offers for that case; see
    /// [`set_slide_background_and_reserialize`]'s own doc comment for the
    /// exact "a pre-existing `p:bgRef` is silently replaced" statement.
    None,
}

/// **First-slice proof-of-primitive** -- see this module's own doc
/// comment for the general "mutate a value, then re-save" posture every
/// entry point in this module shares. The first entry point in this
/// module to touch `p:cSld`'s OWN direct children rather than reaching
/// into `p:spTree` -- every prior entry point in this module (run-level
/// or shape-level, including [`add_shape_and_reserialize`]'s own
/// brand-new element) addresses something inside the slide's shape tree;
/// `p:cSld/p:bg` (ECMA `CT_Background`) is a SIBLING of `p:spTree`, not a
/// descendant of it (`CT_CommonSlideData`'s own fixed sequence: `bg?,
/// spTree, custDataLst?, controls?, extLst?`) -- so this function takes
/// no `shape_id` at all, the first entry point in this module for which
/// that is true.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same [`read_inventory`]/[`read_member_bytes`]/
/// [`RawTree::parse`]/[`lift_part`] pipeline every other entry point in
/// this module already uses), and either REPLACES an already-existing
/// `p:bg`'s entire content ([`crate::tree::LiftedPart::bg`] is `Some`) or
/// INSERTS a freshly-synthesized `p:bg` as `p:cSld`'s new first child
/// ([`crate::tree::LiftedPart::bg`] is `None`) -- see
/// [`crate::emit::emit_part_with_bg`]'s own doc comment for the exact
/// splice mechanics of both cases. `fill` is rendered to `p:bgPr`'s own
/// bytes by [`crate::emit::synthesize_bg_pr_xml`] before either case
/// runs -- the SAME bytes feed both the replace and the insert path, so
/// there is exactly one place that decides what a `Solid`/`None` edit
/// actually writes.
///
/// **A pre-existing `p:bgRef` is silently replaced, not merged or
/// preserved** -- see [`SlideBackgroundEdit::None`]'s own doc comment for
/// why: ECMA's own `CT_Background` choice group (`p:bgPr` XOR `p:bgRef`)
/// makes "keep the theme reference AND also set a direct color"
/// incoherent, so every call through this function, on a slide that had
/// a `p:bgRef`, unconditionally removes it in favor of a freshly-written
/// `p:bgPr` -- stated plainly here since it is a real, semantics-changing
/// side effect of an otherwise ordinary-looking color/no-fill edit, not
/// merely an implementation detail.
///
/// Unlike every shape/run-level entry point in this module, this path is
/// **infallible past its own up-front validation**: `p:bg`'s presence and
/// identity are already fully known from `lifted.bg` at lift time (see
/// [`crate::emit::emit_part_with_bg`]'s own doc comment) -- there is no
/// recursive-descent target to re-resolve at emit time and possibly fail
/// to re-find, so this function has no [`EditError::Internal`] case at
/// all, unlike [`set_run_style_and_reserialize`]/
/// [`set_shape_transform_and_reserialize`]/
/// [`reorder_shape_z_order_and_reserialize`].
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::InvalidBackgroundHex`]
/// when `fill` is [`SlideBackgroundEdit::Solid`] with an `rgb_hex` that
/// is not exactly six hex digits, checked *before* `pptx_bytes` is even
/// opened -- the same earliest-possible "reject before writing anything"
/// point [`add_shape_and_reserialize`]'s own pre-flight checks already
/// establish. There is no `ShapeNotFound`-shaped error here at all --
/// this function addresses no shape, so that whole class of failure
/// cannot occur (the same reasoning [`add_shape_and_reserialize`]'s own
/// doc comment already gives for its own, differently-shaped, absence of
/// that error).
pub fn set_slide_background_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    fill: SlideBackgroundEdit,
) -> Result<Vec<u8>, EditError> {
    let rgb_hex = match &fill {
        SlideBackgroundEdit::Solid { rgb_hex } => match parse_rgb_hex(rgb_hex) {
            Some(normalized) => Some(normalized),
            None => {
                return Err(EditError::InvalidBackgroundHex {
                    rgb_hex: rgb_hex.clone(),
                });
            }
        },
        SlideBackgroundEdit::None => None,
    };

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

    let bg_pr_bytes = synthesize_bg_pr_xml(rgb_hex.as_deref());
    let new_part_bytes = emit_part_with_bg(&tree, &lifted, bg_pr_bytes);

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

// -------------------------------------------------------- group/ungroup path

/// Q16.16 fixed-point "1.0" — numerically identical to
/// `xenon_layout::affine::FX_ONE` (`65536`), duplicated here rather than
/// imported: this crate sits BELOW `xenon-layout` in this workspace's own
/// locked crate layering (SPEC-02: `opc <- model <- layout <- raster`, no
/// back edges — CLAUDE.md's own iron rule; this crate's own `Cargo.toml`
/// has no `xenon-layout` dependency at all, and adding one would invert
/// the layering [`ungroup_shapes_and_reserialize`] otherwise composes
/// correctly with). [`round_emu_local`]'s own doc comment carries the
/// matching duplication of App K B.46's rounding rule this constant is
/// used with.
const FX_ONE: i64 = 1 << 16;

/// Full circle in 60000ths of a degree (`360 * 60000`) — the same constant
/// `xenon_layout::affine::normalize_rot_60k` uses to normalize `@rot`
/// (necessarily duplicated, [`FX_ONE`]'s own doc comment); this module
/// only ever needs it for one check
/// ([`ungroup_shapes_and_reserialize`]'s own "is this group's own rotation
/// the ECMA identity" gate), not the full sin/cos table that function's
/// own module builds on top of it.
const FULL_CIRCLE_60K_LOCAL: i64 = 21_600_000;

/// App K B.46's half-away-from-zero rounding rule — byte-for-byte the same
/// algorithm as `xenon_layout::math::round_emu` (that function's own doc
/// comment carries the full citation, including the documented
/// negative-branch deviation from the appendix's own literal pseudocode
/// this implementation also follows). Necessarily duplicated here rather
/// than imported — see [`FX_ONE`]'s own doc comment for why — so
/// [`group_shapes_and_reserialize`]/[`ungroup_shapes_and_reserialize`]'s
/// own child-coordinate-remap arithmetic agrees, value for value, with
/// `xenon_layout::affine::child_remap_transform` — the exact formula the
/// RENDERER composes group+child transforms with — rather than merely
/// being mathematically equivalent to it. This crate's own test suite
/// cross-checks this function against `xenon-layout`'s own published
/// worked values (the best available substitute for sharing the one
/// implementation directly).
///
/// # Panics
///
/// Same documented boundary as the original: panics if the rounded result
/// does not fit in `i64` — not reachable from real EMU-range geometry
/// (SPEC-14's ceilings), an internal invariant rather than a user-facing
/// failure mode. Matched exactly, deliberately, not softened into a
/// saturating/silent fallback: diverging from the original's own documented
/// behavior here would make this duplicate NOT byte-for-byte the same
/// algorithm, defeating the one reason it exists.
fn round_emu_local(num: i128, den: i128) -> i64 {
    debug_assert!(den > 0);
    let (q, r) = (num.div_euclid(den), num.rem_euclid(den));
    let bump: i128 = if num >= 0 {
        i128::from(r * 2 >= den)
    } else {
        i128::from(r * 2 > den)
    };
    i64::try_from(q + bump).unwrap_or_else(|_| {
        panic!("EMU overflow in round_emu_local({num}, {den}): ceilings should prevent this")
    })
}

/// The group child-to-parent coordinate remap's own linear (per-axis
/// scale) component — byte-for-byte the same computation as
/// `xenon_layout::affine`'s own private `axis_scale_fx` (necessarily
/// duplicated, [`FX_ONE`]'s own doc comment). `None` when `domain_ext`
/// (the `a:chExt` component being divided by) is `<= 0` — LR-A6's own
/// degenerate rule, the renderer's own scale-to-zero-with-diagnostic
/// clamp — [`ungroup_shapes_and_reserialize`] treats this as a named,
/// unsupported case ([`EditError::UngroupUnsupportedChildScale`]) rather
/// than silently inverting through a zero scale.
fn axis_scale_fx_local(range_ext: i64, domain_ext: i64) -> Option<i64> {
    if domain_ext <= 0 {
        None
    } else {
        Some(round_emu_local(
            i128::from(range_ext) * i128::from(FX_ONE),
            i128::from(domain_ext),
        ))
    }
}

/// Apply one already-resolved Q16.16 axis scale to one EMU value —
/// byte-for-byte the same computation as `xenon_layout::affine`'s own
/// private `fx_apply_1d` (necessarily duplicated, [`FX_ONE`]'s own doc
/// comment).
fn fx_apply_1d_local(scale_fx: i64, v: i64) -> i64 {
    round_emu_local(i128::from(scale_fx) * i128::from(v), i128::from(FX_ONE))
}

/// Whichever of `node`'s own five [`ShapeNode`] variants carries a
/// queryable `a:xfrm`, read uniformly — [`crate::tree::Shape`]/
/// [`crate::tree::Picture`]/[`crate::tree::GroupShape`] all wrap theirs in
/// a `p:spPr`/`p:grpSpPr` ([`crate::tree::SpPr::xfrm`]);
/// [`crate::tree::GraphicFrame`] carries its own `p:xfrm` as a direct
/// field instead, no `p:spPr` wrapper at all ([`crate::tree::GraphicFrame`]'s
/// own doc comment). `None` covers every "nothing to read" case uniformly:
/// no `p:spPr`/`p:grpSpPr` at all, or one present with no `a:xfrm` inside
/// it.
fn node_xfrm(node: &ShapeNode) -> Option<&Xfrm> {
    match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.sp_pr.as_ref()?.xfrm.as_ref(),
        ShapeNode::Picture(p) => p.sp_pr.as_ref()?.xfrm.as_ref(),
        ShapeNode::GraphicFrame(gf) => gf.xfrm.as_ref(),
        ShapeNode::Group(g) => g.grp_sp_pr.as_ref()?.xfrm.as_ref(),
    }
}

/// The mutable counterpart of [`node_xfrm`] — same coverage, same `None`
/// cases, `&mut` throughout so [`ungroup_shapes_and_reserialize`] can call
/// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`] against
/// whichever variant `node` actually is without a five-armed match at every
/// call site.
fn node_xfrm_mut(node: &mut ShapeNode) -> Option<&mut Xfrm> {
    match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.sp_pr.as_mut()?.xfrm.as_mut(),
        ShapeNode::Picture(p) => p.sp_pr.as_mut()?.xfrm.as_mut(),
        ShapeNode::GraphicFrame(gf) => gf.xfrm.as_mut(),
        ShapeNode::Group(g) => g.grp_sp_pr.as_mut()?.xfrm.as_mut(),
    }
}

/// `node`'s own effective `a:off`/`a:ext` — [`node_xfrm`]'s own read, with
/// ECMA's own "absent defaults to 0" convention applied
/// ([`crate::tree::Xfrm::off_emu`]/[`crate::tree::Xfrm::ext_emu`]) when
/// `node` has no `a:xfrm` at all ([`node_xfrm`] returned `None`) —
/// [`group_shapes_and_reserialize`]'s own bounding-box computation reads
/// every target through this, the same "absent means the ECMA default, not
/// an error" posture this crate already takes for a shape-transform EDIT's
/// own untouched fields.
fn node_off_ext(node: &ShapeNode) -> (PointEmu, SizeEmu) {
    match node_xfrm(node) {
        Some(xfrm) => (xfrm.off_emu(), xfrm.ext_emu()),
        None => (PointEmu { x: 0, y: 0 }, SizeEmu { cx: 0, cy: 0 }),
    }
}

/// PowerPoint's own actual auto-naming convention for a freshly-synthesized
/// group with no caller-supplied name (there is no [`NewShapeSpec::name`]-
/// style override for [`group_shapes_and_reserialize`] — its own signature,
/// unlike [`add_shape_and_reserialize`]'s, has no room for one) — mirrors
/// [`default_shape_name`]'s own naming pattern for the three
/// [`NewShapeKind`] variants, one more shape kind.
fn default_group_name(cnvpr_id: u32) -> String {
    format!("Group {cnvpr_id}")
}

/// Whether `shape_id` exists ANYWHERE among `shapes` (top-level or nested
/// inside any depth of `p:grpSp`) — used only to distinguish "does not
/// exist in this part's shape tree at all"
/// ([`EditError::GroupTargetNotFound`]/[`EditError::UngroupTargetNotFound`])
/// from "exists, but nested" ([`EditError::GroupTargetNotTopLevel`]/
/// [`EditError::UngroupTargetNotTopLevel`]) once a direct top-level lookup
/// has already failed. Delegates to [`shape_or_subtree_contains`] (widened
/// to `pub(crate)` for this reuse) rather than a second, independently
/// written recursive walk — the exact "the splice logic exists in exactly
/// one place" posture this crate already follows elsewhere (this module's
/// own doc comment, [`reassemble_with_edited_part`]'s own doc comment).
fn found_anywhere(shapes: &[ShapeNode], shape_id: ObjectId) -> bool {
    shapes
        .iter()
        .any(|n| shape_or_subtree_contains(n, shape_id))
}

/// **Second CREATE primitive** (as of this slice) — see this module's own
/// doc comment for the full arithmetic reasoning
/// ([`group_shapes_and_reserialize`]'s own paragraph there) and
/// [`ungroup_shapes_and_reserialize`]'s own doc comment for its
/// mathematical inverse.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module already uses), resolves every one of `shape_ids` to a TOP-LEVEL
/// [`crate::tree::ShapeNode`] on the named part's own `p:spTree`
/// ([`EditError::GroupTargetNotFound`]/[`EditError::GroupTargetNotTopLevel`]
/// otherwise), computes the axis-aligned union bounding box of every
/// target's own [`node_off_ext`] (each span, independently, corner-order-
/// normalized so a target authored with a negative `a:ext` component still
/// contributes its true left/right or top/bottom edge —
/// [`crate::tree::SizeEmu`]'s own doc comment: "negative extents are
/// preserved in the model"), clamped to at least `1` EMU on each axis
/// (LR-A6's own degenerate-scale rule: a zero-or-negative `a:chExt`
/// component would clamp the renderer's own child-remap scale to zero on
/// that axis, collapsing every child to a single point — since this
/// function always sets `a:chExt` numerically equal to its own `a:ext`,
/// floor-clamping the computed extent to `1` keeps the remap's own scale
/// exactly `FX_ONE` on both axes regardless of how degenerate the input
/// bounding box was, at the cost of the group's own reported size being at
/// least `1` EMU wider/taller than the true bounding box in that specific
/// degenerate case — a deliberately conservative, "always exactly
/// position-preserving" choice over a numerically-truer but occasionally-
/// degenerate one), mints a fresh `p:cNvPr@id` strictly greater than every
/// `cNvPr@id` already present anywhere in the part's shape tree
/// ([`mint_next_cnvpr_id`], the same helper [`add_shape_and_reserialize`]
/// already uses, reused verbatim — its own doc comment's "unique across
/// the WHOLE slide" reasoning applies identically to a freshly-minted
/// GROUP id), and hands all of this to
/// [`crate::emit::emit_part_with_new_group`] to actually splice the bytes:
/// every target's own byte span moved, completely unmodified, inside a
/// freshly-synthesized `p:grpSp` at the position of the earliest target
/// among the part's own top-level siblings, every other top-level sibling
/// left untouched. The whole package is reassembled exactly the same way
/// every other entry point in this module does
/// ([`reassemble_with_edited_part`]).
///
/// Returns the newly-created group's own [`ObjectId`]
/// (`ObjectId::derive_shape(part_name, minted_id)`) ALONGSIDE the new
/// package bytes — the same "the caller has no way to name the thing it
/// just asked this function to create" reasoning
/// [`add_shape_and_reserialize`]'s own doc comment already gives for its
/// own analogous return shape.
///
/// # Scope, precisely (v1 boundaries — stated plainly, not silently
/// dropped, matching every other module in this crate's own "narrower
/// than the full addressable surface" posture)
///
/// - **`shape_ids` must have at least 2 entries, no duplicates** — checked,
///   and rejected with a named error
///   ([`EditError::TooFewGroupTargets`]/[`EditError::DuplicateGroupTarget`]),
///   entirely before `pptx_bytes` is even opened, the same earliest-
///   possible "reject before writing anything" point
///   [`set_run_text_and_reserialize`]'s own doc comment already
///   establishes as this module's standing discipline.
/// - **Every target must already be a TOP-LEVEL `p:spTree` child** — not
///   nested inside any existing `p:grpSp`
///   ([`EditError::GroupTargetNotTopLevel`]). Grouping an already-nested
///   shape into a second, different group is a real, separate feature for
///   a later slice.
/// - **Any [`ShapeNode`] kind may be a target** (`p:sp`/`p:cxnSp`/`p:pic`/
///   `p:graphicFrame`/`p:grpSp` all structurally support being a `p:grpSp`
///   child per ECMA's own `EG_ShapeGroupElements` choice group) — unlike
///   [`add_shape_and_reserialize`]/[`set_shape_transform_and_reserialize`]'s
///   own `p:sp`/`p:cxnSp`-only restriction, this function never edits a
///   target's own content at all, only relocates its already-valid,
///   unmodified byte span — there is no kind-specific structural risk the
///   way an in-place content mutation would have, so no kind restriction is
///   needed.
/// - **No caller-supplied name.** The new group is always auto-named
///   PowerPoint-style ([`default_group_name`]) — this function's own fixed
///   signature has no room for a [`NewShapeSpec::name`]-style override.
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::TooFewGroupTargets`]/
/// [`EditError::DuplicateGroupTarget`] for the two pre-flight checks above;
/// [`EditError::GroupTargetNotFound`]/[`EditError::GroupTargetNotTopLevel`]
/// per target once the part is open.
pub fn group_shapes_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_ids: &[ObjectId],
) -> Result<(Vec<u8>, ObjectId), EditError> {
    if shape_ids.len() < 2 {
        return Err(EditError::TooFewGroupTargets {
            count: shape_ids.len(),
        });
    }
    for i in 0..shape_ids.len() {
        for j in (i + 1)..shape_ids.len() {
            if shape_ids[i] == shape_ids[j] {
                return Err(EditError::DuplicateGroupTarget {
                    shape_id: shape_ids[i],
                });
            }
        }
    }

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

    let mut min_x = i64::MAX;
    let mut min_y = i64::MAX;
    let mut max_x = i64::MIN;
    let mut max_y = i64::MIN;
    for &shape_id in shape_ids {
        let Some(node) = lifted.tree.shapes.iter().find(|n| n.id() == shape_id) else {
            let nested = found_anywhere(&lifted.tree.shapes, shape_id);
            return Err(if nested {
                EditError::GroupTargetNotTopLevel { shape_id }
            } else {
                EditError::GroupTargetNotFound { shape_id }
            });
        };
        let (off, ext) = node_off_ext(node);
        let (x0, x1) = (off.x, off.x.saturating_add(ext.cx));
        let (lo_x, hi_x) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        min_x = min_x.min(lo_x);
        max_x = max_x.max(hi_x);
        let (y0, y1) = (off.y, off.y.saturating_add(ext.cy));
        let (lo_y, hi_y) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
        min_y = min_y.min(lo_y);
        max_y = max_y.max(hi_y);
    }

    let off = (min_x, min_y);
    let ext = (
        max_x.saturating_sub(min_x).max(1),
        max_y.saturating_sub(min_y).max(1),
    );

    let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);
    let name = default_group_name(minted_id);

    let new_part_bytes =
        emit_part_with_new_group(&tree, &lifted, shape_ids, minted_id, &name, off, ext)
            .ok_or_else(|| EditError::Internal {
                detail: format!(
                    "{part_name}: group targets resolved during validation but not during \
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

    Ok((final_bytes, ObjectId::derive_shape(part_name, minted_id)))
}

/// **Mathematical inverse of [`group_shapes_and_reserialize`]** — see this
/// module's own doc comment for the full arithmetic reasoning and stated
/// v1 scope.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module already uses), resolves `group_id` to a TOP-LEVEL
/// [`crate::tree::ShapeNode::Group`] on the named part's own `p:spTree`
/// ([`EditError::UngroupTargetNotFound`]/[`EditError::UngroupTargetNotTopLevel`]
/// otherwise), reads its own `p:grpSpPr/a:xfrm`
/// ([`EditError::UngroupGroupHasNoXfrm`] if absent), validates its own
/// `rot`/`flipH`/`flipV` are all at the ECMA identity
/// ([`EditError::UngroupUnsupportedGroupTransform`] otherwise) and that its
/// own child-coordinate remap scale is uniform and strictly positive on
/// both axes ([`EditError::UngroupUnsupportedChildScale`] otherwise —
/// [`axis_scale_fx_local`]'s own doc comment for the exact fixed-point
/// computation, byte-for-byte the same one
/// `xenon_layout::affine::child_remap_transform` itself performs), then
/// validates EVERY child has its own `a:xfrm` to rewrite
/// ([`EditError::UngroupChildHasNoXfrm`] otherwise) — all of this read-only
/// validation completing, and any of it free to fail, entirely BEFORE this
/// function mutates a single child's `a:off`/`a:ext`.
///
/// Once validated, mutates each child's own [`Xfrm`] in place via
/// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`] — the SAME
/// two setters [`set_shape_transform_and_reserialize`] already uses, reused
/// verbatim — to the position [`fx_apply_1d_local`] (the group's own
/// resolved scale and translation, applied exactly the way
/// `xenon_layout::affine::child_remap_transform`'s own `apply_point`/
/// `apply_linear` would) computes from that child's own PRIOR `a:off`/
/// `a:ext`. `a:rot`/`flipH`/`flipV`, `p:txBody`, and everything else about
/// each child is never touched — the v1 "uniform, identity-group-rotation"
/// scope this module's own doc comment states is exactly what makes this
/// safe: a uniform scale commutes with a child's own rotation regardless of
/// its value, so leaving it byte-for-byte unchanged while only rewriting
/// `a:off`/`a:ext` is provably exact under that scope, not an
/// approximation. Hands the whole thing to
/// [`crate::emit::emit_part_with_ungrouped_group`] to actually splice the
/// bytes: every child's own (possibly rewritten) element promoted to a
/// fresh top-level `p:spTree` child, in original relative order, at the
/// position the group itself used to occupy; the group's own `p:grpSp`
/// wrapper — its own `p:nvGrpSpPr` (id/name/non-visual properties),
/// `p:grpSpPr`'s own content beyond `a:xfrm`, and any unknown content
/// recorded as a direct child of `p:grpSp` itself — is discarded entirely,
/// a real and inherent fidelity boundary of dissolving a group (stated
/// honestly, not silently claimed lossless): once the group itself ceases
/// to exist, there is no surviving element for content that was uniquely
/// attached to the WRAPPER, rather than to one of its children, to
/// reattach to. The whole package is reassembled exactly the same way every
/// other entry point in this module does ([`reassemble_with_edited_part`]).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself; the six group/child validation
/// failures named above; [`EditError::InvalidExtent`] in the rare case a
/// child's own PRIOR `a:ext` was itself already negative (an
/// adversarial/malformed-input case — [`crate::tree::SizeEmu`]'s own doc
/// comment: negative extents are preserved, not rejected, at lift time)
/// and the computed new extent is therefore also negative — the same named
/// error, and the same ECMA `a:ext`/`ST_PositiveCoordinate` reasoning,
/// [`set_shape_transform_and_reserialize`]'s own doc comment already gives
/// for its own analogous case.
pub fn ungroup_shapes_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    group_id: ObjectId,
) -> Result<Vec<u8>, EditError> {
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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let group_idx = match lifted.tree.shapes.iter().position(|n| n.id() == group_id) {
        Some(i) if matches!(lifted.tree.shapes[i], ShapeNode::Group(_)) => i,
        Some(_) => return Err(EditError::UngroupTargetNotFound { group_id }),
        None => {
            let nested = found_anywhere(&lifted.tree.shapes, group_id);
            return Err(if nested {
                EditError::UngroupTargetNotTopLevel { group_id }
            } else {
                EditError::UngroupTargetNotFound { group_id }
            });
        }
    };

    let (sx, sy, tx, ty) = {
        let ShapeNode::Group(group) = &lifted.tree.shapes[group_idx] else {
            return Err(EditError::Internal {
                detail: format!("{part_name}: ungroup target lost its Group kind"),
            });
        };
        let xfrm = group
            .grp_sp_pr
            .as_ref()
            .and_then(|sp| sp.xfrm.as_ref())
            .ok_or(EditError::UngroupGroupHasNoXfrm { group_id })?;

        let rot_is_identity = i64::from(xfrm.rot_60kdeg).rem_euclid(FULL_CIRCLE_60K_LOCAL) == 0;
        if !rot_is_identity || xfrm.flip_h || xfrm.flip_v {
            return Err(EditError::UngroupUnsupportedGroupTransform { group_id });
        }

        let off = xfrm.off_emu();
        let ext = xfrm.ext_emu();
        let ch_off = xfrm.ch_off.as_ref().map_or((0i64, 0i64), |p| (p.x, p.y));
        let ch_ext = xfrm.ch_ext.as_ref().map_or((0i64, 0i64), |s| (s.cx, s.cy));

        let sx = axis_scale_fx_local(ext.cx, ch_ext.0);
        let sy = axis_scale_fx_local(ext.cy, ch_ext.1);
        let (sx, sy) = match (sx, sy) {
            (Some(sx), Some(sy)) if sx == sy && sx > 0 => (sx, sy),
            _ => return Err(EditError::UngroupUnsupportedChildScale { group_id }),
        };
        let tx = off.x.saturating_sub(fx_apply_1d_local(sx, ch_off.0));
        let ty = off.y.saturating_sub(fx_apply_1d_local(sy, ch_off.1));
        (sx, sy, tx, ty)
    };

    // Read-only pass: every child must already have its own a:xfrm --
    // checked, and any failure reported, entirely before the mutating pass
    // below touches anything (this module's own "reject before writing
    // anything" discipline).
    {
        let ShapeNode::Group(group) = &lifted.tree.shapes[group_idx] else {
            return Err(EditError::Internal {
                detail: format!("{part_name}: ungroup target lost its Group kind"),
            });
        };
        for child in &group.children {
            if node_xfrm(child).is_none() {
                return Err(EditError::UngroupChildHasNoXfrm {
                    group_id,
                    child_id: child.id(),
                });
            }
        }
    }

    let child_edits = {
        let ShapeNode::Group(group) = &mut lifted.tree.shapes[group_idx] else {
            return Err(EditError::Internal {
                detail: format!("{part_name}: ungroup target lost its Group kind"),
            });
        };
        let mut child_edits: Vec<XfrmEdit> = Vec::with_capacity(group.children.len());
        for child in &mut group.children {
            let child_id = child.id();
            let Some(xfrm) = node_xfrm_mut(child) else {
                return Err(EditError::Internal {
                    detail: format!(
                        "{part_name}: group child {} lost its xfrm between validation and \
                         mutation",
                        child_id.to_hex()
                    ),
                });
            };
            let xfrm_ordinal = Some(xfrm.at.ordinal);
            let prior_off_ordinal = xfrm.off.as_ref().map(|p| p.at.ordinal);
            let prior_ext_ordinal = xfrm.ext.as_ref().map(|s| s.at.ordinal);

            let prior_off = xfrm.off_emu();
            let prior_ext = xfrm.ext_emu();
            let new_off_x = fx_apply_1d_local(sx, prior_off.x).saturating_add(tx);
            let new_off_y = fx_apply_1d_local(sy, prior_off.y).saturating_add(ty);
            let new_ext_cx = fx_apply_1d_local(sx, prior_ext.cx);
            let new_ext_cy = fx_apply_1d_local(sy, prior_ext.cy);

            xfrm.set_off(new_off_x, new_off_y);
            let off_edit = match prior_off_ordinal {
                Some(ordinal) => XfrmChildEdit::Replaced { ordinal },
                None => XfrmChildEdit::Inserted,
            };

            if !xfrm.set_ext(new_ext_cx, new_ext_cy) {
                return Err(EditError::InvalidExtent {
                    shape_id: child_id,
                    cx: new_ext_cx,
                    cy: new_ext_cy,
                });
            }
            let ext_edit = match prior_ext_ordinal {
                Some(ordinal) => XfrmChildEdit::Replaced { ordinal },
                None => XfrmChildEdit::Inserted,
            };

            child_edits.push(XfrmEdit {
                off: off_edit,
                ext: ext_edit,
                attrs: XfrmAttrsEdit::default(),
                xfrm_ordinal,
            });
        }
        child_edits
    };

    let new_part_bytes = emit_part_with_ungrouped_group(&tree, &lifted, group_id, &child_edits)
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: ungroup target resolved during mutation but not during re-emit"
            ),
        })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

// ----------------------------------------------------------- run-list path

/// Walk to the target paragraph itself -- the shared shape/body/paragraph
/// prefix of [`find_run_mut`]'s own walk, stopping one level higher:
/// unlike [`find_run_mut`], this validates no `run_index`/`at_run_index`
/// at all, since [`insert_run_and_reserialize`]'s own splice position may
/// legally equal `paragraph.runs.len()` (append past the last run,
/// `0..=len()` splice semantics) -- a value [`find_run_mut`]'s own
/// [`EditError::RunIndexOutOfRange`] check would incorrectly reject.
/// [`delete_run_and_reserialize`] does not need this helper at all --
/// deleting an EXISTING run's own index is exactly what [`find_run_mut`]'s
/// own stricter walk already validates, so that function reuses it
/// unchanged instead (see [`delete_run_and_reserialize`]'s own doc
/// comment).
fn find_paragraph_mut(
    tree: &mut ShapeTree,
    shape_id: ObjectId,
    paragraph_index: u32,
) -> Result<&mut Paragraph, EditError> {
    let shape =
        find_shape_mut(&mut tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_mut()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    body.paragraphs
        .get_mut(paragraph_index as usize)
        .ok_or(EditError::ParagraphIndexOutOfRange {
            shape_id,
            paragraph_index,
        })
}

/// **Sibling-insertion counterpart of [`set_run_text_and_reserialize`]** --
/// see this module's own doc comment for the fuller "CREATE character,
/// spliced against an EXISTING shape identity" framing. Reached through
/// [`crate::emit::RunOp::Insert`] and its own
/// [`crate::emit::emit_part_with_run_op`] descent, deliberately separate
/// from [`emit_edited_part`] -- see [`crate::emit::RunOp`]'s own doc
/// comment for why.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module uses), validates `(shape_id, paragraph_index)` resolves via
/// [`find_paragraph_mut`] (at any `p:grpSp` nesting depth) and that
/// `at_run_index <= paragraph.runs.len()` ([`EditError::RunIndexOutOfRange`],
/// reused here for a SPLICE POSITION rather than an existing run's own
/// index -- `0..=len()` is the valid range, one past [`find_run_mut`]'s
/// own stricter `0..len()`), hand-synthesizes the new run's own complete
/// bytes ([`crate::emit::synthesize_new_run_xml`]), and re-emits the
/// whole part via [`crate::emit::emit_part_with_run_op`]. Reassembles the
/// whole package exactly the same way every other entry point in this
/// module does ([`reassemble_with_edited_part`]).
///
/// `text` is checked against [`contains_illegal_xml_char`]
/// ([`EditError::InvalidRunText`] -- see that variant's own doc comment
/// for the full XML 1.0 `Char`-production citation) *before* `pptx_bytes`
/// is even opened -- the earliest "reject before writing anything" point
/// [`set_run_text_and_reserialize`]'s own doc comment already establishes
/// as this module's standing discipline for the identical concern one
/// level down (a REPLACED run's text, rather than a freshly INSERTED
/// one). The new run never carries `a:rPr` at all -- see this module's
/// own doc comment for the "layer `set_run_style_and_reserialize` on top
/// afterward" composability this is meant to invite, not a permanent
/// styling gap.
///
/// # Errors
///
/// [`EditError::InvalidRunText`] for illegal text content;
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name`; [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree, at any
/// depth; [`EditError::ShapeHasNoTextBody`] when the shape has no
/// `p:txBody` at all; [`EditError::ParagraphIndexOutOfRange`] when
/// `paragraph_index` is not a valid index into the shape's paragraphs;
/// [`EditError::RunIndexOutOfRange`] when `at_run_index` exceeds
/// `paragraph.runs.len()`.
pub fn insert_run_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    at_run_index: u32,
    text: String,
) -> Result<Vec<u8>, EditError> {
    if contains_illegal_xml_char(&text) {
        return Err(EditError::InvalidRunText {
            shape_id,
            paragraph_index,
            run_index: at_run_index,
        });
    }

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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let run_count = find_paragraph_mut(&mut lifted.tree, shape_id, paragraph_index)?
        .runs
        .len() as u32;
    if at_run_index > run_count {
        return Err(EditError::RunIndexOutOfRange {
            shape_id,
            paragraph_index,
            run_index: at_run_index,
        });
    }

    let run_bytes = synthesize_new_run_xml(&text);
    let op = RunOp::Insert {
        paragraph_index,
        at_run_index,
        run_bytes,
    };

    let new_part_bytes = emit_part_with_run_op(&tree, &lifted, shape_id, &op).ok_or_else(|| {
        EditError::Internal {
            detail: format!(
                "{part_name}: paragraph identity resolved during validation but not during re-emit"
            ),
        }
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

/// **Sibling-removal counterpart of [`set_run_text_and_reserialize`]** --
/// see this module's own doc comment for the fuller "first DELETE
/// primitive at the run level" framing. Reached through
/// [`crate::emit::RunOp::Delete`] and [`crate::emit::emit_part_with_run_op`],
/// the same deliberately-separate-from-[`EditKind`] path
/// [`insert_run_and_reserialize`] uses.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, validates `(shape_id, paragraph_index, run_index)`
/// resolves by reusing [`find_run_mut`]'s own existing walk UNCHANGED
/// (this function reads nothing from the returned `&mut Run` -- the
/// target run's own bytes are never needed, only its EXISTENCE, to fail
/// fast with the correct, already-established error before any bytes are
/// re-emitted), then re-emits the whole part via
/// [`crate::emit::emit_part_with_run_op`] -- the target run's own
/// `RawTypedChild` simply omitted from the rebuilt paragraph, every other
/// run and every other shape wrapped verbatim. Reassembles the whole
/// package exactly the same way every other entry point in this module
/// does ([`reassemble_with_edited_part`]).
///
/// Deleting a paragraph's own LAST remaining run is accepted, not
/// rejected -- see this module's own doc comment for the ECMA-376
/// `CT_TextParagraph` `(EG_TextRun)*` (`minOccurs="0"`) citation; the
/// resulting `<a:p>` (possibly bare, possibly still carrying its own
/// `a:pPr`/an unmodeled `a:endParaRPr`) is schema-valid output, not a
/// degenerate case this function guards against.
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name`; [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree, at any
/// depth; [`EditError::ShapeHasNoTextBody`] when the shape has no
/// `p:txBody` at all; [`EditError::ParagraphIndexOutOfRange`]/
/// [`EditError::RunIndexOutOfRange`] for an out-of-range paragraph/run
/// index -- all four unchanged in meaning from [`find_run_mut`]'s own
/// existing catalog.
pub fn delete_run_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
) -> Result<Vec<u8>, EditError> {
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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    find_run_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?;

    let op = RunOp::Delete {
        paragraph_index,
        run_index,
    };

    let new_part_bytes = emit_part_with_run_op(&tree, &lifted, shape_id, &op).ok_or_else(|| {
        EditError::Internal {
            detail: format!(
                "{part_name}: run identity resolved during validation but not during re-emit"
            ),
        }
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

// -------------------------------------------------------- delete-shape path

/// **Shape-lifecycle primitive** — see this module's own doc comment for
/// how this fits alongside [`duplicate_shape_and_reserialize`] and the
/// rest of this module's own entry points.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same [`read_inventory`]/[`read_member_bytes`]/
/// [`RawTree::parse`]/[`lift_part`] pipeline shape every other entry
/// point in this module already uses), confirms `shape_id` resolves
/// somewhere in the part's shape tree — `p:spTree` directly, or nested
/// inside a `p:grpSp` at any depth — via
/// [`crate::emit::shape_or_subtree_contains`] (the exact same containment
/// predicate [`crate::emit::emit_part_with_deleted_shape`] itself uses to
/// decide where to recurse, so the locate step and the splice can never
/// disagree about what "found" means), then re-emits the whole part with
/// that one node OMITTED from its parent's children
/// ([`crate::emit::emit_part_with_deleted_shape`] — every sibling, and
/// every ancestor not on the path to the target, reproduced byte-for-byte
/// from the original), and reassembles the whole package
/// ([`reassemble_with_edited_part`] — identical reassembly discipline to
/// every other entry point in this module).
///
/// Unlike every MUTATE-in-place entry point above this one, this function
/// never mutates [`crate::tree::LiftedPart`] in memory at all — there is
/// no field to change, only a node to leave out — so `lifted` stays an
/// immutable binding here.
///
/// # Scope, precisely (v1 boundaries — stated plainly, matching every
/// other module in this crate's own "narrower than the full addressable
/// surface" posture)
///
/// - **Every [`crate::tree::ShapeNode`] variant is a valid target**:
///   `p:sp`/`p:cxnSp`/`p:pic`/`p:grpSp`/`p:graphicFrame` alike — unlike
///   every MUTATE-in-place entry point in this module (`p:sp`/`p:cxnSp`
///   only), deletion needs no typed field to reach inside the target at
///   all, so every kind this crate's own model can name at all is
///   deletable.
/// - **Any nesting depth inside zero or more `p:grpSp` ancestors** — the
///   same reach [`find_shape_mut`]'s own doc comment already establishes
///   for the mutate-in-place paths, extended here to every `ShapeNode`
///   variant (not just `Shape`/`Connector`).
/// - **An emptied ancestor group is left in place, never itself
///   removed.** When the target is the ONLY child of an otherwise-now-
///   empty `p:grpSp`, the result is that (now childless) group, still
///   present in the tree — this function never recursively deletes an
///   ancestor group merely because deleting its one child left it with
///   none. A caller wanting that cleanup applies a second, separate
///   `delete_shape_and_reserialize` call against the now-empty group's
///   own id.
/// - **No "cascading reference" cleanup.** If some OTHER part's content
///   referenced this shape (e.g. an animation timing entry naming its
///   `cNvPr@id`, out of this crate's P0 typed subset entirely), this
///   function does not find or fix that reference — it only ever touches
///   `part_name`'s own `p:spTree`, the same single-part scope every other
///   entry point in this module already has.
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree under
/// this function's own (broader-than-usual) target-kind rules above —
/// see that variant's own doc comment. [`EditError::Internal`] only on a
/// detected mismatch between this function's own locate step and
/// [`crate::emit::emit_part_with_deleted_shape`]'s own independent
/// re-walk, never expected to fire in practice.
pub fn delete_shape_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Result<Vec<u8>, EditError> {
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

    let found = lifted
        .tree
        .shapes
        .iter()
        .any(|node| shape_or_subtree_contains(node, shape_id));
    if !found {
        return Err(EditError::ShapeNotFound { shape_id });
    }

    let new_part_bytes =
        emit_part_with_deleted_shape(&tree, &lifted, shape_id).ok_or_else(|| {
            EditError::Internal {
                detail: format!(
                    "{part_name}: shape identity resolved during locate but not during re-emit"
                ),
            }
        })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

// ------------------------------------------------------ duplicate-shape path

/// **Shape-lifecycle primitive**, paired with
/// [`delete_shape_and_reserialize`] — see this module's own doc comment.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline shape every other entry point in
/// this module already uses), locates `shape_id` among the part's own
/// TOP-LEVEL `p:sp`/`p:cxnSp` nodes ONLY (`lifted.tree.shapes`, no
/// descent into any `p:grpSp` at all — see "Scope, precisely" below),
/// mints a fresh `p:cNvPr@id` strictly greater than every `cNvPr@id`
/// already present anywhere in the part's shape tree
/// ([`mint_next_cnvpr_id`] — the same minting
/// [`add_shape_and_reserialize`] already established, reused as-is, at
/// any `p:grpSp` nesting depth, not just top-level), clones the target's
/// own complete byte span with only that minted id substituted in
/// ([`crate::emit::clone_shape_with_new_id`] — see that function's own
/// doc comment for why this is a direct source-span splice, not a walk
/// through this crate's own typed-child machinery), inserts the clone as
/// the target's own new NEXT SIBLING
/// ([`crate::emit::emit_part_with_duplicated_shape`]), and reassembles
/// the whole package ([`reassemble_with_edited_part`] — identical
/// reassembly discipline to every other entry point in this module).
///
/// Returns the newly-created shape's own [`ObjectId`]
/// (`ObjectId::derive_shape(part_name, minted_id)`) ALONGSIDE the new
/// package bytes — the same "caller has nothing to address until this
/// call returns" shape [`add_shape_and_reserialize`]'s own doc comment
/// already establishes for its own CREATE primitive; a follow-up
/// [`set_run_text_and_reserialize`]/[`set_shape_transform_and_reserialize`]/
/// [`set_run_style_and_reserialize`] call against the returned id reaches
/// the clone, never the original, exactly as composably as every other
/// primitive in this module already layers.
///
/// **The clone is byte-for-byte identical to the original except its own
/// `p:cNvPr@id`.** `p:cNvPr@name` is deliberately left UNTOUCHED (both
/// shapes share the same authored name after this call) — a considered,
/// not an overlooked, choice: `p:cNvPr@name` is not identity in this
/// crate's own model (`""` is a legal, already-supported value —
/// [`crate::tree::Shape::name`]'s own doc comment), so two shapes sharing
/// one name is not itself invalid; real PowerPoint's own duplicate/paste
/// naming convention was considered and deliberately NOT reverse-
/// engineered here, since this crate does not type arbitrary
/// `a:prstGeom@prst` kind-for-kind at all (unlike
/// [`add_shape_and_reserialize`]'s own [`default_shape_name`], which only
/// ever has to name one of the three shape kinds IT ITSELF chooses to
/// create) — fabricating a plausible-sounding but unverified default name
/// for an arbitrary EXISTING preset geometry this crate cannot even
/// inspect would be a worse guess than simply preserving what is already
/// there. A caller wanting a distinguishing name has no primitive for
/// that yet in this crate (the same honest "not yet built" posture
/// [`add_shape_and_reserialize`]'s own "Scope, precisely" section already
/// takes for shape-inside-a-group insertion).
///
/// # Scope, precisely (v1 boundaries — stated plainly, not silently
/// dropped, matching every other module in this crate's own "narrower
/// than the full addressable surface" posture)
///
/// - **`p:sp`/`p:cxnSp` only** — the same two kinds every MUTATE-in-place
///   entry point in this module targets; `p:pic`/`p:grpSp`/
///   `p:graphicFrame` are never a valid duplicate target, at any depth
///   (unlike [`delete_shape_and_reserialize`], which accepts all five).
/// - **TOP-LEVEL only, deliberately.** Explicitly does NOT attempt
///   duplicating a `p:grpSp`, or a `p:sp`/`p:cxnSp` nested inside one,
///   even though [`delete_shape_and_reserialize`] (and every
///   MUTATE-in-place entry point above it) already reaches any `p:grpSp`
///   nesting depth: a real, deliberate v1 narrowing, not an oversight —
///   cloning a group would mean recursively re-minting a fresh id for
///   every one of its own descendants too (each of THEIR ids must also
///   stay collision-safe), a materially bigger primitive than a
///   single-node byte-span clone; left for a later slice.
/// - **No fill/line/text is regenerated or reasoned about at all** — the
///   clone is a literal byte copy of the original's own `p:spPr`/
///   `p:txBody`/`p:style`/everything else, so whatever the original
///   authored (styled or not, text-bearing or not) the clone authors
///   identically. There is nothing to configure here the way
///   [`NewShapeSpec`] configures a freshly-synthesized shape's own
///   initial state — a clone's initial state IS the original's current
///   state, by construction.
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve to a TOP-LEVEL `p:sp`/`p:cxnSp` under this
/// function's own (narrower-than-usual) target-kind/depth rules above —
/// see that variant's own doc comment. [`EditError::Internal`] on a
/// detected mismatch between this function's own locate step and either
/// [`crate::emit::clone_shape_with_new_id`]'s or
/// [`crate::emit::emit_part_with_duplicated_shape`]'s own independent
/// re-walk, never expected to fire in practice.
pub fn duplicate_shape_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Result<(Vec<u8>, ObjectId), EditError> {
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

    // Top-level Shape/Connector only -- v1 scope (this function's own doc
    // comment). Any other kind, or a match nested inside a p:grpSp, is
    // not found here at all and falls through to ShapeNotFound below.
    let shape = lifted
        .tree
        .shapes
        .iter()
        .find_map(|node| match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => Some(s),
            _ => None,
        })
        .ok_or(EditError::ShapeNotFound { shape_id })?;

    let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);

    let new_shape_bytes =
        clone_shape_with_new_id(&tree, shape, minted_id).ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: shape {} resolved but its p:cNvPr could not be re-located to clone",
                shape_id.to_hex()
            ),
        })?;

    let new_part_bytes = emit_part_with_duplicated_shape(&tree, &lifted, shape_id, new_shape_bytes)
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: shape identity resolved during clone but not during re-emit"
            ),
        })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    Ok((final_bytes, ObjectId::derive_shape(part_name, minted_id)))
}

// ------------------------------------------------------- shape-fill edit path

/// Convert an already-[`parse_rgb_hex`]-validated (and normalized to
/// uppercase) string to its fixed, `Copy`-friendly ASCII byte form --
/// [`crate::emit::FillWrite`]/[`crate::emit::LnWrite`] carry `[u8; 6]`
/// rather than `String` specifically so [`crate::emit::EditKind`] can keep
/// its own established `Copy` derive, which [`crate::emit::emit_sp_tree`]/
/// [`crate::emit::emit_group`]'s own loop-based recursive descent already
/// depends on (`edit_kind: EditKind` is passed by value, potentially more
/// than once per loop, across sibling shapes).
///
/// # Panics
///
/// Never -- but only *correct* when `s.len() == 6` and every byte is an
/// ASCII hex digit ([`parse_rgb_hex`]'s own postcondition); every call
/// site in this module calls this only after that check already passed.
/// Not `unsafe` (this crate forbids it workspace-wide): a malformed `s`
/// degrades to a partially-zero-filled array rather than panicking
/// (REL-REQ-5), a defensive fallback for a case this module's own callers
/// never actually produce.
fn rgb_hex_bytes(s: &str) -> [u8; 6] {
    let mut out = [b'0'; 6];
    for (i, b) in s.bytes().take(6).enumerate() {
        out[i] = b;
    }
    out
}

/// One shape's fill-choice edit request for
/// [`set_shape_fill_and_reserialize`] -- the same plain two-variant shape
/// [`SlideBackgroundEdit`] already establishes one level up (`p:cSld/
/// p:bg` instead of `p:spPr`): there is no partial fill edit to combine
/// ("set the color AND clear the fill" is incoherent for a single ECMA
/// `EG_FillProperties` choice slot), so unlike [`RunStyleEdit`]/
/// [`ShapeTransformEdit`] there is no all-`None`/`is_empty` state and no
/// matching [`EditError`] variant for "nothing was requested" -- calling
/// this function at all is itself the requested change, the same posture
/// [`SlideBackgroundEdit`]'s own doc comment already states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeFillEdit {
    /// `p:spPr/a:solidFill/a:srgbClr@val` -- a flat RGB fill, ECMA
    /// `CT_SolidColorFillProperties` wrapping `CT_SRgbColor`. `rgb_hex`
    /// must be exactly six hex digits ([`parse_rgb_hex`] -- this
    /// primitive converges on the identical validation rule
    /// [`SlideBackgroundEdit::Solid`] already committed to, per that
    /// type's own doc comment); anything else fails the whole call with
    /// [`EditError::InvalidFillColor`], checked before `pptx_bytes` is
    /// even opened.
    Solid {
        /// Six-hex-digit RGB, case-insensitive on input (see
        /// [`parse_rgb_hex`]'s own doc comment for the exact accepted
        /// lexical space and its output normalization).
        rgb_hex: String,
    },
    /// `p:spPr/a:noFill` -- ECMA `CT_NoFillProperties`, an explicit,
    /// empty "paint nothing here" state. **Not** the same thing as
    /// leaving `p:spPr` with no fill child at all: this variant always
    /// WRITES an explicit `<a:noFill/>`, the same "an explicit override,
    /// not merely absence" distinction [`SlideBackgroundEdit::None`]'s
    /// own doc comment already draws for `p:bgPr`.
    None,
}

/// **First-slice proof-of-primitive** -- see this module's own doc
/// comment for the general "mutate a value, then re-save" posture every
/// entry point in this module shares. Targets `p:spPr`'s own DIRECT
/// fill-choice slot (ECMA-376 §20.1.2.2.35 `CT_ShapeProperties`'s
/// `EG_FillProperties` group) -- schema-positioned strictly after
/// `a:xfrm`/`a:prstGeom`/`a:custGeom` and strictly before `a:ln`
/// (verified directly against the schema's own fixed `xsd:sequence`, not
/// assumed): `xfrm?, (custGeom|prstGeom)?, EG_FillProperties?, ln?,
/// EG_EffectProperties?, scene3d?, sp3d?, extLst?`.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same [`read_inventory`]/[`read_member_bytes`]/
/// [`RawTree::parse`]/[`lift_part`] pipeline every other entry point in
/// this module already uses), then calls
/// [`crate::lift::scan_sp_pr_fill_and_ln`] against the target shape's own
/// `p:spPr` node purely to REJECT an already-recognized-as-unsupported
/// existing fill choice up front -- see that function's own doc comment
/// for why this is a throwaway, on-demand scan rather than a permanent
/// [`crate::tree::SpPr`] field the way `a:xfrm` is: typing the fill choice
/// permanently would silently blind `xenon_core::theme`'s own already-
/// shipped direct-fill resolver, which independently scans `p:spPr`'s own
/// bag for it, to every shape's own real, already-authored fill --
/// discovered by this crate's own real-file render verification, not a
/// compiler error. `write` (the new value) then re-emits via
/// [`crate::emit::emit_edited_part`] with [`crate::emit::EditKind::ShapeFill`]
/// -- see [`crate::emit::emit_sp_pr_fill`]'s own doc comment for the exact
/// splice mechanics (which independently re-runs the identical scan to
/// decide placement -- safe, since both calls see the same immutable
/// `tree`), including its own honestly-stated "unmodeled content
/// schema-following the fill slot" limitation.
///
/// **Deliberate difference from [`set_run_style_and_reserialize`]'s own
/// "mutate the model, then let emit read the mutated value back" posture**
/// ([`crate::tree::RunProps::set_solid_fill_rgb`], read back by
/// [`crate::emit::emit_run_props`] via `props.color`): this function never
/// mutates the lifted model at all -- there is no model-level fill setter
/// to call in the first place, precisely because the fill choice is never
/// lifted as a permanent, mutable field (this function's own paragraph
/// above). `write` is threaded straight from this function's own
/// already-validated `fill` parameter, through
/// [`crate::emit::EditKind::ShapeFill`], down to
/// [`crate::emit::emit_sp_pr_fill`].
///
/// # Errors
///
/// [`EditError::InvalidFillColor`] when `fill` is [`ShapeFillEdit::Solid`]
/// with an `rgb_hex` that is not exactly six hex digits, checked *before*
/// `pptx_bytes` is even opened -- the same earliest-possible "reject
/// before writing anything" point [`set_slide_background_and_reserialize`]'s
/// own doc comment already establishes. [`EditError::PartNotFound`]/
/// [`EditError::PartNotShapeBearing`]/[`EditError::ShapeNotFound`]/
/// [`EditError::ShapeHasNoSpPr`] for the usual identity-resolution
/// failures (unchanged meaning from every other entry point in this
/// module -- [`EditError::ShapeHasNoSpPr`]'s own doc comment: this
/// function never synthesizes `p:spPr` itself from nothing).
/// [`EditError::UnsupportedExistingFill`] when the target shape's
/// `p:spPr` already carries a fill choice this primitive does not
/// recognize in v1 (`a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`) --
/// rejected rather than silently overwritten (REL-REQ-5).
pub fn set_shape_fill_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    fill: ShapeFillEdit,
) -> Result<Vec<u8>, EditError> {
    let write = match &fill {
        ShapeFillEdit::Solid { rgb_hex } => match parse_rgb_hex(rgb_hex) {
            Some(normalized) => FillWrite::Solid(rgb_hex_bytes(&normalized)),
            None => {
                return Err(EditError::InvalidFillColor {
                    shape_id,
                    rgb_hex: rgb_hex.clone(),
                });
            }
        },
        ShapeFillEdit::None => FillWrite::NoFill,
    };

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

    {
        let shape = find_shape(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        // Read-only, on-demand scan (crate::lift::scan_sp_pr_fill_and_ln's
        // own doc comment: p:spPr's typed/bag split stays exactly what it
        // always was -- this is purely for THIS call's own reject-check,
        // never mutates or caches anything). emit_edited_part's own
        // EditKind::ShapeFill handler independently re-runs this same
        // scan against this same tree to decide placement -- see that
        // function's own doc comment for why calling it twice is safe
        // (deterministic over the same immutable tree) and deliberate
        // (keeps EditKind free of a threaded scan result).
        let (existing_fill, _existing_ln) =
            crate::lift::scan_sp_pr_fill_and_ln(&tree, sp_pr.at.node);
        if let Some(existing) = existing_fill {
            match existing.kind {
                FillChoiceKind::NoFill | FillChoiceKind::Solid => {}
                other => {
                    return Err(EditError::UnsupportedExistingFill {
                        shape_id,
                        kind: other,
                    });
                }
            }
        }
    };

    let new_part_bytes = emit_edited_part(&tree, &lifted, shape_id, EditKind::ShapeFill { write })
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: shape identity resolved during lookup but not during re-emit"
            ),
        })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}

// ------------------------------------------------------- shape-line edit path

/// One shape's line (`a:ln`) edit request for
/// [`set_shape_line_and_reserialize`] -- unlike [`ShapeFillEdit`]/
/// [`SlideBackgroundEdit`], a plain all-`Option` struct in the same
/// "any subset, all combinable in one call" shape [`RunStyleEdit`]/
/// [`ShapeTransformEdit`] already establish: `width_emu` and `rgb_hex`
/// are two genuinely independent `CT_LineProperties` concerns (an
/// attribute and a nested child -- [`crate::emit::LnWrite`]'s own doc
/// comment), so "set the width alone", "set the color alone", or both
/// together in one call/one re-save are all real, useful shapes this
/// primitive supports -- not the single indivisible choice
/// [`ShapeFillEdit`]'s own two variants represent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShapeLineEdit {
    /// New solid RGB line color (`a:ln/a:solidFill/a:srgbClr@val`),
    /// case-insensitive six-hex-digit input ([`parse_rgb_hex`] -- the
    /// identical validation rule [`ShapeFillEdit::Solid`]/
    /// [`SlideBackgroundEdit::Solid`] already commit to); `None` leaves
    /// the line's own fill child untouched. `Some` with an invalid hex
    /// fails the whole call with [`EditError::InvalidLineColor`].
    pub rgb_hex: Option<String>,
    /// New `a:ln@w` (line width, EMU; ECMA `ST_LineWidth`); `None` leaves
    /// `@w` untouched. `Some(w)` with `w < 0` fails the whole call with
    /// [`EditError::InvalidLineWidth`] -- see that variant's own doc
    /// comment for why no narrower upper bound is enforced.
    pub width_emu: Option<i64>,
}

impl ShapeLineEdit {
    /// True when both fields are `None` -- no actual change requested.
    fn is_empty(&self) -> bool {
        self.rgb_hex.is_none() && self.width_emu.is_none()
    }
}

/// **First-slice proof-of-primitive** -- see this module's own doc
/// comment for the general "mutate a value, then re-save" posture every
/// entry point in this module shares. Targets `p:spPr/a:ln` (ECMA-376
/// §20.1.2.2.24 `CT_LineProperties`) -- schema-positioned as
/// `p:spPr`'s own next sequence slot immediately after the fill choice
/// (`EG_FillProperties?, ln?, EG_EffectProperties?, …` -- see
/// [`set_shape_fill_and_reserialize`]'s own doc comment for the fuller
/// sequence this is a part of).
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, then calls [`crate::lift::scan_sp_pr_fill_and_ln`]
/// against the target shape's own `p:spPr` node -- purely, when `rgb_hex`
/// is `Some`, to REJECT an already-recognized-as-unsupported existing
/// nested fill choice up front (see
/// [`set_shape_fill_and_reserialize`]'s own doc comment for why this is a
/// throwaway, on-demand scan, never a permanent model field, one schema
/// level up). "Up to 2 levels of fresh-vs-replace nesting" (this
/// primitive's own defining shape) -- whether `a:ln` itself is pre-
/// existing or freshly inserted, and, independently, whether ITS OWN
/// nested fill child is -- is instead resolved entirely inside
/// [`crate::emit::emit_sp_pr_ln`]/[`crate::emit::emit_ln`]
/// ([`crate::emit::LnFillEdit`]'s own doc comment), which re-run the
/// identical scan against the same immutable `tree` to decide it (safe,
/// deterministic); re-emits via [`crate::emit::emit_edited_part`] with
/// [`crate::emit::EditKind::ShapeLine`] -- see those two functions' own
/// doc comments for the exact splice mechanics.
///
/// A pre-existing `a:ln` whose own nested fill choice is
/// `a:noFill`/`a:solidFill` is freely replaced by a `Some(rgb_hex)` edit
/// (this crate's other recognized/replaceable pair, the same two
/// [`set_shape_fill_and_reserialize`] itself recognizes at the level
/// above -- `a:noFill` is not treated as "unsupported" here: turning an
/// explicit "no line color" back into a solid one is exactly the kind of
/// edit this primitive exists to make). A pre-existing `a:ln` whose own
/// nested fill choice is anything else (`a:gradFill`/`a:pattFill`/
/// `a:grpFill` -- `a:blipFill` is not a legal `EG_LineFillProperties`
/// choice at all, ECMA `CT_LineProperties`'s own narrower five-way group)
/// is rejected with [`EditError::UnsupportedExistingLineFill`] rather
/// than silently overwritten, the identical REL-REQ-5 posture
/// [`set_shape_fill_and_reserialize`]'s own
/// [`EditError::UnsupportedExistingFill`] already establishes one schema
/// level up -- this check is only ever reached when `rgb_hex` is `Some`
/// (a width-only edit never inspects, and therefore never rejects on,
/// `a:ln`'s own existing fill child at all).
///
/// # Errors
///
/// [`EditError::NoLineChangeRequested`] when `line` has both fields
/// `None`, checked *before* `pptx_bytes` is even opened -- the same
/// earliest-possible "reject before writing anything" point
/// [`set_shape_transform_and_reserialize`]'s own
/// [`EditError::NoTransformChangeRequested`] check already establishes
/// (also first). [`EditError::InvalidLineColor`] when `rgb_hex` is `Some`
/// with an invalid hex value, checked next, still before `pptx_bytes` is
/// opened. [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`]/
/// [`EditError::ShapeNotFound`]/[`EditError::ShapeHasNoSpPr`] for the
/// usual identity-resolution failures (unchanged meaning from every other
/// entry point in this module). [`EditError::InvalidLineWidth`] when
/// `width_emu` is `Some(w)` with `w < 0`, checked after the target shape
/// is found (matching [`EditError::InvalidExtent`]'s own established
/// positioning). [`EditError::UnsupportedExistingLineFill`] per this
/// function's own doc comment above.
pub fn set_shape_line_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    line: ShapeLineEdit,
) -> Result<Vec<u8>, EditError> {
    if line.is_empty() {
        return Err(EditError::NoLineChangeRequested { shape_id });
    }
    let rgb_hex_bytes_opt = match &line.rgb_hex {
        Some(rgb_hex) => match parse_rgb_hex(rgb_hex) {
            Some(normalized) => Some(rgb_hex_bytes(&normalized)),
            None => {
                return Err(EditError::InvalidLineColor {
                    shape_id,
                    rgb_hex: rgb_hex.clone(),
                });
            }
        },
        None => None,
    };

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

    {
        let shape = find_shape(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        // Read-only, on-demand scan -- see set_shape_fill_and_reserialize's
        // own identical comment for why calling this here AND again inside
        // emit_edited_part's own EditKind::ShapeLine handler is safe and
        // deliberate (crate::lift::scan_sp_pr_fill_and_ln's own doc
        // comment has the full story). Only reached when rgb_hex is
        // actually being set -- a width-only edit never inspects, and
        // therefore never rejects on, a:ln's own existing fill child at
        // all (this function's own doc comment states this explicitly).
        if rgb_hex_bytes_opt.is_some() {
            let (_, existing_ln) = crate::lift::scan_sp_pr_fill_and_ln(&tree, sp_pr.at.node);
            if let Some(existing_fill) = existing_ln.and_then(|ln| ln.fill) {
                match existing_fill.kind {
                    FillChoiceKind::NoFill | FillChoiceKind::Solid => {}
                    other => {
                        return Err(EditError::UnsupportedExistingLineFill {
                            shape_id,
                            kind: other,
                        });
                    }
                }
            }
        }
    };

    if let Some(w) = line.width_emu {
        if w < 0 {
            return Err(EditError::InvalidLineWidth {
                shape_id,
                width_emu: w,
            });
        }
    }

    let write = LnWrite {
        w_emu: line.width_emu,
        rgb_hex: rgb_hex_bytes_opt,
    };
    let w_touched = line.width_emu.is_some();

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        EditKind::ShapeLine { write, w_touched },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during lookup but not during re-emit"
        ),
    })?;

    reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )
}
