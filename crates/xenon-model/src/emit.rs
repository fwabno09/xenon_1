//! First-slice path-splice re-emit: given one already-lifted, already-
//! mutated [`LiftedPart`](crate::tree::LiftedPart) (produced by [`crate::lift::lift_part`] against
//! some original [`RawTree`](xenon_xml::rawtree::RawTree), then mutated in place via any combination of
//! [`crate::tree::RunProps::set_solid_fill_rgb`], [`crate::tree::RunProps::set_bold`],
//! [`crate::tree::RunProps::set_italic`], and
//! [`crate::tree::RunProps::set_underline`]/[`crate::tree::RunProps::set_underline_kind`]),
//! rebuild that part's **complete** bytes — root start tag through root
//! end tag — with every byte outside the one edited run's `a:rPr`
//! unchanged from the original. Color is a *child element* of `a:rPr`
//! (`a:solidFill`, schema-ordered among `a:rPr`'s other typed children —
//! see `emit_run_props`'s own reasoning below); bold/italic/underline
//! are `a:rPr`'s own *attributes* (unordered, on its start tag) — the two
//! need genuinely different splice mechanisms, [`wrap_element`](self::raw::wrap_element)'s
//! content-only rewrite for the former,
//! `build_run_props_start_tag`/[`wrap_run_props`](self::text::wrap_run_props)'s start-tag rewrite
//! for the latter, composed together in `emit_run_props`.
//!
//! This is the write-side counterpart of [`crate::capture::capture_children`]
//! (the read-time half of the App K B.5/B.47 contract), but it does **not**
//! call `capture_children` again: every typed struct [`crate::lift::lift_part`]
//! already produced carries the exact [`ChildRef`](crate::tree::ChildRef) (parse-time ordinal +
//! source node index) and [`UnknownBag`](xenon_xml::emit::UnknownBag) that a second `capture_children`
//! call with the same predicate would recompute — they *are* that
//! function's own output, stored on the model. Re-deriving them a second
//! time from raw predicates would risk drifting from `lift.rs`'s real
//! predicates and would need several of its private `NsIndex`/`Family`
//! helpers exposed just to duplicate logic that already ran once, correctly,
//! during the lift this module is always handed the result of. So instead:
//! every sibling **not** on the edit path is wrapped as a
//! [`RawTypedChild`](xenon_xml::emit::RawTypedChild) straight from its own original span (`tree.bytes`,
//! verbatim); the **one** child continuing down the path recurses one
//! level deeper; [`emit_children`](xenon_xml::emit::emit_children) merges the assembled typed slice against
//! the level's own already-captured [`UnknownBag`](xenon_xml::emit::UnknownBag); the result is wrapped
//! between that level's own original start/end tag bytes
//! ([`wrap_element`](self::raw::wrap_element)) and handed back up.
//!
//! **Known limitation, stated honestly (not silently claimed correct):**
//! when the target run had *no* prior color at all (`RunProps::color` was
//! `None`), the freshly-inserted `a:solidFill` is placed correctly
//! relative to `a:rPr`'s *other typed* children (`a:latin`/`a:ea`/`a:cs`/
//! `a:highlight` — schema-first among that subset, so it always sorts to
//! the front of them). It is **not** guaranteed correctly ordered against
//! *untyped* `a:rPr` children recorded only in the bag (`a:ln`,
//! `a:effectLst`, `a:uLn`/`a:uFill`, …) that happened to sit before every
//! typed sibling at capture time (anchored [`Anchor::AtStart`](xenon_xml::emit::Anchor::AtStart)) but whose
//! true ECMA schema position is *after* the fill-choice slot (`a:effectLst`
//! in particular). [`emit_children`](xenon_xml::emit::emit_children)'s anchor model has no notion of "a
//! typed child inserted between two anchor points" for a child that did
//! not exist at capture time — a structural gap in the merge algorithm
//! itself, not specific to this slice, and out of scope to fix here. Every
//! test this slice ships avoids exercising that combination; a general
//! writer would need to close it.
//!
//! **This module's second, SHAPE-level edit kind** (as of this slice):
//! given a [`LiftedPart`](crate::tree::LiftedPart) mutated instead via
//! [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`] (reached
//! through [`crate::tree::SpPr::xfrm_or_insert`]), rebuild the same way —
//! every sibling not on the edit path wrapped verbatim, the one shape on
//! the path recursed one level deeper into its own `p:spPr`/`a:xfrm`
//! (never into its `p:txBody` — a shape-transform edit and a run-style
//! edit are always two different edit kinds, never combined in one call,
//! see [`EditKind`]'s own doc comment). `a:off`/`a:ext` are BOTH `a:xfrm`'s
//! own *child elements* (schema-ordered, exactly like `a:solidFill` under
//! `a:rPr`), so this new path reuses [`wrap_element`](self::raw::wrap_element)'s content-only
//! splice mechanism throughout for `a:off`/`a:ext` — `a:xfrm`'s own `rot`/
//! `flipH`/`flipV` *attributes* were deferred scope as of this original
//! slice (see [`crate::edit::ShapeTransformEdit`]'s own doc comment
//! history), so this original slice had no shape-level counterpart to
//! `build_run_props_start_tag`'s start-tag rewrite at all. See
//! [`emit_sp_pr`](self::xfrm::emit_sp_pr)/[`emit_xfrm`](self::xfrm::emit_xfrm)'s own doc comments for the descent this new
//! path takes: `emit_shape` -> `emit_sp_pr` (mirrors `emit_run`'s own
//! shape) -> `emit_xfrm` (mirrors `emit_run_props`'s own shape).
//!
//! **A later slice closed that deferred scope**:
//! [`crate::tree::Xfrm::set_rotation`]/[`crate::tree::Xfrm::set_flip_h`]/
//! [`crate::tree::Xfrm::set_flip_v`] mutate `a:xfrm`'s own three
//! attributes; [`XfrmAttrsEdit`] carries which of them one edit
//! touched (a fourth, attribute-level signal alongside [`XfrmChildEdit`]'s
//! child-element one), and `build_xfrm_start_tag` is the shape-level
//! counterpart of `build_run_props_start_tag` this module's own doc
//! comment above said didn't exist yet — reached only when at least one
//! attribute was actually touched (see [`emit_xfrm`](self::xfrm::emit_xfrm)/[`XfrmAttrsEdit`]'s
//! own doc comments for the full four-combination reasoning: pre-existing-
//! vs-fresh `a:xfrm` crossed with touched-vs-untouched attributes).
//!
//! **This module's third edit kind** (as of this slice), back down at the
//! RUN level alongside the first: given a [`LiftedPart`](crate::tree::LiftedPart) mutated instead by
//! setting [`crate::tree::Run::text`] directly (a text edit is simply
//! `run.text = new_value` on the model side — [`crate::tree::Run::text`]
//! is already the fully-decoded value, there is no setter method to call,
//! unlike every `RunProps`/`Xfrm` field this module's other two edit kinds
//! mutate through), rebuild the SAME way `RunStyle` already does — one
//! target run recursed, every sibling (other runs, other paragraphs, other
//! shapes) wrapped verbatim — through the identical shape/txBody/paragraph
//! descent `emit_shape`/[`emit_txbody`](self::text::emit_txbody)/`emit_paragraph` already walk
//! for a style edit; only the LEAF-level handling inside `emit_run`
//! itself differs by edit kind, now expressed as [`RunEdit`] (the
//! generalization of what those three functions used to hardcode as a bare
//! `color_edit: ColorEdit` parameter before this slice). Unlike the
//! `RunStyle`/`ShapeTransform` split (two genuinely different subtrees,
//! `p:txBody` vs `p:spPr`), `RunText` shares `RunStyle`'s exact subtree
//! choice — both always recurse into `p:txBody` and copy `p:spPr` verbatim
//! — so no new shape-level or txBody-level descent function was needed,
//! only `emit_run`'s own leaf grew a second arm. See [`RunEdit`]/
//! [`TextEdit`]'s own doc comments for the edit-signal shape, and
//! `emit_run`'s own doc comment for the two arms themselves.
//!
//! **Reach through `p:grpSp`** (as of this slice): every earlier slice's
//! own doc comment above states the target shape must be TOP-LEVEL on
//! `p:spTree` — "a target nested inside a `p:grpSp` is out of scope". This
//! slice closes that for all three edit kinds at once, by making the
//! LOCATE step (`crate::edit::find_shape_mut`) and this module's own
//! EMIT/splice step both recurse into [`ShapeNode::Group`](crate::tree::ShapeNode::Group). The splice
//! side adds exactly one new descent function, `emit_group`, mirroring
//! `emit_sp_tree`'s own exact structure one level down for one group's
//! own `children`, genuinely recursively — a target nested `k` `p:grpSp`
//! levels deep recurses through `k` calls to `emit_group`, not one
//! hardcoded extra level — and one new read-only helper,
//! [`shape_or_subtree_contains`], used by both `emit_sp_tree` (to decide
//! whether to recurse into a top-level `Group` instead of failing outright)
//! and `emit_group` itself (to decide, among one group's own children,
//! which ONE to recurse into vs. raw-copy verbatim). This module's own
//! established "every sibling not on the edit path is wrapped as a
//! [`RawTypedChild`](xenon_xml::emit::RawTypedChild) straight from its own original span, verbatim"
//! principle (this doc comment's own opening paragraph) is exactly what
//! `emit_group` applies to a group's own untouched children — a `p:grpSp`
//! element's own start/end tag and its own `p:grpSpPr` child are preserved
//! untouched by `emit_group`, same as every other ancestor this module
//! ever wraps ([`wrap_element`](self::raw::wrap_element)'s own doc comment: "no ancestor's own
//! attributes are ever touched by this module"); only the ONE child
//! actually on the path gets rebuilt. A group's own `p:grpSpPr/a:xfrm`
//! (child-coordinate-space, `chOff`/`chExt`-bearing) stays out of scope as
//! an edit TARGET itself — this slice only extends REACH THROUGH a group
//! to find a `Shape`/`Connector` inside one, it does not add `p:grpSp`
//! itself, or `p:pic`/`p:graphicFrame` inside one, as new editable kinds
//! (unchanged from every earlier slice's own scope statement).
//!
//! **This module's first APPEND path** (as of this slice), structurally
//! different from every edit kind above it: every function above this
//! point SPLICES one already-existing element somewhere inside `tree`
//! (recursing to it, wrapping every sibling verbatim from its own source
//! span); [`emit_part_with_appended_shape`]/[`synthesize_new_shape_xml`]
//! instead synthesize a brand-new `<p:sp>` with NO source span at all and
//! append it as `p:spTree`'s own new last top-level child -- see
//! [`crate::edit::add_shape_and_reserialize`]'s own doc comment for the
//! full orchestration and v1 scope statement this serves. Because
//! appending never needs to "find" an existing target the way every
//! `emit_*` function above it does, this whole path is INFALLIBLE (plain
//! `Vec<u8>` returns, no `Option`) once the part itself is confirmed
//! shape-bearing by `lift_part` -- see [`emit_part_with_appended_shape`]'s
//! own doc comment.
//!
//! **This module's first REORDER path** (as of this slice), a third
//! shape this module now offers alongside "splice one already-existing
//! element in place" (every function before the append path above) and
//! "append one brand-new element at the very end" (the append path
//! immediately above this paragraph):
//! [`emit_part_with_reordered_shape`]/`emit_sp_tree_reordered`/
//! `emit_group_reordered` re-emit an existing parent's children in a
//! DIFFERENT ORDER -- no element's own content changes at all, only which
//! array position its already-existing, byte-verbatim span gets
//! concatenated at. This relies on one fact about
//! [`xenon_xml::emit::emit_children`] that every earlier function in this
//! module never needed to depend on, so it is worth stating explicitly
//! here rather than only in that function's own doc comment: **output
//! order is the `typed` SLICE's own array/iteration order, never
//! [`xenon_xml::emit::TypedChild::ordinal`]** -- `ordinal` only decides
//! where each [`UnknownBag`](xenon_xml::emit::UnknownBag) entry anchored relative to that child
//! flushes (so an unknown sibling anchored `AfterTyped(k)` follows
//! whichever surviving child originally carried ordinal `k` to that
//! child's NEW array position, not its old one -- a reorder carries that
//! unknown sibling along with its anchor point, never leaves it behind).
//! Every OTHER function in this module that builds an
//! `items: Vec<RawTypedChild>` sorts it by `ordinal.unwrap_or(u32::MAX)`
//! before handing it to [`merged_content`](self::raw::merged_content), specifically to RESTORE true
//! document order after building `items` in some other, more convenient
//! construction order (see e.g. `emit_run_props`'s own
//! `ColorEdit::Replaced` arm) -- `emit_sp_tree_reordered`/
//! `emit_group_reordered` are the one place in this module that must
//! NOT do that: sorting by ordinal after deliberately reordering the
//! array would silently undo the very reorder this path exists to
//! produce. Confirmed by reading `emit_children`'s own doc comment
//! directly before writing a single line of this path, not assumed.
//!
//! Because a reorder changes no element's own content, every child at the
//! reordered level -- including the target itself -- gets the identical
//! [`raw_typed`](self::raw::raw_typed) verbatim-wrap treatment; there is no "recurse into the
//! one child on the edit path, wrap every other child verbatim" split the
//! way every earlier splice function in this module needs.
//! `emit_sp_tree_reordered`/`emit_group_reordered` still recurse
//! THROUGH every ancestor level between the root and the target's own
//! immediate parent (mirroring `emit_sp_tree`/`emit_group`'s own
//! [`shape_or_subtree_contains`]-driven descent) -- only the LEAF level
//! (the one list `shape_id` is a DIRECT member of) differs: reorder every
//! child there instead of recursing into exactly one.
//!
//! `lifted.tree.shapes` (or the target's own immediate parent group's
//! `children`) is assumed **already reordered in place** by
//! `crate::edit::reorder_shape_in_place` before this module is ever
//! called -- the identical "mutate the model first, then re-derive bytes
//! from the already-mutated model" split
//! [`crate::edit::set_shape_transform_and_reserialize`]/[`emit_xfrm`](self::xfrm::emit_xfrm)
//! already establish for a scalar field; this path is simpler than that
//! one only because there is no scalar VALUE to read back out of the
//! model at the leaf -- the model's own current array order already IS
//! the entire "what changed" signal, so `emit_sp_tree_reordered`/
//! `emit_group_reordered` take no `direction`/`ZOrderMove` parameter at
//! all.
//!
//! **This module's first DELETE path for a whole shape/node** (as of the
//! shape-lifecycle slice that also added duplicate, immediately below):
//! [`emit_part_with_deleted_shape`]/`emit_sp_tree_with_deleted_shape`/
//! `emit_group_with_deleted_shape` re-emit an existing parent's children
//! with ONE of them left out entirely -- the target's own
//! [`RawTypedChild`](xenon_xml::emit::RawTypedChild) is simply never pushed into the `items` slice handed
//! to [`merged_content`](self::raw::merged_content)/[`emit_children`](xenon_xml::emit::emit_children), so that function's own
//! already-documented anchor-degradation projection (its own doc comment:
//! "an entry anchored to a deleted sibling joins the flush point of the
//! nearest surviving predecessor") does the rest of the work -- no new
//! degradation logic is needed in this module for this path, only the
//! omission itself. Unlike every splice path above it (which recurses
//! into exactly the one child on the edit path and wraps every other
//! child verbatim), and unlike the reorder path immediately above (which
//! wraps EVERY child, including the target, verbatim, just in a different
//! array order), this path wraps every child verbatim EXCEPT the target,
//! which it wraps not at all. See
//! [`crate::edit::delete_shape_and_reserialize`]'s own doc comment for the
//! full v1 scope statement, most notably: every [`ShapeNode`](crate::tree::ShapeNode) variant is a
//! valid target (`p:sp`/`p:cxnSp`/`p:pic`/`p:grpSp`/`p:graphicFrame`
//! alike, broader than every splice path above it), and an ancestor group
//! left empty by the deletion is left in place, never itself removed.
//! [`shape_or_subtree_contains`] is `pub(crate)` as of this slice
//! specifically so [`crate::edit::delete_shape_and_reserialize`]'s own
//! locate step can reuse the identical containment predicate this path's
//! own descent already uses, rather than a second, independently-
//! maintained copy of the same check.
//!
//! **This module's first DUPLICATE (clone-as-sibling) path**, paired with
//! delete immediately above:
//! [`emit_part_with_duplicated_shape`]/`emit_sp_tree_with_duplicated_shape`
//! insert an already-cloned [`RawTypedChild`](xenon_xml::emit::RawTypedChild) (one of
//! [`clone_shape_with_new_id`]'s/[`clone_picture_with_new_id`]'s/
//! [`clone_graphic_frame_with_new_id`]'s own output, built separately,
//! BEFORE this path ever runs -- the same "caller hands this path
//! already-finished bytes to splice in" division of labor
//! [`emit_part_with_appended_shape`] already established for its own
//! `new_shape_bytes` parameter) immediately after the original's own
//! array entry -- `ordinal: None` (a fresh child, same "new children never
//! attract anchors" posture the append path already established), array
//! POSITION (not the ordinal value) being what actually places it as the
//! original's own next sibling in the output, since [`emit_children`](xenon_xml::emit::emit_children)
//! emits typed children in exactly the array order it is handed. Scoped
//! to TOP-LEVEL `p:sp`/`p:cxnSp`/`p:pic`/`p:graphicFrame` only,
//! deliberately narrower than delete's own all-five-kinds/any-depth reach
//! (`p:grpSp` remains the one kind still open) -- see
//! [`crate::edit::duplicate_shape_and_reserialize`]'s own doc comment for
//! the full v1 scope statement and the reasoning behind that asymmetry.
//! [`clone_shape_with_new_id`]/[`clone_graphic_frame_with_new_id`] are
//! each a direct SOURCE-SPAN splice, not a walk through this module's own
//! typed-child/anchor machinery at all -- see either function's own doc
//! comment for why (`p:cNvPr` is not a typed child at any level this
//! crate's model captures with a [`ChildRef`](crate::tree::ChildRef)).
//!
//! **This module's first PARAGRAPH-lifecycle path** (as of this slice),
//! one level DOWN from every shape-level path above it: [`ParagraphOp`]/
//! [`emit_part_with_paragraph_op`]/`paragraph_op_sp_tree`/
//! `paragraph_op_group`/`paragraph_op_shape`/
//! `emit_txbody_with_paragraph_op` splice or omit one `a:p` within a
//! target shape's own `p:txBody`, for
//! [`crate::edit::insert_paragraph_and_reserialize`]/
//! [`crate::edit::delete_paragraph_and_reserialize`]. Insert reuses the
//! append path's own "genuinely new bytes, no source span to slice" shape
//! ([`synthesize_new_paragraph_xml`], mirroring
//! [`synthesize_new_shape_xml`]) but at an ARBITRARY array position, not
//! only the end -- placed correctly by nothing more than array PUSH ORDER
//! (this module's own reorder-path paragraph above already established
//! the load-bearing fact this relies on too: `emit_children` emits typed
//! children in exactly the `typed` slice's own array order, `ordinal`
//! only ever deciding where a bag entry flushes). Delete reuses the
//! whole-shape delete path's own "simply never push the target's own
//! `RawTypedChild`" mechanism, one level down (`a:p` within `p:txBody`
//! instead of a `ShapeNode` within `p:spTree`/`p:grpSp`'s own children) --
//! `emit_children`'s own anchor-degradation projection again does the
//! rest, no new logic needed here for that part.
//!
//! **Why a separate, narrower [`ParagraphOp`] enum instead of two more
//! [`EditKind`] variants reusing `emit_shape`/`emit_group`/
//! `emit_sp_tree` directly** (a real alternative, considered and
//! rejected): [`EditKind`] derives `Copy`, and `emit_sp_tree`'s/
//! `emit_group`'s own group-aware `for` loops each MOVE their
//! `edit_kind: EditKind` parameter into exactly one iteration's own
//! `match` arm, guarded only by a runtime `!found` flag -- something the
//! borrow checker only accepts when the moved type is `Copy` (moving a
//! non-`Copy` value conditionally inside a loop body is rejected as a
//! possible double-move on a later iteration, even though `!found` makes
//! that unreachable at runtime). [`ParagraphOp::Insert`]'s own fresh
//! paragraph bytes are a genuinely new `Vec<u8>` with no source span (the
//! same shape [`add_shape_and_reserialize`](crate::edit::add_shape_and_reserialize)'s own new element already has,
//! one level up) -- embedding an OWNED `Vec<u8>` directly in [`EditKind`]
//! would strip `Copy` from the whole enum and break those two existing,
//! actively-shared functions' own already-working code. [`ParagraphOp`]
//! instead carries that payload as a borrowed `&'a [u8]` (references are
//! always `Copy`, whatever they point to), staying `Copy` itself, so its
//! OWN small, parallel group-aware descent below can reuse the identical
//! "move a `Copy` signal into one loop iteration" shape --
//! [`shape_or_subtree_contains`] itself (a pure, side-effect-free
//! predicate) is reused directly, unmodified; only the three descent
//! functions are new, narrowly-scoped siblings of
//! `emit_shape`/`emit_group`/`emit_sp_tree`, not edits to them.

//!
//! **This module's own run-list-structural path** (as of this slice) --
//! [`RunOp::Insert`]/[`RunOp::Delete`] change how MANY runs one paragraph
//! has, never any run's own content -- the run-level sibling-insertion/
//! removal counterpart of `set_run_text_and_reserialize`'s own single-run
//! REPLACE (see [`crate::edit::insert_run_and_reserialize`]/
//! [`crate::edit::delete_run_and_reserialize`]'s own doc comments for the
//! full scope statement). Deliberately **not** routed through
//! [`EditKind`]/[`emit_edited_part`]/`emit_shape` the way `RunStyle`/
//! `RunText` are: [`EditKind`]'s existing group-descent loops
//! (`emit_sp_tree`/`emit_group`) re-copy `edit_kind` once per sibling
//! scanned, relying on its `Copy` derive; a fresh run's own owned
//! `Vec<u8>` payload ([`RunOp::Insert`]'s own `run_bytes`) would strip
//! that. Rather than dropping `Copy` from an actively-shared type,
//! [`RunOp`] is its own small enum, threaded by REFERENCE through its own
//! wholly parallel shape/txBody/paragraph descent --
//! `emit_sp_tree_run_op`/`emit_group_run_op` mirror
//! `emit_sp_tree`/`emit_group`'s own exact group-aware reach (the same
//! [`shape_or_subtree_contains`] test, reused unchanged) down to
//! `emit_shape_run_op`/`emit_txbody_run_op`/`emit_paragraph_run_op`,
//! which mirror `emit_shape_run_edit`/[`emit_txbody`](self::text::emit_txbody)/`emit_paragraph`'s
//! own three-level shape. [`emit_part_with_run_op`] is the top-level
//! entry, the same 3-level `p:spTree`/`p:cSld`/root wrap-up
//! [`emit_edited_part`]/[`emit_part_with_appended_shape`] already
//! establish, restated as its own parallel function rather than shared --
//! kept this way so a change to either path can never silently ripple
//! into the other while both are this young.
//!
//! **Deletion needs no special-casing**: excluding the target run from
//! the rebuilt `items` slice handed to [`merged_content`](self::raw::merged_content) is the whole
//! mechanism -- [`xenon_xml::emit::emit_children`]'s own documented
//! anchor-degradation rule ("an entry anchored to a deleted sibling joins
//! the flush point of the nearest surviving predecessor") already does
//! the rest, unaided, at any position (first run, a middle run, or the
//! last).
//!
//! **Insertion needs one narrow, real fix**: appending a fresh run AFTER
//! every existing run (`at_run_index == para.runs.len()`) cannot go
//! through the generic merge unmodified.
//! [`xenon_xml::capture::capture_children`] never produces
//! [`Anchor::AtEnd`](xenon_xml::emit::Anchor::AtEnd) (that module's own doc comment) -- so `a:endParaRPr`,
//! when present ([`crate::tree::Paragraph`]'s own doc comment: real,
//! common, "not in the P0 subset and stays in this bag" -- confirmed
//! against `corpus/00_smoke`'s own real fixtures before writing this, not
//! assumed: `ascii-text.pptx`/`one-title.pptx` both author one), is
//! always anchored [`Anchor::AfterTyped`](xenon_xml::emit::Anchor::AfterTyped) the paragraph's own PRE-INSERT
//! last typed sibling. A plain `ordinal: None` append (the mechanism
//! `emit_sp_tree_with_appended_shape` already uses one level up) would
//! flush that anchor immediately after the OLD last run -- strictly
//! BEFORE the freshly appended one -- producing a run/`a:endParaRPr`/run
//! byte order, ECMA-376 `CT_TextParagraph`-invalid (`endParaRPr?` must
//! trail every run, never precede one). `emit_paragraph_with_appended_run`
//! is this slice's own targeted bypass for exactly this one splice
//! position -- see its own doc comment for the mechanism -- mirroring
//! [`emit_sp_pr`](self::xfrm::emit_sp_pr)'s own established bypass for the structurally symmetric
//! problem one level up (a freshly-inserted `a:xfrm` needing to land
//! BEFORE `p:spPr`'s own `AtStart` bag content). Insertion at any OTHER
//! position never hits this: a run that SURVIVES in the rebuilt list
//! keeps resolving its own trailing bag content correctly regardless of
//! what freshly-inserted, `ordinal: None` sibling now sits before it in
//! the array -- `emit_children` locates a bag entry's flush point by the
//! SURVIVING ordinal's own current ARRAY POSITION, never by anything
//! about what else was inserted around it.
//!
//! **This module's first `p:cSld`-level path** (as of this slice), a
//! third TREE LEVEL this module now splices at, alongside `p:spTree`
//! (every function above this one) and nothing above `p:cSld` itself:
//! [`synthesize_bg_pr_xml`]/[`emit_part_with_bg`] target `p:cSld/p:bg`
//! (ECMA `CT_Background`), a SIBLING of `p:spTree`, reached without ever
//! recursing into the shape tree at all -- [`emit_part_with_bg`] takes no
//! `shape_id`, unlike every function above it. Its own two cases
//! (`lifted.bg` already `Some` vs. `None`) mirror [`emit_sp_pr`](self::xfrm::emit_sp_pr)'s own
//! pre-existing-vs-fresh-`a:xfrm` split one level down: an existing
//! `p:bg`'s CONTENT is replaced wholesale via [`wrap_element`](self::raw::wrap_element) (its own
//! start/end tag, and so `@showMasterBg`, reused verbatim); a fresh
//! `p:bg` is prepended directly ahead of `p:spTree`, the same
//! bypass-the-generic-merge technique [`emit_sp_pr`](self::xfrm::emit_sp_pr)'s own fresh-`a:xfrm`
//! case already established, needed here for the identical reason:
//! `p:cSld`'s pre-existing bag content was captured against a world where
//! `p:spTree` alone was typed, so a freshly-inserted (`ordinal: None`)
//! sibling can never be placed ahead of it through
//! [`xenon_xml::emit::emit_children`]'s own anchor merge alone. See
//! [`emit_part_with_bg`]'s own doc comment for the full case-by-case
//! reasoning.
//!
//! **This module's own PARAGRAPH-BULLET path** (as of this slice), one
//! schema level down from the `p:cSld`-level path immediately above and a
//! sibling of the "first PARAGRAPH-lifecycle path"/run-list path further
//! up: [`ParagraphBulletOp`]/[`emit_part_with_paragraph_bullet_op`]/
//! `paragraph_bullet_op_sp_tree`/`paragraph_bullet_op_group`/
//! `paragraph_bullet_op_shape`/`emit_txbody_with_bullet_op`/
//! `emit_paragraph_with_bullet_op` splice one paragraph's own `a:pPr`
//! bullet-choice-group child (`a:buNone`/`a:buChar`/`a:buAutoNum`) for
//! [`crate::edit::set_paragraph_bullet_and_reserialize`] — mirrors
//! [`ParagraphOp`]'s own "small, `Copy`, lifetime-parameterized type,
//! threaded through its own parallel group-aware descent rather than one
//! more [`EditKind`] variant" shape (reusing [`shape_or_subtree_contains`]
//! unchanged), for the identical reason: a genuinely fresh byte buffer
//! payload with no permanent model object behind it in the general case.
//! Splicing INTO an already-existing `a:pPr` (`emit_para_props_with_bullet`)
//! needed its own new technique, different from both `a:xfrm`-in-`p:spPr`
//! (the bullet-choice slot is not schema-first or schema-last among
//! `a:pPr`'s OTHER typed children, so neither "prepend" nor "append,
//! sort by ordinal" places it correctly) and `p:spPr`'s own direct fill
//! choice (`a:pPr`'s sibling typed fields are already cleanly typed, not
//! deliberately bag-only the way fill/`a:ln` are, so no JIT raw-children
//! scan was needed here) — see that function's own doc comment for the
//! "before"/bullet/"after" three-way split this splice uses instead.
//! `synthesize_fresh_p_pr_xml` is this path's own fresh-insert case,
//! mirroring [`synthesize_new_paragraph_xml`]'s "genuinely new bytes, no
//! source span" shape one level up. [`render_bullet_xml`]/[`BulletWrite`]
//! render the caller's already-validated edit request to bytes before any
//! of the above ever runs — the first write path in this crate to splice a
//! caller-supplied Unicode value into an XML ATTRIBUTE rather than element
//! content, needing its own small attribute-value escaper
//! (`push_escaped_attr_char`) `xenon_xml::text::escape_text`'s own
//! element-content-only rules do not cover.

mod adjust;
mod background;
mod bullet;
mod edit_kind;
mod edits_shape;
mod edits_text;
mod effect;
mod fill;
mod group;
mod line;
mod para_props;
mod paragraph_op;
mod part;
mod raw;
mod reorder;
mod run_op;
mod shape_add;
mod shape_delete;
mod shape_duplicate;
mod text;
mod title;
mod xfrm;

pub use self::adjust::AttrEdit;
pub(crate) use self::adjust::{
    blip_fill_with_crop, build_start_tag_with_attrs, cnvpr_with_identity,
    part_with_rewritten_attrs, shape_preset_name,
};
pub use self::background::emit_part_with_bg;
pub(crate) use self::background::synthesize_bg_pr_xml;
pub(crate) use self::bullet::render_bullet_xml;
pub use self::bullet::{emit_part_with_paragraph_bullet_op, BulletWrite, ParagraphBulletOp};
pub use self::edit_kind::{ChildEdit, EditKind};
pub use self::edits_shape::{
    AdjustWrite, DashKind, FillWrite, GradientKindWrite, GradientStopWrite, GradientWrite,
    IdentityWrite, LineCapKind, LineEndKind, LineEndSize, LineEndWrite, LineJoinKind, LnFillEdit,
    LnWrite, ShadowEdit, ShadowWrite, SoftEdgeEdit, XfrmAttrsEdit, XfrmChildEdit, XfrmEdit,
};
pub use self::edits_text::{
    AlignEdit, BodyPropsEdit, ColorEdit, HlinkEdit, ParaPropsEdit, RunEdit, TextEdit,
};
pub use self::group::{emit_part_with_new_group, emit_part_with_ungrouped_group};
pub(crate) use self::paragraph_op::synthesize_new_paragraph_xml;
pub use self::paragraph_op::{emit_part_with_paragraph_op, ParagraphOp};
pub use self::part::emit_edited_part;
pub(crate) use self::part::shape_or_subtree_contains;
pub use self::reorder::emit_part_with_reordered_shape;
pub(crate) use self::run_op::synthesize_new_run_xml;
pub use self::run_op::{emit_part_with_run_op, RunOp};
pub use self::shape_add::emit_part_with_appended_shape;
pub(crate) use self::shape_add::{
    escape_attr_value, synthesize_new_connector_xml, synthesize_new_picture_xml,
    synthesize_new_shape_xml,
};
pub use self::shape_delete::emit_part_with_deleted_shape;
pub use self::shape_duplicate::emit_part_with_duplicated_shape;
pub(crate) use self::shape_duplicate::{
    clone_graphic_frame_with_new_id, clone_picture_with_new_id, clone_shape_with_new_id,
};
pub(crate) use self::text::clone_run_with_text;
pub use self::title::emit_part_with_replaced_top_level_shape;
pub(crate) use self::title::{
    emit_shape_with_replaced_txbody, synthesize_new_title_placeholder_xml,
    synthesize_new_txbody_xml,
};
