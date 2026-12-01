//! SPEC-03 Algorithm IO-A4 — the zero-silent-loss detector
//! (`detect_losses`), App K B.20's own worked recipe made real.
//!
//! **Scope, stated plainly up front (this codebase's own established
//! pattern for a large multi-part ticket item, see [`crate::edit`]'s own
//! module doc comment for the precedent this follows)**: this module is
//! ONE spec-mandated PIECE of the eventual SPEC-07 `Engine`/
//! `apply_transaction` API — not that API itself. [`crate::edit`]'s own
//! module doc comment already lists what a real transactional writer needs
//! beyond the four `*_and_reserialize` functions it ships: "a
//! spec-registry amendment", "engine handles", "`ChangeSet`/loss-detector
//! integration", and "atomicity/undo". This module builds the
//! loss-detector half of that third bullet, as a real, standalone,
//! testable capability — it does **not** attempt the `Engine`/
//! `apply_transaction` wrapper itself, session handles, multi-op
//! transaction batching, or the spec-registry amendment that would
//! formally add ops beyond the three SPEC-07 currently freezes
//! (`set_run_text` / `set_shape_transform` / `reset_all`, CLAUDE.md's own
//! frozen-surfaces list). Wiring this detector into a real transactional
//! `serialize` call (SPEC-03's own "`unexplained.len()>0` = `E_SERIALIZE`,
//! `serialize` returns the error, emits no bytes" contract, IO-A4 step 6)
//! is exactly that still-future Engine work, not this slice.
//!
//! **The normative algorithm** (`specs/spec03.tex` "Algorithm IO-A4", App
//! K B.20). IO-A4's own six steps: (1) parse the output bytes as OPC; (2) join
//! input/output part sets by normalized name, classify added/dropped/
//! renamed; (3) for parts present in both, byte-compare content, any
//! difference is a candidate delta; (4) find a covering per-op delta
//! contract for every delta from steps 2-3, covered = explained, else
//! unexplained; (5) compare the content-type map and relationship edge
//! sets, deltas classified likewise; (6) emit
//! `LossReport{explained[], unexplained[]}`. App K B.20's own recipe names
//! the key property this module's own design leans on hard: **"the
//! inventory is structural (counts, sets, hashes) not byte-diff — byte
//! identity is separately asserted for clean parts, so the detector's job
//! is only the rewritten part's semantic accounting."**
//!
//! **This engine's own current architecture narrows that generic
//! algorithm.** Every write primitive [`EditOpKind`] covers
//! ([`crate::edit::set_run_style_and_reserialize`],
//! [`crate::edit::set_run_color_and_reserialize`],
//! [`crate::edit::set_run_text_and_reserialize`],
//! [`crate::edit::set_shape_transform_and_reserialize`],
//! [`crate::edit::set_shape_fill_and_reserialize`],
//! [`crate::edit::set_shape_line_and_reserialize`],
//! [`crate::edit::set_shape_shadow_and_reserialize`],
//! [`crate::edit::set_paragraph_alignment_and_reserialize`],
//! [`crate::edit::set_paragraph_bullet_and_reserialize`],
//! [`crate::edit::delete_run_and_reserialize`],
//! [`crate::edit::delete_paragraph_and_reserialize`],
//! [`crate::edit::delete_shape_and_reserialize`],
//! [`crate::edit::insert_paragraph_and_reserialize`] (trailing-position
//! calls only — [`EditOpKind::ParagraphInserted`]'s own doc comment),
//! [`crate::edit::insert_run_and_reserialize`] (trailing-position,
//! all-`a:r`-siblings calls only — [`EditOpKind::RunInserted`]'s own doc
//! comment), [`crate::edit::set_slide_background_and_reserialize`]
//! ([`EditOpKind::SlideBackgroundSet`] — this module's own accounting had
//! left this ONE primitive completely unmentioned, neither contracted nor
//! listed among the exclusions below, until an earlier round; see that
//! variant's own doc comment), and
//! [`crate::edit::add_shape_and_reserialize`]/
//! [`crate::edit::add_title_and_reserialize`]'s own fresh-insert path
//! ([`EditOpKind::ShapeInserted`]/[`EditOpKind::TitlePlaceholderInserted`]
//! — this round's own two additions, closing the `p:spTree` "no
//! pre-existing identity" obstacle the module doc comment's own "remaining
//! single-part primitives" paragraph used to name for both;
//! `add_title_and_reserialize`'s own OTHER branch, replacing an
//! already-existing title in place, remains un-contracted — see each
//! variant's own doc comment), and
//! [`crate::edit::reorder_shape_z_order_and_reserialize`]
//! ([`EditOpKind::ShapesReordered`] — a LATER round's own addition, closing
//! the z-order obstacle this paragraph used to name via a soundness
//! argument genuinely different from every op above it; see that variant's
//! own doc comment for why, and the "closing the z-order obstacle"
//! paragraph further below for the full reasoning)) is
//! **part-granularity clean/dirty** (CLAUDE.md's own iron rule): exactly
//! ONE part is ever touched per call (each of the eighteen ends in the
//! same `reassemble_with_edited_part` tail — grepped, not assumed); every
//! other part is raw-copied, byte-identical, unconditionally. `crate::edit`
//! ships write primitives BEYOND those eighteen, and two of them are
//! architecturally outside this narrowing rather than merely un-contracted:
//! `set_run_hyperlink_and_reserialize` writes the target part AND its own
//! `_rels` part in one call (that function's own doc comment; it reaches
//! `rels_part_name`, not `reassemble_with_edited_part`), and
//! `add_slide_and_reserialize` ADDS parts. Contracting either would need a
//! multi-part `touched_part` and a real content-type/relationship-graph
//! differ (see the IO-A4-step-5 paragraph below) — deliberately not built
//! here, and stated rather than silently implied by an unqualified "every
//! write primitive".
//!
//! **The remaining primitives this module still does not contract**
//! (`duplicate_shape_and_reserialize`, `group_shapes_and_reserialize`,
//! `ungroup_shapes_and_reserialize`) share a DIFFERENT real obstacle from
//! the two above, worth naming rather than leaving as an unexplained gap in
//! this list -- **but first, a narrower factual correction of its own**:
//! `duplicate_shape_and_reserialize` is no longer unconditionally
//! single-part either, as of the slice that extended it past `p:sp`/
//! `p:cxnSp` to `p:pic` -- a `p:pic` target with a RESOLVABLE
//! `a:blip@r:embed` mints a fresh relationship row into the part's own
//! `.rels` file too, the identical up-to-TWO-parts shape
//! `set_run_hyperlink_and_reserialize`'s own paragraph above already
//! documents (that function's own doc comment); every other target
//! (`p:sp`/`p:cxnSp`, or a `p:pic` whose `a:blip@r:embed` is absent or
//! unresolvable) stays genuinely single-part, unchanged.
//! `group_shapes_and_reserialize`/`ungroup_shapes_and_reserialize` remain
//! genuinely single-part throughout. `align_children`'s own
//! sibling-matching signature (`ChildSig`) keys purely on TAG NAME, not
//! content, so once more than one same-tag sibling is in play, matching a
//! caller-arbitrary SPLICE POSITION (an insert/duplicate/reorder at an
//! index that is not the tail of its own same-tag run) makes the LCS
//! backtrack pair the WRONG elements — the genuinely-unchanged sibling that
//! got shifted one slot is diffed against its new same-tag neighbor instead
//! of matched to itself, producing a cascade of spurious attribute/text
//! deltas rather than one clean insertion. Only a TRAILING splice (the new/
//! moved element becomes the same-tag run's own new LAST member, so nothing
//! after it shifts) is immune to this — [`EditOpKind::RunDeleted`]/
//! [`EditOpKind::ParagraphDeleted`]/[`EditOpKind::ShapeDeleted`]'s own doc
//! comments below lean on exactly that same trailing-position soundness
//! argument for DELETION, one structural-edit shape this module contracts
//! despite the shared underlying limitation.
//!
//! **An earlier round extended that same trailing-position argument to
//! INSERTION**, for the two structural-edit primitives where it applies
//! cleanly: [`EditOpKind::ParagraphInserted`]/[`EditOpKind::RunInserted`],
//! for [`crate::edit::insert_paragraph_and_reserialize`]/
//! [`crate::edit::insert_run_and_reserialize`]. The missing piece the
//! DELETE ops never needed — pinning down the fresh element's own exact
//! `#k` breadcrumb index, since (unlike a caller-supplied
//! `paragraph_index`/`run_index` naming an EXISTING element) `target_path`'s
//! resolution scheme has no side channel for "how many same-tag siblings
//! existed before this call" — is closed by giving each of those two
//! [`EditOpKind`] variants its own `u32` payload (this enum's first
//! non-unit variants) carrying the SAME `at_index`/`at_run_index` the real
//! call used, so [`contract_covers`](self::contracts::contract_covers) can compute the fresh element's own
//! `#k`-suffixed path directly rather than rediscovering it. That round
//! left both scoped to the TRAILING-splice case only, a caller-arbitrary
//! MIDDLE splice position still hitting the same LCS cascade every other
//! structural op in this list does — stated then as real, buildable
//! future work, closed by a LATER round below.
//!
//! **A LATER round closes that MIDDLE-splice-position gap for both**, via
//! [`locate_spliced_child_by_position`](self::splice::locate_spliced_child_by_position) — not a fifth distinct soundness
//! argument, but a generalization of [`EditOpKind::ShapeDuplicated`]'s own
//! "virtual splice, byte-compare the remainder" technique from
//! IDENTITY-based location (that variant's own AFTER-tree `new_id` lookup)
//! to POSITION-based location: [`crate::edit::insert_paragraph_and_reserialize`]/
//! [`crate::edit::insert_run_and_reserialize`] already hand this module the
//! fresh element's own exact splice index (the SAME `at_index`/
//! `at_run_index` payload the earlier round added), so there is no
//! identity left for `align_children` to guess at all for THIS one
//! element — only a claimed position to verify. The precheck locates the
//! `at_index`/`at_run_index`-th same-tag-or-run-like AFTER-tree child
//! directly (no LCS involved), requires removing it to reproduce the
//! BEFORE-tree's own FULL direct-children list byte-for-byte, position for
//! position (covering every direct child, not only same-tag ones — the
//! identical conservatism [`container_children_multiset_equal`](self::tree_helpers::container_children_multiset_equal)/
//! [`EditOpKind::ShapeDuplicated`]'s own precheck already apply one
//! container level up), and — a SECOND, independent gate — requires the
//! fresh element's own [`emit_inserted_subtree`](self::diff::emit_inserted_subtree) decomposition to conform
//! EXACTLY to [`EditOpKind::ParagraphInserted`]/[`EditOpKind::RunInserted`]'s
//! own EXISTING `contract_covers` arms, reused unchanged (so a fresh
//! subtree carrying anything beyond `synthesize_new_paragraph_xml`/
//! `synthesize_new_run_xml`'s own fixed shape still falls through to
//! unexplained, never silently over-claimed). Either variant's own
//! TRAILING case now passes through this SAME precheck too — it is not a
//! separate code path, since the remainder-congruence property holds at
//! ANY splice position, trailing included; the precheck simply subsumes
//! what the ordinary walk already got right for that one position, rather
//! than special-casing around it. `crates/xenon-model/tests/loss.rs`'s own
//! `paragraph_inserted_in_the_middle_is_explained`/
//! `run_inserted_in_the_middle_is_explained` are the positive proof;
//! `detects_an_unclaimed_shifted_sibling_edit_alongside_a_middle_paragraph_insert_as_unexplained`/
//! `detects_an_unclaimed_shifted_sibling_run_edit_alongside_a_middle_run_insert_as_unexplained`
//! are the negative proof that the byte-exact remainder check specifically
//! (not merely the claimed index looking right) is what makes this sound —
//! a REAL, uncontrived SECOND edit landing on the shifted same-tag sibling
//! breaks the remainder congruence and is correctly NOT absorbed; and
//! `detects_unexpected_content_on_a_middle_inserted_paragraph_as_unexplained`
//! is the proof the second, content-shape gate is independently
//! load-bearing (a hand-corrupted fresh run carrying an unclaimed `a:rPr`
//! is caught even though the remainder congruence genuinely holds).
//!
//! **This round closes the DIFFERENT obstacle the module doc comment used
//! to name for `add_shape_and_reserialize`/`add_title_and_reserialize`**
//! (no PRE-EXISTING identity to anchor against at all, Part-level relative
//! to `p:spTree` — the same shape of obstacle
//! [`EditOpKind::SlideBackgroundSet`] already closed for `p:bg`
//! specifically): [`EditOpKind::ShapeInserted`]/
//! [`EditOpKind::TitlePlaceholderInserted`], anchored at
//! [`EditTarget::Part`] one level shallower than `p:bg` — `p:spTree` is
//! `p:cSld`'s OTHER required-cardinality-one child, reusing that same
//! variant's own resolution path rather than adding a new [`EditTarget`]
//! case. Unlike the paragraph/run pair above, neither primitive accepts a
//! caller-chosen splice position at all —
//! [`crate::edit::add_shape_and_reserialize`]/
//! [`crate::edit::add_title_and_reserialize`]'s own fresh-insert branch
//! always appends via [`crate::emit::emit_part_with_appended_shape`], the
//! identical append mechanism both functions share (that function's own
//! doc comment) — so the TRAILING precondition
//! [`EditOpKind::ParagraphInserted`]'s own doc comment states as a caller
//! obligation (`at_index == body.paragraphs.len()`) holds
//! UNCONDITIONALLY here, never violable through either function's own
//! public signature. The still-needed payload (`at_sp_index`, the same
//! role `at_index`/`at_run_index` already play) exists purely to pin the
//! fresh `p:sp`'s own `#k` breadcrumb — the count of PRE-EXISTING `p:sp`-
//! tagged `p:spTree` children, a per-tag count immune to whatever other
//! shape-node tags (`is_shape_node_tag`) happen to be interspersed,
//! unlike [`EditOpKind::RunInserted`]'s own combined-index caveat one
//! level down. Each fresh `<p:sp>` subtree is otherwise genuinely small
//! and fixed — [`crate::emit::synthesize_new_shape_xml`]/
//! [`crate::emit::synthesize_new_title_placeholder_xml`]'s own doc
//! comments enumerate every element/attribute either can ever write — so
//! [`contract_covers`](self::contracts::contract_covers) enumerates it exhaustively at the same
//! [`emit_inserted_subtree`](self::diff::emit_inserted_subtree)-decomposed, per-attribute granularity every
//! other fresh-subtree contract in this module already uses, rather than a
//! coarse "anything under this path" shortcut. `add_title_and_reserialize`'s
//! OTHER branch — replacing an ALREADY-EXISTING title placeholder's own
//! `p:txBody` in place — is a genuinely different shape of edit (a REPLACE
//! at a caller-found existing shape, not a fresh top-level insertion) and
//! is left un-contracted by this round, stated as an explicit scope
//! boundary rather than silently folded into
//! [`EditOpKind::TitlePlaceholderInserted`]'s own contract.
//!
//! The other three primitives in this paragraph's own opening list each
//! have a DIFFERENT further obstacle beyond mere trailing-position
//! pinning, stated plainly rather than lumped together:
//! `duplicate_shape_and_reserialize`'s clone DOES have an anchor (the
//! original's own `shape_id`) but its own content is an UNBOUNDED copy of
//! whatever the original shape happens to carry, not a small fixed-shape
//! output this module could enumerate the way
//! [`crate::emit::synthesize_new_paragraph_xml`]/
//! [`crate::emit::synthesize_new_run_xml`]/
//! [`crate::emit::synthesize_new_shape_xml`]'s own fixed shapes allow;
//! `group_shapes_and_reserialize`/`ungroup_shapes_and_reserialize` splice at
//! "the position of the earliest target," never the trailing position (that
//! function's own doc comment). All three are left for that future work
//! rather than force-fit here.
//!
//! **A LATER round closes the z-order obstacle this paragraph used to name
//! for `reorder_shape_z_order_and_reserialize`** — via a soundness argument
//! genuinely DIFFERENT in kind from every trailing-position argument above,
//! not a fourth instance of it. `align_children`'s own same-tag-ambiguity
//! problem (this paragraph's own opening reasoning) is real for a reorder at
//! ANY position, trailing included: the shapes a moved shape is swapped
//! PAST are themselves unchanged, ALREADY-EXISTING content, not a genuinely
//! fresh subtree an insertion's own trailing-splice argument can lean on, so
//! no position-based argument closes this primitive the way it closes
//! [`EditOpKind::RunDeleted`]/[`EditOpKind::ParagraphDeleted`]/
//! [`EditOpKind::ShapeDeleted`]/[`EditOpKind::ParagraphInserted`]/
//! [`EditOpKind::RunInserted`]. [`EditOpKind::ShapesReordered`] instead
//! proves soundness WITHOUT ever asking `align_children` to establish
//! per-child identity at all: [`crate::edit::reorder_shape_z_order_and_reserialize`]'s
//! own doc comment guarantees every affected sibling's own bytes are reused
//! 100% verbatim — only which array position each one's already-existing
//! span gets concatenated at changes — so the affected container's direct
//! children form the same byte-span MULTISET before and after, order
//! aside. [`detect_losses`] checks exactly that multiset equality directly
//! (sorted `Vec<&[u8]>` comparison, [`container_children_multiset_equal`](self::tree_helpers::container_children_multiset_equal)),
//! and only when it holds does it skip `align_children` for that ONE
//! container's own children entirely — a targeted bypass of the flawed
//! mechanism, not a smarter replacement for it, and one that only ever
//! SUPPRESSES a diff it has independently proven byte-identical, never
//! hides a real one (a failed multiset check falls through to the ordinary,
//! still-flawed-for-this-case walk, which is the honest, unexplained-loss
//! answer for a genuine concurrent edit — see
//! [`EditOpKind::ShapesReordered`]'s own doc comment for the full argument
//! and `crates/xenon-model/tests/loss.rs`'s own negative-case test for the
//! proof this is not over-forgiving).
//!
//! **This round closes the create-a-group half of the same obstacle
//! [`crate::edit::group_shapes_and_reserialize`]/
//! [`crate::edit::ungroup_shapes_and_reserialize`] were left named for**
//! ([`EditOpKind::ShapesGrouped`]) — a TWO-LEVEL variant of
//! [`EditOpKind::ShapesReordered`]'s own byte-span multiset argument, not a
//! third instance of the SAME argument: a group creation is a
//! removal-plus-insertion (`p:spTree` loses every targeted shape and gains
//! one freshly-synthesized `p:grpSp`), not a permutation, so the multiset
//! compare has to run one level deeper — against the new group's own
//! children, "unwrapped" back out — rather than at one single container on
//! both sides. See that variant's own doc comment for the full argument,
//! and its "Why this does NOT extend to `ungroup_shapes_and_reserialize`"
//! section for why the mathematical inverse does not get the same
//! treatment in this round: `ungroup_shapes_and_reserialize` genuinely
//! REWRITES each promoted child's own `a:off`/`a:ext` to compensate for the
//! dissolved group's own coordinate transform (that function's own doc
//! comment, [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`]),
//! so a promoted child's own bytes are provably NOT identical to what the
//! group used to carry — the byte-span-multiset premise both
//! [`EditOpKind::ShapesReordered`] and [`EditOpKind::ShapesGrouped`] depend
//! on does not hold for that direction at all, not merely an unproven
//! extension of it.
//!
//! **A LATER round closes that other half anyway** ([`EditOpKind::ShapesUngrouped`])
//! — not by extending the byte-span-multiset argument the paragraph just
//! above shows genuinely does not apply, but via a structurally different
//! one: **positional splice-congruence**.
//! [`crate::edit::ungroup_shapes_and_reserialize`]'s own writer behavior
//! (`crate::emit::emit_sp_tree_with_ungrouped_group`'s own doc comment) is
//! deterministic and stated plainly — every non-group sibling keeps its own
//! exact position, and the dissolved group's own children are promoted, in
//! their own original relative order, into exactly the group's former slot,
//! nowhere else. That claim is not trusted blindly: [`detect_losses`]'s own
//! precheck splices the group's own BEFORE-tree children into its own slot
//! and requires the result to match `p:spTree`'s own REAL AFTER-tree
//! children exactly, position for position (length and tag both), before
//! ever pairing anything — a cheap, purely structural gate a genuine
//! concurrent structural edit elsewhere in `p:spTree` cannot pass. Only once
//! that holds does it pair each promoted child directly BY POSITION (no
//! `align_children` guesswork at all) and run the ordinary
//! [`diff_element`](self::diff::diff_element) walk on each pair, requiring every delta produced to
//! match a narrow, per-child `a:xfrm`-only contract — see
//! [`EditOpKind::ShapesUngrouped`]'s own doc comment for the full argument.
//!
//! **This round closes `duplicate_shape_and_reserialize`'s own single-part
//! cases too** ([`EditOpKind::ShapeDuplicated`]) — the LAST of the three
//! primitives the "remaining primitives this module still does not
//! contract" paragraph above named, and via yet a FOURTH distinct
//! soundness argument: the clone is a literal byte-span copy of the
//! original (unlike a group's freshly-SYNTHESIZED wrapper), so this
//! contract never needs `align_children`/positional-splice machinery at
//! all to explain the clone's own content — it pairs original against
//! clone directly by identity and requires exactly one delta (the minted
//! `p:cNvPr@id`), while the container-level insertion itself reuses a
//! simpler "remove the clone by identity, the remainder must equal the
//! before-list" check that (unlike [`EditOpKind::ParagraphInserted`]/
//! [`EditOpKind::RunInserted`]/[`EditOpKind::ShapeInserted`]'s own
//! TRAILING-only payload-pinned index) is sound at ANY insertion position.
//! Scoped to `p:sp`/`p:cxnSp` targets only this round — see that variant's
//! own doc comment's "Scope, precisely" section for exactly why `p:pic`/
//! `p:graphicFrame` remain open.
//!
//! This module reads IO-A4's generic
//! "join part sets, byte-compare common parts" steps (2-3) through that
//! lens rather than building a second, independent "are the other parts
//! untouched" mechanism next to the one
//! `crates/xenon-model/tests/edit.rs`'s own `assert_only_named_part_changed`
//! helper already established ad hoc in every write-primitive test this
//! session wrote: (a) for every part OTHER than the caller-identified
//! `touched_part`, this module requires **byte-for-byte identity of the
//! ZIP member's own compressed bytes** (ZIP method, CRC32, and raw
//! compressed bytes all compared) — IO-REQ-7's own stronger clean-part
//! guarantee ("clean parts stream back raw bytes — byte-identical by
//! construction"), not merely decompressed-content equivalence, and
//! exactly what `assert_only_named_part_changed` already checked by hand;
//! that test helper now DELEGATES to [`detect_losses`] (see
//! `crates/xenon-model/tests/edit.rs`) rather than maintaining its own,
//! second copy of this check, per this task's own explicit instruction not
//! to keep two independent "are the other parts untouched" mechanisms
//! going forward. (b) For the ONE touched part specifically: a genuine
//! STRUCTURAL diff (element counts, attribute presence/value changes,
//! text-node content changes) walked via [`xenon_xml::rawtree::RawTree`]
//! over the before/after part bytes — never a second, independent XML
//! parser (this module reuses the exact same production `RawTree` parser
//! [`crate::edit`]/[`crate::lift`] already use, matching B.20's own "the
//! detector reuses the production reader" property, generalized here from
//! "container reader" to "XML parser" since this engine's own dirty-part
//! writer operates at the XML-tree level, not merely the ZIP-member
//! level).
//!
//! IO-A4 step 5 (content-type map / relationship-edge comparison) is,
//! under this same narrowing, subsumed by (a) above: `[Content_Types].xml`
//! and every `*.rels` part are themselves ordinary ZIP members with
//! ordinary part names, and no op this module's own [`EditOpKind`]
//! enumerates ever touches either one — so byte-identity on those members
//! (already required by (a)) is the correct, sufficient check for the
//! current op surface, not a gap. A real semantic content-type-map/
//! relationship-graph differ would be needed the day an op that legally
//! mutates either one ships; none does yet, so building one now would be
//! speculative, untested machinery — this is stated honestly as a scope
//! boundary, not silently assumed complete.
//!
//! **Deliberate deviations from the task's own suggested function
//! shape.** The originally suggested signature was
//! `fn detect_losses(before, after, touched_part, applied_ops) -> LossSummary`.
//! Two changes, both load-bearing, both explained here rather than left
//! silent:
//!
//! 1. **Returns `Result<LossSummary, LossDetectError>`, not a bare
//!    `LossSummary`.** IO-A4 step 1 itself is fallible ("parse output
//!    bytes as OPC — must succeed, else `InvalidOutput`, release
//!    blocker") and this module's own target-resolution step (below) can
//!    likewise fail against genuinely malformed/mismatched input. Every
//!    other fallible entry point in this crate ([`crate::edit`]'s own four
//!    functions) reports a typed, named error rather than silently
//!    returning a default/empty value on failure (REL-REQ-5) — a
//!    `detect_losses` that quietly returned
//!    `LossSummary{explained: vec![], unexplained: vec![]}` when it
//!    couldn't even parse the "after" bytes would be actively dangerous
//!    for a function whose entire purpose is catching silent loss.
//! 2. **Takes an additional `target: Option<EditTarget>` parameter.** This
//!    is the one genuinely necessary addition, and the reasoning matters:
//!    without knowing WHICH run or shape an edit targeted, a per-op
//!    contract can only pattern-match on tag/attribute SHAPE (e.g. "some
//!    `a:t` changed somewhere"), not ANCHOR that shape to the right
//!    location in the tree. That is fatal to the exact property this
//!    module exists to prove: the task's own adversarial test wants
//!    `detect_losses` to catch "a SECOND run's own text also changed"
//!    when only one run's text-set was claimed — but a second run's `a:t`
//!    changing has EXACTLY the same tag-level shape as the real edit's own
//!    `a:t` change. Only the tree LOCATION differs. `target` lets every
//!    contract in [`contract_covers`](self::contracts::contract_covers) require `delta.path` to fall under
//!    the target's own resolved breadcrumb (see "Path anchoring" below),
//!    which is what makes the adversarial test possible to satisfy
//!    honestly rather than by accident. `target: None` (used by
//!    `assert_only_named_part_changed`'s own delegation, which has no
//!    single shape/run identity to offer — it is called after every kind
//!    of edit in that test file) degrades gracefully: no delta in the
//!    touched part is ever explained, so every delta lands in
//!    `unexplained` — exactly right for a caller that only cares whether
//!    parts OTHER than `touched_part` stayed clean, and filters
//!    `unexplained` down to rows whose own `part` differs from
//!    `touched_part` before asserting (see that helper).
//!
//! **Path anchoring and the same-tag-sibling addressing scheme.** Every
//! [`LossRow`]/internal `Delta` carries a `path`: a `/`-joined
//! breadcrumb of `tag#k` segments (`k` = how many earlier siblings share
//! that exact tag name, 0-based — [`child_paths`](self::tree_helpers::child_paths)'s own scheme,
//! deliberately NOT "index among all children regardless of tag": this
//! makes a path segment's own `k` directly comparable to
//! `paragraph_index`/`run_index`'s own "index among same-kind siblings"
//! meaning `crate::edit::find_run_mut` already uses, so
//! [`resolve_target_path`](self::target::resolve_target_path) (which walks the identical scheme from
//! `(shape_id, paragraph_index, run_index)`/`shape_id` alone) and
//! [`diff_element`](self::diff::diff_element)'s own independent walk (which discovers paths purely
//! structurally, comparing before/after) always agree on the same
//! element's own path string, with no second identity-resolution
//! mechanism to drift out of sync). This scheme resolves element identity
//! by **literal tag-name prefix match** (`p:sp`, `a:rPr`, `a:xfrm`, ...),
//! not namespace-URI resolution the way [`crate::lift`]'s own `NsIndex`
//! does — every fixture in this crate's own test corpus, and every
//! realistic `.pptx` this engine's own spec targets, uses the standard
//! `p:`/`a:` prefix convention; a document that rebinds the OOXML
//! presentation/drawingml namespaces to different prefixes would not be
//! correctly walked by [`find_shape_node`](self::target::find_shape_node)/`find_run_in_shape`. Stated
//! plainly as a narrow, real gap (matching this crate's own established
//! "narrower than the full addressable surface, stated honestly" posture,
//! [`crate::edit`]'s own module doc comment), not silently assumed away.
//!
//! **Text-content comparison: a deliberate span-based, not child-based,
//! rule.** [`diff_element`](self::diff::diff_element) special-cases any matched element pair where NEITHER
//! side has any Element-kind child: instead of aligning child-by-child,
//! it byte-compares the element's own raw inner content (the span between
//! its start and end tags) directly. This matters for correctness, not
//! just simplicity: [`xenon_xml::rawtree::RawTree`] materializes character
//! references (`&amp;`, `&#65;`, ...) as separate [`xenon_xml::rawtree::RawKind::Ref`]
//! sibling nodes, not inline text — so `<a:t>Tom &amp; Jerry</a:t>` parses
//! as three children (`Text`, `Ref`, `Text`), while a same-element run with
//! no entities parses as one. A naive child-by-child alignment would then
//! see a spurious count change on every edit that happens to introduce or
//! remove an escaped character, even though the actual, correct
//! characterization is "this element's text content changed" — one
//! [`DeltaKind::TextChanged`] row, matching
//! [`EditOpKind::RunTextSet`]'s own contract, regardless of how many
//! `Text`/`Ref` nodes either side's content happens to split into.
//!
//! **Reuse direction for `assert_only_named_part_changed`.**
//! `crates/xenon-model/tests/edit.rs`'s own `assert_only_named_part_changed`
//! (called by every write-primitive test this session wrote) now delegates
//! to [`detect_losses`] rather than maintaining its own independent
//! byte-compare loop — built the direction this task's own instructions
//! asked for ("build `detect_losses` first and have that test helper
//! delegate to it"). Every prior test in that file still passes unmodified
//! (verified by running the full `xenon-model` test suite after the
//! refactor); the helper's own externally-visible contract ("every part
//! other than `edited_part` must be byte-identical") is unchanged.
//!
//! **Not contracted: `crate::edit::replace_parts_and_reserialize_recording`**
//! (`set_theme`). It declares each part it rewrites at that part's root,
//! because a restyle may change any colour or face in it; there is no
//! narrower place to hold it to.

mod contracts;
mod detect;
mod diff;
mod op_kind;
mod splice;
mod target;
mod tree_helpers;
mod types;

pub use self::detect::detect_losses;
pub use self::op_kind::EditOpKind;
pub use self::types::{DeltaKind, EditTarget, LossDetectError, LossRow, LossSummary, Side};
