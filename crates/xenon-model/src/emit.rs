//! First-slice path-splice re-emit: given one already-lifted, already-
//! mutated [`LiftedPart`] (produced by [`crate::lift::lift_part`] against
//! some original [`RawTree`], then mutated in place via any combination of
//! [`crate::tree::RunProps::set_solid_fill_rgb`], [`crate::tree::RunProps::set_bold`],
//! [`crate::tree::RunProps::set_italic`], and
//! [`crate::tree::RunProps::set_underline`]/[`crate::tree::RunProps::set_underline_kind`]),
//! rebuild that part's **complete** bytes — root start tag through root
//! end tag — with every byte outside the one edited run's `a:rPr`
//! unchanged from the original. Color is a *child element* of `a:rPr`
//! (`a:solidFill`, schema-ordered among `a:rPr`'s other typed children —
//! see [`emit_run_props`]'s own reasoning below); bold/italic/underline
//! are `a:rPr`'s own *attributes* (unordered, on its start tag) — the two
//! need genuinely different splice mechanisms, [`wrap_element`]'s
//! content-only rewrite for the former,
//! [`build_run_props_start_tag`]/[`wrap_run_props`]'s start-tag rewrite
//! for the latter, composed together in [`emit_run_props`].
//!
//! This is the write-side counterpart of [`crate::capture::capture_children`]
//! (the read-time half of the App K B.5/B.47 contract), but it does **not**
//! call `capture_children` again: every typed struct [`crate::lift::lift_part`]
//! already produced carries the exact [`ChildRef`] (parse-time ordinal +
//! source node index) and [`UnknownBag`] that a second `capture_children`
//! call with the same predicate would recompute — they *are* that
//! function's own output, stored on the model. Re-deriving them a second
//! time from raw predicates would risk drifting from `lift.rs`'s real
//! predicates and would need several of its private `NsIndex`/`Family`
//! helpers exposed just to duplicate logic that already ran once, correctly,
//! during the lift this module is always handed the result of. So instead:
//! every sibling **not** on the edit path is wrapped as a
//! [`RawTypedChild`] straight from its own original span (`tree.bytes`,
//! verbatim); the **one** child continuing down the path recurses one
//! level deeper; [`emit_children`] merges the assembled typed slice against
//! the level's own already-captured [`UnknownBag`]; the result is wrapped
//! between that level's own original start/end tag bytes
//! ([`wrap_element`]) and handed back up.
//!
//! **Known limitation, stated honestly (not silently claimed correct):**
//! when the target run had *no* prior color at all (`RunProps::color` was
//! `None`), the freshly-inserted `a:solidFill` is placed correctly
//! relative to `a:rPr`'s *other typed* children (`a:latin`/`a:ea`/`a:cs`/
//! `a:highlight` — schema-first among that subset, so it always sorts to
//! the front of them). It is **not** guaranteed correctly ordered against
//! *untyped* `a:rPr` children recorded only in the bag (`a:ln`,
//! `a:effectLst`, `a:uLn`/`a:uFill`, …) that happened to sit before every
//! typed sibling at capture time (anchored [`Anchor::AtStart`]) but whose
//! true ECMA schema position is *after* the fill-choice slot (`a:effectLst`
//! in particular). [`emit_children`]'s anchor model has no notion of "a
//! typed child inserted between two anchor points" for a child that did
//! not exist at capture time — a structural gap in the merge algorithm
//! itself, not specific to this slice, and out of scope to fix here. Every
//! test this slice ships avoids exercising that combination; a general
//! writer would need to close it.
//!
//! **This module's second, SHAPE-level edit kind** (as of this slice):
//! given a [`LiftedPart`] mutated instead via
//! [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`] (reached
//! through [`crate::tree::SpPr::xfrm_or_insert`]), rebuild the same way —
//! every sibling not on the edit path wrapped verbatim, the one shape on
//! the path recursed one level deeper into its own `p:spPr`/`a:xfrm`
//! (never into its `p:txBody` — a shape-transform edit and a run-style
//! edit are always two different edit kinds, never combined in one call,
//! see [`EditKind`]'s own doc comment). `a:off`/`a:ext` are BOTH `a:xfrm`'s
//! own *child elements* (schema-ordered, exactly like `a:solidFill` under
//! `a:rPr`), so this new path reuses [`wrap_element`]'s content-only
//! splice mechanism throughout for `a:off`/`a:ext` — `a:xfrm`'s own `rot`/
//! `flipH`/`flipV` *attributes* were deferred scope as of this original
//! slice (see [`crate::edit::ShapeTransformEdit`]'s own doc comment
//! history), so this original slice had no shape-level counterpart to
//! [`build_run_props_start_tag`]'s start-tag rewrite at all. See
//! [`emit_sp_pr`]/[`emit_xfrm`]'s own doc comments for the descent this new
//! path takes: `emit_shape` -> `emit_sp_pr` (mirrors `emit_run`'s own
//! shape) -> `emit_xfrm` (mirrors `emit_run_props`'s own shape).
//!
//! **A later slice closed that deferred scope**:
//! [`crate::tree::Xfrm::set_rotation`]/[`crate::tree::Xfrm::set_flip_h`]/
//! [`crate::tree::Xfrm::set_flip_v`] mutate `a:xfrm`'s own three
//! attributes; [`XfrmAttrsEdit`] carries which of them one edit
//! touched (a fourth, attribute-level signal alongside [`XfrmChildEdit`]'s
//! child-element one), and [`build_xfrm_start_tag`] is the shape-level
//! counterpart of [`build_run_props_start_tag`] this module's own doc
//! comment above said didn't exist yet — reached only when at least one
//! attribute was actually touched (see [`emit_xfrm`]/[`XfrmAttrsEdit`]'s
//! own doc comments for the full four-combination reasoning: pre-existing-
//! vs-fresh `a:xfrm` crossed with touched-vs-untouched attributes).
//!
//! **This module's third edit kind** (as of this slice), back down at the
//! RUN level alongside the first: given a [`LiftedPart`] mutated instead by
//! setting [`crate::tree::Run::text`] directly (a text edit is simply
//! `run.text = new_value` on the model side — [`crate::tree::Run::text`]
//! is already the fully-decoded value, there is no setter method to call,
//! unlike every `RunProps`/`Xfrm` field this module's other two edit kinds
//! mutate through), rebuild the SAME way `RunStyle` already does — one
//! target run recursed, every sibling (other runs, other paragraphs, other
//! shapes) wrapped verbatim — through the identical shape/txBody/paragraph
//! descent [`emit_shape`]/[`emit_txbody`]/[`emit_paragraph`] already walk
//! for a style edit; only the LEAF-level handling inside [`emit_run`]
//! itself differs by edit kind, now expressed as [`RunEdit`] (the
//! generalization of what those three functions used to hardcode as a bare
//! `color_edit: ColorEdit` parameter before this slice). Unlike the
//! `RunStyle`/`ShapeTransform` split (two genuinely different subtrees,
//! `p:txBody` vs `p:spPr`), `RunText` shares `RunStyle`'s exact subtree
//! choice — both always recurse into `p:txBody` and copy `p:spPr` verbatim
//! — so no new shape-level or txBody-level descent function was needed,
//! only [`emit_run`]'s own leaf grew a second arm. See [`RunEdit`]/
//! [`TextEdit`]'s own doc comments for the edit-signal shape, and
//! [`emit_run`]'s own doc comment for the two arms themselves.
//!
//! **Reach through `p:grpSp`** (as of this slice): every earlier slice's
//! own doc comment above states the target shape must be TOP-LEVEL on
//! `p:spTree` — "a target nested inside a `p:grpSp` is out of scope". This
//! slice closes that for all three edit kinds at once, by making the
//! LOCATE step (`crate::edit::find_shape_mut`) and this module's own
//! EMIT/splice step both recurse into [`ShapeNode::Group`]. The splice
//! side adds exactly one new descent function, [`emit_group`], mirroring
//! [`emit_sp_tree`]'s own exact structure one level down for one group's
//! own `children`, genuinely recursively — a target nested `k` `p:grpSp`
//! levels deep recurses through `k` calls to [`emit_group`], not one
//! hardcoded extra level — and one new read-only helper,
//! [`shape_or_subtree_contains`], used by both [`emit_sp_tree`] (to decide
//! whether to recurse into a top-level `Group` instead of failing outright)
//! and [`emit_group`] itself (to decide, among one group's own children,
//! which ONE to recurse into vs. raw-copy verbatim). This module's own
//! established "every sibling not on the edit path is wrapped as a
//! [`RawTypedChild`] straight from its own original span, verbatim"
//! principle (this doc comment's own opening paragraph) is exactly what
//! [`emit_group`] applies to a group's own untouched children — a `p:grpSp`
//! element's own start/end tag and its own `p:grpSpPr` child are preserved
//! untouched by [`emit_group`], same as every other ancestor this module
//! ever wraps ([`wrap_element`]'s own doc comment: "no ancestor's own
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
//! [`emit_part_with_reordered_shape`]/[`emit_sp_tree_reordered`]/
//! [`emit_group_reordered`] re-emit an existing parent's children in a
//! DIFFERENT ORDER -- no element's own content changes at all, only which
//! array position its already-existing, byte-verbatim span gets
//! concatenated at. This relies on one fact about
//! [`xenon_xml::emit::emit_children`] that every earlier function in this
//! module never needed to depend on, so it is worth stating explicitly
//! here rather than only in that function's own doc comment: **output
//! order is the `typed` SLICE's own array/iteration order, never
//! [`xenon_xml::emit::TypedChild::ordinal`]** -- `ordinal` only decides
//! where each [`UnknownBag`] entry anchored relative to that child
//! flushes (so an unknown sibling anchored `AfterTyped(k)` follows
//! whichever surviving child originally carried ordinal `k` to that
//! child's NEW array position, not its old one -- a reorder carries that
//! unknown sibling along with its anchor point, never leaves it behind).
//! Every OTHER function in this module that builds an
//! `items: Vec<RawTypedChild>` sorts it by `ordinal.unwrap_or(u32::MAX)`
//! before handing it to [`merged_content`], specifically to RESTORE true
//! document order after building `items` in some other, more convenient
//! construction order (see e.g. [`emit_run_props`]'s own
//! `ColorEdit::Replaced` arm) -- [`emit_sp_tree_reordered`]/
//! [`emit_group_reordered`] are the one place in this module that must
//! NOT do that: sorting by ordinal after deliberately reordering the
//! array would silently undo the very reorder this path exists to
//! produce. Confirmed by reading `emit_children`'s own doc comment
//! directly before writing a single line of this path, not assumed.
//!
//! Because a reorder changes no element's own content, every child at the
//! reordered level -- including the target itself -- gets the identical
//! [`raw_typed`] verbatim-wrap treatment; there is no "recurse into the
//! one child on the edit path, wrap every other child verbatim" split the
//! way every earlier splice function in this module needs.
//! [`emit_sp_tree_reordered`]/[`emit_group_reordered`] still recurse
//! THROUGH every ancestor level between the root and the target's own
//! immediate parent (mirroring [`emit_sp_tree`]/[`emit_group`]'s own
//! [`shape_or_subtree_contains`]-driven descent) -- only the LEAF level
//! (the one list `shape_id` is a DIRECT member of) differs: reorder every
//! child there instead of recursing into exactly one.
//!
//! `lifted.tree.shapes` (or the target's own immediate parent group's
//! `children`) is assumed **already reordered in place** by
//! `crate::edit::reorder_shape_in_place` before this module is ever
//! called -- the identical "mutate the model first, then re-derive bytes
//! from the already-mutated model" split
//! [`crate::edit::set_shape_transform_and_reserialize`]/[`emit_xfrm`]
//! already establish for a scalar field; this path is simpler than that
//! one only because there is no scalar VALUE to read back out of the
//! model at the leaf -- the model's own current array order already IS
//! the entire "what changed" signal, so [`emit_sp_tree_reordered`]/
//! [`emit_group_reordered`] take no `direction`/`ZOrderMove` parameter at
//! all.
//!
//! **This module's first DELETE path for a whole shape/node** (as of the
//! shape-lifecycle slice that also added duplicate, immediately below):
//! [`emit_part_with_deleted_shape`]/[`emit_sp_tree_with_deleted_shape`]/
//! [`emit_group_with_deleted_shape`] re-emit an existing parent's children
//! with ONE of them left out entirely -- the target's own
//! [`RawTypedChild`] is simply never pushed into the `items` slice handed
//! to [`merged_content`]/[`emit_children`], so that function's own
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
//! full v1 scope statement, most notably: every [`ShapeNode`] variant is a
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
//! [`emit_part_with_duplicated_shape`]/[`emit_sp_tree_with_duplicated_shape`]
//! insert an already-cloned [`RawTypedChild`] (one of
//! [`clone_shape_with_new_id`]'s/[`clone_picture_with_new_id`]'s/
//! [`clone_graphic_frame_with_new_id`]'s own output, built separately,
//! BEFORE this path ever runs -- the same "caller hands this path
//! already-finished bytes to splice in" division of labor
//! [`emit_part_with_appended_shape`] already established for its own
//! `new_shape_bytes` parameter) immediately after the original's own
//! array entry -- `ordinal: None` (a fresh child, same "new children never
//! attract anchors" posture the append path already established), array
//! POSITION (not the ordinal value) being what actually places it as the
//! original's own next sibling in the output, since [`emit_children`]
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
//! crate's model captures with a [`ChildRef`]).
//!
//! **This module's first PARAGRAPH-lifecycle path** (as of this slice),
//! one level DOWN from every shape-level path above it: [`ParagraphOp`]/
//! [`emit_part_with_paragraph_op`]/[`paragraph_op_sp_tree`]/
//! [`paragraph_op_group`]/[`paragraph_op_shape`]/
//! [`emit_txbody_with_paragraph_op`] splice or omit one `a:p` within a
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
//! [`EditKind`] variants reusing [`emit_shape`]/[`emit_group`]/
//! [`emit_sp_tree`] directly** (a real alternative, considered and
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
//! [`emit_shape`]/[`emit_group`]/[`emit_sp_tree`], not edits to them.

//!
//! **This module's own run-list-structural path** (as of this slice) --
//! [`RunOp::Insert`]/[`RunOp::Delete`] change how MANY runs one paragraph
//! has, never any run's own content -- the run-level sibling-insertion/
//! removal counterpart of `set_run_text_and_reserialize`'s own single-run
//! REPLACE (see [`crate::edit::insert_run_and_reserialize`]/
//! [`crate::edit::delete_run_and_reserialize`]'s own doc comments for the
//! full scope statement). Deliberately **not** routed through
//! [`EditKind`]/[`emit_edited_part`]/[`emit_shape`] the way `RunStyle`/
//! `RunText` are: [`EditKind`]'s existing group-descent loops
//! ([`emit_sp_tree`]/[`emit_group`]) re-copy `edit_kind` once per sibling
//! scanned, relying on its `Copy` derive; a fresh run's own owned
//! `Vec<u8>` payload ([`RunOp::Insert`]'s own `run_bytes`) would strip
//! that. Rather than dropping `Copy` from an actively-shared type,
//! [`RunOp`] is its own small enum, threaded by REFERENCE through its own
//! wholly parallel shape/txBody/paragraph descent --
//! [`emit_sp_tree_run_op`]/[`emit_group_run_op`] mirror
//! [`emit_sp_tree`]/[`emit_group`]'s own exact group-aware reach (the same
//! [`shape_or_subtree_contains`] test, reused unchanged) down to
//! [`emit_shape_run_op`]/[`emit_txbody_run_op`]/[`emit_paragraph_run_op`],
//! which mirror [`emit_shape_run_edit`]/[`emit_txbody`]/[`emit_paragraph`]'s
//! own three-level shape. [`emit_part_with_run_op`] is the top-level
//! entry, the same 3-level `p:spTree`/`p:cSld`/root wrap-up
//! [`emit_edited_part`]/[`emit_part_with_appended_shape`] already
//! establish, restated as its own parallel function rather than shared --
//! kept this way so a change to either path can never silently ripple
//! into the other while both are this young.
//!
//! **Deletion needs no special-casing**: excluding the target run from
//! the rebuilt `items` slice handed to [`merged_content`] is the whole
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
//! [`Anchor::AtEnd`] (that module's own doc comment) -- so `a:endParaRPr`,
//! when present ([`crate::tree::Paragraph`]'s own doc comment: real,
//! common, "not in the P0 subset and stays in this bag" -- confirmed
//! against `corpus/00_smoke`'s own real fixtures before writing this, not
//! assumed: `ascii-text.pptx`/`one-title.pptx` both author one), is
//! always anchored [`Anchor::AfterTyped`] the paragraph's own PRE-INSERT
//! last typed sibling. A plain `ordinal: None` append (the mechanism
//! [`emit_sp_tree_with_appended_shape`] already uses one level up) would
//! flush that anchor immediately after the OLD last run -- strictly
//! BEFORE the freshly appended one -- producing a run/`a:endParaRPr`/run
//! byte order, ECMA-376 `CT_TextParagraph`-invalid (`endParaRPr?` must
//! trail every run, never precede one). [`emit_paragraph_with_appended_run`]
//! is this slice's own targeted bypass for exactly this one splice
//! position -- see its own doc comment for the mechanism -- mirroring
//! [`emit_sp_pr`]'s own established bypass for the structurally symmetric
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
//! (`lifted.bg` already `Some` vs. `None`) mirror [`emit_sp_pr`]'s own
//! pre-existing-vs-fresh-`a:xfrm` split one level down: an existing
//! `p:bg`'s CONTENT is replaced wholesale via [`wrap_element`] (its own
//! start/end tag, and so `@showMasterBg`, reused verbatim); a fresh
//! `p:bg` is prepended directly ahead of `p:spTree`, the same
//! bypass-the-generic-merge technique [`emit_sp_pr`]'s own fresh-`a:xfrm`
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
//! [`paragraph_bullet_op_sp_tree`]/[`paragraph_bullet_op_group`]/
//! [`paragraph_bullet_op_shape`]/[`emit_txbody_with_bullet_op`]/
//! [`emit_paragraph_with_bullet_op`] splice one paragraph's own `a:pPr`
//! bullet-choice-group child (`a:buNone`/`a:buChar`/`a:buAutoNum`) for
//! [`crate::edit::set_paragraph_bullet_and_reserialize`] — mirrors
//! [`ParagraphOp`]'s own "small, `Copy`, lifetime-parameterized type,
//! threaded through its own parallel group-aware descent rather than one
//! more [`EditKind`] variant" shape (reusing [`shape_or_subtree_contains`]
//! unchanged), for the identical reason: a genuinely fresh byte buffer
//! payload with no permanent model object behind it in the general case.
//! Splicing INTO an already-existing `a:pPr` ([`emit_para_props_with_bullet`])
//! needed its own new technique, different from both `a:xfrm`-in-`p:spPr`
//! (the bullet-choice slot is not schema-first or schema-last among
//! `a:pPr`'s OTHER typed children, so neither "prepend" nor "append,
//! sort by ordinal" places it correctly) and `p:spPr`'s own direct fill
//! choice (`a:pPr`'s sibling typed fields are already cleanly typed, not
//! deliberately bag-only the way fill/`a:ln` are, so no JIT raw-children
//! scan was needed here) — see that function's own doc comment for the
//! "before"/bullet/"after" three-way split this splice uses instead.
//! [`synthesize_fresh_p_pr_xml`] is this path's own fresh-insert case,
//! mirroring [`synthesize_new_paragraph_xml`]'s "genuinely new bytes, no
//! source span" shape one level up. [`render_bullet_xml`]/[`BulletWrite`]
//! render the caller's already-validated edit request to bytes before any
//! of the above ever runs — the first write path in this crate to splice a
//! caller-supplied Unicode value into an XML ATTRIBUTE rather than element
//! content, needing its own small attribute-value escaper
//! ([`push_escaped_attr_char`]) `xenon_xml::text::escape_text`'s own
//! element-content-only rules do not cover.

use xenon_xml::emit::{emit_children, Anchor, RawTypedChild, UnknownBag};
use xenon_xml::rawtree::{RawKind, RawTree, Span};
use xenon_xml::text::escape_text;

use crate::object_id::ObjectId;
use crate::tree::{
    AlignKind, ChildRef, ColorValue, GroupShape, LiftedPart, LnProps, ParaProps, Paragraph,
    Picture, Run, RunProps, Shape, ShapeNode, ShapeTree, SpPr, TextBody, UnderlineKind, Xfrm,
};
// Own cluster, own line -- same posture this file's own established
// clusters already state the reasoning for (e.g. the bullet/hyperlink
// clusters in `crate::edit`): avoids editing the shared block above
// mid-line while this same file is under concurrent extension.
// [`GraphicFrame`] is [`clone_graphic_frame_with_new_id`]'s own new
// parameter type, this slice's own addition.
use crate::tree::GraphicFrame;
// Same posture, own line: the two `a:rPr` kinds `build_run_props_start_tag`'s
// own attribute table reaches for ([`strike_kind_str`]/[`caps_kind_str`]).
use crate::tree::{CapsKind, StrikeKind};
// The `a:bodyPr` element and the two vocabularies its own attribute table
// reaches for.
use crate::tree::{AnchorKind, BodyPr, WrapKind};
// The spacing children `ParaPropsEdit` can now write, and the one-of-two
// value they carry.
use crate::tree::{PctOrPts, SpacingSpec};
// `a:bodyPr`'s own two further write surfaces: the text direction
// attribute and the autofit child.
use crate::tree::{AutofitKind, VertKind};

/// What (if anything) one edit did to a run's `RunProps::color` --
/// threaded down through every level between [`emit_edited_part`] and
/// [`emit_run_props`] so a bold/italic/underline-only edit can reuse
/// `a:rPr`'s original CONTENT bytes verbatim (see [`emit_run_props`]'s own
/// doc comment) instead of always paying the [`emit_children`] anchor-
/// merge path, which is only actually needed when a color change is
/// really happening. Independent of whatever this same edit did to
/// `b`/`i`/`u` — see [`build_run_props_start_tag`]'s own doc comment for
/// why the start-tag side needs no equivalent "touched" tracking.
#[derive(Debug, Clone, Copy)]
pub enum ColorEdit {
    /// This edit did not touch `RunProps::color` at all -- it is exactly
    /// whatever it was before the edit (`None`, or a pre-existing
    /// [`crate::tree::ColorSpec`] untouched by this call).
    Untouched,
    /// This edit set a fresh color; `RunProps::color` was `None` before.
    Inserted,
    /// This edit replaced an already-authored color; carries that prior
    /// color's own captured ordinal (same meaning
    /// [`crate::edit::set_run_color_and_reserialize`]'s own doc comment
    /// already gives `existing_color_ordinal`).
    Replaced {
        /// The prior `a:solidFill`'s own captured ordinal among `a:rPr`'s
        /// typed children.
        ordinal: u32,
    },
}

/// What (if anything) one edit did to a run's `RunProps::hlink_click` --
/// threaded down through [`RunEdit::Style`]/[`EditKind::RunStyle`]
/// alongside [`ColorEdit`] for the identical reason that enum's own doc
/// comment states (lets a call that touches only bold/italic/underline/
/// size/color reuse `a:rPr`'s original CONTENT bytes verbatim when hlink
/// is ALSO untouched -- see [`emit_run_props`]'s own combined condition).
/// Unlike [`ColorEdit`], this enum has a FOURTH variant,
/// [`HlinkEdit::Removed`]: [`crate::edit::set_run_hyperlink_and_reserialize`]'s
/// `url: None` case actually DELETES the `a:hlinkClick` element outright --
/// a capability no color-editing primitive has needed yet (no earlier
/// `a:rPr`-level edit primitive ever removed a child it did not also
/// replace).
#[derive(Debug, Clone, Copy)]
pub enum HlinkEdit {
    /// This edit did not touch `RunProps::hlink_click` at all -- it is
    /// exactly whatever it was before the edit (`None`, or a pre-existing
    /// [`crate::tree::HlinkClick`] untouched by this call).
    Untouched,
    /// This edit set a fresh hyperlink; `RunProps::hlink_click` was `None`
    /// before.
    Inserted,
    /// This edit replaced an already-authored hyperlink's own `@r:id`;
    /// carries that prior `a:hlinkClick`'s own captured ordinal (same
    /// meaning [`ColorEdit::Replaced`]'s own `ordinal`).
    Replaced {
        /// The prior `a:hlinkClick`'s own captured ordinal among `a:rPr`'s
        /// typed children.
        ordinal: u32,
    },
    /// This edit removed an already-authored hyperlink outright --
    /// `RunProps::hlink_click` is `None` AFTER this edit but (unlike
    /// every [`ColorEdit`] variant, which has no removal case at all) WAS
    /// `Some` before it. No ordinal payload: the removed child contributes
    /// no [`xenon_xml::emit::RawTypedChild`] to the re-emitted content at
    /// all -- it is simply omitted, the same "deletion is omission, let
    /// `emit_children`'s anchor-projection rule re-anchor whatever bag
    /// entry had been anchored to it" posture
    /// [`crate::edit::delete_run_and_reserialize`]/
    /// [`crate::edit::delete_paragraph_and_reserialize`] already establish
    /// one level up.
    Removed,
}

/// Which of a run's own two edit kinds a single [`emit_run`]/
/// [`emit_paragraph`]/[`emit_txbody`] descent is threading down to its one
/// target run — the generalization of what those three functions used to
/// hardcode as a bare `color_edit: ColorEdit` parameter before this slice,
/// now covering BOTH a run-STYLE edit ([`RunEdit::Style`], `a:rPr`,
/// unchanged in behavior from every version of this module before this
/// slice) and a run-TEXT edit ([`RunEdit::Text`], `a:t`, this slice's own
/// new kind). The two share the identical shape/txBody/paragraph descent
/// path (this module's own doc comment: `RunText` shares `RunStyle`'s
/// exact subtree choice) — only the leaf-level handling inside
/// [`emit_run`] itself differs by variant, see that function's own doc
/// comment.
#[derive(Debug, Clone, Copy)]
pub enum RunEdit {
    /// Edit the target run's own `a:rPr` — see [`ColorEdit`]'s own doc
    /// comment for what `color_edit` itself carries (bold/italic/
    /// underline/size are read straight back out of the already-mutated
    /// `RunProps` by [`build_run_props_start_tag`]; only the color signal
    /// needs threading down separately, unchanged from before this slice).
    /// `hlink_edit` is [`HlinkEdit`]'s own identical-purpose signal for
    /// `RunProps::hlink_click`, threaded down alongside it (that enum's
    /// own doc comment).
    Style {
        /// Whether/how this edit touched `RunProps::color`.
        color_edit: ColorEdit,
        /// Whether/how this edit touched `RunProps::hlink_click`.
        hlink_edit: HlinkEdit,
        /// Whether/how this edit touched `RunProps::highlight`.
        highlight_edit: ChildEdit,
        /// Whether/how this edit touched `RunProps::latin`.
        latin_edit: ChildEdit,
    },
    /// Edit the target run's own `a:t` text content — see [`TextEdit`]'s
    /// own doc comment.
    Text {
        /// Whether `a:t` already existed on this run before this edit.
        text_edit: TextEdit,
    },
}

/// What (if anything) one edit did to a run's own `a:t` — the same
/// "untouched implicit / freshly inserted / replaced in place" shape
/// [`ColorEdit`]/[`XfrmChildEdit`] already establish, narrowed to exactly
/// two variants here rather than three: a run-TEXT edit ALWAYS touches
/// `a:t` (there is no "untouched" case the way a run-STYLE edit's own
/// `color_edit` can be [`ColorEdit::Untouched`] when only bold/italic/
/// underline/size changed — [`crate::edit::set_run_text_and_reserialize`]'s
/// entire reason for existing is to change `a:t`, so every call touches
/// it), so this enum only needs to say WHICH of the two splice shapes
/// applies. Carries no `String` — the actual new text is read from the
/// run's own (already-mutated) [`crate::tree::Run::text`] by [`emit_run`]
/// itself, the same "read current model state, don't carry a redundant
/// copy" pattern [`XfrmChildEdit`]/[`ColorEdit`] already establish for
/// their own fields — which is what keeps this type `Copy`.
#[derive(Debug, Clone, Copy)]
pub enum TextEdit {
    /// `a:t` already existed on this run ([`crate::tree::Run::t`] was
    /// `Some`); reuse its own original start/end tag bytes ([`wrap_element`]
    /// at its own captured [`ChildRef`]), replacing only its CONTENT with
    /// the run's own current (already-mutated) text.
    Replaced,
    /// No `a:t` existed on this run before this edit
    /// ([`crate::tree::Run::t`] was `None`); synthesize a fresh
    /// `<a:t>...</a:t>` from scratch, the same "ordinal: None, no prior
    /// position to preserve" posture [`ColorEdit::Inserted`]/
    /// [`XfrmChildEdit::Inserted`] already establish for their own fresh
    /// inserts.
    Inserted,
}

/// What (if anything) one edit did to one of `a:xfrm`'s own `a:off`/`a:ext`
/// children — the exact same three-variant shape [`ColorEdit`] already
/// established for `RunProps::color` (untouched / freshly inserted /
/// replacing a known prior ordinal), needed independently for `a:off` and
/// `a:ext` since [`crate::edit::ShapeTransformEdit`] lets a caller set
/// either one alone, or both, in the same call.
///
/// Kept as its own, separately named enum rather than reusing [`ColorEdit`]
/// directly: the two enums' variants are structurally identical, but
/// [`ColorEdit`]'s own name and doc comment are color-specific, and
/// [`emit_run_props`]'s already-tested logic reads cleanest against a
/// color-named type — renaming it into a shared, generic name would touch
/// that already-working, already-tested path for no real reduction in
/// complexity (this module would still need two independently-tracked
/// values of the shared type, one per xfrm child, exactly as many call
/// sites as the two-enum version costs). A fresh, identically-shaped enum
/// costs one small duplicated definition and keeps every existing
/// color-path call site, test, and doc comment untouched — the safer
/// choice for a slice whose own hard requirement is "keep
/// `set_run_style_and_reserialize`'s own existing behavior and tests
/// completely unaffected."
#[derive(Debug, Clone, Copy)]
pub enum XfrmChildEdit {
    /// This edit did not touch this child at all -- it is exactly whatever
    /// it was before the edit (`None`, or a pre-existing
    /// [`crate::tree::PointEl`]/[`crate::tree::SizeEl`] untouched by this
    /// call).
    Untouched,
    /// This edit set a fresh value; the child was `None` before.
    Inserted,
    /// This edit replaced an already-authored child; carries that prior
    /// child's own captured ordinal (same meaning [`ColorEdit::Replaced`]'s
    /// own doc comment already gives its own `ordinal`).
    Replaced {
        /// The prior `a:off`/`a:ext`'s own captured ordinal among
        /// `a:xfrm`'s typed children.
        ordinal: u32,
    },
}

/// Which of `a:xfrm`'s own three ATTRIBUTES (`rot`/`flipH`/`flipV`) one edit
/// touched — the attribute-level counterpart of [`XfrmChildEdit`]'s own
/// child-ELEMENT edit signal for `a:off`/`a:ext`. Needed as its own
/// explicit signal (rather than read back out of [`Xfrm::rot_60kdeg`]/
/// `flip_h`/`flip_v`'s own current value, the way [`build_run_props_start_tag`]
/// reads `RunProps::sz`/`b`/`i`/`u`'s own `Option`-ness) because those three
/// `Xfrm` fields are typed as plain, always-populated values (SPEC-01's
/// attribute-lift table gives each of them a defined ECMA default rather
/// than an absent/present distinction worth modeling as `Option` — see
/// [`Xfrm`]'s own doc comment) — so "the field's current value" alone can
/// never distinguish "this edit just set rot to 0" from "rot was already 0
/// (or absent, defaulting to 0) and this edit never touched it at all", the
/// distinction [`build_xfrm_start_tag`] needs to decide whether to rewrite
/// each attribute or reproduce it byte-for-byte from the source. Three
/// independent bools, not one combined flag: [`crate::edit::ShapeTransformEdit`]
/// lets a caller touch any subset of `rot_60kdeg`/`flip_h`/`flip_v` in one
/// call, exactly like its own `off`/`ext` pair.
#[derive(Debug, Clone, Copy, Default)]
pub struct XfrmAttrsEdit {
    /// This edit touched `Xfrm::rot_60kdeg` (via [`Xfrm::set_rotation`]).
    pub rot: bool,
    /// This edit touched `Xfrm::flip_h` (via [`Xfrm::set_flip_h`]).
    pub flip_h: bool,
    /// This edit touched `Xfrm::flip_v` (via [`Xfrm::set_flip_v`]).
    pub flip_v: bool,
}

impl XfrmAttrsEdit {
    /// True when at least one of the three attributes was touched — the
    /// gate [`emit_xfrm`] uses to decide whether `a:xfrm`'s own start tag
    /// needs rebuilding at all (an all-`false` value means the existing
    /// "reuse the whole element verbatim via [`wrap_element`]" path stays
    /// completely unchanged, exactly as it was before this type existed).
    fn touched_any(self) -> bool {
        self.rot || self.flip_h || self.flip_v
    }
}

/// Bundles both `a:xfrm` children's own edit signals, its own three
/// attributes' edit signal, plus `a:xfrm` itself's own pre-edit state,
/// threaded from [`crate::edit::set_shape_transform_and_reserialize`]
/// (which captures all of this BEFORE mutating, the same "snapshot prior
/// state before mutating" pattern that module's own
/// `set_run_color_and_reserialize` already uses for [`ColorEdit`]) down to
/// [`emit_sp_pr`]/[`emit_xfrm`].
#[derive(Debug, Clone, Copy)]
pub struct XfrmEdit {
    /// The edit signal for `a:off`.
    pub off: XfrmChildEdit,
    /// The edit signal for `a:ext`.
    pub ext: XfrmChildEdit,
    /// The edit signal for `a:xfrm`'s own `rot`/`flipH`/`flipV`
    /// attributes — see [`XfrmAttrsEdit`]'s own doc comment.
    pub attrs: XfrmAttrsEdit,
    /// `Some(prior xfrm's own captured ordinal)` when `a:xfrm` itself
    /// already existed on this shape's `p:spPr` before this edit (rebuild
    /// in place at that slot, reusing its own original start/end tag bytes
    /// verbatim when `attrs` is untouched, or rebuilding just the start tag
    /// via [`build_xfrm_start_tag`] when it isn't — see [`emit_xfrm`]'s own
    /// doc comment); `None` when `a:xfrm` itself is being freshly inserted
    /// into `p:spPr`'s own content (no prior ordinal to preserve, and no
    /// original tag bytes to reuse either — the same `ColorEdit::Inserted`-
    /// style "ordinal: None" posture, generalized here to the parent
    /// `a:xfrm` element itself, one level up from where [`ColorEdit`]
    /// applies it to `a:solidFill`).
    pub xfrm_ordinal: Option<u32>,
}

/// New value for `p:spPr`'s own direct fill-choice slot — the resolved,
/// already-validated payload [`crate::edit::set_shape_fill_and_reserialize`]
/// threads through [`EditKind::ShapeFill`] down to
/// [`render_fill_bytes`]/[`emit_sp_pr_fill`]. `Copy` (a fixed `[u8; 6]`,
/// never a `String`) so [`EditKind`] itself can keep its own established
/// `Copy` derive — [`emit_sp_tree`]/[`emit_group`]'s own loop-based
/// recursive descent already depends on `edit_kind: EditKind` being `Copy`
/// (each is called with `edit_kind` passed by value, potentially more than
/// once per loop, across sibling shapes) — see
/// `crate::edit::rgb_hex_bytes`'s own doc comment for the upstream
/// validation guaranteeing every `Solid` payload is exactly six uppercase
/// ASCII hex digits by construction, so this conversion is lossless.
// NOT `Copy`: a gradient carries its stops. It was `Copy` while every
// variant was a scalar; the enum is moved exactly once per edit, so the
// marker bought nothing worth contorting the type to keep.
#[derive(Debug, Clone)]
pub enum FillWrite {
    /// Write an explicit `<a:noFill/>`.
    NoFill,
    /// Write `<a:solidFill><a:srgbClr val="..."/></a:solidFill>` with this
    /// uppercase hex RGB value.
    Solid([u8; 6]),
    /// Write an `<a:blipFill>` referencing an already-added image part
    /// through this relationship id, using this `r:embed` attribute
    /// spelling (the owning part's own prefix for the relationships
    /// namespace — which is not guaranteed to be `r`).
    Picture {
        /// e.g. `r:embed`.
        embed_attr: String,
        /// e.g. `rId3`.
        rid: String,
    },
    /// Write an `<a:gradFill>` from this spec.
    ///
    /// Owned rather than borrowed: a borrow would put a lifetime on
    /// [`EditKind`] and every signature that carries one, to save moving
    /// a handful of stops exactly once.
    Gradient(GradientWrite),
}

/// A gradient to write into a fill slot.
///
/// **Narrower than ECMA on purpose.** `CT_GradientFillProperties` allows
/// any `EG_ColorChoice` per stop, a `@flip`, a `@rotWithShape`, a
/// `a:tileRect`, and either `a:lin` or `a:path` with a `a:fillToRect`.
/// This writes sRGB stops and one of two shapes, which is the subset a
/// caller can describe through the op grammar — and, critically, the
/// subset [`gradient_is_recognized`] can read back, which is what lets a
/// gradient this crate wrote be REPLACED later instead of becoming
/// permanent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradientWrite {
    /// Two or more stops, in the order given.
    pub stops: Vec<GradientStopWrite>,
    /// Linear at an angle, or radial from the centre.
    pub kind: GradientKindWrite,
}

/// One gradient stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradientStopWrite {
    /// `a:gs@pos`, ECMA `ST_PositiveFixedPercentage` — 0..=100000, where
    /// 100000 is 100%.
    pub pos_pct1000: i32,
    /// Six uppercase hex digits, already validated.
    pub rgb_hex: [u8; 6],
}

/// Which of the two gradient shapes to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientKindWrite {
    /// `<a:lin ang="..." scaled="0"/>` — a linear sweep. The angle is in
    /// 60000ths of a degree, clockwise from "left to right", ECMA's own
    /// `ST_PositiveFixedAngle`.
    Linear {
        /// `a:lin@ang`.
        angle_60kdeg: i32,
    },
    /// `<a:path path="circle">` filling to the shape's centre — a radial
    /// burst.
    Radial,
}

/// New value for `a:ln`'s own two independently-settable fields
/// ([`crate::edit::ShapeLineEdit`]'s own doc comment): `w_emu` maps to
/// `a:ln`'s own `@w` ATTRIBUTE (ECMA `ST_LineWidth`, an alias of
/// `ST_Coordinate32` — EMU, narrower than `a:off`/`a:ext`'s own 64-bit
/// `ST_Coordinate`/`ST_PositiveCoordinate`, though
/// [`crate::edit::EditError::InvalidLineWidth`], matching
/// [`crate::edit::EditError::InvalidExtent`]'s own established precedent,
/// only ever rejects a NEGATIVE value — see that variant's own doc comment
/// for why no narrower upper bound is enforced either); `rgb_hex` maps to
/// a nested `a:solidFill/a:srgbClr@val` CHILD, one schema level deeper —
/// see [`LnFillEdit`]'s own doc comment for that child's own independent
/// edit signal. `None` in either field means "this call left that field
/// untouched", not "clear it" — [`crate::edit::ShapeLineEdit`]'s own two
/// fields are independently optional for exactly this reason.
#[derive(Debug, Clone, Copy)]
pub struct LnWrite {
    /// New `@w`, when this edit touches it.
    pub w_emu: Option<i64>,
    /// New solid RGB color, when this edit touches it.
    pub rgb_hex: Option<[u8; 6]>,
    /// New `@cap`, when this edit touches it.
    pub cap: Option<LineCapKind>,
    /// New `a:prstDash@val`, when this edit touches it.
    pub dash: Option<DashKind>,
    /// New join CHOICE child, when this edit touches it.
    pub join: Option<LineJoinKind>,
    /// New `a:headEnd`, when this edit touches it.
    pub head_end: Option<LineEndWrite>,
    /// New `a:tailEnd`, when this edit touches it.
    pub tail_end: Option<LineEndWrite>,
}

impl LnWrite {
    /// True when this edit writes one of `a:ln`'s own CHILD elements
    /// past the fill choice, which is what sends [`emit_ln`] down the
    /// rebuild path rather than the ordinal-anchored merge.
    pub(crate) fn touches_children(&self) -> bool {
        self.dash.is_some()
            || self.join.is_some()
            || self.head_end.is_some()
            || self.tail_end.is_some()
    }
}

/// One shape's `a:avLst` adjustment guides, by ECMA name.
///
/// Four named fields rather than a map, because ECMA names them
/// `adj`, `adj1`, `adj2`, `adj3` and no preset in this engine's own
/// drawable set reaches further. A fifth would be a field, not a
/// redesign.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AdjustWrite {
    /// `<a:gd name="adj" …>`.
    pub adj: Option<i32>,
    /// `<a:gd name="adj1" …>`.
    pub adj1: Option<i32>,
    /// `<a:gd name="adj2" …>`.
    pub adj2: Option<i32>,
    /// `<a:gd name="adj3" …>`.
    pub adj3: Option<i32>,
}

impl AdjustWrite {
    /// True when this edit writes nothing at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.adj.is_none() && self.adj1.is_none() && self.adj2.is_none() && self.adj3.is_none()
    }

    /// The guides this edit writes, in ECMA's own order.
    pub(crate) fn named(&self) -> impl Iterator<Item = (&'static str, i32)> + '_ {
        [
            ("adj", self.adj),
            ("adj1", self.adj1),
            ("adj2", self.adj2),
            ("adj3", self.adj3),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|v| (name, v)))
    }

    /// This edit's value for one guide name, if it writes it.
    pub(crate) fn value_for(&self, name: &[u8]) -> Option<i32> {
        match name {
            b"adj" => self.adj,
            b"adj1" => self.adj1,
            b"adj2" => self.adj2,
            b"adj3" => self.adj3,
            _ => None,
        }
    }
}

/// One shape's `p:cNvPr` identity attributes.
///
/// NOT `Copy`: three owned strings. [`EditKind`] gave up its own `Copy`
/// derive two batches ago, so this costs nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdentityWrite {
    /// `@name` — what the shape is called in an editor's selection
    /// list. Not an identifier: ECMA puts no uniqueness rule on it, and
    /// this engine's own object ids are derived elsewhere entirely.
    pub name: Option<String>,
    /// `@descr` — the alt text a screen reader announces.
    pub descr: Option<String>,
    /// `@title` — the alt-text title. Separate from `descr` because
    /// PowerPoint's own Alt Text pane has had both; a caller may set
    /// either alone.
    pub title: Option<String>,
    /// `@hidden` — the Selection Pane's eye. `Some(true)` writes
    /// `hidden="1"`; `Some(false)` REMOVES the attribute rather than
    /// writing `"0"`, because that is what PowerPoint itself leaves
    /// behind when a shape is shown again (asked of PowerPoint: hide a
    /// shape, show it, save -- the attribute is gone).
    pub hidden: Option<bool>,
}

impl IdentityWrite {
    /// True when this edit writes nothing at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.name.is_none() && self.descr.is_none() && self.title.is_none() && self.hidden.is_none()
    }
}

/// `a:prstDash@val` (ECMA `ST_PresetLineDashVal`), all eleven presets.
///
/// **Here rather than in [`crate::tree`], deliberately.** That module is
/// the LIFT model: a type there is a claim that this engine reads the
/// thing out of a document and round-trips it. `a:prstDash` is not
/// lifted -- it stays in [`LnProps::unknown`], byte-verbatim, exactly as
/// that struct's own doc comment says. These four enums are write-only
/// vocabularies, so they live beside [`LnWrite`], which is the only
/// thing that uses them. The same reasoning keeps [`FillWrite`] and
/// [`GradientWrite`] in this file.
///
/// `xenon_raster::backend::DashPattern` is the same vocabulary one
/// direction over, and is NOT reused here: this crate sits below the
/// raster crate, and the two are read/write counterparts over disjoint
/// concerns -- the same read/write split `underline_kind_str`'s own doc
/// comment already describes for `a:rPr@u`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashKind {
    /// `solid`.
    Solid,
    /// `dot`.
    Dot,
    /// `dash`.
    Dash,
    /// `lgDash`.
    LgDash,
    /// `dashDot`.
    DashDot,
    /// `lgDashDot`.
    LgDashDot,
    /// `lgDashDotDot`.
    LgDashDotDot,
    /// `sysDash`.
    SysDash,
    /// `sysDot`.
    SysDot,
    /// `sysDashDot`.
    SysDashDot,
    /// `sysDashDotDot`.
    SysDashDotDot,
}

/// `a:ln@cap` (ECMA `ST_LineCap`) — how a stroke's two ends are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCapKind {
    /// `flat`.
    Flat,
    /// `rnd`.
    Round,
    /// `sq`.
    Square,
}

/// `a:ln`'s own join CHOICE child (`EG_LineJoinProperties`) — how two
/// segments meet at a corner. A choice of three empty elements, not an
/// attribute, which is why it goes through the content rebuild rather
/// than the start tag.
///
/// `a:miter` also carries an optional `@lim`; this engine's renderer
/// fixes the miter limit at 8.0 (see `xenon_raster::backend::LineJoin`),
/// so writing a limit here would author a number nothing in this
/// pipeline reads. `<a:miter/>` bare is what gets written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineJoinKind {
    /// `a:round`.
    Round,
    /// `a:bevel`.
    Bevel,
    /// `a:miter`.
    Miter,
}

/// `a:headEnd@type`/`a:tailEnd@type` (ECMA `ST_LineEndType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEndKind {
    /// `none`.
    None,
    /// `triangle`.
    Triangle,
    /// `stealth`.
    Stealth,
    /// `diamond`.
    Diamond,
    /// `oval`.
    Oval,
    /// `arrow`.
    Arrow,
}

/// `a:headEnd@w`/`@len` (ECMA `ST_LineEndWidth`/`ST_LineEndLength`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEndSize {
    /// `sm`.
    Small,
    /// `med`.
    Medium,
    /// `lg`.
    Large,
}

/// One of `a:ln`'s two line-end children, whole.
///
/// `kind` is required and the two sizes are not: ECMA defaults both when
/// absent, and a caller who only wants an arrowhead should not have to
/// name its proportions. Written as one element, so the pair travels
/// together rather than as two independent attribute writes that could
/// land on different elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineEndWrite {
    /// `@type`.
    pub kind: LineEndKind,
    /// `@w`, when named.
    pub width: Option<LineEndSize>,
    /// `@len`, when named.
    pub length: Option<LineEndSize>,
}

/// What [`crate::edit::set_shape_line_and_reserialize`] did to `a:ln`'s
/// own nested fill-choice CHILD — [`XfrmChildEdit`]'s own three-variant
/// "untouched / freshly inserted / replacing a known prior ordinal" shape,
/// mirrored one schema level deeper (`a:ln`'s own child). This one
/// genuinely needs `Untouched` (unlike `p:spPr`'s own direct fill slot,
/// which [`emit_sp_pr_fill`] derives implicitly from whether
/// [`crate::lift::scan_sp_pr_fill_and_ln`] found an existing one — that
/// slot is always written, never independently optional):
/// [`crate::edit::ShapeLineEdit::rgb_hex`] IS independently optional, so a
/// line-width-only edit genuinely never touches this child at all. Kept
/// as its own separately-named type rather than reusing [`XfrmChildEdit`]
/// directly — the same "one small duplicated definition, not a shared
/// generic name, so each type stays legible against its own concern"
/// reasoning [`XfrmChildEdit`]'s own doc comment already gives for not
/// reusing [`ColorEdit`]. `ordinal`, when it appears here, is a REAL,
/// meaningful ordinal (unlike `crate::tree::FillChoice::at`'s/
/// `crate::tree::LnProps::at`'s own filler one) — `a:ln`'s own nested fill
/// child is spliced through the
/// normal typed/[`emit_children`] merge, scoped entirely to `a:ln`'s own
/// [`LnProps::unknown`] bag, which nothing outside this crate's own
/// write-time JIT scan ever reads (see
/// [`crate::lift::scan_sp_pr_fill_and_ln`]'s own doc comment) — only
/// `p:spPr`'s own TOP-level splice needed to abandon the typed/bag system
/// entirely, one level up.
#[derive(Debug, Clone, Copy)]
pub enum LnFillEdit {
    /// This edit did not touch `a:ln`'s own fill child at all.
    Untouched,
    /// This edit set a fresh color; the fill child was `None` before (or
    /// `a:ln` itself is being freshly synthesized — see
    /// [`emit_fresh_ln`]'s own doc comment for how this variant is
    /// realized differently in that case: no child at all, rather than
    /// verbatim reuse).
    Inserted,
    /// This edit replaced an already-recognized fill choice
    /// (`a:noFill`/`a:solidFill`) at this captured ordinal.
    Replaced {
        /// The prior fill choice's own captured ordinal.
        ordinal: u32,
    },
}

/// New value for `p:spPr`'s own `EG_EffectProperties` slot
/// ([`crate::edit::set_shape_shadow_and_reserialize`]'s own payload,
/// threaded through [`EditKind::ShapeShadow`] down to
/// [`render_effect_lst_bytes`]/[`emit_sp_pr_effect`]) — `Copy`, the same
/// "fixed-width fields only, never a `String`" reason [`FillWrite`]'s own
/// doc comment already gives, so [`EditKind`] itself keeps its own
/// established `Copy` derive. `rgb_hex` is a validated `[u8; 6]`, never a
/// `String` — see `crate::edit::rgb_hex_bytes`'s own doc comment for the
/// upstream guarantee making this conversion lossless.
#[derive(Debug, Clone, Copy)]
pub struct ShadowWrite {
    /// `a:outerShdw`'s own color choice child, `a:srgbClr@val`.
    pub rgb_hex: [u8; 6],
    /// `a:srgbClr/a:alpha@val` — thousandths of a percent (ECMA
    /// `ST_PositiveFixedPercentage`, `0..=100_000`), always written (this
    /// primitive's `alpha_pct1000` is a required field, never independently
    /// optional the way [`LnWrite::rgb_hex`] is — see
    /// [`crate::edit::ShapeShadowEdit::alpha_pct1000`]'s own doc comment).
    pub alpha_pct1000: u32,
    /// `a:outerShdw@blurRad`, EMU (ECMA `ST_PositiveCoordinate`).
    pub blur_emu: i64,
    /// `a:outerShdw@dist`, EMU (ECMA `ST_PositiveCoordinate`).
    pub dist_emu: i64,
    /// `a:outerShdw@dir`, 60,000ths of a degree (ECMA
    /// `ST_PositiveFixedAngle`).
    pub direction_60kdeg: u32,
}

/// What an effects edit does to `a:effectLst`'s own `a:outerShdw` slot.
///
/// Three states because all three are real and only one of them is a
/// value: leave the slot alone, remove what is there, or write this.
/// The same shape [`AlignEdit`] takes for `a:pPr@algn` one element
/// over, and for the same reason -- an `Option<Option<T>>` would say
/// it and read as a puzzle at every use site.
#[derive(Debug, Clone, Copy, Default)]
pub enum ShadowEdit {
    /// This edit does not speak to the shadow.
    #[default]
    Untouched,
    /// Remove `a:outerShdw`.
    Clear,
    /// Write this shadow.
    Set(ShadowWrite),
}

/// The same three states for `a:effectLst`'s own `a:softEdge` slot.
///
/// `a:softEdge` has exactly one attribute, `rad` (ECMA
/// `ST_PositiveCoordinate`, EMU) -- no colour tier, unlike every other
/// effect -- so the `Set` arm carries a bare radius.
#[derive(Debug, Clone, Copy, Default)]
pub enum SoftEdgeEdit {
    /// This edit does not speak to the soft edge.
    #[default]
    Untouched,
    /// Remove `a:softEdge`.
    Clear,
    /// Write a soft edge of this radius, in EMU.
    Set {
        /// `a:softEdge@rad`.
        radius_emu: i64,
    },
}

/// Which of this module's six edit kinds a single [`emit_edited_part`]
/// call is performing — run-style (`RunStyleEdit`'s own splice), run-text
/// (`a:t`), shape-transform (`a:xfrm`), shape-fill (`p:spPr`'s own direct
/// fill choice), shape-line (`a:ln`), or shape-shadow (`p:spPr`'s own
/// `EG_EffectProperties` slot — this slice's own addition). Exactly one
/// variant is active per call, mirroring `edit.rs`'s own separate
/// top-level orchestrators ([`crate::edit::set_run_style_and_reserialize`]
/// / [`crate::edit::set_run_text_and_reserialize`] /
/// [`crate::edit::set_shape_transform_and_reserialize`] /
/// [`crate::edit::set_shape_fill_and_reserialize`] /
/// [`crate::edit::set_shape_line_and_reserialize`] /
/// [`crate::edit::set_shape_shadow_and_reserialize`]), each of which
/// only ever knows how to build the one variant it needs — never a single
/// struct carrying every edit kind's fields side by side as unused
/// `Option`s, which would let a caller accidentally populate (or a future
/// maintainer accidentally read) the wrong kind's fields for a given call.
/// `RunStyle` and `RunText` are still two distinct variants here, despite
/// sharing the exact same subtree descent (this module's own doc comment)
/// — collapsing them into one `Run { paragraph_index, run_index, run_edit:
/// RunEdit }` variant was considered and rejected: `EditKind`'s job is to
/// mirror `edit.rs`'s own orchestrator functions one-to-one, and
/// [`RunEdit`] already exists one level down as the leaf-level distinction
/// [`emit_run`] itself needs — folding it up here too would just rename
/// the same distinction twice.
// NOT `Copy`, for the same reason [`FillWrite`] is not: one of its
// variants now carries a gradient's stops. Every construction site moves
// it straight into `emit_edited_part`.
#[derive(Debug, Clone)]
pub enum EditKind {
    /// Edit one run's own `a:rPr` — `paragraph_index`/`run_index` identify
    /// it within the target shape (unchanged meaning from every version of
    /// this module before this slice); `color_edit` says whether/how this
    /// touched `RunProps::color` (see [`ColorEdit`]'s own doc comment);
    /// `hlink_edit` is [`HlinkEdit`]'s own identical-purpose signal for
    /// `RunProps::hlink_click`.
    RunStyle {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// The target run's index within that paragraph.
        run_index: u32,
        /// Whether/how this edit touched `RunProps::color`.
        color_edit: ColorEdit,
        /// Whether/how this edit touched `RunProps::hlink_click`.
        hlink_edit: HlinkEdit,
        /// Whether/how this edit touched `RunProps::highlight`.
        highlight_edit: ChildEdit,
        /// Whether/how this edit touched `RunProps::latin`.
        latin_edit: ChildEdit,
    },
    /// Edit one run's own `a:t` text content — same `paragraph_index`/
    /// `run_index` identity shape as `RunStyle`; `text_edit` says whether
    /// `a:t` already existed on this run before the edit (see
    /// [`TextEdit`]'s own doc comment).
    RunText {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// The target run's index within that paragraph.
        run_index: u32,
        /// Whether `a:t` already existed on this run before this edit.
        text_edit: TextEdit,
    },
    /// Edit one shape's own `p:spPr/a:xfrm` — `xfrm_edit` says whether/how
    /// this touched `a:off`/`a:ext`, and whether `a:xfrm` itself was
    /// pre-existing or freshly inserted (see [`XfrmEdit`]'s own doc
    /// comment).
    ShapeTransform {
        /// The `a:xfrm`-level edit signal.
        xfrm_edit: XfrmEdit,
    },
    /// Edit one shape's own `p:spPr`'s direct fill-choice slot — `write`
    /// is the new value (see [`FillWrite`]'s own doc comment). Unlike
    /// [`EditKind::ShapeTransform`]'s own `xfrm_edit`, there is no
    /// "pre-existing vs. freshly inserted" signal carried here at all:
    /// [`crate::emit::emit_sp_pr_fill`] (this variant's own handler)
    /// re-derives that fact itself, on the spot, via
    /// [`crate::lift::scan_sp_pr_fill_and_ln`] — see that function's own
    /// doc comment for why `p:spPr`'s own fill/line state is a JIT scan
    /// here, never a field threaded down through this enum the way
    /// `a:xfrm`'s own state is.
    ShapeFill {
        /// The new fill value.
        write: FillWrite,
    },
    /// Write one shape's `a:prstGeom/a:avLst` adjustment guides — the
    /// yellow handle. Guides this edit does not name keep whatever the
    /// document had.
    ShapeAdjust {
        /// The guides to write, by ECMA name.
        edit: AdjustWrite,
    },
    /// Replace one shape's own `p:spPr` geometry child — "Change Shape".
    /// `preset` is an `a:prstGeom@prst` name, already validated by the
    /// caller against the set this engine can draw.
    ShapeGeometry {
        /// The new preset's ECMA name.
        preset: String,
    },
    /// Edit one shape's own `p:spPr/a:ln` — `write` carries whichever of
    /// `@w`/the nested color this edit sets; `w_touched` says whether
    /// `@w` itself was touched by this call. Same "no threaded pre-
    /// existing-state signal" posture as [`EditKind::ShapeFill`]'s own
    /// doc comment states — [`crate::emit::emit_sp_pr_ln`] re-derives
    /// `a:ln`'s own current state itself via
    /// [`crate::lift::scan_sp_pr_fill_and_ln`].
    ShapeLine {
        /// The new `a:ln` value.
        write: LnWrite,
        /// Whether this edit touched `a:ln`'s own `@w` attribute.
        w_touched: bool,
    },
    /// Edit one shape's own `p:spPr`'s `EG_EffectProperties` slot —
    /// `Some(write)` replaces it wholesale with a fresh `a:effectLst`
    /// wrapping exactly one `a:outerShdw`; `None` removes any existing
    /// `a:effectLst` entirely (this primitive never WRITES an empty marker
    /// the way [`EditKind::ShapeFill`]'s own `FillWrite::NoFill` does —
    /// there is no ECMA `EG_EffectProperties` choice meaning "explicitly no
    /// effects", so "no shadow" is the slot's own ABSENCE, not a value —
    /// see [`crate::edit::ShapeShadowEdit`]'s own doc comment). Same
    /// "no threaded pre-existing-state signal" posture as
    /// [`EditKind::ShapeFill`]/[`EditKind::ShapeLine`]'s own doc comments
    /// state — [`crate::emit::emit_sp_pr_effect`] re-derives `a:effectLst`'s
    /// own current state itself via [`crate::lift::scan_sp_pr_effect`].
    ShapeEffects {
        /// What to do with `a:outerShdw`.
        shadow: ShadowEdit,
        /// What to do with `a:softEdge`.
        soft_edge: SoftEdgeEdit,
    },
    /// Edit one paragraph's own `a:pPr@algn` — `paragraph_index` identifies
    /// it within the target shape's `p:txBody`; `align` is the new target
    /// value (`None` removes `@algn` entirely, reverting to inherited/
    /// default alignment). Unlike every other variant above, this one
    /// carries no extra "was there a prior value" signal at all:
    /// [`emit_paragraph_align`] re-derives "existing `a:pPr` to rebuild"
    /// vs. "none at all, fresh-insert-or-no-op" directly from
    /// [`crate::tree::Paragraph::props`] itself (`Some`/`None`) — unlike
    /// `a:rPr`'s `sz`/`b`/`i`/`u` (several independent attributes, only
    /// some of which any one call might touch —
    /// [`build_run_props_start_tag`]'s own doc comment) there is exactly
    /// ONE attribute in play here, so there is no "which of several
    /// fields did THIS call touch" ambiguity a model mutation would
    /// otherwise be needed to resolve — see
    /// [`crate::edit::set_paragraph_alignment_and_reserialize`]'s own doc
    /// comment for the full reasoning.
    ParagraphProps {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// Which `a:pPr` attributes to write, and to what.
        edit: ParaPropsEdit,
    },
    /// One shape's `a:bodyPr` scalar attributes — how its text sits in its
    /// box, rather than what the text says.
    BodyProps {
        /// Which `a:bodyPr` attributes to write, and to what.
        edit: BodyPropsEdit,
    },
}

/// What happened to one optional `a:rPr` CHILD element.
///
/// The same three states [`ColorEdit`] carries for `a:solidFill`,
/// generalized so `a:highlight` and `a:latin` do not each need their own
/// copy of it. `Replaced` carries the original's own ordinal so the
/// rewritten element keeps its position among its siblings; `Inserted`
/// has none, and [`emit_run_props`] places it by ECMA child order.
/// `Removed` is the fourth: there was one, and the edit took it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildEdit {
    /// Not touched by this edit — pass whatever is there through verbatim.
    Untouched,
    /// There was one, and this edit removed it: nothing is emitted in its
    /// place. Distinct from `Untouched` because the typed slot is empty in
    /// both, and only this one may make [`emit_run_props`] leave its
    /// verbatim path -- which would otherwise copy the removed child
    /// straight back out of the original bytes.
    Removed,
    /// Freshly added; there was no such child before.
    Inserted,
    /// Rewritten in place, at this ordinal among typed siblings.
    Replaced {
        /// The original child's own ordinal.
        ordinal: u32,
    },
}

/// Which of `a:bodyPr`'s scalar attributes an edit writes, and to what.
///
/// Every field is `Option<T>`, where `None` means "this edit does not
/// speak to that attribute". None of these has a remove state, for the
/// same reason [`ParaPropsEdit`]'s non-`algn` fields do not: no op here
/// removes one, so the type does not offer a value it would ignore.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BodyPropsEdit {
    /// `@anchor` — where the text block sits vertically in the box.
    pub anchor: Option<AnchorKind>,
    /// `@wrap` — whether lines wrap at the box edge.
    pub wrap: Option<WrapKind>,
    /// `@lIns` in EMU.
    pub inset_l: Option<i64>,
    /// `@tIns` in EMU.
    pub inset_t: Option<i64>,
    /// `@rIns` in EMU.
    pub inset_r: Option<i64>,
    /// `@bIns` in EMU.
    pub inset_b: Option<i64>,
    /// `@vert` — which way the text runs in the box.
    pub vert: Option<VertKind>,
    /// `@numCol` — how many columns the text flows down before wrapping
    /// to the next. ECMA bounds this at 1..=16.
    pub num_col: Option<u8>,
    /// `@spcCol` in EMU — the gap between those columns. Meaningless
    /// without `num_col`, but writable alone: a caller adjusting the gap
    /// of a box that already has columns should not have to restate the
    /// count.
    pub spc_col: Option<i64>,
    /// `@anchorCtr` — whether the text block is centred HORIZONTALLY as
    /// a block within the box. Distinct from `@algn`, which centres each
    /// line within the block, and from `@anchor`, which is the vertical
    /// axis.
    pub anchor_ctr: Option<bool>,
    /// The autofit CHILD (`a:noAutofit`/`a:spAutoFit`/`a:normAutofit`) —
    /// what happens when the text does not fit its box.
    pub autofit: Option<AutofitKind>,
}

impl BodyPropsEdit {
    /// True when this edit writes nothing at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.anchor.is_none()
            && self.wrap.is_none()
            && self.inset_l.is_none()
            && self.inset_t.is_none()
            && self.inset_r.is_none()
            && self.inset_b.is_none()
            && self.vert.is_none()
            && self.num_col.is_none()
            && self.spc_col.is_none()
            && self.anchor_ctr.is_none()
            && self.autofit.is_none()
    }
}

/// Which of `a:pPr`'s scalar attributes an edit writes, and to what.
///
/// **Why `align` is shaped differently from the rest.** Every other field
/// here is `Option<T>`, where `None` means "this edit does not speak to
/// that attribute". `@algn` needs a third state: a caller may want the
/// attribute REMOVED, restoring whatever the layout/master chain
/// specifies, and that is a real edit rather than an absence of one.
/// `Option<Option<AlignKind>>` would say so but reads as a puzzle at every
/// use site, so it gets a named three-state enum instead.
///
/// The other four have no such state and do not pretend to: there is no
/// op here that removes `@lvl`, so none of them can express it, and the
/// type says that rather than accepting a value it would quietly ignore.
// NOT `Copy`: `bullet_font` is an owned typeface name. Same trade as
// `RunStyleEdit` and `FillWrite` made before it -- the struct is moved
// once per edit, so the marker bought nothing worth contorting it to keep.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParaPropsEdit {
    /// `@algn` — set, cleared, or left alone.
    pub align: AlignEdit,
    /// `@lvl`, the outline/indent depth. ECMA caps this at 0–8; a value
    /// above 8 is refused by the orchestrator rather than written,
    /// because unlike the magnitudes below there IS a stated range here
    /// and a deck carrying `lvl="12"` is one PowerPoint will not open.
    pub level: Option<u8>,
    /// `@marL` in EMU, the paragraph's left margin.
    pub margin_l: Option<i64>,
    /// `@indent` in EMU, the first line's extra indent relative to
    /// `@marL`. Negative is a hanging indent — the normal shape for a
    /// bulleted list, so it is not an error to reject.
    pub indent: Option<i64>,
    /// `@rtl`, right-to-left paragraph direction.
    pub rtl: Option<bool>,
    /// `a:lnSpc` — the space one line of this paragraph occupies.
    pub line_spacing: Option<PctOrPts>,
    /// `a:spcBef` — space above the paragraph.
    pub space_before: Option<PctOrPts>,
    /// `a:spcAft` — space below the paragraph.
    pub space_after: Option<PctOrPts>,
    /// `a:buSzPct`/`a:buSzPts` — how big the bullet is drawn, relative
    /// to the text or in absolute points.
    pub bullet_size: Option<PctOrPts>,
    /// `a:buClr` — the bullet's own colour.
    ///
    /// The `(r, g, b)` triplet [`RunStyleEdit::highlight_rgb`](crate::edit::RunStyleEdit::highlight_rgb) already
    /// takes, not the pre-encoded `[u8; 6]` the shape-fill path carries:
    /// that encoding exists so [`FillWrite`] could stay `Copy`, a trade
    /// this struct already gave up, and a caller one crate over should
    /// not have to know how this file spells a colour.
    pub bullet_color: Option<(u8, u8, u8)>,
    /// `a:buFont@typeface` — the face the bullet glyph is taken from.
    pub bullet_font: Option<String>,
}

/// `@algn`'s three states — see [`ParaPropsEdit::align`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AlignEdit {
    /// Leave `@algn` exactly as authored.
    #[default]
    Untouched,
    /// Write this alignment.
    Set(AlignKind),
    /// Remove `@algn`, restoring inheritance.
    Clear,
}

impl ParaPropsEdit {
    /// True when this edit writes nothing at all.
    ///
    /// The orchestrator's own "unparseable existing `a:pPr`" guard keys on
    /// this: an edit that touches nothing never needs to reason about what
    /// was already there.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.align == AlignEdit::Untouched
            && self.level.is_none()
            && self.margin_l.is_none()
            && self.indent.is_none()
            && self.rtl.is_none()
            && !self.touches_spacing()
    }

    /// True when this edit writes any of the three `a:pPr` spacing
    /// CHILDREN, as opposed to its attributes.
    ///
    /// The two need separating because they cost different things: an
    /// attribute edit rebuilds the start tag and reuses the element's
    /// content byte for byte, while a child edit has to rebuild the
    /// content in ECMA's own sequence. Asking this keeps the cheap path
    /// cheap, and keeps an attribute-only edit's output identical to
    /// what it was before spacing existed.
    #[must_use]
    pub fn touches_spacing(&self) -> bool {
        self.line_spacing.is_some()
            || self.space_before.is_some()
            || self.space_after.is_some()
            || self.bullet_size.is_some()
            || self.bullet_color.is_some()
            || self.bullet_font.is_some()
    }

    /// True when this edit would need an `a:pPr` that does not exist yet.
    ///
    /// [`AlignEdit::Clear`] is deliberately excluded: removing an
    /// attribute from an element that is not there is already satisfied,
    /// and synthesizing an empty `<a:pPr/>` to express it would add
    /// authoring noise that changes nothing.
    #[must_use]
    pub fn needs_an_element(&self) -> bool {
        matches!(self.align, AlignEdit::Set(_))
            || self.level.is_some()
            || self.margin_l.is_some()
            || self.indent.is_some()
            || self.rtl.is_some()
            || self.touches_spacing()
    }
}

/// One original child's exact source bytes, materialized (the same
/// `tree.bytes(tree.node(node).span)` recipe [`crate::capture::capture_children`]
/// uses for `UnknownBag` entries — applied here to *typed* siblings we are
/// not touching).
fn raw_bytes(tree: &RawTree, node: usize) -> Vec<u8> {
    tree.bytes(tree.node(node).span).to_vec()
}

/// An untouched typed sibling, wrapped verbatim at its recorded ordinal.
fn raw_typed(tree: &RawTree, at: ChildRef) -> RawTypedChild {
    RawTypedChild {
        ordinal: Some(at.ordinal),
        bytes: raw_bytes(tree, at.node),
    }
}

/// Wrap freshly-merged content bytes between one element's own original
/// start/end tag bytes, verbatim (IO-REQ-25/IO-REQ-7: no ancestor's own
/// attributes are ever touched by this module).
///
/// Every call site in this module always hands non-empty `content` (the
/// edit path always continues through every element it wraps), so the one
/// real case this function must handle is the source element having been
/// authored in **self-closing form** (`<a:rPr sz="1800"/>`, `empty_form`)
/// with nothing to hold new content between — this is exactly the
/// "run had no `a:rPr` children at all" shape of the "color: None, insert
/// fresh" case. XML well-formedness guarantees a self-closing tag's own
/// span ends literally `/>`; converting to expanded form is stripping
/// those two bytes, appending `>`, the new content, then a synthesized
/// `</name>` using the element's own original name bytes (prefix
/// included, so a non-default namespace prefix round-trips exactly).
fn wrap_element(tree: &RawTree, elem_node: usize, content: &[u8]) -> Vec<u8> {
    let RawKind::Element {
        start_tag,
        end_tag,
        empty_form,
        name,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (every caller passes a `ChildRef.node`/`LiftedPart`
        // field that lift_part only ever populates with element indices),
        // but total rather than panicking either way (REL-REQ-5).
        return content.to_vec();
    };
    let mut out = Vec::with_capacity(content.len() + 32);
    if *empty_form {
        let open = tree.bytes(*start_tag);
        let cut = open.len().saturating_sub(2);
        out.extend_from_slice(&open[..cut]);
        out.push(b'>');
        out.extend_from_slice(content);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    } else {
        out.extend_from_slice(tree.bytes(*start_tag));
        out.extend_from_slice(content);
        out.extend_from_slice(tree.bytes((*end_tag).unwrap_or(*start_tag)));
    }
    out
}

/// Build one element's content-region bytes: the assembled typed slice
/// merged against its already-captured bag (App K B.47 anchor merge).
fn merged_content(items: &[RawTypedChild], bag: &UnknownBag) -> Vec<u8> {
    let mut out = Vec::new();
    emit_children(&mut out, items, bag);
    out
}

/// `@u`'s ECMA `ST_TextUnderlineType` lexical space, WRITE direction —
/// the exact reverse of `xenon_model::lift`'s own (private) `underline_kind`
/// read-side match arms. Kept as its own independent transcription of the
/// same ECMA string table rather than a shared helper: the two modules
/// read in opposite directions over disjoint concerns (lift never writes,
/// emit never parses), the same posture this crate's read/write split
/// takes everywhere else (B.47).
fn strike_kind_str(kind: StrikeKind) -> &'static str {
    match kind {
        StrikeKind::NoStrike => "noStrike",
        StrikeKind::SingleStrike => "sngStrike",
        StrikeKind::DoubleStrike => "dblStrike",
    }
}

/// `@cap`'s own ECMA spellings (`ST_TextCapsType`), the [`CapsKind`]
/// counterpart of [`strike_kind_str`] one field over.
fn caps_kind_str(kind: CapsKind) -> &'static str {
    match kind {
        CapsKind::None => "none",
        CapsKind::Small => "small",
        CapsKind::All => "all",
    }
}

fn underline_kind_str(kind: UnderlineKind) -> &'static str {
    match kind {
        UnderlineKind::None => "none",
        UnderlineKind::Words => "words",
        UnderlineKind::Single => "sng",
        UnderlineKind::Double => "dbl",
        UnderlineKind::Heavy => "heavy",
        UnderlineKind::Dotted => "dotted",
        UnderlineKind::DottedHeavy => "dottedHeavy",
        UnderlineKind::Dash => "dash",
        UnderlineKind::DashHeavy => "dashHeavy",
        UnderlineKind::DashLong => "dashLong",
        UnderlineKind::DashLongHeavy => "dashLongHeavy",
        UnderlineKind::DotDash => "dotDash",
        UnderlineKind::DotDashHeavy => "dotDashHeavy",
        UnderlineKind::DotDotDash => "dotDotDash",
        UnderlineKind::DotDotDashHeavy => "dotDotDashHeavy",
        UnderlineKind::Wavy => "wavy",
        UnderlineKind::WavyHeavy => "wavyHeavy",
        UnderlineKind::WavyDouble => "wavyDbl",
    }
}

/// Append one ` name="value"` attribute to an in-progress start tag,
/// double-quoted — see [`build_run_props_start_tag`]'s own doc comment
/// for why double-quoting specifically (not necessarily what the source
/// used).
fn push_attr(out: &mut Vec<u8>, name: &[u8], value: &[u8]) {
    out.push(b' ');
    out.extend_from_slice(name);
    out.extend_from_slice(b"=\"");
    out.extend_from_slice(value);
    out.push(b'"');
}

/// Rebuild `a:rPr`'s own START-TAG bytes around mutated `sz`/`b`/`i`/`u`
/// attributes — the attribute counterpart to [`wrap_element`]'s
/// content-only, verbatim-start-tag posture (this module's own doc
/// comment: `wrap_element` sufficed for the color feature because
/// `a:solidFill` is a *child element*, not one of `a:rPr`'s own
/// attributes; `sz`/`b`/`i`/`u` need this parallel mechanism instead).
///
/// XML attributes are unordered (unlike `a:rPr`'s schema-ordered typed
/// CHILDREN, which is what forces [`emit_run_props`]'s own careful "does
/// a fresh a:solidFill belong before latin/ea/cs" reasoning) — so this
/// function is free to rebuild the attribute list without any placement
/// care. It walks the ORIGINAL `a:rPr` element's own attrs in document
/// order and, for each one named `sz`/`b`/`i`/`u` specifically, substitutes
/// `props`'s CURRENT value (formatted per the exact ECMA string
/// conventions the read side already established: `sz` as its plain
/// decimal centipoint integer per [`crate::lift`]'s own `parse_num::<i32>`
/// acceptance set, `b`/`i` as `"1"`/`"0"` per that module's own
/// `parse_bool` acceptance set, `u` per [`underline_kind_str`]) if still
/// `Some`, or omits that attribute entirely if now `None`; every other
/// original attribute name/value passes through unchanged, in its
/// original position. After that pass, any of `sz`/`b`/`i`/`u` that is
/// `Some` in `props` but was **not** found among the original attrs at
/// all (a genuinely new attribute) is appended at the end.
///
/// Deliberately unconditional: this always re-derives `sz`/`b`/`i`/`u` from
/// `props`'s CURRENT value, whether or not *this specific edit* actually
/// touched that one field — a field the caller never touched still reads
/// back out as whatever [`crate::lift`] originally parsed it as, so
/// substituting it back in is a no-op in the common case (`sz`
/// specifically: its formatting is a plain `i32` decimal via
/// [`i32::to_string`], the same textual shape [`crate::lift`]'s own
/// `parse_num::<i32>` accepts back, so an untouched, canonically-authored
/// `sz` round-trips byte-for-byte). It is not a byte-for-byte no-op in one
/// narrow case, flagged honestly: an originally-authored non-canonical
/// boolean spelling (`b="true"` rather than `b="1"`) is reformatted to
/// this function's own canonical `"1"`/`"0"` spelling even when that
/// attribute itself was not part of this edit. This is a deliberate,
/// narrow simplification (the alternative — tracking "was sz/b/i/u
/// individually touched by *this* call" all the way down from
/// [`crate::edit::RunStyleEdit`] just to preserve an untouched attribute's
/// original textual spelling — was judged not worth the added plumbing for
/// a real-world corpus that overwhelmingly already authors `"1"`/`"0"`
/// and plain decimal `sz` values), not a silent one.
///
/// **Honest limitation**: `RawAttr` carries no per-attribute span (only
/// name + raw value bytes — "no per-attribute span" per its own doc
/// comment), so a pass-through attribute is re-serialized as
/// `name="value"` (double-quoted, the universal real-world OOXML
/// convention) rather than copied byte-for-byte from the source. This
/// only actually changes anything for authored forms this function
/// cannot see at all (single-quoted attribute values, or non-single
/// interior whitespace between attributes) — real but narrow, flagged
/// rather than silently claimed byte-identical.
///
/// Always produces a tag ending in a bare `>` (never self-closing `/>`)
/// — the caller ([`emit_run_props`]) has its own separate, correct answer
/// for whether the element needs a closing `</a:rPr>` or can stay
/// self-closing, from its own content-emptiness check; a start tag alone
/// cannot know that.
fn build_run_props_start_tag(tree: &RawTree, elem_node: usize, props: &RunProps) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (same defensive posture as `wrap_element`'s own
        // branch), but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };

    // **Every attribute this emitter is willing to rewrite, in one table.**
    //
    // Was eight hand-written `seen_x` flags and two parallel blocks per
    // attribute -- one inside the passthrough loop, one after it -- which
    // is twenty lines of identical shape for every field added and four
    // places to get a new one wrong. The table says the same thing once:
    // the attribute's name, and the bytes it should carry, or `None` to
    // mean "this edit does not speak to that attribute, leave whatever the
    // document already had".
    //
    // **`None` and absent are not the same thing.** A `None` entry whose
    // attribute IS present copies it through verbatim; a `Some` entry
    // overwrites it in place, keeping its original position so the diff
    // stays minimal; a `Some` entry whose attribute is absent is appended.
    // That is exactly the old behaviour, which is why this refactor is
    // pinned by the existing b/i/u/sz tests rather than new ones.
    let bool_bytes = |v: bool| -> Vec<u8> {
        if v {
            b"1".to_vec()
        } else {
            b"0".to_vec()
        }
    };
    let table: [(&[u8], Option<Vec<u8>>); 9] = [
        (b"sz", props.sz_centipt.map(|v| v.to_string().into_bytes())),
        (b"b", props.bold.map(bool_bytes)),
        (b"i", props.italic.map(bool_bytes)),
        (
            b"u",
            props
                .underline
                .map(|v| underline_kind_str(v).as_bytes().to_vec()),
        ),
        (
            b"strike",
            props.strike.map(|v| strike_kind_str(v).as_bytes().to_vec()),
        ),
        (
            b"cap",
            props.caps.map(|v| caps_kind_str(v).as_bytes().to_vec()),
        ),
        (
            b"spc",
            props.tracking_centipt.map(|v| v.to_string().into_bytes()),
        ),
        (
            b"baseline",
            props.baseline_pct1000.map(|v| v.to_string().into_bytes()),
        ),
        // `@lang` is a free string, so unlike every row above it has to
        // be escaped on the way out. `@altLang` is deliberately NOT here:
        // it is lifted but no op writes it, so it stays in the
        // passthrough where an edit cannot disturb it.
        (
            b"lang",
            props
                .lang
                .as_deref()
                .map(|v| escape_attr_value(v).into_bytes()),
        ),
    ];

    let mut seen = [false; 9];
    let mut out = Vec::with_capacity(64);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match table.iter().position(|(n, _)| *n == attr.name.as_slice()) {
            Some(idx) => {
                seen[idx] = true;
                if let Some(value) = &table[idx].1 {
                    push_attr(&mut out, table[idx].0, value);
                }
            }
            None => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    for (idx, (attr_name, value)) in table.iter().enumerate() {
        if !seen[idx] {
            if let Some(value) = value {
                push_attr(&mut out, attr_name, value);
            }
        }
    }
    out.push(b'>');
    out
}

/// The original `a:rPr` element's own CONTENT bytes, verbatim — empty for
/// a self-closing source (`empty_form`), otherwise the exact bytes between
/// its start and end tags. Used in place of the [`emit_children`] anchor
/// merge when [`ColorEdit::Untouched`] (see [`emit_run_props`]'s own doc
/// comment): a b/i/u-only edit never needs to touch content at all, so
/// this reuses it exactly rather than re-deriving something that should,
/// by construction, come out identical.
fn original_run_props_content(tree: &RawTree, elem_node: usize) -> Vec<u8> {
    let RawKind::Element {
        start_tag,
        end_tag,
        empty_form,
        ..
    } = &tree.node(elem_node).kind
    else {
        return Vec::new();
    };
    if *empty_form {
        return Vec::new();
    }
    let end = (*end_tag).unwrap_or(*start_tag);
    tree.bytes(Span {
        start: start_tag.end,
        end: end.start,
    })
    .to_vec()
}

/// Compose one `a:rPr`'s final bytes from its freshly-rebuilt start tag
/// ([`build_run_props_start_tag`], open, ending in a bare `>`) and its
/// content: self-closing (`<a:rPr .../>`) when content is empty —
/// preserving the clean, minimal-diff self-closing form real authored
/// decks (and this crate's own existing tests) already use when no
/// bold/italic/underline/color edit actually produces a child element —
/// or expanded (`<a:rPr ...>content</a:rPr>`) otherwise, closed with the
/// element's own original end-tag bytes when the source was already
/// expanded, or a synthesized `</name>` (the element's own original name
/// bytes, prefix included) when converting up from the source's own
/// self-closing form — the same conversion [`wrap_element`]'s own doc
/// comment already establishes for the color-only case, generalized here
/// to run off the REBUILT start tag instead of the verbatim original one.
///
/// Despite the name, this function's own logic is generic over any
/// already-existing element being given a freshly-rebuilt start tag — it
/// only ever queries `tree.node(elem_node)` for the element's own original
/// end-tag bytes/`empty_form`/`name`, never anything `RunProps`-specific.
/// [`emit_xfrm`] reuses it unchanged for `a:xfrm`'s own `rot`/`flipH`/
/// `flipV` attribute rewrite (paired with [`build_xfrm_start_tag`] instead
/// of [`build_run_props_start_tag`]) rather than duplicating this exact
/// compose step under a second name.
fn wrap_run_props(tree: &RawTree, elem_node: usize, start_tag: &[u8], content: &[u8]) -> Vec<u8> {
    let RawKind::Element {
        start_tag: orig_start_tag,
        end_tag,
        empty_form,
        name,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Not an element -- unreachable (same defensive posture as
        // `wrap_element`), but total rather than panicking (REL-REQ-5).
        return content.to_vec();
    };
    let mut out = Vec::with_capacity(start_tag.len() + content.len() + 16);
    if content.is_empty() {
        // start_tag always ends in a bare '>' (build_run_props_start_tag's
        // own contract) -- swap it for '/>' to stay self-closing.
        out.extend_from_slice(&start_tag[..start_tag.len().saturating_sub(1)]);
        out.extend_from_slice(b"/>");
        return out;
    }
    out.extend_from_slice(start_tag);
    out.extend_from_slice(content);
    if *empty_form {
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    } else {
        out.extend_from_slice(tree.bytes((*end_tag).unwrap_or(*orig_start_tag)));
    }
    out
}

/// Hand-synthesizes one fresh `<a:hlinkClick r:id="..."/>` element's
/// complete bytes -- [`crate::edit::set_run_hyperlink_and_reserialize`]'s
/// own Insert/Replace path, one `a:rPr`-child level down from
/// [`synthesize_new_shape_xml`]'s own "genuinely new bytes" posture.
/// Deliberately WHOLESALE, matching
/// [`crate::edit::SlideBackgroundEdit`]'s own documented "every call
/// replaces content wholesale, never a partial edit" posture: even a
/// REPLACE of an already-authored `a:hlinkClick` that carried other
/// attributes (`@tooltip`, `@action`, `@history`, …) drops all of that --
/// the fresh element always carries `@r:id` alone (see
/// [`crate::tree::HlinkClick::unknown_attrs`]'s own doc comment for the
/// same limitation stated at the model level). Inlines its own
/// `xmlns:r="..."` declaration rather than relying on whatever the rest of
/// the document happens to already bind: unlike `p:`/`a:` (used by the
/// document's own root element, so trivially always in scope for anything
/// this crate ever splices into a slide part), a slide with zero existing
/// `r:`-namespaced attributes anywhere could in principle never bind the
/// prefix at all -- rare in practice (every real, PowerPoint-authored
/// slide declares it regardless of use) but not assumed, the same
/// REL-REQ-5 "don't depend on an unstated fact" posture this module
/// already takes throughout. `r_id` is escaped via [`escape_attr_value`]
/// even though a mint id is always ASCII alnum by construction (the
/// `rId{N}` scheme every real call site actually uses) -- defense in
/// depth, not load-bearing today.
fn build_hlink_click_bytes(r_id: &str) -> Vec<u8> {
    format!(
        r#"<a:hlinkClick xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="{}"/>"#,
        escape_attr_value(r_id)
    )
    .into_bytes()
}

/// `a:rPr` (the leaf): rebuild both its own START TAG (around mutated
/// `b`/`i`/`u`, via [`build_run_props_start_tag`]) and, when `color_edit`
/// and/or `hlink_edit` says this edit actually touched `RunProps::color`/
/// `RunProps::hlink_click`, its CONTENT (around a mutated `a:solidFill`
/// and/or `a:hlinkClick`) from the run's own (already mutated)
/// [`RunProps`] — superseding the color-only version this module shipped
/// with commit c01b897, now combinable with bold/italic/underline/hyperlink
/// in one call. When BOTH `color_edit` and `hlink_edit` are
/// [`ColorEdit::Untouched`]/[`HlinkEdit::Untouched`], content is reused
/// verbatim via [`original_run_props_content`] instead ([`emit_run_props`]
/// doesn't so much as look at `props.color`/`props.hlink_click`/
/// `props.highlight`/`props.latin`/`props.ea`/`props.cs` on that path) —
/// see this function's own field-by-field reasoning below for the touched
/// path.
///
/// Either signal alone (or both together) enters the rebuild path. Each of
/// `color`/`hlink_click`'s own resulting [`RawTypedChild`] (`Some` when
/// untouched-but-present, freshly built when Inserted/Replaced, absent
/// entirely when `hlink_edit` is [`HlinkEdit::Removed`] or the field was
/// simply never present) is bucketed by whether it carries a REAL captured
/// ordinal: a `None`-ordinal (freshly Inserted) item has no true document
/// position to sort by, so it is placed directly at this level's own
/// front (`a:solidFill` — ECMA `CT_TextCharacterProperties`'s own fill
/// group sits before `effectLst`/`highlight`/`latin`/`ea`/`cs`/`hlinkClick`
/// entirely) or back (`a:hlinkClick` — that same sequence's own last-typed
/// slot here, after `cs`) by construction; every item that DOES carry a
/// real ordinal (untouched-verbatim, or Replaced-in-place) — `highlight`/
/// `latin`/`ea`/`cs` always fall in this bucket, never being a target of
/// any edit this module knows about yet — is collected into one middle
/// group and sorted by that ordinal, the same defensive "correct even
/// against a non-schema-order-authored file" posture the original
/// color-only `Replaced` arm already established.
fn emit_run_props(
    tree: &RawTree,
    props: &RunProps,
    color_edit: ColorEdit,
    hlink_edit: HlinkEdit,
    highlight_edit: ChildEdit,
    latin_edit: ChildEdit,
) -> Option<Vec<u8>> {
    let elem_node = props.at.node;
    let start_tag = build_run_props_start_tag(tree, elem_node, props);

    let color_untouched = matches!(color_edit, ColorEdit::Untouched);
    let hlink_untouched = matches!(hlink_edit, HlinkEdit::Untouched);
    let highlight_untouched = matches!(highlight_edit, ChildEdit::Untouched);
    let latin_untouched = matches!(latin_edit, ChildEdit::Untouched);

    let content = if color_untouched && hlink_untouched && highlight_untouched && latin_untouched {
        original_run_props_content(tree, elem_node)
    } else {
        let color_item: Option<RawTypedChild> = match color_edit {
            ColorEdit::Untouched => props.color.as_ref().map(|c| raw_typed(tree, c.at)),
            ColorEdit::Inserted | ColorEdit::Replaced { .. } => {
                let ColorValue::Srgb(hex) = &props.color.as_ref()?.value else {
                    // set_solid_fill_rgb only ever produces ColorValue::Srgb;
                    // anything else here means this was called against an
                    // unmutated RunProps -- a caller bug, degraded rather
                    // than panicked (REL-REQ-5).
                    return None;
                };
                let bytes =
                    format!(r#"<a:solidFill><a:srgbClr val="{hex}"/></a:solidFill>"#).into_bytes();
                let ordinal = match color_edit {
                    ColorEdit::Replaced { ordinal } => Some(ordinal),
                    _ => None,
                };
                Some(RawTypedChild { ordinal, bytes })
            }
        };

        let hlink_item: Option<RawTypedChild> = match hlink_edit {
            HlinkEdit::Untouched => props.hlink_click.as_ref().map(|h| raw_typed(tree, h.at)),
            HlinkEdit::Removed => None,
            HlinkEdit::Inserted | HlinkEdit::Replaced { .. } => {
                let bytes = build_hlink_click_bytes(&props.hlink_click.as_ref()?.r_id);
                let ordinal = match hlink_edit {
                    HlinkEdit::Replaced { ordinal } => Some(ordinal),
                    _ => None,
                };
                Some(RawTypedChild { ordinal, bytes })
            }
        };

        let mut front: Vec<RawTypedChild> = Vec::with_capacity(1);
        let mut middle: Vec<RawTypedChild> = Vec::with_capacity(4);
        let mut back: Vec<RawTypedChild> = Vec::with_capacity(1);

        if let Some(item) = color_item {
            if item.ordinal.is_some() {
                middle.push(item);
            } else {
                front.push(item);
            }
        }
        // **Placing a FRESHLY inserted child.** `middle` is sorted by
        // ordinal, and a fresh child has none. Putting it in `front` the
        // way a fresh `a:solidFill` goes would be wrong for these two:
        // ECMA's `CT_TextCharacterProperties` sequence puts `a:highlight`
        // after the fill group and `a:latin` after that, so a fresh one
        // landing first would produce a document in the wrong child
        // order.
        //
        // So a fresh child inherits the ordinal of the last EXISTING
        // sibling that must precede it, and is pushed after it. The sort
        // is stable, so equal keys keep push order, which puts the fresh
        // child immediately after its predecessor and before everything
        // with a higher ordinal. With no predecessor at all it takes 0 and
        // sorts to the front, which is also correct — nothing of lower
        // rank exists to sit above it.
        let mut last_existing: u32 = 0;
        if let Some(color) = &props.color {
            last_existing = color.at.ordinal;
        }

        match highlight_edit {
            ChildEdit::Untouched => {
                if let Some(highlight) = &props.highlight {
                    last_existing = highlight.at.ordinal;
                    middle.push(raw_typed(tree, highlight.at));
                }
            }
            // Removed: nothing takes its place.
            ChildEdit::Removed => {}
            ChildEdit::Inserted | ChildEdit::Replaced { .. } => {
                let spec = props.highlight.as_ref()?;
                let ColorValue::Srgb(hex) = &spec.value else {
                    // set_highlight_rgb only ever produces Srgb; anything
                    // else means this ran against an unmutated RunProps --
                    // a caller bug, degraded rather than panicked
                    // (REL-REQ-5), same posture as the color arm above.
                    return None;
                };
                let bytes =
                    format!(r#"<a:highlight><a:srgbClr val="{hex}"/></a:highlight>"#).into_bytes();
                let ordinal = match highlight_edit {
                    ChildEdit::Replaced { ordinal } => ordinal,
                    _ => last_existing,
                };
                last_existing = ordinal;
                middle.push(RawTypedChild {
                    ordinal: Some(ordinal),
                    bytes,
                });
            }
        }

        match latin_edit {
            ChildEdit::Untouched => {
                if let Some(latin) = &props.latin {
                    last_existing = latin.at.ordinal;
                    middle.push(raw_typed(tree, latin.at));
                }
            }
            // No op removes `a:latin`; were one to, nothing would take
            // its place either.
            ChildEdit::Removed => {}
            ChildEdit::Inserted | ChildEdit::Replaced { .. } => {
                let face = props.latin.as_ref()?;
                let bytes = format!(
                    r#"<a:latin typeface="{}"/>"#,
                    escape_attr_value(&face.typeface)
                )
                .into_bytes();
                let ordinal = match latin_edit {
                    ChildEdit::Replaced { ordinal } => ordinal,
                    _ => last_existing,
                };
                last_existing = ordinal;
                middle.push(RawTypedChild {
                    ordinal: Some(ordinal),
                    bytes,
                });
            }
        }
        let _ = last_existing;

        if let Some(ea) = &props.ea {
            middle.push(raw_typed(tree, ea.at));
        }
        if let Some(cs) = &props.cs {
            middle.push(raw_typed(tree, cs.at));
        }
        if let Some(item) = hlink_item {
            if item.ordinal.is_some() {
                middle.push(item);
            } else {
                back.push(item);
            }
        }
        middle.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));

        let mut items = Vec::with_capacity(front.len() + middle.len() + back.len());
        items.extend(front);
        items.extend(middle);
        items.extend(back);

        merged_content(&items, &props.unknown)
    };

    Some(wrap_run_props(tree, elem_node, &start_tag, &content))
}

/// `a:r` / `a:br` / `a:fld`: `a:rPr` and `a:t`, in original document order
/// — which one is rebuilt and which passes through verbatim depends on
/// `run_edit`.
///
/// [`RunEdit::Style`] (EXACTLY the logic this module shipped before this
/// slice, byte-for-byte unchanged): `a:rPr` is REQUIRED (`run.r_pr.as_ref()?`
/// — a style edit can only ever have been produced against a run that
/// already had properties to mutate, [`crate::edit::EditError::RunHasNoProperties`]'s
/// own guard) and recursed via [`emit_run_props`]; `a:t`, if present, passes
/// through verbatim via [`raw_typed`] — this arm never looks at
/// `run.text` at all.
///
/// [`RunEdit::Text`]: the exact inverse allocation of "required vs.
/// verbatim". `a:rPr`, if present, passes through 100% verbatim via
/// [`raw_typed`] — never required (ECMA's `CT_RegularTextRun` makes it
/// `minOccurs="0"`; a text edit works on a bare run with no properties at
/// all, [`crate::edit::set_run_text_and_reserialize`]'s own headline
/// regression case), never rebuilt — this edit kind never touches styling.
/// `a:t` is the one being rebuilt, from [`xenon_xml::text::escape_text`]'s
/// own output over the run's own current (already-mutated)
/// [`crate::tree::Run::text`] — always, even when `run.text` is empty (a
/// legitimate, real case: a run can validly hold `""` text; nothing here
/// treats that as an error or a special case beyond what
/// [`wrap_element`]/synthesis already handle naturally for empty content).
/// [`TextEdit::Replaced`] hands the escaped bytes to [`wrap_element`] at
/// `a:t`'s own captured node (reusing its original start/end tag bytes —
/// self-closing `<a:t/>` converts to expanded form exactly the way
/// [`wrap_element`]'s own doc comment already establishes for `a:rPr`);
/// [`TextEdit::Inserted`] synthesizes a bare `<a:t>...</a:t>` directly
/// (`run.t` is `None` in this case — the source has no `a:t` node at all
/// to index `tree` with, so this arm must not, and does not, ever call
/// [`wrap_element`] against it).
fn emit_run(tree: &RawTree, run: &Run, run_edit: RunEdit) -> Option<Vec<u8>> {
    match run_edit {
        RunEdit::Style {
            color_edit,
            hlink_edit,
            highlight_edit,
            latin_edit,
        } => {
            let props = run.r_pr.as_ref()?;
            let rpr_bytes = emit_run_props(
                tree,
                props,
                color_edit,
                hlink_edit,
                highlight_edit,
                latin_edit,
            )?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(props.at.ordinal),
                bytes: rpr_bytes,
            }];
            if let Some(t) = run.t {
                items.push(raw_typed(tree, t));
            }
            items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
            Some(wrap_element(
                tree,
                run.at.node,
                &merged_content(&items, &run.unknown),
            ))
        }
        RunEdit::Text { text_edit } => {
            let mut items = Vec::with_capacity(2);
            if let Some(props) = &run.r_pr {
                items.push(raw_typed(tree, props.at));
            }
            let escaped = escape_text(&run.text);
            let (t_ordinal, t_bytes) = match text_edit {
                TextEdit::Replaced => {
                    // TextEdit::Replaced is only ever constructed by
                    // set_run_text_and_reserialize when run.t was Some
                    // before the edit (the model side never clears a:t's
                    // own ChildRef when replacing its text) -- a None here
                    // means this was called against a mismatched
                    // (text_edit, run) pair, a caller-invariant violation,
                    // degraded rather than panicked (REL-REQ-5), the same
                    // posture emit_run_props's own ColorEdit branch
                    // already takes for props.color.
                    let t = run.t?;
                    (
                        Some(t.ordinal),
                        wrap_element(tree, t.node, escaped.as_bytes()),
                    )
                }
                TextEdit::Inserted => {
                    let mut out = Vec::with_capacity(escaped.len() + "<a:t></a:t>".len());
                    out.extend_from_slice(b"<a:t>");
                    out.extend_from_slice(escaped.as_bytes());
                    out.extend_from_slice(b"</a:t>");
                    (None, out)
                }
            };
            items.push(RawTypedChild {
                ordinal: t_ordinal,
                bytes: t_bytes,
            });
            items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
            Some(wrap_element(
                tree,
                run.at.node,
                &merged_content(&items, &run.unknown),
            ))
        }
    }
}

/// One run re-emitted exactly as it is, except that its text is `text` --
/// the building block of [`RunOp::Split`]: the same `a:rPr`, the same
/// unmodeled children, a different `a:t`. `None` only on the
/// caller-invariant violations [`emit_run`] itself degrades on.
pub(crate) fn clone_run_with_text(tree: &RawTree, run: &Run, text: &str) -> Option<Vec<u8>> {
    let mut copy = run.clone();
    copy.text = text.to_string();
    let text_edit = if run.t.is_some() {
        TextEdit::Replaced
    } else {
        TextEdit::Inserted
    };
    emit_run(tree, &copy, RunEdit::Text { text_edit })
}

/// `a:p`: `a:pPr` (verbatim, if present) plus every run, the target run
/// recursed and every other run verbatim, in original document order.
/// `run_edit` says which of [`emit_run`]'s two leaf shapes the recursion
/// takes — this function itself makes no distinction between a style edit
/// and a text edit, it only knows "one run on the path, recurse into it".
fn emit_paragraph(
    tree: &RawTree,
    para: &Paragraph,
    run_index: u32,
    run_edit: RunEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(para.runs.len() + 1);
    if let Some(props) = &para.props {
        items.push(raw_typed(tree, props.at));
    }
    let mut found = false;
    for (idx, run) in para.runs.iter().enumerate() {
        if !found && idx as u32 == run_index {
            found = true;
            let bytes = emit_run(tree, run, run_edit)?;
            items.push(RawTypedChild {
                ordinal: Some(run.at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, run.at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        para.at.node,
        &merged_content(&items, &para.unknown),
    ))
}

/// `p:txBody`: `a:bodyPr` (verbatim, if present) plus every paragraph, the
/// target paragraph recursed and every other paragraph verbatim. Same
/// `run_edit` pass-through posture as [`emit_paragraph`] — this level,
/// too, makes no distinction between the two [`RunEdit`] variants.
fn emit_txbody(
    tree: &RawTree,
    body: &TextBody,
    paragraph_index: u32,
    run_index: u32,
    run_edit: RunEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    let mut found = false;
    for (idx, para) in body.paragraphs.iter().enumerate() {
        if !found && idx as u32 == paragraph_index {
            found = true;
            let bytes = emit_paragraph(tree, para, run_index, run_edit)?;
            items.push(RawTypedChild {
                ordinal: Some(para.at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, para.at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        body.at.node,
        &merged_content(&items, &body.unknown),
    ))
}

/// `a:xfrm` (the leaf, mirroring [`emit_run_props`]'s own shape): rebuild
/// its own CONTENT (`a:off`/`a:ext`, each independently untouched-verbatim/
/// inserted/replaced per `xfrm_edit`; `a:chOff`/`a:chExt`, always
/// untouched-verbatim when present — see below) and, when `a:xfrm` itself
/// is being freshly inserted OR `xfrm_edit.attrs` says this edit touched at
/// least one of `rot`/`flipH`/`flipV`, its own START/END tags too.
///
/// **Two independent axes, not one**: whether `a:xfrm` itself is
/// pre-existing or freshly inserted (`xfrm_edit.xfrm_ordinal`), and whether
/// this edit touched any of its three attributes (`xfrm_edit.attrs`) — a
/// caller may set `rot` alone on an ALREADY-EXISTING `a:xfrm` (needing a
/// start-tag rebuild but no fresh-element synthesis), or set `off` alone on
/// a freshly-inserted one (needing fresh-element synthesis but no attribute
/// rebuild, exactly the pre-existing behavior this function already had),
/// or any other combination — this function's own final `match` below
/// handles all four combinations explicitly.
///
/// When `a:xfrm` already existed (`xfrm_edit.xfrm_ordinal` is `Some`, so
/// `xfrm.at.node` is a genuine node index into `tree` — see
/// [`XfrmEdit::xfrm_ordinal`]'s own doc comment) **and** `xfrm_edit.attrs`
/// is untouched, this function is simply [`wrap_element`] applied to that
/// node: `a:xfrm`'s original start/end tag bytes (rot/flipH/flipV and any
/// unknown attributes included) are reused byte-for-byte, unconditionally
/// — no rebuild mechanism is needed at all, the same shape
/// [`wrap_element`]'s own doc comment already establishes for the
/// color-only feature's `a:rPr` case, and the exact behavior this function
/// had before `a:xfrm`'s own attributes were ever in scope. When `a:xfrm`
/// already existed **and** `xfrm_edit.attrs` touched at least one
/// attribute, [`build_xfrm_start_tag`] rebuilds just the start tag (the
/// attribute-level counterpart of [`build_run_props_start_tag`]) and
/// [`wrap_run_props`] composes it with the (possibly also rebuilt) content
/// — reusing that function even though its name says "run props": its own
/// logic (start tag + content + the original element's own closing
/// convention) is generic over any already-existing element, not
/// `RunProps`-specific, see its own doc comment.
///
/// When `a:xfrm` is being freshly inserted (`xfrm_edit.xfrm_ordinal` is
/// `None` — `xfrm.at.node` is **not** a real `a:xfrm` node in this case,
/// see [`crate::tree::SpPr::xfrm_or_insert`]'s own doc comment for why, so
/// this function must not query `tree` for it), a `<a:xfrm ...>` open tag
/// (attributes included only for whichever of `rot`/`flipH`/`flipV`
/// `xfrm_edit.attrs` says this edit touched — see below) and matching
/// `</a:xfrm>` close tag are synthesized directly. For an untouched
/// attribute on a fresh insert, omitting it is correct, not a lossy
/// simplification: a freshly-synthesized [`Xfrm`] always has
/// `rot_60kdeg: 0`/`flip_h: false`/`flip_v: false`
/// ([`crate::tree::SpPr::xfrm_or_insert`]'s own contract), exactly ECMA's
/// own stated default values for those three attributes — omitting an
/// untouched one is equivalent to authoring it at its default. A TOUCHED
/// attribute on a fresh insert (e.g. a caller rotates a placeholder shape
/// that never had its own `a:xfrm` at all) is written explicitly instead,
/// from `xfrm`'s own current (already-mutated) value — the same "explicit
/// edit signal always wins, even when the value happens to equal the
/// default" posture [`build_run_props_start_tag`] already takes for
/// `props.bold == Some(false)`. At least one of `a:off`/`a:ext`/`rot`/
/// `flipH`/`flipV` is always being inserted/replaced/touched on this whole
/// path — an all-untouched edit is rejected up front by
/// [`crate::edit::ShapeTransformEdit::is_empty`] before this function is
/// ever reached — but CONTENT specifically (the `a:off`/`a:ext` child
/// bytes) *can* still be empty here: a caller may touch only `rot`/
/// `flipH`/`flipV` on a freshly-inserted `a:xfrm` that has no `a:off`/
/// `a:ext` at all, e.g. rotating a placeholder shape that inherits its own
/// position/size and has never authored its own `a:xfrm`. That produces a
/// non-self-closing `<a:xfrm rot="..."></a:xfrm>` with empty content
/// (rather than a self-closing `<a:xfrm rot="..."/>`) — schema-valid
/// (`CT_Transform2D`'s `off`/`ext` are both `minOccurs="0"`) and
/// byte-for-byte reparseable, just not the minimal-diff form
/// [`wrap_run_props`]'s own self-closing branch would pick for an
/// ALREADY-EXISTING element with empty content; this function's own
/// fresh-insert branch does not reuse [`wrap_run_props`] at all (it
/// synthesizes both tags directly, since there is no original element to
/// query for `empty_form`/end-tag bytes in the first place — see
/// [`crate::tree::SpPr::xfrm_or_insert`]'s own doc comment), so this
/// asymmetry is inherent to the fresh-insert case, not a missed
/// optimization.
///
/// `a:chOff`/`a:chExt` (group-child-space) are never touched by this
/// slice — out of scope, module doc comment — but [`Xfrm`] types them
/// generically regardless of whether the source `a:xfrm` sits under
/// `p:spPr` or `p:grpSpPr` ([`crate::lift::lift_part`]'s own `build_xfrm`
/// does not distinguish the two contexts). Real ECMA-376 `p:spPr/a:xfrm`
/// (`CT_Transform2D`, this function's own only real-world input — see this
/// module's own scope statement, `p:sp`/`p:cxnSp` only, never `p:grpSp`)
/// has no `chOff`/`chExt` at all (only `CT_GroupTransform2D`, `p:grpSpPr`'s
/// own xfrm type, does), so this is a defensive path for malformed/
/// adversarial input, not an expected real-world case — but when present,
/// they are preserved verbatim, unconditionally, so this splice never
/// silently drops them (the same REL-REQ-5-motivated defensive posture
/// [`crate::edit::EditError::ShapeHasNoSpPr`] takes for its own
/// adversarial-input case).
fn emit_xfrm(tree: &RawTree, xfrm: &Xfrm, xfrm_edit: XfrmEdit) -> Option<Vec<u8>> {
    let mut items: Vec<RawTypedChild> = Vec::with_capacity(4);

    match xfrm_edit.off {
        XfrmChildEdit::Untouched => {
            if let Some(off) = &xfrm.off {
                items.push(raw_typed(tree, off.at));
            }
        }
        XfrmChildEdit::Inserted | XfrmChildEdit::Replaced { .. } => {
            // Xfrm::set_off is infallible and always leaves Xfrm::off
            // Some(..) once called -- Inserted/Replaced both mean this
            // edit called it. A None here would mean this XfrmEdit was
            // built against a different (unmutated) Xfrm than the one
            // handed to this call -- a caller-invariant violation,
            // degraded rather than panicked (REL-REQ-5), same posture
            // emit_run_props's own ColorEdit branch already takes for
            // props.color.
            let off = xfrm.off.as_ref()?;
            let ordinal = match xfrm_edit.off {
                XfrmChildEdit::Replaced { ordinal } => Some(ordinal),
                _ => None,
            };
            items.push(RawTypedChild {
                ordinal,
                bytes: format!(r#"<a:off x="{}" y="{}"/>"#, off.x, off.y).into_bytes(),
            });
        }
    }

    match xfrm_edit.ext {
        XfrmChildEdit::Untouched => {
            if let Some(ext) = &xfrm.ext {
                items.push(raw_typed(tree, ext.at));
            }
        }
        XfrmChildEdit::Inserted | XfrmChildEdit::Replaced { .. } => {
            // Same reasoning as the a:off arm above, for Xfrm::set_ext.
            let ext = xfrm.ext.as_ref()?;
            let ordinal = match xfrm_edit.ext {
                XfrmChildEdit::Replaced { ordinal } => Some(ordinal),
                _ => None,
            };
            items.push(RawTypedChild {
                ordinal,
                bytes: format!(r#"<a:ext cx="{}" cy="{}"/>"#, ext.cx, ext.cy).into_bytes(),
            });
        }
    }

    // a:chOff/a:chExt -- see this function's own doc comment above.
    if let Some(ch_off) = &xfrm.ch_off {
        items.push(raw_typed(tree, ch_off.at));
    }
    if let Some(ch_ext) = &xfrm.ch_ext {
        items.push(raw_typed(tree, ch_ext.at));
    }

    // a:off precedes a:ext precedes a:chOff precedes a:chExt in ECMA's own
    // CT_Transform2D/CT_GroupTransform2D child order; sorting by captured
    // ordinal (Some) reproduces that for every untouched/replaced child,
    // and `emit_children`'s own array-order fallback for freshly-inserted
    // (ordinal: None) items means the push order above already puts a
    // fresh a:off before a fresh a:ext when both are inserted together --
    // this sort is a no-op in that specific case, not load-bearing for it.
    items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
    let content = merged_content(&items, &xfrm.unknown);

    Some(match xfrm_edit.xfrm_ordinal {
        Some(_) if xfrm_edit.attrs.touched_any() => {
            let start_tag = build_xfrm_start_tag(tree, xfrm.at.node, xfrm, xfrm_edit.attrs);
            wrap_run_props(tree, xfrm.at.node, &start_tag, &content)
        }
        Some(_) => wrap_element(tree, xfrm.at.node, &content),
        None => {
            let mut out = Vec::with_capacity(content.len() + "<a:xfrm></a:xfrm>".len() + 48);
            out.extend_from_slice(b"<a:xfrm");
            push_xfrm_touched_attrs(&mut out, xfrm, xfrm_edit.attrs);
            out.push(b'>');
            out.extend_from_slice(&content);
            out.extend_from_slice(b"</a:xfrm>");
            out
        }
    })
}

/// Appends whichever of `rot`/`flipH`/`flipV` `attrs_edit` says was
/// touched, formatted from `xfrm`'s own CURRENT (already-mutated) value —
/// shared by [`emit_xfrm`]'s own fresh-insert branch (appending to a bare
/// `<a:xfrm`) and [`build_xfrm_start_tag`]'s own "touched attribute absent
/// from the original tag" fallback (appending to a start tag rebuilt from
/// an existing element) so the exact attribute-formatting convention (plain
/// decimal `rot`; `"1"`/`"0"` `flipH`/`flipV`, the same canonical boolean
/// spelling [`build_run_props_start_tag`] already uses for `b`/`i`) lives
/// in exactly one place.
fn push_xfrm_touched_attrs(out: &mut Vec<u8>, xfrm: &Xfrm, attrs_edit: XfrmAttrsEdit) {
    if attrs_edit.rot {
        push_attr(out, b"rot", xfrm.rot_60kdeg.to_string().as_bytes());
    }
    if attrs_edit.flip_h {
        push_attr(out, b"flipH", if xfrm.flip_h { b"1" } else { b"0" });
    }
    if attrs_edit.flip_v {
        push_attr(out, b"flipV", if xfrm.flip_v { b"1" } else { b"0" });
    }
}

/// Rebuild `a:xfrm`'s own START-TAG bytes around mutated `rot`/`flipH`/
/// `flipV` attributes — the `a:xfrm` counterpart of
/// [`build_run_props_start_tag`], reached only when [`XfrmAttrsEdit::touched_any`]
/// is true (see [`emit_xfrm`]'s own doc comment for why an untouched
/// `attrs` never reaches this function at all: the existing element is
/// reused byte-for-byte via [`wrap_element`] instead, cheaper and provably
/// no-op-equivalent).
///
/// Unlike [`build_run_props_start_tag`] — which can tell "write this
/// attribute" from "omit it" purely from `RunProps::sz`/`b`/`i`/`u` each
/// being `Option` — `Xfrm::rot_60kdeg`/`flip_h`/`flip_v` are plain,
/// always-populated fields (see [`XfrmAttrsEdit`]'s own doc comment for
/// why), so this function consults `attrs_edit`'s own three bools instead:
/// for each of `rot`/`flipH`/`flipV` found among the ORIGINAL element's own
/// attrs, TOUCHED ones are substituted with `xfrm`'s current value
/// (formatted per the same convention [`push_xfrm_touched_attrs`] uses);
/// UNTOUCHED ones are reproduced from their own original raw bytes,
/// unchanged — a real difference from `build_run_props_start_tag`, which
/// always re-derives every one of its four attributes from the current
/// model value regardless of whether this specific call touched it (safe
/// there only because an untouched `Option` field's value is, by
/// construction, identical to whatever was originally authored — not true
/// here, since "untouched" and "the field's current value" are genuinely
/// different pieces of information for a non-`Option` field). Every other
/// original attribute passes through unchanged, in its original position,
/// same "double-quoted, not necessarily the source's own quoting" honest
/// limitation [`build_run_props_start_tag`]'s own doc comment already
/// states. After that pass, any TOUCHED attribute not found among the
/// original attrs at all (a genuinely new attribute) is appended at the
/// end via [`push_xfrm_touched_attrs`].
///
/// Always produces a tag ending in a bare `>` (never self-closing `/>`) —
/// same contract as [`build_run_props_start_tag`], for the same reason
/// ([`emit_xfrm`]'s own doc comment: content is never empty on this path).
fn build_xfrm_start_tag(
    tree: &RawTree,
    elem_node: usize,
    xfrm: &Xfrm,
    attrs_edit: XfrmAttrsEdit,
) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (same defensive posture as `wrap_element`'s own
        // branch), but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };

    let mut seen_rot = false;
    let mut seen_flip_h = false;
    let mut seen_flip_v = false;
    let mut out = Vec::with_capacity(64);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match attr.name.as_slice() {
            b"rot" => {
                seen_rot = true;
                if attrs_edit.rot {
                    push_attr(&mut out, b"rot", xfrm.rot_60kdeg.to_string().as_bytes());
                } else {
                    push_attr(&mut out, &attr.name, &attr.value_raw);
                }
            }
            b"flipH" => {
                seen_flip_h = true;
                if attrs_edit.flip_h {
                    push_attr(&mut out, b"flipH", if xfrm.flip_h { b"1" } else { b"0" });
                } else {
                    push_attr(&mut out, &attr.name, &attr.value_raw);
                }
            }
            b"flipV" => {
                seen_flip_v = true;
                if attrs_edit.flip_v {
                    push_attr(&mut out, b"flipV", if xfrm.flip_v { b"1" } else { b"0" });
                } else {
                    push_attr(&mut out, &attr.name, &attr.value_raw);
                }
            }
            _ => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    if !seen_rot && attrs_edit.rot {
        push_attr(&mut out, b"rot", xfrm.rot_60kdeg.to_string().as_bytes());
    }
    if !seen_flip_h && attrs_edit.flip_h {
        push_attr(&mut out, b"flipH", if xfrm.flip_h { b"1" } else { b"0" });
    }
    if !seen_flip_v && attrs_edit.flip_v {
        push_attr(&mut out, b"flipV", if xfrm.flip_v { b"1" } else { b"0" });
    }
    out.push(b'>');
    out
}

/// `p:spPr` (mirrors [`emit_run`]'s own shape one level up): `a:xfrm`
/// recursed via [`emit_xfrm`] — [`SpPr`]'s own *only* typed child; every
/// other child of `p:spPr` (`a:prstGeom`, fill/line choices, effects, …)
/// is not in the P0 typed subset at all (see [`SpPr`]'s own doc comment)
/// and always stays in [`SpPr::unknown`], merged back in at its own
/// recorded anchor exactly as it always was.
///
/// **`a:xfrm`, when present, must be `p:spPr`'s own *first* child**
/// (ECMA-376 `CT_ShapeProperties`'s fixed sequence: `xfrm?, (custGeom|
/// prstGeom)?, EG_FillProperties?, ln?, EG_EffectProperties?, …`). When
/// `a:xfrm` already existed (`xfrm_edit.xfrm_ordinal` is `Some`), the
/// generic [`merged_content`]/[`xenon_xml::emit::emit_children`] merge
/// already reproduces that correctly, since its original position was
/// necessarily schema-valid to begin with. **When `a:xfrm` is being
/// freshly synthesized** (`xfrm_edit.xfrm_ordinal` is `None`), the
/// generic merge cannot be used to place it: every one of `p:spPr`'s own
/// real untyped children was necessarily captured as
/// [`xenon_xml::emit::Anchor::AtStart`] when no `a:xfrm` existed yet to
/// anchor against ([`crate::lift::lift_part`]'s own `build_sppr`), and
/// `emit_children`'s own merge primitive has no flush point earlier than
/// `AtStart` — a freshly-created (`ordinal() == None`) typed child
/// "receive[s] no flush point" of its own (that function's own doc
/// comment) and so can never be placed *before* `AtStart` bag content
/// through the generic merge alone. This function bypasses the generic
/// merge for exactly this one case instead: the fresh `a:xfrm` bytes are
/// prepended directly, then `p:spPr`'s own original untyped content is
/// replayed verbatim in its own original order (`merged_content` called
/// with an empty typed slice is exactly that replay — there is nothing
/// else to merge it against, since `a:xfrm` is `SpPr`'s only typed
/// field). A real, adversarially-found bug this exact function used to
/// have: the naive one-`items`-list version placed a freshly-inserted
/// `a:xfrm` *after* `a:prstGeom`/fills/etc. instead of before them —
/// schema-invalid output that the shipped test suite's own "fresh
/// insert" test did not catch, since it only asserted the other
/// content's *presence*, never its position relative to the new
/// `a:xfrm`. Fixed here; see the regression test proving `a:xfrm`
/// precedes `a:prstGeom` in the output specifically, not just that both
/// are present.
///
/// `None` only if `sp_pr.xfrm` is somehow still absent here — unreachable
/// in practice, since [`crate::edit::set_shape_transform_and_reserialize`]
/// always calls [`crate::tree::SpPr::xfrm_or_insert`] before ever
/// constructing an [`XfrmEdit`] to hand to this module, but this function
/// stays total (REL-REQ-5) rather than assuming that invariant with an
/// `unwrap`/panic.
fn emit_sp_pr(tree: &RawTree, sp_pr: &SpPr, xfrm_edit: XfrmEdit) -> Option<Vec<u8>> {
    let xfrm = sp_pr.xfrm.as_ref()?;
    let xfrm_bytes = emit_xfrm(tree, xfrm, xfrm_edit)?;
    let content = match xfrm_edit.xfrm_ordinal {
        Some(ordinal) => {
            let items = [RawTypedChild {
                ordinal: Some(ordinal),
                bytes: xfrm_bytes,
            }];
            merged_content(&items, &sp_pr.unknown)
        }
        None => {
            let mut out = Vec::with_capacity(xfrm_bytes.len() + 64);
            out.extend_from_slice(&xfrm_bytes);
            out.extend_from_slice(&merged_content(&[], &sp_pr.unknown));
            out
        }
    };
    Some(wrap_element(tree, sp_pr.at.node, &content))
}

// -------------------------------------------------------- shape-fill splice

/// `<a:noFill/>` or `<a:solidFill><a:srgbClr val="..."/></a:solidFill>` —
/// this primitive's own only two writable `EG_FillProperties` choices
/// (ECMA-376 §20.1.2.2.35 `CT_ShapeProperties`'s fill-choice group; see
/// [`crate::edit::set_shape_fill_and_reserialize`]'s own doc comment for
/// why the other four choices — `a:gradFill`/`a:blipFill`/`a:pattFill`/
/// `a:grpFill` — are never WRITTEN by this function, only ever rejected as
/// an existing value found on the READ side, in that same orchestrator).
fn render_fill_bytes(write: FillWrite) -> Vec<u8> {
    match write {
        FillWrite::NoFill => b"<a:noFill/>".to_vec(),
        FillWrite::Solid(hex) => render_solid_fill_bytes(hex),
        FillWrite::Gradient(spec) => render_gradient_fill_bytes(&spec),
        FillWrite::Picture { embed_attr, rid } => {
            // `<a:stretch><a:fillRect/></a:stretch>` is "scale the image
            // to the shape's box", which is what "fill this shape with
            // this picture" means. The alternative, `a:tile`, repeats it
            // -- a different request, and one nothing here can ask for.
            let mut out = Vec::with_capacity(96);
            out.extend_from_slice(b"<a:blipFill><a:blip ");
            out.extend_from_slice(embed_attr.as_bytes());
            out.extend_from_slice(b"=\"");
            out.extend_from_slice(rid.as_bytes());
            out.extend_from_slice(b"\"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>");
            out
        }
    }
}

/// `<a:gradFill>…</a:gradFill>` for [`FillWrite::Gradient`].
///
/// **The element order is the schema's, not a preference.**
/// `CT_GradientFillProperties` is an `xsd:sequence`: `a:gsLst`, then the
/// `a:lin`/`a:path` choice, then `a:tileRect`. Emitting the shape before
/// the stop list produces a file PowerPoint refuses to open, so the order
/// here is fixed rather than incidental.
///
/// `rotWithShape="1"` matches what PowerPoint itself authors and means
/// the gradient turns with the shape; a caller has no way to ask for the
/// other value, so it is stated once here rather than threaded through
/// the op grammar as a field nobody would set.
fn render_gradient_fill_bytes(spec: &GradientWrite) -> Vec<u8> {
    let mut out = Vec::with_capacity(96 + spec.stops.len() * 48);
    out.extend_from_slice(br#"<a:gradFill rotWithShape="1"><a:gsLst>"#);
    for stop in &spec.stops {
        out.extend_from_slice(br#"<a:gs pos=""#);
        out.extend_from_slice(stop.pos_pct1000.to_string().as_bytes());
        out.extend_from_slice(br#""><a:srgbClr val=""#);
        out.extend_from_slice(&stop.rgb_hex);
        out.extend_from_slice(br#""/></a:gs>"#);
    }
    out.extend_from_slice(b"</a:gsLst>");
    match spec.kind {
        GradientKindWrite::Linear { angle_60kdeg } => {
            out.extend_from_slice(br#"<a:lin ang=""#);
            out.extend_from_slice(angle_60kdeg.to_string().as_bytes());
            out.extend_from_slice(br#"" scaled="0"/>"#);
        }
        GradientKindWrite::Radial => {
            out.extend_from_slice(
                br#"<a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path>"#,
            );
        }
    }
    out.extend_from_slice(b"</a:gradFill>");
    out
}

/// `<a:solidFill><a:srgbClr val="..."/></a:solidFill>` — shared by
/// [`render_fill_bytes`] (`p:spPr`'s own direct fill choice) and
/// [`emit_ln`] (`a:ln`'s own nested one, one schema level deeper): both
/// [`crate::edit::set_shape_fill_and_reserialize`]/
/// [`crate::edit::set_shape_line_and_reserialize`] only ever WRITE a solid
/// RGB color, never any other `EG_ColorChoice` base
/// ([`crate::tree::ColorValue`]'s own six-way choice). `hex` is written
/// byte-for-byte, never through a `str` conversion — see
/// `crate::edit::rgb_hex_bytes`'s own doc comment for why it is always
/// exactly six uppercase ASCII hex digits by the time it reaches here.
/// `a:prstDash@val`'s own ECMA spellings, the [`DashKind`] counterpart of
/// [`underline_kind_str`] one element over.
fn dash_kind_str(kind: DashKind) -> &'static str {
    match kind {
        DashKind::Solid => "solid",
        DashKind::Dot => "dot",
        DashKind::Dash => "dash",
        DashKind::LgDash => "lgDash",
        DashKind::DashDot => "dashDot",
        DashKind::LgDashDot => "lgDashDot",
        DashKind::LgDashDotDot => "lgDashDotDot",
        DashKind::SysDash => "sysDash",
        DashKind::SysDot => "sysDot",
        DashKind::SysDashDot => "sysDashDot",
        DashKind::SysDashDotDot => "sysDashDotDot",
    }
}

/// `a:ln@cap`'s own ECMA spellings.
fn line_cap_str(kind: LineCapKind) -> &'static str {
    match kind {
        LineCapKind::Flat => "flat",
        LineCapKind::Round => "rnd",
        LineCapKind::Square => "sq",
    }
}

/// `a:headEnd@type`/`a:tailEnd@type`'s own ECMA spellings.
fn line_end_kind_str(kind: LineEndKind) -> &'static str {
    match kind {
        LineEndKind::None => "none",
        LineEndKind::Triangle => "triangle",
        LineEndKind::Stealth => "stealth",
        LineEndKind::Diamond => "diamond",
        LineEndKind::Oval => "oval",
        LineEndKind::Arrow => "arrow",
    }
}

/// `@w`/`@len`'s own ECMA spellings.
fn line_end_size_str(size: LineEndSize) -> &'static str {
    match size {
        LineEndSize::Small => "sm",
        LineEndSize::Medium => "med",
        LineEndSize::Large => "lg",
    }
}

/// `<a:prstDash val="..."/>`.
fn render_prst_dash_xml(kind: DashKind) -> Vec<u8> {
    format!(r#"<a:prstDash val="{}"/>"#, dash_kind_str(kind)).into_bytes()
}

/// The join choice: one empty element, named by the choice itself.
fn render_line_join_xml(kind: LineJoinKind) -> Vec<u8> {
    match kind {
        LineJoinKind::Round => b"<a:round/>".to_vec(),
        LineJoinKind::Bevel => b"<a:bevel/>".to_vec(),
        LineJoinKind::Miter => b"<a:miter/>".to_vec(),
    }
}

/// `<a:headEnd type="..." w="..." len="..."/>`, with the two sizes
/// omitted unless named -- ECMA defaults them, and writing a default
/// back would author a value the caller never asked for (the same
/// posture `emit_xfrm`'s own fresh-insert branch takes for an untouched
/// `rot`).
fn render_line_end_xml(tag: &str, end: LineEndWrite) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    out.push(b'<');
    out.extend_from_slice(tag.as_bytes());
    push_attr(&mut out, b"type", line_end_kind_str(end.kind).as_bytes());
    if let Some(w) = end.width {
        push_attr(&mut out, b"w", line_end_size_str(w).as_bytes());
    }
    if let Some(len) = end.length {
        push_attr(&mut out, b"len", line_end_size_str(len).as_bytes());
    }
    out.extend_from_slice(b"/>");
    out
}

/// One element's local name, read from its own serialized bytes -- the
/// bag holds bytes, not nodes, so a slot has to be recognized from the
/// start tag. A fourth private copy of a helper several modules keep
/// their own of, following this workspace's stated convention (see
/// `crate::lift`'s own `attr_local_name`).
fn element_local_name(bytes: &[u8]) -> Option<&[u8]> {
    let rest = bytes.strip_prefix(b"<")?;
    let end = rest
        .iter()
        .position(|b| b.is_ascii_whitespace() || *b == b'/' || *b == b'>')
        .unwrap_or(rest.len());
    let name = &rest[..end];
    Some(match name.iter().position(|b| *b == b':') {
        Some(colon) => &name[colon + 1..],
        None => name,
    })
}

fn render_solid_fill_bytes(hex: [u8; 6]) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    out.extend_from_slice(br#"<a:solidFill><a:srgbClr val=""#);
    out.extend_from_slice(&hex);
    out.extend_from_slice(br#""/></a:solidFill>"#);
    out
}

/// `p:spPr`'s own direct children, exactly as `tree` itself already orders
/// them — the raw counterpart of [`elem_parts`](crate::lift)'s own
/// `(attrs, children)` pair, reimplemented locally rather than exposed
/// from `lift.rs` (this module's own established "every ancestor's own
/// attributes/child order untouched" posture never needed a `lift.rs`
/// dependency before; see [`emit_sp_pr_fill`]/[`emit_sp_pr_ln`]'s own doc
/// comments for why THESE two functions, uniquely in this module, work
/// directly off raw children instead of the typed/[`emit_children`]
/// merge). Includes EVERY child node — elements, text (whitespace
/// included), comments — since a position-preserving verbatim replay
/// needs all of them, not just elements.
fn sp_pr_children(tree: &RawTree, sp_pr_node: usize) -> &[usize] {
    match &tree.node(sp_pr_node).kind {
        RawKind::Element { children, .. } => children,
        _ => &[],
    }
}

/// `p:spPr`'s own direct fill-choice child ([`EditKind::ShapeFill`]) —
/// the fill-level counterpart of [`emit_sp_pr`]'s own `a:xfrm` splice, one
/// `CT_ShapeProperties` slot over (ECMA-376 §20.1.2.2.35's fixed sequence:
/// `xfrm?, (custGeom|prstGeom)?, EG_FillProperties?, ln?,
/// EG_EffectProperties?, …` — verified against the schema directly, not
/// assumed; see [`crate::edit::set_shape_fill_and_reserialize`]'s own doc
/// comment).
///
/// **Deliberately bypasses `p:spPr`'s own typed/bag partition entirely**
/// ([`SpPr::unknown`]/[`merged_content`]/[`emit_children`]) — unlike every
/// other splice in this module. A first version of this function (and this
/// whole cluster) instead promoted the fill choice/`a:ln` into two more
/// [`SpPr`] fields, mirroring `a:xfrm`'s own established shape exactly;
/// that version passed every unit test in this crate but was caught,
/// before landing, by this crate's own mandatory real-file render
/// verification step: typing them permanently REMOVES them from
/// [`SpPr::unknown`] for every part this crate ever lifts (`capture_children`'s
/// partition is binary, typed XOR bag), silently blinding
/// `xenon_core::theme::resolve_shape_fill` (an independent, already-shipped
/// consumer that scans that exact bag, by element name, for rendering) —
/// not a compile error, a silent loss of already-authored `a:solidFill`/
/// `a:noFill` fidelity in every render. See
/// [`crate::lift::scan_sp_pr_fill_and_ln`]'s own doc comment for the full
/// story and the fix: `p:spPr`'s typed/bag split now stays **exactly**
/// what `a:xfrm`-only `build_sppr` always produced; this function instead
/// walks `sp_pr_node`'s own raw children directly
/// ([`sp_pr_children`]), reproducing every one of them — `a:xfrm`,
/// geometry, `a:ln`, effects, even interleaved whitespace/comments —
/// **verbatim, in their own exact original relative position**, except
/// the ONE slot this call is editing.
///
/// [`crate::lift::scan_sp_pr_fill_and_ln`] locates the existing fill
/// choice (if any) and `a:ln` (if any) among those same raw children.
/// Already exists: this walk substitutes `new_fill_bytes` for that one
/// child's own original span, leaving every other child (`a:ln` included)
/// exactly where it already was — trivially correct, the same "already
/// schema-valid position" reasoning [`emit_sp_pr`]'s own doc comment gives
/// for `a:xfrm`'s already-existing case, just reached by direct position
/// matching instead of ordinal comparison. Freshly inserted: this walk
/// splices `new_fill_bytes` in immediately before `a:ln`'s own child (when
/// `a:ln` exists — ECMA's own fill-before-ln sequencing, exact, since
/// EVERY other child keeps its own already-correct original position
/// regardless), or appends it at the very end of `p:spPr`'s own children
/// otherwise.
///
/// **Known limitation, stated honestly (not silently claimed correct,
/// matching this module's own established posture for run-color's
/// `a:effectLst` gap):** when the fill choice is being freshly inserted,
/// `a:ln` is ALSO absent, and `p:spPr` nonetheless carries unmodeled
/// content that schema-FOLLOWS the fill slot (`a:effectLst`/`a:effectDag`/
/// `a:scene3d`/`a:sp3d`/`a:extLst`), that content has no `a:ln` marker for
/// this function to splice ahead of, so appending at the very end places
/// the fresh fill BEFORE it (correct) but also before nothing else stands
/// in the way — wait, more precisely: appending at the end is only WRONG
/// when such trailing content exists, since the fresh fill would then land
/// AFTER it, schema-backwards. Out of scope to close in this slice
/// (closing it fully would mean this function also recognizing
/// `a:prstGeom`/`a:custGeom`/every `EG_EffectProperties` alternative by
/// name, well beyond this cluster's own fill/line scope); every test this
/// function ships avoids exercising that specific combination.
fn emit_sp_pr_fill(tree: &RawTree, sp_pr_node: usize, write: FillWrite) -> Option<Vec<u8>> {
    let (existing_fill, existing_ln) = crate::lift::scan_sp_pr_fill_and_ln(tree, sp_pr_node);
    let new_fill_bytes = render_fill_bytes(write);
    let replace_node = existing_fill.as_ref().map(|f| f.at.node);
    let insert_before_node = existing_ln.as_ref().map(|l| l.at.node);

    let mut out = Vec::with_capacity(new_fill_bytes.len() + 128);
    let mut placed = false;
    for &child in sp_pr_children(tree, sp_pr_node) {
        if Some(child) == replace_node {
            out.extend_from_slice(&new_fill_bytes);
            placed = true;
            continue;
        }
        if !placed && replace_node.is_none() && Some(child) == insert_before_node {
            out.extend_from_slice(&new_fill_bytes);
            placed = true;
        }
        out.extend_from_slice(&raw_bytes(tree, child));
    }
    if !placed {
        out.extend_from_slice(&new_fill_bytes);
    }
    Some(wrap_element(tree, sp_pr_node, &out))
}

/// `p:spPr`'s own geometry child ([`EditKind::ShapeGeometry`]) — the
/// geometry-slot counterpart of [`emit_sp_pr_fill`] one slot over, and
/// the same direct walk over [`sp_pr_children`] for the same reason
/// (that function's own doc comment has it in full).
///
/// `CT_ShapeProperties`' sequence is `a:xfrm?, EG_Geometry?,
/// EG_FillProperties?, a:ln?, …`, so the new `a:prstGeom` replaces an
/// existing geometry child where there is one — `a:custGeom` included,
/// since the two share ECMA's one geometry slot and leaving both would
/// be invalid — and otherwise lands immediately after `a:xfrm`, or
/// first when there is no `a:xfrm` either.
///
/// **The new geometry carries an EMPTY `a:avLst`, deliberately.**
/// Adjustment guides are named per preset: `roundRect`'s `adj` is a
/// corner radius, `snip2SameRect`'s `adj1`/`adj2` are two corner cuts,
/// and a `smileyFace`'s is the curve of the mouth. Carrying the old
/// shape's guides across would apply one preset's numbers to another
/// preset's parameters, which is meaningless at best. PowerPoint drops
/// them on a shape change too; this writes `<a:avLst/>` so the new
/// preset resolves at its own documented defaults.
fn emit_sp_pr_geometry(tree: &RawTree, sp_pr_node: usize, preset: &str) -> Option<Vec<u8>> {
    let new_bytes = format!(
        r#"<a:prstGeom prst="{}"><a:avLst/></a:prstGeom>"#,
        escape_attr_value(preset)
    )
    .into_bytes();

    let local = |child: usize| -> Option<Vec<u8>> {
        match &tree.node(child).kind {
            RawKind::Element { name, .. } => Some(match name.iter().position(|b| *b == b':') {
                Some(colon) => name[colon + 1..].to_vec(),
                None => name.clone(),
            }),
            _ => None,
        }
    };

    let children = sp_pr_children(tree, sp_pr_node);
    let replace_node = children
        .iter()
        .copied()
        .find(|&c| matches!(local(c).as_deref(), Some(b"prstGeom" | b"custGeom")));
    // With no geometry to replace, the new one goes directly after
    // `a:xfrm` -- which means before the first child that is not it.
    let after_xfrm = children
        .iter()
        .copied()
        .find(|&c| !matches!(local(c).as_deref(), Some(b"xfrm")));

    let mut out = Vec::with_capacity(new_bytes.len() + 128);
    let mut placed = false;
    for &child in children {
        if Some(child) == replace_node {
            out.extend_from_slice(&new_bytes);
            placed = true;
            continue;
        }
        if !placed && replace_node.is_none() && Some(child) == after_xfrm {
            out.extend_from_slice(&new_bytes);
            placed = true;
        }
        out.extend_from_slice(&raw_bytes(tree, child));
    }
    if !placed {
        out.extend_from_slice(&new_bytes);
    }
    Some(wrap_element(tree, sp_pr_node, &out))
}

/// What one entry of an attribute table does to the attribute it names.
///
/// Three states, because all three are real: leave what the document
/// has, write this, or take it out. REMOVE is not a theoretical case --
/// `p:sldSz@type` names a slide-size preset, and changing the
/// dimensions to something that is not a preset makes any surviving
/// `@type` a false claim about the deck. PowerPoint itself writes no
/// `@type` for its own default widescreen size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttrEdit {
    /// Copy the document's own value through, if it has one.
    Keep,
    /// Write these bytes.
    Set(Vec<u8>),
    /// Remove the attribute.
    Remove,
}

/// Rebuild one element's start tag around an attribute table, keeping
/// its name, its other attributes, their order, and whether it was
/// authored self-closing.
///
/// The many-attribute, three-state counterpart of
/// [`build_start_tag_with_replaced_attr`]. **Preserving the empty form
/// is the part that matters here** and is why this is not that
/// function with a loop: `p:sldSz` is authored `<p:sldSz cx=… cy=…/>`,
/// and a builder that always closed with a bare `>` would turn it into
/// an unclosed element.
pub(crate) fn build_start_tag_with_attrs(
    tree: &RawTree,
    elem_node: usize,
    table: &[(&[u8], AttrEdit)],
) -> Vec<u8> {
    let RawKind::Element {
        attrs,
        name,
        empty_form,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Not an element -- unreachable on any node index this module is
        // ever handed, but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };

    let mut seen = vec![false; table.len()];
    let mut out = Vec::with_capacity(96);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match table.iter().position(|(n, _)| *n == attr.name.as_slice()) {
            Some(idx) => {
                seen[idx] = true;
                match &table[idx].1 {
                    AttrEdit::Keep => push_attr(&mut out, &attr.name, &attr.value_raw),
                    AttrEdit::Set(value) => push_attr(&mut out, table[idx].0, value),
                    AttrEdit::Remove => {}
                }
            }
            None => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    for (idx, (attr_name, write)) in table.iter().enumerate() {
        if !seen[idx] {
            if let AttrEdit::Set(value) = write {
                push_attr(&mut out, attr_name, value);
            }
        }
    }
    if *empty_form {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
    }
    out
}

/// One element's attributes rewritten, every other byte of the part
/// reproduced verbatim.
///
/// A span splice around the START TAG alone — the same technique
/// [`clone_shape_with_new_id`] uses around a whole `p:cNvPr`, narrowed
/// to the one region that changes. Nothing else in the document is
/// walked, re-emitted or re-indented, which is both the cheapest and
/// the most obviously loss-free way to change an attribute on an
/// element that may have an arbitrarily large subtree under it (a
/// slide's `p:sld` root, for instance).
pub(crate) fn part_with_rewritten_attrs(
    tree: &RawTree,
    elem_node: usize,
    table: &[(&[u8], AttrEdit)],
) -> Vec<u8> {
    let RawKind::Element { start_tag, .. } = &tree.node(elem_node).kind else {
        return tree.src().to_vec();
    };
    let new_tag = build_start_tag_with_attrs(tree, elem_node, table);
    let src = tree.src();
    let mut out = Vec::with_capacity(src.len() + new_tag.len());
    out.extend_from_slice(&src[..start_tag.start]);
    out.extend_from_slice(&new_tag);
    out.extend_from_slice(&src[start_tag.end..]);
    out
}

/// One element attribute's raw value, read off the tree.
fn elem_attr<'a>(tree: &'a RawTree, node: usize, want: &[u8]) -> Option<&'a [u8]> {
    match &tree.node(node).kind {
        RawKind::Element { attrs, .. } => attrs
            .iter()
            .find(|a| a.name.as_slice() == want)
            .map(|a| a.value_raw.as_slice()),
        _ => None,
    }
}

/// One element's local name, read off the tree (the node counterpart of
/// [`element_local_name`], which reads serialized bytes).
fn node_local_name<'a>(tree: &'a RawTree, node: usize) -> Option<&'a [u8]> {
    match &tree.node(node).kind {
        RawKind::Element { name, .. } => Some(match name.iter().position(|b| *b == b':') {
            Some(colon) => &name[colon + 1..],
            None => name.as_slice(),
        }),
        _ => None,
    }
}

/// `<a:gd name="…" fmla="val N"/>`.
fn render_gd_xml(name: &str, value: i32) -> Vec<u8> {
    format!(r#"<a:gd name="{name}" fmla="val {value}"/>"#).into_bytes()
}

/// One shape's `a:prstGeom@prst`, read off its `p:spPr`.
///
/// `None` when there is no `a:prstGeom` -- a custom-geometry shape or
/// one with no geometry child at all.
pub(crate) fn shape_preset_name(tree: &RawTree, sp_pr_node: usize) -> Option<String> {
    let geom = sp_pr_children(tree, sp_pr_node)
        .iter()
        .copied()
        .find(|&c| node_local_name(tree, c) == Some(b"prstGeom"))?;
    let raw = elem_attr(tree, geom, b"prst")?;
    Some(String::from_utf8_lossy(raw).into_owned())
}

/// `p:spPr/a:prstGeom/a:avLst` ([`EditKind::ShapeAdjust`]) — the yellow
/// handle.
///
/// Rebuilds the geometry child in place, keeping its own start tag (and
/// so its `@prst`) byte for byte, and replacing only its `a:avLst`.
/// Guides the edit does not name are carried across **verbatim**, whole
/// `a:gd` elements rather than re-rendered from a parsed `@fmla`: a
/// guide's formula is a little expression language (`val`, `pin`,
/// `*/`, …) and this op has no business re-spelling one it was not
/// asked about.
///
/// `None` when the shape has no `a:prstGeom` — a custom-geometry or
/// geometry-less shape has no adjustment handles, and the orchestrator
/// turns that into a refusal rather than inventing one.
fn emit_sp_pr_adjust(tree: &RawTree, sp_pr_node: usize, edit: &AdjustWrite) -> Option<Vec<u8>> {
    let children = sp_pr_children(tree, sp_pr_node);
    let geom_node = children
        .iter()
        .copied()
        .find(|&c| node_local_name(tree, c) == Some(b"prstGeom"))?;

    // The existing guides, in document order, each either kept verbatim
    // or replaced by this edit's own value.
    let mut gds: Vec<Vec<u8>> = Vec::new();
    let mut replaced: Vec<&[u8]> = Vec::new();
    let av_lst = sp_pr_children(tree, geom_node)
        .iter()
        .copied()
        .find(|&c| node_local_name(tree, c) == Some(b"avLst"));
    if let Some(av_lst) = av_lst {
        for &gd in sp_pr_children(tree, av_lst) {
            if node_local_name(tree, gd) != Some(b"gd") {
                // Not a guide: `a:avLst` holds only `a:gd` in ECMA, so
                // this is something a future revision added. Verbatim.
                gds.push(raw_bytes(tree, gd));
                continue;
            }
            match elem_attr(tree, gd, b"name") {
                Some(name) => match edit.value_for(name) {
                    Some(value) => {
                        gds.push(render_gd_xml(&String::from_utf8_lossy(name), value));
                        replaced.push(name);
                    }
                    None => gds.push(raw_bytes(tree, gd)),
                },
                None => gds.push(raw_bytes(tree, gd)),
            }
        }
    }
    // Whatever this edit named and the document did not already carry.
    for (name, value) in edit.named() {
        if !replaced.iter().any(|seen| *seen == name.as_bytes()) {
            gds.push(render_gd_xml(name, value));
        }
    }

    // **A preset with several handles is written with ALL of them.**
    // PowerPoint does exactly that -- move one handle and it saves every
    // handle, the rest at their defaults -- and it needs it: a
    // `snip2SameRect` carrying `adj1` alone is a file PowerPoint refuses
    // to open. (Found when the viewer's demo deck, built entirely by this
    // engine's own ops, would not open.) So the preset's guides are
    // written in its own order, each from this edit, else the document,
    // else the preset's default, and any other child the list held
    // follows them unchanged.
    let prst = elem_attr(tree, geom_node, b"prst").map(|v| String::from_utf8_lossy(v).into_owned());
    if let Some(defaults) = prst
        .as_deref()
        .and_then(crate::edit::preset_adjust_defaults)
    {
        let mut existing: Vec<(Option<Vec<u8>>, Vec<u8>)> = Vec::new();
        if let Some(av_lst) = av_lst {
            for &child in sp_pr_children(tree, av_lst) {
                let name = (node_local_name(tree, child) == Some(b"gd"))
                    .then(|| elem_attr(tree, child, b"name").map(<[u8]>::to_vec))
                    .flatten();
                existing.push((name, raw_bytes(tree, child)));
            }
        }
        let mut full: Vec<Vec<u8>> = Vec::with_capacity(defaults.len() + existing.len());
        for (name, default) in defaults {
            full.push(match edit.value_for(name.as_bytes()) {
                Some(value) => render_gd_xml(name, value),
                None => existing
                    .iter()
                    .find(|(n, _)| n.as_deref() == Some(name.as_bytes()))
                    .map_or_else(|| render_gd_xml(name, *default), |(_, raw)| raw.clone()),
            });
        }
        for (name, raw) in &existing {
            let is_preset_guide = name
                .as_deref()
                .is_some_and(|n| defaults.iter().any(|(d, _)| d.as_bytes() == n));
            if !is_preset_guide {
                full.push(raw.clone());
            }
        }
        gds = full;
    }

    let mut av_bytes = Vec::with_capacity(48);
    if gds.is_empty() {
        av_bytes.extend_from_slice(b"<a:avLst/>");
    } else {
        av_bytes.extend_from_slice(b"<a:avLst>");
        for gd in &gds {
            av_bytes.extend_from_slice(gd);
        }
        av_bytes.extend_from_slice(b"</a:avLst>");
    }

    // The geometry's own other children (ECMA gives `CT_PresetGeometry2D`
    // only `a:avLst`, so in practice there are none) stay where they are.
    let mut geom_content = Vec::with_capacity(av_bytes.len() + 32);
    let mut placed = false;
    for &child in sp_pr_children(tree, geom_node) {
        if Some(child) == av_lst {
            geom_content.extend_from_slice(&av_bytes);
            placed = true;
            continue;
        }
        geom_content.extend_from_slice(&raw_bytes(tree, child));
    }
    if !placed {
        geom_content.extend_from_slice(&av_bytes);
    }
    let new_geom = wrap_element(tree, geom_node, &geom_content);

    let mut out = Vec::with_capacity(new_geom.len() + 128);
    for &child in children {
        if child == geom_node {
            out.extend_from_slice(&new_geom);
        } else {
            out.extend_from_slice(&raw_bytes(tree, child));
        }
    }
    Some(wrap_element(tree, sp_pr_node, &out))
}

/// `p:cNvPr`'s own start tag, rebuilt around whichever identity
/// attributes this edit writes — the many-attribute counterpart of
/// [`build_start_tag_with_replaced_attr`], which handles exactly one.
///
/// Same table shape and same guard as [`build_body_pr_start_tag`]: the
/// table is built from the EDIT, so a `None` entry means "not this
/// edit's business" and must copy the document's own value through
/// rather than delete it. Setting a name must not erase an alt text.
fn build_cnvpr_identity_start_tag(
    tree: &RawTree,
    elem_node: usize,
    edit: &IdentityWrite,
) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        return Vec::new();
    };

    let escaped = |v: &Option<String>| v.as_deref().map(|s| escape_attr_value(s).into_bytes());
    let table: [(&[u8], Option<Vec<u8>>); 4] = [
        (b"name", escaped(&edit.name)),
        (b"descr", escaped(&edit.descr)),
        (b"title", escaped(&edit.title)),
        (
            b"hidden",
            (edit.hidden == Some(true)).then(|| b"1".to_vec()),
        ),
    ];
    // The one attribute this builder ever DELETES: showing a shape again
    // removes `@hidden` (see `IdentityWrite::hidden`).
    let drop_hidden = edit.hidden == Some(false);

    let mut seen = [false; 4];
    let mut out = Vec::with_capacity(96);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        if drop_hidden && attr.name.as_slice() == b"hidden" {
            continue;
        }
        match table.iter().position(|(n, _)| *n == attr.name.as_slice()) {
            Some(idx) if table[idx].1.is_some() => {
                seen[idx] = true;
                if let Some(value) = &table[idx].1 {
                    push_attr(&mut out, table[idx].0, value);
                }
            }
            _ => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    for (idx, (attr_name, value)) in table.iter().enumerate() {
        if !seen[idx] {
            if let Some(value) = value {
                push_attr(&mut out, attr_name, value);
            }
        }
    }
    out.push(b'>');
    out
}

/// One node's `p:cNvPr`, rebuilt around whichever identity attributes
/// `edit` writes, its children (a click action, an extension list)
/// carried verbatim.
///
/// The caller splices it in place of the original element, so everything
/// else in the node -- whatever KIND of node it is -- is reproduced
/// without being walked at all, which is both the cheapest and the most
/// obviously loss-free way to change a few attributes four levels down.
/// `p:blipFill` with its `a:srcRect` set to `crop` -- the one child
/// [`crate::edit::set_picture_crop_and_reserialize_recording`] writes.
///
/// `CT_BlipFillProperties` is `a:blip?, a:srcRect?, (a:tile | a:stretch)?`,
/// so a new `a:srcRect` goes straight after `a:blip` (or first, with no
/// blip); an existing one is replaced where it stands. All four sides
/// zero removes it. Each side is written only when it is not zero --
/// ECMA's default, and what PowerPoint writes. The prefix is the one the
/// element already uses, else `a:blip`'s, else `a`. Every other byte of
/// `p:blipFill`, its own start tag included, is copied as it was.
pub(crate) fn blip_fill_with_crop(
    tree: &RawTree,
    blip_fill: usize,
    crop: crate::tree::SrcRect,
) -> Vec<u8> {
    let span = tree.node(blip_fill).span;
    let whole = tree.bytes(span).to_vec();
    let RawKind::Element {
        children,
        empty_form,
        start_tag,
        ..
    } = &tree.node(blip_fill).kind
    else {
        return whole;
    };
    let named = |local: &[u8]| {
        children.iter().copied().find(|&c| {
            matches!(&tree.node(c).kind, RawKind::Element { name, .. }
                if name.rsplit(|&b| b == b':').next() == Some(local))
        })
    };
    let prefix_of = |node: usize| match &tree.node(node).kind {
        RawKind::Element { name, .. } => name
            .iter()
            .rposition(|&b| b == b':')
            .map(|i| name[..=i].to_vec())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let existing = named(b"srcRect");
    let blip = named(b"blip");
    let prefix = existing.or(blip).map_or_else(|| b"a:".to_vec(), prefix_of);

    let sides = [
        ("l", crop.l_pct1000),
        ("t", crop.t_pct1000),
        ("r", crop.r_pct1000),
        ("b", crop.b_pct1000),
    ];
    let mut element = Vec::new();
    if sides.iter().any(|(_, v)| *v != 0) {
        element.push(b'<');
        element.extend_from_slice(&prefix);
        element.extend_from_slice(b"srcRect");
        for (name, v) in sides.iter().filter(|(_, v)| *v != 0) {
            element.extend_from_slice(format!(" {name}=\"{v}\"").as_bytes());
        }
        element.extend_from_slice(b"/>");
    }

    let base = span.start;
    let (at, end) = if let Some(old) = existing {
        let s = tree.node(old).span;
        (s.start - base, s.end - base)
    } else if element.is_empty() {
        return whole;
    } else if let Some(b) = blip {
        let e = tree.node(b).span.end - base;
        (e, e)
    } else if !*empty_form {
        let e = start_tag.end - base;
        (e, e)
    } else {
        // `<p:blipFill/>`: open it up round the one child.
        let name = match &tree.node(blip_fill).kind {
            RawKind::Element { name, .. } => name.clone(),
            _ => return whole,
        };
        let tag = tree.bytes(*start_tag);
        let open = tag
            .strip_suffix(b"/>")
            .map(<[u8]>::trim_ascii_end)
            .unwrap_or(tag);
        let mut out = open.to_vec();
        out.push(b'>');
        out.extend_from_slice(&element);
        out.extend_from_slice(b"</");
        out.extend_from_slice(&name);
        out.push(b'>');
        return out;
    };
    let mut out = Vec::with_capacity(whole.len() + element.len());
    out.extend_from_slice(&whole[..at]);
    out.extend_from_slice(&element);
    out.extend_from_slice(&whole[end..]);
    out
}

pub(crate) fn cnvpr_with_identity(
    tree: &RawTree,
    cnvpr_node: usize,
    edit: &IdentityWrite,
) -> Vec<u8> {
    let start_tag = build_cnvpr_identity_start_tag(tree, cnvpr_node, edit);
    let content = original_run_props_content(tree, cnvpr_node);
    wrap_run_props(tree, cnvpr_node, &start_tag, &content)
}

// -------------------------------------------------------- shape-line splice

/// Rebuild `a:ln`'s own START-TAG bytes around a mutated `@w` — the `a:ln`
/// counterpart of [`build_xfrm_start_tag`] (`rot`/`flipH`/`flipV`),
/// narrowed to `a:ln`'s own one write-relevant attribute
/// ([`crate::edit::ShapeLineEdit::width_emu`]); `@cap`/`@cmpd`/`@algn`
/// (this primitive's remaining, out-of-v1-scope `CT_LineProperties`
/// attributes) pass through unchanged, in their original position, from
/// the source element's own original attrs — same "double-quoted, not
/// necessarily the source's own quoting" honest limitation
/// [`build_run_props_start_tag`]'s own doc comment already states. Always
/// produces a tag ending in a bare `>` (never self-closing `/>`) — same
/// contract as [`build_run_props_start_tag`]/[`build_xfrm_start_tag`],
/// for the same reason (this function is only ever reached by [`emit_ln`]
/// when `content` is not provably empty — see that function's own call
/// site).
fn build_ln_start_tag(tree: &RawTree, elem_node: usize, write: &LnWrite) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (same defensive posture as `wrap_element`'s own
        // branch), but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };

    // The same table shape [`build_body_pr_start_tag`] uses, and with the
    // same guard, for the same reason: this table is built from the EDIT,
    // not from a fully-lifted struct, so a `None` entry means "not this
    // edit's business" rather than "absent from the document". Matching
    // on position alone would mark such an attribute seen and write
    // nothing -- a cap edit would silently delete the width it was not
    // asked about.
    let table: [(&[u8], Option<Vec<u8>>); 2] = [
        (b"w", write.w_emu.map(|v| v.to_string().into_bytes())),
        (
            b"cap",
            write.cap.map(|v| line_cap_str(v).as_bytes().to_vec()),
        ),
    ];

    let mut seen = [false; 2];
    let mut out = Vec::with_capacity(48);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match table.iter().position(|(n, _)| *n == attr.name.as_slice()) {
            Some(idx) if table[idx].1.is_some() => {
                seen[idx] = true;
                if let Some(value) = &table[idx].1 {
                    push_attr(&mut out, table[idx].0, value);
                }
            }
            _ => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    for (idx, (attr_name, value)) in table.iter().enumerate() {
        if !seen[idx] {
            if let Some(value) = value {
                push_attr(&mut out, attr_name, value);
            }
        }
    }
    out.push(b'>');
    out
}

/// `a:ln`'s content, rebuilt in ECMA's own sequence.
///
/// **Why this slot rebuilds where every other one merges.** The
/// ordinal-anchored merge [`emit_children`] performs cannot REPLACE a
/// bag entry -- every entry it is handed is emitted -- and `a:prstDash`,
/// the join choice and the two line ends all live in
/// [`LnProps::unknown`] (they are not lifted; see that struct's own doc
/// comment). Writing one therefore means removing what was there, which
/// the merge has no vocabulary for.
///
/// Rebuilding is safe HERE and would not be elsewhere, which is the
/// point worth stating rather than assuming: `CT_LineProperties`' content
/// model is short, closed and a fixed `xsd:sequence` -- the fill choice,
/// the dash choice, the join choice, `a:headEnd`, `a:tailEnd`,
/// `a:extLst`, in that order and no other. So "recognize each child by
/// its own name, substitute the ones this edit writes, re-emit in schema
/// order" cannot lose a child and cannot invent an order the schema
/// forbids. Against an open-ended content model it could do both, which
/// is why `p:spPr` one level up still goes the long way round.
///
/// Anything unrecognized (an `a:extLst`, or a child a future ECMA
/// revision adds) is replayed verbatim after the five known slots, in
/// its own recorded order.
fn rebuild_ln_content(
    tree: &RawTree,
    ln: &LnProps,
    write: &LnWrite,
    fill_edit: LnFillEdit,
) -> Vec<u8> {
    let mut dash: Option<Vec<u8>> = None;
    let mut join: Option<Vec<u8>> = None;
    let mut head: Option<Vec<u8>> = None;
    let mut tail: Option<Vec<u8>> = None;
    let mut rest: Vec<&[u8]> = Vec::new();
    for entry in ln.unknown.entries() {
        match element_local_name(&entry.bytes) {
            // `a:custDash` shares the dash CHOICE slot with
            // `a:prstDash`, so writing a preset replaces a custom one
            // -- which is what a caller asking for a named dash means,
            // and what leaving both in place would make schema-invalid.
            Some(b"prstDash" | b"custDash") => dash = Some(entry.bytes.clone()),
            Some(b"round" | b"bevel" | b"miter") => join = Some(entry.bytes.clone()),
            Some(b"headEnd") => head = Some(entry.bytes.clone()),
            Some(b"tailEnd") => tail = Some(entry.bytes.clone()),
            _ => rest.push(&entry.bytes),
        }
    }

    if let Some(kind) = write.dash {
        dash = Some(render_prst_dash_xml(kind));
    }
    if let Some(kind) = write.join {
        join = Some(render_line_join_xml(kind));
    }
    if let Some(end) = write.head_end {
        head = Some(render_line_end_xml("a:headEnd", end));
    }
    if let Some(end) = write.tail_end {
        tail = Some(render_line_end_xml("a:tailEnd", end));
    }

    let original_fill = || ln.fill.as_ref().map(|f| raw_bytes(tree, f.at.node));
    let fill = match fill_edit {
        LnFillEdit::Inserted | LnFillEdit::Replaced { .. } => match write.rgb_hex {
            Some(hex) => Some(render_solid_fill_bytes(hex)),
            // A mismatched `(fill_edit, write)` pair -- a caller-invariant
            // violation. Keeping whatever was there degrades (REL-REQ-5)
            // rather than silently dropping the line's colour, which is
            // the worse of the two failures.
            None => original_fill(),
        },
        LnFillEdit::Untouched => original_fill(),
    };

    let mut out = Vec::with_capacity(96);
    for part in [fill, dash, join, head, tail].into_iter().flatten() {
        out.extend_from_slice(&part);
    }
    for bytes in rest {
        out.extend_from_slice(bytes);
    }
    out
}

/// An already-existing `a:ln` ([`crate::lift::scan_sp_pr_fill_and_ln`]'s
/// own second return value is `Some`, per [`emit_sp_pr_ln`]'s own call
/// site) — mirrors [`emit_run_props`]'s own shape one
/// level down: content (the nested fill child, [`LnFillEdit`]'s own three
/// cases) and the start tag (around `@w`, only rebuilt when `w_touched`)
/// are each independently rebuilt-or-reused-verbatim.
///
/// [`LnFillEdit::Untouched`]: reuses `a:ln`'s own original CONTENT bytes
/// verbatim via [`original_run_props_content`] — despite its name, that
/// function's own logic is generic over any already-existing element (its
/// own doc comment already states this; [`emit_xfrm`] reuses it the same
/// way) — a width-only edit never needs to touch `a:ln`'s own fill child
/// or any of its other unmodeled children (dash/join/headEnd/tailEnd/
/// extLst) at all.
///
/// [`LnFillEdit::Inserted`]/[`LnFillEdit::Replaced`]: `write.rgb_hex` is
/// required — `None` here means this was called against a mismatched
/// `(fill_edit, write)` pair, a caller-invariant violation, degraded
/// rather than panicked (REL-REQ-5), the same posture [`emit_run_props`]'s
/// own `ColorEdit` branch already takes for `props.color`. The freshly
/// rendered `a:solidFill` is merged against `a:ln`'s own bag exactly the
/// same [`merged_content`] shape [`emit_sp_pr_fill`]'s own `Replaced`
/// branch uses one level up — safe here unconditionally (both
/// `Inserted`/`Replaced`), unlike `p:spPr`'s own fill slot, because
/// `a:ln`'s own fill choice has no "content that can legitimately precede
/// it" the way `p:spPr`'s fill slot has geometry: `EG_LineFillProperties`
/// is always `a:ln`'s own FIRST content, so a fresh insert is exactly the
/// same "prepend, then replay everything else verbatim" shape
/// [`emit_sp_pr`]'s own doc comment establishes for `a:xfrm` — no
/// `emit_sp_pr_fill`-style before/after split is needed at this level.
fn emit_ln(
    tree: &RawTree,
    ln: &LnProps,
    write: LnWrite,
    w_touched: bool,
    fill_edit: LnFillEdit,
) -> Option<Vec<u8>> {
    // Any edit that writes a CHILD rebuilds; an attribute-only one
    // (`@w`, `@cap`) still reuses `a:ln`'s content byte for byte.
    //
    // **The fill edit goes through the rebuild too, and that is a FIX,
    // not symmetry for its own sake.** This function used to splice a
    // fresh `a:solidFill` in through `merged_content` with no ordinal,
    // on the stated reasoning that `EG_LineFillProperties` is always
    // `a:ln`'s first content so an un-ordinalled typed child would
    // naturally lead. That is not what the merge does. With no typed
    // child to anchor against, every bag entry projects to `AtStart` or
    // past the end, and `emit_children` flushes the start group BEFORE
    // the typed items -- so setting a colour on an `a:ln` that already
    // had, say, an `a:prstDash` produced
    // `<a:ln><a:prstDash/><a:solidFill/></a:ln>`: the fill after the
    // dash, which `CT_LineProperties`' sequence forbids and PowerPoint
    // refuses to open. Nothing had ever written a dash before this
    // batch, so no existing deck could reach it; the moment one op
    // could, `line_style_lands_in_schema_order` caught it.
    let content = if write.touches_children() || !matches!(fill_edit, LnFillEdit::Untouched) {
        rebuild_ln_content(tree, ln, &write, fill_edit)
    } else {
        original_run_props_content(tree, ln.at.node)
    };
    if w_touched || write.cap.is_some() {
        let start_tag = build_ln_start_tag(tree, ln.at.node, &write);
        Some(wrap_run_props(tree, ln.at.node, &start_tag, &content))
    } else {
        Some(wrap_element(tree, ln.at.node, &content))
    }
}

/// A brand-new `a:ln`, synthesized from scratch
/// ([`crate::lift::scan_sp_pr_fill_and_ln`]'s own second return value is
/// `None`, per [`emit_sp_pr_ln`]'s own call site) — [`emit_sp_pr_ln`]'s
/// own fresh-insert counterpart of [`emit_ln`]'s "already existed"
/// rebuild, reached only after that function's own caller has already
/// replayed every one of `p:spPr`'s OTHER children verbatim, in their own
/// original relative position (see [`emit_sp_pr_ln`]'s own doc comment for
/// why appending at the very end is exact).
///
/// `w`, when [`w_touched`](LnFillEdit), is written explicitly (`@w="..."`);
/// a caller inserting a fresh `a:ln` with `width_emu: None` (only setting
/// `rgb_hex`) omits `@w` entirely — ECMA's own default line width applies,
/// not a fabricated one — the same "omit at the format's own default,
/// don't fabricate a value the caller never asked for" posture
/// [`emit_xfrm`]'s own fresh-insert branch already takes for an untouched
/// `rot`/`flipH`/`flipV`.
///
/// [`LnFillEdit::Untouched`] here means something genuinely different from
/// [`emit_ln`]'s own same-named case: there is no ORIGINAL content to
/// reuse (`a:ln` never existed), so a caller who only set `width_emu`
/// against an absent `a:ln` gets a bare `<a:ln w="..."/>` with no fill
/// child at all — not an error, and not a fabricated color the caller
/// never asked for.
fn emit_fresh_ln(write: LnWrite, w_touched: bool, fill_edit: LnFillEdit) -> Option<Vec<u8>> {
    let mut content: Vec<u8> = match fill_edit {
        LnFillEdit::Untouched => Vec::new(),
        LnFillEdit::Inserted => render_solid_fill_bytes(write.rgb_hex?),
        // Replaced only makes sense against an EXISTING a:ln's own fill
        // child -- unreachable against a freshly-synthesized one (no prior
        // ordinal could ever have been captured), a caller-invariant
        // violation, degraded rather than panicked (REL-REQ-5).
        LnFillEdit::Replaced { .. } => return None,
    };
    // ECMA's own sequence, same order `rebuild_ln_content` imposes on an
    // existing `a:ln` -- here there is nothing to classify, so the four
    // slots simply append after the fill.
    if let Some(kind) = write.dash {
        content.extend_from_slice(&render_prst_dash_xml(kind));
    }
    if let Some(kind) = write.join {
        content.extend_from_slice(&render_line_join_xml(kind));
    }
    if let Some(end) = write.head_end {
        content.extend_from_slice(&render_line_end_xml("a:headEnd", end));
    }
    if let Some(end) = write.tail_end {
        content.extend_from_slice(&render_line_end_xml("a:tailEnd", end));
    }
    let mut out = Vec::with_capacity(content.len() + 32);
    out.extend_from_slice(b"<a:ln");
    if w_touched {
        push_attr(&mut out, b"w", write.w_emu?.to_string().as_bytes());
    }
    if let Some(cap) = write.cap {
        push_attr(&mut out, b"cap", line_cap_str(cap).as_bytes());
    }
    if content.is_empty() {
        out.extend_from_slice(b"/>");
    } else {
        out.push(b'>');
        out.extend_from_slice(&content);
        out.extend_from_slice(b"</a:ln>");
    }
    Some(out)
}

/// `p:spPr`'s own `a:ln` child ([`EditKind::ShapeLine`]) — the line-level
/// counterpart of [`emit_sp_pr`]'s own `a:xfrm` splice and
/// [`emit_sp_pr_fill`]'s own fill splice, the THIRD and last
/// `CT_ShapeProperties` slot this crate's write primitives reach (ECMA's
/// own sequence: `xfrm?, geometry?, fill?, ln?, effects?, …` — `a:ln` is
/// this crate's own last typed `p:spPr` slot, though not ECMA's own last
/// possible child; see this function's own doc comment below for what
/// that means for a fresh insert). **Bypasses `p:spPr`'s own typed/bag
/// partition entirely**, walking [`sp_pr_children`] directly, for the
/// identical reason [`emit_sp_pr_fill`]'s own doc comment gives in full —
/// this function's own short version: typing `a:ln` permanently on
/// [`SpPr`] would silently blind `xenon_core::theme`'s own already-shipped
/// direct-stroke-color/-width/-style resolvers, which scan
/// [`SpPr::unknown`] for it independently of this crate's write
/// primitives.
///
/// [`crate::lift::scan_sp_pr_fill_and_ln`]'s own second return value says
/// whether `a:ln` already exists (and, if so, its own current `w_emu`/
/// nested-fill state, needed to build [`LnFillEdit`] correctly — see the
/// call site in [`emit_shape`]) — [`emit_ln`] rebuilds it in place
/// unchanged; [`emit_fresh_ln`] synthesizes a brand-new one when it does
/// not. Either way, the resulting bytes replace `a:ln`'s own original span
/// (already-existing case) or are appended once, verbatim, at the very
/// end of `p:spPr`'s own children (fresh-insert case) — every other
/// child, [`sp_pr_children`]'s own full raw list, is otherwise reproduced
/// exactly in its own original relative position, precisely mirroring
/// [`emit_sp_pr_fill`]'s own walk one slot over.
///
/// **Known limitation, stated honestly (the same class of gap
/// [`emit_sp_pr_fill`]'s own doc comment already flags):** ECMA's own
/// sequence does not end at `a:ln` — `EG_EffectProperties`/`a:scene3d`/
/// `a:sp3d`/`a:extLst` schema-follow it. When `a:ln` is being freshly
/// inserted and any such unmodeled content is ALSO already present on
/// `p:spPr`, appending the fresh `a:ln` at the very end places it AFTER
/// that content instead of before — schema-backwards. Out of scope to
/// close in this slice for the identical reason
/// [`emit_sp_pr_fill`]'s own doc comment already gives; every test this
/// function ships avoids exercising that specific combination.
fn emit_sp_pr_ln(
    tree: &RawTree,
    sp_pr_node: usize,
    write: LnWrite,
    w_touched: bool,
) -> Option<Vec<u8>> {
    let (_, existing_ln) = crate::lift::scan_sp_pr_fill_and_ln(tree, sp_pr_node);
    let ln_bytes = match &existing_ln {
        Some(ln) => {
            let fill_edit = match write.rgb_hex {
                None => LnFillEdit::Untouched,
                Some(_) => match &ln.fill {
                    None => LnFillEdit::Inserted,
                    Some(f) => LnFillEdit::Replaced {
                        ordinal: f.at.ordinal,
                    },
                },
            };
            emit_ln(tree, ln, write, w_touched, fill_edit)?
        }
        None => {
            let fill_edit = if write.rgb_hex.is_some() {
                LnFillEdit::Inserted
            } else {
                LnFillEdit::Untouched
            };
            emit_fresh_ln(write, w_touched, fill_edit)?
        }
    };

    let replace_node = existing_ln.as_ref().map(|l| l.at.node);
    let mut out = Vec::with_capacity(ln_bytes.len() + 128);
    let mut placed = false;
    for &child in sp_pr_children(tree, sp_pr_node) {
        if Some(child) == replace_node {
            out.extend_from_slice(&ln_bytes);
            placed = true;
            continue;
        }
        out.extend_from_slice(&raw_bytes(tree, child));
    }
    if !placed {
        out.extend_from_slice(&ln_bytes);
    }
    Some(wrap_element(tree, sp_pr_node, &out))
}

// ------------------------------------------------------ shape-shadow splice

/// `<a:outerShdw blurRad="…" dist="…" dir="…"><a:srgbClr val="…"><a:alpha
/// val="…"/></a:srgbClr></a:outerShdw>` — ECMA-376 `CT_OuterShadowEffect`'s
/// own attribute order (`blurRad`, `dist`, `dir`), one `EG_ColorChoice`
/// child (always `a:srgbClr` here — this primitive's only writable color
/// choice, the same "one flat color, no theme/scheme/system choice" scope
/// [`render_solid_fill_bytes`]'s own doc comment already states one schema
/// level over) wrapping an unconditional `a:alpha` — see
/// [`ShadowWrite::alpha_pct1000`]'s own doc comment for why this is never
/// omitted the way [`render_fill_bytes`]'s sibling fields sometimes are:
/// `alpha_pct1000` is a required field on
/// [`crate::edit::ShapeShadowEdit`], not an independently optional one, so
/// there is no "caller never asked for this" case to distinguish from "the
/// caller asked for the ECMA default" — every call writes the child.
fn render_outer_shdw_bytes(write: ShadowWrite) -> Vec<u8> {
    let mut out = Vec::with_capacity(112);
    out.extend_from_slice(b"<a:outerShdw");
    push_attr(&mut out, b"blurRad", write.blur_emu.to_string().as_bytes());
    push_attr(&mut out, b"dist", write.dist_emu.to_string().as_bytes());
    push_attr(
        &mut out,
        b"dir",
        write.direction_60kdeg.to_string().as_bytes(),
    );
    out.push(b'>');
    out.extend_from_slice(br#"<a:srgbClr val=""#);
    out.extend_from_slice(&write.rgb_hex);
    out.extend_from_slice(br#""><a:alpha val=""#);
    out.extend_from_slice(write.alpha_pct1000.to_string().as_bytes());
    out.extend_from_slice(br#""/></a:srgbClr></a:outerShdw>"#);
    out
}

/// `<a:effectLst>` wrapping [`render_outer_shdw_bytes`], or nothing at all
/// — [`crate::edit::set_shape_shadow_and_reserialize`]'s own `Option`
/// dichotomy ([`crate::edit::ShapeShadowEdit`]'s own doc comment: `None`
/// means the `EG_EffectProperties` slot's own ABSENCE, not a written
/// value) realized as bytes: `None` in, empty `Vec` out. [`emit_sp_pr_effect`]
/// relies on this emptiness directly — splicing zero bytes at a "replace"
/// position deletes that child from the output, and splicing zero bytes at
/// an "insert" position is a true no-op, so one splice walk handles every
/// one of "replace with a shadow", "remove an existing one", "insert a
/// fresh one", and "nothing to do" without a separate branch per case (see
/// that function's own doc comment).
/// `CT_EffectList`'s own `xsd:sequence`, which is what decides where a
/// freshly-written effect goes among the ones already there.
const EFFECT_ORDER: &[&[u8]] = &[
    b"blur",
    b"fillOverlay",
    b"glow",
    b"innerShdw",
    b"outerShdw",
    b"prstShdw",
    b"reflection",
    b"softEdge",
];

/// Where one effect element sits in [`EFFECT_ORDER`]; anything
/// unrecognized sorts after all of them, which is where `a:extLst`-ish
/// future content belongs anyway.
fn effect_rank(local: Option<&[u8]>) -> usize {
    local
        .and_then(|name| EFFECT_ORDER.iter().position(|e| *e == name))
        .unwrap_or(EFFECT_ORDER.len())
}

/// `<a:softEdge rad="…"/>`.
fn render_soft_edge_bytes(radius_emu: i64) -> Vec<u8> {
    format!(r#"<a:softEdge rad="{radius_emu}"/>"#).into_bytes()
}

/// `a:effectLst`'s own content, rebuilt around whichever slots this
/// edit writes.
///
/// **This used to be shadow-only, and that was a quiet data loss.** The
/// previous version rendered the whole element from one `ShadowWrite`,
/// so setting a shadow on a shape that already carried an `a:softEdge`,
/// an `a:glow` or a `a:reflection` DELETED it. No op could write those,
/// so nothing in this engine could reach the bug -- but authored decks
/// carry them all the time, and `set_shape_shadow` on such a shape threw
/// them away. (The loss detector did report it, which is the system
/// working; the edit was still wrong.) Now every effect this edit does
/// not name is carried across verbatim.
///
/// Existing children keep their document ORDER rather than being
/// re-sorted: a conformant document already has them in sequence, and
/// re-emitting a non-conformant one in a different order would be a
/// change this op was not asked to make and the loss contract would
/// rightly flag. A freshly-written effect, having no position of its
/// own, lands at its [`EFFECT_ORDER`] rank among the others.
///
/// Empty output means "no `a:effectLst` at all" -- clearing the last
/// effect removes the element rather than leaving `<a:effectLst/>`,
/// which is what the shadow primitive's own `None` has always done.
fn render_effect_lst_bytes(
    tree: &RawTree,
    existing: Option<usize>,
    shadow: ShadowEdit,
    soft_edge: SoftEdgeEdit,
) -> Vec<u8> {
    // (rank, bytes) in the order they will be emitted.
    let mut kept: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut saw_shadow = false;
    let mut saw_soft_edge = false;

    if let Some(effect_lst) = existing {
        for &child in sp_pr_children(tree, effect_lst) {
            let local = node_local_name(tree, child);
            let rank = effect_rank(local);
            match local {
                Some(b"outerShdw") => {
                    saw_shadow = true;
                    match shadow {
                        ShadowEdit::Untouched => kept.push((rank, raw_bytes(tree, child))),
                        ShadowEdit::Clear => {}
                        ShadowEdit::Set(w) => kept.push((rank, render_outer_shdw_bytes(w))),
                    }
                }
                Some(b"softEdge") => {
                    saw_soft_edge = true;
                    match soft_edge {
                        SoftEdgeEdit::Untouched => kept.push((rank, raw_bytes(tree, child))),
                        SoftEdgeEdit::Clear => {}
                        SoftEdgeEdit::Set { radius_emu } => {
                            kept.push((rank, render_soft_edge_bytes(radius_emu)));
                        }
                    }
                }
                _ => kept.push((rank, raw_bytes(tree, child))),
            }
        }
    }

    // Anything this edit SETS that was not already there goes in at its
    // own rank, before the first sibling that schema-follows it.
    let mut insert = |rank: usize, bytes: Vec<u8>| {
        let at = kept
            .iter()
            .position(|(r, _)| *r > rank)
            .unwrap_or(kept.len());
        kept.insert(at, (rank, bytes));
    };
    if let ShadowEdit::Set(w) = shadow {
        if !saw_shadow {
            insert(effect_rank(Some(b"outerShdw")), render_outer_shdw_bytes(w));
        }
    }
    if let SoftEdgeEdit::Set { radius_emu } = soft_edge {
        if !saw_soft_edge {
            insert(
                effect_rank(Some(b"softEdge")),
                render_soft_edge_bytes(radius_emu),
            );
        }
    }

    if kept.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(b"<a:effectLst>");
    for (_, bytes) in &kept {
        out.extend_from_slice(bytes);
    }
    out.extend_from_slice(b"</a:effectLst>");
    out
}

/// `p:spPr`'s own `EG_EffectProperties` slot ([`EditKind::ShapeShadow`]) —
/// the effect-level counterpart of [`emit_sp_pr_fill`]/[`emit_sp_pr_ln`]'s
/// own splices, the schema slot immediately after `a:ln` (ECMA's own fixed
/// sequence, [`emit_sp_pr_fill`]'s own doc comment: `xfrm?, geometry?,
/// fill?, ln?, EG_EffectProperties?, …`). **Bypasses `p:spPr`'s own
/// typed/bag partition entirely**, walking [`sp_pr_children`] directly, the
/// identical reason [`emit_sp_pr_fill`]/[`emit_sp_pr_ln`]'s own doc
/// comments each give in full: typing `a:effectLst` permanently on
/// [`crate::tree::SpPr`] would remove it from [`crate::tree::SpPr::unknown`]
/// for every part this crate ever lifts, not just the ones this primitive
/// touches.
///
/// [`crate::lift::scan_sp_pr_effect`] locates the existing `a:effectLst`
/// (if any) among `sp_pr_node`'s own raw children; this function substitutes
/// [`render_effect_lst_bytes`]'s own output for that one child's original
/// span when found, or splices it in immediately after `a:ln`'s own child —
/// or, when `a:ln` itself is absent, immediately after the fill choice's own
/// child (both located via the same [`crate::lift::scan_sp_pr_fill_and_ln`]
/// scan [`emit_sp_pr_fill`] already uses one slot over) — when not found.
/// `write: None` against an absent `a:effectLst` degrades to splicing in
/// zero bytes at that same computed position: a true byte-for-byte no-op,
/// not a special case ([`render_effect_lst_bytes`]'s own doc comment).
///
/// **Known limitation, stated honestly (the same class of gap
/// [`emit_sp_pr_fill`]/[`emit_sp_pr_ln`]'s own doc comments already flag one
/// slot each up the sequence):** when a fresh `a:effectLst` is being
/// inserted, `a:ln` AND the fill choice are BOTH absent, and `p:spPr`
/// nonetheless carries unmodeled trailing content that schema-follows
/// `EG_EffectProperties` (`a:scene3d`/`a:sp3d`/`a:extLst`), this function
/// has no marker to splice ahead of and falls back to appending at the very
/// end of `p:spPr`'s own children — schema-backwards exactly when that
/// specific trailing content exists. Out of scope to close in this slice
/// for the identical reason already given one level up; every test this
/// function ships avoids exercising that specific combination.
///
/// A pre-existing `a:effectDag` in this same slot is never reached here at
/// all — [`crate::edit::set_shape_shadow_and_reserialize`] rejects that
/// case with [`crate::edit::EditError::UnsupportedExistingEffect`] before
/// ever calling [`emit_edited_part`], for both `Some`/`None` requests alike
/// (that function's own doc comment). This function stays total rather than
/// re-deriving that guard (REL-REQ-5): were it somehow reached anyway
/// (a caller-invariant violation, never expected in practice), an
/// `a:effectDag` child is simply replayed verbatim like any other untouched
/// sibling — [`crate::lift::scan_sp_pr_effect`]'s own second return value is
/// deliberately not even threaded into this function's own signature, since
/// nothing here needs to branch on it.
fn emit_sp_pr_effect(
    tree: &RawTree,
    sp_pr_node: usize,
    shadow: ShadowEdit,
    soft_edge: SoftEdgeEdit,
) -> Option<Vec<u8>> {
    let (existing_effect_lst, _existing_effect_dag) =
        crate::lift::scan_sp_pr_effect(tree, sp_pr_node);
    let replace_node = existing_effect_lst.map(|e| e.node);
    let new_bytes = render_effect_lst_bytes(tree, replace_node, shadow, soft_edge);

    let (existing_fill, existing_ln) = crate::lift::scan_sp_pr_fill_and_ln(tree, sp_pr_node);
    let insert_after_node = existing_ln
        .as_ref()
        .map(|l| l.at.node)
        .or_else(|| existing_fill.as_ref().map(|f| f.at.node));

    let mut out = Vec::with_capacity(new_bytes.len() + 128);
    let mut placed = false;
    for &child in sp_pr_children(tree, sp_pr_node) {
        if Some(child) == replace_node {
            out.extend_from_slice(&new_bytes);
            placed = true;
            continue;
        }
        out.extend_from_slice(&raw_bytes(tree, child));
        if !placed && replace_node.is_none() && Some(child) == insert_after_node {
            out.extend_from_slice(&new_bytes);
            placed = true;
        }
    }
    if !placed {
        out.extend_from_slice(&new_bytes);
    }
    Some(wrap_element(tree, sp_pr_node, &out))
}

/// `p:spPr` verbatim (if present) plus `p:txBody` recursed via
/// [`emit_txbody`] — the one subtree shape BOTH [`EditKind::RunStyle`] and
/// [`EditKind::RunText`] take (this module's own doc comment: `RunText`
/// shares `RunStyle`'s exact subtree choice), factored out once so
/// [`emit_shape`]'s own two run-level match arms don't duplicate this
/// four-line body a second time — only the [`RunEdit`] each arm builds to
/// pass down differs.
fn emit_shape_run_edit(
    tree: &RawTree,
    shape: &Shape,
    paragraph_index: u32,
    run_index: u32,
    run_edit: RunEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody(tree, body, paragraph_index, run_index, run_edit)?;
    items.push(RawTypedChild {
        ordinal: Some(body.at.ordinal),
        bytes: body_bytes,
    });
    Some(wrap_element(
        tree,
        shape.at.node,
        &merged_content(&items, &shape.unknown),
    ))
}

/// `p:sp` / `p:cxnSp` (both [`ShapeNode`] variants wrap [`crate::tree::Shape`]):
/// exactly one of `p:spPr`/`p:txBody` recursed and the other verbatim, per
/// `edit_kind` — both [`EditKind::RunStyle`] and [`EditKind::RunText`]
/// recurse into `p:txBody` (via [`emit_shape_run_edit`]/[`emit_txbody`])
/// and copy `p:spPr` verbatim, unchanged in shape from every version of
/// this module before this slice; only [`EditKind::ShapeTransform`]
/// recurses into `p:spPr` (via [`emit_sp_pr`]) and copies `p:txBody`
/// verbatim instead — no two of this module's three edit kinds ever both
/// recurse in the same call (see [`EditKind`]'s own doc comment). `None`
/// when `node` is not a `Shape`/`Connector` variant at all (a `p:pic`/
/// `p:grpSp`/`p:graphicFrame` has no `p:txBody`, so no run identity can
/// resolve inside one, and this module's own scope excludes all three from
/// the shape-transform path too — see this module's own doc comment) or,
/// for a `RunStyle`/`RunText` edit, has no `p:txBody`.
fn emit_shape(tree: &RawTree, node: &ShapeNode, edit_kind: &EditKind) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        // A picture as the edit target: a transform, and nothing else.
        // Every other `EditKind` addresses text or a fill or line slot a
        // `p:pic` does not carry in the form these edits write, and
        // returning `None` keeps such an edit a hard failure rather than
        // a successful-looking no-op. The rebuild itself is the one
        // ungrouping already uses for a picture child
        // ([`emit_group_child_with_rewritten_xfrm`]): `p:spPr` re-emitted
        // round the new `a:xfrm`, everything else of the `p:pic` --
        // `p:nvPicPr`, `p:blipFill` and its relationship id -- verbatim.
        ShapeNode::Picture(_) => {
            let EditKind::ShapeTransform { xfrm_edit } = edit_kind else {
                return None;
            };
            return emit_group_child_with_rewritten_xfrm(tree, node, *xfrm_edit);
        }
        // A graphic frame (a table, a chart, a diagram) likewise takes a
        // transform and nothing else: its `p:xfrm` is rebuilt, the rest of
        // it -- the whole `a:graphic`, the table or the chart reference --
        // passes through verbatim.
        ShapeNode::GraphicFrame(_) => {
            let EditKind::ShapeTransform { xfrm_edit } = edit_kind else {
                return None;
            };
            return emit_group_child_with_rewritten_xfrm(tree, node, *xfrm_edit);
        }
        ShapeNode::Group(_) => return None,
    };
    match edit_kind {
        EditKind::RunStyle {
            paragraph_index,
            run_index,
            color_edit,
            hlink_edit,
            highlight_edit,
            latin_edit,
        } => emit_shape_run_edit(
            tree,
            shape,
            *paragraph_index,
            *run_index,
            RunEdit::Style {
                color_edit: *color_edit,
                hlink_edit: *hlink_edit,
                highlight_edit: *highlight_edit,
                latin_edit: *latin_edit,
            },
        ),
        EditKind::RunText {
            paragraph_index,
            run_index,
            text_edit,
        } => emit_shape_run_edit(
            tree,
            shape,
            *paragraph_index,
            *run_index,
            RunEdit::Text {
                text_edit: *text_edit,
            },
        ),
        EditKind::ShapeTransform { xfrm_edit } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr(tree, sp_pr, *xfrm_edit)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        EditKind::BodyProps { edit } => {
            // `a:bodyPr` is `p:txBody`'s own first child, so this rebuilds
            // the text body around a freshly-emitted one and leaves every
            // paragraph exactly as authored -- this edit never touches
            // what the text says, only how it sits.
            let body = shape.body.as_ref()?;
            let body_pr = body.body_pr.as_ref()?;
            let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
            items.push(RawTypedChild {
                ordinal: Some(body_pr.at.ordinal),
                bytes: emit_body_pr(tree, body_pr, edit),
            });
            for para in &body.paragraphs {
                items.push(raw_typed(tree, para.at));
            }
            let body_bytes =
                wrap_element(tree, body.at.node, &merged_content(&items, &body.unknown));

            let mut shape_items = Vec::with_capacity(2);
            if let Some(sp_pr) = &shape.sp_pr {
                shape_items.push(raw_typed(tree, sp_pr.at));
            }
            shape_items.push(RawTypedChild {
                ordinal: Some(body.at.ordinal),
                bytes: body_bytes,
            });
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&shape_items, &shape.unknown),
            ))
        }
        EditKind::ShapeFill { write } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr_fill(tree, sp_pr.at.node, write.clone())?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        EditKind::ShapeAdjust { edit } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr_adjust(tree, sp_pr.at.node, edit)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        // Not a typed/bag merge at all -- see `emit_shape_identity`.
        EditKind::ShapeGeometry { preset } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr_geometry(tree, sp_pr.at.node, preset)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        EditKind::ShapeLine { write, w_touched } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr_ln(tree, sp_pr.at.node, *write, *w_touched)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        EditKind::ShapeEffects { shadow, soft_edge } => {
            let sp_pr = shape.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr_effect(tree, sp_pr.at.node, *shadow, *soft_edge)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &shape.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
        EditKind::ParagraphProps {
            paragraph_index,
            edit,
        } => {
            let mut items = Vec::with_capacity(2);
            if let Some(sp_pr) = &shape.sp_pr {
                items.push(raw_typed(tree, sp_pr.at));
            }
            let body = shape.body.as_ref()?;
            let body_bytes = emit_txbody_paragraph_align(tree, body, *paragraph_index, edit)?;
            items.push(RawTypedChild {
                ordinal: Some(body.at.ordinal),
                bytes: body_bytes,
            });
            Some(wrap_element(
                tree,
                shape.at.node,
                &merged_content(&items, &shape.unknown),
            ))
        }
    }
}

/// Whether `node` itself IS the shape identified by `shape_id`, OR (for a
/// [`ShapeNode::Group`]) CONTAINS it somewhere in its own subtree, at any
/// depth — the read-only containment predicate both [`emit_sp_tree`] (to
/// decide whether to recurse into a top-level `Group` instead of failing
/// outright) and [`emit_group`] (to decide, among one group's own
/// children, which ONE to recurse into vs. raw-copy verbatim) both need.
/// Every [`ShapeNode`] variant carries a derived id ([`ShapeNode::id`]),
/// so the identity check alone covers `Shape`/`Connector`/`Picture`/
/// `GraphicFrame`/`Group` all matching directly; only `Group` additionally
/// recurses. Id-comparison only, as its own name says — this never
/// inspects or mutates anything about whether a match is actually
/// splice-able (that is [`emit_shape`]/[`emit_group`]'s own concern, via
/// their own `Option` return), and performs no splicing itself.
///
/// `pub(crate)` as of the shape-lifecycle delete/duplicate slice:
/// [`crate::edit::delete_shape_and_reserialize`]'s own locate step reuses
/// this exact predicate (rather than a second, independently-maintained
/// copy) so "does `shape_id` resolve at all, under that primitive's own
/// (all-five-kinds) target rules" is answered by literally the same
/// containment check [`emit_part_with_deleted_shape`] itself uses to
/// decide where to recurse — the two can never disagree about what
/// "found" means.
pub(crate) fn shape_or_subtree_contains(node: &ShapeNode, shape_id: ObjectId) -> bool {
    if node.id() == shape_id {
        return true;
    }
    match node {
        ShapeNode::Group(group) => group
            .children
            .iter()
            .any(|child| shape_or_subtree_contains(child, shape_id)),
        ShapeNode::Shape(_)
        | ShapeNode::Connector(_)
        | ShapeNode::Picture(_)
        | ShapeNode::GraphicFrame(_) => false,
    }
}

/// `p:grpSp` (mirrors [`emit_sp_tree`]'s own exact structure, one level
/// down, for ONE group's own `children`, as of the slice that closed the
/// "nested inside a `p:grpSp` is out of scope" limitation — this module's
/// own top-of-file doc comment): `p:grpSpPr`, when present, wrapped
/// verbatim via [`raw_typed`] — a group's own transform is never an edit
/// TARGET on this path, only something shapes are reached THROUGH (this
/// module's own doc comment) — plus every child, the ONE child on the edit
/// path recursed and every other child (shape OR group) wrapped verbatim,
/// in original document order.
///
/// "On the edit path" per child, decided by [`shape_or_subtree_contains`]:
/// a direct `Shape`/`Connector` match recurses via [`emit_shape`] (the same
/// leaf every top-level match already used before this slice); another
/// `ShapeNode::Group` that CONTAINS the target somewhere inside itself
/// recurses via **this function again** — genuinely recursive, not a
/// single hardcoded extra level, so a target nested `k` `p:grpSp` levels
/// deep costs exactly `k` nested calls to this function, however large `k`
/// is (ECMA places no limit on group nesting). A `Picture`/`GraphicFrame`
/// child can never itself satisfy [`shape_or_subtree_contains`] (it has no
/// subtree to recurse into, and this task adds no new editable kinds — this
/// module's own doc comment), so it always falls to the verbatim branch.
///
/// `None` when the recursed-into child itself returns `None`
/// ([`emit_shape`]/[`emit_group`]'s own failure cases) or — a
/// caller-invariant violation, never expected in practice, since every real
/// call site only ever reaches this function after
/// [`shape_or_subtree_contains`] already confirmed `shape_id` is somewhere
/// inside `group` one level up — when no child at this level actually
/// contains it after all (REL-REQ-5: total, not panicking, even on an
/// unreachable-in-practice mismatch).
fn emit_group(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
    edit_kind: &EditKind,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len() + 1);
    let mut found = false;
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        // **The group ITSELF as the edit target** (as of the slice that
        // closed the diagnosable-but-not-mutable gap -- see
        // `crate::edit::find_transform_container_mut`'s own doc comment).
        // `p:grpSpPr` is the same `SpPr` type a `p:sp`'s `p:spPr` is, so
        // [`emit_sp_pr`] rebuilds it with no group-specific code path; and
        // [`emit_xfrm`] already preserves `a:chOff`/`a:chExt` verbatim, so
        // the child-coordinate mapping survives a move untouched -- which
        // is what makes moving a group carry its children with it rather
        // than stranding them.
        //
        // Only `ShapeTransform` can target a group. Every other `EditKind`
        // addresses a run, a paragraph, or a fill/line slot `p:grpSpPr`
        // does not have; returning `None` (rather than silently emitting
        // the group verbatim) keeps an unsupported group-targeted edit a
        // hard failure here instead of a successful-looking no-op.
        if group.id == shape_id {
            let EditKind::ShapeTransform { xfrm_edit } = edit_kind else {
                return None;
            };
            items.push(RawTypedChild {
                ordinal: Some(grp_sp_pr.at.ordinal),
                bytes: emit_sp_pr(tree, grp_sp_pr, *xfrm_edit)?,
            });
            found = true;
        } else {
            items.push(raw_typed(tree, grp_sp_pr.at));
        }
    }
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            let bytes = match child {
                ShapeNode::Group(nested) => emit_group(tree, nested, shape_id, edit_kind)?,
                _ => emit_shape(tree, child, edit_kind)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(child.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, child.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        group.at.node,
        &merged_content(&items, &group.unknown),
    ))
}

/// `p:spTree`: every top-level shape, the target shape recursed and every
/// other shape verbatim. **As of the slice that closed the "nested inside a
/// `p:grpSp` is out of scope" limitation**: when the target is not directly
/// among the top-level `Shape`/`Connector`/`Picture`/`GraphicFrame` nodes,
/// every top-level [`ShapeNode::Group`] is checked via
/// [`shape_or_subtree_contains`] for whether it CONTAINS the target
/// somewhere inside it; the one that does recurses via [`emit_group`].
/// Every other `ShapeNode` variant besides `Shape`/`Connector`/`Group`
/// still cannot itself be an edit target, at any depth — unchanged from
/// before this slice, this slice only extends REACH through `Group`
/// nodes to find a `Shape`/`Connector` inside one.
fn emit_sp_tree(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    edit_kind: &EditKind,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let bytes = match node {
                ShapeNode::Group(group) => emit_group(tree, group, shape_id, edit_kind)?,
                _ => emit_shape(tree, node, edit_kind)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// `p:cSld`'s own TYPED children around a freshly emitted `p:spTree`:
/// the tree itself, and -- when the slide has one -- its `p:bg`,
/// verbatim at its own ordinal.
///
/// **Every emitter that rebuilds `p:cSld` must go through this, and
/// none did.** `p:bg` used to live in [`LiftedPart::csld_unknown`] and
/// came back for free with every merge. When
/// `set_slide_background` needed to rewrite it, it was promoted into
/// its own typed slot, [`LiftedPart::bg`] -- and from that day every
/// OTHER path that rebuilt `p:cSld` from `[p:spTree] + csld_unknown`
/// silently dropped the slide's background. Eight call sites, every
/// shape edit among them: change one word of text on a slide with its
/// own background, and the background was gone, with the op reporting
/// success. It surfaced in a demo deck whose title slide came out white.
///
/// The same hazard this crate's own docs warn about for `a:ln` and the
/// fill choice -- "typing it permanently removes it from the bag,
/// breaking every consumer that relied on the bag" -- one level up, and
/// this time it bit. `a_slide_background_survives_every_kind_of_shape_
/// edit` in `xenon-core` runs one op from each of those paths against a
/// slide that has a background.
fn csld_typed_items(
    tree: &RawTree,
    lifted: &LiftedPart,
    sp_tree_bytes: Vec<u8>,
) -> Vec<RawTypedChild> {
    let mut items = Vec::with_capacity(2);
    if let Some(bg) = lifted.bg {
        items.push(raw_typed(tree, bg));
    }
    items.push(RawTypedChild {
        ordinal: Some(lifted.tree.at.ordinal),
        bytes: sp_tree_bytes,
    });
    // `CT_CommonSlideData` puts `p:bg` first, so ordinal order IS
    // schema order; sorting rather than assuming keeps that true for a
    // document that authored them the other way round.
    items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
    items
}

/// Rebuild a whole part's bytes (root start tag through root end tag)
/// around one already-mutated edit target, per this module's own doc
/// comment. `lifted` must be the [`LiftedPart`] `lift_part` produced from
/// `tree` itself (same `RawTree`, mutated in place afterward) — a
/// mismatched pair degrades to `None` rather than emitting bytes that
/// don't actually correspond to `tree`'s spans.
///
/// `edit_kind` says which of this module's three edit kinds this call is
/// performing and carries that kind's own identity/edit-signal fields —
/// see [`EditKind`]'s own doc comment. For [`EditKind::RunStyle`],
/// `color_edit` says whether/how this mutation touched `RunProps::color`
/// (see [`ColorEdit`]'s own doc comment); callers get this fact from
/// inspecting the *pre-mutation* `RunProps::color`, not from anything this
/// module recomputes (it only ever sees the already-mutated tree). Any
/// bold/italic/underline change is read straight back out of the
/// already-mutated `RunProps` itself ([`build_run_props_start_tag`] needs
/// no equivalent out-of-band signal for those three — see that function's
/// own doc comment for why). For [`EditKind::RunText`], `text_edit` says
/// whether `a:t` already existed on the target run before this mutation
/// (see [`TextEdit`]'s own doc comment); the run's own new text itself
/// needs no separate signal at all — it is read straight back out of the
/// already-mutated [`crate::tree::Run::text`] by [`emit_run`], the same
/// "no out-of-band copy" posture `RunStyle`'s own bold/italic/underline
/// fields already take. For [`EditKind::ShapeTransform`], `xfrm_edit`
/// carries the equivalent pre-mutation snapshot for `a:off`/`a:ext`/
/// `a:xfrm` itself — see [`XfrmEdit`]'s own doc comment.
///
/// Returns `None` when `shape_id` (plus, for a `RunStyle`/`RunText` edit,
/// `paragraph_index`/`run_index`) does not resolve inside `lifted.tree`
/// (not found anywhere, at any `p:grpSp` nesting depth; out of range; not a
/// `Shape`/`Connector` node; or — for a `ShapeTransform` edit — the shape
/// has no `p:spPr`) —
/// a total, no-panic contract (REL-REQ-5); callers that already validated
/// this same identity during mutation should treat a `None` here as an
/// internal-invariant failure.
pub fn emit_edited_part(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    edit_kind: &EditKind,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree(tree, &lifted.tree, shape_id, edit_kind)?;
    let csld_items = csld_typed_items(tree, lifted, sp_tree_bytes);
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Everything document-level around the root element -- the XML
    // declaration (`<?xml version="1.0" encoding="UTF-8" standalone="yes"?>`),
    // any PIs/comments/whitespace before it, and (rarely, for a real
    // .pptx part) anything after the root's own end tag -- is tracked by
    // `RawTree::top_level` as siblings of the root, never captured into
    // `LiftedPart` (capture only walks the root ELEMENT's own children,
    // per this module's own doc comment), and so was silently dropped by
    // every earlier version of this function. SPEC-03 IO-REQ-7 (amended
    // v1.7, App K B.5) requires "declaration as read" as part of a dirty
    // part's own canonical form -- this is not an optional nicety.
    // `tree.src()` is the one authority for these bytes; slicing around
    // the root element's own span (not walking `top_level` node-by-node)
    // is simpler and cannot drift from whatever the guard/parser actually
    // accepted, including insignificant top-level whitespace between
    // prolog items that `top_level` itself does not separately track.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    Some(out)
}

// ----------------------------------------------------------- add-shape path

/// Escapes `&`/`<`/`>`/`"` for safe placement inside a double-quoted XML
/// attribute value -- this crate's only spot that ever writes a FRESH,
/// caller-supplied string into an attribute, rather than either
/// re-serializing an already-valid source byte span verbatim ([`push_attr`]'s
/// every other call site: numeric strings, closed enum spellings like
/// `"1"`/`"0"`/`"sng"`, or bytes already copied straight from the
/// original source's own already-valid attribute value -- never open,
/// arbitrary text) or escaping TEXT CONTENT via
/// [`xenon_xml::text::escape_text`] (a deliberately different, narrower
/// escape set -- that function's own doc comment: no `"` escaping at all,
/// since text content never sits inside quotes, so it is not reusable
/// here as-is). No existing helper in this crate covers this exact case
/// (confirmed by grep before writing this function), so this is a small,
/// new, narrowly-scoped one rather than a reuse --
/// [`synthesize_new_shape_xml`]'s own fresh `p:cNvPr@name` value is the
/// one place this crate ever splices a genuinely open, caller-supplied
/// string into an attribute.
pub(crate) fn escape_attr_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Hand-synthesizes one brand-new `<p:sp>...</p:sp>` element's complete
/// byte sequence from scratch for [`crate::edit::add_shape_and_reserialize`]
/// -- the genuinely new capability nothing else in this crate has ever
/// needed before it (this module's own top-of-file doc comment: every
/// OTHER emit function here re-slices an EXISTING `tree.node()` span; this
/// one has no source span to slice at all, since the shape it builds
/// never existed in any `RawTree` in the first place).
///
/// ECMA-376 `CT_Shape`'s own child order (`p:nvSpPr`, `p:spPr`, `p:style`?,
/// `p:txBody`?) is followed exactly, minus `p:style` (deliberately absent
/// in v1 -- [`crate::edit::add_shape_and_reserialize`]'s own "Scope,
/// precisely" section states this boundary plainly): within `p:nvSpPr`,
/// `p:cNvPr`/`p:cNvSpPr`/`p:nvPr`, in that order (`CT_ShapeNonVisual`);
/// within `p:spPr`, `a:xfrm`/`a:prstGeom`, in that order
/// (`CT_ShapeProperties`'s own schema order -- the transform always
/// precedes the geometry/fill/line choice groups), with no fill/line
/// choice at all (also a stated v1 boundary). `p:txBody`, when `text` is
/// `Some`, is exactly one paragraph holding exactly one plain run
/// (`CT_TextBody`: `a:bodyPr` required, `a:p+` required -- the minimal
/// legal shape, matching the self-closing `<a:bodyPr/>` convention this
/// crate's own synthetic test fixtures already use elsewhere);
/// `is_text_box` sets `p:cNvSpPr@txBox="1"` (ECMA
/// `CT_NonVisualDrawingShapeProps`'s own boolean flag distinguishing a
/// dedicated text box from a plain autoshape that merely happens to hold
/// text) and is otherwise omitted entirely (ECMA default `false`),
/// mirroring how a real, non-text-box autoshape is actually authored in
/// practice (never an explicit `txBox="0"`). `a:prstGeom` carries a bare
/// `<a:avLst/>` (ECMA marks it optional, `minOccurs="0", but every real
/// PowerPoint-authored preset geometry includes it, and doing the same
/// here costs nothing and reduces the odds of tripping up some other,
/// stricter downstream consumer).
///
/// `name` is escaped via [`escape_attr_value`] (a fresh, open, caller-
/// supplied attribute value -- unlike every OTHER attribute this function
/// writes, which are all either closed-vocabulary literals (`"rect"`/
/// `"ellipse"`/`"1"`) or plain decimal integers, neither of which can ever
/// contain a character needing escaping); `text`, when present, is
/// escaped via [`xenon_xml::text::escape_text`] -- the exact TEXT-CONTENT
/// escape rules [`emit_run`]'s own [`RunEdit::Text`] arm already uses for
/// the identical concern one level down (a fresh `<a:t>` built from a
/// caller-supplied `String`). Neither `name` nor `text` is checked here
/// for XML-illegal control characters -- [`crate::edit::add_shape_and_reserialize`]'s
/// own pre-flight validation (mirroring
/// `crate::edit::contains_illegal_xml_char`) already rejects those
/// before this function is ever reached, the same "reject before writing
/// anything" division of labor [`crate::edit::set_run_text_and_reserialize`]
/// already establishes between its own up-front check and [`emit_run`]'s
/// escape-only leaf.
#[allow(clippy::too_many_arguments)]
pub(crate) fn synthesize_new_shape_xml(
    cnvpr_id: u32,
    name: &str,
    is_text_box: bool,
    prst: &str,
    off: (i64, i64),
    ext: (i64, i64),
    text: Option<&str>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(192 + name.len() + text.map_or(0, str::len));

    out.extend_from_slice(b"<p:sp><p:nvSpPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", escape_attr_value(name).as_bytes());
    out.extend_from_slice(b"/><p:cNvSpPr");
    if is_text_box {
        push_attr(&mut out, b"txBox", b"1");
    }
    out.extend_from_slice(b"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:ext");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(b"/></a:xfrm><a:prstGeom");
    push_attr(&mut out, b"prst", prst.as_bytes());
    out.extend_from_slice(b"><a:avLst/></a:prstGeom></p:spPr>");

    if let Some(text) = text {
        out.extend_from_slice(b"<p:txBody><a:bodyPr/><a:p><a:r><a:rPr/><a:t>");
        out.extend_from_slice(escape_text(text).as_bytes());
        out.extend_from_slice(b"</a:t></a:r></a:p></p:txBody>");
    }

    out.extend_from_slice(b"</p:sp>");
    out
}

/// Hand-synthesizes one brand-new straight line, `<p:cxnSp>...</p:cxnSp>`,
/// for [`crate::edit::add_shape_and_reserialize`]'s `Line` kind -- the
/// connector counterpart of [`synthesize_new_shape_xml`].
///
/// A line is ECMA's `CT_Connector`, not a `p:sp` with another preset: a
/// different element with its own non-visual wrapper (`p:nvCxnSpPr` /
/// `p:cNvCxnSpPr`) and no `p:txBody` at all. Always exactly
///
/// ```text
/// <p:cxnSp><p:nvCxnSpPr><p:cNvPr id name/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr>
///   <p:spPr><a:xfrm><a:off x y/><a:ext cx cy/></a:xfrm>
///     <a:prstGeom prst="line"><a:avLst/></a:prstGeom>
///     <a:ln w="19050"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln>
///   </p:spPr></p:cxnSp>
/// ```
///
/// **Why this one carries an `a:ln` when a new `p:sp` carries no fill and
/// no outline.** A shape with neither is still a place to put text; a line
/// with no pen is nothing at all -- PowerPoint's own new line gets its pen
/// from a `p:style` reference into the theme, which this writer does not
/// fabricate. So the line is given the plainest explicit pen there is
/// (1.5 pt, black), every part of which `set_shape_line` can then change.
/// The path runs from the box's top-left to its bottom-right; the other
/// diagonal is the same line flipped (`set_shape_transform`'s `flip_v`).
pub(crate) fn synthesize_new_connector_xml(
    cnvpr_id: u32,
    name: &str,
    off: (i64, i64),
    ext: (i64, i64),
) -> Vec<u8> {
    let mut out = Vec::with_capacity(320 + name.len());
    out.extend_from_slice(b"<p:cxnSp><p:nvCxnSpPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", escape_attr_value(name).as_bytes());
    out.extend_from_slice(b"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm><a:off");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:ext");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(
        b"/></a:xfrm><a:prstGeom prst=\"line\"><a:avLst/></a:prstGeom>\
          <a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill></a:ln>\
          </p:spPr></p:cxnSp>",
    );
    out
}

/// A fresh `p:pic` showing the image at relationship `rid`, stretched over
/// its frame -- what PowerPoint writes for Insert > Picture, aspect lock
/// included (`a:picLocks@noChangeAspect`, which PowerPoint's own resize
/// handles honour). `embed_attr` is the `r:embed` attribute spelled with
/// the prefix the owning part binds to the relationships namespace.
pub(crate) fn synthesize_new_picture_xml(
    cnvpr_id: u32,
    name: &str,
    embed_attr: &str,
    rid: &str,
    frame: &crate::edit::NewPictureSpec,
) -> Vec<u8> {
    let (off, ext) = (frame.off, frame.ext);
    let mut out = Vec::with_capacity(480 + name.len());
    out.extend_from_slice(b"<p:pic><p:nvPicPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", escape_attr_value(name).as_bytes());
    out.extend_from_slice(
        b"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>\
          <p:blipFill><a:blip",
    );
    push_attr(
        &mut out,
        embed_attr.as_bytes(),
        escape_attr_value(rid).as_bytes(),
    );
    out.extend_from_slice(b"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm");
    // PowerPoint's order and its habit: only what is not the default.
    let rot = frame.rot_60kdeg.rem_euclid(21_600_000);
    if rot != 0 {
        push_attr(&mut out, b"rot", rot.to_string().as_bytes());
    }
    if frame.flip_h {
        push_attr(&mut out, b"flipH", b"1");
    }
    if frame.flip_v {
        push_attr(&mut out, b"flipV", b"1");
    }
    out.extend_from_slice(b"><a:off");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:ext");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(
        b"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
    );
    out
}

/// `p:spTree` (append path): every existing top-level shape, wrapped
/// verbatim in original document order, PLUS `new_shape_bytes` appended
/// as one more [`RawTypedChild`] at the very end with `ordinal: None`
/// ("new children never attract anchors" -- [`xenon_xml::emit::TypedChild::ordinal`]'s
/// own doc comment), so [`emit_children`]'s own anchor merge places it
/// strictly after every existing typed child AND every `AtEnd`/tail-bucket
/// unknown bag entry ([`emit_children`]'s own doc comment, flush order
/// rule 3) -- the new shape becomes the tree's new LAST child, full stop.
///
/// **Infallible**, unlike [`emit_sp_tree`]: appending never needs to
/// "find" an existing target, so there is no `Option`-failure case here at
/// all (this module's own top-of-file doc comment already establishes the
/// fuller reasoning for the whole append path).
fn emit_sp_tree_with_appended_shape(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    new_shape_bytes: Vec<u8>,
) -> Vec<u8> {
    let mut items: Vec<RawTypedChild> = shape_tree
        .shapes
        .iter()
        .map(|node| raw_typed(tree, node.at()))
        .collect();
    items.push(RawTypedChild {
        ordinal: None,
        bytes: new_shape_bytes,
    });
    wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    )
}

/// The append path's own top-level entry point -- the sibling of
/// [`emit_edited_part`] this module's own top-of-file doc comment and
/// [`crate::edit::add_shape_and_reserialize`]'s own doc comment both
/// promise: the SAME 3-level wrap-up (`p:spTree` -> `p:cSld` -> the root
/// `p:sld` element) [`emit_edited_part`] already performs, calling
/// [`emit_sp_tree_with_appended_shape`] at the bottom instead of
/// [`emit_sp_tree`] -- see that function's own doc comment for why
/// appending needs no `shape_id`/`Option`-failure case at any level.
///
/// **Infallible**: every level of this wrap-up is now a plain
/// [`wrap_element`]/[`merged_content`] call over data
/// [`crate::lift::lift_part`] already produced successfully (the caller
/// only ever reaches this function after `lift_part` returned `Some`) --
/// there is nothing left that could fail to resolve, unlike a splice into
/// an ALREADY-EXISTING target somewhere inside the tree
/// ([`emit_edited_part`]'s own `Option` return, by contrast, is there
/// purely to cover exactly that "target didn't resolve" case, which
/// cannot arise here).
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same as [`emit_edited_part`]'s own contract -- a mismatched
/// pair would produce bytes that don't actually correspond to `tree`'s
/// spans, exactly the same caller invariant [`emit_edited_part`]'s own
/// doc comment already states.
pub fn emit_part_with_appended_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    new_shape_bytes: Vec<u8>,
) -> Vec<u8> {
    let sp_tree_bytes = emit_sp_tree_with_appended_shape(tree, &lifted.tree, new_shape_bytes);
    let csld_items = csld_typed_items(tree, lifted, sp_tree_bytes);
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as
    // emit_edited_part's own tail -- see that function's own doc comment
    // for the full SPEC-03 IO-REQ-7 citation; applied identically here,
    // not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    out
}

// ----------------------------------------------------- paragraph-lifecycle path

/// One paragraph-lifecycle operation on a target shape's own `p:txBody` --
/// [`crate::edit::insert_paragraph_and_reserialize`]'s fresh splice or
/// [`crate::edit::delete_paragraph_and_reserialize`]'s removal. See this
/// module's own top-of-file "PARAGRAPH-lifecycle path" doc-comment
/// paragraph for why this is a small, separate, `Copy` enum rather than
/// two more [`EditKind`] variants reusing [`emit_shape`]/[`emit_group`]/
/// [`emit_sp_tree`] directly.
#[derive(Debug, Clone, Copy)]
pub enum ParagraphOp<'a> {
    /// [`crate::edit::insert_paragraph_and_reserialize`]'s own edit:
    /// splice `new_paragraph_bytes` (already fully synthesized --
    /// [`synthesize_new_paragraph_xml`]) into the target `p:txBody` at
    /// `at_index` (`0..=body.paragraphs.len()`, splice semantics -- see
    /// that function's own doc comment).
    Insert {
        /// Splice position among the target `p:txBody`'s existing
        /// paragraphs; `body.paragraphs.len()` itself is the "append"
        /// case.
        at_index: u32,
        /// The already-synthesized `<a:p>...</a:p>` bytes.
        new_paragraph_bytes: &'a [u8],
    },
    /// [`crate::edit::delete_paragraph_and_reserialize`]'s own edit:
    /// remove the `a:p` at `paragraph_index`.
    Delete {
        /// The paragraph to remove, among the target `p:txBody`'s
        /// existing paragraphs.
        paragraph_index: u32,
    },
}

/// `p:txBody` (the paragraph-lifecycle leaf, mirroring [`emit_txbody`]'s
/// own shape one level up): `a:bodyPr` (verbatim, if present) plus every
/// paragraph, either spliced ([`ParagraphOp::Insert`], a fresh paragraph
/// with no source span inserted at the given array position among the
/// existing, all-verbatim paragraphs -- placed correctly by array PUSH
/// ORDER alone, the exact same load-bearing `emit_children` fact
/// [`emit_sp_tree_with_appended_shape`]'s own doc comment already
/// establishes one level up, from `p:spTree` to `p:txBody`) or filtered
/// ([`ParagraphOp::Delete`], the target paragraph's own [`RawTypedChild`]
/// simply omitted from `items` -- [`xenon_xml::emit::emit_children`]'s own
/// documented anchor-projection rule then re-anchors any bag entry that
/// had been anchored to the deleted paragraph's own ordinal to its
/// nearest surviving predecessor, the B.47 "deletions handled as a
/// projection" case that machinery already supports natively, nothing
/// extra needed here).
///
/// Returns `None` when the requested position/index is out of range for
/// `body.paragraphs` -- `at_index > body.paragraphs.len()` (splice,
/// `0..=len()`) or `paragraph_index >= body.paragraphs.len()` (delete,
/// `0..len()`) -- a defensive re-check mirroring every other emit-side
/// `Option` return in this module (REL-REQ-5): the REAL, reported
/// validation is [`crate::edit::insert_paragraph_and_reserialize`]/
/// [`crate::edit::delete_paragraph_and_reserialize`]'s own pre-flight
/// check against this same `body.paragraphs.len()`, before this function
/// is ever reached; a `None` here should never actually fire in practice.
fn emit_txbody_with_paragraph_op(
    tree: &RawTree,
    body: &TextBody,
    op: ParagraphOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(body.paragraphs.len() + 2);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    match op {
        ParagraphOp::Insert {
            at_index,
            new_paragraph_bytes,
        } => {
            let at_index = at_index as usize;
            if at_index > body.paragraphs.len() {
                return None;
            }
            for para in &body.paragraphs[..at_index] {
                items.push(raw_typed(tree, para.at));
            }
            items.push(RawTypedChild {
                ordinal: None,
                bytes: new_paragraph_bytes.to_vec(),
            });
            for para in &body.paragraphs[at_index..] {
                items.push(raw_typed(tree, para.at));
            }
        }
        ParagraphOp::Delete { paragraph_index } => {
            let paragraph_index = paragraph_index as usize;
            if paragraph_index >= body.paragraphs.len() {
                return None;
            }
            for (idx, para) in body.paragraphs.iter().enumerate() {
                if idx != paragraph_index {
                    items.push(raw_typed(tree, para.at));
                }
            }
        }
    }
    Some(wrap_element(
        tree,
        body.at.node,
        &merged_content(&items, &body.unknown),
    ))
}

/// `p:sp`/`p:cxnSp` (mirrors [`emit_shape`]'s own shape, for the
/// paragraph-lifecycle path -- a separate function rather than one more
/// [`emit_shape`] match arm, see [`ParagraphOp`]'s own doc comment for
/// why): `p:spPr` verbatim, `p:txBody` recursed via
/// [`emit_txbody_with_paragraph_op`]. `None` when `node` is not a
/// `Shape`/`Connector` (a `p:pic`/`p:grpSp`/`p:graphicFrame` has no
/// `p:txBody`, the same scope every run/paragraph-level entry point in
/// this module already states) or has no `p:txBody` at all -- the
/// [`crate::edit::EditError::ShapeHasNoTextBody`] case, already rejected
/// by [`crate::edit::insert_paragraph_and_reserialize`]/
/// [`crate::edit::delete_paragraph_and_reserialize`]'s own pre-flight
/// check before this function is ever reached.
fn paragraph_op_shape(tree: &RawTree, node: &ShapeNode, op: ParagraphOp<'_>) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        ShapeNode::Picture(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => return None,
    };
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody_with_paragraph_op(tree, body, op)?;
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    items.push(RawTypedChild {
        ordinal: Some(body.at.ordinal),
        bytes: body_bytes,
    });
    Some(wrap_element(
        tree,
        shape.at.node,
        &merged_content(&items, &shape.unknown),
    ))
}

/// `p:grpSp` (mirrors [`emit_group`]'s own group-aware descent, for the
/// paragraph-lifecycle path -- reuses [`shape_or_subtree_contains`]
/// unchanged; see [`ParagraphOp`]'s own doc comment for why this
/// duplicates [`emit_group`]'s own small loop body instead of calling it).
fn paragraph_op_group(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
    op: ParagraphOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len() + 1);
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        items.push(raw_typed(tree, grp_sp_pr.at));
    }
    let mut found = false;
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            let bytes = match child {
                ShapeNode::Group(nested) => paragraph_op_group(tree, nested, shape_id, op)?,
                _ => paragraph_op_shape(tree, child, op)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(child.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, child.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        group.at.node,
        &merged_content(&items, &group.unknown),
    ))
}

/// `p:spTree` (mirrors [`emit_sp_tree`]'s own top-level group-aware
/// descent, for the paragraph-lifecycle path).
fn paragraph_op_sp_tree(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    op: ParagraphOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let bytes = match node {
                ShapeNode::Group(group) => paragraph_op_group(tree, group, shape_id, op)?,
                _ => paragraph_op_shape(tree, node, op)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// The paragraph-lifecycle path's own top-level entry point -- the
/// sibling of [`emit_edited_part`]/[`emit_part_with_appended_shape`] this
/// module's own top-of-file doc comment promises, for
/// [`crate::edit::insert_paragraph_and_reserialize`]/
/// [`crate::edit::delete_paragraph_and_reserialize`]. Same 3-level
/// wrap-up (`p:spTree` -> `p:cSld` -> the root `p:sld` element) as
/// [`emit_edited_part`], calling [`paragraph_op_sp_tree`] at the bottom
/// instead of [`emit_sp_tree`]. Prolog/epilog preserved identically to
/// every sibling entry point in this module -- see [`emit_edited_part`]'s
/// own doc comment for the full SPEC-03 IO-REQ-7 citation, applied here
/// unchanged, not re-derived.
///
/// Returns `None` when `shape_id` does not resolve inside `lifted.tree`
/// (not found anywhere, at any `p:grpSp` nesting depth; not a
/// `Shape`/`Connector` node; has no `p:txBody`; or the requested
/// index/position is out of range for that `p:txBody`'s own paragraphs)
/// -- the same total, no-panic contract [`emit_edited_part`]'s own doc
/// comment already states; callers that already validated this same
/// identity during their own pre-flight check should treat a `None` here
/// as an internal-invariant failure.
pub fn emit_part_with_paragraph_op(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    op: ParagraphOp<'_>,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = paragraph_op_sp_tree(tree, &lifted.tree, shape_id, op)?;
    let csld_items = csld_typed_items(tree, lifted, sp_tree_bytes);
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as
    // emit_edited_part's own tail -- see that function's own doc comment
    // for the full SPEC-03 IO-REQ-7 citation; applied identically here,
    // not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    Some(out)
}

/// Hand-synthesizes one brand-new `<a:p>...</a:p>` element's complete
/// byte sequence from scratch for
/// [`crate::edit::insert_paragraph_and_reserialize`] -- the
/// paragraph-level counterpart of [`synthesize_new_shape_xml`] (this
/// module's own top-of-file doc comment: genuinely new bytes, no source
/// span to slice).
///
/// Always exactly `<a:p><a:r><a:rPr/><a:t>{escaped}</a:t></a:r></a:p>` -- no
/// `a:pPr`, no `a:rPr` -- matching [`synthesize_new_shape_xml`]'s own
/// minimal `p:txBody` synthesis precedent exactly
/// ([`crate::edit::add_shape_and_reserialize`]'s own "Scope, precisely"
/// section: "no bold/italic/underline/color/size choice... a caller
/// wanting styled text calls set_run_style_and_reserialize... afterward"),
/// the same posture [`crate::edit::insert_paragraph_and_reserialize`]'s
/// own doc comment states for this new primitive.
///
/// `text` is escaped via [`escape_text`] -- the identical text-content
/// escape rules [`emit_run`]'s own [`RunEdit::Text`] arm and
/// [`synthesize_new_shape_xml`]'s own `<a:t>` synthesis both already use
/// for the identical concern. Not checked here for XML-illegal control
/// characters -- [`crate::edit::insert_paragraph_and_reserialize`]'s own
/// pre-flight validation already rejects those before this function is
/// ever reached, the same "reject before writing anything" division of
/// labor [`synthesize_new_shape_xml`]'s own doc comment already
/// establishes.
pub(crate) fn synthesize_new_paragraph_xml(text: &str) -> Vec<u8> {
    let escaped = escape_text(text);
    let mut out =
        Vec::with_capacity("<a:p><a:r><a:rPr/><a:t></a:t></a:r></a:p>".len() + escaped.len());
    out.extend_from_slice(b"<a:p><a:r><a:rPr/><a:t>");
    out.extend_from_slice(escaped.as_bytes());
    out.extend_from_slice(b"</a:t></a:r></a:p>");
    out
}

// -------------------------------------------------------------- reorder path

/// Every child in `children`, wrapped 100% verbatim ([`raw_typed`]), in
/// the model's own CURRENT array/iteration order -- this whole reorder
/// path's one real emit-level insight, stated in full in this module's
/// own top-of-file doc comment (the "first REORDER path" paragraph):
/// output order is array order, never `ordinal`, so simply mapping
/// `children` in its own (already reordered, by the time this module is
/// ever called -- `crate::edit::reorder_shape_in_place`) order
/// reproduces that reorder exactly. Deliberately the ONE place in this
/// module that builds a `Vec<RawTypedChild>` and does **not** sort it by
/// ordinal afterward -- see this module's own doc comment for why
/// sorting here would be a bug, not a harmless no-op.
fn raw_typed_list(tree: &RawTree, children: &[ShapeNode]) -> Vec<RawTypedChild> {
    children
        .iter()
        .map(|node| raw_typed(tree, node.at()))
        .collect()
}

/// `p:spTree`, reorder path (mirrors [`emit_sp_tree`]'s own descent shape
/// -- see this module's own top-of-file doc comment for how the leaf
/// differs). `shape_id` directly among the top-level shapes means THIS
/// level is the one `crate::edit::reorder_shape_in_place` already
/// reordered: every top-level child, [`raw_typed_list`]'s verbatim
/// treatment, in the model's current order -- full stop, no recursion.
/// Otherwise, exactly one top-level [`ShapeNode::Group`] contains
/// `shape_id` somewhere inside it ([`shape_or_subtree_contains`]); this
/// level's own order is untouched by a reorder happening deeper inside
/// that one child's own subtree, so every OTHER top-level child is
/// wrapped verbatim in its own unchanged position, and the one
/// containing group recurses via [`emit_group_reordered`].
///
/// `None` when `shape_id` is not found anywhere -- a caller-invariant
/// violation in practice
/// ([`crate::edit::reorder_shape_z_order_and_reserialize`] already
/// confirmed this same identity resolves during its own mutation step,
/// immediately before ever calling this function), but this stays total
/// rather than panicking (REL-REQ-5), the same posture
/// [`emit_edited_part`]'s own doc comment already documents for its
/// analogous internal-consistency case.
fn emit_sp_tree_reordered(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
) -> Option<Vec<u8>> {
    if shape_tree.shapes.iter().any(|n| n.id() == shape_id) {
        let items = raw_typed_list(tree, &shape_tree.shapes);
        return Some(wrap_element(
            tree,
            shape_tree.at.node,
            &merged_content(&items, &shape_tree.unknown),
        ));
    }

    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let ShapeNode::Group(group) = node else {
                // shape_or_subtree_contains only ever recurses through a
                // Group to find a non-direct match (its own doc comment);
                // a non-Group node satisfying it must therefore have
                // matched by direct id, which the `any` check above
                // already would have caught. Unreachable, but total
                // rather than panicking (REL-REQ-5).
                return None;
            };
            let bytes = emit_group_reordered(tree, group, shape_id)?;
            items.push(RawTypedChild {
                ordinal: Some(node.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, node.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// `p:grpSp`, reorder path -- the exact same two-way shape
/// [`emit_sp_tree_reordered`] takes one level up, applied to one group's
/// own `children` instead of the part's top-level `shapes` (mirrors
/// [`emit_group`]'s own descent one level down, same leaf difference).
/// `p:grpSpPr`, when present, is always wrapped verbatim FIRST regardless
/// of which branch below fires -- a group's own transform is never
/// itself a reorder TARGET on this path (only something shapes are
/// reordered THROUGH, [`crate::edit::ZOrderMove`]'s own scope), and
/// ECMA's own `CT_GroupShape` fixes it as the first child of any
/// `p:grpSp` (`p:nvGrpSpPr, p:grpSpPr, EG_ObjectChoices*`) -- pushing it
/// first into `items`, unconditionally, before any child, reproduces
/// that schema order directly from ARRAY position (this module's own doc
/// comment: output order is array order), the same "control placement by
/// push order, don't rely on sorting-by-ordinal to fix it up afterward"
/// discipline this whole reorder path follows throughout.
fn emit_group_reordered(tree: &RawTree, group: &GroupShape, shape_id: ObjectId) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len() + 1);
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        items.push(raw_typed(tree, grp_sp_pr.at));
    }

    if group.children.iter().any(|n| n.id() == shape_id) {
        items.extend(raw_typed_list(tree, &group.children));
        return Some(wrap_element(
            tree,
            group.at.node,
            &merged_content(&items, &group.unknown),
        ));
    }

    let mut found = false;
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            let ShapeNode::Group(nested) = child else {
                // Same unreachable-but-total reasoning as
                // emit_sp_tree_reordered's own doc comment.
                return None;
            };
            let bytes = emit_group_reordered(tree, nested, shape_id)?;
            items.push(RawTypedChild {
                ordinal: Some(child.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, child.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        group.at.node,
        &merged_content(&items, &group.unknown),
    ))
}

/// The reorder path's own top-level entry point -- the third sibling of
/// [`emit_edited_part`]/[`emit_part_with_appended_shape`] this module's
/// own top-of-file doc comment promises: the SAME 3-level wrap-up
/// (`p:spTree` -> `p:cSld` -> the root `p:sld` element), calling
/// [`emit_sp_tree_reordered`] at the bottom instead of [`emit_sp_tree`]/
/// [`emit_sp_tree_with_appended_shape`]. Prolog/epilog (the XML
/// declaration and anything else outside the root element) preserved
/// identically to both siblings -- see [`emit_edited_part`]'s own doc
/// comment for the full SPEC-03 IO-REQ-7 citation, applied here
/// unchanged, not re-derived.
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, its own `tree.shapes` (or some nested group's own `children`)
/// already reordered in place by `crate::edit::reorder_shape_in_place`
/// -- same caller contract [`emit_edited_part`]/
/// [`emit_part_with_appended_shape`] already state for their own
/// `lifted` parameter, extended here to also require the reorder
/// mutation specifically (mismatched or unreordered input produces bytes
/// that don't reflect the intended change, not a crash -- there is
/// nothing in `tree`/`lifted`'s own shape for this function to detect
/// that invariant violation by).
///
/// `None` when `shape_id` does not resolve anywhere in `lifted.tree` --
/// see [`emit_sp_tree_reordered`]'s own doc comment for why this is a
/// caller-invariant safety net in practice, not an expected path.
pub fn emit_part_with_reordered_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree_reordered(tree, &lifted.tree, shape_id)?;
    let csld_items = csld_typed_items(tree, lifted, sp_tree_bytes);
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as
    // emit_edited_part's own tail -- see that function's own doc comment
    // for the full SPEC-03 IO-REQ-7 citation; applied identically here,
    // not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    Some(out)
}

// -------------------------------------------------------- delete-shape path

/// `p:grpSp` (delete path, mirrors [`emit_group`]'s own structure one
/// level down): every child of `group` except the ONE being deleted,
/// wrapped verbatim -- OR, for a nested `p:grpSp` that CONTAINS the target
/// somewhere deeper (never itself the target), recursed via this function
/// again, genuinely recursively, the same "`k` nested calls for `k`
/// nesting levels" shape [`emit_group`]'s own doc comment already
/// establishes for the mutate-in-place paths.
///
/// The target itself, when it is a DIRECT child of `group`, is simply
/// OMITTED from the typed items this function hands to
/// [`merged_content`]/[`emit_children`] -- that function's own anchor-
/// degradation projection (its own doc comment: "an entry anchored to a
/// deleted sibling joins the flush point of the nearest surviving
/// predecessor") already does the rest of the work needed to keep every
/// unknown-bag entry that had anchored against the deleted child's own
/// ordinal correctly placed; this function does not, and need not,
/// duplicate any of that degradation logic itself -- it only has to leave
/// the deleted child's ordinal out of the typed slice it builds.
///
/// **v1 scope boundary, stated plainly** (see
/// [`crate::edit::delete_shape_and_reserialize`]'s own doc comment): when
/// the target is the ONLY child of `group`, the result is a group with an
/// EMPTY `children` list. This function never looks upward to consider
/// deleting the now-empty group itself -- the (now childless) `p:grpSp`
/// is left in place, unconditionally, every time.
///
/// `None` when `shape_id` is not actually found anywhere inside `group`'s
/// own subtree after all -- a caller-invariant violation (every real call
/// site only ever reaches this function after
/// [`shape_or_subtree_contains`] already confirmed `shape_id` is
/// somewhere inside `group` one level up, the same precondition
/// [`emit_group`]'s own doc comment already states for its own identical
/// `None` case), or when the recursed-into nested group itself returns
/// `None`. Total, not panicking, either way (REL-REQ-5).
fn emit_group_with_deleted_shape(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len());
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        items.push(raw_typed(tree, grp_sp_pr.at));
    }
    let mut found = false;
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            if child.id() == shape_id {
                continue; // The target itself -- omit, do not push.
            }
            let ShapeNode::Group(nested) = child else {
                // shape_or_subtree_contains true AND child.id() !=
                // shape_id only ever happens for a Group whose own
                // subtree contains the target deeper -- every other
                // ShapeNode variant has no subtree to contain anything in
                // (emit_group's own sibling logic above already relies on
                // this identical fact).
                return None;
            };
            let bytes = emit_group_with_deleted_shape(tree, nested, shape_id)?;
            items.push(RawTypedChild {
                ordinal: Some(child.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, child.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        group.at.node,
        &merged_content(&items, &group.unknown),
    ))
}

/// `p:spTree` (delete path, mirrors [`emit_sp_tree`]'s own structure):
/// every top-level shape except the ONE being deleted, wrapped verbatim
/// -- OR, for a top-level `p:grpSp` that CONTAINS the target somewhere
/// inside it, recursed via [`emit_group_with_deleted_shape`]. See that
/// function's own doc comment for the omission mechanism (an emit-time
/// projection over [`emit_children`]'s already-existing anchor-
/// degradation logic, not a new mechanism) and the "leave a now-empty
/// ancestor group in place" v1 scope boundary, both of which apply here
/// unchanged, one level up.
///
/// `None` when `shape_id` does not resolve anywhere in `shape_tree` at
/// all -- [`crate::edit::delete_shape_and_reserialize`]'s own locate step
/// checks this same condition (via the same [`shape_or_subtree_contains`]
/// predicate) before ever reaching this function, so a `None` here is a
/// detected internal inconsistency between that check and this walk,
/// never expected to fire in practice -- REL-REQ-5 total-not-panicking
/// posture, the same division of labor [`emit_edited_part`]'s own doc
/// comment already establishes for its own callers.
fn emit_sp_tree_with_deleted_shape(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            if node.id() == shape_id {
                continue;
            }
            let ShapeNode::Group(group) = node else {
                return None;
            };
            let bytes = emit_group_with_deleted_shape(tree, group, shape_id)?;
            items.push(RawTypedChild {
                ordinal: Some(node.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, node.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// The delete path's own top-level entry point -- the sibling of
/// [`emit_edited_part`]/[`emit_part_with_appended_shape`]/
/// [`emit_part_with_reordered_shape`] this module's own top-of-file doc
/// comment and [`crate::edit::delete_shape_and_reserialize`]'s own doc
/// comment both promise: the SAME 3-level wrap-up (`p:spTree` ->
/// `p:cSld` -> the root `p:sld` element) [`emit_edited_part`] already
/// performs, calling [`emit_sp_tree_with_deleted_shape`] at the bottom
/// instead of [`emit_sp_tree`].
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same caller invariant [`emit_edited_part`]'s own doc comment
/// already states. `None` exactly when [`emit_sp_tree_with_deleted_shape`]
/// itself returns `None` -- see that function's own doc comment for when
/// (never expected in practice against a caller that already located
/// `shape_id` first).
pub fn emit_part_with_deleted_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree_with_deleted_shape(tree, &lifted.tree, shape_id)?;
    let csld_items = csld_typed_items(tree, lifted, sp_tree_bytes);
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as
    // emit_edited_part's own tail -- see that function's own doc comment
    // for the full SPEC-03 IO-REQ-7 citation; applied identically here,
    // not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    Some(out)
}

// ----------------------------------------------------- duplicate-shape path

/// The first ELEMENT child of `node`'s own document-order `children` list
/// -- skips whitespace-only text, comments, PIs, etc. that may sit before
/// the first real element child (this repo's own `corpus/00_smoke`
/// fixtures are pretty-printed with exactly this kind of insignificant
/// inter-element whitespace, confirmed by inspection before writing this
/// function, not assumed -- a blind `children[0]` would be wrong against
/// them).
///
/// Relies on ECMA-376's own FIXED content model rather than a namespace-
/// aware name match: `CT_Shape`/`CT_Connector`'s own `p:nvSpPr`/
/// `p:nvCxnSpPr`, and `CT_ShapeNonVisual`/`CT_ConnectorNonVisual`'s own
/// `p:cNvPr`, are each unconditionally the very FIRST child in their
/// respective parent's fixed sequence (no preceding choice group, no
/// optionality) -- so "first element child" already IS "the `p:nvSpPr`/
/// `p:nvCxnSpPr`, then `p:cNvPr`" for any schema-conformant `p:sp`/
/// `p:cxnSp`, without duplicating or exposing `xenon_model::lift`'s own
/// private `NsIndex`/`find_child` namespace-resolution machinery (module-
/// private to that file; reusing it here would mean either building a
/// second, standalone `NsIndex` just for this one lookup, or widening
/// that file's own visibility purely to serve this module).
///
/// **Honest limitation**, matching this crate's own established posture
/// for comparable defensive edge cases: an adversarially malformed
/// `p:sp`/`p:cxnSp` that violates this fixed ordering (e.g. an
/// out-of-schema element placed before `p:nvSpPr`) could make this
/// function locate the wrong node entirely. This is never expected
/// against a shape the model already successfully typed as
/// [`ShapeNode::Shape`]/[`ShapeNode::Connector`] in the first place --
/// `xenon_model::lift`'s own `mine_cnvpr` already proved a real,
/// name-matched `p:cNvPr` exists somewhere inside this exact element, by
/// namespace-aware search, or the shape would never have lifted as typed
/// at all -- but that guarantee does not, by itself, prove this
/// function's own weaker POSITIONAL re-finding of it lands on the same
/// node for a document violating ECMA's own fixed order. See
/// [`clone_shape_with_new_id`]'s own doc comment for how this function's
/// `None` case surfaces.
fn first_element_child(tree: &RawTree, node: usize) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children
        .iter()
        .copied()
        .find(|&c| matches!(tree.node(c).kind, RawKind::Element { .. }))
}

/// Rebuild one element's own START-TAG bytes around a single substituted
/// attribute (`attr_name` -> `new_value`) -- the generalized form of what
/// used to be `build_cnvpr_start_tag`'s own hardcoded-to-`id` body, pulled
/// out once a second caller ([`clone_picture_with_new_id`]'s own
/// `a:blip@r:embed` rewrite, the shape-lifecycle duplicate path's own
/// p:pic slice) needed the IDENTICAL "walk the ORIGINAL element's own
/// attrs in document order, substitute the one being changed, pass every
/// other attribute through unchanged in its original position; a touched
/// attribute not found among the original attrs at all is appended at the
/// end" mechanism against a DIFFERENT attribute name -- the same posture
/// [`build_run_props_start_tag`]/[`build_xfrm_start_tag`] already
/// establish for their own, differently-shaped attribute sets. `name` is
/// read straight back out of the ORIGINAL element's own tag-name bytes
/// (`RawKind::Element::name`), never hardcoded -- correct even under a
/// non-default namespace-prefix binding, not just the conventional `p:`/
/// `r:`. See [`build_run_props_start_tag`]'s own doc comment for the
/// shared double-quoting/no-per-attribute-span caveats, which apply here
/// unchanged.
///
/// Every attribute OTHER than `attr_name` is passed through byte-for-byte
/// untouched -- for [`build_cnvpr_start_tag`]'s own `p:cNvPr@id` rewrite
/// this is what keeps `@name` verbatim (see
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own doc comment for
/// why the clone keeps its original `p:cNvPr@name`, unlike `@id`); for
/// [`clone_picture_with_new_id`]'s own `a:blip@r:embed` rewrite this is
/// what keeps `@cstate`/any other authored `a:blip` attribute untouched
/// too.
///
/// Always produces a tag ending in a bare `>` (never self-closing `/>`)
/// -- same contract as [`build_run_props_start_tag`]/
/// [`build_xfrm_start_tag`], for the same reason ([`wrap_run_props`]'s
/// own caller has its own separate, correct answer for the closing
/// convention).
fn build_start_tag_with_replaced_attr(
    tree: &RawTree,
    elem_node: usize,
    attr_name: &[u8],
    new_value: &[u8],
) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (same defensive posture as wrap_element's own
        // branch), but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };
    let mut seen = false;
    let mut out = Vec::with_capacity(64);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        if attr.name == attr_name {
            seen = true;
            push_attr(&mut out, attr_name, new_value);
        } else {
            push_attr(&mut out, &attr.name, &attr.value_raw);
        }
    }
    if !seen {
        push_attr(&mut out, attr_name, new_value);
    }
    out.push(b'>');
    out
}

/// Rebuild `p:cNvPr`'s own START-TAG bytes around a substituted `id`
/// attribute -- [`crate::edit::duplicate_shape_and_reserialize`]'s own
/// attribute-rewrite. Thin, `id`-specific wrapper over
/// [`build_start_tag_with_replaced_attr`] -- see that function's own doc
/// comment for the shared mechanism this and [`clone_picture_with_new_id`]'s
/// own `a:blip@r:embed` rewrite both build on.
fn build_cnvpr_start_tag(tree: &RawTree, elem_node: usize, new_id: u32) -> Vec<u8> {
    build_start_tag_with_replaced_attr(tree, elem_node, b"id", new_id.to_string().as_bytes())
}

/// Clones one `p:sp`/`p:cxnSp`'s own complete byte span verbatim,
/// substituting only its `p:cNvPr@id` attribute for `new_cnvpr_id` --
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own byte-for-byte-
/// except-the-id copy (see that function's own doc comment for the full
/// "why @id alone, not @name too" reasoning). `shape` may be either
/// [`ShapeNode`] variant that wraps a [`Shape`] (`Shape` itself or
/// `Connector`) -- both share the identical "`p:cNvPr` is the first
/// element child of the first element child" structural shape ECMA gives
/// `CT_ShapeNonVisual`/`CT_ConnectorNonVisual` alike, see
/// [`first_element_child`]'s own doc comment -- so this function needs no
/// branch on which of the two `shape` actually came from.
///
/// Splices directly at the SOURCE SPAN level (`p:cNvPr`'s own original
/// span, substituted for its freshly-rebuilt bytes, everything else in
/// `shape`'s own span reproduced byte-for-byte from `tree.bytes`) rather
/// than through [`emit_children`]'s typed-child anchor merge every other
/// splice in this module uses: `p:cNvPr` is not itself a typed child at
/// any level this crate's own model captures with a [`ChildRef`]/ordinal
/// (it sits inside `p:nvSpPr`/`p:nvCxnSpPr`, wholesale bag-preserved
/// content -- [`Shape::cnvpr_id`]/[`Shape::name`] are MINED COPIES of its
/// two attributes, not a captured position -- see [`Shape`]'s own doc
/// comment). A direct span splice needs no typed/anchor bookkeeping at
/// all for the untouched remainder of `shape`'s own subtree, and is
/// exactly as precise: [`xenon_xml::rawtree::RawTree`]'s own span-tiling
/// invariant (that module's own doc comment: "start tag + children + end
/// tag reproduce the element byte-for-byte") guarantees `p:cNvPr`'s own
/// span sits entirely within `shape`'s own span, so slicing `shape`'s
/// span around it and splicing in the rebuilt bytes reproduces every
/// other byte of `shape` (all of `p:spPr`, `p:txBody`, `p:style`, every
/// other `p:nvSpPr` child, …) exactly as authored, whatever it contains,
/// typed or not.
///
/// `None` only when [`first_element_child`] fails to reach a real
/// `p:cNvPr` start tag at all -- see that function's own doc comment for
/// the honest, adversarial-input-only limitation this carries; never
/// expected against a shape the model already typed successfully.
pub(crate) fn clone_shape_with_new_id(
    tree: &RawTree,
    shape: &Shape,
    new_cnvpr_id: u32,
) -> Option<Vec<u8>> {
    let nv_node = first_element_child(tree, shape.at.node)?;
    let cnvpr_node = first_element_child(tree, nv_node)?;

    let start_tag = build_cnvpr_start_tag(tree, cnvpr_node, new_cnvpr_id);
    let content = original_run_props_content(tree, cnvpr_node);
    let new_cnvpr_bytes = wrap_run_props(tree, cnvpr_node, &start_tag, &content);

    let shape_span = tree.node(shape.at.node).span;
    let cnvpr_span = tree.node(cnvpr_node).span;
    let before = tree.bytes(Span {
        start: shape_span.start,
        end: cnvpr_span.start,
    });
    let after = tree.bytes(Span {
        start: cnvpr_span.end,
        end: shape_span.end,
    });

    let mut out = Vec::with_capacity(before.len() + new_cnvpr_bytes.len() + after.len());
    out.extend_from_slice(before);
    out.extend_from_slice(&new_cnvpr_bytes);
    out.extend_from_slice(after);
    Some(out)
}

/// The SECOND element child of `node` -- [`first_element_child`]'s own
/// "skip whitespace-only text/comments/PIs" reasoning, one position
/// further. [`clone_picture_with_new_id`]'s own sole caller: ECMA's fixed
/// `CT_Picture` sequence (`p:nvPicPr, p:blipFill, p:spPr, p:style?,
/// p:extLst?` -- `p:nvPicPr` unconditionally first, no preceding choice
/// group, same shape [`first_element_child`]'s own doc comment already
/// leans on for `p:cNvPr`) makes `p:blipFill` unconditionally the second
/// element child of a schema-conformant `p:pic`, without needing a
/// namespace-aware search any more than `first_element_child` itself does.
fn second_element_child(tree: &RawTree, node: usize) -> Option<usize> {
    let RawKind::Element { children, .. } = &tree.node(node).kind else {
        return None;
    };
    children
        .iter()
        .copied()
        .filter(|&c| matches!(tree.node(c).kind, RawKind::Element { .. }))
        .nth(1)
}

/// Clones one `p:pic`'s own complete byte span verbatim, substituting its
/// `p:cNvPr@id` for `new_cnvpr_id` (the identical mechanism
/// [`clone_shape_with_new_id`] already established one function above --
/// `p:nvPicPr`/`p:cNvPr` sit in the same "first element child of the
/// first element child" position `CT_PictureNonVisual`/
/// `CT_ShapeNonVisual` alike both fix) and, when `new_embed_rid` is
/// `Some`, ALSO substituting `p:blipFill/a:blip@r:embed` for that freshly
/// minted relationship id -- see
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own doc comment for
/// exactly when a caller passes `Some` (a real, resolvable prior
/// relationship row this crate can clone) vs. `None` (no `a:blip@r:embed`
/// at all, or one that does not resolve in the part's own `.rels` file --
/// nothing real to mint from, so the clone keeps the ORIGINAL, unchanged
/// id, exactly like every other untouched byte in its own span).
///
/// **Every other byte of the picture -- `p:cNvPicPr`/`p:nvPr`,
/// `p:blipFill`'s own `@cstate`/`a:grayscl`/`a:srcRect`/fill-mode
/// children, `p:spPr`, `p:style`, everything -- is reproduced byte-for-
/// byte from the original, whether or not `new_embed_rid` is `Some`.**
/// The `r:embed` rewrite reuses [`build_start_tag_with_replaced_attr`]
/// against `a:blip`'s own attribute list directly, so `a:blip`'s other
/// attributes (`cstate`, …) and children (`a:grayscl`, …) survive
/// untouched, the same "substitute exactly one attribute, keep everything
/// else" contract [`build_cnvpr_start_tag`] already keeps for `p:cNvPr`.
///
/// **Honest limitation, stated plainly**: the `r:embed` lookup matches the
/// literal attribute name bytes `r:embed` -- the conventional
/// `xmlns:r="…/relationships"` prefix binding every real `corpus/
/// 00_smoke/*.pptx` fixture and this crate's own [`build_hlink_click_bytes`]
/// already assume elsewhere in this exact module, not a full namespace-
/// aware resolution the way [`crate::lift::mine_blip_rels`]'s own READ-side
/// lookup performs. A `p:pic` whose `a:blip` binds the relationships
/// namespace to some OTHER prefix would have its `r:embed`-shaped
/// attribute reproduced untouched (not rewritten) rather than mis-rewritten
/// -- inert on the rare adversarial input this could ever matter for, not
/// silently wrong, but real enough to name rather than silently assume
/// away.
///
/// `None` only when [`first_element_child`] fails to reach a real
/// `p:cNvPr` start tag, or (only when `new_embed_rid` is `Some`)
/// [`second_element_child`]/[`first_element_child`] fail to reach a real
/// `a:blip` start tag under `p:blipFill` -- the same honest,
/// adversarial-input-only limitation [`clone_shape_with_new_id`]'s own
/// doc comment already states for `p:cNvPr`; never expected against a
/// picture the model already typed as [`ShapeNode::Picture`] with a
/// mined `image_rel` in the first place.
pub(crate) fn clone_picture_with_new_id(
    tree: &RawTree,
    picture: &Picture,
    new_cnvpr_id: u32,
    new_embed_rid: Option<&str>,
) -> Option<Vec<u8>> {
    let nv_node = first_element_child(tree, picture.at.node)?;
    let cnvpr_node = first_element_child(tree, nv_node)?;

    let cnvpr_start_tag = build_cnvpr_start_tag(tree, cnvpr_node, new_cnvpr_id);
    let cnvpr_content = original_run_props_content(tree, cnvpr_node);
    let new_cnvpr_bytes = wrap_run_props(tree, cnvpr_node, &cnvpr_start_tag, &cnvpr_content);

    let pic_span = tree.node(picture.at.node).span;
    let cnvpr_span = tree.node(cnvpr_node).span;

    let Some(fresh_rid) = new_embed_rid else {
        // Single splice -- p:cNvPr@id alone, exactly clone_shape_with_new_id's
        // own one-splice shape.
        let before = tree.bytes(Span {
            start: pic_span.start,
            end: cnvpr_span.start,
        });
        let after = tree.bytes(Span {
            start: cnvpr_span.end,
            end: pic_span.end,
        });
        let mut out = Vec::with_capacity(before.len() + new_cnvpr_bytes.len() + after.len());
        out.extend_from_slice(before);
        out.extend_from_slice(&new_cnvpr_bytes);
        out.extend_from_slice(after);
        return Some(out);
    };

    // Two independent splices this round -- p:cNvPr@id (under p:nvPicPr,
    // p:pic's own FIRST child) and a:blip@r:embed (under p:blipFill,
    // p:pic's own SECOND child) -- p:cNvPr always precedes a:blip in
    // document order, so the final byte layout is a fixed five-way
    // concatenation: before-cnvpr / new-cnvpr / between / new-blip /
    // after-blip.
    let blip_fill_node = second_element_child(tree, picture.at.node)?;
    let blip_node = first_element_child(tree, blip_fill_node)?;

    let blip_start_tag =
        build_start_tag_with_replaced_attr(tree, blip_node, b"r:embed", fresh_rid.as_bytes());
    let blip_content = original_run_props_content(tree, blip_node);
    let new_blip_bytes = wrap_run_props(tree, blip_node, &blip_start_tag, &blip_content);

    let blip_span = tree.node(blip_node).span;

    let before_cnvpr = tree.bytes(Span {
        start: pic_span.start,
        end: cnvpr_span.start,
    });
    let between = tree.bytes(Span {
        start: cnvpr_span.end,
        end: blip_span.start,
    });
    let after_blip = tree.bytes(Span {
        start: blip_span.end,
        end: pic_span.end,
    });

    let mut out = Vec::with_capacity(
        before_cnvpr.len()
            + new_cnvpr_bytes.len()
            + between.len()
            + new_blip_bytes.len()
            + after_blip.len(),
    );
    out.extend_from_slice(before_cnvpr);
    out.extend_from_slice(&new_cnvpr_bytes);
    out.extend_from_slice(between);
    out.extend_from_slice(&new_blip_bytes);
    out.extend_from_slice(after_blip);
    Some(out)
}

/// Clones one `p:graphicFrame`'s own complete byte span verbatim,
/// substituting only its `p:cNvPr@id` attribute for `new_cnvpr_id` --
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own `p:graphicFrame`
/// arm, this slice's own addition alongside the pre-existing `p:sp`/
/// `p:cxnSp`/`p:pic` targets. `p:nvGraphicFramePr`/`p:cNvPr` sit in the
/// identical "first element child of the first element child" position
/// `CT_GraphicalObjectFrame`'s own fixed sequence gives
/// (`p:nvGraphicFramePr` unconditionally first; `p:cNvPr`
/// unconditionally `CT_GraphicalObjectFrameNonVisual`'s own first child,
/// ahead of `p:cNvGraphicFramePr`/`p:nvPr`) -- the same shape
/// [`first_element_child`]'s own doc comment already leans on for
/// `p:cNvPr` under `p:sp`/`p:pic` alike -- so this reuses the exact SAME
/// single-splice mechanism [`clone_shape_with_new_id`] already
/// established two functions above, just against a [`GraphicFrame`]
/// rather than a [`Shape`]. A dedicated function rather than
/// generalizing [`clone_shape_with_new_id`] itself over a bare node
/// index: this module's own established precedent is one small clone fn
/// per shape KIND ([`clone_shape_with_new_id`] for `p:sp`/`p:cxnSp`,
/// [`clone_picture_with_new_id`] for `p:pic`), each typed to its own
/// caller's actual [`ShapeNode`] variant rather than one generalized
/// helper every caller threads a raw index through.
///
/// **No second splice, unlike [`clone_picture_with_new_id`].** A
/// `p:graphicFrame` mints no relationship of its own here -- its
/// internals (`a:graphic/a:graphicData`, including whatever `r:id`s a
/// chart/SmartArt/OLE payload nests inside it) stay entirely
/// bag-preserved and untouched, reproduced byte-for-byte exactly like
/// `p:pic`'s own `p:blipFill` is when `new_embed_rid` is `None` -- see
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own doc comment for
/// why a `p:graphicFrame` target never touches a `.rels` file at all
/// (unlike `p:pic`'s own single, well-precedented `a:blip@r:embed` case,
/// a graphic frame's relationship shape varies per kind with no single
/// well-defined extraction this crate's own P0 subset types -- so this
/// primitive does not attempt one, the same "clone verbatim, mint
/// nothing you cannot name" posture as every other unaddressed child).
///
/// `None` only when [`first_element_child`] fails to reach a real
/// `p:cNvPr` start tag at all -- the same honest, adversarial-input-only
/// limitation [`clone_shape_with_new_id`]'s own doc comment states; never
/// expected against a frame the model already typed as
/// [`ShapeNode::GraphicFrame`].
pub(crate) fn clone_graphic_frame_with_new_id(
    tree: &RawTree,
    frame: &GraphicFrame,
    new_cnvpr_id: u32,
) -> Option<Vec<u8>> {
    let nv_node = first_element_child(tree, frame.at.node)?;
    let cnvpr_node = first_element_child(tree, nv_node)?;

    let start_tag = build_cnvpr_start_tag(tree, cnvpr_node, new_cnvpr_id);
    let content = original_run_props_content(tree, cnvpr_node);
    let new_cnvpr_bytes = wrap_run_props(tree, cnvpr_node, &start_tag, &content);

    let frame_span = tree.node(frame.at.node).span;
    let cnvpr_span = tree.node(cnvpr_node).span;
    let before = tree.bytes(Span {
        start: frame_span.start,
        end: cnvpr_span.start,
    });
    let after = tree.bytes(Span {
        start: cnvpr_span.end,
        end: frame_span.end,
    });

    let mut out = Vec::with_capacity(before.len() + new_cnvpr_bytes.len() + after.len());
    out.extend_from_slice(before);
    out.extend_from_slice(&new_cnvpr_bytes);
    out.extend_from_slice(after);
    Some(out)
}

/// `p:spTree` (duplicate-insert path): every existing top-level shape,
/// wrapped verbatim in original document order, plus `new_shape_bytes`
/// (the already-cloned sibling, one of [`clone_shape_with_new_id`]'s/
/// [`clone_picture_with_new_id`]'s/[`clone_graphic_frame_with_new_id`]'s
/// own output, matching whichever kind `shape_id` resolved to) inserted
/// immediately after the ORIGINAL element identified by `shape_id` --
/// `ordinal: None` on the inserted [`RawTypedChild`] ("new children never
/// attract anchors", the same shape
/// [`emit_sp_tree_with_appended_shape`]'s own single `items.push` already
/// uses); the difference here is ARRAY POSITION, not the ordinal value
/// itself -- [`emit_children`] emits typed children in exactly the array
/// order it is handed (its own doc comment: "typed children in model
/// order"), so inserting the clone right after the original's own array
/// entry, rather than always at the very end, is what actually makes it
/// land as the original's own next sibling in the output bytes.
///
/// **v1 scope boundary** (see
/// [`crate::edit::duplicate_shape_and_reserialize`]'s own doc comment):
/// TOP-LEVEL `p:sp`/`p:cxnSp`/`p:pic`/`p:graphicFrame` only, as of the
/// slice that added `p:graphicFrame` alongside the pre-existing three --
/// this function never looks inside any `p:grpSp` at all, so a `shape_id`
/// that only resolves nested inside a group (or to a `p:grpSp` itself,
/// top-level or not -- still open, see that function's own doc comment)
/// is `None` here, exactly like "not found".
///
/// `None` when `shape_id` does not resolve to a top-level `Shape`/
/// `Connector`/`Picture`/`GraphicFrame` node.
fn emit_sp_tree_with_duplicated_shape(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    new_shape_bytes: Vec<u8>,
) -> Option<Vec<u8>> {
    let after = shape_tree.shapes.iter().position(|node| {
        matches!(node, ShapeNode::Shape(s) | ShapeNode::Connector(s) if s.id == shape_id)
            || matches!(node, ShapeNode::Picture(p) if p.id == shape_id)
            || matches!(node, ShapeNode::GraphicFrame(gf) if gf.id == shape_id)
    })?;
    let mut items: Vec<RawTypedChild> = shape_tree
        .shapes
        .iter()
        .map(|node| raw_typed(tree, node.at()))
        .collect();
    items.insert(
        after + 1,
        RawTypedChild {
            ordinal: None,
            bytes: new_shape_bytes,
        },
    );
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// The duplicate path's own top-level entry point -- the sibling of
/// [`emit_edited_part`]/[`emit_part_with_appended_shape`]/
/// [`emit_part_with_deleted_shape`] this module's own top-of-file doc
/// comment and [`crate::edit::duplicate_shape_and_reserialize`]'s own doc
/// comment both promise: the SAME 3-level wrap-up (`p:spTree` ->
/// `p:cSld` -> the root `p:sld` element) every other top-level entry
/// point in this module already performs, calling
/// [`emit_sp_tree_with_duplicated_shape`] at the bottom.
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same caller invariant every other top-level entry point in
/// this module already states. `None` exactly when
/// [`emit_sp_tree_with_duplicated_shape`] itself returns `None`.
pub fn emit_part_with_duplicated_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    new_shape_bytes: Vec<u8>,
) -> Option<Vec<u8>> {
    let sp_tree_bytes =
        emit_sp_tree_with_duplicated_shape(tree, &lifted.tree, shape_id, new_shape_bytes)?;
    let csld_items = csld_typed_items(tree, lifted, sp_tree_bytes);
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as
    // emit_edited_part's own tail -- see that function's own doc comment
    // for the full SPEC-03 IO-REQ-7 citation; applied identically here,
    // not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    Some(out)
}

// ---------------------------------------------------------- background path

/// Synthesize `p:bgPr`'s own complete bytes (ECMA-376 `CT_BackgroundProperties`)
/// for [`crate::edit::set_slide_background_and_reserialize`] -- the
/// slide-background counterpart of [`synthesize_new_shape_xml`]'s own
/// "hand-synthesize fresh bytes, no source span to slice" posture (this
/// module's own top-of-file doc comment: every OTHER emit function here
/// re-slices an EXISTING `tree.node()` span; a slide background's own
/// fill choice, like a freshly-created shape, has no typed sub-model this
/// crate lifts to mutate through, so its replacement bytes are built
/// fresh instead).
///
/// The v1 write surface ([`crate::edit::SlideBackgroundEdit`]) only ever
/// produces one of TWO minimal, complete `EG_FillProperties` choices:
/// `rgb_hex: Some(hex)` writes `<a:solidFill><a:srgbClr val="{hex}"/></a:solidFill>`
/// -- the identical `a:solidFill`/`a:srgbClr` byte shape [`emit_run_props`]
/// already writes for a run's own color, one tree level up (`hex` is
/// assumed already validated/normalized to six uppercase hex digits by
/// the caller, `crate::edit::parse_rgb_hex`'s own contract, so this
/// function does no validation of its own); `rgb_hex: None` writes a bare
/// `<a:noFill/>` (ECMA `CT_NoFillProperties`, itself empty). Never
/// `a:gradFill`/`a:blipFill`/`a:pattFill`, and never `p:bgPr`'s own
/// optional `a:effectLst`/`a:effectDag` children or `@shadeToTitle`
/// attribute (all omitted entirely -- ECMA marks every one of them
/// `minOccurs="0"`/optional, so omitting them is valid, not lossy,
/// against a freshly-written background) -- the same "no fill or line
/// color/width" v1 simplicity precedent
/// [`crate::edit::add_shape_and_reserialize`]'s own "Scope, precisely"
/// section already sets for a freshly-created shape's own `p:spPr`.
pub(crate) fn synthesize_bg_pr_xml(rgb_hex: Option<&str>) -> Vec<u8> {
    match rgb_hex {
        Some(hex) => {
            format!(r#"<p:bgPr><a:solidFill><a:srgbClr val="{hex}"/></a:solidFill></p:bgPr>"#)
                .into_bytes()
        }
        None => b"<p:bgPr><a:noFill/></p:bgPr>".to_vec(),
    }
}

/// The slide-background write path's own top-level entry point --
/// [`crate::edit::set_slide_background_and_reserialize`]'s own doc
/// comment promises a `p:cSld`-level sibling of [`emit_edited_part`]/
/// [`emit_part_with_appended_shape`]/[`emit_part_with_reordered_shape`]:
/// unlike every other entry point in this module (which all reach INTO
/// `p:spTree`, this crate's every other write primitive's own shared
/// target), this is the first to touch `p:cSld`'s OWN direct children
/// instead -- `p:bg` (ECMA `CT_Background`), a SIBLING of `p:spTree`, not
/// a descendant of it (see [`crate::tree::LiftedPart::bg`]'s own doc
/// comment).
///
/// **Infallible**, the same "no `Option`-failure case" reasoning
/// [`emit_part_with_appended_shape`]'s own doc comment already gives, for
/// a related but distinct reason: `p:bg`'s presence and identity are
/// already fully known from `lifted.bg` (captured once, at LIFT time, by
/// [`crate::lift::lift_part`] itself, per that field's own doc comment)
/// -- unlike a shape/run edit, which must re-resolve `shape_id` through a
/// fresh recursive walk at EMIT time and can therefore (in an
/// unreachable-in-practice, caller-invariant-violation case) fail to
/// re-find what mutation time already found, this path never re-searches
/// `tree` for anything at all: `lifted.bg`'s own `Some`/`None` state IS
/// the complete answer to "does `p:bg` already exist", carried forward
/// unchanged from lift time to this call, with nothing in between that
/// could invalidate it.
///
/// Two cases, mirroring [`emit_sp_pr`]'s own pre-existing-vs-fresh-`a:xfrm`
/// split one level down:
///
/// **`lifted.bg` is `Some` (a `p:bg` already exists)**: [`wrap_element`]
/// reuses `p:bg`'s own original start/end tag bytes verbatim -- so
/// `@showMasterBg`, if authored, round-trips untouched, the same "no
/// ancestor's own attributes are ever touched by this module" principle
/// [`wrap_element`]'s own doc comment already states, applied here to the
/// element whose CONTENT (not attributes) this call replaces -- with its
/// ENTIRE content (whichever of `p:bgPr`/`p:bgRef` was there before, plus
/// anything else, though ECMA's own `CT_Background` choice group allows
/// nothing else) replaced wholesale by `new_bg_pr_bytes`. Deliberately a
/// wholesale content replacement, not a merge: ECMA's own
/// `EG_BackgroundProperties`/`CT_Background` choice group means "the
/// slide has a solid/no-fill background now" is never expressible as a
/// partial edit of whatever fill (or `p:bgRef`) was there before -- see
/// [`crate::edit::SlideBackgroundEdit::None`]'s own doc comment for the
/// `p:bgRef`-removal case this covers.
///
/// **`lifted.bg` is `None` (no `p:bg` at all yet)**: mirrors
/// [`emit_sp_pr`]'s own fresh-`a:xfrm`-insert bypass exactly, one level up
/// the tree -- the generic [`merged_content`]/[`xenon_xml::emit::emit_children`]
/// anchor merge cannot place a freshly-inserted (`ordinal: None`) typed
/// child BEFORE `p:spTree`'s own `AtStart`-anchored bag content (every
/// real `p:cSld` bag entry that predates this call was captured against a
/// world where `p:spTree` was the ONLY typed child at ordinal 0 -- see
/// [`crate::lift::lift_part`]'s own doc comment on this), so this
/// function bypasses that merge for exactly this one case: a fresh
/// `<p:bg><p:bgPr>...</p:bgPr></p:bg>` (ECMA requires `p:bg`, when
/// present, to be `p:cSld`'s own FIRST child, before `p:spTree` --
/// `CT_CommonSlideData`'s fixed sequence `bg?, spTree, custDataLst?,
/// controls?, extLst?`) is prepended directly, ahead of `p:spTree` and
/// `p:cSld`'s own original untyped content replayed verbatim in its own
/// original order via [`merged_content`] called with `p:spTree` as the
/// merge's only typed item -- there is nothing else to merge it against,
/// since (with no `p:bg` present) `p:spTree` was, and remains, `p:cSld`'s
/// only OTHER typed child, at the same ordinal 0 it always had.
pub fn emit_part_with_bg(tree: &RawTree, lifted: &LiftedPart, new_bg_pr_bytes: Vec<u8>) -> Vec<u8> {
    let sp_tree_item = RawTypedChild {
        ordinal: Some(lifted.tree.at.ordinal),
        bytes: raw_bytes(tree, lifted.tree.at.node),
    };

    let csld_bytes = match lifted.bg {
        Some(bg_ref) => {
            let bg_bytes = wrap_element(tree, bg_ref.node, &new_bg_pr_bytes);
            let mut items = vec![
                RawTypedChild {
                    ordinal: Some(bg_ref.ordinal),
                    bytes: bg_bytes,
                },
                sp_tree_item,
            ];
            items.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));
            wrap_element(
                tree,
                lifted.csld.node,
                &merged_content(&items, &lifted.csld_unknown),
            )
        }
        None => {
            let mut content =
                Vec::with_capacity(new_bg_pr_bytes.len() + "<p:bg></p:bg>".len() + 64);
            content.extend_from_slice(b"<p:bg>");
            content.extend_from_slice(&new_bg_pr_bytes);
            content.extend_from_slice(b"</p:bg>");
            let sp_tree_only = [sp_tree_item];
            content.extend_from_slice(&merged_content(&sp_tree_only, &lifted.csld_unknown));
            wrap_element(tree, lifted.csld.node, &content)
        }
    };

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as
    // emit_edited_part's own tail -- see that function's own doc comment
    // for the full SPEC-03 IO-REQ-7 citation; applied identically here,
    // not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    out
}

// ----------------------------------------------------------- run-list path

/// One paragraph-level, run-LIST-structural edit -- insert a fresh run at
/// a splice position, or exclude an existing run from the rebuilt list
/// entirely. See this module's own top-of-file doc comment ("This
/// module's own run-list-structural path") for why this is deliberately
/// its own small enum, threaded by reference through its own wholly
/// parallel descent, rather than two more [`EditKind`] variants. Neither
/// variant here ever recurses into an EXISTING run's own content the way
/// [`RunEdit::Style`]/[`RunEdit::Text`] always do via [`emit_run`] --
/// [`RunOp::Insert`] has no existing run to recurse into at all (its own
/// `run_bytes` are already-complete, already-escaped source with no
/// [`crate::tree::Run`] model object behind them --
/// [`synthesize_new_run_xml`]'s own doc comment); [`RunOp::Delete`]'s
/// whole point is that its target run's own bytes are never read, only
/// its ABSENCE from the rebuilt list.
#[derive(Debug, Clone)]
pub enum RunOp {
    /// Splice `run_bytes` in at `at_run_index` among the paragraph's own
    /// runs, `0..=runs.len()` splice semantics (already validated by
    /// [`crate::edit::insert_run_and_reserialize`] before this variant is
    /// ever constructed).
    Insert {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// Splice position among the paragraph's own runs.
        at_run_index: u32,
        /// The new run's own complete, already-escaped source bytes
        /// (`<a:r><a:rPr/><a:t>...</a:t></a:r>`, [`synthesize_new_run_xml`]).
        run_bytes: Vec<u8>,
    },
    /// Exclude the run at `run_index` from the rebuilt list entirely,
    /// `0..runs.len()` (already validated by
    /// [`crate::edit::delete_run_and_reserialize`] before this variant is
    /// ever constructed).
    /// Replace the run at `run_index` with two: `left_bytes` in its place
    /// and `right_bytes` straight after it. Both are the original run
    /// re-emitted with part of its text ([`clone_run_with_text`]), so they
    /// carry its `a:rPr` and everything else it held, byte for byte.
    Split {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// The run's index within that paragraph.
        run_index: u32,
        /// The run with the text before the split point.
        left_bytes: Vec<u8>,
        /// The run with the text from the split point on.
        right_bytes: Vec<u8>,
    },
    Delete {
        /// The target paragraph's index within the shape's `p:txBody`.
        paragraph_index: u32,
        /// The run's index within that paragraph.
        run_index: u32,
    },
}

impl RunOp {
    /// The target paragraph's index within the shape's `p:txBody` --
    /// common to both variants, read once by [`emit_txbody_run_op`] to
    /// locate the one paragraph this op recurses into.
    fn paragraph_index(&self) -> u32 {
        match self {
            RunOp::Insert {
                paragraph_index, ..
            }
            | RunOp::Split {
                paragraph_index, ..
            }
            | RunOp::Delete {
                paragraph_index, ..
            } => *paragraph_index,
        }
    }
}

/// Append `run_bytes` after every existing run in `para` -- the one
/// splice position [`emit_paragraph_run_op`]'s own generic branch cannot
/// use [`merged_content`]'s ordinary anchor merge for directly, and so
/// bypasses it -- see this module's own top-of-file doc comment
/// ("Insertion needs one narrow, real fix") for the full "why the generic
/// merge cannot place it" reasoning, mirroring [`emit_sp_pr`]'s own
/// established bypass for the structurally symmetric problem one level up
/// (a freshly-inserted `a:xfrm` needing to land BEFORE `p:spPr`'s own
/// `AtStart` bag content, that function's own doc comment).
///
/// Every bag entry anchored to the paragraph's own PRIOR trailing edge --
/// [`Anchor::AfterTyped`] whichever of the last run's or `a:pPr`'s own
/// captured ordinal is highest, or [`Anchor::AtStart`]/[`Anchor::AtEnd`]
/// when the paragraph had no typed children at all before this insert --
/// is pulled OUT of the bag handed to [`merged_content`] and instead
/// appended, byte-for-byte, in its own original recorded relative order,
/// AFTER `run_bytes`. Every OTHER bag entry (anchored to some EARLIER
/// typed sibling; realistically none, since ECMA's own `CT_TextParagraph`
/// sequence (`pPr?, (br|fld|r)*, endParaRPr?`) admits nothing else
/// between two runs or between `a:pPr` and the first run, but handled
/// generally rather than assumed) still merges through [`merged_content`]
/// exactly as before, untouched.
fn emit_paragraph_with_appended_run(
    tree: &RawTree,
    para: &Paragraph,
    run_bytes: &[u8],
) -> Option<Vec<u8>> {
    let tail_ordinal = para
        .runs
        .last()
        .map(|r| r.at.ordinal)
        .or_else(|| para.props.as_ref().map(|p| p.at.ordinal));

    let mut retained = UnknownBag::new();
    let mut trailing: Vec<u8> = Vec::new();
    for entry in para.unknown.entries() {
        let is_trailing = match (entry.anchor, tail_ordinal) {
            (Anchor::AfterTyped(k), Some(t)) => k == t,
            (Anchor::AtStart, None) => true,
            (Anchor::AtEnd, _) => true,
            _ => false,
        };
        if is_trailing {
            trailing.extend_from_slice(&entry.bytes);
        } else {
            retained.push(entry.anchor, entry.bytes.clone());
        }
    }

    let mut items = Vec::with_capacity(para.runs.len() + 2);
    if let Some(props) = &para.props {
        items.push(raw_typed(tree, props.at));
    }
    for run in &para.runs {
        items.push(raw_typed(tree, run.at));
    }
    items.push(RawTypedChild {
        ordinal: None,
        bytes: run_bytes.to_vec(),
    });

    let mut content = merged_content(&items, &retained);
    content.extend_from_slice(&trailing);

    Some(wrap_element(tree, para.at.node, &content))
}

/// `a:p`, run-list-structural leaf: [`RunOp::Insert`] splices a fresh run
/// in at a position (bypassing the generic merge via
/// [`emit_paragraph_with_appended_run`] for the one splice position that
/// needs it, `at_run_index == para.runs.len()`); [`RunOp::Delete`]
/// excludes an existing run entirely, relying on
/// [`xenon_xml::emit::emit_children`]'s own anchor-degradation rule
/// unaided (this module's own top-of-file doc comment: "Deletion needs no
/// special-casing"). `None` when `op`'s own position/index does not
/// resolve against `para.runs` (an out-of-range splice position for
/// `Insert`, or an out-of-range index for `Delete`) -- a caller-invariant
/// safety net in practice ([`crate::edit::insert_run_and_reserialize`]/
/// [`crate::edit::delete_run_and_reserialize`] both validate this same
/// bound before ever constructing `op`), not an expected path, the same
/// REL-REQ-5 "total, not panicking" posture every other leaf in this
/// module already takes.
fn emit_paragraph_run_op(tree: &RawTree, para: &Paragraph, op: &RunOp) -> Option<Vec<u8>> {
    match op {
        RunOp::Split {
            run_index,
            left_bytes,
            right_bytes,
            ..
        } => {
            let run_index = *run_index as usize;
            if run_index >= para.runs.len() {
                return None;
            }
            let mut items = Vec::with_capacity(para.runs.len() + 2);
            if let Some(props) = &para.props {
                items.push(raw_typed(tree, props.at));
            }
            for (idx, run) in para.runs.iter().enumerate() {
                if idx == run_index {
                    // The first half keeps the original's place in the
                    // paragraph; the second is new and follows it directly.
                    items.push(RawTypedChild {
                        ordinal: Some(run.at.ordinal),
                        bytes: left_bytes.clone(),
                    });
                    items.push(RawTypedChild {
                        ordinal: None,
                        bytes: right_bytes.clone(),
                    });
                } else {
                    items.push(raw_typed(tree, run.at));
                }
            }
            Some(wrap_element(
                tree,
                para.at.node,
                &merged_content(&items, &para.unknown),
            ))
        }
        RunOp::Delete { run_index, .. } => {
            let run_index = *run_index as usize;
            if run_index >= para.runs.len() {
                return None;
            }
            let mut items = Vec::with_capacity(para.runs.len());
            if let Some(props) = &para.props {
                items.push(raw_typed(tree, props.at));
            }
            for (idx, run) in para.runs.iter().enumerate() {
                if idx != run_index {
                    items.push(raw_typed(tree, run.at));
                }
            }
            Some(wrap_element(
                tree,
                para.at.node,
                &merged_content(&items, &para.unknown),
            ))
        }
        RunOp::Insert {
            at_run_index,
            run_bytes,
            ..
        } => {
            let at_run_index = *at_run_index as usize;
            if at_run_index > para.runs.len() {
                return None;
            }
            if at_run_index == para.runs.len() {
                return emit_paragraph_with_appended_run(tree, para, run_bytes);
            }
            let mut items = Vec::with_capacity(para.runs.len() + 2);
            if let Some(props) = &para.props {
                items.push(raw_typed(tree, props.at));
            }
            for (idx, run) in para.runs.iter().enumerate() {
                if idx == at_run_index {
                    items.push(RawTypedChild {
                        ordinal: None,
                        bytes: run_bytes.clone(),
                    });
                }
                items.push(raw_typed(tree, run.at));
            }
            Some(wrap_element(
                tree,
                para.at.node,
                &merged_content(&items, &para.unknown),
            ))
        }
    }
}

/// `p:txBody`, run-list-structural leaf's own parent: locates the one
/// paragraph `op.paragraph_index()` names and recurses into it via
/// [`emit_paragraph_run_op`]; every other paragraph, and `a:bodyPr` when
/// present, wrapped verbatim -- mirrors [`emit_txbody`]'s own exact
/// structure one level up.
fn emit_txbody_run_op(tree: &RawTree, body: &TextBody, op: &RunOp) -> Option<Vec<u8>> {
    let paragraph_index = op.paragraph_index();
    let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    let mut found = false;
    for (idx, para) in body.paragraphs.iter().enumerate() {
        if !found && idx as u32 == paragraph_index {
            found = true;
            let bytes = emit_paragraph_run_op(tree, para, op)?;
            items.push(RawTypedChild {
                ordinal: Some(para.at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, para.at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        body.at.node,
        &merged_content(&items, &body.unknown),
    ))
}

/// `p:sp` / `p:cxnSp` (mirrors [`emit_shape`]'s own extraction one level
/// up): `p:spPr` verbatim, `p:txBody` recursed via [`emit_txbody_run_op`].
/// `None` for every other [`ShapeNode`] variant -- a `p:pic`/`p:grpSp`/
/// `p:graphicFrame` has no `p:txBody`, so no paragraph/run identity can
/// resolve inside one, the same scope [`emit_shape`] already establishes
/// for a run-level edit.
fn emit_shape_run_op(tree: &RawTree, node: &ShapeNode, op: &RunOp) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        ShapeNode::Picture(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => return None,
    };
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody_run_op(tree, body, op)?;
    items.push(RawTypedChild {
        ordinal: Some(body.at.ordinal),
        bytes: body_bytes,
    });
    Some(wrap_element(
        tree,
        shape.at.node,
        &merged_content(&items, &shape.unknown),
    ))
}

/// `p:grpSp`, run-list-structural path -- mirrors [`emit_group`]'s own
/// exact structure (including reusing [`shape_or_subtree_contains`]
/// unchanged), genuinely recursive through nested groups exactly as
/// [`emit_group`]'s own doc comment already establishes for its own edit
/// kinds.
fn emit_group_run_op(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
    op: &RunOp,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len() + 1);
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        items.push(raw_typed(tree, grp_sp_pr.at));
    }
    let mut found = false;
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            let bytes = match child {
                ShapeNode::Group(nested) => emit_group_run_op(tree, nested, shape_id, op)?,
                _ => emit_shape_run_op(tree, child, op)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(child.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, child.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        group.at.node,
        &merged_content(&items, &group.unknown),
    ))
}

/// `p:spTree`, run-list-structural path -- mirrors [`emit_sp_tree`]'s own
/// exact structure (including reusing [`shape_or_subtree_contains`]
/// unchanged) one level up from [`emit_group_run_op`], the same
/// group-aware reach [`emit_sp_tree`]'s own doc comment already
/// establishes for its own edit kinds.
fn emit_sp_tree_run_op(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    op: &RunOp,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let bytes = match node {
                ShapeNode::Group(group) => emit_group_run_op(tree, group, shape_id, op)?,
                _ => emit_shape_run_op(tree, node, op)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// The run-list-structural path's own top-level entry point -- the same
/// 3-level `p:spTree` -> `p:cSld` -> root `p:sld` wrap-up
/// [`emit_edited_part`]/[`emit_part_with_appended_shape`] already
/// establish, calling [`emit_sp_tree_run_op`] at the bottom. `lifted`
/// must be the [`LiftedPart`] `lift_part` produced from `tree` itself,
/// same caller contract every sibling top-level entry point in this
/// module already states. `None` when `shape_id` does not resolve
/// anywhere in `lifted.tree`, or `op`'s own paragraph/run identity does
/// not resolve inside the shape once found -- see
/// [`emit_paragraph_run_op`]'s own doc comment for why this is a
/// caller-invariant safety net in practice.
pub fn emit_part_with_run_op(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    op: &RunOp,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = emit_sp_tree_run_op(tree, &lifted.tree, shape_id, op)?;
    let csld_items = csld_typed_items(tree, lifted, sp_tree_bytes);
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as
    // emit_edited_part's own tail -- see that function's own doc comment
    // for the full SPEC-03 IO-REQ-7 citation; applied identically here,
    // not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    Some(out)
}

/// **Every run this module synthesizes carries an empty `<a:rPr/>`**, and
/// that is load-bearing rather than cosmetic. `xenon_model::edit`'s
/// run-level mutate primitives require an `a:rPr` to write into
/// (`EditError::RunHasNoProperties`), so a run emitted without one could
/// have its text rewritten but could never be styled or given a
/// hyperlink -- text this engine created was, in practice, text this
/// engine could not format. An empty `a:rPr` is schema-legal
/// (`CT_TextCharacterProperties` has no required attribute or child) and
/// carries no direct formatting, so it means exactly what its absence
/// meant: inherit everything. The difference is that it can now be
/// edited.
///
/// Hand-synthesizes one brand-new `<a:r><a:rPr/><a:t>...</a:t></a:r>`'s complete
/// byte sequence -- [`crate::edit::insert_run_and_reserialize`]'s own
/// fresh content, with no source span to slice (same "genuinely new
/// bytes" posture [`synthesize_new_shape_xml`]'s own doc comment already
/// establishes one level up, for a whole shape rather than one run). No
/// `a:rPr` at all (ECMA `CT_RegularTextRun` makes it `minOccurs="0"` --
/// the task's own stated shape for this primitive, matching how
/// [`crate::edit::set_run_text_and_reserialize`]'s own [`RunEdit::Text`]/
/// [`TextEdit::Inserted`] arm already synthesizes a bare `<a:t>...</a:t>`
/// with no properties assumed either). `text` is escaped via
/// [`escape_text`] -- the identical TEXT-CONTENT escape rules
/// [`emit_run`]'s own [`RunEdit::Text`] arm already uses for the same
/// concern; always the expanded `<a:t>...</a:t>` form, even for empty
/// text, matching [`TextEdit::Inserted`]'s own established convention
/// rather than a self-closing `<a:t/>` shortcut.
///
/// Not checked here for XML-illegal control characters --
/// [`crate::edit::insert_run_and_reserialize`]'s own pre-flight
/// validation (`crate::edit::contains_illegal_xml_char`) already
/// rejects those before this function is ever reached, the same "reject
/// before writing anything" division of labor
/// [`synthesize_new_shape_xml`]'s own doc comment already establishes for
/// its own `text`/`name` fields.
pub(crate) fn synthesize_new_run_xml(text: &str) -> Vec<u8> {
    let escaped = escape_text(text);
    let mut out = Vec::with_capacity(escaped.len() + "<a:r><a:rPr/><a:t></a:t></a:r>".len());
    out.extend_from_slice(b"<a:r><a:rPr/><a:t>");
    out.extend_from_slice(escaped.as_bytes());
    out.extend_from_slice(b"</a:t></a:r>");
    out
}

// ----------------------------------------------------------- group/ungroup

/// Shared tail: wrap an already-built `p:spTree` content region up through
/// `p:cSld` to the part's own root element, preserving the part's own XML
/// declaration/prolog/epilog byte-for-byte (SPEC-03 IO-REQ-7's "declaration
/// as read" requirement) -- the exact wrap-up [`emit_edited_part`]/
/// [`emit_part_with_appended_shape`] each already perform inline; factored
/// out here, additively, once a further two call sites
/// ([`emit_part_with_new_group`]/[`emit_part_with_ungrouped_group`]) needed
/// the identical tail. The pre-existing functions are deliberately left
/// calling their own inline copies rather than rewritten to call this one
/// too -- this task's own discipline is a small, additive, minimal-diff
/// insertion, not a refactor of already-shipped, already-tested code paths
/// nobody asked to touch.
fn wrap_part_root(tree: &RawTree, lifted: &LiftedPart, sp_tree_bytes: Vec<u8>) -> Vec<u8> {
    let csld_items = csld_typed_items(tree, lifted, sp_tree_bytes);
    let csld_bytes = wrap_element(
        tree,
        lifted.csld.node,
        &merged_content(&csld_items, &lifted.csld_unknown),
    );

    let root_items = vec![RawTypedChild {
        ordinal: Some(lifted.csld.ordinal),
        bytes: csld_bytes,
    }];
    let root_element_bytes = wrap_element(
        tree,
        lifted.root_node,
        &merged_content(&root_items, &lifted.root_unknown),
    );

    // Same prolog/epilog XML-declaration preservation as emit_edited_part's
    // own tail -- see that function's own doc comment for the full
    // SPEC-03 IO-REQ-7 citation; applied identically here, not re-derived.
    let root_span = tree.node(lifted.root_node).span;
    let prolog = tree.bytes(Span {
        start: 0,
        end: root_span.start,
    });
    let epilog = tree.bytes(Span {
        start: root_span.end,
        end: tree.src().len(),
    });

    let mut out = Vec::with_capacity(prolog.len() + root_element_bytes.len() + epilog.len());
    out.extend_from_slice(prolog);
    out.extend_from_slice(&root_element_bytes);
    out.extend_from_slice(epilog);
    out
}

/// Hand-synthesizes one brand-new `<p:grpSp>...</p:grpSp>` element's
/// complete byte sequence from scratch for
/// [`crate::edit::group_shapes_and_reserialize`] -- the group-level
/// counterpart of [`synthesize_new_shape_xml`] (this module's own doc
/// comment: "genuinely new bytes with no prior source span to slice").
///
/// ECMA-376 `CT_GroupShape`'s own child order (`p:nvGrpSpPr`, `p:grpSpPr`,
/// then `(EG_ShapeGroupElements)*`) is followed exactly: within
/// `p:nvGrpSpPr`, `p:cNvPr`/`p:cNvGrpSpPr`/`p:nvPr`, in that order
/// (`CT_GroupShapeNonVisual`, mirroring `CT_ShapeNonVisual`'s own
/// `p:cNvPr`/`p:cNvSpPr`/`p:nvPr` sequence [`synthesize_new_shape_xml`]
/// already follows one level down); within `p:grpSpPr`, a single `a:xfrm`
/// carrying, in ECMA `CT_GroupTransform2D`'s own fixed sequence, `a:off`,
/// `a:ext`, `a:chOff`, `a:chExt` -- `chOff`/`chExt` given the SAME numeric
/// values as `off`/`ext` (this module's own doc comment: the identity-
/// remap convention that keeps every moved child's own untouched `a:off`/
/// `a:ext` resolving to the same absolute position it had before
/// grouping, for ANY positive `ext`, without touching a single child xfrm
/// value). `children_bytes` -- each target's own original element span,
/// already gathered by the caller in original document order
/// ([`emit_sp_tree_with_group`]'s own doc comment) -- are spliced in
/// verbatim after `p:grpSpPr`, in the order given.
fn synthesize_new_group_xml(
    cnvpr_id: u32,
    name: &str,
    off: (i64, i64),
    ext: (i64, i64),
    children_bytes: &[Vec<u8>],
) -> Vec<u8> {
    let children_len: usize = children_bytes.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(256 + name.len() + children_len);
    out.extend_from_slice(b"<p:grpSp><p:nvGrpSpPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", escape_attr_value(name).as_bytes());
    out.extend_from_slice(b"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:ext");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:chOff");
    push_attr(&mut out, b"x", off.0.to_string().as_bytes());
    push_attr(&mut out, b"y", off.1.to_string().as_bytes());
    out.extend_from_slice(b"/><a:chExt");
    push_attr(&mut out, b"cx", ext.0.to_string().as_bytes());
    push_attr(&mut out, b"cy", ext.1.to_string().as_bytes());
    out.extend_from_slice(b"/></a:xfrm></p:grpSpPr>");
    for child in children_bytes {
        out.extend_from_slice(child);
    }
    out.extend_from_slice(b"</p:grpSp>");
    out
}

/// `p:spTree` (group-creation path): every existing top-level shape NOT
/// among `target_ids` wrapped verbatim in original document order; every
/// shape IN `target_ids` either becomes the anchor point for a freshly-
/// synthesized `p:grpSp` (the FIRST one encountered, in document order --
/// [`crate::edit::group_shapes_and_reserialize`]'s own "at the position of
/// the earliest target" contract) or is omitted entirely (every
/// subsequent one) -- [`emit_children`]'s own documented deletion
/// projection (its own doc comment: "an entry anchored to a deleted
/// sibling joins the flush point of the nearest surviving predecessor")
/// handles any bag content anchored to an omitted target gracefully, for
/// free, the same mechanism [`crate::edit::group_shapes_and_reserialize`]'s
/// own doc comment leans on rather than re-deriving.
///
/// `None` when the number of `target_ids` actually found among
/// `shape_tree.shapes` does not match `target_ids.len()` -- a
/// caller-invariant violation (every id here was already confirmed to
/// resolve to a distinct top-level node during
/// [`crate::edit::group_shapes_and_reserialize`]'s own validation pass),
/// never expected to fire; reported rather than panicked (REL-REQ-5).
#[allow(clippy::too_many_arguments)]
fn emit_sp_tree_with_group(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    target_ids: &[ObjectId],
    cnvpr_id: u32,
    name: &str,
    off: (i64, i64),
    ext: (i64, i64),
) -> Option<Vec<u8>> {
    let mut children_bytes: Vec<Vec<u8>> = Vec::with_capacity(target_ids.len());
    for node in &shape_tree.shapes {
        if target_ids.contains(&node.id()) {
            children_bytes.push(raw_bytes(tree, node.at().node));
        }
    }
    if children_bytes.len() != target_ids.len() {
        return None;
    }
    let new_group_bytes = synthesize_new_group_xml(cnvpr_id, name, off, ext, &children_bytes);

    let mut items: Vec<RawTypedChild> = Vec::with_capacity(shape_tree.shapes.len());
    let mut pending_group = Some(new_group_bytes);
    for node in &shape_tree.shapes {
        let at = node.at();
        if target_ids.contains(&node.id()) {
            if let Some(bytes) = pending_group.take() {
                items.push(RawTypedChild {
                    ordinal: Some(at.ordinal),
                    bytes,
                });
            }
        } else {
            items.push(raw_typed(tree, at));
        }
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// The group-creation path's own top-level entry point -- mirrors
/// [`emit_edited_part`]/[`emit_part_with_appended_shape`]'s own identical
/// `p:spTree -> p:cSld -> root p:sld` wrap-up ([`wrap_part_root`]).
#[allow(clippy::too_many_arguments)]
pub fn emit_part_with_new_group(
    tree: &RawTree,
    lifted: &LiftedPart,
    target_ids: &[ObjectId],
    cnvpr_id: u32,
    name: &str,
    off: (i64, i64),
    ext: (i64, i64),
) -> Option<Vec<u8>> {
    let sp_tree_bytes =
        emit_sp_tree_with_group(tree, &lifted.tree, target_ids, cnvpr_id, name, off, ext)?;
    Some(wrap_part_root(tree, lifted, sp_tree_bytes))
}

/// Rebuilds one GROUP CHILD's own complete element bytes around a
/// rewritten `a:off`/`a:ext` -- [`crate::edit::ungroup_shapes_and_reserialize`]'s
/// own per-child position rewrite, covering every [`ShapeNode`] variant
/// that can legally sit inside a `p:grpSp` per ECMA's own
/// `EG_ShapeGroupElements` choice group (the same "any kind" reach
/// [`emit_sp_tree_with_group`]'s own doc comment already establishes for
/// the group-CREATION direction, mirrored here for dissolution). Every
/// variant reuses [`emit_sp_pr`]/[`emit_xfrm`] verbatim -- the SAME
/// already-tested splice [`crate::edit::set_shape_transform_and_reserialize`]'s
/// own `EditKind::ShapeTransform` path already exercises through
/// [`emit_shape`] -- never a second, independently-written xfrm-rewrite
/// mechanism:
///
/// - [`ShapeNode::Shape`]/[`ShapeNode::Connector`]: `p:spPr` recursed via
///   [`emit_sp_pr`], `p:txBody` (if present) wrapped verbatim -- literally
///   [`emit_shape`]'s own `EditKind::ShapeTransform` arm, inlined here
///   since that function's own signature is keyed to a single `shape_id`
///   this call site has no use for.
/// - [`ShapeNode::Picture`]: `p:spPr` recursed via [`emit_sp_pr`] --
///   simpler than `Shape`, [`crate::tree::Picture`] has no second typed
///   child to preserve alongside it (`image_rel`/`image_link` are mined
///   copies from its own bag, not independently-serialized children -- see
///   that struct's own doc comment).
/// - [`ShapeNode::GraphicFrame`]: its own `p:xfrm` recursed DIRECTLY via
///   [`emit_xfrm`] -- no `p:spPr` wrapper to go through at all
///   ([`crate::tree::GraphicFrame`]'s own doc comment: "unlike every other
///   P0 shape kind, that `p:xfrm` is a direct child, not nested in a
///   `p:spPr`").
/// - [`ShapeNode::Group`] (a nested group, promoted as a passthrough
///   child): `p:grpSpPr` recursed via [`emit_sp_pr`] (the SAME `SpPr`-
///   wrapping-`Xfrm` shape [`crate::tree::Shape`]/[`crate::tree::Picture`]
///   both have), every one of ITS OWN children wrapped verbatim,
///   unchanged -- dissolving the OUTER group never touches an INNER
///   group's own children/`chOff`/`chExt`/`rot`/`flipH`/`flipV` at all, it
///   only relocates the inner group's own position (exactly mirroring how
///   [`emit_group`]'s own doc comment already treats a group's own
///   `p:grpSpPr` as "reached through, never itself the edit target" one
///   layer up).
///
/// `None` when the matched variant has no `a:xfrm` to rewrite at all (the
/// SAME cases `crate::edit::node_xfrm`'s own doc comment enumerates) --
/// [`crate::edit::ungroup_shapes_and_reserialize`]'s own read-only
/// validation pass already rejects every one of these with
/// [`crate::edit::EditError::UngroupChildHasNoXfrm`] before this function
/// is ever reached in practice; this function stays total (REL-REQ-5)
/// rather than assuming that invariant with an `unwrap`/panic.
fn emit_group_child_with_rewritten_xfrm(
    tree: &RawTree,
    node: &ShapeNode,
    xfrm_edit: XfrmEdit,
) -> Option<Vec<u8>> {
    match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
            let sp_pr = s.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr(tree, sp_pr, xfrm_edit)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            if let Some(body) = &s.body {
                items.push(raw_typed(tree, body.at));
            }
            Some(wrap_element(
                tree,
                s.at.node,
                &merged_content(&items, &s.unknown),
            ))
        }
        ShapeNode::Picture(p) => {
            let sp_pr = p.sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr(tree, sp_pr, xfrm_edit)?;
            let items = [RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            Some(wrap_element(
                tree,
                p.at.node,
                &merged_content(&items, &p.unknown),
            ))
        }
        ShapeNode::GraphicFrame(gf) => {
            let xfrm = gf.xfrm.as_ref()?;
            let xfrm_bytes = emit_xfrm(tree, xfrm, xfrm_edit)?;
            let items = [RawTypedChild {
                ordinal: Some(xfrm.at.ordinal),
                bytes: xfrm_bytes,
            }];
            Some(wrap_element(
                tree,
                gf.at.node,
                &merged_content(&items, &gf.unknown),
            ))
        }
        ShapeNode::Group(g) => {
            let sp_pr = g.grp_sp_pr.as_ref()?;
            let sp_pr_bytes = emit_sp_pr(tree, sp_pr, xfrm_edit)?;
            let mut items = vec![RawTypedChild {
                ordinal: Some(sp_pr.at.ordinal),
                bytes: sp_pr_bytes,
            }];
            for child in &g.children {
                items.push(raw_typed(tree, child.at()));
            }
            Some(wrap_element(
                tree,
                g.at.node,
                &merged_content(&items, &g.unknown),
            ))
        }
    }
}

/// `p:spTree` (ungroup path): every existing top-level shape NOT the
/// target group wrapped verbatim, in original document order; the target
/// group's own top-level slot is dropped entirely (no [`RawTypedChild`]
/// carries its former ordinal -- [`emit_children`]'s own documented
/// deletion projection degrades any bag content anchored to it to the
/// nearest surviving predecessor, the exact mechanism
/// [`crate::edit::ungroup_shapes_and_reserialize`]'s own doc comment leans
/// on) and replaced, at that same position, by every one of its own
/// children -- each rewritten via [`emit_group_child_with_rewritten_xfrm`],
/// each given `ordinal: None` (freshly-promoted content never attracts an
/// anchor -- [`xenon_xml::emit::TypedChild::ordinal`]'s own doc comment,
/// the identical convention [`emit_sp_tree_with_appended_shape`]'s own new
/// shape already uses) -- so this whole run of promoted children lands
/// exactly where the group itself used to sit, in their own original
/// relative order, and nowhere else.
///
/// `child_edits` must be the same length as, and in the same order as, the
/// target group's own `children` -- [`crate::edit::ungroup_shapes_and_reserialize`]'s
/// own contract, built from the SAME already-mutated
/// [`crate::tree::GroupShape::children`] this function re-walks. `None`
/// when `group_id` does not resolve to a top-level [`ShapeNode::Group`],
/// or when the length mismatches -- both caller-invariant violations,
/// never expected to fire in practice (REL-REQ-5: reported, not panicked).
fn emit_sp_tree_with_ungrouped_group(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    group_id: ObjectId,
    child_edits: &[XfrmEdit],
) -> Option<Vec<u8>> {
    let mut items: Vec<RawTypedChild> =
        Vec::with_capacity(shape_tree.shapes.len() + child_edits.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && node.id() == group_id {
            let ShapeNode::Group(group) = node else {
                return None;
            };
            if group.children.len() != child_edits.len() {
                return None;
            }
            found = true;
            for (child, xfrm_edit) in group.children.iter().zip(child_edits.iter()) {
                let bytes = emit_group_child_with_rewritten_xfrm(tree, child, *xfrm_edit)?;
                items.push(RawTypedChild {
                    ordinal: None,
                    bytes,
                });
            }
        } else {
            items.push(raw_typed(tree, at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// The ungroup path's own top-level entry point -- mirrors
/// [`emit_part_with_new_group`]'s own identical wrap-up
/// ([`wrap_part_root`]).
pub fn emit_part_with_ungrouped_group(
    tree: &RawTree,
    lifted: &LiftedPart,
    group_id: ObjectId,
    child_edits: &[XfrmEdit],
) -> Option<Vec<u8>> {
    let sp_tree_bytes =
        emit_sp_tree_with_ungrouped_group(tree, &lifted.tree, group_id, child_edits)?;
    Some(wrap_part_root(tree, lifted, sp_tree_bytes))
}

// -------------------------------------------------- paragraph-alignment path

/// `@algn`'s ECMA `ST_TextAlignType` lexical space, WRITE direction — the
/// exact reverse of `xenon_model::lift`'s own (private) `align_kind`
/// read-side match arms (that function's own doc comment: 7 named values,
/// `justLow` included, the table's own "enum(l,ctr,r,just,dist,...)"
/// undercount already flagged there). Kept as its own independent
/// transcription of the same ECMA string table rather than a shared
/// helper, the same read/write-never-share posture [`underline_kind_str`]'s
/// own doc comment already states for `@u`.
fn align_kind_str(kind: AlignKind) -> &'static str {
    match kind {
        AlignKind::Left => "l",
        AlignKind::Center => "ctr",
        AlignKind::Right => "r",
        AlignKind::Justify => "just",
        AlignKind::JustifyLow => "justLow",
        AlignKind::Distribute => "dist",
        AlignKind::ThaiDistribute => "thaiDist",
    }
}

/// Rebuild `a:pPr`'s own START-TAG bytes around a mutated `@algn` —
/// [`build_run_props_start_tag`]'s own single-pass unordered-attribute
/// rebuild shape (see that function's own doc comment for the full
/// reasoning: XML attributes are unordered, so no placement care is
/// needed, and `RawAttr`'s own "no per-attribute span" limitation applies
/// identically here — a pass-through attribute is re-serialized as
/// `name="value"`, double-quoted, rather than copied byte-for-byte),
/// narrowed to `algn` alone — this cluster's own single-attribute scope
/// (module doc comment). Every other original attribute (`lvl`/`marL`/
/// `marR`/`indent`/`rtl`/`defTabSz`, or any residual/unrecognized one)
/// passes through unchanged, in its original position — this primitive
/// never reads or touches any of them. Always produces a tag ending in a
/// bare `>` (never self-closing `/>`), same posture as
/// [`build_run_props_start_tag`] — the caller ([`emit_para_props_align`])
/// has its own separate, correct answer for self-closing vs. expanded via
/// [`wrap_run_props`].
/// One row of an attribute-rewrite table: the attribute's name, whether
/// this edit touches it at all, and the bytes to write when it does.
///
/// Named rather than spelled inline because the three-part shape only
/// reads as a tuple once you already know what it means -- and because
/// `a:pPr`'s table is the one that needs the middle field, `@algn` having
/// a remove state the others lack.
type AttrWrite<'a> = (&'a [u8], bool, Option<Vec<u8>>);

fn build_para_align_start_tag(tree: &RawTree, elem_node: usize, edit: &ParaPropsEdit) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        // Not an element -- unreachable on any node index this module is
        // ever handed (same defensive posture as build_run_props_start_tag's
        // own branch), but total rather than panicking (REL-REQ-5).
        return Vec::new();
    };

    // Same table shape as `build_run_props_start_tag`, and for the same
    // reason -- see that function's own comment. The one difference is
    // `@algn`, which has a third state (remove it), so its entry is built
    // from the three-way `AlignEdit` rather than from an `Option`:
    // `Untouched` copies whatever is there, `Clear` drops it, `Set`
    // overwrites it.
    let (algn_touched, algn_value) = match edit.align {
        AlignEdit::Untouched => (false, None),
        AlignEdit::Clear => (true, None),
        AlignEdit::Set(a) => (true, Some(align_kind_str(a).as_bytes().to_vec())),
    };
    let table: [AttrWrite; 5] = [
        (b"algn", algn_touched, algn_value),
        (
            b"lvl",
            edit.level.is_some(),
            edit.level.map(|v| v.to_string().into_bytes()),
        ),
        (
            b"marL",
            edit.margin_l.is_some(),
            edit.margin_l.map(|v| v.to_string().into_bytes()),
        ),
        (
            b"indent",
            edit.indent.is_some(),
            edit.indent.map(|v| v.to_string().into_bytes()),
        ),
        (
            b"rtl",
            edit.rtl.is_some(),
            edit.rtl
                .map(|v| if v { b"1".to_vec() } else { b"0".to_vec() }),
        ),
    ];

    let mut seen = [false; 5];
    let mut out = Vec::with_capacity(48);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        match table
            .iter()
            .position(|(n, _, _)| *n == attr.name.as_slice())
        {
            // Touched: write the new value, or -- for a cleared `@algn` --
            // write nothing at all, which is how the attribute is removed.
            Some(idx) if table[idx].1 => {
                seen[idx] = true;
                if let Some(value) = &table[idx].2 {
                    push_attr(&mut out, table[idx].0, value);
                }
            }
            // In the table but untouched by this edit, or not in the table
            // at all: verbatim, position kept.
            _ => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    for (idx, (attr_name, _, value)) in table.iter().enumerate() {
        if !seen[idx] {
            if let Some(value) = value {
                push_attr(&mut out, attr_name, value);
            }
        }
    }
    out.push(b'>');
    out
}

/// One `a:pPr` spacing child: `<a:lnSpc><a:spcPct val="…"/></a:lnSpc>`
/// and its two siblings.
///
/// `CT_TextSpacing` is a pure one-child container — a percentage or a
/// points value, never both — so the wrapper carries no attributes of
/// its own and the whole element is two tags around one leaf.
fn render_spacing_xml(tag: &str, value: PctOrPts) -> Vec<u8> {
    let (leaf, val) = match value {
        PctOrPts::Pct(v) => ("a:spcPct", v),
        PctOrPts::Pts(v) => ("a:spcPts", v),
    };
    format!(r#"<{tag}><{leaf} val="{val}"/></{tag}>"#).into_bytes()
}

/// `a:buSzPct`/`a:buSzPts` — a DIRECT leaf carrying `@val`, unlike the
/// three spacing children, which wrap theirs. See
/// [`crate::tree::BulletSize`]'s own doc comment for that distinction.
fn render_bullet_size_xml(value: PctOrPts) -> Vec<u8> {
    let (tag, val) = match value {
        PctOrPts::Pct(v) => ("a:buSzPct", v),
        PctOrPts::Pts(v) => ("a:buSzPts", v),
    };
    format!(r#"<{tag} val="{val}"/>"#).into_bytes()
}

/// `a:buClr` — a colour wrapper, the same shape as `a:solidFill`.
/// Upper-case hex, matching every other `a:srgbClr@val` this module
/// writes.
fn render_bullet_color_xml((r, g, b): (u8, u8, u8)) -> Vec<u8> {
    format!(r#"<a:buClr><a:srgbClr val="{r:02X}{g:02X}{b:02X}"/></a:buClr>"#).into_bytes()
}

/// `a:pPr`'s own children, rebuilt with whichever spacing children this
/// edit replaces or inserts.
///
/// **The order is ECMA's, not the order they are written here.**
/// `CT_TextParagraphProperties` is an `xsd:sequence`: `a:lnSpc`,
/// `a:spcBef`, `a:spcAft`, the bullet colour/size/font slots, the bullet
/// choice, `a:tabLst`, `a:defRPr`. Writing a `a:spcAft` before a
/// `a:lnSpc` produces a file PowerPoint refuses, so the push order below
/// is fixed and the sort that follows only settles children this edit
/// did not touch.
///
/// Untouched children are reproduced from their own source spans
/// ([`raw_typed`]) — this never re-serializes a child it was not asked
/// to change, the same rule [`emit_para_props_with_bullet`] follows one
/// op over.
fn emit_para_props_children(
    tree: &RawTree,
    props: &ParaProps,
    edit: &ParaPropsEdit,
) -> Vec<RawTypedChild> {
    // A touched slot takes the ordinal of whatever was there, so a
    // REPLACED child keeps its position; a fresh one has none and the
    // push order below places it.
    let slot =
        |existing: Option<&SpacingSpec>, new: Option<PctOrPts>, tag: &str| match (new, existing) {
            (Some(value), existing) => Some(RawTypedChild {
                ordinal: existing.map(|e| e.at.ordinal),
                bytes: render_spacing_xml(tag, value),
            }),
            (None, Some(existing)) => Some(raw_typed(tree, existing.at)),
            (None, None) => None,
        };

    let mut out: Vec<RawTypedChild> = Vec::with_capacity(8);
    out.extend(slot(
        props.line_spacing.as_ref(),
        edit.line_spacing,
        "a:lnSpc",
    ));
    out.extend(slot(
        props.space_before.as_ref(),
        edit.space_before,
        "a:spcBef",
    ));
    out.extend(slot(
        props.space_after.as_ref(),
        edit.space_after,
        "a:spcAft",
    ));
    // `a:buClr`, `a:buSzPct|Pts` and `a:buFont` are writable the same
    // way, each keeping its predecessor's ordinal when it replaces one.
    // ECMA's sequence runs colour, size, font, then the bullet choice
    // itself, then `a:tabLst`.
    let child = |existing: Option<ChildRef>, bytes: Option<Vec<u8>>| match (bytes, existing) {
        (Some(bytes), existing) => Some(RawTypedChild {
            ordinal: existing.map(|e| e.ordinal),
            bytes,
        }),
        (None, Some(existing)) => Some(raw_typed(tree, existing)),
        (None, None) => None,
    };
    out.extend(child(
        props.bullet_clr.as_ref().map(|v| v.at),
        edit.bullet_color.map(render_bullet_color_xml),
    ));
    out.extend(child(
        props.bullet_size.as_ref().map(|v| v.at),
        edit.bullet_size.map(render_bullet_size_xml),
    ));
    out.extend(child(
        props.bullet_font.as_ref().map(|v| v.at),
        edit.bullet_font
            .as_deref()
            .map(|t| format!(r#"<a:buFont typeface="{}"/>"#, escape_attr_value(t)).into_bytes()),
    ));
    for existing in [
        props.bullet.as_ref().map(|v| v.at),
        props.tab_lst.as_ref().map(|v| v.at),
    ]
    .into_iter()
    .flatten()
    {
        out.push(raw_typed(tree, existing));
    }
    out
}

/// `a:bodyPr`, attribute rewrite only: the element's START TAG is rebuilt
/// from [`build_body_pr_start_tag`] and its CONTENT (`a:normAutofit`/
/// `a:spAutoFit`/`a:noAutofit`, `a:prstTxWarp`, …) is reused 100%
/// verbatim — the same [`original_run_props_content`]/[`wrap_run_props`]
/// pair every other attribute-rewrite emitter in this module uses (see
/// [`wrap_run_props`]'s own doc comment on why those two are generic over
/// any element despite their `run_props`-flavored names).
fn emit_body_pr(tree: &RawTree, body_pr: &BodyPr, edit: &BodyPropsEdit) -> Vec<u8> {
    let elem_node = body_pr.at.node;
    let start_tag = build_body_pr_start_tag(tree, elem_node, edit);
    // Attribute-only edits reuse the content byte for byte, exactly as
    // this function always did; only an autofit edit pays for a rebuild.
    let content = match edit.autofit {
        None => original_run_props_content(tree, elem_node),
        Some(kind) => {
            // `CT_TextBodyProperties`' sequence puts `a:prstTxWarp`
            // first, then the autofit choice, then `a:scene3d` and the
            // rest. The autofit slot is replaced in place when one is
            // already there (keeping its ordinal), and otherwise lands
            // ahead of whatever `UnknownBag` holds -- which, for a
            // `a:prstTxWarp`, is the one case this gets wrong and the
            // one case `fill_choice_is_replaceable`-style recognition
            // does not apply, so it is stated rather than hidden: a
            // body with a text warp is rare, and the merge below places
            // the autofit by its anchor among the unknown children.
            let item = RawTypedChild {
                ordinal: body_pr.autofit.as_ref().map(|a| a.at.ordinal),
                bytes: render_autofit_xml(kind),
            };
            merged_content(&[item], &body_pr.unknown)
        }
    };
    wrap_run_props(tree, elem_node, &start_tag, &content)
}

/// `a:bodyPr`'s own start tag, rebuilt. Same table shape and same
/// "touched overwrites in place, untouched copies through, absent-but-
/// touched appends" rules as [`build_run_props_start_tag`] — see that
/// function's own comment.
fn build_body_pr_start_tag(tree: &RawTree, elem_node: usize, edit: &BodyPropsEdit) -> Vec<u8> {
    let RawKind::Element { attrs, name, .. } = &tree.node(elem_node).kind else {
        return Vec::new();
    };

    let table: [(&[u8], Option<Vec<u8>>); 10] = [
        (
            b"anchor",
            edit.anchor.map(|v| anchor_kind_str(v).as_bytes().to_vec()),
        ),
        (
            b"wrap",
            edit.wrap.map(|v| wrap_kind_str(v).as_bytes().to_vec()),
        ),
        (
            b"vert",
            edit.vert.map(|v| vert_kind_str(v).as_bytes().to_vec()),
        ),
        (b"lIns", edit.inset_l.map(|v| v.to_string().into_bytes())),
        (b"tIns", edit.inset_t.map(|v| v.to_string().into_bytes())),
        (b"rIns", edit.inset_r.map(|v| v.to_string().into_bytes())),
        (b"bIns", edit.inset_b.map(|v| v.to_string().into_bytes())),
        (b"numCol", edit.num_col.map(|v| v.to_string().into_bytes())),
        (b"spcCol", edit.spc_col.map(|v| v.to_string().into_bytes())),
        // `@anchorCtr` is ECMA `xsd:boolean`. Written `1`/`0` rather
        // than `true`/`false`, the spelling every other boolean
        // attribute this module writes uses.
        (
            b"anchorCtr",
            edit.anchor_ctr
                .map(|v| if v { b"1".to_vec() } else { b"0".to_vec() }),
        ),
    ];

    let mut seen = [false; 10];
    let mut out = Vec::with_capacity(64);
    out.push(b'<');
    out.extend_from_slice(name);
    for attr in attrs {
        // **The guard matters.** Unlike `build_run_props_start_tag`, whose
        // table is built from the fully-lifted `RunProps` and therefore
        // already holds every attribute's current value, this table is
        // built from the EDIT -- so a `None` entry means "not this edit's
        // business", not "absent from the document". Matching on position
        // alone would mark such an attribute seen and write nothing,
        // silently deleting it: three ops in a row would each erase the
        // previous one's work and only the last would survive.
        match table.iter().position(|(n, _)| *n == attr.name.as_slice()) {
            Some(idx) if table[idx].1.is_some() => {
                seen[idx] = true;
                if let Some(value) = &table[idx].1 {
                    push_attr(&mut out, table[idx].0, value);
                }
            }
            _ => push_attr(&mut out, &attr.name, &attr.value_raw),
        }
    }
    for (idx, (attr_name, value)) in table.iter().enumerate() {
        if !seen[idx] {
            if let Some(value) = value {
                push_attr(&mut out, attr_name, value);
            }
        }
    }
    out.push(b'>');
    out
}

/// `@anchor`'s own ECMA spellings (`ST_TextAnchoringType`).
fn anchor_kind_str(kind: AnchorKind) -> &'static str {
    match kind {
        AnchorKind::Top => "t",
        AnchorKind::Center => "ctr",
        AnchorKind::Bottom => "b",
        AnchorKind::Justify => "just",
        AnchorKind::Distribute => "dist",
    }
}

/// `@vert`'s own ECMA spellings (`ST_TextVerticalType`).
fn vert_kind_str(kind: VertKind) -> &'static str {
    match kind {
        VertKind::Horz => "horz",
        VertKind::Vert => "vert",
        VertKind::Vert270 => "vert270",
        VertKind::WordArtVert => "wordArtVert",
        VertKind::EaVert => "eaVert",
        VertKind::MongolianVert => "mongolianVert",
        VertKind::WordArtVertRtl => "wordArtVertRtl",
    }
}

/// The autofit CHILD this edit writes, as bytes.
///
/// `a:normAutofit` is written bare, with no `@fontScale` or
/// `@lnSpcReduction`: those two are a CONSUMER's cached result of
/// laying the text out, not an authoring choice, and inventing values
/// for them here would pin a scale this engine did not compute. Absent,
/// they default to 100% and 0 — "shrink as needed", which is what the
/// op means.
fn render_autofit_xml(kind: AutofitKind) -> Vec<u8> {
    match kind {
        AutofitKind::None => b"<a:noAutofit/>".to_vec(),
        AutofitKind::Shape => b"<a:spAutoFit/>".to_vec(),
        AutofitKind::Normal { .. } => b"<a:normAutofit/>".to_vec(),
    }
}

/// `@wrap`'s own ECMA spellings (`ST_TextWrappingType`).
fn wrap_kind_str(kind: WrapKind) -> &'static str {
    match kind {
        WrapKind::Square => "square",
        WrapKind::None => "none",
    }
}

/// `a:pPr`, the alignment leaf's own leaf (mirrors [`emit_run_props`]'s own
/// shape one level up, narrowed to the single `@algn` attribute this
/// cluster's own scope covers — module doc comment): rebuilds the
/// element's own START TAG via [`build_para_align_start_tag`] and reuses
/// its CONTENT (children, if any — `a:lnSpc`/`a:spcBef`/`a:spcAft`/bullet/
/// `a:tabLst`) 100% verbatim via [`original_run_props_content`]/
/// [`wrap_run_props`] — both despite their own `run_props`-flavored names
/// generic over any already-existing element handed a freshly-rebuilt
/// start tag (see [`wrap_run_props`]'s own doc comment: [`emit_xfrm`]
/// already reuses it unchanged for `a:xfrm`'s own attribute rewrite; this
/// is the identical reuse shape, one more call site rather than a third
/// near-identical function under a new name).
fn emit_para_props_align(tree: &RawTree, props: &ParaProps, edit: &ParaPropsEdit) -> Vec<u8> {
    let elem_node = props.at.node;
    let start_tag = build_para_align_start_tag(tree, elem_node, edit);
    // An attribute-only edit reuses the content byte for byte, which is
    // what this function always did; only a spacing edit pays for a
    // rebuild. See `ParaPropsEdit::touches_spacing`.
    let content = if edit.touches_spacing() {
        let items = emit_para_props_children(tree, props, edit);
        merged_content(&items, &props.unknown)
    } else {
        original_run_props_content(tree, elem_node)
    };
    wrap_run_props(tree, elem_node, &start_tag, &content)
}

/// Hand-synthesizes one brand-new `<a:pPr algn="..."/>` element's complete
/// byte sequence from scratch, for [`emit_paragraph_align`]'s own
/// fresh-insert case ([`crate::edit::set_paragraph_alignment_and_reserialize`]
/// against a paragraph with no existing `a:pPr` at all) — the paragraph-
/// properties counterpart of [`synthesize_new_paragraph_xml`]/
/// [`synthesize_new_run_xml`] (this module's own top-of-file doc comment:
/// genuinely new bytes, no source span to slice). Always self-closing,
/// exactly one attribute — this cluster's own single-attribute scope
/// (module doc comment) means there is never anything else to author onto
/// a freshly-synthesized `a:pPr`.
fn synthesize_para_props_xml(edit: &ParaPropsEdit) -> Vec<u8> {
    let mut out = b"<a:pPr".to_vec();
    // Only what the edit actually asks for. A fresh element carries no
    // history to preserve, so there is nothing here to pass through --
    // and an attribute this edit does not name has no value to invent.
    if let AlignEdit::Set(a) = edit.align {
        push_attr(&mut out, b"algn", align_kind_str(a).as_bytes());
    }
    if let Some(level) = edit.level {
        push_attr(&mut out, b"lvl", level.to_string().as_bytes());
    }
    if let Some(margin_l) = edit.margin_l {
        push_attr(&mut out, b"marL", margin_l.to_string().as_bytes());
    }
    if let Some(indent) = edit.indent {
        push_attr(&mut out, b"indent", indent.to_string().as_bytes());
    }
    if let Some(rtl) = edit.rtl {
        push_attr(&mut out, b"rtl", if rtl { b"1" } else { b"0" });
    }
    // Spacing children, in ECMA's own sequence. A fresh element is
    // self-closing only when the edit writes no children at all.
    if !edit.touches_spacing() {
        out.extend_from_slice(b"/>");
        return out;
    }
    out.push(b'>');
    for (tag, value) in [
        ("a:lnSpc", edit.line_spacing),
        ("a:spcBef", edit.space_before),
        ("a:spcAft", edit.space_after),
    ] {
        if let Some(value) = value {
            out.extend_from_slice(&render_spacing_xml(tag, value));
        }
    }
    if let Some(hex) = edit.bullet_color {
        out.extend_from_slice(&render_bullet_color_xml(hex));
    }
    if let Some(value) = edit.bullet_size {
        out.extend_from_slice(&render_bullet_size_xml(value));
    }
    if let Some(face) = edit.bullet_font.as_deref() {
        out.extend_from_slice(
            format!(r#"<a:buFont typeface="{}"/>"#, escape_attr_value(face))
                .into_bytes()
                .as_slice(),
        );
    }
    out.extend_from_slice(b"</a:pPr>");
    out
}

/// `a:p`, alignment leaf (mirrors [`emit_paragraph`]'s own shape one level
/// down, for [`EditKind::ParagraphAlign`] instead of a run edit): rebuilds
/// ONLY this one paragraph's own `a:pPr` — existing, via
/// [`emit_para_props_align`] (start-tag-only rebuild, exactly
/// [`emit_run_props`]'s own shape one level up); absent, via a freshly
/// hand-synthesized `<a:pPr algn="..."/>` ([`synthesize_para_props_xml`]),
/// but ONLY when `align` is actually `Some` — when `align` is `None` and
/// there is no existing `a:pPr` either, the target state ("no `@algn`")
/// already holds, so nothing is inserted at all (a genuine, byte-level
/// no-op for this one paragraph, not a synthesized empty `<a:pPr/>` that
/// would change nothing semantically but add authoring noise). Every run
/// stays 100% verbatim ([`raw_typed`]) either way — this edit kind never
/// touches run content.
///
/// **Deliberately no defensive `sort_by_key` the way [`emit_paragraph`]'s
/// own (already-redundant, given that function's own push order — `a:pPr`
/// unconditionally first, then runs in their own stored, already-document-
/// ordered, sequence — already matches ordinal order) sort is.** Here it
/// would be actively WRONG, not merely redundant: a freshly-synthesized
/// `a:pPr` carries `ordinal: None`, which [`emit_children`] never uses to
/// PLACE a typed child at all — array position alone does that (this
/// module's own top-of-file doc comment, the reorder-path paragraph) — but
/// a naive `.unwrap_or(u32::MAX)`-keyed sort would push it to the very
/// END, after every run: exactly backwards from ECMA's own
/// `CT_TextParagraph` content model (`pPr?, (br|fld|r)*, endParaRPr?`),
/// which places `a:pPr` strictly FIRST when present. Pushing it first,
/// unconditionally, and simply never sorting afterward is what actually
/// keeps it first.
fn emit_paragraph_align(tree: &RawTree, para: &Paragraph, edit: &ParaPropsEdit) -> Vec<u8> {
    let mut items = Vec::with_capacity(para.runs.len() + 1);
    match &para.props {
        Some(props) => {
            items.push(RawTypedChild {
                ordinal: Some(props.at.ordinal),
                bytes: emit_para_props_align(tree, props, edit),
            });
        }
        None => {
            if edit.needs_an_element() {
                items.push(RawTypedChild {
                    ordinal: None,
                    bytes: synthesize_para_props_xml(edit),
                });
            }
        }
    }
    for run in &para.runs {
        items.push(raw_typed(tree, run.at));
    }
    wrap_element(tree, para.at.node, &merged_content(&items, &para.unknown))
}

/// `p:txBody`, alignment leaf (mirrors [`emit_txbody`]'s own shape one
/// level up, for [`EditKind::ParagraphAlign`] instead of a run edit):
/// `a:bodyPr` (verbatim, if present) plus every paragraph, the target
/// paragraph recursed via [`emit_paragraph_align`] and every other
/// paragraph verbatim, in original document order — same "every item's
/// own ordinal is already `Some` and already in array order, nothing to
/// sort" posture [`emit_txbody`]'s own body already takes (only the ONE
/// level further down, [`emit_paragraph_align`] itself, ever has a
/// `None`-ordinal item to place).
fn emit_txbody_paragraph_align(
    tree: &RawTree,
    body: &TextBody,
    paragraph_index: u32,
    edit: &ParaPropsEdit,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    let mut found = false;
    for (idx, para) in body.paragraphs.iter().enumerate() {
        if !found && idx as u32 == paragraph_index {
            found = true;
            let bytes = emit_paragraph_align(tree, para, edit);
            items.push(RawTypedChild {
                ordinal: Some(para.at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, para.at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        body.at.node,
        &merged_content(&items, &body.unknown),
    ))
}

// ------------------------------------------------------- title-placeholder path

/// One freshly-synthesized `<p:txBody>...</p:txBody>`, exactly one
/// paragraph holding exactly one plain run (`CT_TextBody`: `a:bodyPr`
/// required, `a:p+` required -- the same minimal legal shape
/// [`synthesize_new_shape_xml`]'s own `text: Some(_)` branch already
/// builds inline). Factored out into its own small function since
/// [`crate::edit::add_title_and_reserialize`] needs the identical bytes
/// twice over: once nested inside a freshly-synthesized `<p:sp>`
/// ([`synthesize_new_title_placeholder_xml`], below) when the slide has no
/// title placeholder of its own yet, and once standalone, replacing an
/// EXISTING shape's own `p:txBody` wholesale
/// ([`emit_shape_with_replaced_txbody`], below) when it does -- see that
/// function's own doc comment for why REPLACE, not a run/paragraph-level
/// splice. `text` is escaped via [`xenon_xml::text::escape_text`], the
/// same TEXT-CONTENT escape rules every other fresh `<a:t>` in this crate
/// already uses ([`emit_run`]'s own [`RunEdit::Text`] arm,
/// [`synthesize_new_shape_xml`]'s own `<a:t>`) -- deliberately NOT shared
/// by calling out to [`synthesize_new_shape_xml`] itself, which this
/// slice leaves completely untouched (this crate's own "small, additive,
/// minimal-diff insertion, not a refactor of already-shipped, already-
/// tested code" discipline, [`wrap_part_root`]'s own doc comment).
pub(crate) fn synthesize_new_txbody_xml(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(64 + text.len());
    out.extend_from_slice(b"<p:txBody><a:bodyPr/><a:p><a:r><a:rPr/><a:t>");
    out.extend_from_slice(escape_text(text).as_bytes());
    out.extend_from_slice(b"</a:t></a:r></a:p></p:txBody>");
    out
}

/// Hand-synthesizes one brand-new `<p:sp>...</p:sp>` element's complete
/// byte sequence for a fresh TITLE PLACEHOLDER --
/// [`crate::edit::add_title_and_reserialize`]'s own CREATE branch (the
/// slide has no `p:ph@type="title"` shape of its own yet). Deliberately
/// NOT [`synthesize_new_shape_xml`] with a title `p:ph` bolted on: a real
/// PowerPoint-authored placeholder with no explicit position on the slide
/// carries NO `a:xfrm`/`a:prstGeom` at all -- bare `<p:spPr/>` -- so
/// position/size come from the slide's own layout chain at RENDER time
/// (`xenon_layout::scene::resolve_scene_with_chain`'s own placeholder-
/// inheritance walk), never authored on the slide shape itself.
/// [`synthesize_new_shape_xml`]'s own contract is the opposite: `off`/
/// `ext` are BOTH REQUIRED there (that function's own doc comment) --
/// genuinely incompatible shapes, not two configurations of one function.
///
/// ECMA-376 `CT_Shape`'s own child order (`p:nvSpPr`, `p:spPr`, `p:txBody`)
/// is followed exactly, `p:style` omitted (no style-matrix reference for a
/// freshly-synthesized placeholder, the same "v1 leaves this out" posture
/// [`synthesize_new_shape_xml`]'s own doc comment states for its own
/// shapes); within `p:nvSpPr`, `p:cNvPr`/`p:cNvSpPr`/`p:nvPr`, in that
/// order (`CT_ShapeNonVisual`) -- `p:cNvSpPr` carries a bare
/// `<a:spLocks noGrp="1"/>`, matching the real PowerPoint-authored
/// convention for a title placeholder's own non-visual locks (confirmed
/// against this repo's own `corpus/00_smoke/one-title.pptx` fixture before
/// writing this function, not assumed); `p:nvPr` holds exactly
/// `<p:ph type="title"/>` -- no `idx` attribute at all, matching both that
/// same fixture's own layout AND slide, and confirmed against
/// `xenon_layout::placeholder`'s own LR-REQ-23 matching code
/// (`match_placeholder_shape`: idx present is the ECMA `Some(u32)` case,
/// distinct from absent -- a title placeholder conventionally omits `idx`
/// entirely, it is not merely `idx="0"`).
///
/// `text` is spliced via [`synthesize_new_txbody_xml`] -- see that
/// function's own doc comment. `name` is always `"Title 1"` --
/// PowerPoint's own actual auto-name for a freshly-inserted title
/// placeholder (confirmed against `corpus/00_smoke/one-title.pptx`), not a
/// caller-configurable field -- [`crate::edit::add_title_and_reserialize`]
/// takes no `NewShapeSpec`-style name override (see that function's own
/// "Scope, precisely" section).
/// `ph_type` is the LAYOUT's own title spelling (`"title"` or
/// `"ctrTitle"` -- `crate::edit::TITLE_PH_TYPES`), mirrored onto the
/// slide's new placeholder.
///
/// **Mirrored rather than hardcoded, because inheritance binds by
/// type.** A slide placeholder takes its position and size from a
/// LAYOUT placeholder of the same `p:ph@type`; writing `"title"` onto a
/// slide whose layout offers only `ctrTitle` produces a placeholder
/// bound to nothing, which renders unpositioned rather than erroring.
/// Two thirds of the real decks measured for
/// `crate::edit::TITLE_PH_TYPES` have exactly that layout.
pub(crate) fn synthesize_new_title_placeholder_xml(
    cnvpr_id: u32,
    ph_type: &str,
    text: &str,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(160 + ph_type.len() + text.len());
    out.extend_from_slice(b"<p:sp><p:nvSpPr><p:cNvPr");
    push_attr(&mut out, b"id", cnvpr_id.to_string().as_bytes());
    push_attr(&mut out, b"name", b"Title 1");
    out.extend_from_slice(
        b"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"",
    );
    out.extend_from_slice(ph_type.as_bytes());
    out.extend_from_slice(b"\"/></p:nvPr></p:nvSpPr><p:spPr/>");
    out.extend_from_slice(&synthesize_new_txbody_xml(text));
    out.extend_from_slice(b"</p:sp>");
    out
}

/// One EXISTING `p:sp`'s own bytes with `p:txBody` replaced wholesale --
/// [`crate::edit::add_title_and_reserialize`]'s "slide already has its own
/// title placeholder" branch (see that function's own doc comment for why
/// REPLACE rather than a run/paragraph-level splice). `p:nvSpPr`
/// (captured in `shape.unknown`, never a typed field any entry point in
/// this module tracks -- the exact same "not itself an edit target on any
/// path in this module" reach [`emit_shape_run_edit`]'s own doc comment
/// already establishes) and `p:spPr` (verbatim, when present) are both
/// left completely untouched; `p:txBody` is the ONLY child this function
/// ever changes.
///
/// Unlike [`emit_shape_run_edit`], this never fails: there is no run/
/// paragraph identity to resolve, only a whole-body substitution, so
/// `p:txBody`'s own ORIGINAL ordinal is reused when the shape already had
/// one (a like-for-like swap, not a new sibling -- any bag content
/// anchored to it stays correctly anchored) and `ordinal: None` when it
/// did not (`CT_Shape`'s own `txBody` is `minOccurs="0"` -- the "just
/// maybe empty" case this whole branch exists for almost always still HAS
/// a `p:txBody` wrapping an empty paragraph, but a real, schema-legal
/// `p:sp` with none at all is handled the same "new children never
/// attract anchors" way [`emit_sp_tree_with_appended_shape`]'s own doc
/// comment already establishes -- `p:txBody` is `CT_Shape`'s own LAST
/// child position, so appending it last via `ordinal: None` is correct
/// schema order regardless).
pub(crate) fn emit_shape_with_replaced_txbody(
    tree: &RawTree,
    shape: &Shape,
    new_txbody_bytes: Vec<u8>,
) -> Vec<u8> {
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    items.push(RawTypedChild {
        ordinal: shape.body.as_ref().map(|b| b.at.ordinal),
        bytes: new_txbody_bytes,
    });
    wrap_element(tree, shape.at.node, &merged_content(&items, &shape.unknown))
}

/// `p:spTree` (title-placeholder update-in-place path): every existing
/// top-level shape verbatim EXCEPT the one at `target_index`, whose bytes
/// are replaced wholesale by `new_shape_bytes`
/// ([`emit_shape_with_replaced_txbody`]'s own output). Same top-level-only
/// reach as [`emit_sp_tree_with_appended_shape`]/
/// [`emit_sp_tree_with_duplicated_shape`]: title placeholders are always
/// direct `p:spTree` children (ECMA `CT_GroupShape`'s own
/// `EG_ShapeGroupElements` choice carries no `p:nvPr`/`p:ph` at all --
/// confirmed against `xenon_layout::placeholder`'s own module doc comment,
/// "placeholders are direct p:spTree children ... never nested inside a
/// p:grpSp", before writing this), so no `p:grpSp` descent is needed here.
///
/// The replaced child keeps its ORIGINAL ordinal ([`raw_typed`]'s own
/// `Some(at.ordinal)`, left untouched by the `.bytes` overwrite below) --
/// a like-for-like substitution at the position the target shape already
/// occupies, not a new sibling, so any bag entry anchored to that exact
/// ordinal still re-anchors correctly ([`merged_content`]'s own anchor-
/// preserving contract). `target_index` out of range for
/// `shape_tree.shapes` is a caller-invariant violation, never expected in
/// practice (the same "already resolved before this call" contract
/// [`clone_shape_with_new_id`]'s own caller already keeps) -- handled as a
/// total no-op ([`Vec::get_mut`]'s own `None` case) rather than panicking
/// (REL-REQ-5), not surfaced as an `Option`/`Result` the way a caller-
/// facing identity lookup would be, since `target_index` is never itself a
/// caller-supplied value on this path (unlike every OTHER top-level entry
/// point's own `shape_id`) -- [`crate::edit::add_title_and_reserialize`]
/// derives it from ITS OWN locate step immediately before this call.
fn emit_sp_tree_with_replaced_top_level_shape(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    target_index: usize,
    new_shape_bytes: Vec<u8>,
) -> Vec<u8> {
    let mut items: Vec<RawTypedChild> = shape_tree
        .shapes
        .iter()
        .map(|node| raw_typed(tree, node.at()))
        .collect();
    if let Some(slot) = items.get_mut(target_index) {
        slot.bytes = new_shape_bytes;
    }
    wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    )
}

/// The title-placeholder update-in-place path's own top-level entry point
/// -- mirrors [`emit_part_with_new_group`]/[`emit_part_with_ungrouped_group`]'s
/// own identical wrap-up ([`wrap_part_root`]).
///
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same caller invariant every other top-level entry point in
/// this module already states.
pub fn emit_part_with_replaced_top_level_shape(
    tree: &RawTree,
    lifted: &LiftedPart,
    target_index: usize,
    new_shape_bytes: Vec<u8>,
) -> Vec<u8> {
    let sp_tree_bytes = emit_sp_tree_with_replaced_top_level_shape(
        tree,
        &lifted.tree,
        target_index,
        new_shape_bytes,
    );
    wrap_part_root(tree, lifted, sp_tree_bytes)
}

// ------------------------------------------------------- paragraph-bullet path

/// New value for `a:pPr`'s own bullet-choice-group slot (ECMA
/// `EG_TextBullet`: `a:buNone` / `a:buAutoNum` / `a:buChar` / `a:buBlip` --
/// [`crate::edit::ParagraphBulletEdit`]'s own doc comment states why
/// `a:buBlip` is never written by this v1 primitive) -- the resolved,
/// already-validated payload
/// [`crate::edit::set_paragraph_bullet_and_reserialize`] threads through to
/// [`render_bullet_xml`], mirroring [`FillWrite`]'s own doc comment: this
/// module's own consistent "validation happens in `edit.rs`; this module
/// only ever renders an already-legal payload, never re-validates" split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BulletWrite {
    /// `<a:buNone/>`.
    None,
    /// `<a:buChar char="..."/>`; written attribute-escaped by
    /// [`render_bullet_xml`] -- see that function's own doc comment for why
    /// a bullet glyph, unlike every other caller-supplied value this crate
    /// ever writes, needs its own attribute-value escaper.
    Char(char),
    /// `<a:buAutoNum type="..."/>`; `scheme` is already confirmed to be one
    /// of ECMA `ST_TextAutonumberScheme`'s 41 named values
    /// (`crate::edit::AUTONUM_SCHEMES`) by the time this variant is
    /// constructed -- written byte-for-byte, no further validation or
    /// escaping needed (every legal value is a plain ASCII identifier, no
    /// XML-special character among any of the 41).
    AutoNum(String),
}

/// Append one already-XML-legal-C0 Unicode scalar
/// (`crate::edit::EditError::InvalidBulletChar`'s own pre-flight check, run
/// before this function is ever reached) to `out` as a legal, round-trip-
/// safe double-quoted XML ATTRIBUTE-value byte sequence -- the attribute-
/// value counterpart of [`xenon_xml::text::escape_text`]'s own element-
/// CONTENT-only rules (that function's own doc comment: exactly `<`/`>`/
/// `&`, nothing else, "should only be used for escaping text content").
/// This crate has no direct `quick_xml` dependency of its own (only
/// `xenon-opc`/`xenon-xml`/`sha2` -- this crate's own `Cargo.toml`) and
/// `xenon_xml::text` exposes no attribute-value escaper at all, so this is
/// a small, local, hand-rolled equivalent rather than a new dependency
/// (CLAUDE.md: "never invent a new dependency") -- this primitive is the
/// first write path in this crate to splice a caller-supplied,
/// unconstrained Unicode value into an XML ATTRIBUTE rather than element
/// content, so no existing helper covers this need.
///
/// Escapes `&`/`<`/`>`/`'`/`"` -- the same five characters
/// `quick_xml::escape::escape` itself escapes for attribute values
/// (`escape_text`'s own doc comment names that upstream sibling function
/// without using it: `partial_escape` "should only be used for escaping
/// text content", unlike `escape`, which "also escapes the two quote
/// characters, a requirement specific to attribute values"). Also escapes
/// tab/LF/CR (`\u{9}`/`\u{A}`/`\u{D}`) as numeric character references: XML
/// 1.0 section 3.3.3's own attribute-value normalization rule replaces a
/// LITERAL occurrence of any of these three with a plain space when a
/// conformant processor re-reads the file, silently corrupting a bullet
/// character that happened to be one of them, UNLESS it is written as a
/// character reference instead (normalization explicitly exempts
/// references, appending the referenced character as-is) -- element TEXT
/// content has no such rule, which is why `escape_text` never needed this.
fn push_escaped_attr_char(out: &mut Vec<u8>, ch: char) {
    match ch {
        '&' => out.extend_from_slice(b"&amp;"),
        '<' => out.extend_from_slice(b"&lt;"),
        '>' => out.extend_from_slice(b"&gt;"),
        '\'' => out.extend_from_slice(b"&apos;"),
        '"' => out.extend_from_slice(b"&quot;"),
        '\t' => out.extend_from_slice(b"&#9;"),
        '\n' => out.extend_from_slice(b"&#10;"),
        '\r' => out.extend_from_slice(b"&#13;"),
        _ => {
            let mut buf = [0u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
        }
    }
}

/// `<a:buNone/>` / `<a:buChar char="..."/>` / `<a:buAutoNum type="..."/>`
/// -- this primitive's own complete `EG_TextBullet` write surface.
/// `pub(crate)`: called from
/// `crate::edit::set_paragraph_bullet_and_reserialize` to render
/// `bullet_bytes` once, up front, before any file is opened -- the same
/// "render once, thread the finished bytes down" division of labor
/// [`synthesize_bg_pr_xml`]/[`render_fill_bytes`] already establish.
pub(crate) fn render_bullet_xml(write: &BulletWrite) -> Vec<u8> {
    match write {
        BulletWrite::None => b"<a:buNone/>".to_vec(),
        BulletWrite::Char(ch) => {
            let mut out = Vec::with_capacity(24);
            out.extend_from_slice(br#"<a:buChar char=""#);
            push_escaped_attr_char(&mut out, *ch);
            out.extend_from_slice(br#""/>"#);
            out
        }
        BulletWrite::AutoNum(scheme) => format!(r#"<a:buAutoNum type="{scheme}"/>"#).into_bytes(),
    }
}

/// One paragraph's own `a:pPr` bullet-choice-group edit for
/// [`crate::edit::set_paragraph_bullet_and_reserialize`] -- mirrors
/// [`ParagraphOp`]'s own shape (a small, `Copy`, lifetime-parameterized
/// struct threaded BY VALUE through its own small parallel descent, rather
/// than one more [`EditKind`] variant) for the identical reason that type's
/// own doc comment states, one schema level further down: `bullet_bytes`
/// is a genuinely fresh, already-rendered byte buffer with no
/// [`crate::tree::Bullet`] object behind it in the general case (unlike
/// [`ColorEdit`]'s own "mutate the model field, thread only the ordinal
/// signal" shape) -- and giving [`EditKind`] itself a lifetime parameter
/// purely to carry a borrowed slice through one new variant would touch
/// every other existing [`EditKind`]-typed signature in this module, a far
/// more invasive change than one small, independent sibling type.
///
/// Unlike [`ParagraphOp`]/[`RunOp`], this carries no "pre-existing vs.
/// fresh" signal for `a:pPr`/its own bullet child at all -- the identical
/// "no threaded existing-state signal, re-derive it on the spot" posture
/// [`EditKind::ShapeFill`]/[`EditKind::ShapeLine`]'s own doc comments
/// already establish one struct over, and this exact tree level's own
/// `EditKind::ParagraphAlign`/[`emit_paragraph_align`] pair just
/// established too: [`emit_paragraph_with_bullet_op`] reads
/// [`crate::tree::Paragraph::props`]/[`crate::tree::ParaProps::bullet`]
/// directly, since this primitive never mutates the lifted model at all
/// (unlike [`crate::edit::set_run_style_and_reserialize`]'s own
/// mutate-then-thread-the-ordinal pattern) -- the model this function
/// reads IS the same immutable snapshot
/// [`crate::edit::set_paragraph_bullet_and_reserialize`] itself already
/// validated against, so a second, independent read here can never
/// disagree with it.
#[derive(Debug, Clone, Copy)]
pub struct ParagraphBulletOp<'a> {
    /// The target paragraph's index within the shape's `p:txBody`.
    pub paragraph_index: u32,
    /// The new bullet child's own already-rendered, already-escaped bytes
    /// (`<a:buNone/>`/`<a:buChar char="..."/>`/`<a:buAutoNum type="..."/>`
    /// -- [`render_bullet_xml`]), no `a:pPr` wrapper.
    pub bullet_bytes: &'a [u8],
}

/// Rebuilds an ALREADY-EXISTING `a:pPr`'s own content, replacing or
/// inserting its bullet-choice-group child (`a:buNone`/`a:buChar`/
/// `a:buAutoNum`) while preserving every other typed child verbatim at its
/// own original position, and `a:pPr`'s own start/end tag (attributes
/// included) completely untouched -- this primitive never touches `a:pPr`'s
/// own attributes (`@marL`/`@lvl`/`@algn`/...) at all.
///
/// ECMA `CT_TextParagraphProperties`'s own fixed sequence (verified against
/// the real schema, `dml-textParagraph.xsd`/`dml-textBullet.xsd`, not
/// assumed) places the bullet-choice group AFTER `lnSpc?/spcBef?/spcAft?`
/// and the bullet-color/size/typeface choice groups (`buClr(Tx)?`,
/// `buSz*(Tx)?`, `buFont(Tx)?`), but BEFORE `tabLst?/defRPr?/extLst?` -- so
/// a freshly-inserted bullet child (`bullet_ordinal: None`, no prior one of
/// the three existed) cannot simply be pushed to the front or back of
/// `a:pPr`'s other typed children the way [`emit_run_props`]'s own
/// solidFill insertion does (schema-first among ITS OWN typed subset --
/// this module's own top-of-file doc comment). Instead, this function
/// splits `a:pPr`'s own typed siblings into a "before" group
/// (`line_spacing`/`space_before`/`space_after`/`bullet_clr`/`bullet_size`/
/// `bullet_font`, each individually optional, sorted back into their own
/// original relative order -- defensive, REL-REQ-5-motivated, the same
/// posture [`emit_run_props`]'s own `others.sort_by_key` already takes for
/// well-formed input that is already expected to be in this order) and an
/// "after" slot (`tab_lst`, at most one item so no sort is needed), and
/// always places the bullet slot strictly between the two -- correct
/// regardless of which of the six "before" fields and the one "after"
/// field are actually present, and whether the bullet child itself is a
/// REPLACE (`bullet_ordinal: Some`, reusing that captured ordinal so any
/// trailing bag content anchored to it keeps resolving correctly) or a
/// fresh INSERT (`bullet_ordinal: None`).
///
/// **Known limitation, stated honestly (this module's own established
/// posture -- top-of-file doc comment -- not new to this primitive)**: a
/// freshly-inserted bullet child is not guaranteed correctly ordered
/// against `a:pPr`'s own UNTYPED children recorded only in the bag
/// (`a:buClrTx`/`a:buSzTx`/`a:buFontTx` -- the "follow text"/inherit
/// alternative at each of those three choice slots, not itself typed here
/// -- or `a:defRPr`/`a:extLst`) whenever such a bag entry's own anchor
/// happens to resolve to [`Anchor::AtStart`] (no typed sibling precedes it
/// at all) while its TRUE schema position is after the freshly-inserted
/// bullet slot -- the exact same [`xenon_xml::emit::emit_children`]
/// merge-algorithm gap this module's own top-of-file doc comment already
/// documents for [`emit_run_props`]'s own solidFill insertion. Every test
/// this primitive ships avoids exercising that combination; a general
/// writer would need to close it.
fn emit_para_props_with_bullet(
    tree: &RawTree,
    props: &ParaProps,
    bullet_ordinal: Option<u32>,
    bullet_bytes: &[u8],
) -> Vec<u8> {
    let mut before: Vec<RawTypedChild> = Vec::with_capacity(6);
    if let Some(v) = &props.line_spacing {
        before.push(raw_typed(tree, v.at));
    }
    if let Some(v) = &props.space_before {
        before.push(raw_typed(tree, v.at));
    }
    if let Some(v) = &props.space_after {
        before.push(raw_typed(tree, v.at));
    }
    if let Some(v) = &props.bullet_clr {
        before.push(raw_typed(tree, v.at));
    }
    if let Some(v) = &props.bullet_size {
        before.push(raw_typed(tree, v.at));
    }
    if let Some(v) = &props.bullet_font {
        before.push(raw_typed(tree, v.at));
    }
    before.sort_by_key(|c| c.ordinal.unwrap_or(u32::MAX));

    let mut items = Vec::with_capacity(before.len() + 2);
    items.extend(before);
    items.push(RawTypedChild {
        ordinal: bullet_ordinal,
        bytes: bullet_bytes.to_vec(),
    });
    if let Some(v) = &props.tab_lst {
        items.push(raw_typed(tree, v.at));
    }

    wrap_element(tree, props.at.node, &merged_content(&items, &props.unknown))
}

/// Hand-synthesizes a whole new `<a:pPr>...</a:pPr>` element containing
/// ONLY the bullet-choice child, for a target paragraph whose own
/// [`crate::tree::Paragraph::props`] was `None` before this edit -- the
/// `a:pPr`-level counterpart of [`synthesize_new_paragraph_xml`]'s own
/// "genuinely new bytes, no source span to slice" shape one level up. A
/// freshly-inserted `a:pPr` carries no OTHER content (no lnSpc/spcBef/
/// spcAft/bullet-color/size/font/tabLst/defRPr/extLst -- there was no
/// `a:pPr` at all for any of those to have been captured against), so
/// `bullet_bytes` alone is its complete content -- schema-valid, since
/// ECMA `CT_TextParagraphProperties` makes every one of its ten sequence
/// slots `minOccurs="0"`.
fn synthesize_fresh_p_pr_xml(bullet_bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bullet_bytes.len() + "<a:pPr></a:pPr>".len());
    out.extend_from_slice(b"<a:pPr>");
    out.extend_from_slice(bullet_bytes);
    out.extend_from_slice(b"</a:pPr>");
    out
}

/// `a:p`, bullet-choice leaf (mirrors [`emit_paragraph_align`]'s own shape
/// at this exact tree level -- same "match on `para.props`, decide
/// existing-rebuild vs. fresh-synthesize" split -- but rebuilding a CHILD
/// ELEMENT within `a:pPr`, not just its start tag, so it delegates to
/// [`emit_para_props_with_bullet`]/[`synthesize_fresh_p_pr_xml`] instead of
/// `emit_para_props_align`/`synthesize_para_props_xml`). Unlike
/// [`emit_paragraph_align`], this primitive has no "genuine no-op" branch:
/// every [`crate::edit::ParagraphBulletEdit`] variant, `None` included,
/// writes something into `a:pPr` ([`crate::edit::ParagraphBulletEdit::None`]'s
/// own doc comment: an explicit `<a:buNone/>` marker, not "leave `a:pPr`
/// alone") -- so `bullet_bytes` is unconditionally spliced in, either into
/// an already-existing `a:pPr` (replacing/inserting its own bullet-choice
/// child, [`emit_para_props_with_bullet`]) or as a freshly-synthesized
/// `a:pPr`'s own sole content ([`synthesize_fresh_p_pr_xml`]).
///
/// Every run stays 100% verbatim ([`raw_typed`]) either way -- this edit
/// kind never touches run content, the same posture every sibling
/// paragraph-level leaf in this module already takes.
///
/// **Deliberately no defensive `sort_by_key` across this function's own
/// top-level `items` array** (only [`emit_para_props_with_bullet`]'s own
/// narrower internal "before" group gets one) -- see
/// [`emit_paragraph_align`]'s own doc comment for why a top-level sort here
/// would be actively wrong: the freshly-synthesized `a:pPr` case carries
/// `ordinal: None`, and [`xenon_xml::emit::emit_children`] never uses
/// `ordinal` to PLACE a typed child at all -- array position alone does
/// that. Pushing `a:pPr` first, unconditionally, and never sorting
/// afterward is what actually keeps it first, matching ECMA
/// `CT_TextParagraph`'s own `pPr?, (br|fld|r)*, endParaRPr?` sequence.
fn emit_paragraph_with_bullet_op(tree: &RawTree, para: &Paragraph, bullet_bytes: &[u8]) -> Vec<u8> {
    let p_pr_bytes = match &para.props {
        Some(props) => {
            let bullet_ordinal = props.bullet.as_ref().map(|b| b.at.ordinal);
            emit_para_props_with_bullet(tree, props, bullet_ordinal, bullet_bytes)
        }
        None => synthesize_fresh_p_pr_xml(bullet_bytes),
    };
    let mut items = Vec::with_capacity(para.runs.len() + 1);
    items.push(RawTypedChild {
        ordinal: para.props.as_ref().map(|p| p.at.ordinal),
        bytes: p_pr_bytes,
    });
    for run in &para.runs {
        items.push(raw_typed(tree, run.at));
    }
    wrap_element(tree, para.at.node, &merged_content(&items, &para.unknown))
}

/// `p:txBody`, bullet-choice leaf's own parent (mirrors
/// [`emit_txbody_paragraph_align`]'s own shape at this exact tree level):
/// `a:bodyPr` (verbatim, if present) plus every paragraph, the target
/// paragraph recursed via [`emit_paragraph_with_bullet_op`] and every other
/// paragraph verbatim. `None` when `op.paragraph_index` is out of range for
/// `body.paragraphs` -- a caller-invariant safety net in practice
/// ([`crate::edit::set_paragraph_bullet_and_reserialize`] already confirms
/// this same index in range during its own pre-flight check, before `op`
/// is ever constructed), the same REL-REQ-5 "total, not panicking" posture
/// every other leaf in this module already takes.
fn emit_txbody_with_bullet_op(
    tree: &RawTree,
    body: &TextBody,
    op: ParagraphBulletOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(body.paragraphs.len() + 1);
    if let Some(bp) = &body.body_pr {
        items.push(raw_typed(tree, bp.at));
    }
    let mut found = false;
    for (idx, para) in body.paragraphs.iter().enumerate() {
        if !found && idx as u32 == op.paragraph_index {
            found = true;
            let bytes = emit_paragraph_with_bullet_op(tree, para, op.bullet_bytes);
            items.push(RawTypedChild {
                ordinal: Some(para.at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, para.at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        body.at.node,
        &merged_content(&items, &body.unknown),
    ))
}

/// `p:sp`/`p:cxnSp`, bullet-choice path (mirrors [`paragraph_op_shape`]'s
/// own shape one primitive over): `p:spPr` verbatim, `p:txBody` recursed
/// via [`emit_txbody_with_bullet_op`]. `None` for every other [`ShapeNode`]
/// variant, or a shape with no `p:txBody` at all -- the same scope every
/// paragraph/run-level entry point in this module already states.
fn paragraph_bullet_op_shape(
    tree: &RawTree,
    node: &ShapeNode,
    op: ParagraphBulletOp<'_>,
) -> Option<Vec<u8>> {
    let shape = match node {
        ShapeNode::Shape(s) | ShapeNode::Connector(s) => s,
        ShapeNode::Picture(_) | ShapeNode::Group(_) | ShapeNode::GraphicFrame(_) => return None,
    };
    let body = shape.body.as_ref()?;
    let body_bytes = emit_txbody_with_bullet_op(tree, body, op)?;
    let mut items = Vec::with_capacity(2);
    if let Some(sp_pr) = &shape.sp_pr {
        items.push(raw_typed(tree, sp_pr.at));
    }
    items.push(RawTypedChild {
        ordinal: Some(body.at.ordinal),
        bytes: body_bytes,
    });
    Some(wrap_element(
        tree,
        shape.at.node,
        &merged_content(&items, &shape.unknown),
    ))
}

/// `p:grpSp`, bullet-choice path (mirrors [`paragraph_op_group`]'s own
/// group-aware descent, reusing [`shape_or_subtree_contains`] unchanged).
fn paragraph_bullet_op_group(
    tree: &RawTree,
    group: &GroupShape,
    shape_id: ObjectId,
    op: ParagraphBulletOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(group.children.len() + 1);
    if let Some(grp_sp_pr) = &group.grp_sp_pr {
        items.push(raw_typed(tree, grp_sp_pr.at));
    }
    let mut found = false;
    for child in &group.children {
        if !found && shape_or_subtree_contains(child, shape_id) {
            found = true;
            let bytes = match child {
                ShapeNode::Group(nested) => paragraph_bullet_op_group(tree, nested, shape_id, op)?,
                _ => paragraph_bullet_op_shape(tree, child, op)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(child.at().ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, child.at()));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        group.at.node,
        &merged_content(&items, &group.unknown),
    ))
}

/// `p:spTree`, bullet-choice path (mirrors [`paragraph_op_sp_tree`]'s own
/// top-level group-aware descent).
fn paragraph_bullet_op_sp_tree(
    tree: &RawTree,
    shape_tree: &ShapeTree,
    shape_id: ObjectId,
    op: ParagraphBulletOp<'_>,
) -> Option<Vec<u8>> {
    let mut items = Vec::with_capacity(shape_tree.shapes.len());
    let mut found = false;
    for node in &shape_tree.shapes {
        let at = node.at();
        if !found && shape_or_subtree_contains(node, shape_id) {
            found = true;
            let bytes = match node {
                ShapeNode::Group(group) => paragraph_bullet_op_group(tree, group, shape_id, op)?,
                _ => paragraph_bullet_op_shape(tree, node, op)?,
            };
            items.push(RawTypedChild {
                ordinal: Some(at.ordinal),
                bytes,
            });
        } else {
            items.push(raw_typed(tree, at));
        }
    }
    if !found {
        return None;
    }
    Some(wrap_element(
        tree,
        shape_tree.at.node,
        &merged_content(&items, &shape_tree.unknown),
    ))
}

/// The paragraph-bullet path's own top-level entry point -- the same
/// `p:spTree` -> `p:cSld` -> root `p:sld` wrap-up every sibling top-level
/// entry point in this module already establishes, via [`wrap_part_root`]
/// (this primitive is new enough to use that shared tail directly rather
/// than its own inline copy -- [`wrap_part_root`]'s own doc comment).
/// `lifted` must be the [`LiftedPart`] `lift_part` produced from `tree`
/// itself, same caller contract every sibling top-level entry point in
/// this module already states.
///
/// Returns `None` when `shape_id` does not resolve inside `lifted.tree`
/// (not found anywhere, at any `p:grpSp` nesting depth; not a
/// `Shape`/`Connector` node; has no `p:txBody`; or `op.paragraph_index` is
/// out of range for that `p:txBody`'s own paragraphs) -- the same total,
/// no-panic contract every sibling top-level entry point in this module
/// already states; callers that already validated this same identity
/// during their own pre-flight check should treat a `None` here as an
/// internal-invariant failure.
pub fn emit_part_with_paragraph_bullet_op(
    tree: &RawTree,
    lifted: &LiftedPart,
    shape_id: ObjectId,
    op: ParagraphBulletOp<'_>,
) -> Option<Vec<u8>> {
    let sp_tree_bytes = paragraph_bullet_op_sp_tree(tree, &lifted.tree, shape_id, op)?;
    Some(wrap_part_root(tree, lifted, sp_tree_bytes))
}
