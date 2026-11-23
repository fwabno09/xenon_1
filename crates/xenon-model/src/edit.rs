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
//! TOP-LEVEL `p:sp`/`p:cxnSp`/`p:pic`/`p:graphicFrame` only, as of the
//! slice that closed out `p:graphicFrame` alongside the three kinds
//! landed earlier — `p:grpSp` alone remains open — see that function's
//! own "Scope, precisely" section for why cloning a `p:grpSp` (which
//! would mean recursively re-minting a fresh id for every one of its own
//! descendants too) is a deliberately separate, later concern, not an
//! oversight. Clones the target's own complete byte span verbatim except
//! its own freshly-minted `p:cNvPr@id` (one of
//! [`crate::emit::clone_shape_with_new_id`]/
//! [`crate::emit::clone_picture_with_new_id`]/
//! [`crate::emit::clone_graphic_frame_with_new_id`], matching the
//! target's own kind — each a direct source-span splice, not a walk
//! through [`crate::emit`]'s own typed-child/anchor machinery, since
//! `p:cNvPr` is not itself a typed child at any level this crate's model
//! captures), inserts it as the target's own new next sibling, and
//! returns the newly-minted shape's own [`ObjectId`] alongside the new
//! package bytes — the same "caller has nothing to address until this
//! call returns" shape [`add_shape_and_reserialize`]'s own doc comment
//! already establishes for its own CREATE primitive.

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
//!
//! [`add_slide_and_reserialize`] is architecturally different again, and
//! more so than any entry point above it: every one of them touches
//! exactly ONE existing part. This one touches FIVE at once — it creates
//! TWO brand-new package members (a fresh `ppt/slides/slideN.xml` and its
//! own `_rels/slideN.xml.rels`) and rewrites THREE existing ones
//! simultaneously (`ppt/presentation.xml`'s own `p:sldIdLst`,
//! `ppt/_rels/presentation.xml.rels`, and `[Content_Types].xml`) — the
//! first primitive in this crate to WRITE a relationships part or a
//! content-types part at all (`crate::rels::append_relationship`/
//! `crate::content_types::append_override`, each that module's own first
//! write path; every function there above it only ever reads an
//! already-parsed map/graph). None of the three rewritten parts goes
//! through [`lift_part`]/[`crate::emit`]'s `LiftedPart`/typed-child/
//! `UnknownBag` machinery at all — `p:presentation`/`Relationships`/
//! `Types` are not shape-bearing parts that machinery understands, and a
//! plain "append one new child element at the end" edit needs no
//! anchor-projection merge in the first place — instead each is a direct,
//! self-contained splice over its own freshly-parsed [`RawTree`] (this
//! module's own [`append_last_child`]/[`root_ns_prefix`]/[`max_sldid`]/
//! [`find_child_by_local_name`], plus [`crate::rels::append_relationship`]/
//! [`crate::content_types::append_override`] for the two dedicated write
//! modules), and [`reassemble_with_new_slide`] — the multi-part sibling of
//! [`reassemble_with_edited_part`]'s own single-part contract — is what
//! finally reassembles all five into one package: three rewritten parts
//! freshly compressed, the two brand-new parts appended after every
//! original member in document order (matching
//! `xenon_opc::writer`'s own pinned "original slots, then any new parts in
//! document order" member-order rule), every other existing part
//! raw-copied at the ZIP-member level, byte for byte, completely
//! untouched.
//!
//! Takes no parameters beyond `pptx_bytes` in v1 — three real decisions
//! are fixed rather than caller-chosen, each a stated, deliberate
//! boundary, not an oversight: the new slide always reuses SLIDE 1's own
//! `slideLayout` relationship verbatim ([`EditError::Slide1HasNoLayoutRelationship`]
//! if slide 1 itself somehow has none); the new `p:sldId` is always
//! APPENDED at the end of `p:sldIdLst` (never inserted at a caller-chosen
//! position); the new slide's own content is always the bootstrap-empty
//! shape [`NEW_SLIDE_BOOTSTRAP_XML`]'s own doc comment describes (no
//! initial shapes/text — a caller wanting content calls
//! [`add_shape_and_reserialize`]/[`insert_paragraph_and_reserialize`]
//! against the returned part name afterward, the same "layer an existing
//! primitive on top" composability this module's own doc comment already
//! promises throughout). Returns the new slide's own part name (e.g.
//! `"/ppt/slides/slide4.xml"`) alongside the new package bytes — the same
//! "caller has nothing to address until this call returns" shape
//! [`add_shape_and_reserialize`]'s own doc comment already establishes for
//! its own CREATE primitive, one level up (a whole slide instead of one
//! shape).
//!
//! [`set_paragraph_bullet_and_reserialize`] targets `a:pPr`'s own
//! bullet-choice-group slot (`a:buNone`/`a:buChar`/`a:buAutoNum`, ECMA
//! `EG_TextBullet`) — the same `(shape_id, paragraph_index)` identity
//! [`set_paragraph_alignment_and_reserialize`] uses one primitive above,
//! but a CHILD ELEMENT choice group rather than a single attribute, so it
//! additionally needs that primitive's own "fresh-insert `a:pPr` vs.
//! rebuild an existing one" split PLUS a choice-group replacement within
//! it (only one of `a:buNone`/`a:buChar`/`a:buAutoNum`/`a:buBlip` may be
//! present at a time). Read-only against the lifted model, like
//! [`set_paragraph_alignment_and_reserialize`] (no setter mutates
//! [`crate::tree::Paragraph`]/[`crate::tree::ParaProps`] here either) —
//! routed through its own small [`crate::emit::ParagraphBulletOp`] and
//! parallel descent rather than one more [`crate::emit::EditKind`]
//! variant, since its own `bullet_bytes` payload is a fresh, non-`Copy`
//! byte buffer (see that type's own doc comment for the fuller reasoning,
//! the same [`crate::emit::ParagraphOp`]/[`crate::emit::RunOp`] precedent
//! this module's own doc comment already establishes twice above). Shares
//! [`set_paragraph_alignment_and_reserialize`]'s own
//! `a:pPr`-may-exist-but-be-unparseable guard
//! ([`EditError::ParagraphBulletHasUnparseableProperties`]), reached
//! unconditionally here (unlike that primitive's `align: None` exemption)
//! since every [`ParagraphBulletEdit`] variant writes something into
//! `a:pPr`.

use xenon_opc::container::{
    read_inventory, read_member_bytes, read_member_raw_bytes, ContainerError, OpcLimits,
};
use xenon_opc::writer::{compress_member, write_zip, RawMember, WriteError};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree, XmlError};

use crate::content_types;
use crate::emit::{
    clone_picture_with_new_id, clone_run_with_text, clone_shape_with_new_id, emit_edited_part,
    emit_part_with_appended_shape, emit_part_with_bg, emit_part_with_deleted_shape,
    emit_part_with_duplicated_shape, emit_part_with_new_group, emit_part_with_paragraph_op,
    emit_part_with_reordered_shape, emit_part_with_replaced_top_level_shape,
    emit_part_with_run_op, emit_part_with_ungrouped_group, emit_shape_with_replaced_txbody,
    shape_or_subtree_contains, synthesize_bg_pr_xml, synthesize_new_paragraph_xml,
    synthesize_new_connector_xml, synthesize_new_picture_xml, synthesize_new_run_xml,
    synthesize_new_shape_xml,
    synthesize_new_title_placeholder_xml,
    synthesize_new_txbody_xml, ColorEdit, EditKind, FillWrite, LnWrite, ParagraphOp, RunOp,
    ShadowWrite, TextEdit, XfrmAttrsEdit, XfrmChildEdit, XfrmEdit,
};
use crate::lift::{lift_part, LiftError, NS_PML, NS_REL};
use crate::object_id::ObjectId;
use crate::rels;
use crate::tree::{
    AlignKind, FillChoiceKind, Paragraph, Picture, PointEmu, Run, RunProps, Shape, ShapeNode,
    ShapeTree, SizeEmu, Xfrm,
};
use crate::tree::SrcRect;
// Own cluster, own line -- same "avoid editing an existing, actively
// shared import list mid-line" posture the bullet/hyperlink/ChangeSet
// clusters below already state for themselves. [`GraphicFrame`] and
// [`clone_graphic_frame_with_new_id`] are
// [`duplicate_shape_and_reserialize`]'s own new `p:graphicFrame` arm,
// this slice's own addition.
use crate::emit::clone_graphic_frame_with_new_id;
// Own cluster, own line, same posture as the others: the `a:pPr` attribute
// edit `set_paragraph_props_and_reserialize_recording` takes.
pub use crate::emit::{AlignEdit, BodyPropsEdit, ChildEdit, ParaPropsEdit};
// Own cluster, own line: the gradient write surface `ShapeGradientEdit`
// converges onto. Re-exported because a caller composing a gradient needs
// to name these, and `crate::emit` is not the door they come in through.
pub use crate::emit::{GradientKindWrite, GradientStopWrite, GradientWrite};
// `a:ln`'s own style vocabularies. Write-only -- none of them is lifted
// (see `crate::tree::LnProps`), which is why they live in `crate::emit`
// beside `LnWrite` and are only re-exported here, the same way the two
// lines above re-export the gradient ones.
pub use crate::emit::{DashKind, LineCapKind, LineEndKind, LineEndSize, LineEndWrite, LineJoinKind};
// The adjustment-guide and identity writes, same posture.
pub use crate::emit::{AdjustWrite, IdentityWrite};
// The effect slot's own two signals.
pub use crate::emit::{ShadowEdit, SoftEdgeEdit};
use crate::tree::GraphicFrame;
// Own line, same posture as the cluster above: [`SpPr`] is
// [`find_transform_container_mut`]'s own return type, this slice's addition
// (a group's `p:grpSpPr` and a shape's `p:spPr` are both `Option<SpPr>`).
use crate::tree::SpPr;
// Own cluster, own line, same posture as the two above: the closed
// vocabularies [`RunStyleEdit::strike`] and [`RunStyleEdit::caps`] carry.
use crate::tree::{CapsKind, StrikeKind};
// The full underline vocabulary `RunStyleEdit::underline_kind` reaches.
use crate::tree::UnderlineKind;
// Separate use block (own cluster, own line) rather than folded into the
// block above -- avoids editing an existing, actively shared import list
// mid-line while several other clusters extend this same file concurrently.
use crate::emit::{
    emit_part_with_paragraph_bullet_op, render_bullet_xml, BulletWrite, ParagraphBulletOp,
};
// Same posture as the bullet cluster's own separate block immediately
// above: hyperlink cluster's own single new import, own line.
use crate::emit::HlinkEdit;
use xenon_opc::container::{MemberEntry, PartInventory};
// Same posture again (own cluster, own line): the IO-REQ-22
// ChangeSet-recording cluster's own single new import. See this module's
// own "ChangeSet recording (IO-REQ-22)" section below for what uses it.
use xenon_opc::changeset::{ChangeSet, ChangeSetError};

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
    PartNotFound {
        name: String,
    },
    /// The named part exists but has no `p:cSld/p:spTree` spine (not a
    /// shape-bearing part), or [`lift_part`] otherwise returned `None`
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
    /// ([`set_run_style_and_reserialize`]/[`set_run_color_and_reserialize`]/
    /// [`set_run_text_and_reserialize`]/[`set_shape_transform_and_reserialize`]):
    /// no `p:sp`/`p:cxnSp` anywhere in this part's `p:spTree` — top-level
    /// or nested inside any depth of `p:grpSp` — has this derived id
    /// (includes: it exists but is a `p:pic`/`p:grpSp`/`p:graphicFrame`,
    /// none of which are ever a valid MUTATE target, at any depth — see
    /// the module doc comment). [`delete_shape_and_reserialize`]/
    /// [`duplicate_shape_and_reserialize`] each state their own, different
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
    /// [`ParaPropsEdit::level`] was above ECMA's own 0-8 outline depth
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
    /// [`ShapeGradientEdit`] described a gradient this primitive will not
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
    /// [`set_shape_picture_fill_and_reserialize_recording`] are not
    /// something it will embed: empty, or past
    /// [`MAX_EMBEDDED_IMAGE_BYTES`].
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
    /// [`delete_slide_and_reserialize_recording`] was asked to remove the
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
    /// [`set_body_props_and_reserialize_recording`]'s target shape has a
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
    ShapeHasNoBodyProps { shape_id: ObjectId },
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
    /// [`set_shape_alpha_and_reserialize_recording`] was asked for a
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
    NotAPicture { shape_id: ObjectId },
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
    PictureIsTiled { shape_id: ObjectId },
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
    /// [`ShapeTransformEdit`] passed to
    /// [`set_shape_transform_and_reserialize`] had every field `None` — no
    /// actual change requested. Same REL-REQ-5 "report a real, named
    /// condition, not a silent no-op `Ok`" posture
    /// [`EditError::NoStyleChangeRequested`]'s own doc comment already
    /// gives for the run-style entry point.
    NoTransformChangeRequested {
        shape_id: ObjectId,
    },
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
    InvalidShapeExtent {
        cx: i64,
        cy: i64,
    },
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
    InvalidParagraphText {
        shape_id: ObjectId,
        at_index: u32,
    },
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
    ParagraphInsertIndexOutOfRange {
        shape_id: ObjectId,
        at_index: u32,
    },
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
    CannotDeleteLastParagraph {
        shape_id: ObjectId,
    },
    /// [`split_run_and_reserialize_recording`] found the run but cannot
    /// split it there: it is a line break or a field, or the split point
    /// is not strictly inside its text.
    RunNotSplittable {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        reason: &'static str,
    },
    /// [`copy_shape_to_part_and_reserialize_recording`] found the shape but
    /// cannot carry it to another slide: it is a picture or a frame, it
    /// refers to a relationship of its own slide, or it uses a namespace
    /// prefix the destination does not declare the same way. `reason` is
    /// the sentence for the person who asked.
    ShapeNotCopyable {
        shape_id: ObjectId,
        reason: &'static str,
    },
    /// [`group_shapes_and_reserialize`]'s own `shape_ids` had fewer than 2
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
    /// [`group_shapes_and_reserialize`]'s own `shape_ids` contained the
    /// same [`ObjectId`] more than once — an ambiguous request (would this
    /// shape appear once or twice inside the new group's own children?)
    /// rejected outright rather than silently deduplicated, the same
    /// "reject a nonsensical value cleanly" REL-REQ-5 posture every other
    /// validation in this module already takes.
    DuplicateGroupTarget {
        shape_id: ObjectId,
    },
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
    GroupTargetNotFound {
        shape_id: ObjectId,
    },
    /// One of [`group_shapes_and_reserialize`]'s own `shape_ids` resolves
    /// to a real [`crate::tree::ShapeNode`] somewhere in the named part's
    /// shape tree, but not as a direct child of `p:spTree` — it is nested
    /// inside some (possibly deeply nested) `p:grpSp` already. v1 scope,
    /// stated plainly (module doc comment): grouping an already-nested
    /// shape into a SECOND, different group is out of scope for this
    /// slice — [`ungroup_shapes_and_reserialize`] the shape's own current
    /// containing group first if this is truly what is wanted.
    GroupTargetNotTopLevel {
        shape_id: ObjectId,
    },
    /// One of [`group_shapes_and_reserialize`]'s own `shape_ids` has no
    /// `a:xfrm` of its own — typically a placeholder that inherits its
    /// position from its layout.
    ///
    /// **Refused because accepting it did two wrong things at once**, both
    /// found by composing ops rather than by reading this function:
    ///
    /// 1. **It wrote a fabricated coordinate into the document.** The
    ///    group's box is the union of its members' boxes, and
    ///    [`node_off_ext`] answers `(0, 0)` with zero extent for a node with
    ///    no transform. That point is not where the member is; it is where
    ///    a missing value defaults to. A group containing a title placeholder
    ///    therefore got an `a:off`/`a:chOff` stretched to the slide's
    ///    top-left corner, written as though it were measured.
    /// 2. **It made a group nothing could dissolve.**
    ///    [`ungroup_shapes_and_reserialize`] must remap every child's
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
    UngroupTargetNotFound {
        group_id: ObjectId,
    },
    /// [`ungroup_shapes_and_reserialize`]'s own `group_id` resolves to a
    /// real `p:grpSp` somewhere in the named part's shape tree, but not as
    /// a direct child of `p:spTree` — it is nested inside some other
    /// `p:grpSp` already. v1 scope, stated plainly (module doc comment,
    /// this crate's own task description's own "reject nested, name it"):
    /// a nested group cannot be dissolved directly by this slice —
    /// [`ungroup_shapes_and_reserialize`] the OUTER group first, then this
    /// one, if a full flatten is truly what is wanted.
    UngroupTargetNotTopLevel {
        group_id: ObjectId,
    },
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
    UngroupGroupHasNoXfrm {
        group_id: ObjectId,
    },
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
    UngroupUnsupportedGroupTransform {
        group_id: ObjectId,
    },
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
    UngroupUnsupportedChildScale {
        group_id: ObjectId,
    },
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
    InvalidBackgroundHex {
        rgb_hex: String,
    },
    /// [`ShapeFillEdit::Solid`]'s own `rgb_hex` failed [`parse_rgb_hex`]'s
    /// six-hex-digit lexical space (ECMA `ST_HexColorRGB`) -- the
    /// shape-fill counterpart of [`EditError::InvalidBackgroundHex`],
    /// checked *before* `pptx_bytes` is even opened, same posture.
    InvalidFillColor {
        shape_id: ObjectId,
        rgb_hex: String,
    },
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
    NoLineChangeRequested {
        shape_id: ObjectId,
    },
    /// [`ShapeLineEdit::rgb_hex`] failed [`parse_rgb_hex`] -- the
    /// line-level counterpart of [`EditError::InvalidFillColor`].
    InvalidLineColor {
        shape_id: ObjectId,
        rgb_hex: String,
    },
    /// [`ShapeLineEdit::width_emu`] was `Some(w)` with `w < 0` --
    /// `a:ln@w` is ECMA `ST_LineWidth` (an alias of the 32-bit
    /// `ST_Coordinate32`), matching [`EditError::InvalidExtent`]'s own
    /// established "reject negative only, no narrower upper bound"
    /// precedent -- see that variant's own doc comment for the full
    /// reasoning, which applies here unchanged.
    InvalidLineWidth {
        shape_id: ObjectId,
        width_emu: i64,
    },
    /// [`set_shape_line_and_reserialize`]'s target shape already has an
    /// `a:ln` whose own nested fill choice is not `a:noFill`/
    /// `a:solidFill` -- the line-level counterpart of
    /// [`EditError::UnsupportedExistingFill`], one schema level deeper.
    UnsupportedExistingLineFill {
        shape_id: ObjectId,
        kind: FillChoiceKind,
    },
    /// [`ShapeShadowEdit::rgb_hex`] failed [`parse_rgb_hex`] -- the
    /// shadow-color counterpart of [`EditError::InvalidFillColor`]/
    /// [`EditError::InvalidLineColor`].
    InvalidShadowColor {
        shape_id: ObjectId,
        rgb_hex: String,
    },
    /// [`ShapeShadowEdit::alpha_pct1000`] was `> 100_000` -- ECMA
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
    /// [`ShapeShadowEdit::blur_emu`] was negative -- `a:outerShdw@blurRad`
    /// is ECMA `ST_PositiveCoordinate`, matching
    /// [`EditError::InvalidExtent`]/[`EditError::InvalidLineWidth`]'s own
    /// established "reject negative only, no narrower upper bound"
    /// precedent -- see [`EditError::InvalidLineWidth`]'s own doc comment
    /// for the full reasoning, which applies here unchanged.
    InvalidShadowBlur {
        shape_id: ObjectId,
        blur_emu: i64,
    },
    /// [`ShapeShadowEdit::dist_emu`] was negative -- `a:outerShdw@dist` is
    /// also ECMA `ST_PositiveCoordinate`; same reasoning as
    /// [`EditError::InvalidShadowBlur`], the other of `a:outerShdw`'s two
    /// coordinate attributes.
    InvalidShadowDistance {
        shape_id: ObjectId,
        dist_emu: i64,
    },
    /// [`ShapeShadowEdit::direction_60kdeg`] was `>= 21_600_000`
    /// (`360 * 60000`, [`FULL_CIRCLE_60K_LOCAL`]) -- `a:outerShdw@dir` is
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
    /// [`set_shape_shadow_and_reserialize`]'s target shape's `p:spPr`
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
    /// [`add_slide_and_reserialize`]'s own target `/ppt/presentation.xml`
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
    /// [`add_slide_and_reserialize`]'s own target `/ppt/presentation.xml`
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
    /// [`add_slide_and_reserialize`]'s own `/ppt/slides/_rels/slide1.xml.rels`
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
    /// [`add_slide_and_reserialize`]'s own freshly-minted part name (or its
    /// own `.rels` sibling) already names an existing package member --
    /// believed UNREACHABLE against any package this crate's own
    /// primitives could have produced (this primitive's own
    /// [`mint_next_slide_number`] always mints one past the highest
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
    /// [`set_paragraph_alignment_and_reserialize`]'s target paragraph has a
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
    /// guard (see [`set_paragraph_alignment_and_reserialize`]'s own doc
    /// comment).
    ParagraphHasUnparseableProperties {
        shape_id: ObjectId,
        paragraph_index: u32,
    },
    /// `text` passed to [`add_title_and_reserialize`] contains an XML 1.0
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
    /// [`add_title_and_reserialize`]'s target slide's own `slideLayout`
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
    /// [`add_title_and_reserialize`]'s target slide's own layout WAS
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
    /// identity [`locate_run_props_mut`]/`set_shape_transform_and_reserialize`'s
    /// own shape lookup just successfully mutated — a detected internal
    /// inconsistency between the two path-walks, never expected to fire;
    /// reported rather than panicked (REL-REQ-5).
    /// [`ParagraphBulletEdit::Char`] passed to
    /// [`set_paragraph_bullet_and_reserialize`] contains a character XML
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
    /// [`ParagraphBulletEdit::AutoNum`]'s own `scheme` is not one of ECMA
    /// `ST_TextAutonumberScheme`'s 41 named values (`a:buAutoNum@type`'s
    /// own closed vocabulary -- see [`AUTONUM_SCHEMES`]'s own doc comment
    /// for where that list is transcribed and cross-checked) -- rejected
    /// outright rather than written verbatim (REL-REQ-5: this attribute's
    /// own ECMA type is a closed enumeration, not an open lexical space
    /// like [`parse_rgb_hex`]'s six-hex-digit pattern, so anything outside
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
    /// [`set_paragraph_bullet_and_reserialize`]'s target paragraph has a
    /// real `a:pPr` element in the source XML, but [`crate::lift::lift_part`]'s
    /// own attribute trial failed on it -- [`crate::tree::Paragraph::props`]
    /// reads `None` in this case too, the SAME value a genuinely
    /// `a:pPr`-less paragraph produces, so this primitive re-checks the raw
    /// XML directly ([`crate::lift::paragraph_has_ppr_element`]) before
    /// ever treating `None` as "safe to fresh-insert into" -- the identical
    /// ambiguity, identical guard, and identical citation
    /// [`EditError::ParagraphHasUnparseableProperties`]'s own doc comment
    /// already gives for [`set_paragraph_alignment_and_reserialize`]'s own
    /// analogous case one primitive over; kept as this primitive's own
    /// separate variant rather than reusing that one directly -- matching
    /// this catalog's own established "one variant per call site" posture
    /// even for a structurally identical check (e.g.
    /// [`EditError::InvalidRunText`]/[`EditError::InvalidParagraphText`]/
    /// [`EditError::InvalidShapeText`], three separate variants for the
    /// same [`contains_illegal_xml_char`] guard at three call sites).
    /// Unlike that align-path guard, this one fires UNCONDITIONALLY
    /// whenever it applies -- [`ParagraphBulletEdit`] has no "leave `a:pPr`
    /// alone" variant the way `align: None` is for that primitive; every
    /// one of this primitive's three variants writes something into
    /// `a:pPr`, so there is no edit shape here that stays safe merely by
    /// leaving a preserved-verbatim, unparseable `a:pPr` untouched.
    ParagraphBulletHasUnparseableProperties {
        shape_id: ObjectId,
        paragraph_index: u32,
    },
    /// [`set_run_hyperlink_and_reserialize`]'s own `url` was `Some(u)` with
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
    /// [`set_run_hyperlink_and_reserialize`]'s own `url` was `None` but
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
    /// [`set_run_color_and_reserialize`]'s own repeated-color call already
    /// takes).
    NoHyperlinkChangeRequested {
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
    },
    /// [`set_run_hyperlink_and_reserialize`]'s target run's `a:rPr` has a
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
    /// here builds a **fresh** [`ChangeSet`] per call and puts at most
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
/// The transform-bearing property bag of whichever node carries
/// `shape_id`, for the ops that edit `a:xfrm` — a `Shape`/`Connector`'s own
/// `p:spPr`, or a `Group`'s own `p:grpSpPr`.
///
/// **Why this exists separately from [`find_shape_mut`].** `find_shape_mut`
/// returns `&mut Shape`, so it structurally cannot address a `p:grpSp`: it
/// recurses THROUGH a group to reach a `Shape` inside one, but never
/// matches the group node itself. That made a group's own ObjectId
/// *diagnosable but not mutable* — `xenon_layout::geometry::
/// resolve_shape_rects` emits a rect for the group itself (`id: g.id`), so
/// `detect_off_slide` could report an off-slide diagnostic against a group,
/// and `xenon_core`'s own `find_shape_by_hex` resolved that id fine, but
/// the edit underneath then failed [`EditError::ShapeNotFound`]. The
/// engine was emitting a `move_shape` hint that its own public mutation API
/// could not act on.
///
/// Both node kinds hold the same [`SpPr`] type (`Shape::sp_pr` and
/// `GroupShape::grp_sp_pr` are both `Option<SpPr>`), and
/// [`crate::lift::lift_part`]'s `build_xfrm` does not distinguish the two
/// contexts, so one `&mut Option<SpPr>` serves both callers with no
/// per-kind branching above this point.
///
/// **`a:chOff`/`a:chExt` are safe across this widening**, which is the one
/// thing that could have gone silently wrong: a group's xfrm is
/// `CT_GroupTransform2D` and carries the child-coordinate-space pair that a
/// shape's `CT_Transform2D` never has. `emit::emit_xfrm` already preserves
/// them verbatim and unconditionally (it was written defensively for
/// adversarial `p:spPr` input, and that same path is the *expected* case
/// here), so moving a group rewrites only `a:off` and leaves the
/// child-space mapping untouched — which is exactly the semantics a move
/// needs, since children are positioned relative to `chOff`/`chExt`.
fn find_transform_container_mut(
    shapes: &mut [ShapeNode],
    shape_id: ObjectId,
) -> Option<&mut Option<SpPr>> {
    for node in shapes.iter_mut() {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => {
                return Some(&mut s.sp_pr);
            }
            // A picture's `p:spPr` is the same `SpPr` a shape's is, with
            // the same `a:xfrm` in it, so it is moved, resized, turned and
            // flipped by the same code. It was left out here, which made
            // every picture in a deck immovable: the ops that delete, copy
            // and reorder one already worked, and the one that puts it
            // somewhere else answered "no shape with id ...".
            ShapeNode::Picture(p) if p.id == shape_id => {
                return Some(&mut p.sp_pr);
            }
            ShapeNode::Group(g) => {
                if g.id == shape_id {
                    return Some(&mut g.grp_sp_pr);
                }
                if let Some(found) = find_transform_container_mut(&mut g.children, shape_id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// The `p:xfrm` slot of the `p:graphicFrame` whose id is `shape_id`, at
/// any nesting depth inside groups -- the transform container a frame has
/// instead of a `p:spPr` ([`find_transform_container_mut`] covers the
/// rest). A frame is a table, a chart or a diagram; without this it could
/// be deleted or copied but never moved.
fn find_frame_xfrm_mut(shapes: &mut [ShapeNode], shape_id: ObjectId) -> Option<&mut Option<Xfrm>> {
    for node in shapes.iter_mut() {
        match node {
            ShapeNode::GraphicFrame(gf) if gf.id == shape_id => return Some(&mut gf.xfrm),
            ShapeNode::Group(group) => {
                if let Some(found) = find_frame_xfrm_mut(&mut group.children, shape_id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Apply one [`ShapeTransformEdit`] to `xfrm`, returning the
/// [`XfrmEdit`] the emitter needs to rewrite exactly what changed.
/// `xfrm_ordinal` is the element's own position among its siblings, or
/// `None` when it was inserted for this edit. Shared by every kind of
/// transform container: `p:spPr`, `p:grpSpPr` and a frame's `p:xfrm`.
fn apply_transform_edit(
    xfrm: &mut Xfrm,
    xfrm_ordinal: Option<u32>,
    edit: &ShapeTransformEdit,
    shape_id: ObjectId,
) -> Result<XfrmEdit, EditError> {
    // Snapshot prior state BEFORE mutating -- the "capture, then mutate"
    // discipline set_run_style_and_reserialize's ColorEdit capture follows.
    let prior_off_ordinal = xfrm.off.as_ref().map(|p| p.at.ordinal);
    let prior_ext_ordinal = xfrm.ext.as_ref().map(|s| s.at.ordinal);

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

    // rot/flipH/flipV are a:xfrm's own ATTRIBUTES, not child elements --
    // infallible, and the only signal emit.rs needs is "did this call
    // touch this attribute at all" (XfrmAttrsEdit's own doc comment).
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

    Ok(XfrmEdit {
        off: off_edit,
        ext: ext_edit,
        attrs: attrs_edit,
        xfrm_ordinal,
    })
}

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

/// One run's stylistic edit request: any subset of these fields, all
/// combinable in a single [`set_run_style_and_reserialize`] call/one
/// re-save — the user-facing shape this module's own doc comment
/// describes ("simultaneously or just alone"). `Default` gives the
/// all-`None` "nothing selected" starting point, which
/// [`set_run_style_and_reserialize`] itself treats as
/// [`EditError::NoStyleChangeRequested`], not a silent no-op success —
/// see that variant's own doc comment for the REL-REQ-5 reasoning.
// NOT `Copy`: `latin_typeface` is an owned `String`. It was `Copy` while
// every field was a scalar; a typeface is not one, and boxing or interning
// a font name to keep the marker would be contorting the type to preserve
// a convenience.
#[derive(Debug, Clone, Default)]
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
    /// New strikethrough kind (`a:rPr@strike`); `None` leaves it
    /// untouched. Unlike `underline`, the full
    /// [`crate::tree::StrikeKind`] vocabulary IS exposed here, because it
    /// is only three values (`noStrike`/`sngStrike`/`dblStrike`) and the
    /// middle one is not expressible as a boolean without losing the
    /// double-strike form that real decks use.
    pub strike: Option<StrikeKind>,
    /// New capitalization (`a:rPr@cap`); `None` leaves it untouched. Note
    /// this is a RENDERING property, not a text transform: the run's own
    /// characters are unchanged, which is why it belongs here rather than
    /// alongside `set_run_text`.
    pub caps: Option<CapsKind>,
    /// New letter spacing (tracking) in centipoints (`a:rPr@spc`); `None`
    /// leaves it untouched. Negative tightens, which ECMA permits and
    /// real decks use, so there is no range to reject here.
    pub tracking_centipt: Option<i32>,
    /// New baseline shift in 1/1000 of a percent (`a:rPr@baseline`);
    /// `None` leaves it untouched. Positive raises (superscript),
    /// negative lowers (subscript), `0` returns the run to the baseline --
    /// ECMA's own convention, carried through verbatim rather than
    /// re-expressed as a three-value enum, because the authored value is a
    /// magnitude and decks do use magnitudes other than the familiar
    /// 30000/-25000 pair.
    pub baseline_pct1000: Option<i32>,
    /// New highlight colour (`a:rPr/a:highlight`), as `(r, g, b)`; `None`
    /// leaves it untouched. To take a highlight OFF, see
    /// [`Self::highlight_clear`] -- a colour is not a way to say "none".
    pub highlight_rgb: Option<(u8, u8, u8)>,
    /// Remove the run's highlight (`a:rPr/a:highlight`) altogether;
    /// `false` leaves it alone. On a run that has none this changes
    /// nothing, and the edit records no touch for it.
    ///
    /// A separate field rather than a third state of
    /// [`Self::highlight_rgb`]: "remove" is not a colour, and every
    /// existing constructor of this struct keeps meaning what it meant.
    /// The two are not combined -- the transaction parser sets one or the
    /// other -- and where both are set the colour wins, since a caller
    /// that named a colour wants one.
    pub highlight_clear: bool,
    /// New underline KIND (`a:rPr@u`), the full
    /// [`crate::tree::UnderlineKind`] vocabulary; `None` leaves it
    /// untouched.
    ///
    /// **Why this sits beside `underline` rather than replacing it.**
    /// That field is a plain on/off, which is what `set_run_style`
    /// offers and what most callers want; this one reaches the kinds a
    /// boolean cannot name — a double underline above all, which this
    /// engine's renderer draws but nothing could previously ask for.
    /// Applied AFTER `underline`, so an edit that somehow set both ends
    /// on the explicit kind rather than on the coarser answer.
    pub underline_kind: Option<UnderlineKind>,
    /// New `a:rPr@lang` -- the language the run's text is written in, as
    /// an IETF tag; `None` leaves it untouched. See
    /// [`crate::tree::RunProps::set_lang`] for what reads it.
    pub lang: Option<String>,
    /// New latin typeface (`a:rPr/a:latin@typeface`); `None` leaves it
    /// untouched.
    ///
    /// Written verbatim, as authored. No font is resolved, substituted or
    /// validated here: whether the name matches anything installed is a
    /// rendering question, and a deck may legitimately name a font the
    /// authoring machine has and this one does not.
    pub latin_typeface: Option<String>,
}

impl RunStyleEdit {
    /// True when every field is `None` — no actual change requested.
    ///
    /// Public for the same reason [`ShapeTransformEdit::is_empty`] is: the
    /// transaction grammar one crate up refuses an all-absent edit before
    /// dispatching it, so that a caller learns "you named nothing to
    /// change" as a pre-validation error rather than as a mid-apply one.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.color_rgb.is_none()
            && self.bold.is_none()
            && self.italic.is_none()
            && self.underline.is_none()
            && self.size_centipt.is_none()
            && self.strike.is_none()
            && self.caps.is_none()
            && self.tracking_centipt.is_none()
            && self.baseline_pct1000.is_none()
            && self.highlight_rgb.is_none()
            && !self.highlight_clear
            && self.underline_kind.is_none()
            && self.lang.is_none()
            && self.latin_typeface.is_none()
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
    set_run_style_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
        edit,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`set_run_style_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it touched — see
/// this module's "ChangeSet recording (IO-REQ-22)" section for the full
/// scope statement.
///
/// **One touch per APPLIED field**, in [`RunStyleEdit`]'s own field order
/// (`color`, `bold`, `italic`, `underline`, `size`). Fields left `None`
/// produce no record at all, so the log never claims a field was written
/// that was not — the same discipline
/// [`set_shape_transform_and_reserialize_recording`] already established,
/// for the same audit-trail reason.
///
/// No structural record: this op rewrites one existing member and copies
/// every other through verbatim.
///
/// # Errors
/// Identical to [`set_run_style_and_reserialize`]'s own — this is that
/// function's body. In particular `edit.is_empty()` is still
/// [`EditError::NoStyleChangeRequested`], so "no fields applied, therefore
/// an empty `ChangeSet`" is unreachable rather than silently successful.
pub fn set_run_style_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    edit: RunStyleEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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

    let (color_edit, highlight_edit, latin_edit) = {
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
        // After the boolean, deliberately -- see `underline_kind`.
        if let Some(kind) = edit.underline_kind {
            run_props.set_underline_kind(kind);
        }
        if let Some(lang) = edit.lang.clone() {
            run_props.set_lang(lang);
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
        // The four attribute-only fields. No validation step: each one's
        // own type IS its lexical space (two closed enums and two i32
        // magnitudes ECMA leaves unbounded), so unlike `size_centipt`
        // there is no out-of-range value to reject.
        if let Some(strike) = edit.strike {
            run_props.set_strike(strike);
        }
        if let Some(caps) = edit.caps {
            run_props.set_caps(caps);
        }
        if let Some(spc) = edit.tracking_centipt {
            run_props.set_tracking_centipt(spc);
        }
        if let Some(baseline) = edit.baseline_pct1000 {
            run_props.set_baseline_pct1000(baseline);
        }

        // The two CHILD elements. Each needs the same before/after
        // bookkeeping `color_edit` does: whether there was one already
        // decides between rewriting in place (keeping its ordinal, so the
        // child order is preserved) and inserting a fresh one.
        let highlight_edit = match edit.highlight_rgb {
            Some(rgb) => {
                let existing = run_props.highlight.as_ref().map(|c| c.at.ordinal);
                run_props.set_highlight_rgb(rgb.0, rgb.1, rgb.2);
                match existing {
                    Some(ordinal) => ChildEdit::Replaced { ordinal },
                    None => ChildEdit::Inserted,
                }
            }
            // Taking the highlight off: the typed slot is emptied, and the
            // emitter is told so -- an empty slot alone reads as "nothing
            // was there", which is also what an untouched run without a
            // highlight looks like.
            None if edit.highlight_clear => match run_props.highlight.take() {
                Some(_) => ChildEdit::Removed,
                None => ChildEdit::Untouched,
            },
            None => ChildEdit::Untouched,
        };
        let latin_edit = match &edit.latin_typeface {
            Some(typeface) => {
                let existing = run_props.latin.as_ref().map(|f| f.at.ordinal);
                run_props.set_latin_typeface(typeface.clone());
                match existing {
                    Some(ordinal) => ChildEdit::Replaced { ordinal },
                    None => ChildEdit::Inserted,
                }
            }
            None => ChildEdit::Untouched,
        };
        (color_edit, highlight_edit, latin_edit)
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::RunStyle {
            paragraph_index,
            run_index,
            color_edit,
            hlink_edit: HlinkEdit::Untouched,
            highlight_edit,
            latin_edit,
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: run identity resolved during mutation but not during re-emit"
        ),
    })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    // Built from the caller's `edit` -- which, unlike the transform op's
    // per-field `XfrmChildEdit`, IS the record of what was applied here:
    // every `Some` field above was written unconditionally, and every
    // `None` was skipped, with no intermediate "requested but not
    // applicable" state for the two to diverge through.
    let mut changeset = ChangeSet::new();
    let path = |leaf: &str| {
        Some(run_style_node_path(
            shape_id,
            paragraph_index,
            run_index,
            leaf,
        ))
    };
    if edit.color_rgb.is_some() {
        changeset.record_touch(part_name, path("/solidFill"))?;
    }
    if edit.bold.is_some() {
        changeset.record_touch(part_name, path("@b"))?;
    }
    if edit.italic.is_some() {
        changeset.record_touch(part_name, path("@i"))?;
    }
    if edit.underline.is_some() || edit.underline_kind.is_some() {
        changeset.record_touch(part_name, path("@u"))?;
    }
    if edit.lang.is_some() {
        changeset.record_touch(part_name, path("@lang"))?;
    }
    if edit.size_centipt.is_some() {
        changeset.record_touch(part_name, path("@sz"))?;
    }
    if edit.strike.is_some() {
        changeset.record_touch(part_name, path("@strike"))?;
    }
    if edit.caps.is_some() {
        changeset.record_touch(part_name, path("@cap"))?;
    }
    if edit.tracking_centipt.is_some() {
        changeset.record_touch(part_name, path("@spc"))?;
    }
    if edit.baseline_pct1000.is_some() {
        changeset.record_touch(part_name, path("@baseline"))?;
    }
    if edit.highlight_rgb.is_some() || matches!(highlight_edit, ChildEdit::Removed) {
        changeset.record_touch(part_name, path("/highlight"))?;
    }
    if edit.latin_typeface.is_some() {
        changeset.record_touch(part_name, path("/latin@typeface"))?;
    }
    Ok((final_bytes, changeset))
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

// ------------------------------------------- ChangeSet recording (IO-REQ-22)

//
// SPEC-03 IO-REQ-22 / SPEC-07 API-REQ-17. `xenon_opc::changeset::ChangeSet`
// is "the model choke point's declaration of what it added, removed,
// renamed, or touched" (that type's own doc comment), and SPEC-03 §5 names
// this crate as its producer ("Consumes: ... ChangeSet from the model
// choke point" — the container layer's line, read from the other side).
// Until this section landed, `ChangeSet` had no producer anywhere in the
// workspace: `xenon_core::container_loss::verify_no_silent_loss` consumed
// one, but every caller hand-built it in a test.
//
// **Which write primitives record, and which do not.** THREE of this
// module's entry points record, deliberately chosen to cover all three
// record shapes IO-REQ-22 names rather than to maximize count:
//
//   * [`set_run_text_and_reserialize_recording`] — one content touch,
//     run-level node path. The op SPEC-07's own frozen transaction set
//     names first (`set_run_text`, App E's `transaction.schema.json`).
//   * [`set_shape_transform_and_reserialize_recording`] — one touch PER
//     APPLIED FIELD, shape-level node paths, so the log distinguishes a
//     move from a rotate from a resize. The frozen set's second op.
//   * [`add_slide_and_reserialize_recording`] — the only entry point in
//     this module that adds parts at all, and therefore the only one that
//     can exercise `PartAdded`/`RelAdded`/`ContentTypeChanged`. Its
//     records are genuinely computed at mutation time (the minted slide
//     number, `p:sldId@id`, and `r:id` are none of them knowable from the
//     call's arguments — it takes only `pptx_bytes`).
//
// Nineteen more joined them as DM-REQ-17's op set grew past its original three
// (see `xenon_core::transaction::OP_SET_VERSION` for that growth and the
// rule it follows):
//
//   * [`add_shape_and_reserialize_recording`] — one content touch naming
//     the newly minted `ObjectId`, which is also the value the call
//     returns, so an audit reader can join the record to the id a caller
//     went on to target.
//   * [`delete_shape_and_reserialize_recording`] — one content touch
//     naming the shape that is no longer there.
//   * [`set_run_style_and_reserialize_recording`] — one touch PER APPLIED
//     FIELD, run-level node paths, so a bolding is distinguishable from a
//     recolouring in an audit trail (the same reasoning
//     `set_shape_transform`'s five-field split already follows).
//   * [`set_paragraph_alignment_and_reserialize_recording`] — one touch on
//     `a:pPr@algn`, recorded in BOTH directions: removing the attribute to
//     restore inheritance is a real change, not an absence of one.
//   * [`set_shape_fill_and_reserialize_recording`] — one touch on the
//     `p:spPr` fill slot, for a solid fill and for an explicit `a:noFill`
//     alike.
//   * [`reorder_shape_z_order_and_reserialize_recording`] — one touch
//     naming the shape and the direction requested. Deliberately recorded
//     even when the move is a documented no-op; that function's own doc
//     comment explains why over-declaring is the safe side here.
//   * [`duplicate_shape_and_reserialize_recording`] — one content touch
//     naming the created id, PLUS (when the copy needed its own image
//     relationship) a second content touch on the `.rels` part and a
//     `RelAdded` structural record. The only reachable op whose log shape
//     depends on what it was pointed at, which is what makes it evidence.
//
//   * [`set_shape_line_and_reserialize_recording`] — one touch per applied
//     field (colour, width), the same split the run-style op makes.
//   * [`insert_paragraph_and_reserialize_recording`] /
//     [`delete_paragraph_and_reserialize_recording`] /
//     [`insert_run_and_reserialize_recording`] /
//     [`delete_run_and_reserialize_recording`] — one touch each, naming the
//     index acted at and marking it `+` or `-`.
//   * [`set_run_hyperlink_and_reserialize_recording`] — the richest log in
//     this module, and the ONLY producer of `RelRemoved` anywhere: setting,
//     replacing and clearing a link each declare a different combination of
//     touches and structural records (that function's own doc comment has
//     the four-case table).
//
//   * [`set_paragraph_bullet_and_reserialize_recording`],
//     [`set_slide_background_and_reserialize_recording`] and
//     [`set_shape_shadow_and_reserialize_recording`] — one touch each, for
//     every variant including the explicit "none" forms, which write an
//     override rather than removing a slot. The background's record is the
//     only one here naming no shape: a background belongs to the slide.
//   * [`group_shapes_and_reserialize_recording`] /
//     [`ungroup_shapes_and_reserialize_recording`] — one touch naming the
//     group created or dissolved, and none for its members, which are
//     re-parented rather than edited.
//   * [`add_title_and_reserialize_recording`] — one touch naming the title
//     created, the same record `add_shape` makes.
//
// Of these, `duplicate_shape` and `set_run_hyperlink` are the two that can
// record a `StructureChange`: every other rewrites one existing part and
// adds or removes no package member, so the package-level vocabulary would
// be an overclaim (each function's own doc comment carries the reasoning).
// `add_slide_and_reserialize_recording` records structure too, and is
// listed above.
//
// Every OTHER entry point in this module (the run-color convenience
// wrapper) does NOT record: calling them still returns correct bytes and no
// `ChangeSet` at all. That is a stated scope limit, not an oversight — a
// caller must not read "no records" as "nothing changed" for those paths.
// `Engine`'s own mutation surface (`xenon_core::engine`) therefore exposes
// only the recording primitives, so nothing reachable through it can
// produce undeclared bytes.
//
// **Shape of the split.** Each recording primitive holds the real
// implementation and returns `(bytes, ChangeSet)`; the long-standing
// byte-only entry point of the same name delegates to it and drops the
// log. That direction matters: the log is built from facts observed
// DURING the mutation, at the point they are resolved, so it cannot drift
// from what the bytes actually did the way an after-the-fact reconstructor
// built from the call's arguments could. The `ChangeSet` is returned only
// on `Ok`, so a mutation that fails part-way never hands a caller a
// partial declaration (see `ChangeSet::append`'s own doc comment for how
// the session layer relies on that).

/// The `node_path` an IO-REQ-22 touch carries for a run-level content edit
/// — the same `(shape_id, paragraph_index, run_index)` identity space
/// [`find_run_mut`] resolves, rendered as a `/`-joined breadcrumb in
/// `xenon_opc::changeset`'s own prefix-free example style (that module's
/// doc comment shows `p[0]/r[0]/t`).
///
/// The shape segment names the shape by its [`ObjectId`] hex rather than
/// by an element tag, because [`find_shape_mut`] resolves `p:sp` and
/// `p:cxnSp` alike (and at any `p:grpSp` nesting depth) — writing `p:sp`
/// here would be a lie for a connector, and writing the group ancestry
/// would require a second tree walk this function deliberately does not do.
///
/// **Deliberately NOT `crate::loss`'s `tag#k` breadcrumb.** That module's
/// scheme (`p:sp#0/p:txBody#0/a:p#1/...`) is resolved by walking the raw
/// tree, and its resolver is private to that module; this one is derived
/// from the already-resolved edit identity with no extra walk. The two are
/// not interchangeable and no code compares them: `xenon_opc::package_loss`
/// matches coverage on the touch's `part` ONLY and never reads
/// `node_path`, which is an audit/report locator here. Stated plainly so a
/// future reader does not assume the two path vocabularies must agree.
fn run_text_node_path(shape_id: ObjectId, paragraph_index: u32, run_index: u32) -> String {
    format!(
        "shape({})/txBody/p[{paragraph_index}]/r[{run_index}]/t",
        shape_id.to_hex()
    )
}

/// The `node_path` for one shape-transform field's touch — `leaf` is the
/// `a:xfrm`-relative tail (`off`, `ext`, `@rot`, `@flipH`, `@flipV`), so a
/// child-element touch reads `.../xfrm/off` and an attribute touch reads
/// `.../xfrm@rot`. Same shape-identity segment and same "not `crate::loss`'s
/// scheme" caveat as [`run_text_node_path`]'s own doc comment.
fn shape_xfrm_node_path(shape_id: ObjectId, leaf: &str) -> String {
    format!("shape({})/spPr/xfrm{leaf}", shape_id.to_hex())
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
    set_run_text_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
        new_text,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`set_run_text_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it touched — see
/// this module's "ChangeSet recording (IO-REQ-22)" section for the full
/// scope statement (which primitives record and which do not, and why the
/// recording function holds the implementation rather than wrapping it).
///
/// Exactly ONE record, always: a content touch on `part_name` at
/// [`run_text_node_path`]'s own breadcrumb. No structural record — this op
/// adds, removes, and renames nothing (`reassemble_with_edited_part`
/// rewrites one already-present member's bytes and copies every other
/// member through verbatim), and inventing one would make
/// `xenon_opc::package_loss::detect_package_losses` explain deltas that
/// never happened.
///
/// The touch is recorded only after [`reassemble_with_edited_part`] has
/// actually produced bytes, so a package that fails to reassemble yields
/// no declaration at all rather than a claim about bytes no caller
/// received.
///
/// # Errors
/// Identical to [`set_run_text_and_reserialize`]'s own — this is that
/// function's body.
pub fn set_run_text_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    new_text: impl Into<String>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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
        &EditKind::RunText {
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
        Some(run_text_node_path(shape_id, paragraph_index, run_index)),
    )?;
    Ok((final_bytes, changeset))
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
    set_shape_transform_and_reserialize_recording(pptx_bytes, part_name, shape_id, edit)
        .map(|(bytes, _changeset)| bytes)
}

/// [`set_shape_transform_and_reserialize`]'s own implementation,
/// additionally returning the IO-REQ-22 [`ChangeSet`] declaring what it
/// touched — see this module's "ChangeSet recording (IO-REQ-22)" section
/// for the full scope statement.
///
/// **One touch per APPLIED field, not one per call**, in the fixed order
/// `off`, `ext`, `rot`, `flipH`, `flipV` — the same order this function's
/// own body applies them in, and the same order [`ShapeTransformEdit`]
/// declares its fields in. A caller that moved a shape and a caller that
/// rotated it both changed exactly one part's bytes, and a single
/// whole-part touch could not tell those two apart in an audit trail;
/// [`crate::loss::EditOpKind`] already splits the same five fields into
/// five separate ops for the identical reason (see
/// [`crate::loss::EditOpKind::ShapeOffsetSet`]'s own doc comment). Fields
/// left `None` produce no record at all, so the log never claims a field
/// was written that was not.
///
/// Still no structural record, for [`set_run_text_and_reserialize_recording`]'s
/// own reason: this op rewrites one existing member and copies every other
/// through verbatim.
///
/// # Errors
/// Identical to [`set_shape_transform_and_reserialize`]'s own — this is
/// that function's body. In particular `edit.is_empty()` is still
/// [`EditError::NoTransformChangeRequested`], so the "no fields applied,
/// therefore an empty `ChangeSet`" case is unreachable rather than
/// silently successful.
pub fn set_shape_transform_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: ShapeTransformEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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

    let xfrm_edit = if let Some(frame_xfrm) = find_frame_xfrm_mut(&mut lifted.tree.shapes, shape_id) {
        // A `p:graphicFrame` -- a table, a chart, a diagram -- carries its
        // own `p:xfrm` directly, with no `p:spPr` round it. The schema
        // requires one; a frame without it has no position to change.
        let xfrm = frame_xfrm
            .as_mut()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        let xfrm_ordinal = Some(xfrm.at.ordinal);
        apply_transform_edit(xfrm, xfrm_ordinal, &edit, shape_id)?
    } else {
        // `find_transform_container_mut` rather than `find_shape_mut`: this
        // op addresses a `p:grpSp`'s own `p:grpSpPr` and a `p:pic`'s
        // `p:spPr` as well as a `p:sp`/`p:cxnSp`'s -- see that function's
        // own doc comment.
        let sp_pr = find_transform_container_mut(&mut lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?
            .as_mut()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        // Captured BEFORE an `a:xfrm` is inserted: whether there was one
        // decides between rewriting it in place and inserting a fresh one.
        let xfrm_ordinal = sp_pr.xfrm.as_ref().map(|x| x.at.ordinal);
        apply_transform_edit(sp_pr.xfrm_or_insert(), xfrm_ordinal, &edit, shape_id)?
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ShapeTransform { xfrm_edit },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during mutation but not during re-emit"
        ),
    })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    // Built from `xfrm_edit` -- the record this function's own mutation
    // block produced while applying the edit -- NOT from the caller's
    // `edit` argument. The two agree today, but only one of them is
    // evidence of what was actually written: `XfrmChildEdit::Untouched` is
    // set by the same `match` arm that decides not to call
    // `Xfrm::set_off`/`set_ext` at all, and `XfrmAttrsEdit`'s three flags
    // by the same `if let Some(..)` blocks that call the attribute
    // setters. A future field whose application became conditional on
    // something beyond "the caller passed Some" would keep this log honest
    // for free; re-reading `edit` here would not.
    let mut changeset = ChangeSet::new();
    if !matches!(xfrm_edit.off, XfrmChildEdit::Untouched) {
        changeset.record_touch(part_name, Some(shape_xfrm_node_path(shape_id, "/off")))?;
    }
    if !matches!(xfrm_edit.ext, XfrmChildEdit::Untouched) {
        changeset.record_touch(part_name, Some(shape_xfrm_node_path(shape_id, "/ext")))?;
    }
    if xfrm_edit.attrs.rot {
        changeset.record_touch(part_name, Some(shape_xfrm_node_path(shape_id, "@rot")))?;
    }
    if xfrm_edit.attrs.flip_h {
        changeset.record_touch(part_name, Some(shape_xfrm_node_path(shape_id, "@flipH")))?;
    }
    if xfrm_edit.attrs.flip_v {
        changeset.record_touch(part_name, Some(shape_xfrm_node_path(shape_id, "@flipV")))?;
    }
    Ok((final_bytes, changeset))
}

// ----------------------------------------------------------- add-shape path

/// Which insertable shape kind [`add_shape_and_reserialize`] should
/// synthesize.
///
/// **`Line` is not "one more preset".** A line is ECMA `p:cxnSp`
/// (`CT_Connector`), a structurally different element from `p:sp`
/// (`CT_Shape`): no `p:txBody`, a different non-visual-properties
/// wrapper. It is a variant here because inserting one is the same
/// request from a caller's side -- a kind, a place, a size -- but it is
/// written by its own synthesizer
/// ([`crate::emit::synthesize_new_connector_xml`]) and never passes
/// through the `p:sp` one.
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
    /// A straight line: `p:cxnSp` with `a:prstGeom@prst="line"` and a
    /// plain pen, drawn from the box's top-left corner to its bottom-right
    /// one. Carries no text ([`NewShapeSpec::text`] is not written for
    /// it -- the transaction grammar refuses the combination before it
    /// can get here). Either extent may be zero, which is how a perfectly
    /// horizontal or vertical line is authored.
    Line,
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
        // PowerPoint's own name for a line drawn with its Line tool.
        NewShapeKind::Line => format!("Straight Connector {cnvpr_id}"),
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
    let new_shape_bytes = match spec.kind {
        // A different element altogether, with no text body to give.
        NewShapeKind::Line => synthesize_new_connector_xml(minted_id, &name, spec.off, spec.ext),
        NewShapeKind::TextBox | NewShapeKind::Rectangle | NewShapeKind::Ellipse => {
            let prst = if matches!(spec.kind, NewShapeKind::Ellipse) {
                "ellipse"
            } else {
                "rect"
            };
            synthesize_new_shape_xml(
                minted_id,
                &name,
                is_text_box,
                prst,
                spec.off,
                spec.ext,
                spec.text.as_deref(),
            )
        }
    };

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

/// [`add_shape_and_reserialize`] plus the IO-REQ-22 [`ChangeSet`]
/// declaring what it wrote — see this module's "ChangeSet recording
/// (IO-REQ-22)" section for the full scope statement.
///
/// **One content touch on the part, naming the shape that now exists.**
/// Not a [`StructureChange`]: `StructureChange`'s vocabulary is *package
/// parts* (added/removed/renamed members, rels, content types), and this
/// op adds no member — it rewrites one existing part's bytes so that the
/// part's own `p:spTree` has one more child. `ChangeSet::record_part_added`
/// here would claim a package-level addition that did not happen, which is
/// exactly the kind of overclaim the coverage checks in
/// `xenon_opc::package_loss` would then be validating against a fiction.
/// A content touch is the true record, and it is the one
/// `covers_part_content_change` needs for
/// `xenon_core::container_loss::verify_no_silent_loss` to accept the
/// rewritten member.
///
/// The touch's `node_path` names the **newly minted** [`ObjectId`] — the
/// same value this function returns, and therefore the same value a
/// follow-up edit would target. An audit reader can join the two without
/// a second lookup. `spTree/` prefixes it because
/// [`add_shape_and_reserialize`]'s own scope is top-level insertion only:
/// the path would be a lie the moment a later slice learns to insert into
/// a `p:grpSp`, and it should fail to compile-review at that point rather
/// than quietly mislead.
///
/// # Errors
/// Identical to [`add_shape_and_reserialize`]'s own — this is that
/// function's body — plus [`EditError::ChangeSet`] if recording the single
/// touch breaches [`xenon_opc::changeset::MAX_CHANGESET_RECORDS`], which
/// one record against a fresh log cannot.
pub fn add_shape_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    spec: NewShapeSpec,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
    let (final_bytes, new_id) = add_shape_and_reserialize(pptx_bytes, part_name, spec)?;
    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(added_shape_node_path(new_id)))?;
    Ok((final_bytes, new_id, changeset))
}

/// The `node_path` for a shape-lifecycle touch. `verb` is `"+"` for a
/// creation and `"-"` for a removal, so an audit line says which of the
/// two happened to the named node rather than leaving a reader to infer it
/// from surrounding context that an audit log does not carry.
///
/// Same shape-identity segment and same "not `crate::loss`'s `tag#k`
/// scheme" caveat as [`run_text_node_path`]'s own doc comment: nothing
/// compares the two vocabularies, and `xenon_opc::package_loss` reads only
/// the touch's `part`.
fn shape_lifecycle_node_path(prefix: &str, shape_id: ObjectId, verb: &str) -> String {
    format!("{prefix}shape({}){verb}", shape_id.to_hex())
}

/// The `node_path` for one run-style field's touch. `leaf` is the
/// `a:rPr`-relative tail (`@b`, `@i`, `@u`, `@sz`, `/solidFill`), so an
/// attribute touch reads `.../rPr@b` and a child-element touch reads
/// `.../rPr/solidFill`.
///
/// **One touch per APPLIED field**, matching
/// [`set_shape_transform_and_reserialize_recording`]'s own precedent
/// exactly and for the same reason: a caller that bolded a run and a
/// caller that recoloured it both rewrote one part, and a single
/// whole-part touch could not tell those two apart in an audit trail.
/// `crate::loss::EditOpKind` already splits the same fields for the
/// identical reason.
fn run_style_node_path(shape_id: ObjectId, paragraph: u32, run: u32, leaf: &str) -> String {
    format!(
        "shape({})/txBody/p[{paragraph}]/r[{run}]/rPr{leaf}",
        shape_id.to_hex()
    )
}

/// The `node_path` for a paragraph-property touch — `a:pPr@algn`, or the
/// same path when the attribute is being REMOVED (an `align` of `None`,
/// which restores inheritance rather than writing a value).
fn paragraph_props_node_path(shape_id: ObjectId, paragraph: u32, leaf: &str) -> String {
    format!(
        "shape({})/txBody/p[{paragraph}]/pPr{leaf}",
        shape_id.to_hex()
    )
}

/// The `node_path` for a `p:spPr`-level shape-appearance touch (`/fill`).
fn shape_pr_node_path(shape_id: ObjectId, leaf: &str) -> String {
    format!("shape({})/spPr{leaf}", shape_id.to_hex())
}

/// The `node_path` for a z-order move: the shape's position among its own
/// parent's children changed, so the record names the shape and the
/// direction it was asked to move.
///
/// **The direction, not the resulting index.** `ZOrderMove::Forward` on a
/// shape already last is a documented no-op, and reporting a computed
/// index would mean either recomputing the tree walk here or reporting a
/// position that may not have changed. The request is what this op is;
/// the resulting order is readable from the document itself.
fn z_order_node_path(shape_id: ObjectId, direction: ZOrderMove) -> String {
    let word = match direction {
        ZOrderMove::Forward => "forward",
        ZOrderMove::Backward => "backward",
        ZOrderMove::ToFront => "front",
        ZOrderMove::ToBack => "back",
    };
    format!("shape({})@z:{word}", shape_id.to_hex())
}

/// The `node_path` for a paragraph-lifecycle touch inside one shape's
/// text body. `verb` is `"+"` for an insertion and `"-"` for a removal,
/// matching [`shape_lifecycle_node_path`]'s own convention so one reader
/// learns one vocabulary.
fn paragraph_lifecycle_node_path(shape_id: ObjectId, index: u32, verb: &str) -> String {
    format!("shape({})/txBody/p[{index}]{verb}", shape_id.to_hex())
}

/// The `node_path` for a run-lifecycle touch inside one paragraph.
fn run_lifecycle_node_path(shape_id: ObjectId, paragraph: u32, run: u32, verb: &str) -> String {
    format!(
        "shape({})/txBody/p[{paragraph}]/r[{run}]{verb}",
        shape_id.to_hex()
    )
}

/// The `node_path` for a slide-level property touch (`p:cSld/p:bg`). A
/// slide background belongs to the slide, not to any shape on it, so this
/// path has no `shape(...)` segment at all.
fn slide_node_path(leaf: &str) -> String {
    format!("cSld{leaf}")
}

fn added_shape_node_path(shape_id: ObjectId) -> String {
    shape_lifecycle_node_path("spTree/", shape_id, "+")
}

fn deleted_shape_node_path(shape_id: ObjectId) -> String {
    // No `spTree/` prefix, unlike the added path: `delete_shape_and_
    // reserialize` reaches any `p:grpSp` nesting depth, so asserting a
    // top-level position here would be wrong for exactly the targets that
    // op reaches and the append-only one does not.
    shape_lifecycle_node_path("", shape_id, "-")
}


/// **Split one run in two** -- the op that lets formatting be applied to
/// part of a run. The run at `(paragraph_index, run_index)` becomes two
/// adjacent runs: the first holds its first `at_chars` characters, the
/// second the rest, and BOTH carry the original's `a:rPr` and every other
/// child it had, byte for byte ([`crate::emit::clone_run_with_text`]).
/// Nothing a reader of the slide can see changes; what changes is that the
/// two halves can now be styled separately.
///
/// `at_chars` counts Unicode scalar values, the unit every text limit in
/// this grammar uses, and must fall strictly inside the text: a split at
/// 0 or at the end would leave an empty run, which is a different request
/// (`insert_run`).
///
/// Only a plain `a:r` can be split. A line break has no text, and a
/// field's text is a cached rendering of something else.
///
/// # Errors
/// The identity errors of [`delete_run_and_reserialize`];
/// [`EditError::RunNotSplittable`] for a break or field, or a split point
/// not strictly inside the run's text.
pub fn split_run_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    at_chars: u32,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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

    let run = find_run_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?.clone();
    let refuse = |reason: &'static str| EditError::RunNotSplittable {
        shape_id,
        paragraph_index,
        run_index,
        reason,
    };
    if !matches!(run.kind, crate::tree::RunKind::Text) {
        return Err(refuse("only a plain text run can be split, not a line break or a field"));
    }
    let byte_at = run
        .text
        .char_indices()
        .nth(at_chars as usize)
        .map(|(i, _)| i)
        .filter(|&i| i > 0)
        .ok_or_else(|| refuse("the split point must fall strictly inside the run's text"))?;
    let (left, right) = run.text.split_at(byte_at);

    let halves = clone_run_with_text(&tree, &run, left)
        .zip(clone_run_with_text(&tree, &run, right))
        .ok_or_else(|| EditError::Internal {
            detail: format!("{part_name}: run resolved for a split but could not be re-emitted"),
        })?;
    let op = RunOp::Split {
        paragraph_index,
        run_index,
        left_bytes: halves.0,
        right_bytes: halves.1,
    };

    let new_part_bytes = emit_part_with_run_op(&tree, &lifted, shape_id, &op).ok_or_else(|| {
        EditError::Internal {
            detail: format!(
                "{part_name}: run identity resolved during validation but not during re-emit"
            ),
        }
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
        Some(run_lifecycle_node_path(
            shape_id,
            paragraph_index,
            run_index,
            "|",
        )),
    )?;
    Ok((final_bytes, changeset))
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
    insert_paragraph_and_reserialize_recording(pptx_bytes, part_name, shape_id, at_index, text)
        .map(|(bytes, _changeset)| bytes)
}

/// [`insert_paragraph_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// **The path names the index the paragraph was inserted AT**, which is
/// its index in the resulting document — `0..=len` splice semantics mean
/// an insert at `len` appends. Every later sibling's index shifted by one
/// as a consequence; the log does not enumerate those, because they were
/// not edited, only renumbered, and listing them would drown the one real
/// change in noise.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`insert_paragraph_and_reserialize`]'s own — this is that
/// function's body.
pub fn insert_paragraph_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    at_index: u32,
    text: String,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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
        Some(paragraph_lifecycle_node_path(shape_id, at_index, "+")),
    )?;
    Ok((final_bytes, changeset))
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
    delete_paragraph_and_reserialize_recording(pptx_bytes, part_name, shape_id, paragraph_index)
        .map(|(bytes, _changeset)| bytes)
}

/// [`delete_paragraph_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it removed.
///
/// The path names the index the paragraph occupied **before** the delete —
/// the only index at which it ever existed, and the one the caller named.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`delete_paragraph_and_reserialize`]'s own — this is that
/// function's body.
pub fn delete_paragraph_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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
        Some(paragraph_lifecycle_node_path(shape_id, paragraph_index, "-")),
    )?;
    Ok((final_bytes, changeset))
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
    reorder_shape_z_order_and_reserialize_recording(pptx_bytes, part_name, shape_id, direction)
        .map(|(bytes, _changeset)| bytes)
}

/// [`reorder_shape_z_order_and_reserialize`]'s own implementation,
/// additionally returning the IO-REQ-22 [`ChangeSet`] declaring what it
/// touched.
///
/// **A touch is recorded even when the move is a documented no-op**, and
/// that is a deliberate over-declaration rather than an oversight.
/// [`ZOrderMove::Forward`] against a shape already last in its parent's
/// children succeeds and changes nothing; this still declares the part
/// touched. The alternative — re-walking the tree here to decide whether
/// the position actually moved — would duplicate the emit path's own
/// decision and could disagree with it. Over-declaring is safe for the
/// IO-A4 loss gate in a way under-declaring is not:
/// `xenon_opc::package_loss` uses touches to *explain* a changed part, so
/// a touch on an unchanged part explains nothing and costs nothing, while
/// a missing touch on a changed one is an `E_SERIALIZE`.
///
/// No structural record: the shape moves within one part's own shape tree;
/// no package member is added, removed or renamed.
///
/// # Errors
/// Identical to [`reorder_shape_z_order_and_reserialize`]'s own — this is
/// that function's body.
pub fn reorder_shape_z_order_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    direction: ZOrderMove,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(z_order_node_path(shape_id, direction)))?;
    Ok((final_bytes, changeset))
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
    set_slide_background_and_reserialize_recording(pptx_bytes, part_name, fill)
        .map(|(bytes, _changeset)| bytes)
}

/// [`set_slide_background_and_reserialize`]'s own implementation,
/// additionally returning the IO-REQ-22 [`ChangeSet`] declaring what it
/// touched.
///
/// **The one recording primitive whose record names no shape.** A slide's
/// background is `p:cSld/p:bg` — a property of the slide itself — so the
/// node path is slide-relative ([`slide_node_path`]) rather than routed
/// through a `shape(...)` segment that would have nothing to name.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`set_slide_background_and_reserialize`]'s own.
pub fn set_slide_background_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    fill: SlideBackgroundEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(slide_node_path("/bg")))?;
    Ok((final_bytes, changeset))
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
    group_shapes_and_reserialize_recording(pptx_bytes, part_name, shape_ids)
        .map(|(bytes, group_id, _changeset)| (bytes, group_id))
}

/// [`group_shapes_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// **One touch, naming the group that now exists.** The members are moved
/// into it, not edited: their own identities, properties and relative
/// order survive, so they get no records of their own — the same reasoning
/// [`ungroup_shapes_and_reserialize_recording`] applies in the other
/// direction. The new group's id is returned and named in the log, so an
/// audit reader can join the record to the id a caller went on to target.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`group_shapes_and_reserialize`]'s own.
pub fn group_shapes_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_ids: &[ObjectId],
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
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

    // **Validated in two passes, and the order is deliberate.** Pass one
    // asks whether each target is a real top-level node at all; pass two
    // asks whether each one has a position of its own. A request with
    // problems of both kinds reports the structural one first, because it
    // is the one a caller cannot fix within the request: a nested target
    // has to be ungrouped out of its current group, while a missing
    // position is one `set_shape_transform` away. One interleaved loop
    // would instead report whichever problem happened to sit on the
    // earliest-listed target, making the error depend on the caller's
    // list order rather than on what is actually wrong.
    let mut nodes: Vec<(ObjectId, &ShapeNode)> = Vec::with_capacity(shape_ids.len());
    for &shape_id in shape_ids {
        let Some(node) = lifted.tree.shapes.iter().find(|n| n.id() == shape_id) else {
            let nested = found_anywhere(&lifted.tree.shapes, shape_id);
            return Err(if nested {
                EditError::GroupTargetNotTopLevel { shape_id }
            } else {
                EditError::GroupTargetNotFound { shape_id }
            });
        };
        nodes.push((shape_id, node));
    }
    // Checked BEFORE `node_off_ext`, whose `(0, 0)` answer for a node with
    // no transform would otherwise enter the union below as if it were a
    // measured position. See `EditError::GroupTargetHasNoXfrm`.
    for &(shape_id, node) in &nodes {
        if node_xfrm(node).is_none() {
            return Err(EditError::GroupTargetHasNoXfrm { shape_id });
        }
    }

    let mut min_x = i64::MAX;
    let mut min_y = i64::MAX;
    let mut max_x = i64::MIN;
    let mut max_y = i64::MIN;
    for &(_, node) in &nodes {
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

    let created = ObjectId::derive_shape(part_name, minted_id);
    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(added_shape_node_path(created)))?;
    Ok((final_bytes, created, changeset))
}

/// **Mathematical inverse of [`group_shapes_and_reserialize`]** — see this
/// module's own doc comment for the full arithmetic reasoning and stated
/// v1 scope. [`crate::loss::EditOpKind::ShapesUngrouped`] is this
/// primitive's own loss-detector contract — a positional
/// splice-congruence argument, not the byte-span multiset
/// [`crate::loss::EditOpKind::ShapesGrouped`] uses for the CREATE
/// direction one level up (that variant's own doc comment states plainly
/// why the multiset argument does not extend to this function: dissolving
/// a group genuinely rewrites every promoted child's own `a:off`/`a:ext`,
/// see this doc comment's own paragraph below for exactly how) — see
/// [`crate::loss::EditOpKind::ShapesUngrouped`]'s own doc comment for the
/// full argument.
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
    ungroup_shapes_and_reserialize_recording(pptx_bytes, part_name, group_id)
        .map(|(bytes, _changeset)| bytes)
}

/// [`ungroup_shapes_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it removed.
///
/// **One touch, naming the group that no longer exists.** Its former
/// children survive with their own identities intact and are promoted into
/// the group's parent; they are not edited, only re-parented, so they get
/// no records of their own — the same "renumbered, not edited" reasoning
/// [`insert_paragraph_and_reserialize_recording`] applies to its later
/// siblings.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`ungroup_shapes_and_reserialize`]'s own.
pub fn ungroup_shapes_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    group_id: ObjectId,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(deleted_shape_node_path(group_id)))?;
    Ok((final_bytes, changeset))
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
    insert_run_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        at_run_index,
        text,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`insert_run_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// Same index convention as
/// [`insert_paragraph_and_reserialize_recording`]: the path names the
/// index the run was inserted at, and later siblings' renumbering is not
/// enumerated.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`insert_run_and_reserialize`]'s own — this is that
/// function's body.
pub fn insert_run_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    at_run_index: u32,
    text: String,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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
        Some(run_lifecycle_node_path(
            shape_id,
            paragraph_index,
            at_run_index,
            "+",
        )),
    )?;
    Ok((final_bytes, changeset))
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
    delete_run_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`delete_run_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it removed.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`delete_run_and_reserialize`]'s own — this is that
/// function's body.
pub fn delete_run_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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
        Some(run_lifecycle_node_path(
            shape_id,
            paragraph_index,
            run_index,
            "-",
        )),
    )?;
    Ok((final_bytes, changeset))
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
    delete_shape_and_reserialize_recording(pptx_bytes, part_name, shape_id)
        .map(|(bytes, _changeset)| bytes)
}

/// [`delete_shape_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it removed — see
/// this module's "ChangeSet recording (IO-REQ-22)" section for the full
/// scope statement.
///
/// **One content touch, for the same reason
/// [`add_shape_and_reserialize_recording`] records one**: no package
/// member is added, removed, or renamed here; one existing part's bytes
/// are rewritten with one fewer `p:spTree` descendant.
/// `ChangeSet::record_part_removed` would claim the *part* was deleted,
/// which would be a considerably worse overclaim than the add side's.
///
/// The touch's `node_path` names the shape that is **no longer there**,
/// marked `-`. That is the only moment that identity can be recorded: once
/// the bytes are written, nothing in the document can be asked about it
/// again, so a log that omitted it would leave a deletion indistinguishable
/// from an unexplained shrink in the part.
///
/// # Errors
/// Identical to [`delete_shape_and_reserialize`]'s own — this is that
/// function's body — plus [`EditError::ChangeSet`] if recording the single
/// touch breaches [`xenon_opc::changeset::MAX_CHANGESET_RECORDS`], which
/// one record against a fresh log cannot.
pub fn delete_shape_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    // Recorded only after the reassembly succeeded, so a failed write can
    // never hand a caller a log declaring a deletion that did not land --
    // the same "returned only on Ok" discipline every other recording
    // primitive in this module follows.
    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(deleted_shape_node_path(shape_id)))?;
    Ok((final_bytes, changeset))
}

// ------------------------------------------------------ duplicate-shape path

/// **Shape-lifecycle primitive**, paired with
/// [`delete_shape_and_reserialize`] — see this module's own doc comment.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline shape every other entry point in
/// this module already uses), locates `shape_id` among the part's own
/// TOP-LEVEL `p:sp`/`p:cxnSp`/`p:pic`/`p:graphicFrame` nodes ONLY
/// (`lifted.tree.shapes`, no descent into any `p:grpSp` at all — see
/// "Scope, precisely" below), mints a fresh `p:cNvPr@id` strictly greater
/// than every `cNvPr@id` already present anywhere in the part's shape
/// tree ([`mint_next_cnvpr_id`] — the same minting
/// [`add_shape_and_reserialize`] already established, reused as-is, at
/// any `p:grpSp` nesting depth, not just top-level), clones the target's
/// own complete byte span with only that minted id substituted in (one of
/// [`crate::emit::clone_shape_with_new_id`]/
/// [`crate::emit::clone_picture_with_new_id`]/
/// [`crate::emit::clone_graphic_frame_with_new_id`], matching the
/// target's own kind — see each function's own doc comment for why this
/// is a direct source-span splice, not a walk through this crate's own
/// typed-child machinery), inserts the clone as the target's own new NEXT
/// SIBLING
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
/// - **`p:sp`/`p:cxnSp`/`p:pic`/`p:graphicFrame` only, as of the slice
///   that added `p:graphicFrame` alongside the pre-existing three** —
///   `p:grpSp` remains never a valid duplicate target, at any depth, left
///   open for a later slice (unlike [`delete_shape_and_reserialize`],
///   which accepts all five). `p:pic` was chosen before `p:graphicFrame`
///   among the three [`delete_shape_and_reserialize`]-only kinds
///   precisely BECAUSE its own extra obstacle — the `a:blip@r:embed`
///   relationship id a byte-for-byte clone would otherwise duplicate
///   verbatim — is a single, local, already-well-precedented problem
///   ([`crate::rels::append_relationship`]/[`mint_fresh_relationship_id`],
///   the same machinery [`set_run_hyperlink_and_reserialize`] already
///   established for its own relationship-minting need). `p:graphicFrame`
///   turned out to need the SAME "single, local" treatment `p:sp`/
///   `p:cxnSp` already got, not `p:pic`'s: unlike `p:pic`, this primitive
///   never attempts to mint anything on a `p:graphicFrame`'s own behalf —
///   see this list's own "Relationship handling" paragraph below for why
///   that is a deliberate, narrower-than-`p:pic` choice, not an
///   oversight. `p:grpSp` alone remains open, for the genuinely different
///   reason this list's own next bullet gives — a recursive
///   every-descendant-needs-a-fresh-id obstacle no other kind in this
///   enum shares.
///   **Relationship handling**: a duplicated `p:pic` with a resolvable
///   `a:blip@r:embed` gets a FRESH relationship id, minted into the
///   part's own `.rels` file as a new row pointing at the SAME
///   `Type`/`Target` the original relationship already authored (never a
///   new media file, never the ORIGINAL id shared between two now-
///   independent shapes) — the same "always mint fresh, never share, even
///   on what could structurally get away with reuse" posture
///   [`set_run_hyperlink_and_reserialize`]'s own doc comment already
///   states for its own hyperlink-replace case, chosen here for the
///   identical reason: two shapes sharing one relationship id would
///   entangle their future lifecycles (e.g. a later "prune this shape's
///   own now-unreferenced relationship on delete" primitive would have no
///   way to tell whether some OTHER shape still needs that same id) for no
///   real benefit over minting a second row at the same target. A `p:pic`
///   whose `a:blip@r:embed` does not resolve in the part's own `.rels`
///   file at all (no `.rels` file, or an id absent from it — a
///   pre-existing dangling reference this primitive did not create) is
///   left exactly as authored: the clone keeps the SAME (already-dangling)
///   id, and no `.rels` write happens at all — nothing real to clone from,
///   so nothing is fabricated. A `p:pic` with no `a:blip@r:embed` at all
///   (`image_rel: None` — the lift table's own required-field diagnostic
///   already flagged this on read) is cloned with its `p:blipFill`
///   reproduced byte-for-byte, untouched, same as every other unaddressed
///   child. A duplicated `p:graphicFrame`, by contrast, NEVER mints a
///   relationship row at all, whatever its own `a:graphic/a:graphicData`
///   internals happen to reference — [`crate::tree::GraphicFrame`]'s own
///   doc comment states why: chart/SmartArt/OLE each nest a
///   differently-shaped relationship reference (`c:chart r:id`, four
///   separate `dgm:relIds` attributes, `p:oleObj`'s own `r:id`/`r:link`,
///   …), with no single well-defined "the" rel id this crate's own P0
///   subset types generically the way `p:pic`'s single `a:blip@r:embed`
///   already is — so a duplicated `p:graphicFrame`'s entire
///   `a:graphic` subtree, whatever it references, is reproduced
///   byte-for-byte untouched, same as every other unaddressed child; the
///   clone and the original END UP SHARING whatever relationship id(s)
///   the original's internals happened to carry, a real, stated
///   consequence of not attempting a mint this crate cannot generically
///   perform, not a silently-dropped one.
/// - **TOP-LEVEL only, deliberately.** Explicitly does NOT attempt
///   duplicating a `p:grpSp`, or a `p:sp`/`p:cxnSp`/`p:pic`/
///   `p:graphicFrame` nested inside one, even though
///   [`delete_shape_and_reserialize`] (and every MUTATE-in-place entry
///   point above it) already reaches any `p:grpSp` nesting depth: a real,
///   deliberate v1 narrowing, not an oversight — cloning a group would
///   mean recursively re-minting a fresh id for every one of its own
///   descendants too (each of THEIR ids must also stay collision-safe), a
///   materially bigger primitive than a single-node byte-span clone; left
///   for a later slice.
/// - **No fill/line/text is regenerated or reasoned about at all** — the
///   clone is a literal byte copy of the original's own `p:spPr`/
///   `p:txBody`/`p:style`/everything else, so whatever the original
///   authored (styled or not, text-bearing or not) the clone authors
///   identically. There is nothing to configure here the way
///   [`NewShapeSpec`] configures a freshly-synthesized shape's own
///   initial state — a clone's initial state IS the original's current
///   state, by construction (the `a:blip@r:embed` id is the one deliberate
///   exception, per this list's own `p:pic` bullet above).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module); [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve to a TOP-LEVEL `p:sp`/`p:cxnSp`/`p:pic`/
/// `p:graphicFrame` under this function's own (narrower-than-usual)
/// target-kind/depth rules above — see that variant's own doc comment.
/// [`EditError::Internal`] on a detected mismatch between this function's
/// own locate step and any of [`crate::emit::clone_shape_with_new_id`]'s,
/// [`crate::emit::clone_picture_with_new_id`]'s,
/// [`crate::emit::clone_graphic_frame_with_new_id`]'s, or
/// [`crate::emit::emit_part_with_duplicated_shape`]'s own independent
/// re-walk, never expected to fire in practice.
pub fn duplicate_shape_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Result<(Vec<u8>, ObjectId), EditError> {
    duplicate_shape_and_reserialize_recording(pptx_bytes, part_name, shape_id)
        .map(|(bytes, new_id, _changeset)| (bytes, new_id))
}

/// [`duplicate_shape_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// **The only op in `Engine`'s reachable set whose declaration is not
/// always one content touch**, and the reason is worth stating before the
/// code: duplicating a `p:pic` that carries an `r:embed` must give the
/// copy its own relationship, so this primitive rewrites the slide's
/// `.rels` part too and mints a fresh `r:id` in it. That is a *structural*
/// change in `ChangeSet`'s own vocabulary — a relationship was added — and
/// it is recorded as one ([`ChangeSet::record_rel_added`]) alongside a
/// content touch on the `.rels` member itself.
///
/// Both records matter for different reasons. The content touch is what
/// `xenon_opc::package_loss` needs to explain the `.rels` member's changed
/// bytes; without it, `xenon_core::container_loss::verify_no_silent_loss`
/// would see a modified part no record covers and refuse the whole
/// serialize with `E_SERIALIZE`. The `RelAdded` record is what an audit
/// reader needs to see *what* changed in it. Recording only the first
/// would pass the gate while telling a supervisor nothing; recording only
/// the second would tell the supervisor everything and fail the gate.
///
/// A duplicate that adds no relationship (every `p:sp`/`p:cxnSp`/
/// `p:graphicFrame`, and a `p:pic` with no `r:embed`) declares exactly the
/// one content touch its siblings do. **The shape of the log therefore
/// depends on what was duplicated**, which is precisely the property that
/// makes it evidence rather than decoration.
///
/// # Errors
/// Identical to [`duplicate_shape_and_reserialize`]'s own — this is that
/// function's body — plus [`EditError::ChangeSet`] on an
/// [`xenon_opc::changeset::MAX_CHANGESET_RECORDS`] breach, which at most
/// three records against a fresh log cannot reach.
pub fn duplicate_shape_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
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

    // Top-level Shape/Connector/Picture/GraphicFrame only -- v1 scope
    // (this function's own doc comment). A p:grpSp itself, or a match
    // nested inside one at any depth, is not found here at all and falls
    // through to ShapeNotFound below.
    enum DupTarget<'a> {
        SpOrCxn(&'a Shape),
        Pic(&'a Picture),
        GraphicFrame(&'a GraphicFrame),
    }
    let target = lifted
        .tree
        .shapes
        .iter()
        .find_map(|node| match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => {
                Some(DupTarget::SpOrCxn(s))
            }
            ShapeNode::Picture(p) if p.id == shape_id => Some(DupTarget::Pic(p)),
            ShapeNode::GraphicFrame(gf) if gf.id == shape_id => {
                Some(DupTarget::GraphicFrame(gf))
            }
            _ => None,
        })
        .ok_or(EditError::ShapeNotFound { shape_id })?;

    let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);

    // A duplicated p:pic MAY also mint a fresh `.rels` row -- see this
    // function's own doc comment, "Relationship handling". Every other
    // target kind (p:sp/p:cxnSp/p:graphicFrame) never touches a second
    // part at all, so this stays `None` on that path unconditionally.
    let rels_name = rels_part_name(part_name);
    let mut new_rels_bytes: Option<Vec<u8>> = None;
    // Hoisted to sit beside its twin: `new_rels_bytes` and `fresh_rid` are
    // set together or not at all, and the ChangeSet built at the end of
    // this function needs the id to declare the relationship it minted.
    let mut fresh_rid: Option<String> = None;

    let new_shape_bytes = match target {
        DupTarget::SpOrCxn(shape) => {
            clone_shape_with_new_id(&tree, shape, minted_id).ok_or_else(|| EditError::Internal {
                detail: format!(
                    "{part_name}: shape {} resolved but its p:cNvPr could not be re-located to clone",
                    shape_id.to_hex()
                ),
            })?
        }
        DupTarget::Pic(picture) => {
            // Only a RESOLVABLE a:blip@r:embed earns a freshly-minted
            // relationship row -- `image_rel: None`, or an id absent from
            // the part's own (possibly nonexistent) .rels file, is left
            // exactly as authored (this function's own doc comment states
            // why: nothing real to clone from, so nothing is fabricated).
            if let Some(old_rid) = &picture.image_rel {
                let existing_rels_bytes: Option<Vec<u8>> = inventory
                    .members
                    .iter()
                    .find(|m| m.part_name().as_deref() == Some(rels_name.as_str()))
                    .map(|entry| read_member_bytes(pptx_bytes, entry, &opc_limits))
                    .transpose()?
                    .map(|m| m.bytes);
                if let Some(bytes) = &existing_rels_bytes {
                    let rels_tree = RawTree::parse(bytes, &xml_limits)?;
                    let mut mint_diags = Vec::new();
                    let rows = rels::parse_rels_tree(&rels_tree, part_name, &mut mint_diags);
                    if let Some(row) = rows.iter().find(|r| &r.id == old_rid) {
                        let minted_rid = mint_fresh_relationship_id(&rows);
                        new_rels_bytes = Some(rels::append_relationship(
                            &rels_tree,
                            &minted_rid,
                            &row.type_uri,
                            &row.target_raw,
                        ));
                        fresh_rid = Some(minted_rid);
                    }
                }
            }

            clone_picture_with_new_id(&tree, picture, minted_id, fresh_rid.as_deref())
                .ok_or_else(|| EditError::Internal {
                    detail: format!(
                        "{part_name}: shape {} resolved but its p:cNvPr could not be re-located to clone",
                        shape_id.to_hex()
                    ),
                })?
        }
        DupTarget::GraphicFrame(frame) => clone_graphic_frame_with_new_id(&tree, frame, minted_id)
            .ok_or_else(|| EditError::Internal {
                detail: format!(
                    "{part_name}: shape {} resolved but its p:cNvPr could not be re-located to clone",
                    shape_id.to_hex()
                ),
            })?,
    };

    let new_part_bytes = emit_part_with_duplicated_shape(&tree, &lifted, shape_id, new_shape_bytes)
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: shape identity resolved during clone but not during re-emit"
            ),
        })?;

    let final_bytes = match &new_rels_bytes {
        Some(rels_bytes) => reassemble_with_edited_parts(
            pptx_bytes,
            &inventory,
            &opc_limits,
            &[
                (part_name, new_part_bytes.as_slice()),
                (rels_name.as_str(), rels_bytes.as_slice()),
            ],
        )?,
        None => reassemble_with_edited_part(
            pptx_bytes,
            &inventory,
            &opc_limits,
            part_name,
            &new_part_bytes,
        )?,
    };

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(added_shape_node_path(
        ObjectId::derive_shape(part_name, minted_id),
    )))?;
    // The rels half, recorded only when a relationship was really minted --
    // `fresh_rid` is `Some` exactly when `new_rels_bytes` was written, so
    // the two cannot disagree about whether the `.rels` part changed.
    if let Some(rid) = fresh_rid.as_deref() {
        changeset.record_touch(rels_name.as_str(), Some(format!("Relationship@Id={rid}")))?;
        changeset.record_rel_added(rels_name.as_str(), rid)?;
    }

    Ok((
        final_bytes,
        ObjectId::derive_shape(part_name, minted_id),
        changeset,
    ))
}

/// **Copy one top-level shape onto another slide** -- what `duplicate_shape`
/// becomes when it is told where to put the copy. With `dest_part_name`
/// equal to `part_name` this IS [`duplicate_shape_and_reserialize_recording`]
/// and nothing else.
///
/// The copy is the source shape's own bytes with a `p:cNvPr@id` minted for
/// the destination ([`crate::emit::clone_shape_with_new_id`], the very clone
/// the same-slide duplicate makes), appended as the destination slide's
/// last top-level shape ([`crate::emit::emit_part_with_appended_shape`]).
/// The source part is not touched.
///
/// # Scope, precisely
///
/// - **`p:sp` and `p:cxnSp` only.** A picture or a graphic frame lives on
///   relationships of the slide it is on; carrying one to another slide
///   means carrying those too, which this primitive does not do --
///   [`EditError::ShapeNotCopyable`], not a broken copy.
/// - **No relationship references inside the shape.** A picture fill
///   (`r:embed`), a link (`r:id`) or anything else in the relationships
///   namespace would arrive pointing at a relationship the destination
///   slide does not have. Refused for the same reason.
/// - **No prefix the destination cannot read.** A shape may use a namespace
///   prefix declared on its own slide's root element (an `mc:` or `p14:`
///   extension, say). Unless the copy declares that prefix itself, it is
///   only well-formed on a destination whose root binds the same prefix to
///   the same namespace; otherwise the copy is refused rather than written
///   as XML that no longer parses.
/// - **Top-level shapes only**, as for the same-slide duplicate.
///
/// # Errors
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for either
/// part; [`EditError::ShapeNotFound`] when `shape_id` names no top-level
/// node of the source; [`EditError::ShapeNotCopyable`] for the three
/// refusals above; [`EditError::ChangeSet`] on a ceiling breach one record
/// cannot reach.
pub fn copy_shape_to_part_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    dest_part_name: &str,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
    if dest_part_name == part_name {
        return duplicate_shape_and_reserialize_recording(pptx_bytes, part_name, shape_id);
    }
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let inventory = read_inventory(pptx_bytes, &opc_limits)?;

    let read_part = |name: &str| -> Result<Vec<u8>, EditError> {
        let entry = inventory
            .members
            .iter()
            .find(|m| m.part_name().as_deref() == Some(name))
            .ok_or_else(|| EditError::PartNotFound {
                name: name.to_string(),
            })?;
        Ok(read_member_bytes(pptx_bytes, entry, &opc_limits)?.bytes)
    };

    let src_bytes = read_part(part_name)?;
    let src_tree = RawTree::parse(&src_bytes, &xml_limits)?;
    let mut diags = Vec::new();
    let src_lifted = lift_part(&src_tree, part_name, &mut diags)?.ok_or_else(|| {
        EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        }
    })?;

    let not_copyable = |reason: &'static str| EditError::ShapeNotCopyable { shape_id, reason };
    let mut shape: Option<&Shape> = None;
    for node in &src_lifted.tree.shapes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id => shape = Some(s),
            ShapeNode::Picture(p) if p.id == shape_id => {
                return Err(not_copyable(
                    "a picture is tied to its own slide's relationships and cannot be copied to another slide yet",
                ));
            }
            ShapeNode::GraphicFrame(gf) if gf.id == shape_id => {
                return Err(not_copyable(
                    "a table, chart or diagram frame is tied to its own slide's relationships and cannot be copied to another slide yet",
                ));
            }
            _ => {}
        }
    }
    let shape = shape.ok_or(EditError::ShapeNotFound { shape_id })?;

    let dst_bytes = read_part(dest_part_name)?;
    let dst_tree = RawTree::parse(&dst_bytes, &xml_limits)?;
    let dst_lifted = lift_part(&dst_tree, dest_part_name, &mut diags)?.ok_or_else(|| {
        EditError::PartNotShapeBearing {
            name: dest_part_name.to_string(),
        }
    })?;

    let minted_id = mint_next_cnvpr_id(&dst_lifted.tree.shapes);
    let copy = clone_shape_with_new_id(&src_tree, shape, minted_id).ok_or_else(|| {
        EditError::Internal {
            detail: format!(
                "{part_name}: shape {} resolved but its p:cNvPr could not be re-located to clone",
                shape_id.to_hex()
            ),
        }
    })?;

    // What the copy leans on that its own bytes do not carry.
    let src_root = root_start_tag(&src_bytes);
    let dst_root = root_start_tag(&dst_bytes);
    let copy_text = String::from_utf8_lossy(&copy);
    for prefix in used_namespace_prefixes(&copy_text) {
        if prefix == "xml" || copy_text.contains(&format!("xmlns:{prefix}=")) {
            continue;
        }
        let from = declared_namespace(&src_root, &prefix);
        if from.as_deref() == Some(RELATIONSHIPS_NS) {
            return Err(not_copyable(
                "it refers to a relationship of its own slide (a picture fill or a link) and cannot be copied to another slide yet",
            ));
        }
        if from.is_none() || from != declared_namespace(&dst_root, &prefix) {
            return Err(not_copyable(
                "it uses a namespace prefix the destination slide does not declare the same way",
            ));
        }
    }

    let new_part_bytes = emit_part_with_appended_shape(&dst_tree, &dst_lifted, copy);
    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        dest_part_name,
        &new_part_bytes,
    )?;

    let new_id = ObjectId::derive_shape(dest_part_name, minted_id);
    let mut changeset = ChangeSet::new();
    changeset.record_touch(dest_part_name, Some(added_shape_node_path(new_id)))?;
    Ok((final_bytes, new_id, changeset))
}

/// The officeDocument relationships namespace: what an `r:embed`/`r:id`
/// attribute's prefix is bound to.
const RELATIONSHIPS_NS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The root element's own start tag (from its `<` to its `>`), where a
/// part declares the namespace prefixes its content uses. Empty when the
/// bytes hold no element at all.
fn root_start_tag(part_bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(part_bytes);
    let mut from = 0;
    while let Some(lt) = text[from..].find('<') {
        let at = from + lt;
        match text[at + 1..].chars().next() {
            // The XML declaration, a comment, a doctype: not the root.
            Some('?' | '!') => from = at + 1,
            Some(_) => {
                let end = text[at..].find('>').map_or(text.len(), |e| at + e + 1);
                return text[at..end].to_string();
            }
            None => break,
        }
    }
    String::new()
}

/// The namespace a start tag binds `prefix` to, if it declares it.
fn declared_namespace(start_tag: &str, prefix: &str) -> Option<String> {
    let needle = format!("xmlns:{prefix}=");
    let at = start_tag.find(&needle)? + needle.len();
    let quote = start_tag[at..].chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &start_tag[at + 1..];
    Some(rest[..rest.find(quote)?].to_string())
}

/// Every namespace prefix a fragment of markup uses, on an element name or
/// an attribute name, in first-seen order without repeats. Text content and
/// attribute values are skipped, so a colon in a sentence is not a prefix.
fn used_namespace_prefixes(fragment: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut note = |name: &str| {
        if let Some((prefix, _)) = name.split_once(':') {
            if !prefix.is_empty() && prefix != "xmlns" && !found.iter().any(|p| p == prefix) {
                found.push(prefix.to_string());
            }
        }
    };
    let bytes = fragment.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // Inside a tag: its name, then its attributes.
        i += 1;
        if i < bytes.len() && bytes[i] == b'/' {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
            i += 1;
        }
        note(&fragment[name_start..i]);
        while i < bytes.len() && bytes[i] != b'>' {
            if bytes[i] == b'"' || bytes[i] == b'\'' {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if bytes[i].is_ascii_whitespace() || bytes[i] == b'/' {
                i += 1;
                continue;
            }
            let attr_start = i;
            while i < bytes.len() && bytes[i] != b'=' && bytes[i] != b'>' && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            note(&fragment[attr_start..i]);
            if i < bytes.len() && bytes[i] == b'=' {
                i += 1;
            }
        }
    }
    found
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

/// The image formats a picture fill may carry.
///
/// A closed set, because each member is really a pair — a file
/// extension and the content type that must be declared for it — and a
/// caller supplying both independently could supply a mismatched pair
/// that produces a package no reader can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// `.png`, `image/png`.
    Png,
    /// `.jpeg`, `image/jpeg`.
    Jpeg,
    /// `.gif`, `image/gif`.
    Gif,
    /// `.bmp`, `image/bmp`.
    Bmp,
    /// `.tiff`, `image/tiff`.
    Tiff,
}

impl ImageFormat {
    /// The part-name extension, without a dot.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpeg",
            ImageFormat::Gif => "gif",
            ImageFormat::Bmp => "bmp",
            ImageFormat::Tiff => "tiff",
        }
    }

    /// The content type `[Content_Types].xml` must declare for it.
    #[must_use]
    pub fn content_type(self) -> &'static str {
        match self {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Gif => "image/gif",
            ImageFormat::Bmp => "image/bmp",
            ImageFormat::Tiff => "image/tiff",
        }
    }
}

/// The largest image a picture fill will embed, in bytes.
///
/// A bound rather than a judgement about what a deck should contain:
/// the bytes arrive base64-encoded inside a transaction, are held in
/// memory whole, and are written into a package held in memory whole.
/// Without a ceiling, one op could ask the process for an unbounded
/// allocation — the same reasoning behind every other limit in this
/// crate.
pub const MAX_EMBEDDED_IMAGE_BYTES: usize = 32 * 1024 * 1024;

/// Fill one shape with an image, embedding the image in the package.
///
/// Four things happen together, and a package missing any of them is
/// broken: the image becomes a part under `/ppt/media`, the owning
/// part's `_rels` gains a relationship to it,
/// `[Content_Types].xml` gains a `Default` for the extension if it has
/// none, and the shape's fill slot gets an `a:blipFill` naming the new
/// relationship.
///
/// **Replacing a picture fill leaves its image in the package.** The
/// relationship and the media part stay, unreferenced by that shape.
/// They are not removed because another shape — or another slide — may
/// reference the same image, and finding out costs a scan of every part
/// that could. An unreferenced media part is valid OPC, and it is what
/// PowerPoint itself leaves behind; it is waste, not corruption, and
/// saying so is better than a sweep that could delete an image still in
/// use.
///
/// # Errors
/// [`EditError::InvalidImage`] for empty bytes or more than
/// [`MAX_EMBEDDED_IMAGE_BYTES`]; [`EditError::PartMissingNamespaceDeclaration`]
/// for an owning part that does not declare the relationships
/// namespace; plus every identity and existing-fill error
/// [`set_shape_fill_and_reserialize`] documents.
pub fn set_shape_picture_fill_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    image: &[u8],
    format: ImageFormat,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if image.is_empty() {
        return Err(EditError::InvalidImage {
            shape_id,
            detail: "the image is empty".to_string(),
        });
    }
    if image.len() > MAX_EMBEDDED_IMAGE_BYTES {
        return Err(EditError::InvalidImage {
            shape_id,
            detail: format!(
                "the image is {} bytes, over the {MAX_EMBEDDED_IMAGE_BYTES}-byte ceiling",
                image.len()
            ),
        });
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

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

    // Same reject-check every fill write runs -- see `write_shape_fill`.
    {
        let shape = find_shape(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        let (existing_fill, _ln) = crate::lift::scan_sp_pr_fill_and_ln(&tree, sp_pr.at.node);
        if let Some(existing) = existing_fill {
            if !crate::lift::fill_choice_is_replaceable(&tree, existing.at.node, existing.kind) {
                return Err(EditError::UnsupportedExistingFill {
                    shape_id,
                    kind: existing.kind,
                });
            }
        }
    }

    // ---- 1-3. The new media part, its relationship, its content type.
    let embedded = embed_image(pptx_bytes, &inventory, part_name, &tree, format, &mut changeset)?;
    let (embed_attr, new_rid) = (embedded.embed_attr.clone(), embedded.rid.clone());

    // ---- 4. The fill itself.
    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ShapeFill {
            write: FillWrite::Picture {
                embed_attr,
                rid: new_rid,
            },
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!("{part_name}: shape resolved during lookup but not during re-emit"),
    })?;
    changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/fill")))?;

    // ---- 5. Reassemble: two or three parts replaced, one or two added.
    let final_bytes = reassemble_with_image(
        pptx_bytes,
        &inventory,
        part_name,
        &new_part_bytes,
        image,
        &embedded,
    )?;
    Ok((final_bytes, changeset))
}

/// What storing one image in the package takes, worked out (and recorded
/// in the change log) before anything is written: a new
/// `/ppt/media/imageN.ext` part, a relationship to it from the part that
/// shows it, and a content-type Default for its extension if there is
/// none yet.
struct EmbeddedImage {
    media_member: String,
    rels_part: String,
    had_rels: bool,
    new_rels_xml: Vec<u8>,
    new_ct_xml: Vec<u8>,
    /// `r:embed`, spelled with the prefix the owning part uses.
    embed_attr: String,
    rid: String,
}

fn embed_image(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    part_name: &str,
    tree: &RawTree,
    format: ImageFormat,
    changeset: &mut ChangeSet,
) -> Result<EmbeddedImage, EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut diags = Vec::new();

    // The new media part.
    let image_num = mint_next_media_number(inventory);
    let extension = format.extension();
    let media_part = format!("/ppt/media/image{image_num}.{extension}");
    let media_member = format!("ppt/media/image{image_num}.{extension}");
    if inventory.contains_member(&media_member) {
        return Err(EditError::NewPartNameCollision { name: media_part });
    }
    changeset.record_part_added(media_part.clone())?;

    // The owning part's own rels, and the `r:` prefix IT uses.
    let rels_part = sibling_rels_part_name(part_name);
    let rels_bytes = match find_part_entry(inventory, &rels_part) {
        Some(entry) => read_member_bytes(pptx_bytes, entry, &opc_limits)?.bytes,
        None => EMPTY_RELS_XML.to_vec(),
    };
    let had_rels = find_part_entry(inventory, &rels_part).is_some();
    let rels_tree = RawTree::parse(&rels_bytes, &xml_limits)?;
    let rels_rows = rels::parse_rels_tree(&rels_tree, part_name, &mut diags);
    let rid = format!(
        "rId{}",
        max_numeric_rid(&rels_rows).map_or(1, |m| m.saturating_add(1))
    );

    // The `r:embed` attribute is spelled with whatever prefix THIS part
    // binds to the relationships namespace -- `r` by overwhelming
    // convention, but a document is free to choose another, and writing
    // a prefix the part never declared produces XML no reader can
    // resolve.
    let r_prefix = root_ns_prefix(tree, NS_REL).ok_or_else(|| {
        EditError::PartMissingNamespaceDeclaration {
            part_name: part_name.to_string(),
        }
    })?;
    let embed_attr = if r_prefix.is_empty() {
        "embed".to_string()
    } else {
        format!("{r_prefix}:embed")
    };

    // `../media/image1.png` -- relative to the owning part's own folder,
    // which is how every authoring tool writes it.
    let new_rels_xml = rels::append_relationship(
        &rels_tree,
        &rid,
        rels::IMAGE_RELATIONSHIP_TYPE,
        &format!("../media/image{image_num}.{extension}"),
    );
    changeset.record_rel_added(&rels_part, rid.clone())?;
    if !had_rels {
        changeset.record_part_added(rels_part.clone())?;
    }

    // The content-type Default, if the extension has none.
    let ct_entry = find_part_entry(inventory, "/[Content_Types].xml").ok_or_else(|| {
        EditError::PartNotFound {
            name: "/[Content_Types].xml".to_string(),
        }
    })?;
    let ct_bytes = read_member_bytes(pptx_bytes, ct_entry, &opc_limits)?.bytes;
    let ct_tree = RawTree::parse(&ct_bytes, &xml_limits)?;
    let new_ct_xml =
        content_types::append_default_if_absent(&ct_tree, extension, format.content_type());
    if new_ct_xml != ct_bytes {
        changeset.record_content_type_changed(media_part.clone())?;
    }

    Ok(EmbeddedImage {
        media_member,
        rels_part,
        had_rels,
        new_rels_xml,
        new_ct_xml,
        embed_attr,
        rid,
    })
}

/// The package with `part_name` rewritten and the image of `embedded`
/// stored: two or three parts replaced, one or two added.
fn reassemble_with_image(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    part_name: &str,
    new_part_bytes: &[u8],
    image: &[u8],
    embedded: &EmbeddedImage,
) -> Result<Vec<u8>, EditError> {
    let rels_member = embedded.rels_part.trim_start_matches('/').to_string();
    let mut replaced: Vec<(&str, &[u8])> = vec![
        (part_name, new_part_bytes),
        ("/[Content_Types].xml", embedded.new_ct_xml.as_slice()),
    ];
    let mut appended: Vec<(&str, &[u8])> = vec![(embedded.media_member.as_str(), image)];
    if embedded.had_rels {
        replaced.push((embedded.rels_part.as_str(), embedded.new_rels_xml.as_slice()));
    } else {
        appended.push((rels_member.as_str(), embedded.new_rels_xml.as_slice()));
    }
    Ok(reassemble_parts(
        pptx_bytes,
        inventory,
        &OpcLimits::default(),
        &replaced,
        &appended,
        &[],
    )?)
}

/// Where a new picture goes ([`add_picture_and_reserialize_recording`]):
/// its frame, in EMU, as `a:xfrm` spells it -- the UNTURNED box, then a
/// turn about its middle and mirrorings. A photo whose camera stored it
/// sideways is put upright with the turn, so every reader shows it the
/// same way whether or not it reads the photo's own orientation tag.
#[derive(Debug, Clone, Default)]
pub struct NewPictureSpec {
    pub off: (i64, i64),
    pub ext: (i64, i64),
    /// Clockwise, in 60000ths of a degree.
    pub rot_60kdeg: i32,
    pub flip_h: bool,
    pub flip_v: bool,
    /// `Picture N` when `None`.
    pub name: Option<String>,
}

/// **Insert a picture**: `image` stored in the package as a new media part
/// and shown on the slide `part_name` by a fresh top-level `p:pic` with
/// the frame `off`/`ext` (EMU), stretched to fill it -- what PowerPoint
/// writes for Insert > Picture. The picture is the new LAST child of
/// `p:spTree`, so it lands in front of everything already there.
///
/// `name` defaults to PowerPoint's own `Picture N`. The frame is the
/// caller's to choose: keeping the image's proportions is a question of
/// what size to ask for, which only the caller (who knows the pixels and
/// the slide) can answer.
///
/// # Errors
/// [`EditError::InvalidShapeExtent`] for a frame that is not positive both
/// ways; [`EditError::InvalidShapeName`] for a name XML cannot carry;
/// [`EditError::InvalidImage`] for an empty image or one over
/// [`MAX_EMBEDDED_IMAGE_BYTES`]; the identity errors of
/// [`add_shape_and_reserialize`] for the part itself.
pub fn add_picture_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    spec: &NewPictureSpec,
    image: &[u8],
    format: ImageFormat,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
    let ext = spec.ext;
    if ext.0 <= 0 || ext.1 <= 0 {
        return Err(EditError::InvalidShapeExtent { cx: ext.0, cy: ext.1 });
    }
    let name = spec.name.as_deref();
    if name.is_some_and(contains_illegal_xml_char) {
        return Err(EditError::InvalidShapeName);
    }

    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let target_entry = find_part_entry(&inventory, part_name).ok_or_else(|| {
        EditError::PartNotFound {
            name: part_name.to_string(),
        }
    })?;
    let member = read_member_bytes(pptx_bytes, target_entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;
    let mut diags = Vec::new();
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);
    let new_id = ObjectId::derive_shape(part_name, minted_id);
    if image.is_empty() {
        return Err(EditError::InvalidImage {
            shape_id: new_id,
            detail: "the image is empty".to_string(),
        });
    }
    if image.len() > MAX_EMBEDDED_IMAGE_BYTES {
        return Err(EditError::InvalidImage {
            shape_id: new_id,
            detail: format!(
                "the image is {} bytes, over the {MAX_EMBEDDED_IMAGE_BYTES}-byte ceiling",
                image.len()
            ),
        });
    }

    let mut changeset = ChangeSet::new();
    let embedded = embed_image(pptx_bytes, &inventory, part_name, &tree, format, &mut changeset)?;
    // PowerPoint numbers its pictures from the id, one below it (the
    // group root holds id 1).
    let name = name.map_or_else(
        || format!("Picture {}", minted_id.saturating_sub(1)),
        str::to_string,
    );
    let pic = synthesize_new_picture_xml(minted_id, &name, &embedded.embed_attr, &embedded.rid, spec);
    let new_part_bytes = emit_part_with_appended_shape(&tree, &lifted, pic);
    changeset.record_touch(part_name, Some(added_shape_node_path(new_id)))?;

    let final_bytes = reassemble_with_image(
        pptx_bytes,
        &inventory,
        part_name,
        &new_part_bytes,
        image,
        &embedded,
    )?;
    Ok((final_bytes, new_id, changeset))
}


/// `/ppt/slides/slide1.xml` -> `/ppt/slides/_rels/slide1.xml.rels`.
///
/// The same derivation [`slide_rels_part_name`] does, kept separate
/// because that one is about slides specifically and this one is about
/// whatever part a shape happens to live in.
fn sibling_rels_part_name(part_name: &str) -> String {
    match part_name.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part_name}.rels"),
    }
}

/// The next unused `/ppt/media/imageN.*` number: `max(N) + 1`.
///
/// Scans every media member whatever its extension, because the number
/// is what must be unique -- `image3.png` and `image3.jpeg` would be two
/// different parts with one confusingly shared ordinal. Same
/// "gaps are real, count+1 could collide" reasoning as
/// [`mint_next_slide_number`].
fn mint_next_media_number(inventory: &PartInventory) -> u32 {
    let mut max: Option<u32> = None;
    for member in &inventory.members {
        let Some(name) = member.part_name() else {
            continue;
        };
        let Some(rest) = name.strip_prefix("/ppt/media/image") else {
            continue;
        };
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(n) = digits.parse::<u32>() {
            max = Some(max.map_or(n, |m: u32| m.max(n)));
        }
    }
    max.map_or(1, |m| m.saturating_add(1))
}

/// One shape's gradient-fill request for
/// [`set_shape_gradient_and_reserialize_recording`].
///
/// **Deliberately narrower than ECMA.**
/// `CT_GradientFillProperties` admits any `EG_ColorChoice` per stop, a
/// `@flip`, a `a:tileRect`, and a `a:lin`/`a:path` choice with its own
/// `a:fillToRect`. This describes sRGB stops and one of two shapes --
/// the subset a caller can express, and the same subset
/// [`crate::lift::fill_choice_is_replaceable`] can read back. Those two
/// have to agree: a gradient this type can write but that recognizer
/// cannot read would be a gradient nothing could ever replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeGradientEdit {
    /// Two or more stops. Order is the caller's; ECMA does not require
    /// `@pos` to ascend and neither does this, because a deck authored
    /// with descending stops is legal and re-sorting one would change
    /// what it renders.
    pub stops: Vec<(i32, String)>,
    /// Linear at this angle in 60000ths of a degree, or radial when
    /// `None`.
    pub angle_60kdeg: Option<i32>,
}

/// The widest stop list this primitive will write.
///
/// ECMA sets no upper bound. This one exists so a malformed or hostile
/// request cannot turn a few bytes of JSON into an unbounded element --
/// the same bounded-input posture every other limit in this crate takes.
/// Sixteen is comfortably past what any authoring tool offers (PowerPoint
/// stops at ten).
pub const MAX_GRADIENT_STOPS: usize = 16;

/// Write an `a:gradFill` into one shape's `p:spPr` fill slot.
///
/// The gradient counterpart of [`set_shape_fill_and_reserialize`], and it
/// shares that primitive's whole discipline: the same fill slot, the same
/// schema position, the same refusal to overwrite a fill it cannot read,
/// and the same byte-level reassembly.
///
/// # Errors
/// [`EditError::InvalidFillColor`] for a stop colour that is not six hex
/// digits; [`EditError::InvalidGradient`] for fewer than two stops, more
/// than [`MAX_GRADIENT_STOPS`], or a stop position outside ECMA's
/// `ST_PositiveFixedPercentage` (0..=100000); plus every identity and
/// existing-fill error [`set_shape_fill_and_reserialize`] documents.
pub fn set_shape_gradient_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: &ShapeGradientEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    // Validated before the package is opened, the same order
    // `set_shape_fill_and_reserialize` checks its own colour in: a
    // request that cannot be written should not cost a parse.
    if edit.stops.len() < 2 || edit.stops.len() > MAX_GRADIENT_STOPS {
        return Err(EditError::InvalidGradient {
            shape_id,
            detail: format!(
                "a gradient needs 2 to {MAX_GRADIENT_STOPS} stops, not {}",
                edit.stops.len()
            ),
        });
    }
    let mut stops = Vec::with_capacity(edit.stops.len());
    for (pos, rgb_hex) in &edit.stops {
        if !(0..=100_000).contains(pos) {
            return Err(EditError::InvalidGradient {
                shape_id,
                detail: format!("stop position {pos} is outside 0..=100000"),
            });
        }
        let normalized = parse_rgb_hex(rgb_hex).ok_or_else(|| EditError::InvalidFillColor {
            shape_id,
            rgb_hex: rgb_hex.clone(),
        })?;
        stops.push(GradientStopWrite {
            pos_pct1000: *pos,
            rgb_hex: rgb_hex_bytes(&normalized),
        });
    }
    let write = FillWrite::Gradient(GradientWrite {
        stops,
        kind: match edit.angle_60kdeg {
            Some(angle_60kdeg) => GradientKindWrite::Linear { angle_60kdeg },
            None => GradientKindWrite::Radial,
        },
    });

    write_shape_fill(pptx_bytes, part_name, shape_id, write)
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
    set_shape_fill_and_reserialize_recording(pptx_bytes, part_name, shape_id, fill)
        .map(|(bytes, _changeset)| bytes)
}

/// [`set_shape_fill_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it touched.
///
/// **One touch on the shape's `p:spPr` fill slot, for either variant.**
/// [`ShapeFillEdit::None`] writes an explicit `<a:noFill/>` rather than
/// removing the fill child, so both variants write to the same slot and
/// both are equally a change — the distinction that type's own doc comment
/// draws between "paint nothing" and "say nothing" is exactly why the
/// `None` case must record too.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`set_shape_fill_and_reserialize`]'s own — this is that
/// function's body.
pub fn set_shape_fill_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    fill: ShapeFillEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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

    write_shape_fill(pptx_bytes, part_name, shape_id, write)
}

/// Everything a fill write does after deciding WHAT to write: open the
/// package, resolve the shape, check the existing fill is one we may
/// replace, re-emit that one part and reassemble.
///
/// Factored out when `a:gradFill` became writable and a second entry
/// point needed the identical tail. Keeping one copy is what makes the
/// replaceability rule, the ChangeSet record and the schema placement
/// provably the same for every fill kind rather than similar.
fn write_shape_fill(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    write: FillWrite,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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
        // **"Could we have written this?", not "which tag is it?"**
        // The rule has always been that this primitive refuses to
        // overwrite a fill it cannot read. That used to mean exactly
        // `a:noFill`/`a:solidFill`, because nothing else was writable.
        // Now that an `a:gradFill` can be written, one whose every part
        // is this crate's own vocabulary holds nothing a rewrite would
        // lose -- and refusing it anyway would make a gradient permanent
        // once applied. See `crate::lift::fill_choice_is_replaceable`.
        if let Some(existing) = existing_fill {
            if !crate::lift::fill_choice_is_replaceable(&tree, existing.at.node, existing.kind) {
                return Err(EditError::UnsupportedExistingFill {
                    shape_id,
                    kind: existing.kind,
                });
            }
        }
    };

    let new_part_bytes = emit_edited_part(&tree, &lifted, shape_id, &EditKind::ShapeFill { write })
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: shape identity resolved during lookup but not during re-emit"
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
    changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/fill")))?;
    Ok((final_bytes, changeset))
}

// ------------------------------------------------ shape-soft-edge edit path

/// **Write one shape's soft edge** — `p:spPr/a:effectLst/a:softEdge`,
/// the effect that feathers a shape's outline into its background.
///
/// **This engine has always PAINTED it** (`xenon_core::theme`'s own
/// `resolve_slide_soft_edges`, `xenon_raster::backend::SoftEdgePaint`)
/// and nothing could ever write one. `a:softEdge` has exactly one
/// attribute, `rad` in EMU, and no colour tier — unlike every other
/// effect in `CT_EffectList`, which is why this primitive takes a bare
/// radius rather than an edit struct.
///
/// `radius_emu: None` REMOVES the soft edge, the same shape
/// [`set_shape_shadow_and_reserialize_recording`] takes for its own
/// `None`. Every other effect on the shape is carried across untouched
/// — see [`crate::emit::render_effect_lst_bytes`] for why that is worth
/// saying out loud.
///
/// # Errors
///
/// [`EditError::InvalidSoftEdgeRadius`] for a negative radius (ECMA
/// makes `@rad` a `ST_PositiveCoordinate`);
/// [`EditError::UnsupportedExistingEffect`] for a shape carrying an
/// `a:effectDag`, the same refusal the shadow primitive makes and for
/// the same reason; plus the usual lookup, package and XML errors.
pub fn set_shape_soft_edge_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    radius_emu: Option<i64>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if let Some(radius_emu) = radius_emu {
        if radius_emu < 0 {
            return Err(EditError::InvalidSoftEdgeRadius {
                shape_id,
                radius_emu,
            });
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

    {
        let shape = find_shape(&lifted.tree.shapes, shape_id)
            .ok_or(EditError::ShapeNotFound { shape_id })?;
        let sp_pr = shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
        let (_, existing_effect_dag) = crate::lift::scan_sp_pr_effect(&tree, sp_pr.at.node);
        if existing_effect_dag.is_some() {
            return Err(EditError::UnsupportedExistingEffect { shape_id });
        }
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ShapeEffects {
            shadow: ShadowEdit::Untouched,
            soft_edge: match radius_emu {
                Some(radius_emu) => SoftEdgeEdit::Set { radius_emu },
                None => SoftEdgeEdit::Clear,
            },
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!("{part_name}: shape identity resolved during lookup but not during re-emit"),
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
        Some(shape_pr_node_path(shape_id, "/effectLst/softEdge")),
    )?;
    Ok((final_bytes, changeset))
}

// ------------------------------------------------------ picture-crop edit path

/// The furthest a crop side may reach PAST the picture's own edge, in
/// thousandths of a percent: ten times the picture's size. ECMA puts no
/// bound on `a:srcRect`'s sides; this one only keeps a slip of the
/// mouse from writing a number no editor would.
pub const CROP_MIN_PCT1000: i32 = -1_000_000;

/// The least of the picture a crop must leave on each axis, in
/// thousandths of a percent (0.1%).
pub const CROP_MIN_KEPT_PCT1000: i32 = 100;

/// **Crop one picture** -- write `p:pic/p:blipFill/a:srcRect`, the part
/// of the picture's own image the frame shows.
///
/// Each side is measured inward from that edge of the IMAGE, in
/// thousandths of a percent of its width (`l`, `r`) or height (`t`,
/// `b`); a negative side reaches past the image (PowerPoint draws the
/// gap empty). All four zero REMOVES the element, which is how an
/// uncropped picture is written.
///
/// **Only `a:srcRect` moves.** The frame (`a:xfrm`) is the caller's to
/// set in the same transaction -- cropping the left edge in by a fifth
/// both trims the image and moves the frame's left edge, and those are
/// two separate facts in the file. Everything else of `p:blipFill`
/// (`a:blip` and its effects, `a:stretch`, `@dpi`, `@rotWithShape`) is
/// kept byte for byte; the splice touches only the element itself.
///
/// # Errors
///
/// [`EditError::NotAPicture`] for any other kind of object;
/// [`EditError::InvalidCrop`] for a crop that leaves less than
/// [`CROP_MIN_KEPT_PCT1000`] on an axis or reaches past
/// [`CROP_MIN_PCT1000`]; [`EditError::PictureIsTiled`] for a tiled
/// picture; plus the usual lookup, package and XML errors.
pub fn set_picture_crop_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    crop: SrcRect,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let SrcRect {
        l_pct1000: l,
        t_pct1000: t,
        r_pct1000: r,
        b_pct1000: b,
    } = crop;
    let kept = |a: i32, z: i32| 100_000_i64 - i64::from(a) - i64::from(z);
    if [l, t, r, b].iter().any(|&v| v < CROP_MIN_PCT1000)
        || kept(l, r) < i64::from(CROP_MIN_KEPT_PCT1000)
        || kept(t, b) < i64::from(CROP_MIN_KEPT_PCT1000)
    {
        return Err(EditError::InvalidCrop {
            shape_id,
            l,
            t,
            r,
            b,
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
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let node = find_any_node(&lifted.tree.shapes, shape_id)
        .ok_or(EditError::ShapeNotFound { shape_id })?;
    let ShapeNode::Picture(picture) = node else {
        return Err(EditError::NotAPicture { shape_id });
    };
    let blip_fill = child_element_named(&tree, picture.at.node, b"blipFill").ok_or_else(|| {
        EditError::Internal {
            detail: format!("{part_name}: picture {} has no p:blipFill", shape_id.to_hex()),
        }
    })?;
    if child_element_named(&tree, blip_fill, b"tile").is_some() {
        return Err(EditError::PictureIsTiled { shape_id });
    }

    let new_blip_fill = crate::emit::blip_fill_with_crop(&tree, blip_fill, crop);
    let new_part_bytes = splice_node(&tree, blip_fill, &new_blip_fill);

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
        Some(format!("/pic[{}]/blipFill/srcRect", shape_id.to_hex())),
    )?;
    Ok((final_bytes, changeset))
}

/// The first element child of `node` whose LOCAL name is `local`.
fn child_element_named(tree: &RawTree, node: usize, local: &[u8]) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == local)
    })
}

// ----------------------------------------------------- slide-level edit paths

/// The slide sizes PowerPoint itself writes, and the `p:sldSz@type` it
/// writes with each — **asked of the application, not recalled.**
///
/// Produced by setting `PageSetup.SlideSize` to every `ppSlideSizeType`
/// in turn, saving, and reading `@cx`/`@cy`/`@type` back out of
/// `ppt/presentation.xml`. Three things came out of that which a table
/// written from memory would have got wrong:
///
/// 1. **The modern widescreen default writes NO `@type` at all.**
///    13⅓ × 7½ inches (12192000 × 6858000) is what a new deck gets, and
///    PowerPoint leaves the attribute off entirely rather than calling
///    it `custom`.
/// 2. **`screen16x9` is a DIFFERENT size** — 9144000 × 5143500, the
///    legacy 10 × 5.625 inch one. The two 16:9 sizes are not the same
///    deck.
/// 3. **The mapping is not a function.** `screen4x3`, `letter` and
///    `overhead` all write 9144000 × 6858000, so a type cannot be
///    derived from the dimensions. That is why
///    [`set_slide_size_and_reserialize_recording`] takes the type from
///    the caller and removes the attribute when none is given, rather
///    than guessing one.
///
/// Ordered as a menu would present them: the two screen ratios first.
pub const SLIDE_SIZE_PRESETS: &[(&str, Option<&str>, i64, i64)] = &[
    ("widescreen", None, 12_192_000, 6_858_000),
    ("standard", Some("screen4x3"), 9_144_000, 6_858_000),
    ("screen16x9", Some("screen16x9"), 9_144_000, 5_143_500),
    ("screen16x10", Some("screen16x10"), 9_144_000, 5_715_000),
    ("letter", Some("letter"), 9_144_000, 6_858_000),
    ("A3", Some("A3"), 12_801_600, 9_601_200),
    ("A4", Some("A4"), 9_906_000, 6_858_000),
    ("B4ISO", Some("B4ISO"), 10_826_750, 8_120_063),
    ("B5ISO", Some("B5ISO"), 7_169_150, 5_376_863),
    ("B4JIS", Some("B4JIS"), 10_972_800, 8_229_600),
    ("B5JIS", Some("B5JIS"), 7_315_200, 5_486_400),
    ("ledger", Some("ledger"), 12_179_300, 9_134_475),
    ("35mm", Some("35mm"), 10_287_000, 6_858_000),
    ("overhead", Some("overhead"), 9_144_000, 6_858_000),
    ("banner", Some("banner"), 7_315_200, 914_400),
    ("hagakiCard", Some("hagakiCard"), 4_572_000, 2_971_800),
];

/// **Change the deck's slide size** — `p:sldSz` on
/// `/ppt/presentation.xml`, the whole presentation's page setup.
///
/// **Nothing on any slide moves.** PowerPoint offers to rescale content
/// when the aspect ratio changes and this primitive does not: it writes
/// two numbers. Scaling every shape would be dozens of transform edits
/// this call did not declare, with its own rounding and its own
/// opinions about text. A caller that wants content rescaled has
/// `set_shape_transform` and knows its own deck.
///
/// `size_type` is written to `@type` when given and REMOVES the
/// attribute when not — see [`SLIDE_SIZE_PRESETS`] for why it cannot be
/// derived from the dimensions, and why "absent" is a real, PowerPoint-
/// authored state rather than a fallback.
///
/// # Errors
///
/// [`EditError::InvalidSlideSize`] for a non-positive extent;
/// [`EditError::PresentationHasNoSlideSize`] for a presentation part
/// with no `p:sldSz` (ECMA makes it required, so that is malformed
/// input); plus the usual package and XML errors.
pub fn set_slide_size_and_reserialize_recording(
    pptx_bytes: &[u8],
    cx_emu: i64,
    cy_emu: i64,
    size_type: Option<&str>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if cx_emu <= 0 || cy_emu <= 0 {
        return Err(EditError::InvalidSlideSize { cx_emu, cy_emu });
    }

    const PRES_PART: &str = "/ppt/presentation.xml";
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let entry = find_part_entry(&inventory, PRES_PART).ok_or_else(|| EditError::PartNotFound {
        name: PRES_PART.to_string(),
    })?;
    let member = read_member_bytes(pptx_bytes, entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;

    let sld_sz = find_child_by_local_name(&tree, tree.root_index(), b"sldSz").ok_or_else(|| {
        EditError::PresentationHasNoSlideSize {
            part_name: PRES_PART.to_string(),
        }
    })?;

    let table = [
        (
            b"cx" as &[u8],
            crate::emit::AttrEdit::Set(cx_emu.to_string().into_bytes()),
        ),
        (b"cy", crate::emit::AttrEdit::Set(cy_emu.to_string().into_bytes())),
        (
            b"type",
            match size_type {
                Some(t) => crate::emit::AttrEdit::Set(t.as_bytes().to_vec()),
                None => crate::emit::AttrEdit::Remove,
            },
        ),
    ];
    let new_part_bytes = crate::emit::part_with_rewritten_attrs(&tree, sld_sz, &table);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        PRES_PART,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(PRES_PART, Some("/presentation/sldSz".to_string()))?;
    Ok((final_bytes, changeset))
}

/// **Hide or show one slide in the presentation** — `p:sld@show`.
///
/// A hidden slide stays in the deck, keeps its number, and is skipped
/// when the deck is presented. ECMA's default when the attribute is
/// absent is "shown", and this primitive writes an EXPLICIT `1` rather
/// than removing the attribute for the same reason
/// [`crate::tree::RunProps::set_bold`] writes an explicit `0`: a
/// caller turning something off should get an authored "off" rather
/// than a silence that happens to mean the same thing today.
///
/// # Errors
///
/// The usual package and XML errors. A part whose root is not an
/// element yields [`EditError::Internal`].
pub fn set_slide_show_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    show: bool,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let (tree, inventory, opc_limits) = open_part_tree(pptx_bytes, part_name)?;
    let table = [(
        b"show" as &[u8],
        crate::emit::AttrEdit::Set(if show { b"1".to_vec() } else { b"0".to_vec() }),
    )];
    let new_part_bytes = crate::emit::part_with_rewritten_attrs(&tree, tree.root_index(), &table);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some("/sld@show".to_string()))?;
    Ok((final_bytes, changeset))
}

/// **Name one slide** — `p:cSld@name`.
///
/// The slide's own label, distinct from any title text on it. An empty
/// string is accepted and clears the name, the same posture
/// [`set_shape_identity_and_reserialize_recording`] takes for
/// `p:cNvPr@name`.
///
/// # Errors
///
/// [`EditError::SlideHasNoCSld`] for a slide part with no `p:cSld`
/// (ECMA makes it required); plus the usual package and XML errors.
pub fn set_slide_name_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    name: &str,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let (tree, inventory, opc_limits) = open_part_tree(pptx_bytes, part_name)?;
    let c_sld = find_child_by_local_name(&tree, tree.root_index(), b"cSld").ok_or_else(|| {
        EditError::SlideHasNoCSld {
            part_name: part_name.to_string(),
        }
    })?;

    let table = [(
        b"name" as &[u8],
        crate::emit::AttrEdit::Set(crate::emit::escape_attr_value(name).into_bytes()),
    )];
    let new_part_bytes = crate::emit::part_with_rewritten_attrs(&tree, c_sld, &table);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some("/cSld@name".to_string()))?;
    Ok((final_bytes, changeset))
}

// ------------------------------------------------- shape-transparency path

/// Which solid colour [`set_shape_alpha_and_reserialize_recording`]
/// makes transparent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlphaTarget {
    /// The shape's own fill: `p:spPr/a:solidFill`.
    Fill,
    /// Its outline: `p:spPr/a:ln/a:solidFill`.
    Line,
}

/// **Make one shape's solid fill or outline see-through** -- `a:alpha`
/// on the colour inside `a:solidFill`.
///
/// Written where PowerPoint writes it (asked of PowerPoint: set
/// `Fill.Transparency` and `Line.Transparency`, save, read the XML back):
/// as the LAST child of the colour element, whichever colour element it
/// is, and after any luminance modifiers a theme colour carries --
/// `<a:srgbClr val="CC6633"><a:alpha val="70000"/></a:srgbClr>`,
/// `<a:schemeClr val="accent1"><a:lumMod val="75000"/><a:alpha val="60000"/></a:schemeClr>`.
/// `alpha_pct1000` is OPACITY in thousandths of a percent, so `100_000`
/// is opaque, and that value removes `a:alpha` rather than writing an
/// explicit "fully opaque" (a colour with no `a:alpha` is opaque).
///
/// The value REPLACES the colour's coverage: an existing `a:alpha`,
/// `a:alphaMod` or `a:alphaOff` is removed first, so a caller asking for
/// 40% transparency gets 40% rather than 40% of whatever was there. The
/// colour and every other modifier stay byte-for-byte.
///
/// # Errors
///
/// [`EditError::InvalidAlpha`] outside `0..=100_000`;
/// [`EditError::ShapeHasNoSolidColor`] for a shape with no solid colour
/// of its own in that slot; plus the usual lookup, package and XML
/// errors.
pub fn set_shape_alpha_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    target: AlphaTarget,
    alpha_pct1000: i64,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if !(0..=100_000).contains(&alpha_pct1000) {
        return Err(EditError::InvalidAlpha {
            shape_id,
            alpha_pct1000,
        });
    }
    let (tree, inventory, opc_limits) = open_part_tree(pptx_bytes, part_name)?;
    let mut diags = Vec::new();
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;
    let shape =
        find_shape(&lifted.tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;

    let no_color = || EditError::ShapeHasNoSolidColor {
        shape_id,
        line: target == AlphaTarget::Line,
    };
    let sp_pr = find_child_by_local_name(&tree, shape.at.node, b"spPr").ok_or_else(no_color)?;
    let holder = match target {
        AlphaTarget::Fill => sp_pr,
        AlphaTarget::Line => find_child_by_local_name(&tree, sp_pr, b"ln").ok_or_else(no_color)?,
    };
    let solid = find_child_by_local_name(&tree, holder, b"solidFill").ok_or_else(no_color)?;
    let color = first_child_element(&tree, solid).ok_or_else(no_color)?;

    let new_color = color_with_alpha(&tree, color, alpha_pct1000);
    let new_part_bytes = splice_node(&tree, color, &new_color);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    let leaf = match target {
        AlphaTarget::Fill => "/fill/alpha",
        AlphaTarget::Line => "/line/alpha",
    };
    changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, leaf)))?;
    Ok((final_bytes, changeset))
}

/// One colour element rebuilt with its coverage replaced: the start tag
/// verbatim, every child except `alpha`/`alphaMod`/`alphaOff` verbatim and
/// in order, then `alpha` last -- or nothing at `100_000`, in which case a
/// colour left with no children goes back to the self-closing form
/// PowerPoint itself writes for a plain colour.
fn color_with_alpha(tree: &RawTree, color: usize, alpha_pct1000: i64) -> Vec<u8> {
    let node = tree.node(color);
    let RawKind::Element {
        name,
        empty_form,
        start_tag,
        children,
        ..
    } = &node.kind
    else {
        return tree.bytes(node.span).to_vec();
    };
    let prefix = match name.iter().rposition(|&b| b == b':') {
        Some(colon) => &name[..=colon],
        None => &name[..0],
    };

    let mut inner = Vec::new();
    for &child in children {
        let c = tree.node(child);
        let coverage = matches!(
            &c.kind,
            RawKind::Element { name, .. }
                if matches!(local_name(name), b"alpha" | b"alphaMod" | b"alphaOff")
        );
        if !coverage {
            inner.extend_from_slice(tree.bytes(c.span));
        }
    }
    if alpha_pct1000 < 100_000 {
        inner.push(b'<');
        inner.extend_from_slice(prefix);
        inner.extend_from_slice(format!("alpha val=\"{alpha_pct1000}\"/>").as_bytes());
    }

    // The start tag without its closing `>` or `/>`, so either form can
    // be produced from either source form.
    let tag = tree.bytes(*start_tag);
    let open = if *empty_form {
        tag.strip_suffix(b"/>").unwrap_or(tag).trim_ascii_end()
    } else {
        tag.strip_suffix(b">").unwrap_or(tag)
    };
    let mut out = Vec::with_capacity(tag.len() + inner.len() + name.len() + 4);
    out.extend_from_slice(open);
    if inner.trim_ascii().is_empty() {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
        out.extend_from_slice(&inner);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    }
    out
}

/// The part's bytes with one node's whole span replaced (an empty
/// `replacement` deletes it).
fn splice_node(tree: &RawTree, node: usize, replacement: &[u8]) -> Vec<u8> {
    let span = tree.node(node).span;
    splice_at(tree.src(), span.start, span.end, replacement)
}

/// `src` with `start..end` replaced -- `start == end` inserts.
fn splice_at(src: &[u8], start: usize, end: usize, replacement: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() + replacement.len());
    out.extend_from_slice(&src[..start]);
    out.extend_from_slice(replacement);
    out.extend_from_slice(&src[end..]);
    out
}

/// Any shape-tree node by id -- shape, connector, picture, group or
/// graphic frame -- at any depth, a group being a target in its own right
/// as well as a container to search.
fn find_any_node(nodes: &[ShapeNode], id: ObjectId) -> Option<&ShapeNode> {
    for node in nodes {
        if node.id() == id {
            return Some(node);
        }
        if let ShapeNode::Group(group) = node {
            if let Some(found) = find_any_node(&group.children, id) {
                return Some(found);
            }
        }
    }
    None
}

/// The first element child of `node` (text and comments skipped).
fn first_child_element(tree: &RawTree, node: usize) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children
        .iter()
        .copied()
        .find(|&c| matches!(tree.node(c).kind, RawKind::Element { .. }))
}

// --------------------------------------------------- slide-transition path

/// How long a transition takes, in ECMA's three qualitative steps
/// (`p:transition@spd`). ECMA's default is `fast`, and PowerPoint writes
/// no `@spd` at all for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionSpeed {
    /// `spd="slow"`.
    Slow,
    /// `spd="med"`.
    Medium,
    /// No `@spd` (ECMA's default).
    Fast,
}

impl TransitionSpeed {
    /// This speed's name in the transaction grammar.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            TransitionSpeed::Slow => "slow",
            TransitionSpeed::Medium => "medium",
            TransitionSpeed::Fast => "fast",
        }
    }

    fn spd(self) -> Option<&'static [u8]> {
        match self {
            TransitionSpeed::Slow => Some(b"slow"),
            TransitionSpeed::Medium => Some(b"med"),
            TransitionSpeed::Fast => None,
        }
    }
}

/// The way a push or a wipe travels (`ST_TransitionSideDirectionType`):
/// `Left` moves the incoming slide leftward, i.e. in from the right edge.
/// ECMA's default, and PowerPoint writes no `@dir` for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionSide {
    /// No `@dir` (ECMA's default `l`).
    Left,
    /// `dir="u"`.
    Up,
    /// `dir="r"`.
    Right,
    /// `dir="d"`.
    Down,
}

impl TransitionSide {
    /// This side's name in the transaction grammar.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            TransitionSide::Left => "left",
            TransitionSide::Up => "up",
            TransitionSide::Right => "right",
            TransitionSide::Down => "down",
        }
    }

    fn dir(self) -> Option<&'static str> {
        match self {
            TransitionSide::Left => None,
            TransitionSide::Up => Some("u"),
            TransitionSide::Right => Some("r"),
            TransitionSide::Down => Some("d"),
        }
    }
}

/// The visual effect a slide enters with.
///
/// **The five base effects `xenon_anim` reads back** (its
/// `transitions_set_v0`), each with the options PowerPoint offers for
/// it, and nothing else: an effect this engine cannot read back is an
/// effect it cannot show a caller it wrote. The markup is what PowerPoint
/// itself writes for each (asked of PowerPoint, one slide per
/// `ppEffect*` value, attribute order included): `<p:fade thruBlk="1"/>`,
/// `<p:push dir="u"/>`, `<p:split orient="vert" dir="in"/>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionEffect {
    /// No visual effect: the next slide simply replaces this one.
    None,
    /// `p:cut` -- an instant change, optionally through a black frame.
    Cut {
        /// `@thruBlk`.
        through_black: bool,
    },
    /// `p:fade` -- a cross-fade, or a fade through black.
    Fade {
        /// `@thruBlk`.
        through_black: bool,
    },
    /// `p:push` -- the new slide pushes the old one off.
    Push {
        /// `@dir`.
        toward: TransitionSide,
    },
    /// `p:wipe` -- the new slide is revealed behind a moving edge.
    Wipe {
        /// `@dir`.
        toward: TransitionSide,
    },
    /// `p:split` -- the slide opens from (or closes to) a centre line.
    Split {
        /// `orient="vert"`: a vertical centre line, opening sideways.
        vertical: bool,
        /// `dir="in"`: closing from the edges rather than opening out.
        inward: bool,
    },
}

impl TransitionEffect {
    /// The effect element's own markup, or nothing for [`Self::None`].
    fn xml(self, prefix: &[u8]) -> Vec<u8> {
        let flag = |on: bool, attr: &'static str, value: &'static str| on.then_some((attr, value));
        let (local, attrs): (&str, Vec<(&str, &str)>) = match self {
            TransitionEffect::None => return Vec::new(),
            TransitionEffect::Cut { through_black } => {
                ("cut", flag(through_black, "thruBlk", "1").into_iter().collect())
            }
            TransitionEffect::Fade { through_black } => {
                ("fade", flag(through_black, "thruBlk", "1").into_iter().collect())
            }
            TransitionEffect::Push { toward } => {
                ("push", toward.dir().map(|d| ("dir", d)).into_iter().collect())
            }
            TransitionEffect::Wipe { toward } => {
                ("wipe", toward.dir().map(|d| ("dir", d)).into_iter().collect())
            }
            TransitionEffect::Split { vertical, inward } => (
                "split",
                [flag(vertical, "orient", "vert"), flag(inward, "dir", "in")]
                    .into_iter()
                    .flatten()
                    .collect(),
            ),
        };
        let mut out = Vec::with_capacity(32);
        out.push(b'<');
        out.extend_from_slice(prefix);
        out.extend_from_slice(local.as_bytes());
        for (attr, value) in attrs {
            out.extend_from_slice(format!(" {attr}=\"{value}\"").as_bytes());
        }
        out.extend_from_slice(b"/>");
        out
    }
}

/// What one transition edit writes. Every field is optional and `None`
/// means "keep what the slide has", so the effect and the advance
/// settings -- two different groups in every editor's Transitions tab --
/// can be set by two different ops without either clobbering the other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransitionWrite {
    /// The visual effect, replacing whatever effect the slide had.
    pub effect: Option<TransitionEffect>,
    /// `@spd`.
    pub speed: Option<TransitionSpeed>,
    /// `@advClick`: whether a click moves on. ECMA's default is `true`,
    /// and `Some(true)` removes the attribute.
    pub advance_on_click: Option<bool>,
    /// `@advTm` in milliseconds. `Some(None)` removes the timed advance.
    pub advance_after_ms: Option<Option<u32>>,
}

/// One slide's transition as authored -- what a caller showing it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideTransitionView {
    /// `"none"`, one of the five base effects, or the local name of any
    /// other effect element verbatim (`"blinds"`, `"vortex"`).
    pub effect: String,
    /// In the transaction grammar's own vocabulary (`"up"`,
    /// `"vertical_in"`); `None` for an effect with no direction choice.
    pub direction: Option<&'static str>,
    /// `@thruBlk` on a cut or a fade.
    pub through_black: bool,
    /// `@spd`.
    pub speed: TransitionSpeed,
    /// `@advClick` (default `true`).
    pub advance_on_click: bool,
    /// `@advTm`.
    pub advance_after_ms: Option<u64>,
}

/// Where a slide's transition lives: `(the node a write replaces, the
/// `p:transition` to read)`. The two differ for the form PowerPoint
/// itself writes whenever a transition has a custom duration -- an
/// `mc:AlternateContent` whose `mc:Choice` carries `p14:dur` and whose
/// `mc:Fallback` carries the plain ECMA element. The Fallback is the one
/// read, because Markup Compatibility gives it to every consumer that
/// does not claim the Choice's namespace, which this engine does not;
/// and the WRAPPER is the one replaced, so a write never leaves a second,
/// stale transition behind in the Choice.
fn locate_transition(tree: &RawTree) -> Option<(usize, usize)> {
    let root = tree.root_index();
    let RawKind::Element { children, .. } = &tree.node(root).kind else {
        return None;
    };
    for &child in children {
        let RawKind::Element { name, .. } = &tree.node(child).kind else {
            continue;
        };
        match local_name(name) {
            b"transition" => return Some((child, child)),
            b"AlternateContent" => {
                let inside = |branch: &[u8]| {
                    find_child_by_local_name(tree, child, branch)
                        .and_then(|b| find_child_by_local_name(tree, b, b"transition"))
                };
                if let Some(t) = inside(b"Fallback").or_else(|| inside(b"Choice")) {
                    return Some((child, t));
                }
            }
            _ => {}
        }
    }
    None
}

/// One attribute's unescaped value, matched by local name (so
/// `p14:dur` answers to `dur`).
fn attr_by_local(tree: &RawTree, node: usize, want: &[u8]) -> Option<String> {
    let RawKind::Element { attrs, .. } = &tree.node(node).kind else {
        return None;
    };
    attrs
        .iter()
        .find(|a| local_name(&a.name) == want)
        .and_then(|a| xenon_xml::text::attr_value(&a.value_raw).ok())
}

/// The effect element of a `p:transition`: its first element child that
/// is neither the sound action nor the extension list.
fn transition_effect_node(tree: &RawTree, transition: usize) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(transition).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. }
            if !matches!(local_name(name), b"sndAc" | b"extLst"))
    })
}

/// **Read one slide's transition**, or `None` when it has none.
///
/// Reads both forms [`locate_transition`] finds. Deliberately small: the
/// timeline compiler in `xenon_anim` is the full reader; this is the
/// handful of facts an editor's Transitions panel shows, in the same
/// vocabulary [`TransitionWrite`] accepts, so a caller can display what
/// it can set.
#[must_use]
pub fn read_slide_transition(tree: &RawTree) -> Option<SlideTransitionView> {
    let (_, transition) = locate_transition(tree)?;
    let truthy = |v: Option<String>| matches!(v.as_deref(), Some("1" | "true"));

    let (effect, direction, through_black) = match transition_effect_node(tree, transition) {
        None => ("none".to_string(), None, false),
        Some(node) => {
            let RawKind::Element { name, .. } = &tree.node(node).kind else {
                return None;
            };
            let local = String::from_utf8_lossy(local_name(name)).into_owned();
            let attr = |a: &[u8]| attr_by_local(tree, node, a);
            let direction = match local.as_str() {
                "push" | "wipe" => Some(match attr(b"dir").as_deref() {
                    Some("u") => "up",
                    Some("r") => "right",
                    Some("d") => "down",
                    _ => "left",
                }),
                "split" => {
                    let vertical = attr(b"orient").as_deref() == Some("vert");
                    let inward = attr(b"dir").as_deref() == Some("in");
                    Some(match (vertical, inward) {
                        (false, false) => "horizontal_out",
                        (false, true) => "horizontal_in",
                        (true, false) => "vertical_out",
                        (true, true) => "vertical_in",
                    })
                }
                _ => None,
            };
            let through_black = matches!(local.as_str(), "cut" | "fade") && truthy(attr(b"thruBlk"));
            (local, direction, through_black)
        }
    };

    let speed = match attr_by_local(tree, transition, b"spd").as_deref() {
        Some("slow") => TransitionSpeed::Slow,
        Some("med") => TransitionSpeed::Medium,
        _ => TransitionSpeed::Fast,
    };
    let advance_on_click = !matches!(
        attr_by_local(tree, transition, b"advClick").as_deref(),
        Some("0" | "false")
    );
    let advance_after_ms =
        attr_by_local(tree, transition, b"advTm").and_then(|v| v.trim().parse::<u64>().ok());

    Some(SlideTransitionView {
        effect,
        direction,
        through_black,
        speed,
        advance_on_click,
        advance_after_ms,
    })
}

/// **Set how one slide enters, and when it moves on** -- `p:transition`.
///
/// Every field of `edit` that is `None` keeps what the slide has: its
/// effect element, its sound (`p:sndAc`) and extension list, which ride
/// along verbatim, and any attribute this edit does not name.
///
/// **Always written in the plain ECMA form**, which is exactly what
/// PowerPoint writes for a transition timed by speed. A slide whose
/// transition PowerPoint stored as `mc:AlternateContent` (its form for a
/// custom duration) has that whole wrapper replaced by the plain element,
/// built from its `mc:Fallback`, so no stale copy survives in the Choice.
/// The custom duration (`p14:dur`) is not carried: it lives in a
/// namespace this engine does not write, and it would override a speed
/// set here. A newer effect that exists only in the Choice (PowerPoint
/// 2010's own `vortex`, `gallery` and so on) is replaced too, by whatever
/// its Fallback names, unless this edit names an effect itself.
///
/// **No effect and default advancing removes the element**, as
/// PowerPoint does when a slide's transition is set to None -- there is
/// nothing left for it to say. A sound or an extension list keeps it.
///
/// # Errors
///
/// The usual package and XML errors. A part whose root is not an
/// element yields [`EditError::Internal`].
pub fn set_slide_transition_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    edit: TransitionWrite,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let (tree, inventory, opc_limits) = open_part_tree(pptx_bytes, part_name)?;
    let root = tree.root_index();
    let RawKind::Element {
        name: root_name,
        children: root_children,
        end_tag: root_end,
        ..
    } = &tree.node(root).kind
    else {
        return Err(EditError::Internal {
            detail: format!("{part_name}: root is not an element"),
        });
    };
    let prefix = match root_name.iter().rposition(|&b| b == b':') {
        Some(colon) => &root_name[..=colon],
        None => &root_name[..0],
    };
    let existing = locate_transition(&tree);

    // What the slide has now: effect bytes, then sound + extension list
    // bytes, then every attribute as authored.
    let mut effect_bytes = Vec::new();
    let mut tail = Vec::new();
    let mut attrs: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    if let Some((_, t)) = existing {
        let effect_node = transition_effect_node(&tree, t);
        if let RawKind::Element {
            attrs: old_attrs,
            children,
            ..
        } = &tree.node(t).kind
        {
            attrs = old_attrs
                .iter()
                .map(|a| (a.name.clone(), a.value_raw.clone()))
                .collect();
            for &c in children {
                let node = tree.node(c);
                if !matches!(node.kind, RawKind::Element { .. }) {
                    continue;
                }
                if Some(c) == effect_node {
                    effect_bytes = tree.bytes(node.span).to_vec();
                } else {
                    tail.extend_from_slice(tree.bytes(node.span));
                }
            }
        }
    }

    if let Some(effect) = edit.effect {
        effect_bytes = effect.xml(prefix);
    }
    let set_attr = |attrs: &mut Vec<(Vec<u8>, Vec<u8>)>, key: &[u8], value: Option<Vec<u8>>| {
        let at = attrs.iter().position(|(k, _)| local_name(k) == key);
        match (at, value) {
            (Some(i), Some(v)) => attrs[i].1 = v,
            (Some(i), None) => {
                attrs.remove(i);
            }
            (None, Some(v)) => attrs.push((key.to_vec(), v)),
            (None, None) => {}
        }
    };
    if let Some(speed) = edit.speed {
        set_attr(&mut attrs, b"spd", speed.spd().map(<[u8]>::to_vec));
        // A custom duration would override the speed just set.
        set_attr(&mut attrs, b"dur", None);
    }
    if let Some(on_click) = edit.advance_on_click {
        set_attr(&mut attrs, b"advClick", (!on_click).then(|| b"0".to_vec()));
    }
    if let Some(after) = edit.advance_after_ms {
        set_attr(&mut attrs, b"advTm", after.map(|ms| ms.to_string().into_bytes()));
    }
    // ECMA attribute order, which is also PowerPoint's: spd, advClick,
    // advTm, then anything else as it was.
    let rank = |k: &[u8]| match local_name(k) {
        b"spd" => 0,
        b"advClick" => 1,
        b"advTm" => 2,
        _ => 3,
    };
    attrs.sort_by_key(|(k, _)| rank(k));
    // A transition with no effect has no speed to speak of either.
    let says_something = !effect_bytes.is_empty()
        || !tail.is_empty()
        || attrs.iter().any(|(k, _)| local_name(k) != b"spd");

    let new_transition = if says_something {
        let mut out = Vec::with_capacity(64 + effect_bytes.len() + tail.len());
        out.push(b'<');
        out.extend_from_slice(prefix);
        out.extend_from_slice(b"transition");
        for (k, v) in &attrs {
            out.push(b' ');
            out.extend_from_slice(k);
            out.extend_from_slice(b"=\"");
            out.extend_from_slice(v);
            out.push(b'"');
        }
        if effect_bytes.is_empty() && tail.is_empty() {
            out.extend_from_slice(b"/>");
        } else {
            out.push(b'>');
            out.extend_from_slice(&effect_bytes);
            out.extend_from_slice(&tail);
            out.extend_from_slice(b"</");
            out.extend_from_slice(prefix);
            out.extend_from_slice(b"transition>");
        }
        out
    } else {
        Vec::new()
    };

    let new_part_bytes = match existing {
        Some((wrapper, _)) => splice_node(&tree, wrapper, &new_transition),
        None if new_transition.is_empty() => tree.src().to_vec(),
        None => {
            // ECMA's `CT_Slide` sequence: cSld, clrMapOvr?, transition?,
            // timing?, extLst? -- so before the first of the last two.
            let before = root_children.iter().copied().find(|&c| {
                matches!(&tree.node(c).kind, RawKind::Element { name, .. }
                    if matches!(local_name(name), b"timing" | b"extLst"))
            });
            let at = match (before, root_end) {
                (Some(node), _) => tree.node(node).span.start,
                (None, Some(end)) => end.start,
                (None, None) => {
                    return Err(EditError::Internal {
                        detail: format!("{part_name}: slide root is self-closing"),
                    })
                }
            };
            splice_at(tree.src(), at, at, &new_transition)
        }
    };

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some("/sld/transition".to_string()))?;
    Ok((final_bytes, changeset))
}

// ---------------------------------------------------------- speaker-notes path

const NOTES_SLIDE_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide";
const NOTES_MASTER_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster";
const THEME_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme";
const NOTES_SLIDE_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml";
const NOTES_MASTER_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml";
const THEME_CONTENT_TYPE: &str = "application/vnd.openxmlformats-officedocument.theme+xml";
const PRES_PART: &str = "/ppt/presentation.xml";
const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
/// The three namespaces every part this path creates declares, with the
/// prefixes PowerPoint itself uses.
const PML_PART_NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
     xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";

/// One part's bytes, or `None` when the package has no such part.
fn read_part_opt(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    part_name: &str,
) -> Result<Option<Vec<u8>>, EditError> {
    match find_part_entry(inventory, part_name) {
        Some(entry) => Ok(Some(read_member_bytes(pptx_bytes, entry, opc_limits)?.bytes)),
        None => Ok(None),
    }
}

/// The rows of `part_name`'s own rels part, empty when it has none.
fn rels_rows_of(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    part_name: &str,
) -> Result<Vec<rels::RawRel>, EditError> {
    let Some(bytes) = read_part_opt(pptx_bytes, inventory, opc_limits, &rels_part_name(part_name))?
    else {
        return Ok(Vec::new());
    };
    let tree = RawTree::parse(&bytes, &XmlLimits::default())?;
    let mut diags = Vec::new();
    Ok(rels::parse_rels_tree(&tree, part_name, &mut diags))
}

/// The first internal relationship whose type ends with `type_suffix`, as
/// `(rId, resolved part name)`.
fn rel_of_type(rows: &[rels::RawRel], source: &str, type_suffix: &str) -> Option<(String, String)> {
    rows.iter()
        .filter(|r| matches!(r.mode, rels::RelMode::Internal) && r.type_uri.ends_with(type_suffix))
        .find_map(|r| rels::resolve_target(source, &r.target_raw).map(|p| (r.id.clone(), p)))
}

/// The next unused number for parts named `{prefix}N.xml`: one past the
/// highest present, never a count -- the same gap-tolerant rule
/// [`mint_next_slide_number`] uses for slides.
fn mint_next_part_number(inventory: &PartInventory, prefix: &str) -> u32 {
    inventory
        .members
        .iter()
        .filter_map(|m| m.part_name())
        .filter_map(|name| {
            let digits = name.strip_prefix(prefix)?.strip_suffix(".xml")?;
            (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                .then(|| digits.parse::<u32>().ok())
                .flatten()
        })
        .max()
        .map_or(1, |m| m.saturating_add(1))
}

/// A relationship target from one part to another, relative to the
/// source's folder, as every rels part in a PowerPoint file spells it
/// (`../slides/slide3.xml` from a notes slide).
fn relative_target(from_part: &str, to_part: &str) -> String {
    let from_dir: Vec<&str> = from_part
        .trim_start_matches('/')
        .rsplit_once('/')
        .map_or_else(Vec::new, |(d, _)| d.split('/').collect());
    let to: Vec<&str> = to_part.trim_start_matches('/').split('/').collect();
    let common = from_dir
        .iter()
        .zip(&to)
        .take_while(|(a, b)| a == b)
        .count();
    let mut out: Vec<&str> = vec![".."; from_dir.len() - common];
    out.extend(&to[common..]);
    out.join("/")
}

/// A complete rels part holding exactly `rows` (`(Id, Type, Target)`).
fn new_rels_xml(rows: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"{RELS_NS}\">"
    );
    for (id, ty, target) in rows {
        out.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{}\"/>",
            crate::emit::escape_attr_value(target)
        ));
    }
    out.push_str("</Relationships>");
    out.into_bytes()
}

/// `rels_xml` with one relationship's `Target` replaced, every other byte
/// kept -- how a copied part is re-pointed at its own copy.
fn retarget_relationship(rels_xml: &[u8], rid: &str, target: &str) -> Result<Vec<u8>, EditError> {
    let tree = RawTree::parse(rels_xml, &XmlLimits::default())?;
    let RawKind::Element { children, .. } = &tree.root().kind else {
        return Ok(rels_xml.to_vec());
    };
    let row = children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { attrs, .. }
            if attrs.iter().any(|a| a.name == b"Id" && a.value_raw == rid.as_bytes()))
    });
    Ok(match row {
        Some(node) => crate::emit::part_with_rewritten_attrs(
            &tree,
            node,
            &[(
                b"Target" as &[u8],
                crate::emit::AttrEdit::Set(crate::emit::escape_attr_value(target).into_bytes()),
            )],
        ),
        None => rels_xml.to_vec(),
    })
}

/// Notes text as `a:p` elements, one per line. A blank line is an empty
/// paragraph, so the text reads back with its blank lines intact.
fn notes_paragraphs_xml(text: &str, a: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::new();
    for line in text.split('\n') {
        if line.is_empty() {
            out.push_str(&format!("<{a}p/>"));
        } else {
            out.push_str(&format!(
                "<{a}p><{a}r><{a}t>{}</{a}t></{a}r></{a}p>",
                crate::emit::escape_attr_value(line)
            ));
        }
    }
    out
}

/// `prefix` followed by a colon, or nothing for the default namespace.
fn qualify(prefix: &str) -> String {
    if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}:")
    }
}

/// The notes body placeholder on a notes slide: the `p:sp` whose
/// `p:ph@type` is `body`.
fn notes_body_shape(tree: &RawTree) -> Option<usize> {
    let c_sld = find_child_by_local_name(tree, tree.root_index(), b"cSld")?;
    let sp_tree = find_child_by_local_name(tree, c_sld, b"spTree")?;
    let RawKind::Element { children, .. } = &tree.node(sp_tree).kind else {
        return None;
    };
    children.iter().copied().find(|&sp| {
        let is_sp = matches!(&tree.node(sp).kind, RawKind::Element { name, .. } if local_name(name) == b"sp");
        is_sp
            && find_child_by_local_name(tree, sp, b"nvSpPr")
                .and_then(|nv| find_child_by_local_name(tree, nv, b"nvPr"))
                .and_then(|nv_pr| find_child_by_local_name(tree, nv_pr, b"ph"))
                .and_then(|ph| attr_by_local(tree, ph, b"type"))
                .as_deref()
                == Some("body")
    })
}

/// **Read a notes slide's speaker notes**: the text of its body
/// placeholder, one line per paragraph, or `None` when it has none.
///
/// A line break inside a paragraph (`a:br`) reads as a new line too, so
/// written back it becomes a paragraph of its own -- the one thing that
/// does not survive a read-and-write round trip.
#[must_use]
pub fn read_notes_text(tree: &RawTree) -> Option<String> {
    let sp = notes_body_shape(tree)?;
    let tx_body = find_child_by_local_name(tree, sp, b"txBody")?;
    let RawKind::Element { children, .. } = &tree.node(tx_body).kind else {
        return None;
    };
    let mut lines = Vec::new();
    for &p in children {
        if !matches!(&tree.node(p).kind, RawKind::Element { name, .. } if local_name(name) == b"p") {
            continue;
        }
        let mut line = String::new();
        collect_paragraph_text(tree, p, &mut line);
        lines.push(line);
    }
    Some(lines.join("\n"))
}

fn collect_paragraph_text(tree: &RawTree, node: usize, out: &mut String) {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return;
    };
    for &c in children {
        let RawKind::Element { name, .. } = &tree.node(c).kind else {
            continue;
        };
        match local_name(name) {
            b"r" | b"fld" => {
                if let Some(t) = find_child_by_local_name(tree, c, b"t") {
                    if let RawKind::Element { children, .. } = &tree.node(t).kind {
                        for &text in children {
                            let raw = tree.bytes(tree.node(text).span);
                            match &tree.node(text).kind {
                                RawKind::Text | RawKind::Ref => {
                                    out.push_str(&xenon_xml::text::attr_value(raw).unwrap_or_default());
                                }
                                RawKind::CData => {
                                    let s = String::from_utf8_lossy(raw);
                                    out.push_str(
                                        s.trim_start_matches("<![CDATA[").trim_end_matches("]]>"),
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            b"br" => out.push('\n'),
            _ => {}
        }
    }
}

/// A notes slide's bytes with its body placeholder's paragraphs replaced
/// by `text` -- the placeholder's `a:bodyPr`/`a:lstStyle` kept, every other
/// shape on the page (the slide image, a slide number) untouched. A page
/// with no body placeholder gains one.
fn notes_with_text(tree: &RawTree, text: &str) -> Vec<u8> {
    let a = qualify(&root_ns_prefix(tree, crate::lift::NS_DML).unwrap_or_else(|| "a".to_string()));
    let p = qualify(&root_ns_prefix(tree, NS_PML).unwrap_or_else(|| "p".to_string()));
    let mut paras = notes_paragraphs_xml(text, &a);
    if paras.is_empty() {
        paras = format!("<{a}p/>");
    }

    if let Some(sp) = notes_body_shape(tree) {
        if let Some(tx_body) = find_child_by_local_name(tree, sp, b"txBody") {
            let keep = |local: &[u8]| {
                find_child_by_local_name(tree, tx_body, local)
                    .map(|n| String::from_utf8_lossy(tree.bytes(tree.node(n).span)).into_owned())
            };
            let body_pr = keep(b"bodyPr").unwrap_or_else(|| format!("<{a}bodyPr/>"));
            let lst_style = keep(b"lstStyle").unwrap_or_default();
            let RawKind::Element { name, start_tag, empty_form, .. } = &tree.node(tx_body).kind else {
                return tree.src().to_vec();
            };
            let tag = tree.bytes(*start_tag);
            let open = if *empty_form {
                tag.strip_suffix(b"/>").unwrap_or(tag).trim_ascii_end()
            } else {
                tag.strip_suffix(b">").unwrap_or(tag)
            };
            let mut new = open.to_vec();
            new.push(b'>');
            new.extend_from_slice(body_pr.as_bytes());
            new.extend_from_slice(lst_style.as_bytes());
            new.extend_from_slice(paras.as_bytes());
            new.extend_from_slice(b"</");
            new.extend_from_slice(name);
            new.push(b'>');
            return splice_node(tree, tx_body, &new);
        }
        // A body placeholder with no text body: give it one, after its
        // shape properties, where CT_Shape puts it.
        let after = find_child_by_local_name(tree, sp, b"spPr")
            .map_or_else(|| tree.node(sp).span.end, |n| tree.node(n).span.end);
        let tx = format!("<{p}txBody><{a}bodyPr/><{a}lstStyle/>{paras}</{p}txBody>");
        return splice_at(tree.src(), after, after, tx.as_bytes());
    }

    // No body placeholder at all: append one as the last shape.
    let Some(sp_tree) = find_child_by_local_name(tree, tree.root_index(), b"cSld")
        .and_then(|c| find_child_by_local_name(tree, c, b"spTree"))
    else {
        return tree.src().to_vec();
    };
    let next_id = max_cnvpr_id_in(tree, sp_tree).saturating_add(1);
    let sp = format!(
        "<{p}sp><{p}nvSpPr><{p}cNvPr id=\"{next_id}\" name=\"Notes Placeholder {next_id}\"/>\
         <{p}cNvSpPr><{a}spLocks noGrp=\"1\"/></{p}cNvSpPr><{p}nvPr><{p}ph type=\"body\" idx=\"1\"/></{p}nvPr>\
         </{p}nvSpPr><{p}spPr/><{p}txBody><{a}bodyPr/><{a}lstStyle/>{paras}</{p}txBody></{p}sp>"
    );
    append_last_child(tree, sp_tree, sp.as_bytes())
}

/// The highest `cNvPr@id` anywhere under `node`.
fn max_cnvpr_id_in(tree: &RawTree, node: usize) -> u32 {
    let mut max = 1;
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if let RawKind::Element { name, children, .. } = &tree.node(n).kind {
            if local_name(name) == b"cNvPr" {
                if let Some(id) = attr_by_local(tree, n, b"id").and_then(|v| v.parse::<u32>().ok()) {
                    max = max.max(id);
                }
            }
            stack.extend(children.iter().copied());
        }
    }
    max
}

/// A fresh notes slide holding `text`: the slide-image placeholder and the
/// notes body placeholder, as PowerPoint's own notes pages have, both
/// taking their position from the notes master.
fn new_notes_slide_xml(text: &str) -> Vec<u8> {
    let paras = notes_paragraphs_xml(text, "a:");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<p:notes {PML_PART_NS}>\
         <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/>\
         </p:nvGrpSpPr><p:grpSpPr/>\
         <p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide Image Placeholder 1\"/><p:cNvSpPr>\
         <a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr>\
         <p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>\
         <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes Placeholder 2\"/><p:cNvSpPr>\
         <a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr>\
         </p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp>\
         </p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"
    )
    .into_bytes()
}

/// A minimal notes master: the slide image and the notes body on a
/// portrait page, the theme's own colours, and a notes text style of 12 pt
/// in the theme's body font at five indent levels.
///
/// Laid out where PowerPoint lays its own out (asked of PowerPoint: give a
/// slide notes in a deck that had none, save, read the notes master): the
/// body at (685800, 4400550) sized 5486400 x 3600450 on the 6858000 x
/// 9144000 notes page, and the slide image in the band above it, fitted to
/// the deck's own aspect ratio -- PowerPoint's exact box for a 16:9 deck.
/// Headers, footers, the date and the page number are left out: they are
/// optional, and a deck that wants them can add them in PowerPoint.
fn new_notes_master_xml(slide_cx: i64, slide_cy: i64) -> Vec<u8> {
    let (box_x, box_y, box_w, box_h) = (685_800_i64, 1_143_000_i64, 5_486_400_i64, 3_086_100_i64);
    let (w, h) = if slide_cx > 0 && slide_cy > 0 && box_w * slide_cy > box_h * slide_cx {
        (box_h * slide_cx / slide_cy, box_h)
    } else if slide_cx > 0 && slide_cy > 0 {
        (box_w, box_w * slide_cy / slide_cx)
    } else {
        (box_w, box_h)
    };
    let (x, y) = (box_x + (box_w - w) / 2, box_y + (box_h - h) / 2);
    let mut levels = String::new();
    for level in 1..=5 {
        levels.push_str(&format!(
            "<a:lvl{level}pPr marL=\"{}\" algn=\"l\" defTabSz=\"914400\" rtl=\"0\" eaLnBrk=\"1\" \
             latinLnBrk=\"0\" hangingPunct=\"1\"><a:defRPr sz=\"1200\" kern=\"1200\"><a:solidFill>\
             <a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/>\
             <a:ea typeface=\"+mn-ea\"/><a:cs typeface=\"+mn-cs\"/></a:defRPr></a:lvl{level}pPr>",
            (level - 1) * 457_200
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<p:notesMaster {PML_PART_NS}>\
         <p:cSld><p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg><p:spTree>\
         <p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>\
         <p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide Image Placeholder 1\"/><p:cNvSpPr>\
         <a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr>\
         <p:ph type=\"sldImg\" idx=\"2\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/>\
         <a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/>\
         <a:ln w=\"12700\"><a:solidFill><a:prstClr val=\"black\"/></a:solidFill></a:ln></p:spPr></p:sp>\
         <p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes Placeholder 2\"/><p:cNvSpPr>\
         <a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" sz=\"quarter\" idx=\"3\"/></p:nvPr>\
         </p:nvSpPr><p:spPr><a:xfrm><a:off x=\"685800\" y=\"4400550\"/><a:ext cx=\"5486400\" cy=\"3600450\"/>\
         </a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr><p:txBody>\
         <a:bodyPr vert=\"horz\" lIns=\"91440\" tIns=\"45720\" rIns=\"91440\" bIns=\"45720\" rtlCol=\"0\"/>\
         <a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></p:txBody></p:sp></p:spTree></p:cSld>\
         <p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" \
         accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" \
         folHlink=\"folHlink\"/><p:notesStyle>{levels}</p:notesStyle></p:notesMaster>"
    )
    .into_bytes()
}

/// The theme a new notes master should share: the presentation's own, or
/// failing that its first slide master's -- PowerPoint gives a new notes
/// master a byte-for-byte copy of the deck's theme.
fn deck_theme_part(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    pres_rows: &[rels::RawRel],
) -> Result<Option<String>, EditError> {
    if let Some((_, theme)) = rel_of_type(pres_rows, PRES_PART, "/theme") {
        return Ok(Some(theme));
    }
    let Some((_, master)) = rel_of_type(pres_rows, PRES_PART, "/slideMaster") else {
        return Ok(None);
    };
    let master_rows = rels_rows_of(pptx_bytes, inventory, opc_limits, &master)?;
    Ok(rel_of_type(&master_rows, &master, "/theme").map(|(_, p)| p))
}

/// **Set one slide's speaker notes** -- the text of its notes page's body
/// placeholder.
///
/// A slide that already has a notes page keeps it: only the body
/// placeholder's paragraphs are replaced, its own formatting and every
/// other shape on the page untouched. A slide with none gains one, and a
/// deck with no notes master gains that too, built the way PowerPoint
/// builds its own (asked of PowerPoint: give a slide notes in a deck that
/// never had any, save, read the parts back):
///
/// - a notes master with its own theme part, a byte-for-byte copy of the
///   deck's theme, listed in `p:notesMasterIdLst` and related from
///   `presentation.xml`;
/// - a notes slide related to the slide and to the notes master, and
///   related FROM the slide;
/// - a content-type override for each new part.
///
/// Each line of `text` becomes a paragraph. Empty text on a slide that
/// has no notes changes nothing; on a slide that has some, it clears them
/// and keeps the page.
///
/// # Errors
///
/// [`EditError::InvalidNotesText`] for a character XML cannot carry;
/// [`EditError::SlideIndexOutOfRange`] past the end;
/// [`EditError::PresentationHasNoTheme`] when a notes master must be
/// created and the deck has no theme to give it; plus the package-shape
/// errors [`delete_slide_and_reserialize_recording`] documents.
pub fn set_slide_notes_and_reserialize_recording(
    pptx_bytes: &[u8],
    slide_index: u32,
    text: &str,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if contains_illegal_xml_char(text) {
        return Err(EditError::InvalidNotesText { slide_index });
    }
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let parts = read_presentation_parts(pptx_bytes, &inventory, &opc_limits)?;
    let pres_tree = RawTree::parse(&parts.pres_bytes, &xml_limits)?;
    let pres_rels_tree = RawTree::parse(&parts.pres_rels_bytes, &xml_limits)?;
    let sldidlst_node = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(|| EditError::PresentationHasNoSldIdLst {
            part_name: PRES_PART.to_string(),
        })?;
    let entries = slide_entries(&pres_tree, sldidlst_node, &pres_rels_tree)?;
    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
    let slide = entries
        .get(slide_index as usize)
        .ok_or(EditError::SlideIndexOutOfRange {
            index: slide_index,
            count,
        })?;
    let slide_part = slide.part_name.clone();

    // ---- A notes page already: replace its text and stop.
    let slide_rows = rels_rows_of(pptx_bytes, &inventory, &opc_limits, &slide_part)?;
    if let Some((_, notes_part)) = rel_of_type(&slide_rows, &slide_part, "/notesSlide") {
        let bytes = read_part_opt(pptx_bytes, &inventory, &opc_limits, &notes_part)?
            .ok_or_else(|| EditError::PartNotFound {
                name: notes_part.clone(),
            })?;
        let tree = RawTree::parse(&bytes, &xml_limits)?;
        let new_notes = notes_with_text(&tree, text);
        let final_bytes = reassemble_with_edited_part(
            pptx_bytes,
            &inventory,
            &opc_limits,
            &notes_part,
            &new_notes,
        )?;
        changeset.record_touch(&notes_part, Some("/notes/body".to_string()))?;
        return Ok((final_bytes, changeset));
    }
    if text.is_empty() {
        return Ok((pptx_bytes.to_vec(), changeset));
    }

    // ---- No notes page: create one, and the notes master if need be.
    let mut ct_xml = parts.ct_bytes.clone();
    let mut pres_xml = parts.pres_bytes.clone();
    let mut pres_rels_xml = parts.pres_rels_bytes.clone();
    let mut appended: Vec<(String, Vec<u8>)> = Vec::new();
    let mut pres_changed = false;

    let mut diags = Vec::new();
    let pres_rows = rels::parse_rels_tree(&pres_rels_tree, PRES_PART, &mut diags);
    let existing_master = rel_of_type(&pres_rows, PRES_PART, "/notesMaster")
        .map(|(_, p)| p)
        .filter(|p| find_part_entry(&inventory, p).is_some());
    let master_part = match existing_master {
        Some(master) => master,
        None => {
            let theme_src = deck_theme_part(pptx_bytes, &inventory, &opc_limits, &pres_rows)?
                .ok_or(EditError::PresentationHasNoTheme)?;
            let theme_bytes = read_part_opt(pptx_bytes, &inventory, &opc_limits, &theme_src)?
                .ok_or(EditError::PresentationHasNoTheme)?;
            let master_num = mint_next_part_number(&inventory, "/ppt/notesMasters/notesMaster");
            let theme_num = mint_next_part_number(&inventory, "/ppt/theme/theme");
            let master = format!("/ppt/notesMasters/notesMaster{master_num}.xml");
            let theme = format!("/ppt/theme/theme{theme_num}.xml");

            let (slide_cx, slide_cy) = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldSz")
                .map_or((12_192_000, 6_858_000), |n| {
                    let get = |k: &[u8]| attr_by_local(&pres_tree, n, k).and_then(|v| v.parse().ok());
                    (get(b"cx").unwrap_or(12_192_000), get(b"cy").unwrap_or(6_858_000))
                });
            appended.push((master.trim_start_matches('/').to_string(), new_notes_master_xml(slide_cx, slide_cy)));
            appended.push((
                rels_part_name(&master).trim_start_matches('/').to_string(),
                new_rels_xml(&[("rId1", THEME_REL_TYPE, &relative_target(&master, &theme))]),
            ));
            appended.push((theme.trim_start_matches('/').to_string(), theme_bytes));

            // presentation.xml.rels gains the master, presentation.xml lists it.
            let rid = format!("rId{}", max_numeric_rid(&pres_rows).map_or(1, |m| m.saturating_add(1)));
            pres_rels_xml = rels::append_relationship(
                &pres_rels_tree,
                &rid,
                NOTES_MASTER_REL_TYPE,
                &relative_target(PRES_PART, &master),
            );
            let p = qualify(&root_ns_prefix(&pres_tree, NS_PML).ok_or_else(|| {
                EditError::PresentationMissingNamespaceDeclaration {
                    part_name: PRES_PART.to_string(),
                }
            })?);
            let r = qualify(&root_ns_prefix(&pres_tree, NS_REL).ok_or_else(|| {
                EditError::PresentationMissingNamespaceDeclaration {
                    part_name: PRES_PART.to_string(),
                }
            })?);
            let list = format!("<{p}notesMasterIdLst><{p}notesMasterId {r}id=\"{rid}\"/></{p}notesMasterIdLst>");
            // CT_Presentation: sldMasterIdLst, notesMasterIdLst?, ...
            let anchor = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldMasterIdLst");
            pres_xml = match anchor {
                Some(node) => insert_after_element(&pres_tree, node, list.as_bytes()),
                None => {
                    let at = tree_first_child_start(&pres_tree, pres_tree.root_index());
                    splice_at(pres_tree.src(), at, at, list.as_bytes())
                }
            };
            // `p:notesSz` is required; a deck that omitted it gets
            // PowerPoint's own default portrait page.
            let reparsed = RawTree::parse(&pres_xml, &xml_limits)?;
            if find_child_by_local_name(&reparsed, reparsed.root_index(), b"notesSz").is_none() {
                if let Some(sld_sz) = find_child_by_local_name(&reparsed, reparsed.root_index(), b"sldSz") {
                    let notes_sz = format!("<{p}notesSz cx=\"6858000\" cy=\"9144000\"/>");
                    pres_xml = insert_after_element(&reparsed, sld_sz, notes_sz.as_bytes());
                }
            }
            pres_changed = true;

            let ct_tree = RawTree::parse(&ct_xml, &xml_limits)?;
            ct_xml = content_types::append_override(&ct_tree, &master, NOTES_MASTER_CONTENT_TYPE);
            let ct_tree = RawTree::parse(&ct_xml, &xml_limits)?;
            ct_xml = content_types::append_override(&ct_tree, &theme, THEME_CONTENT_TYPE);

            changeset.record_part_added(master.clone())?;
            changeset.record_part_added(rels_part_name(&master))?;
            changeset.record_part_added(theme.clone())?;
            changeset.record_rel_added("/ppt/_rels/presentation.xml.rels", rid)?;
            changeset.record_touch(PRES_PART, Some("notesMasterIdLst".to_string()))?;
            changeset.record_content_type_changed(master.clone())?;
            changeset.record_content_type_changed(theme)?;
            master
        }
    };

    // The notes slide, related to its slide and to the master.
    let notes_num = mint_next_part_number(&inventory, "/ppt/notesSlides/notesSlide");
    let notes_part = format!("/ppt/notesSlides/notesSlide{notes_num}.xml");
    appended.push((notes_part.trim_start_matches('/').to_string(), new_notes_slide_xml(text)));
    appended.push((
        rels_part_name(&notes_part).trim_start_matches('/').to_string(),
        new_rels_xml(&[
            ("rId1", NOTES_MASTER_REL_TYPE, &relative_target(&notes_part, &master_part)),
            ("rId2", rels::SLIDE_RELATIONSHIP_TYPE, &relative_target(&notes_part, &slide_part)),
        ]),
    ));
    let ct_tree = RawTree::parse(&ct_xml, &xml_limits)?;
    ct_xml = content_types::append_override(&ct_tree, &notes_part, NOTES_SLIDE_CONTENT_TYPE);

    // And the slide relates its notes page.
    let slide_rels = rels_part_name(&slide_part);
    let notes_target = relative_target(&slide_part, &notes_part);
    let slide_rid = format!("rId{}", max_numeric_rid(&slide_rows).map_or(1, |m| m.saturating_add(1)));
    let mut replaced: Vec<(String, Vec<u8>)> = Vec::new();
    match read_part_opt(pptx_bytes, &inventory, &opc_limits, &slide_rels)? {
        Some(bytes) => {
            let tree = RawTree::parse(&bytes, &xml_limits)?;
            replaced.push((
                slide_rels.clone(),
                rels::append_relationship(&tree, &slide_rid, NOTES_SLIDE_REL_TYPE, &notes_target),
            ));
            changeset.record_rel_added(slide_rels.clone(), slide_rid)?;
        }
        None => {
            appended.push((
                slide_rels.trim_start_matches('/').to_string(),
                new_rels_xml(&[(slide_rid.as_str(), NOTES_SLIDE_REL_TYPE, notes_target.as_str())]),
            ));
            changeset.record_part_added(slide_rels.clone())?;
        }
    }

    changeset.record_part_added(notes_part.clone())?;
    changeset.record_part_added(rels_part_name(&notes_part))?;
    changeset.record_content_type_changed(notes_part)?;

    replaced.push(("/[Content_Types].xml".to_string(), ct_xml));
    if pres_changed {
        replaced.push((PRES_PART.to_string(), pres_xml));
        replaced.push(("/ppt/_rels/presentation.xml.rels".to_string(), pres_rels_xml));
    }
    let replaced_refs: Vec<(&str, &[u8])> =
        replaced.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    let appended_refs: Vec<(&str, &[u8])> =
        appended.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    let final_bytes = reassemble_parts(
        pptx_bytes,
        &inventory,
        &opc_limits,
        &replaced_refs,
        &appended_refs,
        &[],
    )?;
    Ok((final_bytes, changeset))
}

/// The byte offset just inside `node`'s start tag: where a first child
/// goes.
fn tree_first_child_start(tree: &RawTree, node: usize) -> usize {
    match &tree.node(node).kind {
        RawKind::Element { start_tag, .. } => start_tag.end,
        _ => tree.node(node).span.start,
    }
}

/// The notes page `slide_part` owns, if any: `(notes part, its rels part
/// if present)`, counted as OWNED only when the notes page's own `slide`
/// relationship points back at `slide_part`. A notes page another slide
/// still points to is shared, and is left alone.
fn owned_notes_page(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    slide_part: &str,
) -> Result<Option<(String, Option<String>)>, EditError> {
    let rows = rels_rows_of(pptx_bytes, inventory, opc_limits, slide_part)?;
    let Some((_, notes)) = rel_of_type(&rows, slide_part, "/notesSlide") else {
        return Ok(None);
    };
    if find_part_entry(inventory, &notes).is_none() {
        return Ok(None);
    }
    let notes_rows = rels_rows_of(pptx_bytes, inventory, opc_limits, &notes)?;
    let back = rel_of_type(&notes_rows, &notes, "/slide").map(|(_, p)| p);
    if back.as_deref() != Some(slide_part) {
        return Ok(None);
    }
    let notes_rels = rels_part_name(&notes);
    let has_rels = find_part_entry(inventory, &notes_rels).is_some();
    Ok(Some((notes, has_rels.then_some(notes_rels))))
}

/// Open one named part and parse it — the three-line preamble every
/// primitive in this module starts with, factored out for the two
/// slide-level ones that need nothing else from it.
fn open_part_tree<'a>(
    pptx_bytes: &'a [u8],
    part_name: &str,
) -> Result<(RawTree, PartInventory, OpcLimits), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let entry = find_part_entry(&inventory, part_name).ok_or_else(|| EditError::PartNotFound {
        name: part_name.to_string(),
    })?;
    let member = read_member_bytes(pptx_bytes, entry, &opc_limits)?;
    let tree = RawTree::parse(&member.bytes, &xml_limits)?;
    let _ = pptx_bytes;
    Ok((tree, inventory, opc_limits))
}

// --------------------------------------------------- shape-adjust edit path

/// Which `a:avLst` guides a preset defines -- **asked of PowerPoint,
/// not recalled.**
///
/// A preset's guide names are whatever `presetShapeDefinitions.xml`
/// says, and the authoritative reader of that file is PowerPoint
/// itself. This table was produced by inserting one of every
/// `msoAutoShapeType`, nudging every adjustment the application
/// reported off its own default (it writes an `a:gd` only for a guide
/// that is NOT at its default), saving, and reading `@prst` and
/// `a:gd@name` back out of the XML -- twice, once nudging up and once
/// down, because an adjustment already at the end of its pin range
/// will not move in one direction. 177 presets answered.
///
/// The four `curvedConnector*` rows come from elsewhere, because
/// `Shapes.AddShape` cannot make a connector: they are
/// `xenon_core::shape_kind`'s own reads, each of which cites the same
/// real `presetShapeDefinitions.xml`.
///
/// **This is an ECMA fact, not a rendering one.** `triangle` has an
/// `adj`; this engine's renderer ignores it and draws a fixed triangle.
/// The op accepts it anyway, because its job is to write a file
/// PowerPoint will honour, and refusing a real handle because our own
/// preview is coarse would be the wrong trade. What the preview does
/// and does not show is the panel's business to disclose.
///
/// **`None` means "not in the table", and is treated as "accept".** The
/// table covers the presets `set_shape_geometry` can produce; a deck
/// may carry any of ECMA's hundreds, and refusing a guide on one nobody
/// has checked would break working documents.
///
/// An EMPTY slice is a positive statement: that preset was checked and
/// has no adjustment handles at all.
///
/// `xenon-core`'s own
/// `the_adjust_guide_table_covers_what_the_renderer_reads` holds this
/// against `shape_kind`'s own reads, which is the only place the two
/// can be compared (this crate sits below that one).
#[must_use]
pub fn preset_adjust_guides(prst: &str) -> Option<&'static [&'static str]> {
    preset_adjust_guides_table(prst)
}

/// The default value of every handle of the presets above that have MORE
/// THAN ONE, in the preset's own order -- `None` for a preset with one
/// handle or none, where a single written guide is already the whole set.
///
/// Needed because PowerPoint writes a multi-handle preset's guides as a
/// complete set and refuses a file where one is missing (see
/// `crate::emit::emit_sp_pr_adjust`). Asked of PowerPoint, not recalled:
/// insert the preset, move ONE handle, save, and the others are saved at
/// their defaults -- `snip2SameRect` 16667 and 0, both arrows 50000 and
/// 50000. The two curved connectors cannot be inserted through COM, so
/// theirs are ECMA's own `presetShapeDefinitions` values (50000 each).
#[must_use]
pub fn preset_adjust_defaults(prst: &str) -> Option<&'static [(&'static str, i32)]> {
    Some(match prst {
        "snip2SameRect" => &[("adj1", 16_667), ("adj2", 0)],
        "leftArrow" | "rightArrow" => &[("adj1", 50_000), ("adj2", 50_000)],
        "curvedConnector4" => &[("adj1", 50_000), ("adj2", 50_000)],
        "curvedConnector5" => &[("adj1", 50_000), ("adj2", 50_000), ("adj3", 50_000)],
        _ => return None,
    })
}

fn preset_adjust_guides_table(prst: &str) -> Option<&'static [&'static str]> {
    Some(match prst {
        "roundRect" | "snip1Rect" | "triangle" | "smileyFace" => &["adj"],
        "snip2SameRect" | "leftArrow" | "rightArrow" => &["adj1", "adj2"],
        "curvedConnector3" => &["adj1"],
        "curvedConnector4" => &["adj1", "adj2"],
        "curvedConnector5" => &["adj1", "adj2", "adj3"],
        // Checked and handle-less. `curvedConnector2` is here on
        // `shape_kind`'s own authority: it "alone has no avLst at all".
        "rect" | "ellipse" | "rtTriangle" | "diamond" | "dodecagon" | "curvedConnector2"
        | "flowChartProcess" | "flowChartDecision" | "flowChartInputOutput"
        | "flowChartConnector" | "flowChartOr" | "flowChartSummingJunction"
        | "flowChartExtract" | "flowChartSort" | "flowChartCollate" | "flowChartMerge"
        | "flowChartOfflineStorage" | "flowChartOffpageConnector" | "flowChartManualInput"
        | "flowChartManualOperation" | "flowChartPreparation" | "flowChartPunchedCard"
        | "flowChartMagneticDisk" => &[],
        _ => return None,
    })
}

/// **Write one shape's adjustment guides** — the yellow handle every
/// editor puts on a rounded rectangle's corner or a smiley's mouth.
///
/// Targets `p:spPr/a:prstGeom/a:avLst` (ECMA-376 §20.1.9.5
/// `CT_GeomGuideList`). Guides this call does not name keep whatever
/// the document had, verbatim — see
/// [`crate::emit::emit_sp_pr_adjust`] for why they are carried as whole
/// elements rather than re-rendered.
///
/// # Errors
///
/// [`EditError::ShapeHasNoPresetGeometry`] for a shape with no
/// `a:prstGeom`; [`EditError::AdjustGuideNotOnPreset`] for a guide its
/// preset does not define; plus the usual lookup, package and XML
/// errors.
pub fn set_shape_adjust_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: AdjustWrite,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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
        // Read the preset off the document rather than asking the
        // caller for it: the caller would have to have read it first,
        // and could be wrong by the time the edit lands.
        let preset = crate::emit::shape_preset_name(&tree, sp_pr.at.node)
            .ok_or(EditError::ShapeHasNoPresetGeometry { shape_id })?;
        if let Some(defined) = preset_adjust_guides(&preset) {
            for (guide, _) in edit.named() {
                if !defined.contains(&guide) {
                    return Err(EditError::AdjustGuideNotOnPreset {
                        shape_id,
                        preset,
                        guide: guide.to_string(),
                        defined,
                    });
                }
            }
        }
    };

    let new_part_bytes =
        emit_edited_part(&tree, &lifted, shape_id, &EditKind::ShapeAdjust { edit }).ok_or_else(
            || EditError::Internal {
                detail: format!(
                    "{part_name}: shape identity resolved during lookup but not during re-emit"
                ),
            },
        )?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    for (guide, _) in edit.named() {
        changeset.record_touch(
            part_name,
            Some(shape_pr_node_path(shape_id, &format!("/geometry/{guide}"))),
        )?;
    }
    Ok((final_bytes, changeset))
}

// ------------------------------------------------- shape-identity edit path

/// **Write one shape's `p:cNvPr` identity attributes** — its name in an
/// editor's selection list (`@name`) and its alt text (`@descr`,
/// `@title`).
///
/// **Mostly not drawn, and not meant to be.** `@descr` is what a screen
/// reader announces for a picture or a diagram; every major editor has a
/// pane for it and a checker that complains when it is missing. `@name`
/// is what the Selection Pane lists. A deck assembled by a tool that
/// writes neither is one nobody can navigate by ear. `@hidden` is the
/// exception: a hidden shape is not drawn at all.
///
/// **Every node kind**, not just `p:sp`: a picture is where alt text
/// matters most, and a group or a picture is as hideable as a shape.
/// ECMA puts the same `p:cNvPr` first inside each kind's own `p:nvXxPr`
/// wrapper, and only that one element is rewritten, so the node's kind
/// never needs to be known.
///
/// # Errors
///
/// The usual lookup, package and XML errors. A shape whose `p:cNvPr`
/// cannot be located yields [`EditError::Internal`] — ECMA makes it a
/// required child, so its absence is malformed input rather than an
/// expected case.
pub fn set_shape_identity_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: IdentityWrite,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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

    let element = find_any_node(&lifted.tree.shapes, shape_id)
        .ok_or(EditError::ShapeNotFound { shape_id })?
        .at()
        .node;
    let missing = || EditError::Internal {
        detail: format!("{part_name}: shape {} has no p:cNvPr", shape_id.to_hex()),
    };
    let nv = first_child_element(&tree, element).ok_or_else(missing)?;
    let cnvpr = first_child_element(&tree, nv)
        .filter(|&c| {
            matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == b"cNvPr")
        })
        .ok_or_else(missing)?;
    let new_cnvpr = crate::emit::cnvpr_with_identity(&tree, cnvpr, &edit);
    let new_part_bytes = splice_node(&tree, cnvpr, &new_cnvpr);

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let mut changeset = ChangeSet::new();
    let local = |node: usize| match &tree.node(node).kind {
        RawKind::Element { name, .. } => String::from_utf8_lossy(local_name(name)).into_owned(),
        _ => String::new(),
    };
    let (kind, wrapper) = (local(element), local(nv));
    let path = |leaf: &str| {
        Some(format!(
            "/{kind}[{}]/{wrapper}/cNvPr{leaf}",
            shape_id.to_hex()
        ))
    };
    if edit.name.is_some() {
        changeset.record_touch(part_name, path("@name"))?;
    }
    if edit.descr.is_some() {
        changeset.record_touch(part_name, path("@descr"))?;
    }
    if edit.title.is_some() {
        changeset.record_touch(part_name, path("@title"))?;
    }
    if edit.hidden.is_some() {
        changeset.record_touch(part_name, path("@hidden"))?;
    }
    Ok((final_bytes, changeset))
}

// --------------------------------------------------- shape-geometry edit path

/// **Change one shape's preset geometry** — the write behind every
/// editor's "Change Shape": the box stays where it is, keeps its size,
/// fill, outline and text, and becomes an ellipse instead of a
/// rectangle.
///
/// Targets `p:spPr`'s own `EG_Geometry` slot (ECMA-376 §20.1.9.18
/// `CT_PresetGeometry2D`), the slot between `a:xfrm` and the fill —
/// [`crate::emit::emit_sp_pr_geometry`] has the placement rules and the
/// reason the new geometry carries an empty `a:avLst`.
///
/// **`preset` is written as given and is NOT validated here.** The
/// caller validates: `xenon_core::transaction` holds the accepted set,
/// because that set is "what this engine's renderer can draw", which is
/// a renderer fact and not a model one. This primitive would otherwise
/// need a second copy of a list that belongs upstream.
///
/// # Errors
///
/// [`EditError::ShapeNotFound`] when `shape_id` names no shape in the
/// part; [`EditError::ShapeHasNoSpPr`] when it has no `p:spPr` to hold
/// a geometry; plus the usual package and XML errors.
pub fn set_shape_geometry_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    preset: String,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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
        shape
            .sp_pr
            .as_ref()
            .ok_or(EditError::ShapeHasNoSpPr { shape_id })?;
    };

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ShapeGeometry { preset },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during lookup but not during re-emit"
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
    // The SLOT, not the tag written into it -- the same naming the
    // fill slot one line over uses, and for the same reason.
    changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/geometry")))?;
    Ok((final_bytes, changeset))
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
    /// New `a:ln@cap` -- how the stroke's two ends are drawn.
    pub cap: Option<LineCapKind>,
    /// New `a:prstDash@val` -- the dash pattern.
    pub dash: Option<DashKind>,
    /// New join choice child -- how two segments meet at a corner.
    pub join: Option<LineJoinKind>,
    /// New `a:headEnd` -- the marker at the line's start.
    pub head_end: Option<LineEndWrite>,
    /// New `a:tailEnd` -- the marker at the line's end.
    pub tail_end: Option<LineEndWrite>,
}

impl ShapeLineEdit {
    /// True when every field is `None` -- no actual change requested.
    fn is_empty(&self) -> bool {
        self.rgb_hex.is_none()
            && self.width_emu.is_none()
            && self.cap.is_none()
            && self.dash.is_none()
            && self.join.is_none()
            && self.head_end.is_none()
            && self.tail_end.is_none()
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
    set_shape_line_and_reserialize_recording(pptx_bytes, part_name, shape_id, line)
        .map(|(bytes, _changeset)| bytes)
}

/// [`set_shape_line_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it touched.
///
/// **One touch per applied field** — colour and width are independent, the
/// same split [`set_run_style_and_reserialize_recording`] makes across its
/// five. A caller that only changed the width and a caller that only
/// changed the colour both rewrote one part.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`set_shape_line_and_reserialize`]'s own — this is that
/// function's body, `NoLineChangeRequested` included.
pub fn set_shape_line_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    line: ShapeLineEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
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
        cap: line.cap,
        dash: line.dash,
        join: line.join,
        head_end: line.head_end,
        tail_end: line.tail_end,
    };
    let w_touched = line.width_emu.is_some();

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ShapeLine { write, w_touched },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during lookup but not during re-emit"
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
    if line.rgb_hex.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln/solidFill")))?;
    }
    if line.width_emu.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln@w")))?;
    }
    if line.cap.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln@cap")))?;
    }
    // The dash and join CHOICES are logged under the name of the SLOT,
    // not of the tag written into it -- a caller reading the log wants
    // "this edit set the join", not to have to know that a round join is
    // spelled `a:round`. The same reason the autofit choice one element
    // over is logged `/autofit`.
    if line.dash.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln/dash")))?;
    }
    if line.join.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln/join")))?;
    }
    if line.head_end.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln/headEnd")))?;
    }
    if line.tail_end.is_some() {
        changeset.record_touch(part_name, Some(shape_pr_node_path(shape_id, "/ln/tailEnd")))?;
    }
    Ok((final_bytes, changeset))
}

// -------------------------------------------------- paragraph-alignment path

/// **Paragraph-alignment WRITE primitive** -- the write-side counterpart of
/// the already-shipped, already-tested READ side
/// (`xenon_core::text::resolve_slide_paragraph_aligns`, `xenon_core::render`'s
/// own `apply_paragraph_alignment`/`justify_line` -- confirmed against
/// `xenon-core/src/render.rs`'s own `"algn"`-tagged doc comments before
/// designing this primitive, so [`AlignKind`] reuses the read side's own
/// `xenon_model::tree::AlignKind` type directly, matching its vocabulary
/// exactly rather than drifting) -- the last missing half of SPEC-01 §16's
/// `a:pPr@algn` row.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part (the same pipeline every other entry point in this
/// module uses), walks its shape tree (at any nesting depth inside zero or
/// more `p:grpSp` ancestors, [`find_shape`]'s own doc comment) to the
/// `p:sp`/`p:cxnSp` identified by `shape_id`, confirms it has a `p:txBody`
/// ([`EditError::ShapeHasNoTextBody`] otherwise), and validates
/// `paragraph_index` against `0..body.paragraphs.len()`
/// ([`EditError::ParagraphIndexOutOfRange`] otherwise) -- a purely
/// READ-ONLY validation walk, mirroring
/// [`insert_paragraph_and_reserialize`]/[`delete_paragraph_and_reserialize`]'s
/// own posture (module doc comment): this primitive never mutates any
/// EXISTING model field either. `align` -- the new target `@algn` value,
/// `None` meaning "remove the attribute entirely, reverting to inherited/
/// default alignment" -- is threaded straight through to
/// [`emit_edited_part`] as [`crate::emit::EditKind::ParagraphAlign`]'s own
/// payload, unchanged; [`crate::emit::emit_paragraph_align`] (that
/// variant's own handler) re-derives "existing `a:pPr` to rebuild" vs.
/// "none at all" by reading [`crate::tree::Paragraph::props`] itself at
/// emit time -- see [`crate::emit::EditKind::ParagraphAlign`]'s own doc
/// comment for why no model mutation is needed here the way
/// [`set_run_style_and_reserialize`]'s own `sz`/`b`/`i`/`u` rebuild needs
/// one.
///
/// When the target paragraph's `a:pPr` is present in the raw XML but
/// [`lift_part`]'s own attribute trial failed on it,
/// [`crate::tree::Paragraph::props`] reads `None` -- indistinguishable,
/// from the lifted model alone, from a genuinely `a:pPr`-less paragraph
/// (that field's own doc comment states the ambiguity plainly).
/// Fresh-inserting a brand-new `<a:pPr algn="..."/>` in that case would
/// produce a second, schema-invalid `a:pPr` sibling to the one already
/// preserved verbatim in the paragraph's own unknown-child bag. This
/// primitive guards against exactly that: when `align` is `Some` and the
/// lifted model says `props: None`, it re-checks the RAW XML directly
/// ([`crate::lift::paragraph_has_ppr_element`]) and fails with
/// [`EditError::ParagraphHasUnparseableProperties`] rather than risk
/// corrupting the output. An `align: None` request never needs this
/// guard: leaving an unparseable-but-preserved `a:pPr` exactly as authored
/// already satisfies "no explicit `@algn` reachable through the typed
/// field" -- there is nothing for this primitive to insert, so nothing
/// can collide.
///
/// # Scope, precisely
///
/// Single attribute, no nested elements, no choice groups -- this
/// primitive reads and writes `a:pPr@algn` alone.
/// [`crate::tree::ParaProps`]'s own other scalar attributes (`@lvl`/
/// `@marL`/`@marR`/`@indent`/`@rtl`/`@defTabSz`) and its spacing/bullet/
/// tab-stop children are untouched, passed through 100% verbatim
/// regardless of which branch this call takes (existing-`a:pPr` rebuild:
/// [`crate::emit::build_para_align_start_tag`]'s own attribute-by-
/// attribute passthrough; fresh insert: nothing else to author onto a
/// brand-new element in the first place).
///
/// # Errors
///
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name`; [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve anywhere in the part's shape tree, at any
/// `p:grpSp` nesting depth; [`EditError::ShapeHasNoTextBody`] when the
/// found shape has no `p:txBody` at all;
/// [`EditError::ParagraphIndexOutOfRange`] when `paragraph_index` is not a
/// valid index into the shape's paragraphs;
/// [`EditError::ParagraphHasUnparseableProperties`] per the guard stated
/// above.
pub fn set_paragraph_alignment_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    align: Option<AlignKind>,
) -> Result<Vec<u8>, EditError> {
    set_paragraph_alignment_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        align,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`set_paragraph_alignment_and_reserialize`]'s own implementation,
/// additionally returning the IO-REQ-22 [`ChangeSet`] declaring what it
/// touched.
///
/// **One touch, and `align: None` still produces it.** Passing `None`
/// REMOVES `a:pPr@algn`, restoring inheritance from the layout/master
/// chain — that is a real, deliberate change to the document, not an
/// absence of one, and a log that stayed silent about it would make a
/// deinherit indistinguishable from a no-op. The node path is the same in
/// both directions because the same attribute slot is what changed.
///
/// No structural record: one existing member rewritten, every other copied
/// through verbatim.
///
/// # Errors
/// Identical to [`set_paragraph_alignment_and_reserialize`]'s own — this is
/// that function's body.
pub fn set_paragraph_alignment_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    align: Option<AlignKind>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    set_paragraph_props_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        ParaPropsEdit {
            align: match align {
                Some(a) => AlignEdit::Set(a),
                None => AlignEdit::Clear,
            },
            ..ParaPropsEdit::default()
        },
    )
}

/// Write any subset of `a:pPr`'s scalar attributes on one paragraph.
///
/// The general form of [`set_paragraph_alignment_and_reserialize_recording`],
/// which is now a thin wrapper over this: `@algn` was the first attribute
/// here to get an op, and when `@lvl`/`@marL`/`@indent`/`@rtl` followed
/// there was no reason for each to re-walk the package, re-lift the part
/// and re-run the same guard separately.
///
/// **Everything this does not name is preserved byte for byte** — the
/// other `a:pPr` attributes, and all of its children (`a:lnSpc`/
/// `a:spcBef`/`a:spcAft`, the bullet choice, `a:tabLst`), which this
/// primitive never reads and never writes.
///
/// # Errors
/// The identity failures [`set_paragraph_alignment_and_reserialize`]
/// documents, plus [`EditError::NoStyleChangeRequested`] for an edit that
/// names no attribute at all, and [`EditError::ParagraphLevelOutOfRange`]
/// for a `level` above ECMA's own 0–8 outline depth.
pub fn set_paragraph_props_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    edit: ParaPropsEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if edit.is_empty() {
        return Err(EditError::NoStyleChangeRequested {
            shape_id,
            paragraph_index,
            run_index: 0,
        });
    }
    // The one attribute here with a range ECMA actually states. Checked
    // before anything is written, so an out-of-range level fails the whole
    // call rather than landing a partial edit -- the same posture
    // `RunStyleEdit::size_centipt` already takes.
    if let Some(level) = edit.level {
        if level > 8 {
            return Err(EditError::ParagraphLevelOutOfRange {
                shape_id,
                paragraph_index,
                level,
            });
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
    // EditError::ParagraphHasUnparseableProperties's own doc comment for
    // why this is needed at all, and set_shape_line_and_reserialize's own
    // identical JIT-scan comment above for why calling this here (rather
    // than inside emit_edited_part's own EditKind::ParagraphAlign handler)
    // is safe and deliberate. Only reached when align is actually Some --
    // a None request is satisfied by leaving whatever a:pPr already
    // exists exactly as authored, so it never needs this guard.
    if edit.needs_an_element()
        && para.props.is_none()
        && crate::lift::paragraph_has_ppr_element(&tree, para.at.node)
    {
        return Err(EditError::ParagraphHasUnparseableProperties {
            shape_id,
            paragraph_index,
        });
    }

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::ParagraphProps {
            paragraph_index,
            // Cloned rather than moved: the ChangeSet records below read
            // `edit` again to say which fields were written, and the
            // struct stopped being `Copy` when it gained an owned bullet
            // typeface.
            edit: edit.clone(),
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: shape identity resolved during validation but not during re-emit"
        ),
    })?;

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    // One touch per attribute this edit actually wrote. `AlignEdit::Clear`
    // produces one too: removing `@algn` restores inheritance, which is a
    // real change to the document, and a log that stayed silent about it
    // would make a deinherit indistinguishable from a no-op.
    let mut changeset = ChangeSet::new();
    let path = |leaf: &str| Some(paragraph_props_node_path(shape_id, paragraph_index, leaf));
    if edit.align != AlignEdit::Untouched {
        changeset.record_touch(part_name, path("@algn"))?;
    }
    if edit.level.is_some() {
        changeset.record_touch(part_name, path("@lvl"))?;
    }
    if edit.margin_l.is_some() {
        changeset.record_touch(part_name, path("@marL"))?;
    }
    if edit.indent.is_some() {
        changeset.record_touch(part_name, path("@indent"))?;
    }
    if edit.rtl.is_some() {
        changeset.record_touch(part_name, path("@rtl"))?;
    }
    // The three spacing CHILDREN. Named with a leading slash, the way
    // every other child-element touch in this module is, so a reader of
    // the log can tell an attribute from an element at a glance.
    if edit.line_spacing.is_some() {
        changeset.record_touch(part_name, path("/lnSpc"))?;
    }
    if edit.space_before.is_some() {
        changeset.record_touch(part_name, path("/spcBef"))?;
    }
    if edit.space_after.is_some() {
        changeset.record_touch(part_name, path("/spcAft"))?;
    }
    // The three bullet-presentation children. `a:buSzPct` and
    // `a:buSzPts` are one slot in ECMA's sequence, so they share one
    // touch under the name of the slot rather than of the tag written
    // into it -- the same reason the autofit choice is logged
    // `/autofit` and not `/normAutofit`.
    if edit.bullet_size.is_some() {
        changeset.record_touch(part_name, path("/buSz"))?;
    }
    if edit.bullet_color.is_some() {
        changeset.record_touch(part_name, path("/buClr"))?;
    }
    if edit.bullet_font.is_some() {
        changeset.record_touch(part_name, path("/buFont"))?;
    }
    Ok((final_bytes, changeset))
}

// ------------------------------------------------------ body-props edit path

/// Write any subset of one shape's `a:bodyPr` scalar attributes —
/// `@anchor`, `@wrap`, and the four text insets.
///
/// **This edits the box, not the text.** Every paragraph, run and
/// character in the shape is passed through byte for byte; so are
/// `a:bodyPr`'s own children (the autofit choice, `a:prstTxWarp`) and any
/// attribute this edit does not name.
///
/// **A shape with no `a:bodyPr` is refused rather than given one.**
/// `CT_TextBody` requires the element, so a text body without one is
/// already malformed, and the right response to a malformed document here
/// is to say so — not to repair it as a side effect of an unrelated edit.
/// [`EditError::ShapeHasNoBodyProps`] names that case specifically.
///
/// # Errors
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name`; [`EditError::ShapeNotFound`] when
/// `shape_id` does not resolve at any `p:grpSp` depth;
/// [`EditError::ShapeHasNoTextBody`] for a shape with no `p:txBody`;
/// [`EditError::ShapeHasNoBodyProps`] per the paragraph above; and
/// [`EditError::NoStyleChangeRequested`] for an edit naming no attribute.
pub fn set_body_props_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    edit: BodyPropsEdit,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if edit.is_empty() {
        return Err(EditError::NoStyleChangeRequested {
            shape_id,
            paragraph_index: 0,
            run_index: 0,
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
    let lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    // Resolved before emitting, so the two "cannot do this" cases are
    // reported as themselves rather than as the emitter's generic
    // Internal "resolved during validation but not during re-emit".
    let shape =
        find_shape(&lifted.tree.shapes, shape_id).ok_or(EditError::ShapeNotFound { shape_id })?;
    let body = shape
        .body
        .as_ref()
        .ok_or(EditError::ShapeHasNoTextBody { shape_id })?;
    if body.body_pr.is_none() {
        return Err(EditError::ShapeHasNoBodyProps { shape_id });
    }

    let new_part_bytes = emit_edited_part(&tree, &lifted, shape_id, &EditKind::BodyProps { edit })
        .ok_or_else(|| EditError::Internal {
            detail: format!(
                "{part_name}: shape identity resolved during validation but not during re-emit"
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
    let path = |leaf: &str| Some(body_props_node_path(shape_id, leaf));
    if edit.anchor.is_some() {
        changeset.record_touch(part_name, path("@anchor"))?;
    }
    if edit.wrap.is_some() {
        changeset.record_touch(part_name, path("@wrap"))?;
    }
    if edit.inset_l.is_some() {
        changeset.record_touch(part_name, path("@lIns"))?;
    }
    if edit.inset_t.is_some() {
        changeset.record_touch(part_name, path("@tIns"))?;
    }
    if edit.inset_r.is_some() {
        changeset.record_touch(part_name, path("@rIns"))?;
    }
    if edit.inset_b.is_some() {
        changeset.record_touch(part_name, path("@bIns"))?;
    }
    if edit.vert.is_some() {
        changeset.record_touch(part_name, path("@vert"))?;
    }
    if edit.num_col.is_some() {
        changeset.record_touch(part_name, path("@numCol"))?;
    }
    if edit.spc_col.is_some() {
        changeset.record_touch(part_name, path("@spcCol"))?;
    }
    if edit.anchor_ctr.is_some() {
        changeset.record_touch(part_name, path("@anchorCtr"))?;
    }
    if edit.autofit.is_some() {
        changeset.record_touch(part_name, path("/autofit"))?;
    }
    Ok((final_bytes, changeset))
}

/// One `a:bodyPr` attribute's ChangeSet node path, the body-properties
/// counterpart of [`paragraph_props_node_path`] one level over.
fn body_props_node_path(shape_id: ObjectId, leaf: &str) -> String {
    format!("/sp[{}]/txBody/bodyPr{leaf}", shape_id.to_hex())
}

// ---------------------------------------------------- shape-shadow edit path

/// One shape's outer-shadow edit request for
/// [`set_shape_shadow_and_reserialize`] -- unlike [`ShapeFillEdit`]'s own
/// two-variant "value vs. explicit none-marker" shape, this type is always
/// wrapped in an `Option` at the call site (`shadow: Option<ShapeShadowEdit>`,
/// not a third `ShapeShadowEdit::None` variant): `a:outerShdw` is `p:spPr`'s
/// own `EG_EffectProperties` slot's only writable content
/// ([`set_shape_shadow_and_reserialize`]'s own "Scope, precisely" section),
/// and unlike `a:noFill` (an explicit, still-WRITTEN ECMA choice), "no
/// shadow" has no ECMA element to write at all -- the slot's own ABSENCE
/// *is* "no shadow", so `None` here means "remove the slot entirely", not
/// "write an explicit empty marker". Every field is required (no `Option`s,
/// no partial-edit combining the way [`ShapeLineEdit`]'s two independently-
/// optional fields work) -- like [`SlideBackgroundEdit`], every `Some` call
/// replaces the ENTIRE `EG_EffectProperties` slot's content wholesale, so
/// there is no meaningful "touch only the color, leave blur alone" partial
/// shape to support, and (matching [`SlideBackgroundEdit`]'s own doc
/// comment) no `is_empty`/`NoChangeRequested` guard either -- calling this
/// function with `Some(_)` OR `None` is itself always the requested change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeShadowEdit {
    /// `a:outerShdw`'s own color choice, `a:srgbClr@val` -- six-hex-digit
    /// RGB, case-insensitive on input ([`parse_rgb_hex`], the identical
    /// validation rule [`ShapeFillEdit::Solid`]/[`ShapeLineEdit::rgb_hex`]
    /// already commit to). Invalid hex fails the whole call with
    /// [`EditError::InvalidShadowColor`].
    pub rgb_hex: String,
    /// `a:srgbClr/a:alpha@val` -- thousandths of a percent (ECMA
    /// `ST_PositiveFixedPercentage`), `0..=100_000` (`100_000` = fully
    /// opaque). Always written (this struct's own doc comment: there is no
    /// independently-optional "leave alpha untouched" case the way
    /// [`ShapeLineEdit::rgb_hex`]/`width_emu` each have). `> 100_000` fails
    /// the whole call with [`EditError::InvalidShadowAlpha`].
    pub alpha_pct1000: u32,
    /// `a:outerShdw@blurRad`, EMU (ECMA `ST_PositiveCoordinate`). Negative
    /// fails the whole call with [`EditError::InvalidShadowBlur`] -- no
    /// narrower upper bound is enforced, matching
    /// [`EditError::InvalidExtent`]/[`EditError::InvalidLineWidth`]'s own
    /// established precedent (each variant's own doc comment carries the
    /// full reasoning).
    pub blur_emu: i64,
    /// `a:outerShdw@dist`, EMU (ECMA `ST_PositiveCoordinate`). Negative
    /// fails the whole call with [`EditError::InvalidShadowDistance`], same
    /// reasoning as [`ShapeShadowEdit::blur_emu`].
    pub dist_emu: i64,
    /// `a:outerShdw@dir`, 60,000ths of a degree (ECMA
    /// `ST_PositiveFixedAngle`, `0..21_600_000`) -- see
    /// [`EditError::InvalidShadowDirection`]'s own doc comment for why this
    /// primitive validates this bound honestly rather than mirroring
    /// [`crate::tree::Xfrm::set_rotation`]'s own unbounded `rot` posture
    /// despite the shared unit. Out-of-range fails the whole call with that
    /// variant.
    pub direction_60kdeg: u32,
}

/// **Shape-shadow write primitive.** See this module's own doc comment for
/// the general "mutate a value, then re-save a valid .pptx" posture every
/// entry point in this module shares. Targets `p:spPr`'s own
/// `EG_EffectProperties` slot (ECMA-376 `CT_ShapeProperties`'s fixed
/// sequence: `xfrm?, (custGeom|prstGeom)?, EG_FillProperties?, ln?,
/// EG_EffectProperties?, scene3d?, sp3d?, extLst?` -- see
/// [`set_shape_fill_and_reserialize`]'s own doc comment for the fuller
/// sequence this is a part of, one slot further along), writing or removing
/// exactly one `a:outerShdw` (`CT_OuterShadowEffect`) wrapped in a fresh
/// `a:effectLst` (`CT_EffectList`) -- the common "drop shadow" case, and the
/// only `EG_EffectProperties` content this primitive ever produces.
///
/// Scope, precisely: one part, one shape, identified by `shape_id` alone
/// (no `paragraph_index`/`run_index` -- a shadow edit never descends into
/// `p:txBody`, the same "shape-level only" reach
/// [`set_shape_fill_and_reserialize`]/[`set_shape_line_and_reserialize`]
/// already establish); the target shape must be a `p:sp`/`p:cxnSp` on the
/// named part's own `p:spTree`, at any nesting depth inside zero or more
/// `p:grpSp` ancestors, the same reach every MUTATE-in-place entry point in
/// this module already has ([`find_shape`]'s own recursive walk). Every
/// `Some(shadow)` call REPLACES the entire `EG_EffectProperties` slot's
/// content wholesale -- any OTHER effect that happened to already be present
/// inside an existing `a:effectLst` (`a:glow`/`a:reflection`/`a:softEdge`/…
/// -- `CT_EffectList`'s own seven other optional children, none of which
/// this crate parses or types at all) is discarded, not merged with; a
/// `None` call removes the slot entirely, including any such content.
/// Stated plainly rather than silently assumed safe (this module's own
/// established honesty posture): a caller wanting to combine this
/// primitive's own shadow with a hand-authored glow/reflection already on
/// the shape should apply this edit FIRST, against a shape with no
/// pre-existing `a:effectLst` at all, if preserving those other effects
/// matters -- once any `a:effectLst` exists, this primitive's own next call
/// against the same shape replaces it wholesale like every other call.
///
/// An existing `a:effectDag` (ECMA's OTHER `EG_EffectProperties` choice, a
/// general effect-composition tree this crate does not parse) is rejected
/// with [`EditError::UnsupportedExistingEffect`] -- checked for both
/// `Some`/`None` requests alike, unlike
/// [`set_shape_line_and_reserialize`]'s own analogous
/// [`EditError::UnsupportedExistingLineFill`] guard (only checked when a
/// color is actually being written): there is no "this specific request
/// never touches that content anyway" case here the way a width-only line
/// edit has, since `Some`/`None` BOTH resolve to a whole-slot write/removal
/// that would destroy an `a:effectDag` this crate cannot understand well
/// enough to judge safe.
///
/// Opens `pptx_bytes` as an OPC container, decompresses and lifts exactly
/// the named part, then calls [`crate::lift::scan_sp_pr_effect`] against the
/// target shape's own `p:spPr` node purely to run the `a:effectDag` reject
/// check above (see [`set_shape_fill_and_reserialize`]'s own doc comment for
/// why this is a throwaway, on-demand scan, never a permanent model field);
/// re-emits via [`emit_edited_part`] with
/// [`crate::emit::EditKind::ShapeShadow`] -- see
/// [`crate::emit::emit_sp_pr_effect`]'s own doc comment for the exact
/// fresh-vs-replace-vs-remove splice mechanics (re-running the identical
/// scan against the same immutable `tree`, safe and deterministic, the same
/// "call it twice" posture every fill/line entry point in this module
/// already establishes).
///
/// # Errors
///
/// [`EditError::InvalidShadowColor`]/[`EditError::InvalidShadowAlpha`]/
/// [`EditError::InvalidShadowBlur`]/[`EditError::InvalidShadowDistance`]/
/// [`EditError::InvalidShadowDirection`] when `shadow` is `Some` and any one
/// field fails its own stated validation ([`ShapeShadowEdit`]'s own doc
/// comment) -- ALL five checked before `pptx_bytes` is even opened, the
/// earliest possible "reject before writing anything" point
/// [`EditError::InvalidRunText`]'s own doc comment already establishes as
/// this module's standing discipline (a stricter, more uniform positioning
/// than [`set_shape_line_and_reserialize`]'s own `width_emu` check, which
/// waits until after the shape is found only because it happens to fall out
/// of that function's own control flow, not by design -- this function has
/// no such constraint, since it never mutates an in-memory typed field
/// step-by-step the way [`set_shape_transform_and_reserialize`] does).
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`]/
/// [`EditError::ShapeNotFound`]/[`EditError::ShapeHasNoSpPr`] for the usual
/// identity-resolution failures (unchanged meaning from every other entry
/// point in this module). [`EditError::UnsupportedExistingEffect`] per this
/// function's own doc comment above.
pub fn set_shape_shadow_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    shadow: Option<ShapeShadowEdit>,
) -> Result<Vec<u8>, EditError> {
    set_shape_shadow_and_reserialize_recording(pptx_bytes, part_name, shape_id, shadow)
        .map(|(bytes, _changeset)| bytes)
}

/// [`set_shape_shadow_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it touched.
///
/// **One touch whether the shadow is written or removed** — `None` removes
/// the outer shadow, which changes the document exactly as much as adding
/// one does.
///
/// No structural record: one existing member rewritten.
///
/// # Errors
/// Identical to [`set_shape_shadow_and_reserialize`]'s own.
pub fn set_shape_shadow_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    shadow: Option<ShapeShadowEdit>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let write = match &shadow {
        None => None,
        Some(edit) => {
            let rgb_hex = match parse_rgb_hex(&edit.rgb_hex) {
                Some(normalized) => rgb_hex_bytes(&normalized),
                None => {
                    return Err(EditError::InvalidShadowColor {
                        shape_id,
                        rgb_hex: edit.rgb_hex.clone(),
                    });
                }
            };
            if edit.alpha_pct1000 > 100_000 {
                return Err(EditError::InvalidShadowAlpha {
                    shape_id,
                    alpha_pct1000: edit.alpha_pct1000,
                });
            }
            if edit.blur_emu < 0 {
                return Err(EditError::InvalidShadowBlur {
                    shape_id,
                    blur_emu: edit.blur_emu,
                });
            }
            if edit.dist_emu < 0 {
                return Err(EditError::InvalidShadowDistance {
                    shape_id,
                    dist_emu: edit.dist_emu,
                });
            }
            if i64::from(edit.direction_60kdeg) >= FULL_CIRCLE_60K_LOCAL {
                return Err(EditError::InvalidShadowDirection {
                    shape_id,
                    direction_60kdeg: edit.direction_60kdeg,
                });
            }
            Some(ShadowWrite {
                rgb_hex,
                alpha_pct1000: edit.alpha_pct1000,
                blur_emu: edit.blur_emu,
                dist_emu: edit.dist_emu,
                direction_60kdeg: edit.direction_60kdeg,
            })
        }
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
        // emit_edited_part's own EditKind::ShapeShadow handler is safe and
        // deliberate.
        let (_, existing_effect_dag) = crate::lift::scan_sp_pr_effect(&tree, sp_pr.at.node);
        if existing_effect_dag.is_some() {
            return Err(EditError::UnsupportedExistingEffect { shape_id });
        }
    };

    let new_part_bytes =
        emit_edited_part(
            &tree,
            &lifted,
            shape_id,
            &EditKind::ShapeEffects {
                shadow: match write {
                    Some(w) => ShadowEdit::Set(w),
                    None => ShadowEdit::Clear,
                },
                // This op speaks only to the shadow. It used to rebuild
                // `a:effectLst` from scratch, which silently dropped any
                // other effect the shape carried; `Untouched` is what
                // stops that.
                soft_edge: SoftEdgeEdit::Untouched,
            },
        )
        .ok_or_else(
            || EditError::Internal {
                detail: format!(
                    "{part_name}: shape identity resolved during lookup but not during re-emit"
                ),
            },
        )?;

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
        Some(shape_pr_node_path(shape_id, "/effectLst/outerShdw")),
    )?;
    Ok((final_bytes, changeset))
}

// ------------------------------------------------------- title-placeholder path

/// OPC convention (ECMA-376 Part 2 / ISO-29500-2, "Relationships Markup"):
/// a part's own relationships live at `{part's own directory}/_rels/
/// {part's own file name}.rels` -- e.g. `/ppt/slides/slide1.xml` ->
/// `/ppt/slides/_rels/slide1.xml.rels`. No existing helper in this crate
/// computes this FORWARD direction (owner name -> rels-part name);
/// `xenon_model::package`'s own private `rels_owner` goes the opposite way
/// (rels-part name -> owner) and is not `pub(crate)` besides -- confirmed
/// by reading it before writing this, not assumed reusable.
fn rels_part_name(part_name: &str) -> String {
    match part_name.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part_name}.rels"),
    }
}

/// Relationship-type URI leaf [`resolve_slide_layout_part_name`] matches
/// on -- both the Transitional and Strict URI bases share this leaf
/// segment (ISO/IEC-29500 Strict changes only the host+path prefix, never
/// the leaf name -- the identical fact [`rels::OFFICE_DOCUMENT_TYPE`]/
/// [`rels::OFFICE_DOCUMENT_TYPE_STRICT`]'s own doc comments already state
/// for the officeDocument relationship). A suffix match rather than two
/// full URI constants for the same reason `xenon_core::render`'s own
/// `SLIDE_LAYOUT_REL_SUFFIX` already does the identical slide-to-layout
/// lookup one layer up -- that constant cannot be reused directly from
/// this crate (SPEC-02's layering: `xenon-core` sits ABOVE `xenon-model`,
/// never the reverse), so this is a deliberate, minimal, same-value local
/// copy, not a rediscovery of a different fact.
const SLIDE_LAYOUT_REL_SUFFIX: &str = "/slideLayout";

/// Resolve `slide_part_name`'s own `slideLayout` relationship to a real
/// part name present in `inventory` -- step 1 of
/// [`add_title_and_reserialize`]'s own precondition (its own doc comment).
/// Reads `slide_part_name`'s own `.rels` part ([`rels_part_name`]) and,
/// from it, the first relationship row whose `Type` ends in
/// [`SLIDE_LAYOUT_REL_SUFFIX`] ([`rels::parse_rels_tree`] -- the same
/// low-level, single-rels-part parse [`rels::RelGraph`]'s own
/// `build_graph` is itself built from, used directly here rather than
/// through that full graph: this call needs exactly one edge on exactly
/// one rels part, not the whole package's own cross-part cycle/duplicate-
/// id analysis `build_graph` additionally performs), then
/// [`rels::resolve_target`] to turn its `Target` into a normalized part
/// name. Every sub-step that can fail collapses to
/// [`EditError::SlideLayoutNotFound`] -- see that variant's own doc
/// comment for exactly which sub-failures it covers, and why a real
/// container/XML-parse failure reading the `.rels` part instead surfaces
/// as [`EditError::Container`]/[`EditError::Xml`] (via `?`, unchanged,
/// generic meaning).
fn resolve_slide_layout_part_name(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    xml_limits: &XmlLimits,
    slide_part_name: &str,
) -> Result<String, EditError> {
    let not_found = || EditError::SlideLayoutNotFound {
        part_name: slide_part_name.to_string(),
    };

    let rels_name = rels_part_name(slide_part_name);
    let rels_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(rels_name.as_str()))
        .ok_or_else(not_found)?;
    let rels_member = read_member_bytes(pptx_bytes, rels_entry, opc_limits)?;
    let rels_tree = RawTree::parse(&rels_member.bytes, xml_limits)?;

    let mut diags = Vec::new();
    let rows = rels::parse_rels_tree(&rels_tree, slide_part_name, &mut diags);
    let target_raw = rows
        .iter()
        .find(|r| {
            r.mode == rels::RelMode::Internal && r.type_uri.ends_with(SLIDE_LAYOUT_REL_SUFFIX)
        })
        .map(|r| r.target_raw.as_str())
        .ok_or_else(not_found)?;
    rels::resolve_target(slide_part_name, target_raw).ok_or_else(not_found)
}

/// Step 2 of [`add_title_and_reserialize`]'s own precondition (its own doc
/// comment): resolve `slide_part_name`'s own layout
/// ([`resolve_slide_layout_part_name`]), read/parse/lift it, and confirm
/// its top-level `p:spTree` has at least one shape carrying
/// `p:nvSpPr/p:nvPr/p:ph[@type="title"]` (exact-string match -- see
/// [`add_title_and_reserialize`]'s own "Scope, precisely" section for why
/// `ctrTitle` -- LR-REQ-23's own type-equivalence PEER of `title`,
/// `xenon_layout::placeholder::types_equivalent`'s own doc comment -- is a
/// deliberately separate, out-of-v1-scope case, not folded in here).
/// Read-only: every part this function opens is only ever consulted, never
/// written back -- [`add_title_and_reserialize`]'s own reassembly step
/// only ever substitutes `slide_part_name`'s own bytes, so a successful
/// call here has zero effect on the bytes that whole primitive returns,
/// only on whether it proceeds at all.
/// The two `p:ph@type` spellings a title placeholder can carry, in the
/// order [`ensure_layout_has_title_placeholder`] prefers them.
///
/// **`ctrTitle` is not an exotic variant.** ECMA's `ST_PlaceholderType`
/// lists `title` and `ctrTitle` (the "Title Slide" layout's centred title)
/// as separate values, and LR-REQ-23 treats `{title, ctrTitle}` as one
/// type-equivalence class for inheritance. Measured across the 185 decks in
/// `Test_Examples/pptx`, `slideLayout1.xml` carries a plain `title` in 20
/// and ONLY `ctrTitle` in 120 -- so matching `title` alone refused about
/// two thirds of real first layouts, and (because a new slide inherits
/// slide 1's layout) usually refused a freshly added slide too.
///
/// This is deliberately NOT a re-derivation of LR-REQ-23's full
/// idx-first-then-type-equivalence matcher, which `xenon-layout` owns and
/// SPEC-02's layering puts out of reach from this crate. It is two literals
/// and an order of preference, which is all this primitive needs.
pub(crate) const TITLE_PH_TYPES: [&str; 2] = ["title", "ctrTitle"];

/// Whether a shape is a title placeholder of either accepted spelling.
fn is_title_placeholder(node: &ShapeNode) -> Option<&'static str> {
    let ShapeNode::Shape(s) = node else {
        return None;
    };
    let ph_type = s.ph.as_ref()?.ph_type.as_deref()?;
    TITLE_PH_TYPES.into_iter().find(|t| *t == ph_type)
}

fn ensure_layout_has_title_placeholder(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    xml_limits: &XmlLimits,
    slide_part_name: &str,
) -> Result<&'static str, EditError> {
    let layout_part_name = resolve_slide_layout_part_name(
        pptx_bytes,
        inventory,
        opc_limits,
        xml_limits,
        slide_part_name,
    )?;

    let not_found = || EditError::SlideLayoutNotFound {
        part_name: slide_part_name.to_string(),
    };
    let layout_entry = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(layout_part_name.as_str()))
        .ok_or_else(not_found)?;
    let layout_member = read_member_bytes(pptx_bytes, layout_entry, opc_limits)?;
    let layout_tree = RawTree::parse(&layout_member.bytes, xml_limits)?;
    let mut diags = Vec::new();
    let layout_lifted =
        lift_part(&layout_tree, &layout_part_name, &mut diags)?.ok_or_else(not_found)?;

    // The layout's OWN spelling is returned, not just a yes/no, because the
    // slide's new placeholder has to carry the same one for inheritance to
    // bind: a `ctrTitle` layout placeholder positions a `ctrTitle` slide
    // placeholder, and a mismatched pair inherits nothing.
    let found = layout_lifted
        .tree
        .shapes
        .iter()
        .find_map(is_title_placeholder);

    if let Some(ph_type) = found {
        Ok(ph_type)
    } else {
        Err(EditError::LayoutHasNoTitlePlaceholder {
            part_name: slide_part_name.to_string(),
            layout_part_name,
        })
    }
}

/// Another CREATE-family entry point in this module, alongside
/// [`add_shape_and_reserialize`] -- the "title-placeholder convenience"
/// stage of that function's own "three-stage plan" doc comment (bare
/// shape insertion, a title-placeholder convenience, a whole-new-slide
/// primitive). Unlike [`add_shape_and_reserialize`], the shape this
/// function inserts is not caller-positioned at all: a TITLE PLACEHOLDER
/// (`<p:ph type="title"/>`) authored with NO `a:xfrm` -- the real,
/// structural distinction a real PowerPoint-authored title carries against
/// a plain text box, and the whole reason this is its own primitive rather
/// than a call to [`add_shape_and_reserialize`] with different text:
/// position/size come from the slide's own `slideLayout`/`slideMaster`
/// chain at RENDER time (`xenon_layout::scene::resolve_scene_with_chain`'s
/// own placeholder-inheritance walk), never authored on the slide shape
/// itself.
///
/// Reads (never writes) up to THREE parts to decide what to write to the
/// ONE part it ever actually changes (`part_name` itself, unchanged
/// meaning from every other entry point in this module) -- a genuinely new
/// shape for this module (every earlier entry point reads/writes exactly
/// one part):
///
/// 1. `part_name` itself -- opened, decompressed, and lifted the same way
///    every other entry point in this module already does.
/// 2. `part_name`'s own `.rels` part, to find its `slideLayout`
///    relationship ([`resolve_slide_layout_part_name`]).
/// 3. The resolved layout part, to confirm it actually HAS a title
///    placeholder to inherit from ([`ensure_layout_has_title_placeholder`])
///    -- checked and enforced BEFORE this function ever synthesizes a
///    placeholder with nothing in the chain to inherit from;
///    [`EditError::LayoutHasNoTitlePlaceholder`] otherwise, never a
///    silently-mispositioned placeholder (REL-REQ-5: reject a nonsensical
///    request cleanly, never fabricate a substitute position -- the same
///    posture [`EditError::InvalidExtent`]'s own doc comment already takes
///    for its own out-of-range value, applied here to an absent
///    INHERITANCE target instead of an invalid literal one).
///
/// This precondition is checked UNCONDITIONALLY -- even on the "slide
/// already has its own title" branch below, whose own text-only edit
/// creates no NEW inheritance dependency. A conditional check (layout
/// required only on the create branch) was considered and rejected: it
/// would make this primitive's own contract branch-dependent and harder to
/// state plainly, and a slide whose own title placeholder's layout has no
/// title concept at all is already in an unusual state this primitive
/// would rather refuse outright than touch further -- the same
/// conservative "reject rather than proceed against a structurally
/// doubtful state" posture [`EditError::ShapeHasNoSpPr`]/
/// [`EditError::UngroupGroupHasNoXfrm`]'s own doc comments already take.
///
/// **"Already has a title" -- update in place, not a duplicate (decision,
/// documented as asked for):** if `part_name`'s own TOP-LEVEL `p:spTree`
/// already has a shape carrying `p:ph[@type="title"]` (found by the same
/// exact-string match [`ensure_layout_has_title_placeholder`] uses one
/// level up -- see this function's own "Scope, precisely" section for why
/// this is narrower than `xenon_layout::placeholder`'s own idx-first-then-
/// type-equivalence LR-REQ-23 matching), this call REPLACES that shape's
/// own `p:txBody` wholesale with `text`
/// ([`crate::emit::emit_shape_with_replaced_txbody`]) rather than
/// inserting a second, duplicate title. Rejected alternative, stated
/// honestly: erroring out (an `AlreadyHasTitle`-style variant) instead.
/// Update-in-place was chosen because (a) ECMA-376 places no cardinality
/// limit on `p:ph@type="title"` shapes the way it does on, say, `a:p`
/// within `p:txBody` (`minOccurs="1"`), but real PowerPoint itself
/// enforces "exactly one title" as an AUTHORING-TOOL convention, not a
/// schema rule -- silently letting a second title placeholder accumulate
/// on repeated calls would produce a technically-valid but never-real-
/// world-seen document shape; (b) the natural caller of a convenience
/// primitive named "add title" calling it twice almost always means "set/
/// change the title", the identical intent
/// [`set_slide_background_and_reserialize`]'s own "every call replaces
/// `p:bg`'s entire content wholesale" convention already commits to one
/// schema sibling over; erroring on the second call would make this
/// primitive strictly less convenient than composing
/// [`set_run_text_and_reserialize`] by hand, defeating its own purpose.
/// The replaced shape's own EXISTING [`ObjectId`] is returned (unchanged
/// identity -- no new shape was created), not a freshly-minted one.
///
/// Otherwise (no existing title placeholder), this function hand-
/// synthesizes a fresh `<p:sp>`
/// ([`crate::emit::synthesize_new_title_placeholder_xml`]) carrying a
/// freshly-minted `p:cNvPr@id` ([`mint_next_cnvpr_id`], the same minting
/// rule [`add_shape_and_reserialize`] already uses) and appends it as
/// `part_name`'s own `p:spTree`'s new LAST top-level child
/// ([`crate::emit::emit_part_with_appended_shape`] -- reused directly,
/// unchanged, the same append mechanism [`add_shape_and_reserialize`]
/// itself uses), returning the newly-minted shape's own [`ObjectId`]
/// alongside the new package bytes, the same "caller has nothing to
/// address until this call returns" shape [`add_shape_and_reserialize`]'s
/// own doc comment already establishes for its own CREATE primitive.
///
/// # Scope, precisely (v1 boundaries, stated plainly)
///
/// - **Both title spellings, `title` and `ctrTitle`** ([`TITLE_PH_TYPES`]),
///   matched by exact string on the layout's own placeholder and on the
///   slide's. The layout's spelling is what the synthesized slide
///   placeholder carries, because inheritance binds by type: a `ctrTitle`
///   layout placeholder positions a `ctrTitle` slide placeholder and
///   nothing else.
///
///   This is still NOT `xenon_layout::placeholder`'s own LR-REQ-23
///   idx-first-then-type-equivalence matcher, which SPEC-02's layering
///   puts out of reach from this crate (`xenon-layout` depends on
///   `xenon-model`, never the reverse). It is two literals and an order of
///   preference, which is what this primitive actually needs.
///
///   **Why the second literal was worth adding, measured.** Across the 185
///   real decks in `Test_Examples/pptx`, `slideLayout1.xml` carries a plain
///   `title` in 20 and ONLY `ctrTitle` in 120. Matching `title` alone
///   refused about two thirds of real first layouts -- and since
///   `add_slide_and_reserialize` gives a new slide slide 1's layout, a
///   freshly added slide usually could not take a title either. With both
///   spellings the count of decks whose first layout can take a title goes
///   from 20 to 140.
/// - **No `idx`-based matching at all.** A title placeholder conventionally
///   carries no `idx` (confirmed against `corpus/00_smoke/one-title.pptx`'s
///   own layout AND slide, and against
///   `xenon_layout::placeholder::match_placeholder_shape`'s own idx-vs-
///   absent distinction, before writing this); an authored deck that
///   unusually puts an `idx` on a title-typed placeholder still matches
///   here (this function never inspects `idx` either direction), a
///   deliberately looser rule than LR-REQ-23's own idx-first primacy.
/// - **Top-level insertion/lookup only**, the identical reach every
///   top-level-scoped entry point in this module already states (e.g.
///   [`duplicate_shape_and_reserialize`]'s own doc comment) -- ECMA-376
///   places placeholders as direct `p:spTree` children only, never nested
///   in a `p:grpSp`, so this is the FULL reach the format itself allows,
///   not an arbitrary narrowing.
/// - **No style/fill/line/geometry on a freshly-created placeholder** --
///   narrower even than [`add_shape_and_reserialize`]'s own "bare
///   `p:spPr`, nothing else" boundary: here `p:spPr` itself is completely
///   empty, not even `a:prstGeom` -- a real PowerPoint-authored title
///   placeholder with no direct position override carries no `p:spPr`
///   content at all.
/// - **At most one paragraph, one run, of plain text**, unstyled -- same
///   "layer [`set_run_style_and_reserialize`] on top afterward" posture
///   [`add_shape_and_reserialize`]'s own doc comment already states.
///
/// # Errors
///
/// [`EditError::InvalidTitleText`] when `text` contains an XML-illegal
/// character, checked before `pptx_bytes` is even opened (this module's
/// standing earliest-possible-rejection discipline).
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` itself (unchanged meaning from every
/// other entry point in this module). [`EditError::SlideLayoutNotFound`]/
/// [`EditError::LayoutHasNoTitlePlaceholder`] per this function's own
/// precondition, above.
pub fn add_title_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    text: String,
) -> Result<(Vec<u8>, ObjectId), EditError> {
    add_title_and_reserialize_recording(pptx_bytes, part_name, text)
        .map(|(bytes, title_id, _changeset)| (bytes, title_id))
}

/// [`add_title_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// One content touch naming the created title shape — the same record
/// [`add_shape_and_reserialize_recording`] makes, because this is the same
/// kind of change: one new `p:spTree` child, one part rewritten, no package
/// member added.
///
/// # Errors
/// Identical to [`add_title_and_reserialize`]'s own.
pub fn add_title_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    text: String,
) -> Result<(Vec<u8>, ObjectId, ChangeSet), EditError> {
    if contains_illegal_xml_char(&text) {
        return Err(EditError::InvalidTitleText);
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

    let layout_ph_type = ensure_layout_has_title_placeholder(
        pptx_bytes,
        &inventory,
        &opc_limits,
        &xml_limits,
        part_name,
    )?;

    let existing = lifted
        .tree
        .shapes
        .iter()
        .enumerate()
        .find_map(|(idx, node)| match node {
            // Either spelling: a slide whose title placeholder is
            // `ctrTitle` already HAS a title, and appending a second one
            // would leave two overlapping placeholders bound to the same
            // layout slot.
            ShapeNode::Shape(s) if is_title_placeholder(node).is_some() => Some((idx, s)),
            _ => None,
        });

    let (new_part_bytes, shape_id) = match existing {
        Some((idx, shape)) => {
            let shape_id = shape.id;
            let new_txbody_bytes = synthesize_new_txbody_xml(&text);
            let new_shape_bytes = emit_shape_with_replaced_txbody(&tree, shape, new_txbody_bytes);
            let new_part_bytes =
                emit_part_with_replaced_top_level_shape(&tree, &lifted, idx, new_shape_bytes);
            (new_part_bytes, shape_id)
        }
        None => {
            let minted_id = mint_next_cnvpr_id(&lifted.tree.shapes);
            let new_shape_bytes =
                synthesize_new_title_placeholder_xml(minted_id, layout_ph_type, &text);
            let new_part_bytes = emit_part_with_appended_shape(&tree, &lifted, new_shape_bytes);
            (new_part_bytes, ObjectId::derive_shape(part_name, minted_id))
        }
    };

    let final_bytes = reassemble_with_edited_part(
        pptx_bytes,
        &inventory,
        &opc_limits,
        part_name,
        &new_part_bytes,
    )?;

    let created = shape_id;
    let mut changeset = ChangeSet::new();
    changeset.record_touch(part_name, Some(added_shape_node_path(created)))?;
    Ok((final_bytes, created, changeset))
}

// ----------------------------------------------------- new-slide path

/// [`add_slide_and_reserialize`]'s own fixed bootstrap slide body -- the
/// exact bytes of `corpus/00_smoke/minimal.pptx`'s own real
/// `ppt/slides/slide1.xml` (its own only slide, and confirmed
/// byte-identical to `corpus/00_smoke/three-slides.pptx`'s own
/// `ppt/slides/slide1.xml` too -- both read directly, byte for byte,
/// before writing this constant, not guessed): a `p:sld` with a
/// completely empty `p:spTree` (just the required `p:nvGrpSpPr`/
/// `p:grpSpPr` shell, no shapes at all) and a `p:clrMapOvr/
/// a:masterClrMapping` inheriting the slide master's own color map -- the
/// smallest real, schema-valid, PowerPoint-authored empty slide this
/// engine's own checked-in corpus has. `tests/edit_add_slide.rs`'s own
/// `new_slide_bootstrap_matches_the_real_minimal_pptx_fixture_exactly`
/// test re-reads that same fixture at test time and asserts byte equality
/// against this constant, so any future transcription drift is caught
/// automatically, not merely claimed correct here.
const NEW_SLIDE_BOOTSTRAP_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld>
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
    </p:spTree>
  </p:cSld>
  <p:clrMapOvr>
    <a:masterClrMapping/>
  </p:clrMapOvr>
</p:sld>
"#;

/// [`add_slide_and_reserialize`]'s own fixed content-type string for a
/// slide part -- must stay in sync with `crate::package::ROLE_CONTENT_TYPES`'s
/// own private `"slide"` row (that table is private to `package`, so this
/// is an independently-duplicated copy of the same ECMA-fixed string, not
/// a shared symbol -- the same small-fixed-constant duplication posture
/// `xenon_model::emit::underline_kind_str`'s own doc comment already takes
/// elsewhere in this crate).
const SLIDE_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";

/// **This module's biggest, most novel primitive**: every entry point
/// above this one touches exactly ONE existing part (this module's own
/// top-of-file doc comment, [`add_slide_and_reserialize`]'s own paragraph
/// there). This one touches FIVE at once -- see that paragraph for the
/// full architectural picture; this doc comment covers the algorithm and
/// v1 scope.
///
/// Algorithm, in order:
///
/// 1. **New part-name allocation**: [`mint_next_slide_number`] scans every
///    currently-inventoried `ppt/slides/slideN.xml` member and mints
///    `max(N) + 1` (never `count + 1` -- see that function's own doc
///    comment).
/// 2. **presentation.xml**: [`find_child_by_local_name`] locates
///    `p:sldIdLst` among the root's own direct children
///    ([`EditError::PresentationHasNoSldIdLst`] if absent -- v1 scope,
///    stated plainly, see that variant's own doc comment);
///    [`max_sldid`] mints the new `p:sldId@id` (`max + 1`, or `256` --
///    ECMA-376's own convention, real-world observed -- when
///    `p:sldIdLst` is present but genuinely empty); [`root_ns_prefix`]
///    resolves this file's OWN chosen prefix for the presentationml and
///    relationships namespaces (never hardcoded `"p"`/`"r"` --
///    [`EditError::PresentationMissingNamespaceDeclaration`] if either is
///    undeclared).
/// 3. **presentation.xml.rels**: reuses [`rels::parse_rels_tree`] (this
///    crate's own existing read-side rels-row parser) to scan every
///    existing `Relationship@Id` and mint the next `rIdN` (this part's own
///    independent id space -- relationship ids are scoped per-part, never
///    global, ECMA-376's own construction).
/// 4. **`[Content_Types].xml`**: read and parsed, ready for
///    [`content_types::append_override`] below.
/// 5. **`/ppt/slides/_rels/slide1.xml.rels`**: v1 always reuses SLIDE 1's
///    own `slideLayout` relationship (never a caller-chosen layout --
///    stated out-of-scope plainly, this module's own top-of-file doc
///    comment) -- its `Type`/`Target` attribute values are read out
///    **verbatim** (already-escaped raw bytes, [`rels::RawRel`]'s own
///    doc comment) and reused byte-for-byte in the brand-new slide's own
///    `.rels` file, needing no re-escaping at all
///    ([`EditError::Slide1HasNoLayoutRelationship`] if slide 1 itself has
///    none).
/// 6. Every changed/new part's bytes are built:
///    [`append_last_child`] splices the new `p:sldId` into
///    `p:sldIdLst`; [`rels::append_relationship`] splices the new
///    `Relationship` into `presentation.xml.rels`;
///    [`content_types::append_override`] splices the new `Override` into
///    `[Content_Types].xml`; the brand-new slide's own two parts are
///    built from scratch ([`NEW_SLIDE_BOOTSTRAP_XML`] verbatim, and a
///    freshly-formatted `.rels` file around the verbatim-copied layout
///    relationship).
/// 7. [`reassemble_with_new_slide`] reassembles the whole package.
///
/// # Scope, precisely (v1 boundaries -- stated plainly, matching every
/// other entry point's own "narrower than the full addressable surface"
/// posture)
///
/// - **No parameters beyond `pptx_bytes`.** Three real decisions are
///   fixed, not caller-chosen: the new slide always reuses SLIDE 1's own
///   layout; the new `p:sldId` is always APPENDED at the end of
///   `p:sldIdLst` (never inserted at a caller-chosen position); the new
///   slide's own content is always [`NEW_SLIDE_BOOTSTRAP_XML`] (no initial
///   shapes/text at all -- a caller wanting content composes
///   [`add_shape_and_reserialize`]/[`insert_paragraph_and_reserialize`] on
///   top of the returned part name afterward, the same "layer an existing
///   primitive on top" composability this module's own doc comment
///   already promises throughout).
/// - **`p:sldIdLst` must already exist** on `presentation.xml`'s own root
///   -- this primitive never synthesizes one from nothing (ECMA makes it
///   optional; every real deck this primitive is actually for -- one that
///   already has a slide to add another one alongside -- already has a
///   real one). See [`EditError::PresentationHasNoSldIdLst`]'s own doc
///   comment.
/// - **Namespace-prefix-aware, not namespace-URI-agnostic**: this
///   function reads the file's own `xmlns`/`xmlns:*` declarations rather
///   than hardcoding `"p"`/`"r"`, but does not defend against the
///   (vanishingly unlikely, never observed) case of the relationships
///   namespace declared as the UNPREFIXED DEFAULT namespace on
///   `p:presentation`'s own root while the numeric `p:sldId@id` attribute
///   also stays unprefixed -- a real file doing this would already
///   collide `id`/`r:id` into the same bare attribute name on every
///   OTHER `r:id`-bearing element it has too, so this is believed
///   unreachable in practice, flagged here rather than silently assumed
///   impossible.
///
/// # Errors
///
/// [`EditError::PartNotFound`] if `/ppt/presentation.xml`,
/// `/ppt/_rels/presentation.xml.rels`, `/[Content_Types].xml`, or
/// `/ppt/slides/_rels/slide1.xml.rels` is missing;
/// [`EditError::PresentationHasNoSldIdLst`]/
/// [`EditError::PresentationMissingNamespaceDeclaration`]/
/// [`EditError::Slide1HasNoLayoutRelationship`] for the three v1-boundary
/// checks above; [`EditError::NewPartNameCollision`] for the defensive,
/// believed-unreachable freshly-minted-name-collision guard (see that
/// variant's own doc comment).
pub fn add_slide_and_reserialize(pptx_bytes: &[u8]) -> Result<(Vec<u8>, String), EditError> {
    add_slide_and_reserialize_recording(pptx_bytes)
        .map(|(bytes, part_name, _changeset)| (bytes, part_name))
}

/// [`add_slide_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it added and
/// touched — see this module's "ChangeSet recording (IO-REQ-22)" section
/// for the full scope statement.
///
/// This is the only entry point in this module that changes the package's
/// PART SET at all, so it is the only one whose declaration exercises the
/// structural half of [`ChangeSet`]. Seven records, in the order the
/// function's own numbered steps produce the facts they name:
///
/// 1. `PartAdded` — the new `/ppt/slides/slideN.xml` (step 1's minted name)
/// 2. `PartAdded` — its own `/ppt/slides/_rels/slideN.xml.rels`
/// 3. `Touch` on `/ppt/presentation.xml` naming the minted `p:sldId@id`
///    (step 2)
/// 4. `RelAdded` on `/ppt/_rels/presentation.xml.rels` naming the minted
///    `r:id` (step 3)
/// 5. `Touch` on that same `.rels` part (step 3)
/// 6. `ContentTypeChanged` naming the new slide's own override key (step 4)
/// 7. `Touch` on `/[Content_Types].xml` (step 4)
///
/// **Why both a structural record and a touch for the rels part and for
/// `[Content_Types].xml`.** `ChangeSet::covers_part_content_change`
/// deliberately does NOT let a `RelAdded`/`ContentTypeChanged` record
/// explain a raw content delta on any part (see that method's own
/// exhaustive `match`, and `xenon_opc::changeset`'s own test
/// `rel_and_content_type_records_do_not_cover_unrelated_part_content_changes`):
/// those two variants name a semantic edge/key, not the bytes of whatever
/// part happens to store it. Both parts really do change bytes here, so
/// both need their own touch as well — omitting either one leaves a
/// genuine unexplained delta at the container layer, which is exactly the
/// zero-silent-loss failure IO-A4 step 6 exists to catch. The pair is not
/// redundancy: the structural record says *what edge/key changed*, the
/// touch says *whose bytes moved*.
///
/// Every value in records 1-6 is minted during this call from the input
/// package's own current state (`mint_next_slide_number`, `max_sldid`,
/// `max_numeric_rid`) — none of them is knowable from the arguments, which
/// are only `pptx_bytes`.
///
/// # Errors
/// Identical to [`add_slide_and_reserialize`]'s own — this is that
/// function's body.
pub fn add_slide_and_reserialize_recording(
    pptx_bytes: &[u8],
) -> Result<(Vec<u8>, String, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;

    // ---- 1. New part-name allocation.
    let slide_num = mint_next_slide_number(&inventory);
    let new_slide_part = format!("/ppt/slides/slide{slide_num}.xml");
    let new_slide_member = format!("ppt/slides/slide{slide_num}.xml");
    let new_slide_rels_member = format!("ppt/slides/_rels/slide{slide_num}.xml.rels");
    if inventory.contains_member(&new_slide_member)
        || inventory.contains_member(&new_slide_rels_member)
    {
        return Err(EditError::NewPartNameCollision {
            name: new_slide_part,
        });
    }
    // IO-REQ-22 records 1-2 (this function's own doc comment): the two
    // freshly minted part names, recorded here rather than at the end so
    // the declaration is built from each fact at the point this function
    // decides it. Both are written in OPC part-name lookup form
    // (leading `/`), the form `MemberEntry::part_name` produces and
    // therefore the only form `xenon_opc::package_loss` can match against
    // -- NOT the bare ZIP member name these two locals otherwise carry.
    let new_slide_rels_part = format!("/{new_slide_rels_member}");
    changeset.record_part_added(new_slide_part.clone())?;
    changeset.record_part_added(new_slide_rels_part)?;

    // ---- 2. presentation.xml: locate p:sldIdLst, mint the new p:sldId,
    // resolve this file's own namespace-prefix convention.
    let pres_entry = find_part_entry(&inventory, "/ppt/presentation.xml").ok_or_else(|| {
        EditError::PartNotFound {
            name: "/ppt/presentation.xml".to_string(),
        }
    })?;
    let pres_member = read_member_bytes(pptx_bytes, pres_entry, &opc_limits)?;
    let pres_tree = RawTree::parse(&pres_member.bytes, &xml_limits)?;
    let sldidlst_node = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(|| EditError::PresentationHasNoSldIdLst {
        part_name: "/ppt/presentation.xml".to_string(),
    })?;
    let new_sldid = max_sldid(&pres_tree, sldidlst_node).map_or(256, |m| m.saturating_add(1));
    let p_prefix = root_ns_prefix(&pres_tree, NS_PML).ok_or_else(|| {
        EditError::PresentationMissingNamespaceDeclaration {
            part_name: "/ppt/presentation.xml".to_string(),
        }
    })?;
    let r_prefix = root_ns_prefix(&pres_tree, NS_REL).ok_or_else(|| {
        EditError::PresentationMissingNamespaceDeclaration {
            part_name: "/ppt/presentation.xml".to_string(),
        }
    })?;
    // IO-REQ-22 record 3: the one node under presentation.xml that gains a
    // child, named with the `p:sldId@id` value actually minted above.
    changeset.record_touch(
        "/ppt/presentation.xml",
        Some(format!("sldIdLst/sldId({new_sldid})")),
    )?;

    // ---- 3. presentation.xml.rels: mint the new rId (this part's own
    // independent id space).
    let pres_rels_entry = find_part_entry(&inventory, "/ppt/_rels/presentation.xml.rels")
        .ok_or_else(|| EditError::PartNotFound {
            name: "/ppt/_rels/presentation.xml.rels".to_string(),
        })?;
    let pres_rels_member = read_member_bytes(pptx_bytes, pres_rels_entry, &opc_limits)?;
    let pres_rels_tree = RawTree::parse(&pres_rels_member.bytes, &xml_limits)?;
    let mut diags = Vec::new();
    let pres_rels_rows =
        rels::parse_rels_tree(&pres_rels_tree, "/ppt/presentation.xml", &mut diags);
    let new_pres_rid = max_numeric_rid(&pres_rels_rows).map_or(1, |m| m.saturating_add(1));
    let new_pres_rid_str = format!("rId{new_pres_rid}");
    // IO-REQ-22 records 4-5: the semantic edge (which `r:id` appeared, on
    // which part's rel set) AND the byte-level touch on the `.rels` part
    // that stores it -- see this function's own doc comment for why a
    // `RelAdded` alone cannot explain that part's content delta.
    changeset.record_rel_added(
        "/ppt/_rels/presentation.xml.rels",
        new_pres_rid_str.as_str(),
    )?;
    changeset.record_touch(
        "/ppt/_rels/presentation.xml.rels",
        Some(format!("Relationships/Relationship({new_pres_rid_str})")),
    )?;

    // ---- 4. [Content_Types].xml.
    let ct_entry = find_part_entry(&inventory, "/[Content_Types].xml").ok_or_else(|| {
        EditError::PartNotFound {
            name: "/[Content_Types].xml".to_string(),
        }
    })?;
    let ct_member = read_member_bytes(pptx_bytes, ct_entry, &opc_limits)?;
    let ct_tree = RawTree::parse(&ct_member.bytes, &xml_limits)?;
    // IO-REQ-22 records 6-7: the content-type key that changed, and the
    // touch on the part that stores it (same pairing reasoning as records
    // 4-5 above).
    changeset.record_content_type_changed(new_slide_part.as_str())?;
    changeset.record_touch(
        "/[Content_Types].xml",
        Some(format!("Types/Override({new_slide_part})")),
    )?;

    // ---- 5. slide1.xml.rels: reuse slide 1's own slideLayout relationship
    // verbatim (v1 boundary: always slide 1 -- this module's own doc
    // comment).
    let slide1_rels_entry = find_part_entry(&inventory, "/ppt/slides/_rels/slide1.xml.rels")
        .ok_or_else(|| EditError::PartNotFound {
            name: "/ppt/slides/_rels/slide1.xml.rels".to_string(),
        })?;
    let slide1_rels_member = read_member_bytes(pptx_bytes, slide1_rels_entry, &opc_limits)?;
    let slide1_rels_tree = RawTree::parse(&slide1_rels_member.bytes, &xml_limits)?;
    let slide1_rels_rows =
        rels::parse_rels_tree(&slide1_rels_tree, "/ppt/slides/slide1.xml", &mut diags);
    let layout_rel = slide1_rels_rows
        .iter()
        .find(|r| r.type_uri.rsplit('/').next() == Some("slideLayout"))
        .ok_or(EditError::Slide1HasNoLayoutRelationship)?;

    // ---- 6. Build every new/changed part's bytes.
    let sldid_tag = if p_prefix.is_empty() {
        "sldId".to_string()
    } else {
        format!("{p_prefix}:sldId")
    };
    let rid_attr = if r_prefix.is_empty() {
        "id".to_string()
    } else {
        format!("{r_prefix}:id")
    };
    // "\n    " (4-space indent): cosmetic only, matching p:sldIdLst's own
    // real one-p:sldId-per-line indent depth in every corpus/00_smoke
    // fixture (one level deeper than presentation.xml.rels'/
    // [Content_Types].xml's own 2-space rows, since p:sldIdLst itself
    // already sits one level inside p:presentation) -- see
    // rels::append_relationship's own doc comment for why this is purely
    // cosmetic, never required for well-formedness.
    let sldid_elem =
        format!("\n    <{sldid_tag} id=\"{new_sldid}\" {rid_attr}=\"{new_pres_rid_str}\"/>");
    let new_pres_xml = append_last_child(&pres_tree, sldidlst_node, sldid_elem.as_bytes());

    let new_pres_rels_xml = rels::append_relationship(
        &pres_rels_tree,
        &new_pres_rid_str,
        rels::SLIDE_RELATIONSHIP_TYPE,
        &format!("slides/slide{slide_num}.xml"),
    );

    let new_ct_xml = content_types::append_override(&ct_tree, &new_slide_part, SLIDE_CONTENT_TYPE);

    let new_slide_rels_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n  \
         <Relationship Id=\"rId1\" Type=\"{}\" Target=\"{}\"/>\n\
         </Relationships>\n",
        layout_rel.type_uri, layout_rel.target_raw
    );

    // ---- 7. Reassemble.
    let final_bytes = reassemble_with_new_slide(
        pptx_bytes,
        &inventory,
        &opc_limits,
        [
            ("/ppt/presentation.xml", new_pres_xml.as_slice()),
            (
                "/ppt/_rels/presentation.xml.rels",
                new_pres_rels_xml.as_slice(),
            ),
            ("/[Content_Types].xml", new_ct_xml.as_slice()),
        ],
        [
            (
                new_slide_rels_member.as_str(),
                new_slide_rels_xml.as_bytes(),
            ),
            (new_slide_member.as_str(), NEW_SLIDE_BOOTSTRAP_XML),
        ],
    )?;

    Ok((final_bytes, new_slide_part, changeset))
}

/// The next unused `/ppt/slides/slideN.xml` part-name number: `max(N) + 1`
/// among every CURRENTLY-INVENTORIED `ppt/slides/slideN.xml` member (never
/// `count + 1` -- a deck could have gaps from a prior delete-slide
/// operation once one exists, the exact same "gaps are real, count+1 would
/// risk colliding with a surviving higher id" reasoning
/// [`mint_next_cnvpr_id`]'s own doc comment already gives for shape ids,
/// applied here to slide PART NAMES instead). Scans `inventory` directly
/// (ZIP member names via [`MemberEntry::part_name`]), not `p:sldIdLst` --
/// a deliberately different scan from [`max_sldid`]'s own: a slide part
/// can exist in the package without (yet) being linked into `p:sldIdLst`
/// at all (this function's own output, on every call PRIOR to this one's
/// own caller reassembling the package, is proof of that), so the two
/// numbering spaces (slide PART names vs. `p:sldId@id` VALUES) are
/// independent and must be scanned independently -- conflating them could
/// silently skip a legitimate part-name slot or collide with an orphaned
/// one. Returns `1` when no `ppt/slides/slideN.xml` member exists at all
/// (a package with zero slide parts -- degenerate, but handled rather than
/// panicking, REL-REQ-5).
fn mint_next_slide_number(inventory: &PartInventory) -> u32 {
    let mut max: Option<u32> = None;
    for member in &inventory.members {
        let Some(name) = member.part_name() else {
            continue;
        };
        let Some(rest) = name.strip_prefix("/ppt/slides/slide") else {
            continue;
        };
        let Some(digits) = rest.strip_suffix(".xml") else {
            continue;
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(n) = digits.parse::<u32>() {
            max = Some(max.map_or(n, |m| m.max(n)));
        }
    }
    max.map_or(1, |m| m.saturating_add(1))
}

/// Part lookup by lookup-form name against `inventory` -- the same
/// `.find(|m| m.part_name().as_deref() == Some(name))` pattern every
/// other entry point in this module already inlines once each; factored
/// out here since [`add_slide_and_reserialize`] alone needs it four times
/// (`presentation.xml`, its own `.rels`, `[Content_Types].xml`, and
/// `slide1.xml.rels`) -- the same "factor out once >= 2 call sites need
/// the identical lookup" precedent [`reassemble_with_edited_part`]'s own
/// doc comment already states for itself.
fn find_part_entry<'a>(inventory: &'a PartInventory, name: &str) -> Option<&'a MemberEntry> {
    inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(name))
}

/// Find the first direct child of `parent` whose local name (bytes after
/// the last `:` in its own tag name, prefix stripped) equals `local` --
/// used to locate `p:sldIdLst` among `presentation.xml`'s own root
/// children. Matched by LOCAL NAME only, the same simple, deliberately
/// non-namespace-resolving match `xenon_model::rels`/
/// `xenon_model::content_types`'s own `local_name` helpers already use for
/// OPC/presentation-level infrastructure elements -- **not**
/// `xenon_model::lift`'s own heavier `NsIndex`/`Family` true-namespace
/// resolution. Reasonable here for the same reason it already is in those
/// two modules: a real-world `p:presentation` element declares exactly one
/// namespace alias for the presentationml namespace and uses it
/// consistently throughout the one part, so a colon-stripped local-name
/// match is unambiguous in practice, and this function only ever needs to
/// locate ONE specific, well-known element, not resolve arbitrary
/// DrawingML content the way `xenon_model::lift` genuinely must.
fn find_child_by_local_name(tree: &RawTree, parent: usize, local: &[u8]) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(parent).kind else {
        return None;
    };
    children.iter().copied().find(|&c| {
        matches!(&tree.node(c).kind, RawKind::Element { name, .. } if local_name(name) == local)
    })
}

/// Element-local name: bytes after the last `:` (prefix stripped) --
/// independently duplicated from `xenon_model::rels`/
/// `xenon_model::content_types`'s own identical private helpers (a third
/// copy, not a shared one -- the same "small fixed helper, independently
/// duplicated per module" posture `xenon_model::emit::underline_kind_str`'s
/// own doc comment already takes elsewhere in this crate).
fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().rposition(|&b| b == b':') {
        Some(colon) => name.get(colon + 1..).unwrap_or(b""),
        None => name,
    }
}

/// Highest existing `p:sldId@id` numeric value among `sldidlst_node`'s own
/// `p:sldId` children, or `None` when it has none (either genuinely empty,
/// or every child's own `id` is absent/unparseable) -- this primitive's
/// own minimal, single-purpose scan. Deliberately NOT
/// `crate::lift::lift_presentation`, which mines the WHOLE presentation
/// part (slide size, master ids, notes-master id, the full `r:id`
/// namespace-family resolution) -- none of which this primitive needs,
/// and mining it would still leave this function needing its own separate
/// walk anyway, since [`crate::tree::LiftedPresentation`] does not expose
/// `p:sldIdLst`'s own node index at all (`p:sldId@id` is a bare,
/// unprefixed attribute -- always literally named `id`, no namespace
/// alias ever renames it -- so no namespace-family resolution is needed
/// to read it correctly, unlike `r:id`, see [`root_ns_prefix`]'s own doc
/// comment for where that same file's `r:id` convention IS resolved
/// properly).
fn max_sldid(tree: &RawTree, sldidlst_node: usize) -> Option<u32> {
    let RawKind::Element { children, .. } = &tree.node(sldidlst_node).kind else {
        return None;
    };
    let mut max: Option<u32> = None;
    for &child in children {
        let RawKind::Element { name, attrs, .. } = &tree.node(child).kind else {
            continue;
        };
        if local_name(name) != b"sldId" {
            continue;
        }
        let Some(id) = attrs
            .iter()
            .find(|a| a.name == b"id")
            .and_then(|a| core::str::from_utf8(&a.value_raw).ok())
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        max = Some(max.map_or(id, |m| m.max(id)));
    }
    max
}

/// The prefix a `xmlns`/`xmlns:*` declaration on `tree`'s own ROOT element
/// binds to one of `candidates` (always [`NS_PML`]/[`NS_REL`]'s own
/// `[Transitional, Strict]` pair at the one real call site) -- `Some("")`
/// for the unprefixed DEFAULT namespace (`xmlns="…"`, no colon at all),
/// `Some(prefix)` for a `xmlns:prefix="…"` declaration, `None` when
/// neither spelling is declared on the root at all. Used instead of
/// hardcoding `"p"`/`"r"` so [`add_slide_and_reserialize`]'s own freshly
/// authored `p:sldId`/`r:id` stay consistent with whatever alias THIS
/// file actually chose -- see [`EditError::PresentationMissingNamespaceDeclaration`]'s
/// own doc comment for why an absent declaration is a hard error rather
/// than a guessed fallback (REL-REQ-5: never fabricate a substitute).
fn root_ns_prefix(tree: &RawTree, candidates: &[&[u8]]) -> Option<String> {
    tree.root_ns_decls().into_iter().find_map(|a| {
        if !candidates.contains(&a.value_raw.as_slice()) {
            return None;
        }
        if a.name == b"xmlns" {
            return Some(String::new());
        }
        let prefix = a.name.strip_prefix(b"xmlns:")?;
        core::str::from_utf8(prefix).ok().map(str::to_string)
    })
}

/// Highest existing numeric suffix among `rows`' own `Relationship@Id`
/// values matching the canonical `"rId" + digits` convention (ECMA-376's
/// own real-world observed convention -- every writer this engine has
/// ever seen, PowerPoint/LibreOffice/python-pptx alike, uses exactly this
/// shape), or `None` when no row matches it at all. An id NOT matching
/// this convention (a custom non-numeric relationship id, legal per OPC's
/// own `ST_RelationshipId` -- any `xsd:ID` token -- but never actually
/// observed in this engine's own corpus) is simply ignored when computing
/// the floor, the same tolerant "best-effort against a real-world
/// convention, not the full legal grammar" posture this crate's read side
/// already takes in several places (e.g. [`parse_rgb_hex`]'s own six-hex-
/// digit acceptance, narrower than every legal CSS color spelling).
fn max_numeric_rid(rows: &[rels::RawRel]) -> Option<u32> {
    rows.iter()
        .filter_map(|r| r.id.strip_prefix("rId"))
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|s| s.parse::<u32>().ok())
        .max()
}

/// Splice `insert_bytes` in as a new LAST child of the element at
/// `elem_node`, operating directly on `tree`'s own original whole-document
/// byte buffer at a single insertion offset rather than reconstructing the
/// document level by level -- the identical technique (and identical
/// reasoning) as `crate::content_types`/`crate::rels`'s own private
/// copies of this same function (independently duplicated a third time
/// here rather than newly shared across modules -- see either of their
/// own doc comments for the full explanation); correct here for the exact
/// same reason: `p:sldIdLst` has no lifted/typed model in this crate, so a
/// plain "one new child appended at the end" edit has nothing to merge or
/// re-anchor.
fn append_last_child(tree: &RawTree, elem_node: usize, insert_bytes: &[u8]) -> Vec<u8> {
    let src = tree.src();
    let RawKind::Element {
        start_tag,
        end_tag,
        empty_form,
        name,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Unreachable on any node index this function is ever handed (its
        // one caller always passes a node index resolved by
        // `find_child_by_local_name`, which only ever returns element
        // indices) -- total rather than panicking (REL-REQ-5).
        return src.to_vec();
    };
    if *empty_form {
        let tag_bytes = tree.bytes(*start_tag);
        let close_at = start_tag.start + tag_bytes.len().saturating_sub(2);
        let mut out = Vec::with_capacity(src.len() + insert_bytes.len() + name.len() + 3);
        out.extend_from_slice(&src[..close_at]);
        out.push(b'>');
        out.extend_from_slice(insert_bytes);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
        out.extend_from_slice(&src[start_tag.start + tag_bytes.len()..]);
        out
    } else {
        let end = end_tag.unwrap_or(*start_tag);
        // Trim trailing whitespace-only bytes off the "before" slice
        // (e.g. the "\n  " every real fixture authors right before its
        // own closing tag) and let them follow `insert_bytes` instead of
        // precede it -- purely a relocation of already-present bytes
        // (nothing fabricated, nothing dropped), but it means
        // `insert_bytes`' own leading `"\n    "` (see
        // `add_slide_and_reserialize`'s own `sldid_elem` comment) lands
        // directly after the PREVIOUS `p:sldId`'s own closing `/>` rather
        // than after an orphaned blank line, so the appended row reads as
        // a normally-indented line, and the ORIGINAL pre-closing-tag
        // whitespace still ends up exactly where it always was:
        // immediately before the closing tag.
        let trimmed_end = {
            let mut i = end.start;
            while i > start_tag.end && src[i - 1].is_ascii_whitespace() {
                i -= 1;
            }
            i
        };
        let mut out = Vec::with_capacity(src.len() + insert_bytes.len());
        out.extend_from_slice(&src[..trimmed_end]);
        out.extend_from_slice(insert_bytes);
        out.extend_from_slice(&src[trimmed_end..]);
        out
    }
}

/// Reassemble a whole `.pptx` ZIP for [`add_slide_and_reserialize`]: THREE
/// existing parts rewritten (`replaced`, each a `(part name, new bytes)`
/// pair), TWO brand-new parts appended (`appended`, each a `(ZIP member
/// name -- no leading slash, new bytes)` pair, in document order per
/// `xenon_opc::writer`'s own pinned member-order rule -- this function's
/// own chosen order, the new slide's own `.rels` BEFORE the slide part
/// itself, matches every existing part/`.rels` pair's own relative member
/// order in every real `corpus/00_smoke` fixture (re-checked directly via
/// `unzip -l` against all four checked-in fixtures while fixing this
/// comment: every single one, slides/layouts/masters alike, stores the
/// `_rels/*.rels` entry immediately before the part it describes, never
/// the reverse -- an earlier revision of this comment asserted the
/// opposite order from an unverified assumption rather than a real check;
/// this function's own `appended` argument order was corrected to match
/// once the real fixtures were actually inspected). Purely cosmetic
/// either way -- ZIP member physical order carries no OPC semantic
/// weight, parts are located by name via the central directory, never by
/// position (proven by [`add_slide_and_reserialize`]'s own re-parse tests
/// passing regardless of this order) -- but matching real authoring
/// convention is free and closer to what a real PowerPoint save produces.
/// Every other existing part is raw-copied at the ZIP-member level, byte
/// for byte -- the multi-part sibling of [`reassemble_with_edited_part`]'s
/// own single-part contract (see this module's own top-of-file doc
/// comment for exactly how the two differ).
fn reassemble_with_new_slide(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    replaced: [(&str, &[u8]); 3],
    appended: [(&str, &[u8]); 2],
) -> Result<Vec<u8>, EditError> {
    let mut members = Vec::with_capacity(inventory.members.len() + appended.len());
    for entry in &inventory.members {
        let entry_name = entry.part_name();
        let new_bytes = entry_name
            .as_deref()
            .and_then(|n| replaced.iter().find(|pair| pair.0 == n).map(|pair| pair.1));
        if let Some(new_bytes) = new_bytes {
            members.push(compress_member(entry.name_raw.clone(), new_bytes));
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
    for pair in appended {
        members.push(compress_member(pair.0.as_bytes().to_vec(), pair.1));
    }
    Ok(write_zip(&members)?)
}

// ------------------------------------------------------ slide-lifecycle path

/// One `p:sldId` entry, resolved.
///
/// `p:sldIdLst` is the presentation ORDER; the slide parts themselves are
/// named independently (`slide3.xml` can legitimately be the first slide),
/// so every lifecycle primitive here works from this list rather than from
/// part names. That is the same separation [`mint_next_slide_number`]'s
/// own doc comment already draws between the two numbering spaces.
struct SlideEntry {
    /// The `p:sldId` element's own node in presentation.xml's tree.
    node: usize,
    /// `r:id`, the relationship this entry points through.
    rid: String,
    /// The slide part that relationship resolves to.
    part_name: String,
}

/// Every slide in presentation order, each resolved through
/// `presentation.xml.rels` to the part it actually names.
///
/// # Errors
/// [`EditError::SlideRelationshipBroken`] for a `p:sldId` whose `r:id` is
/// absent from the rels part or whose target does not resolve — the deck
/// is inconsistent, and the right answer is to say so rather than to
/// silently skip the entry and renumber every slide after it.
fn slide_entries(
    pres_tree: &RawTree,
    sldidlst_node: usize,
    pres_rels_tree: &RawTree,
) -> Result<Vec<SlideEntry>, EditError> {
    let mut diags = Vec::new();
    let rows = rels::parse_rels_tree(pres_rels_tree, "/ppt/presentation.xml", &mut diags);

    let RawKind::Element { children, .. } = &pres_tree.node(sldidlst_node).kind else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    for &child in children {
        let RawKind::Element { name, attrs, .. } = &pres_tree.node(child).kind else {
            continue;
        };
        if local_name(name) != b"sldId" {
            continue;
        }
        // `p:sldId` carries two `id`-shaped attributes -- the bare `@id`
        // and the namespaced `r:id`. Only the latter names a
        // relationship, so match on the PREFIXED spelling rather than the
        // local name, which both share.
        let rid = attrs
            .iter()
            .find(|a| a.name.ends_with(b":id"))
            .and_then(|a| std::str::from_utf8(&a.value_raw).ok())
            .map(str::to_string);
        let Some(rid) = rid else {
            continue;
        };

        let part_name = rows
            .iter()
            .find(|r| r.id == rid)
            .and_then(|r| rels::resolve_target("/ppt/presentation.xml", &r.target_raw))
            .ok_or_else(|| EditError::SlideRelationshipBroken { rid: rid.clone() })?;

        out.push(SlideEntry {
            node: child,
            rid,
            part_name,
        });
    }
    Ok(out)
}

/// Presentation.xml, its rels and `[Content_Types].xml`, read and parsed
/// together — the three parts every slide-lifecycle primitive starts from.
struct PresentationParts {
    pres_bytes: Vec<u8>,
    pres_rels_bytes: Vec<u8>,
    ct_bytes: Vec<u8>,
}

/// Read the three package-level parts, erroring by name if one is absent.
fn read_presentation_parts(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
) -> Result<PresentationParts, EditError> {
    let read = |name: &str| -> Result<Vec<u8>, EditError> {
        let entry = find_part_entry(inventory, name).ok_or_else(|| EditError::PartNotFound {
            name: name.to_string(),
        })?;
        Ok(read_member_bytes(pptx_bytes, entry, opc_limits)?.bytes)
    };
    Ok(PresentationParts {
        pres_bytes: read("/ppt/presentation.xml")?,
        pres_rels_bytes: read("/ppt/_rels/presentation.xml.rels")?,
        ct_bytes: read("/[Content_Types].xml")?,
    })
}

/// Remove one element from its parent, by splicing its own source span
/// out of the document.
///
/// The same technique [`rels::remove_relationship`] uses, generalized to
/// any node: every other byte in the part is untouched, so nothing but
/// the removed element can differ. Whitespace that preceded the element
/// stays, which is cosmetically imperfect and semantically irrelevant --
/// the alternative, guessing how much surrounding whitespace "belonged"
/// to the element, risks eating a sibling's indent.
fn remove_element(tree: &RawTree, node: usize) -> Vec<u8> {
    let src = tree.src();
    let span = tree.node(node).span;
    let mut out = Vec::with_capacity(src.len());
    out.extend_from_slice(&src[..span.start]);
    out.extend_from_slice(&src[span.end..]);
    out
}

/// Rewrite `parent`'s element children into `order`, leaving every other
/// byte of the part alone.
///
/// Each child is reproduced from its own source bytes verbatim, so this
/// MOVES elements without rewriting them. The region replaced runs from
/// the first child's start to the last child's end; the separator between
/// them is taken from whatever already sits between the first two
/// children, so a file indented one way does not come back indented
/// another.
fn reorder_children(tree: &RawTree, nodes_in_new_order: &[usize]) -> Vec<u8> {
    let src = tree.src();
    if nodes_in_new_order.len() < 2 {
        return src.to_vec();
    }

    // The region to replace is bounded by the children's CURRENT extent,
    // which is their span order in the source -- not the new order.
    let mut spans: Vec<(usize, usize)> = nodes_in_new_order
        .iter()
        .map(|&n| {
            let span = tree.node(n).span;
            (span.start, span.end)
        })
        .collect();
    spans.sort_unstable();
    let region_start = spans[0].0;
    let region_end = spans[spans.len() - 1].1;

    // Whatever separates the first two children today -- usually a
    // newline and an indent.
    let separator = &src[spans[0].1..spans[1].0];

    let mut out = Vec::with_capacity(src.len());
    out.extend_from_slice(&src[..region_start]);
    for (i, &node) in nodes_in_new_order.iter().enumerate() {
        if i > 0 {
            out.extend_from_slice(separator);
        }
        let span = tree.node(node).span;
        out.extend_from_slice(&src[span.start..span.end]);
    }
    out.extend_from_slice(&src[region_end..]);
    out
}

/// Reassemble a package with parts replaced, added and removed.
///
/// The general form of [`reassemble_with_new_slide`], whose fixed-size
/// `[_; 3]`/`[_; 2]` arrays fit exactly one caller. Clean parts are
/// raw-copied at the ZIP-member level (original compressed bytes, method
/// and CRC32 untouched -- IO-REQ-7), in the original member order
/// (IO-INV-5), with removed members simply not emitted.
fn reassemble_parts(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    replaced: &[(&str, &[u8])],
    appended: &[(&str, &[u8])],
    removed: &[&str],
) -> Result<Vec<u8>, EditError> {
    let mut members = Vec::with_capacity(inventory.members.len() + appended.len());
    for entry in &inventory.members {
        let entry_name = entry.part_name();
        let name = entry_name.as_deref();
        if name.is_some_and(|n| removed.contains(&n)) {
            continue;
        }
        match name.and_then(|n| replaced.iter().find(|pair| pair.0 == n).map(|pair| pair.1)) {
            Some(new_bytes) => members.push(compress_member(entry.name_raw.clone(), new_bytes)),
            None => {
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
    }
    for pair in appended {
        members.push(compress_member(pair.0.as_bytes().to_vec(), pair.1));
    }
    Ok(write_zip(&members)?)
}

/// Delete the slide at `slide_index` (0-based, presentation order).
///
/// Removes all four things that make a slide exist, rather than only the
/// visible one: its `p:sldId` entry, the relationship that entry pointed
/// through, the slide part itself together with its own `_rels` part, and
/// its `[Content_Types].xml` override. Leaving any of them behind
/// produces a package that opens but is wrong -- an orphaned override is
/// the kind of thing a validator catches and a renderer silently ignores.
///
/// **Other slides keep their part names.** Deleting slide 2 does not
/// renumber `slide3.xml` to `slide2.xml`: part names are not an ordering
/// and renaming them would break every relationship that points at them
/// from elsewhere. The gap this leaves is expected --
/// [`mint_next_slide_number`] already scans for the real maximum rather
/// than assuming `count + 1` for exactly this reason.
///
/// # Errors
/// [`EditError::CannotDeleteLastSlide`] for the only slide in the deck;
/// [`EditError::SlideIndexOutOfRange`] past the end;
/// [`EditError::PartNotFound`] for a package missing presentation.xml,
/// its rels or the content-type map;
/// [`EditError::PresentationHasNoSldIdLst`] for one with no slide list;
/// [`EditError::SlideRelationshipBroken`] for an inconsistent deck.
pub fn delete_slide_and_reserialize_recording(
    pptx_bytes: &[u8],
    slide_index: u32,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let parts = read_presentation_parts(pptx_bytes, &inventory, &opc_limits)?;
    let pres_tree = RawTree::parse(&parts.pres_bytes, &xml_limits)?;
    let pres_rels_tree = RawTree::parse(&parts.pres_rels_bytes, &xml_limits)?;
    let ct_tree = RawTree::parse(&parts.ct_bytes, &xml_limits)?;

    let sldidlst_node = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(|| EditError::PresentationHasNoSldIdLst {
        part_name: "/ppt/presentation.xml".to_string(),
    })?;
    let entries = slide_entries(&pres_tree, sldidlst_node, &pres_rels_tree)?;

    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
    if count <= 1 {
        return Err(EditError::CannotDeleteLastSlide);
    }
    let target = entries
        .get(slide_index as usize)
        .ok_or(EditError::SlideIndexOutOfRange {
            index: slide_index,
            count,
        })?;

    // The slide's own `_rels` part, if it has one. A slide without rels
    // is unusual but legal, so its absence is not an error -- it just
    // means there is one fewer member to drop.
    let rels_part = slide_rels_part_name(&target.part_name);
    let has_rels = find_part_entry(&inventory, &rels_part).is_some();

    let new_pres_xml = remove_element(&pres_tree, target.node);
    let new_pres_rels_xml = rels::remove_relationship(&pres_rels_tree, &target.rid);
    let mut new_ct_xml = content_types::remove_override(&ct_tree, &target.part_name);

    // The slide's own notes page goes with it: left behind, it would point
    // back at a slide that no longer exists.
    let notes = owned_notes_page(pptx_bytes, &inventory, &opc_limits, &target.part_name)?;
    if let Some((notes_part, _)) = &notes {
        let tree = RawTree::parse(&new_ct_xml, &xml_limits)?;
        new_ct_xml = content_types::remove_override(&tree, notes_part);
    }

    changeset.record_touch("/ppt/presentation.xml", Some("sldIdLst".to_string()))?;
    changeset.record_rel_removed("/ppt/_rels/presentation.xml.rels", target.rid.clone())?;
    changeset.record_part_removed(target.part_name.clone())?;
    if has_rels {
        changeset.record_part_removed(rels_part.clone())?;
    }
    changeset.record_content_type_changed(target.part_name.clone())?;

    let mut removed = vec![target.part_name.as_str()];
    if has_rels {
        removed.push(rels_part.as_str());
    }
    if let Some((notes_part, notes_rels)) = &notes {
        removed.push(notes_part.as_str());
        changeset.record_part_removed(notes_part.clone())?;
        changeset.record_content_type_changed(notes_part.clone())?;
        if let Some(rels) = notes_rels {
            removed.push(rels.as_str());
            changeset.record_part_removed(rels.clone())?;
        }
    }
    let final_bytes = reassemble_parts(
        pptx_bytes,
        &inventory,
        &opc_limits,
        &[
            ("/ppt/presentation.xml", new_pres_xml.as_slice()),
            (
                "/ppt/_rels/presentation.xml.rels",
                new_pres_rels_xml.as_slice(),
            ),
            ("/[Content_Types].xml", new_ct_xml.as_slice()),
        ],
        &[],
        &removed,
    )?;

    Ok((final_bytes, changeset))
}

/// Move the slide at `from` to position `to` (both 0-based, presentation
/// order).
///
/// **Nothing but `p:sldIdLst` changes.** No part is added, removed or
/// renamed, and no relationship is touched: slide order lives entirely in
/// that one list, and every `p:sldId` element is moved by its own source
/// bytes rather than rebuilt. That makes this the one lifecycle op whose
/// output differs from its input in a single element's position.
///
/// # Errors
/// [`EditError::SlideIndexOutOfRange`] for either index past the end,
/// plus the package-shape errors
/// [`delete_slide_and_reserialize_recording`] documents.
pub fn reorder_slide_and_reserialize_recording(
    pptx_bytes: &[u8],
    from: u32,
    to: u32,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let parts = read_presentation_parts(pptx_bytes, &inventory, &opc_limits)?;
    let pres_tree = RawTree::parse(&parts.pres_bytes, &xml_limits)?;
    let pres_rels_tree = RawTree::parse(&parts.pres_rels_bytes, &xml_limits)?;

    let sldidlst_node = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(|| EditError::PresentationHasNoSldIdLst {
        part_name: "/ppt/presentation.xml".to_string(),
    })?;
    let entries = slide_entries(&pres_tree, sldidlst_node, &pres_rels_tree)?;
    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);

    for index in [from, to] {
        if index >= count {
            return Err(EditError::SlideIndexOutOfRange { index, count });
        }
    }

    let mut order: Vec<usize> = entries.iter().map(|e| e.node).collect();
    let moved = order.remove(from as usize);
    order.insert(to as usize, moved);

    let new_pres_xml = reorder_children(&pres_tree, &order);
    changeset.record_touch("/ppt/presentation.xml", Some("sldIdLst".to_string()))?;

    let final_bytes = reassemble_parts(
        pptx_bytes,
        &inventory,
        &opc_limits,
        &[("/ppt/presentation.xml", new_pres_xml.as_slice())],
        &[],
        &[],
    )?;

    Ok((final_bytes, changeset))
}

/// Copy the slide at `slide_index`, inserting the copy directly after it.
///
/// The copy is byte-for-byte the source slide's own part, and its `_rels`
/// part is a byte-for-byte copy too -- so the duplicate inherits the same
/// layout, the same images and the same hyperlinks, by pointing at the
/// same targets rather than by copying them. That is what makes this
/// cheap and also what bounds it: a duplicate SHARES the source's
/// referenced parts, which is correct for layouts and media and is the
/// behaviour PowerPoint's own duplicate has.
///
/// **The copy's shapes get new [`ObjectId`]s for free.** `derive_shape`
/// keys on `(part_name, cNvPr id)`, and the copy is a different part, so
/// identical `cNvPr` ids inside it resolve to different objects. Nothing
/// has to be renumbered.
///
/// Returns the new slide's part name alongside the bytes.
///
/// # Errors
/// [`EditError::SlideIndexOutOfRange`] past the end,
/// [`EditError::NewPartNameCollision`] if the minted name is somehow
/// taken, plus the package-shape errors
/// [`delete_slide_and_reserialize_recording`] documents.
pub fn duplicate_slide_and_reserialize_recording(
    pptx_bytes: &[u8],
    slide_index: u32,
) -> Result<(Vec<u8>, String, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();
    let mut changeset = ChangeSet::new();

    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let parts = read_presentation_parts(pptx_bytes, &inventory, &opc_limits)?;
    let pres_tree = RawTree::parse(&parts.pres_bytes, &xml_limits)?;
    let pres_rels_tree = RawTree::parse(&parts.pres_rels_bytes, &xml_limits)?;
    let ct_tree = RawTree::parse(&parts.ct_bytes, &xml_limits)?;

    let sldidlst_node = find_child_by_local_name(&pres_tree, pres_tree.root_index(), b"sldIdLst")
        .ok_or_else(|| EditError::PresentationHasNoSldIdLst {
        part_name: "/ppt/presentation.xml".to_string(),
    })?;
    let entries = slide_entries(&pres_tree, sldidlst_node, &pres_rels_tree)?;
    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
    let source = entries
        .get(slide_index as usize)
        .ok_or(EditError::SlideIndexOutOfRange {
            index: slide_index,
            count,
        })?;

    // ---- The source's own bytes, and its rels if it has any.
    let source_entry =
        find_part_entry(&inventory, &source.part_name).ok_or_else(|| EditError::PartNotFound {
            name: source.part_name.clone(),
        })?;
    let source_xml = read_member_bytes(pptx_bytes, source_entry, &opc_limits)?.bytes;

    let source_rels_part = slide_rels_part_name(&source.part_name);
    let source_rels_xml = match find_part_entry(&inventory, &source_rels_part) {
        Some(entry) => Some(read_member_bytes(pptx_bytes, entry, &opc_limits)?.bytes),
        None => None,
    };

    // ---- New names, ids and relationship.
    let slide_num = mint_next_slide_number(&inventory);
    let new_slide_part = format!("/ppt/slides/slide{slide_num}.xml");
    let new_slide_member = format!("ppt/slides/slide{slide_num}.xml");
    let new_slide_rels_member = format!("ppt/slides/_rels/slide{slide_num}.xml.rels");
    if inventory.contains_member(&new_slide_member)
        || inventory.contains_member(&new_slide_rels_member)
    {
        return Err(EditError::NewPartNameCollision {
            name: new_slide_part,
        });
    }

    let new_sldid = max_sldid(&pres_tree, sldidlst_node).map_or(256, |m| m.saturating_add(1));
    // Same minting rule `add_slide` uses: one past the highest numeric
    // rId already in the part, never count+1 -- a rels part can have gaps.
    let mut rid_diags = Vec::new();
    let pres_rels_rows =
        rels::parse_rels_tree(&pres_rels_tree, "/ppt/presentation.xml", &mut rid_diags);
    let new_rid = format!(
        "rId{}",
        max_numeric_rid(&pres_rels_rows).map_or(1, |m| m.saturating_add(1))
    );
    let p_prefix = root_ns_prefix(&pres_tree, NS_PML).ok_or_else(|| {
        EditError::PresentationMissingNamespaceDeclaration {
            part_name: "/ppt/presentation.xml".to_string(),
        }
    })?;
    let r_prefix = root_ns_prefix(&pres_tree, NS_REL).ok_or_else(|| {
        EditError::PresentationMissingNamespaceDeclaration {
            part_name: "/ppt/presentation.xml".to_string(),
        }
    })?;
    let sldid_tag = if p_prefix.is_empty() {
        "sldId".to_string()
    } else {
        format!("{p_prefix}:sldId")
    };
    let rid_attr = if r_prefix.is_empty() {
        "id".to_string()
    } else {
        format!("{r_prefix}:id")
    };

    changeset.record_part_added(new_slide_part.clone())?;
    if source_rels_xml.is_some() {
        changeset.record_part_added(format!("/{new_slide_rels_member}"))?;
    }
    changeset.record_rel_added("/ppt/_rels/presentation.xml.rels", new_rid.clone())?;
    changeset.record_touch(
        "/ppt/presentation.xml",
        Some(format!("sldIdLst/sldId({new_sldid})")),
    )?;
    changeset.record_content_type_changed(new_slide_part.clone())?;

    // ---- Insert the new p:sldId directly after the source's own.
    let new_elem = format!("<{sldid_tag} id=\"{new_sldid}\" {rid_attr}=\"{new_rid}\"/>");
    let new_pres_xml = insert_after_element(&pres_tree, source.node, new_elem.as_bytes());

    let new_pres_rels_xml = rels::append_relationship(
        &pres_rels_tree,
        &new_rid,
        rels::SLIDE_RELATIONSHIP_TYPE,
        &format!("slides/slide{slide_num}.xml"),
    );
    let mut new_ct_xml =
        content_types::append_override(&ct_tree, &new_slide_part, SLIDE_CONTENT_TYPE);

    // A notes page is the one thing a duplicate must NOT share: two slides
    // pointing at one notes page is a package PowerPoint repairs on open.
    // The copy gets its own copy of the page, pointed back at the copy.
    let mut copy_rels_xml = source_rels_xml.clone();
    let mut notes_copy: Option<(String, Vec<u8>, String, Vec<u8>)> = None;
    let source_rows = rels_rows_of(pptx_bytes, &inventory, &opc_limits, &source.part_name)?;
    if let Some((notes_rid, notes_part)) = rel_of_type(&source_rows, &source.part_name, "/notesSlide") {
        if let Some(notes_xml) = read_part_opt(pptx_bytes, &inventory, &opc_limits, &notes_part)? {
            let num = mint_next_part_number(&inventory, "/ppt/notesSlides/notesSlide");
            let copy = format!("/ppt/notesSlides/notesSlide{num}.xml");
            let notes_rows = rels_rows_of(pptx_bytes, &inventory, &opc_limits, &notes_part)?;
            let copy_rels = match read_part_opt(
                pptx_bytes,
                &inventory,
                &opc_limits,
                &rels_part_name(&notes_part),
            )? {
                Some(bytes) => match rel_of_type(&notes_rows, &notes_part, "/slide") {
                    Some((rid, _)) => retarget_relationship(
                        &bytes,
                        &rid,
                        &relative_target(&copy, &new_slide_part),
                    )?,
                    None => bytes,
                },
                None => new_rels_xml(&[(
                    "rId1",
                    rels::SLIDE_RELATIONSHIP_TYPE,
                    &relative_target(&copy, &new_slide_part),
                )]),
            };
            if let Some(rels_xml) = &copy_rels_xml {
                copy_rels_xml = Some(retarget_relationship(
                    rels_xml,
                    &notes_rid,
                    &relative_target(&new_slide_part, &copy),
                )?);
            }
            let tree = RawTree::parse(&new_ct_xml, &xml_limits)?;
            new_ct_xml = content_types::append_override(&tree, &copy, NOTES_SLIDE_CONTENT_TYPE);
            changeset.record_part_added(copy.clone())?;
            changeset.record_part_added(rels_part_name(&copy))?;
            changeset.record_content_type_changed(copy.clone())?;
            notes_copy = Some((
                copy.trim_start_matches('/').to_string(),
                notes_xml,
                rels_part_name(&copy).trim_start_matches('/').to_string(),
                copy_rels,
            ));
        }
    }

    let mut appended: Vec<(&str, &[u8])> = vec![(new_slide_member.as_str(), source_xml.as_slice())];
    if let Some(rels_xml) = &copy_rels_xml {
        appended.push((new_slide_rels_member.as_str(), rels_xml.as_slice()));
    }
    if let Some((member, xml, rels_member, rels_xml)) = &notes_copy {
        appended.push((member.as_str(), xml.as_slice()));
        appended.push((rels_member.as_str(), rels_xml.as_slice()));
    }

    let final_bytes = reassemble_parts(
        pptx_bytes,
        &inventory,
        &opc_limits,
        &[
            ("/ppt/presentation.xml", new_pres_xml.as_slice()),
            (
                "/ppt/_rels/presentation.xml.rels",
                new_pres_rels_xml.as_slice(),
            ),
            ("/[Content_Types].xml", new_ct_xml.as_slice()),
        ],
        &appended,
        &[],
    )?;

    Ok((final_bytes, new_slide_part, changeset))
}

/// `/ppt/slides/slideN.xml` -> `/ppt/slides/_rels/slideN.xml.rels`.
fn slide_rels_part_name(slide_part: &str) -> String {
    match slide_part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{slide_part}.rels"),
    }
}

/// Insert `insert_bytes` as a new sibling directly after `node`,
/// reproducing whatever indentation already precedes `node` so the result
/// reads like the rest of the file.
fn insert_after_element(tree: &RawTree, node: usize, insert_bytes: &[u8]) -> Vec<u8> {
    let src = tree.src();
    let span = tree.node(node).span;

    // The run of whitespace immediately before this element -- its own
    // newline and indent. Reused verbatim so the inserted sibling lands
    // at the same depth, the same way `append_last_child` hardcodes one.
    let mut lead_start = span.start;
    while lead_start > 0 && matches!(src[lead_start - 1], b' ' | b'\t' | b'\r' | b'\n') {
        lead_start -= 1;
    }
    let lead = &src[lead_start..span.start];

    let mut out = Vec::with_capacity(src.len() + insert_bytes.len() + lead.len());
    out.extend_from_slice(&src[..span.end]);
    out.extend_from_slice(lead);
    out.extend_from_slice(insert_bytes);
    out.extend_from_slice(&src[span.end..]);
    out
}

// ------------------------------------------------------- paragraph-bullet path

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
/// anything outside of -- unlike [`parse_rgb_hex`]'s own OPEN, six-hex-digit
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
/// [`RunStyleEdit`]/[`ShapeTransformEdit`] -- the same "no partial edit to
/// combine, a single ECMA choice-group slot" reasoning
/// [`ShapeFillEdit`]/[`SlideBackgroundEdit`]'s own doc comments already
/// give one schema level up: calling this function at all is itself the
/// requested change, so there is no all-`None`/`is_empty` state and no
/// matching [`EditError`] variant for "nothing was requested" the way
/// [`RunStyleEdit`]/[`ShapeLineEdit`] each have one.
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
    /// [`SlideBackgroundEdit::None`]'s own doc comment already states one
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
/// [`set_paragraph_alignment_and_reserialize`] (same `(shape_id,
/// paragraph_index)` identity, same `a:pPr` target, but a CHILD ELEMENT
/// choice group rather than a single attribute) and
/// [`insert_paragraph_and_reserialize`]/[`delete_paragraph_and_reserialize`]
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
/// [`set_paragraph_alignment_and_reserialize`]'s own doc comment already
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
/// [`set_paragraph_alignment_and_reserialize`] itself takes one primitive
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
/// [`set_paragraph_alignment_and_reserialize`] already established**:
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
/// distinction [`set_shape_fill_and_reserialize_recording`] records on the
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
        Some(paragraph_props_node_path(shape_id, paragraph_index, "/bullet")),
    )?;
    Ok((final_bytes, changeset))
}

// -------------------------------------------------------- hyperlink path

/// A minimal, schema-valid, brand-new `.rels` part body carrying no
/// relationships yet -- [`set_run_hyperlink_and_reserialize`]'s own base
/// case when the target part has no `.rels` member in the package at all
/// (OPC's own "a part with zero relationships may omit its own `.rels`
/// part entirely" convention). No `[Content_Types].xml` edit is needed
/// alongside a freshly-created one: every real `corpus/00_smoke/*.pptx`
/// fixture's own `[Content_Types].xml` already carries a package-wide
/// `<Default Extension="rels" .../>` covering every `.rels`-suffixed
/// member regardless of which part it belongs to (confirmed by reading a
/// real fixture directly before writing this primitive, not assumed).
const EMPTY_RELS_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#;

/// Mints a fresh, collision-free relationship id for a `.rels` part whose
/// existing rows are `rows` -- the OOXML-conventional `rId{N}` scheme
/// every real authoring tool uses (not itself REQUIRED by OPC, which only
/// requires `Id` to be unique per `.rels` part -- ECMA-376 Part 2 -- but
/// universal in practice, and the only scheme this crate's own reader
/// special-cases nowhere, so there is no reason to deviate): scans every
/// existing `Id` matching exactly `rId` followed by one or more ASCII
/// digits, takes the largest such N, and returns `rId{N+1}` -- `rId1` when
/// no existing row matches that shape at all (an empty `rows`, or a
/// `.rels` part whose own ids happen to use some other convention
/// entirely -- a collision with a non-conventional existing id spelled
/// some other way is structurally impossible, since this scan's own
/// lexical match is exact).
///
/// `saturating_add`, not a bare `+1` -- REL-REQ-5 (never panic on
/// adversarial/malformed input), the identical defensive posture this
/// module's own [`mint_next_slide_number`]/[`max_sldid`]/
/// [`max_numeric_rid`]'s own call site already take for the structurally
/// identical "mint the next N" computation one cluster over. Reachable: an
/// adversarially-crafted (never PowerPoint-authored, but not OPC-illegal --
/// `Id` is only constrained to be a unique `xsd:ID` token) `.rels` row with
/// `Id="rId18446744073709551615"` (`u64::MAX`) previously panicked this
/// function with "attempt to add with overflow" on any debug/
/// overflow-checks build, confirmed via a throwaway repro against the real
/// public entry point before writing this fix, not assumed. Saturating
/// instead means that one specific, already-pathological input (`max_seen
/// == u64::MAX` exactly) mints a NON-fresh id equal to the existing one --
/// a real but honestly-inferior-to-panicking fallback, and one call so
/// far outside any real authored file's reach (a 20-ASCII-digit relationship
/// id) that this crate's read side would need its own dedicated ceiling to
/// ever improve on, out of scope for this fix.
fn mint_fresh_relationship_id(rows: &[rels::RawRel]) -> String {
    let max_seen = rows
        .iter()
        .filter_map(|r| r.id.strip_prefix("rId"))
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|digits| digits.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    format!("rId{}", max_seen.saturating_add(1))
}

/// Reassemble a whole `.pptx` ZIP with the given parts replaced OR (when
/// no existing member matches) ADDED as brand-new members -- the plural
/// generalization of [`reassemble_with_edited_part`] that
/// [`set_run_hyperlink_and_reserialize`] needs since it may touch up to
/// two parts in one call (the target slide part, always; its own `.rels`
/// part, whenever this edit minted or pruned a relationship -- see that
/// function's own doc comment). Every part named in `edits` is freshly
/// Deflate-6-compressed ([`compress_member`]); every other existing
/// member is **raw-copied at the ZIP-member level**, unchanged from
/// [`reassemble_with_edited_part`]'s own IO-REQ-7 clean-part rule. A
/// member in `edits` with NO matching existing inventory entry is
/// appended as a brand-new ZIP member after every pre-existing one, in
/// the order given in `edits` -- `xenon_opc::writer::write_zip`'s own
/// documented "original slots, then any new parts" member-order
/// convention (that module's own doc comment).
/// Replace several existing parts whole, in one write: what a deck-wide
/// restyle (`set_theme`) comes to. Each is `(part, bytes, root path)`, and
/// each is declared in the changeset at its root, because any of it may
/// have changed. No new part can be made this way.
///
/// # Errors
/// A named part that is not in the package, or bytes that do not parse.
pub fn replace_parts_and_reserialize_recording(
    pptx_bytes: &[u8],
    parts: &[(&str, &[u8], &str)],
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    let opc_limits = OpcLimits::default();
    let inventory = read_inventory(pptx_bytes, &opc_limits)?;
    let mut changeset = ChangeSet::new();
    let mut edits: Vec<(&str, &[u8])> = Vec::new();
    for &(name, bytes, path) in parts {
        if find_part_entry(&inventory, name).is_none() {
            return Err(EditError::PartNotFound {
                name: name.to_string(),
            });
        }
        RawTree::parse(bytes, &XmlLimits::default())?;
        changeset.record_touch(name, Some(path.to_string()))?;
        edits.push((name, bytes));
    }
    let out = reassemble_with_edited_parts(pptx_bytes, &inventory, &opc_limits, &edits)?;
    Ok((out, changeset))
}

fn reassemble_with_edited_parts(
    pptx_bytes: &[u8],
    inventory: &PartInventory,
    opc_limits: &OpcLimits,
    edits: &[(&str, &[u8])],
) -> Result<Vec<u8>, EditError> {
    let mut matched = vec![false; edits.len()];
    let mut members = Vec::with_capacity(inventory.members.len() + edits.len());
    for entry in &inventory.members {
        let hit = entry
            .part_name()
            .and_then(|name| edits.iter().position(|(n, _)| *n == name));
        if let Some(i) = hit {
            matched[i] = true;
            members.push(compress_member(entry.name_raw.clone(), edits[i].1));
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
    for (i, (name, bytes)) in edits.iter().enumerate() {
        if !matched[i] {
            let zip_name = name.trim_start_matches('/').as_bytes().to_vec();
            members.push(compress_member(zip_name, bytes));
        }
    }
    Ok(write_zip(&members)?)
}

/// **Hyperlink WRITE primitive** -- sets, replaces, or removes a run's own
/// `a:rPr/a:hlinkClick@r:id`, the last of SPEC-01 §16's `a:rPr` table rows
/// to gain a write path (its own read side, [`crate::tree::HlinkClick`],
/// already types it as a real, positioned child -- see that struct's own
/// doc comment). Architecturally distinct from every entry point above it
/// in a way only `add_slide_and_reserialize` otherwise shares in this
/// module: `a:hlinkClick@r:id` is not the URL itself, only a relationship
/// id -- the actual URL lives in the PART'S OWN `.rels` file as a fresh
/// `<Relationship TargetMode="External">` row
/// ([`crate::rels::append_relationship_external`]), so this primitive
/// touches up to TWO parts in one call: the target slide part (always)
/// and its own `.rels` part (whenever `url` is `Some`, or `url` is `None`
/// and a prior relationship needs pruning) -- confirmed against how this
/// codebase's own EXISTING `r:embed` resolution already works before
/// designing this (`Package::rel_graph`'s own `edge(part_name, rid)`
/// lookup, `xenon_core::image::resolve_picture_bytes`'s own real call
/// site): a part's own `r:id` attributes always resolve against THAT SAME
/// part's own `.rels` file (`{dir}/_rels/{file}.rels`,
/// [`rels_part_name`]), a completely separate id space from
/// `presentation.xml`'s own `.rels` -- never the latter, regardless of
/// which part the id happens to be read from.
///
/// `url: None` removes the run's existing `a:hlinkClick` outright
/// ([`EditError::NoHyperlinkChangeRequested`] if it has none already) and
/// prunes the relationship row its own prior `@r:id` pointed at from the
/// part's own `.rels` file ([`crate::rels::remove_relationship`]) --
/// **always attempted**, not merely "probably": leaving an unreferenced
/// relationship behind is at worst inert ([`crate::rels::RelGraph`] never
/// treats an orphaned `Relationship` row as an error, only as simply never
/// navigated to), but this primitive prefers not to leave litter behind
/// when the cleanup is this cheap and this primitive is the only thing in
/// this crate that ever mints a hyperlink relationship in the first
/// place. `url: Some(u)` sets or replaces the hyperlink: `u` is validated
/// non-empty and free of XML 1.0 `Char`-illegal characters
/// ([`EditError::InvalidHyperlinkUrl`] -- full URL syntax validation is
/// explicitly out of scope, that variant's own doc comment states the
/// boundary precisely), a FRESH `rId{N}` is always minted
/// ([`mint_fresh_relationship_id`], scanning the part's own current
/// `.rels` rows) -- **never** reused, even when replacing an
/// already-authored hyperlink -- and, when replacing, the PRIOR
/// relationship row is pruned first, the identical cleanup the `None`
/// path performs, applied symmetrically: after this call, nothing
/// references the old `r:id` any more either way, so both cases get the
/// same treatment rather than only one of them being special-cased.
///
/// **Scope, precisely**: the target run must already have `a:rPr`
/// ([`EditError::RunHasNoProperties`], via [`locate_run_props_mut`] --
/// unchanged reach/meaning from every other run-level entry point in this
/// module; this primitive does not synthesize a fresh `a:rPr` for a run
/// that has none). A target run whose `a:rPr` already carries an
/// `a:hlinkClick` this primitive cannot type (missing `@r:id`, or bearing
/// `a:snd`/`a:extLst`) is rejected outright, in EITHER direction
/// ([`EditError::UnsupportedExistingHyperlink`] -- that variant's own doc
/// comment states why both directions need the guard). A REPLACE's own
/// fresh `a:hlinkClick` carries `@r:id` alone -- no other attribute the
/// prior one may have authored (`@tooltip`, `@action`, …) is preserved, a
/// stated wholesale-replace limitation
/// ([`crate::tree::HlinkClick::unknown_attrs`]'s own doc comment). A
/// `.rels` part that does not exist yet at all (a target part with zero
/// prior relationships -- unusual for a real slide, which almost always
/// already references its own layout, but not assumed) is synthesized
/// fresh, minimal, and schema-valid on a `url: Some(...)` call
/// ([`EMPTY_RELS_XML`]); a `url: None` call against a part with no `.rels`
/// file simply has nothing to prune, a no-op on that side (the run-level
/// removal itself still proceeds).
///
/// # Errors
///
/// [`EditError::InvalidHyperlinkUrl`] before `pptx_bytes` is even opened;
/// [`EditError::PartNotFound`]/[`EditError::PartNotShapeBearing`] for an
/// identity failure on `part_name` (unchanged meaning); every run-locate
/// failure [`locate_run_props_mut`] already raises
/// ([`EditError::ShapeNotFound`]/[`EditError::ShapeHasNoTextBody`]/
/// [`EditError::ParagraphIndexOutOfRange`]/
/// [`EditError::RunIndexOutOfRange`]/[`EditError::RunHasNoProperties`]);
/// [`EditError::UnsupportedExistingHyperlink`]/
/// [`EditError::NoHyperlinkChangeRequested`] per this function's own doc
/// comment above; [`EditError::Internal`] on a detected mismatch between
/// this function's own locate step and [`emit_edited_part`]'s own
/// independent re-walk, never expected to fire in practice.
pub fn set_run_hyperlink_and_reserialize(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    url: Option<String>,
) -> Result<Vec<u8>, EditError> {
    set_run_hyperlink_and_reserialize_recording(
        pptx_bytes,
        part_name,
        shape_id,
        paragraph_index,
        run_index,
        url,
    )
    .map(|(bytes, _changeset)| bytes)
}

/// [`set_run_hyperlink_and_reserialize`]'s own implementation, additionally
/// returning the IO-REQ-22 [`ChangeSet`] declaring what it wrote.
///
/// **The richest log shape of any op `Engine` reaches**, and deliberately
/// so: this is the only one that can both ADD and REMOVE a relationship,
/// and which of the two (or both) happened depends on what the run already
/// carried:
///
/// | request | prior link | records |
/// |---|---|---|
/// | set a URL | none | slide touch, rels touch, `RelAdded` |
/// | set a URL | some | slide touch, rels touch, `RelRemoved` + `RelAdded` |
/// | clear | some | slide touch, rels touch, `RelRemoved` |
/// | clear | none | *refused* — `NoHyperlinkChangeRequested` |
///
/// The replace case records BOTH, because both really happened: the write
/// path prunes the old relationship and appends a fresh one with a newly
/// minted `r:id` rather than editing the target in place. A log that
/// recorded only the addition would leave a supervisor unable to explain
/// why an `r:id` they had seen before had vanished.
///
/// The `.rels` content touch is what `xenon_opc::package_loss` needs to
/// explain that member's changed bytes; the structural records are what an
/// audit reader needs to see what changed in it. Both, for the reason
/// [`duplicate_shape_and_reserialize_recording`]'s own doc comment gives at
/// length.
///
/// # Errors
/// Identical to [`set_run_hyperlink_and_reserialize`]'s own — this is that
/// function's body.
pub fn set_run_hyperlink_and_reserialize_recording(
    pptx_bytes: &[u8],
    part_name: &str,
    shape_id: ObjectId,
    paragraph_index: u32,
    run_index: u32,
    url: Option<String>,
) -> Result<(Vec<u8>, ChangeSet), EditError> {
    if let Some(u) = &url {
        if u.is_empty() || contains_illegal_xml_char(u) {
            return Err(EditError::InvalidHyperlinkUrl {
                shape_id,
                paragraph_index,
                run_index,
            });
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
    let mut lifted =
        lift_part(&tree, part_name, &mut diags)?.ok_or_else(|| EditError::PartNotShapeBearing {
            name: part_name.to_string(),
        })?;

    let run_props = locate_run_props_mut(&mut lifted.tree, shape_id, paragraph_index, run_index)?;
    let rpr_node = run_props.at.node;
    let prior = run_props
        .hlink_click
        .as_ref()
        .map(|h| (h.r_id.clone(), h.at.ordinal));

    if prior.is_none() && crate::lift::scan_rpr_has_hlink_click(&tree, rpr_node) {
        return Err(EditError::UnsupportedExistingHyperlink {
            shape_id,
            paragraph_index,
            run_index,
        });
    }

    let rels_name = rels_part_name(part_name);
    let existing_rels_bytes: Option<Vec<u8>> = inventory
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(rels_name.as_str()))
        .map(|entry| read_member_bytes(pptx_bytes, entry, &opc_limits))
        .transpose()?
        .map(|m| m.bytes);

    let hlink_edit: HlinkEdit;
    let new_rels_bytes: Option<Vec<u8>>;
    // `minted_rid` is `Some` exactly when a relationship was appended, and
    // `prior` already holds the one (if any) that was pruned -- so the two
    // together describe the rels change completely, in all four cases the
    // doc comment's table lists.
    let mut minted_rid: Option<String> = None;

    match &url {
        None => {
            let Some((old_rid, _)) = &prior else {
                return Err(EditError::NoHyperlinkChangeRequested {
                    shape_id,
                    paragraph_index,
                    run_index,
                });
            };
            run_props.hlink_click = None;
            hlink_edit = HlinkEdit::Removed;
            new_rels_bytes = match &existing_rels_bytes {
                Some(bytes) => {
                    let rels_tree = RawTree::parse(bytes, &xml_limits)?;
                    Some(rels::remove_relationship(&rels_tree, old_rid))
                }
                None => None,
            };
        }
        Some(new_url) => {
            let base_bytes = existing_rels_bytes
                .clone()
                .unwrap_or_else(|| EMPTY_RELS_XML.to_vec());
            let base_tree = RawTree::parse(&base_bytes, &xml_limits)?;
            let mut mint_diags = Vec::new();
            let rows = rels::parse_rels_tree(&base_tree, part_name, &mut mint_diags);
            let fresh_rid = mint_fresh_relationship_id(&rows);
            // Hoisted out of this arm so the ChangeSet built at the end of
            // the function can declare the relationship that was minted.
            minted_rid = Some(fresh_rid.clone());

            hlink_edit = match &prior {
                Some((_, ordinal)) => HlinkEdit::Replaced { ordinal: *ordinal },
                None => HlinkEdit::Inserted,
            };
            run_props.set_hlink_click(fresh_rid.clone());

            let pruned_bytes = match &prior {
                Some((old_rid, _)) => rels::remove_relationship(&base_tree, old_rid),
                None => base_bytes,
            };
            let pruned_tree = RawTree::parse(&pruned_bytes, &xml_limits)?;
            let appended = rels::append_relationship_external(
                &pruned_tree,
                &fresh_rid,
                rels::HYPERLINK_RELATIONSHIP_TYPE,
                new_url,
            );
            new_rels_bytes = Some(appended);
        }
    }

    let new_part_bytes = emit_edited_part(
        &tree,
        &lifted,
        shape_id,
        &EditKind::RunStyle {
            paragraph_index,
            run_index,
            color_edit: ColorEdit::Untouched,
            hlink_edit,
            highlight_edit: ChildEdit::Untouched,
            latin_edit: ChildEdit::Untouched,
        },
    )
    .ok_or_else(|| EditError::Internal {
        detail: format!(
            "{part_name}: run identity resolved during mutation but not during re-emit"
        ),
    })?;

    let mut edits: Vec<(&str, &[u8])> = vec![(part_name, &new_part_bytes)];
    if let Some(bytes) = &new_rels_bytes {
        edits.push((rels_name.as_str(), bytes.as_slice()));
    }
    let final_bytes = reassemble_with_edited_parts(pptx_bytes, &inventory, &opc_limits, &edits)?;

    let mut changeset = ChangeSet::new();
    changeset.record_touch(
        part_name,
        Some(run_style_node_path(
            shape_id,
            paragraph_index,
            run_index,
            "/hlinkClick",
        )),
    )?;
    if new_rels_bytes.is_some() {
        changeset.record_touch(rels_name.as_str(), Some("Relationships".to_string()))?;
    }
    // Order matters for readability, not correctness: a removal then an
    // addition reads as the replacement it is.
    if let Some((old_rid, _)) = &prior {
        changeset.record_rel_removed(rels_name.as_str(), old_rid.as_str())?;
    }
    if let Some(rid) = minted_rid.as_deref() {
        changeset.record_rel_added(rels_name.as_str(), rid)?;
    }
    Ok((final_bytes, changeset))
}
