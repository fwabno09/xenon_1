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
//! of this slice, see `find_shape_mut`'s own doc comment for the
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
//! them, which `crate::emit::build_xfrm_start_tag` now is); the target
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
//! [`find_run_mut`](self::locate::find_run_mut)'s own doc comment for the run-locating walk this
//! function uses instead of [`locate_run_props_mut`](self::locate::locate_run_props_mut)'s stricter one. The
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
//! shape's own [`ObjectId`](crate::object_id::ObjectId) alongside the new package bytes — the one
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
//! only (`find_shape_mut`'s own doc comment): that narrower scope is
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
//! **separate** from [`crate::emit::EditKind`]/[`emit_edited_part`](crate::emit::emit_edited_part)'s own —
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
//! caller's behalf" posture [`ObjectId`](crate::object_id::ObjectId)'s own module doc comment already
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
//! returns the newly-minted shape's own [`ObjectId`](crate::object_id::ObjectId) alongside the new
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
//! own emit-side care -- see `crate::emit::emit_paragraph_with_appended_run`'s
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
//! [`emit_edited_part`](crate::emit::emit_edited_part)'s own -- see [`crate::emit::RunOp`]'s own doc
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
//! [`ObjectId`](crate::object_id::ObjectId)'s own module doc comment, for a duplicated `cNvPr@id`'s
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
//! through [`lift_part`](crate::lift::lift_part)/[`crate::emit`]'s `LiftedPart`/typed-child/
//! `UnknownBag` machinery at all — `p:presentation`/`Relationships`/
//! `Types` are not shape-bearing parts that machinery understands, and a
//! plain "append one new child element at the end" edit needs no
//! anchor-projection merge in the first place — instead each is a direct,
//! self-contained splice over its own freshly-parsed [`RawTree`](xenon_xml::rawtree::RawTree) (this
//! module's own [`append_last_child`](self::slide_add::append_last_child)/[`root_ns_prefix`](self::slide_add::root_ns_prefix)/[`max_sldid`](self::slide_add::max_sldid)/
//! [`find_child_by_local_name`](self::slide_add::find_child_by_local_name), plus [`crate::rels::append_relationship`]/
//! [`crate::content_types::append_override`] for the two dedicated write
//! modules), and `reassemble_with_new_slide` — the multi-part sibling of
//! [`reassemble_with_edited_part`](self::package::reassemble_with_edited_part)'s own single-part contract — is what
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
//! if slide 1 itself somehow has none; in a package whose `slide1.xml` is
//! gone, the first slide in presentation order stands in for it); the new
//! `p:sldId` is always APPENDED at the end of `p:sldIdLst` (never inserted
//! at a caller-chosen position); the new slide's own content is always
//! the bootstrap-empty
//! shape `NEW_SLIDE_BOOTSTRAP_XML`'s own doc comment describes (no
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

mod background;
mod body;
mod bullet;
mod error;
mod fill;
mod geometry;
mod group;
mod hide;
mod hyperlink;
mod layout_kind;
mod layout_new;
mod line;
mod locate;
mod notes;
mod package;
mod paragraph;
mod picture;
mod recording;
mod run_style;
mod run_text;
mod shadow;
mod shape_copy;
mod shape_lifecycle;
mod slide_add;
mod slide_from_layout;
mod slide_lifecycle;
mod slide_props;
mod table;
mod table_cell;
mod table_new;
mod table_view;
mod title;
mod transform;
mod transition;
mod z_order;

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
pub use crate::emit::{
    DashKind, LineCapKind, LineEndKind, LineEndSize, LineEndWrite, LineJoinKind,
};
// The adjustment-guide and identity writes, same posture.
pub use crate::emit::{AdjustWrite, IdentityWrite};
// The effect slot's own two signals.
pub use self::background::{
    set_slide_background_and_reserialize, set_slide_background_and_reserialize_recording,
    SlideBackgroundEdit,
};
pub use self::body::set_body_props_and_reserialize_recording;
pub use self::bullet::{
    set_paragraph_bullet_and_reserialize, set_paragraph_bullet_and_reserialize_recording,
    ParagraphBulletEdit,
};
pub use self::error::EditError;
pub use self::fill::{
    set_shape_alpha_and_reserialize_recording, set_shape_fill_and_reserialize,
    set_shape_fill_and_reserialize_recording, set_shape_gradient_and_reserialize_recording,
    set_shape_soft_edge_and_reserialize_recording, AlphaTarget, ShapeFillEdit, ShapeGradientEdit,
    MAX_GRADIENT_STOPS,
};
pub use self::geometry::{
    preset_adjust_defaults, preset_adjust_guides, set_shape_adjust_and_reserialize_recording,
    set_shape_geometry_and_reserialize_recording, set_shape_identity_and_reserialize_recording,
};
pub use self::group::{
    group_shapes_and_reserialize, group_shapes_and_reserialize_recording,
    ungroup_shapes_and_reserialize, ungroup_shapes_and_reserialize_recording,
};
pub use self::hide::with_shapes_hidden;
pub use self::hyperlink::{
    set_run_hyperlink_and_reserialize, set_run_hyperlink_and_reserialize_recording,
};
pub use self::layout_kind::SlideLayoutKind;
pub use self::line::{
    set_shape_line_and_reserialize, set_shape_line_and_reserialize_recording, ShapeLineEdit,
};
pub use self::notes::{read_notes_text, set_slide_notes_and_reserialize_recording};
pub use self::package::replace_parts_and_reserialize_recording;
pub use self::paragraph::{
    delete_paragraph_and_reserialize, delete_paragraph_and_reserialize_recording,
    insert_paragraph_and_reserialize, insert_paragraph_and_reserialize_recording,
    set_paragraph_alignment_and_reserialize, set_paragraph_alignment_and_reserialize_recording,
    set_paragraph_props_and_reserialize_recording,
};
pub use self::picture::{
    add_picture_and_reserialize_recording, set_picture_crop_and_reserialize_recording,
    set_shape_picture_fill_and_reserialize_recording, ImageFormat, NewPictureSpec,
    CROP_MIN_KEPT_PCT1000, CROP_MIN_PCT1000, MAX_EMBEDDED_IMAGE_BYTES,
};
pub use self::run_style::{
    set_run_color_and_reserialize, set_run_style_and_reserialize,
    set_run_style_and_reserialize_recording, RunStyleEdit,
};
pub use self::run_text::{
    delete_run_and_reserialize, delete_run_and_reserialize_recording, insert_run_and_reserialize,
    insert_run_and_reserialize_recording, set_run_text_and_reserialize,
    set_run_text_and_reserialize_recording, split_run_and_reserialize_recording,
};
pub use self::shadow::{
    set_shape_shadow_and_reserialize, set_shape_shadow_and_reserialize_recording, ShapeShadowEdit,
};
pub use self::shape_copy::{
    copy_shape_to_part_and_reserialize_recording, duplicate_shape_and_reserialize,
    duplicate_shape_and_reserialize_recording,
};
pub use self::shape_lifecycle::{
    add_shape_and_reserialize, add_shape_and_reserialize_recording, delete_shape_and_reserialize,
    delete_shape_and_reserialize_recording, NewShapeKind, NewShapeSpec,
};
pub use self::slide_add::{add_slide_and_reserialize, add_slide_and_reserialize_recording};
pub use self::slide_from_layout::add_layout_slide_and_reserialize_recording;
pub use self::slide_lifecycle::{
    delete_slide_and_reserialize_recording, duplicate_slide_and_reserialize_recording,
    reorder_slide_and_reserialize_recording,
};
pub use self::slide_props::{
    set_slide_name_and_reserialize_recording, set_slide_show_and_reserialize_recording,
    set_slide_size_and_reserialize_recording, SLIDE_SIZE_PRESETS,
};
pub use self::table::{
    edit_table_and_reserialize_recording, TableEdit, TableEditError, TABLE_MAX_LINES,
    TABLE_MAX_SIZE_EMU, TABLE_MIN_SIZE_EMU,
};
pub use self::table_new::{add_table_and_reserialize_recording, NewTableSpec};
pub use self::table_view::{table_facts, CellFacts, TableFacts};
pub use self::title::{add_title_and_reserialize, add_title_and_reserialize_recording};
pub use self::transform::{
    set_shape_transform_and_reserialize, set_shape_transform_and_reserialize_recording,
    ShapeTransformEdit,
};
pub use self::transition::{
    read_slide_transition, set_slide_transition_and_reserialize_recording, SlideTransitionView,
    TransitionEffect, TransitionSide, TransitionSpeed, TransitionWrite,
};
pub use self::z_order::{
    reorder_shape_z_order_and_reserialize, reorder_shape_z_order_and_reserialize_recording,
    ZOrderMove,
};
pub use crate::emit::{ShadowEdit, SoftEdgeEdit};
