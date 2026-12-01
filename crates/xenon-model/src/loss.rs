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
//! genuinely single-part throughout. [`align_children`]'s own
//! sibling-matching signature ([`ChildSig`]) keys purely on TAG NAME, not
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
//! call used, so [`contract_covers`] can compute the fresh element's own
//! `#k`-suffixed path directly rather than rediscovering it. That round
//! left both scoped to the TRAILING-splice case only, a caller-arbitrary
//! MIDDLE splice position still hitting the same LCS cascade every other
//! structural op in this list does — stated then as real, buildable
//! future work, closed by a LATER round below.
//!
//! **A LATER round closes that MIDDLE-splice-position gap for both**, via
//! [`locate_spliced_child_by_position`] — not a fifth distinct soundness
//! argument, but a generalization of [`EditOpKind::ShapeDuplicated`]'s own
//! "virtual splice, byte-compare the remainder" technique from
//! IDENTITY-based location (that variant's own AFTER-tree `new_id` lookup)
//! to POSITION-based location: [`crate::edit::insert_paragraph_and_reserialize`]/
//! [`crate::edit::insert_run_and_reserialize`] already hand this module the
//! fresh element's own exact splice index (the SAME `at_index`/
//! `at_run_index` payload the earlier round added), so there is no
//! identity left for [`align_children`] to guess at all for THIS one
//! element — only a claimed position to verify. The precheck locates the
//! `at_index`/`at_run_index`-th same-tag-or-run-like AFTER-tree child
//! directly (no LCS involved), requires removing it to reproduce the
//! BEFORE-tree's own FULL direct-children list byte-for-byte, position for
//! position (covering every direct child, not only same-tag ones — the
//! identical conservatism [`container_children_multiset_equal`]/
//! [`EditOpKind::ShapeDuplicated`]'s own precheck already apply one
//! container level up), and — a SECOND, independent gate — requires the
//! fresh element's own [`emit_inserted_subtree`] decomposition to conform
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
//! shape-node tags ([`is_shape_node_tag`]) happen to be interspersed,
//! unlike [`EditOpKind::RunInserted`]'s own combined-index caveat one
//! level down. Each fresh `<p:sp>` subtree is otherwise genuinely small
//! and fixed — [`crate::emit::synthesize_new_shape_xml`]/
//! [`crate::emit::synthesize_new_title_placeholder_xml`]'s own doc
//! comments enumerate every element/attribute either can ever write — so
//! [`contract_covers`] enumerates it exhaustively at the same
//! [`emit_inserted_subtree`]-decomposed, per-attribute granularity every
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
//! not a fourth instance of it. [`align_children`]'s own same-tag-ambiguity
//! problem (this paragraph's own opening reasoning) is real for a reorder at
//! ANY position, trailing included: the shapes a moved shape is swapped
//! PAST are themselves unchanged, ALREADY-EXISTING content, not a genuinely
//! fresh subtree an insertion's own trailing-splice argument can lean on, so
//! no position-based argument closes this primitive the way it closes
//! [`EditOpKind::RunDeleted`]/[`EditOpKind::ParagraphDeleted`]/
//! [`EditOpKind::ShapeDeleted`]/[`EditOpKind::ParagraphInserted`]/
//! [`EditOpKind::RunInserted`]. [`EditOpKind::ShapesReordered`] instead
//! proves soundness WITHOUT ever asking [`align_children`] to establish
//! per-child identity at all: [`crate::edit::reorder_shape_z_order_and_reserialize`]'s
//! own doc comment guarantees every affected sibling's own bytes are reused
//! 100% verbatim — only which array position each one's already-existing
//! span gets concatenated at changes — so the affected container's direct
//! children form the same byte-span MULTISET before and after, order
//! aside. [`detect_losses`] checks exactly that multiset equality directly
//! (sorted `Vec<&[u8]>` comparison, [`container_children_multiset_equal`]),
//! and only when it holds does it skip [`align_children`] for that ONE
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
//! ([`crate::emit::emit_sp_tree_with_ungrouped_group`]'s own doc comment) is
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
//! [`align_children`] guesswork at all) and run the ordinary
//! [`diff_element`] walk on each pair, requiring every delta produced to
//! match a narrow, per-child `a:xfrm`-only contract — see
//! [`EditOpKind::ShapesUngrouped`]'s own doc comment for the full argument.
//!
//! **This round closes `duplicate_shape_and_reserialize`'s own single-part
//! cases too** ([`EditOpKind::ShapeDuplicated`]) — the LAST of the three
//! primitives the "remaining primitives this module still does not
//! contract" paragraph above named, and via yet a FOURTH distinct
//! soundness argument: the clone is a literal byte-span copy of the
//! original (unlike a group's freshly-SYNTHESIZED wrapper), so this
//! contract never needs [`align_children`]/positional-splice machinery at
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
//!    contract in [`contract_covers`] require `delta.path` to fall under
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
//! that exact tag name, 0-based — [`child_paths`]'s own scheme,
//! deliberately NOT "index among all children regardless of tag": this
//! makes a path segment's own `k` directly comparable to
//! `paragraph_index`/`run_index`'s own "index among same-kind siblings"
//! meaning `crate::edit::find_run_mut` already uses, so
//! [`resolve_target_path`] (which walks the identical scheme from
//! `(shape_id, paragraph_index, run_index)`/`shape_id` alone) and
//! [`diff_element`]'s own independent walk (which discovers paths purely
//! structurally, comparing before/after) always agree on the same
//! element's own path string, with no second identity-resolution
//! mechanism to drift out of sync). This scheme resolves element identity
//! by **literal tag-name prefix match** (`p:sp`, `a:rPr`, `a:xfrm`, ...),
//! not namespace-URI resolution the way [`crate::lift`]'s own `NsIndex`
//! does — every fixture in this crate's own test corpus, and every
//! realistic `.pptx` this engine's own spec targets, uses the standard
//! `p:`/`a:` prefix convention; a document that rebinds the OOXML
//! presentation/drawingml namespaces to different prefixes would not be
//! correctly walked by [`find_shape_node`]/[`find_run_in_shape`]. Stated
//! plainly as a narrow, real gap (matching this crate's own established
//! "narrower than the full addressable surface, stated honestly" posture,
//! [`crate::edit`]'s own module doc comment), not silently assumed away.
//!
//! **Text-content comparison: a deliberate span-based, not child-based,
//! rule.** [`diff_element`] special-cases any matched element pair where NEITHER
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
use std::collections::BTreeMap;

use xenon_opc::container::{
    read_inventory, read_member_bytes, read_member_raw_bytes, ContainerError, MemberEntry,
    OpcLimits, PartInventory,
};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawAttr, RawKind, RawTree, Span, XmlError};

use crate::object_id::ObjectId;

/// Package-level pseudo-part name used for [`DeltaKind::MemberOrderChanged`]
/// rows, which concern the whole member sequence rather than any one part.
const PACKAGE_LEVEL: &str = "<package>";

/// Which side of a before/after comparison a [`LossDetectError`] concerns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The pre-edit (input) bytes.
    Before,
    /// The post-edit (output) bytes — IO-A4 step 1's own "must succeed,
    /// else `InvalidOutput`, release blocker" side.
    After,
}

impl core::fmt::Display for Side {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Side::Before => write!(f, "before"),
            Side::After => write!(f, "after"),
        }
    }
}

/// Failures from [`detect_losses`] itself — distinct from every other
/// `*Error` enum in this crate (own small catalog, not the frozen SPEC-07
/// 16-code catalog — this function sits outside it, the same posture
/// [`crate::edit::EditError`]'s own doc comment already states for its own
/// catalog).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LossDetectError {
    /// The container layer refused one side's bytes or a member's data.
    Container {
        /// Which side's bytes failed to read.
        side: Side,
        /// The underlying container error.
        error: ContainerError,
    },
    /// `touched_part` has no matching member (by normalized part name) in
    /// one side's own inventory — a caller precondition violation (the
    /// touched part is asserted by the caller, not discovered), reported
    /// rather than silently treated as "no delta" or panicked (REL-REQ-5).
    PartNotFound {
        /// Which side is missing the part.
        side: Side,
        /// The part name that was looked up.
        name: String,
    },
    /// The named part's bytes did not parse as XML on one side.
    Xml {
        /// Which side failed to parse.
        side: Side,
        /// The part name being parsed.
        part: String,
        /// The underlying XML error.
        error: XmlError,
    },
    /// `target` was `Some(..)` but [`resolve_target_path`] could not find
    /// that shape (by `cNvPr@id` re-derivation against `touched_part`) in
    /// the BEFORE tree, or — for [`EditTarget::Paragraph`]/
    /// [`EditTarget::Run`] — could not find the given
    /// `paragraph_index`(`/run_index`) within it, or — for
    /// [`EditTarget::Part`] — could not find `p:cSld` itself in the BEFORE
    /// tree (`shape_id: None` in that one case; every real shape-bearing
    /// part has one, so this is not reachable against a genuinely
    /// shape-bearing part, but stated rather than assumed — REL-REQ-5).
    /// Target identity is always resolved against the BEFORE bytes only
    /// (SPEC-01 identity is stable for the engine lifetime; every op in
    /// this crate's own current surface mutates WITHIN one existing
    /// run/shape/part, never inserts/removes a sibling shape/paragraph/run
    /// ahead of it, so the same breadcrumb path is valid on the AFTER side
    /// too — see the module doc comment's "Path anchoring" section).
    TargetNotFound {
        /// The shape identity that could not be resolved, or `None` for
        /// [`EditTarget::Part`]'s own shape-less failure case.
        shape_id: Option<ObjectId>,
    },
}

impl core::fmt::Display for LossDetectError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            LossDetectError::Container { side, error } => write!(f, "{side} bytes: {error}"),
            LossDetectError::PartNotFound { side, name } => {
                write!(f, "{side} bytes: no such part: {name}")
            }
            LossDetectError::Xml { side, part, error } => {
                write!(f, "{side} bytes: part {part}: {error}")
            }
            LossDetectError::TargetNotFound {
                shape_id: Some(shape_id),
            } => write!(
                f,
                "edit target not found in before-bytes: shape_id={}",
                shape_id.to_hex()
            ),
            LossDetectError::TargetNotFound { shape_id: None } => write!(
                f,
                "edit target not found in before-bytes: part-level target (p:cSld)"
            ),
        }
    }
}

impl std::error::Error for LossDetectError {}

/// The op surface this detector carries a typed delta contract for --
/// enumerated from [`crate::edit::RunStyleEdit`]'s five combinable fields
/// (`color_rgb`/`bold`/`italic`/`underline`/`size_centipt`, each split into
/// its own variant here rather than folded into one coarse `RunStyleSet`,
/// matching how this crate already ships them as independently settable
/// fields), [`crate::edit::set_run_text_and_reserialize`]'s own text-only
/// op, and [`crate::edit::ShapeTransformEdit`]'s five combinable fields
/// (`off`/`ext`/`rot_60kdeg`/`flip_h`/`flip_v`, `flip_h`/`flip_v` split into
/// two variants rather than one `ShapeFlipSet` for the same reason --
/// [`crate::edit::ShapeTransformEdit`] lets a caller touch either axis
/// alone). Deliberately not scoped to only the three ops SPEC-07 itself
/// currently freezes (`set_run_text`/`set_shape_transform`/`reset_all`) --
/// this crate has already shipped more granular ops than that, and this
/// detector should be usable against every one of them today.
///
/// **The four shape/paragraph-level ops below join the same scheme.**
/// [`crate::edit::set_shape_fill_and_reserialize`],
/// [`crate::edit::set_shape_line_and_reserialize`],
/// [`crate::edit::set_shape_shadow_and_reserialize`] and
/// [`crate::edit::set_paragraph_alignment_and_reserialize`] are contractible
/// for a reason worth naming rather than assuming: each one **REJECTS**
/// pre-existing content it does not recognize instead of silently
/// overwriting it (`EditError::UnsupportedExistingFill`/
/// `UnsupportedExistingLineFill`/`UnsupportedExistingEffect`/
/// `ParagraphHasUnparseableProperties`, each variant's own doc comment).
/// That rejection is what bounds the set of shapes their output can take:
/// a fill edit can only ever land on a slot that was absent, `a:noFill`, or
/// `a:solidFill` — never `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`,
/// which never reach the emitter at all — so the contract below can
/// enumerate the reachable delta shapes exhaustively instead of
/// approximating them. Field-granularity follows the same rule the run/
/// transform ops already set: [`crate::edit::ShapeLineEdit`]'s two
/// independently-optional fields (`rgb_hex`/`width_emu`) get two variants,
/// while [`crate::edit::ShapeFillEdit`] (an indivisible `Solid`-or-`None`
/// choice) and [`crate::edit::ShapeShadowEdit`] (every field required, whole
/// slot replaced wholesale — that type's own doc comment) get one each.
///
/// **A fifth op joins the same "rejects unrecognized pre-existing content"
/// scheme**: [`crate::edit::set_paragraph_bullet_and_reserialize`]
/// ([`EditOpKind::ParagraphBulletSet`]) rejects an unparseable pre-existing
/// `a:pPr` exactly the way [`crate::edit::set_paragraph_alignment_and_reserialize`]
/// does (`EditError::ParagraphBulletHasUnparseableProperties`, a distinct
/// variant from that op's own `ParagraphHasUnparseableProperties` — two
/// different guards, not a typo), and its own bullet-choice write surface
/// (`a:buNone`/`a:buChar`/`a:buAutoNum`, [`crate::emit::BulletWrite`]) is
/// exactly as closed as [`EditOpKind::ShapeFillSet`]'s two-tag fill choice —
/// `a:buBlip` (ECMA's fourth `EG_TextBullet` member) is never written by
/// this primitive and is not [`crate::tree::BulletKind`]-typed on the READ
/// side either, so this contract, like [`EditOpKind::ShapeFillSet`]'s own
/// doc comment states for its narrower-than-ECMA fill vocabulary, only ever
/// needs to recognize the three tags the primitive can actually produce.
///
/// **Three more ops cover this crate's first DELETE primitives**
/// ([`EditOpKind::RunDeleted`]/[`EditOpKind::ParagraphDeleted`]/
/// [`EditOpKind::ShapeDeleted`], for
/// [`crate::edit::delete_run_and_reserialize`]/
/// [`crate::edit::delete_paragraph_and_reserialize`]/
/// [`crate::edit::delete_shape_and_reserialize`]) — a structurally
/// DIFFERENT shape of contract from every op above: a deletion's own delta
/// is a single [`DeltaKind::ElementRemoved`] row at the target's own PARENT
/// path ([`removed_kind`] never recurses into what it removes, unlike
/// [`emit_inserted_subtree`]), so there is no per-attribute/per-child
/// vocabulary to enumerate at all. The real constraint these three carry
/// instead is POSITIONAL, not vocabulary-shaped — see each variant's own
/// doc comment, and the module doc comment's "remaining single-part
/// primitives this module still does not contract" paragraph for the
/// shared [`align_children`] limitation this soundness argument turns on.
///
/// [`contract_covers`] matches this enum EXHAUSTIVELY (no wildcard arm):
/// adding a variant here without adding its own delta contract there is a
/// compile error, the mechanical form of App K B.20's own "adding a
/// whitelist op without its delta contract fails the build" requirement.
///
/// **Not [`Copy`]** — [`EditOpKind::ShapesGrouped`]'s own `shape_ids: Vec<
/// ObjectId>` field is the first non-`Copy` payload this enum carries, so
/// the derive list drops `Copy` (added by that variant's own round) in
/// favor of `Clone` alone; [`detect_losses`]'s own one call site that used
/// to copy an `&EditOpKind` out of `applied_ops` now clones it instead
/// (`contract_covers` itself is unaffected — it still takes an owned
/// `EditOpKind` by value, same signature as before).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditOpKind {
    /// [`crate::tree::RunProps::set_solid_fill_rgb`]. Contract: an
    /// attribute-value change on the target run's own
    /// `a:rPr/a:solidFill/a:srgbClr@val`; OR, if no color was authored at
    /// all before, a fresh `a:solidFill` insertion under `a:rPr`; OR, if a
    /// non-sRGB color choice (`a:schemeClr`/`a:sysClr`/`a:prstClr`/
    /// `a:scrgbClr`/`a:hslClr`) was authored before (`set_solid_fill_rgb`
    /// always writes a fresh `a:srgbClr`, regardless of what was there),
    /// the old color-choice element's removal alongside the new
    /// `a:srgbClr`'s insertion, both under `a:solidFill`.
    RunColorSet,
    /// [`crate::tree::RunProps::set_bold`]. Contract: an attribute
    /// add/change on the target run's own `a:rPr@b`.
    RunBoldSet,
    /// [`crate::tree::RunProps::set_italic`]. Contract: an attribute
    /// add/change on the target run's own `a:rPr@i`.
    RunItalicSet,
    /// [`crate::tree::RunProps::set_underline`]/`set_underline_kind`.
    /// Contract: an attribute add/change on the target run's own
    /// `a:rPr@u`.
    RunUnderlineSet,
    /// [`crate::tree::RunProps::set_size_centipt`]. Contract: an attribute
    /// add/change on the target run's own `a:rPr@sz`.
    RunSizeSet,
    /// [`crate::tree::RunProps::set_strike`]. Contract: an attribute
    /// add/change on the target run's own `a:rPr@strike`.
    RunStrikeSet,
    /// [`crate::tree::RunProps::set_caps`]. Contract: an attribute
    /// add/change on the target run's own `a:rPr@cap`.
    RunCapsSet,
    /// [`crate::tree::RunProps::set_tracking_centipt`]. Contract: an
    /// attribute add/change on the target run's own `a:rPr@spc`.
    RunTrackingSet,
    /// [`crate::tree::RunProps::set_baseline_pct1000`]. Contract: an
    /// attribute add/change on the target run's own `a:rPr@baseline`.
    RunBaselineSet,
    /// [`crate::tree::RunProps::set_highlight_rgb`], or the highlight's
    /// removal ([`crate::edit::RunStyleEdit::highlight_clear`]). Contract:
    /// the fresh `a:highlight` under the target run's own `a:rPr`, its
    /// `a:srgbClr` child, and -- when one was already there -- the old
    /// colour choice's removal; or, for a removal, the one `a:highlight`
    /// under that `a:rPr` going and nothing else. The same shape as
    /// [`EditOpKind::RunColorSet`] one slot over, because it is the same
    /// `<wrapper><a:srgbClr val=.../></wrapper>` write at a different
    /// element.
    RunHighlightSet,
    /// [`crate::tree::RunProps::set_latin_typeface`]. Contract: an
    /// `a:latin` insertion under the target run's own `a:rPr`, or an
    /// attribute change on an existing `a:latin@typeface`.
    RunFontSet,
    /// [`crate::edit::set_run_text_and_reserialize`]. Contract: exactly one
    /// text-node content change under the target run's own `a:t`; OR, if
    /// the run had no `a:t` at all before, a fresh `a:t` insertion directly
    /// under the run (`a:r`/`a:br`/`a:fld`) itself.
    RunTextSet,
    /// [`crate::tree::Xfrm::set_off`]. Contract: an attribute-value change
    /// on the target shape's own `a:xfrm/a:off@x`/`@y`; OR, if `a:xfrm`
    /// already existed but `a:off` did not, a fresh `a:off` insertion under
    /// it; OR, if `a:xfrm` itself did not exist at all, its own fresh
    /// insertion under `p:spPr` (shared with every other shape-transform
    /// op below — a freshly-created `a:xfrm` bundles whatever subset of
    /// off/ext/rot/flipH/flipV this call touched into one new element; see
    /// [`crate::emit`]'s own `emit_xfrm` doc comment for why untouched
    /// attributes are omitted rather than written at their default on that
    /// path).
    ShapeOffsetSet,
    /// [`crate::tree::Xfrm::set_ext`]. Contract: the `a:ext` counterpart of
    /// [`EditOpKind::ShapeOffsetSet`] — an attribute-value change on
    /// `a:xfrm/a:ext@cx`/`@cy`; OR a fresh `a:ext` insertion under an
    /// already-existing `a:xfrm`; OR a fresh `a:xfrm` insertion (shared
    /// shape, see [`EditOpKind::ShapeOffsetSet`]'s own doc comment).
    ShapeExtentSet,
    /// [`crate::tree::Xfrm::set_rotation`]. Contract: an attribute
    /// add/change on the target shape's own `a:xfrm@rot`; OR a fresh
    /// `a:xfrm` insertion (shared shape, see
    /// [`EditOpKind::ShapeOffsetSet`]'s own doc comment).
    ShapeRotationSet,
    /// [`crate::tree::Xfrm::set_flip_h`]. Contract: an attribute
    /// add/change on `a:xfrm@flipH`; OR a fresh `a:xfrm` insertion (shared
    /// shape).
    ShapeFlipHSet,
    /// [`crate::tree::Xfrm::set_flip_v`]. Contract: an attribute
    /// add/change on `a:xfrm@flipV`; OR a fresh `a:xfrm` insertion (shared
    /// shape).
    ShapeFlipVSet,
    /// [`crate::edit::set_shape_fill_and_reserialize`] --
    /// `p:spPr`'s own direct `EG_FillProperties` slot, ONE variant for both
    /// [`crate::edit::ShapeFillEdit::Solid`] and
    /// [`crate::edit::ShapeFillEdit::None`] (that type is an indivisible
    /// choice, not a combinable field set).
    ///
    /// Contract, tracking `crate::emit::emit_sp_pr_fill`'s own three real
    /// output shapes: (a) the slot was empty, so a whole `a:noFill` or
    /// `a:solidFill`/`a:srgbClr` subtree is fresh-inserted under `p:spPr`;
    /// (b) the slot held the OTHER recognized choice, so the old one is
    /// removed and the new one inserted at the same place; (c) the slot
    /// already held an `a:solidFill` and only its own color child changes
    /// (`@val` on a matched `a:srgbClr`, or the removal of a non-sRGB
    /// `EG_ColorChoice` alongside a fresh `a:srgbClr` — the identical shape
    /// [`EditOpKind::RunColorSet`] already contracts one level down, since
    /// both go through `crate::emit::render_solid_fill_bytes`).
    ///
    /// Only `a:noFill`/`a:solidFill` are accepted as the REMOVED tag
    /// ([`is_replaceable_fill_choice_tag`]): the primitive rejects a
    /// pre-existing `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill` with
    /// `EditError::UnsupportedExistingFill` before emitting anything, so a
    /// delta removing one of those is by construction NOT this op's doing
    /// and must stay unexplained.
    ///
    /// **Deliberately NOT covered** (so it lands in
    /// [`LossSummary::unexplained`], which is the honest answer): content
    /// nested inside a replaced `a:solidFill` that the wholesale rewrite
    /// discards — e.g. an `a:alpha`/`a:lumMod` child of the previous
    /// `a:srgbClr`. That is real, silent fidelity loss, and this contract
    /// declines to launder it.
    ShapeFillSet,
    /// [`crate::edit::set_shape_line_and_reserialize`]'s own
    /// [`crate::edit::ShapeLineEdit::rgb_hex`] field --
    /// `p:spPr/a:ln`'s own nested `EG_LineFillProperties` slot.
    ///
    /// Contract: a fresh `a:ln` insertion under `p:spPr` (shared with
    /// [`EditOpKind::ShapeLineWidthSet`] — ONE call inserting a brand-new
    /// `a:ln` bundles whichever of the two fields it touched into that one
    /// element, exactly the way a fresh `a:xfrm` bundles the transform
    /// fields; see [`EditOpKind::ShapeOffsetSet`]'s own doc comment and
    /// [`emit_inserted_subtree`]'s "Why this exists" section for why the
    /// SHARED clause alone can never explain the other field's attribute);
    /// OR a fresh `a:solidFill` insertion / recognized-fill-choice removal
    /// under `a:ln`; OR the `a:srgbClr` insertion / non-sRGB colour-choice
    /// removal under that `a:solidFill`; OR an `@val` touch on
    /// `a:ln/a:solidFill/a:srgbClr`.
    ///
    /// Same rejection-bounded reasoning as [`EditOpKind::ShapeFillSet`]:
    /// `EditError::UnsupportedExistingLineFill` keeps
    /// `a:gradFill`/`a:pattFill`/`a:grpFill` out of the emitter entirely,
    /// so only `a:noFill`/`a:solidFill` are reachable removals.
    ShapeLineColorSet,
    /// [`crate::edit::set_shape_line_and_reserialize`]'s own
    /// [`crate::edit::ShapeLineEdit::width_emu`] field. Contract: an
    /// attribute add/change on `p:spPr/a:ln@w`; OR a fresh `a:ln` insertion
    /// (shared with [`EditOpKind::ShapeLineColorSet`], see there).
    ShapeLineWidthSet,
    /// [`crate::edit::set_shape_line_and_reserialize`]'s own four STYLE
    /// fields -- `cap`, `dash`, `join` and the two line ends. Contract:
    /// an attribute add/change on `p:spPr/a:ln@cap`; the insertion of
    /// `a:prstDash`/`a:round`/`a:bevel`/`a:miter`/`a:headEnd`/
    /// `a:tailEnd` under `a:ln`, everything inside them, and the removal
    /// of whatever each replaced (`a:custDash` included, since it shares
    /// the dash CHOICE slot with `a:prstDash`); OR a fresh `a:ln`
    /// insertion, shared with the two above.
    ///
    /// **Wider than the colour and width contracts next door, and for a
    /// reason worth stating.** Those two rewrite one attribute or splice
    /// one child at a known ordinal. These four cannot: the merge
    /// `emit_children` performs has no way to REMOVE a bag entry, and
    /// every one of these children lives in the bag, so
    /// `crate::emit::rebuild_ln_content` rebuilds `a:ln`'s whole content
    /// in ECMA's own sequence instead. A rebuild can legitimately show
    /// up as a child moving, so the contract has to admit a removal
    /// anywhere in that fixed, closed set -- which it can afford to,
    /// because the set IS fixed and closed: `CT_LineProperties` has no
    /// other children than these, the fill choice and `a:extLst`.
    ///
    /// A PREFIX clause for the same reason
    /// [`EditOpKind::ShapeGradientSet`] has one: `a:headEnd`'s own
    /// attributes sit beneath a node that is itself fresh.
    ShapeLineStyleSet,
    /// [`crate::edit::set_shape_geometry_and_reserialize_recording`].
    /// Contract: the fresh `a:prstGeom` under the target shape's own
    /// `p:spPr`, everything inside it, and the removal of the geometry
    /// it replaced -- `a:custGeom` included, since the two share ECMA's
    /// one `EG_Geometry` slot.
    ///
    /// A PREFIX clause, for [`EditOpKind::ShapeGradientSet`]'s reason:
    /// the new `a:avLst` is a row beneath a node that is itself fresh.
    /// What the old geometry's own `a:avLst` held is NOT a loss under
    /// this contract and is not meant to be -- adjustment guides are
    /// named per preset, so carrying `roundRect`'s corner radius onto a
    /// `smileyFace`'s mouth curve would be meaningless. The op drops
    /// them deliberately; see
    /// [`crate::emit::emit_sp_pr_geometry`]'s own doc comment.
    ShapeGeometrySet,
    /// [`crate::edit::set_shape_adjust_and_reserialize_recording`] --
    /// the yellow handle. Contract: within the target shape's own
    /// `p:spPr/a:prstGeom`, the `a:avLst` and the `a:gd` elements under
    /// it, inserted, removed or their `@name`/`@fmla` changed.
    ///
    /// **`@prst` itself is deliberately NOT in the contract.** This op
    /// rebuilds the geometry element in place and keeps its start tag
    /// byte for byte, so a delta naming `@prst` means something went
    /// wrong -- it is exactly the failure this contract should report
    /// rather than excuse.
    ShapeAdjustSet,
    /// [`crate::edit::set_shape_identity_and_reserialize_recording`].
    /// Contract: an attribute add/change on the target shape's own
    /// `p:nvSpPr/p:cNvPr@name`, `@descr` or `@title`.
    ///
    /// No insertion clause: `p:cNvPr` is a required child in ECMA, this
    /// op never creates one, and a shape without it is refused before
    /// any bytes are produced.
    ///
    /// `@id` is NOT here, which matters: that attribute is what
    /// `duplicate_shape` rewrites, and the two ops touch the same
    /// element. A delta naming `@id` under this op would be this op
    /// having changed a shape's identity, and the contract says so by
    /// not covering it.
    ShapeIdentitySet,
    /// [`crate::edit::set_shape_soft_edge_and_reserialize_recording`].
    /// Contract: `a:effectLst` itself inserted or removed under the
    /// target shape's own `p:spPr`, and `a:softEdge` inserted, removed
    /// or its `@rad` changed inside it.
    ///
    /// **`a:outerShdw` is NOT in this contract, deliberately.** The two
    /// effects share one element and one emitter, and a soft-edge edit
    /// carries the shadow across verbatim -- so a delta naming
    /// `a:outerShdw` under this op would be precisely the bug the
    /// rebuild was written to stop, and the contract reports it rather
    /// than excusing it. The same holds in reverse for
    /// [`EditOpKind::ShapeShadowSet`], which has never covered
    /// `a:softEdge`.
    ShapeSoftEdgeSet,
    /// [`crate::edit::set_picture_crop_and_reserialize_recording`].
    /// Contract: `a:srcRect` inserted or removed under the target
    /// picture's own `p:blipFill`, or its `@l`/`@t`/`@r`/`@b` changed.
    /// Nothing else of `p:blipFill` -- the image reference above all --
    /// is covered: a crop that moved `a:blip` would be reported.
    PictureCropSet,
    /// [`crate::edit::set_slide_show_and_reserialize_recording`].
    /// Contract: an attribute add/change on the slide's own
    /// `p:sld@show` -- one attribute on the part's root element, one
    /// tree level ABOVE [`EditTarget::Part`]'s own `p:cSld` anchor.
    SlideShowSet,
    /// [`crate::edit::set_slide_name_and_reserialize_recording`].
    /// Contract: an attribute add/change on the slide's own
    /// `p:cSld@name`, which IS [`EditTarget::Part`]'s own anchor.
    SlideNameSet,
    /// [`crate::edit::set_shape_identity_and_reserialize_recording`] with
    /// `hidden` set. Contract: `@hidden` added, changed or removed on the
    /// target shape's own `p:cNvPr` -- and nothing else there, so a hide
    /// that also renamed the shape is reported rather than absorbed.
    ShapeHiddenSet,
    /// [`crate::edit::set_shape_alpha_and_reserialize_recording`] on the
    /// FILL. Contract: under whichever colour element sits in
    /// `p:spPr/a:solidFill`, an `a:alpha` inserted or removed, an
    /// `a:alphaMod`/`a:alphaOff` removed, or `a:alpha@val` changed. The
    /// colour's own `@val` is deliberately NOT covered: this op never
    /// changes which colour it is.
    ShapeFillAlphaSet,
    /// The same, on the OUTLINE: `p:spPr/a:ln/a:solidFill`.
    ShapeLineAlphaSet,
    /// [`crate::edit::set_slide_notes_and_reserialize_recording`] on a
    /// slide that already has a notes page -- the in-place text edit,
    /// anchored at the NOTES part's own `p:cSld` ([`EditTarget::Part`]).
    /// Contract: anything inside a shape's `p:txBody` (the body
    /// placeholder's paragraphs being replaced), a `p:txBody` inserted
    /// into a shape that had none, or a `p:sp` appended to `p:spTree`
    /// (a notes page with no body placeholder gains one). Creating a
    /// notes page where there was none adds whole parts, which is the
    /// container layer's business, not this part-level detector's.
    SlideNotesSet,
    /// [`crate::edit::set_slide_transition_and_reserialize_recording`].
    /// Contract, at the slide's ROOT (one level above
    /// [`EditTarget::Part`]'s `p:cSld` anchor, as for
    /// [`EditOpKind::SlideShowSet`]): `p:transition` inserted or removed
    /// there; an `mc:AlternateContent` removed there (PowerPoint's wrapped
    /// form, which the primitive replaces with the plain element); or any
    /// change inside `p:transition` itself -- its effect element, its
    /// attributes, all of it being the op's own business.
    SlideTransitionSet,
    /// [`crate::edit::set_shape_shadow_and_reserialize`] -- `p:spPr`'s own
    /// `EG_EffectProperties` slot, ONE variant covering both the
    /// `Some(edit)` write and the `None` removal
    /// ([`crate::edit::ShapeShadowEdit`]'s own doc comment: every field is
    /// required and the whole slot is replaced wholesale, so there is no
    /// combinable-field split to make).
    ///
    /// Contract, tracking `crate::emit::render_effect_lst_bytes`'s own
    /// single output shape (`<a:effectLst><a:outerShdw blurRad dist dir>
    /// <a:srgbClr val><a:alpha val/></a:srgbClr></a:outerShdw>
    /// </a:effectLst>`): an `a:effectLst` insertion or removal under
    /// `p:spPr`; an `a:outerShdw` insertion or removal under it; a
    /// `blurRad`/`dist`/`dir` touch, `a:srgbClr` insertion, or colour-choice
    /// removal on `a:outerShdw`; a `@val` touch or `a:alpha` insertion on
    /// its `a:srgbClr`; a `@val` touch on that `a:alpha`.
    ///
    /// **Deliberately NOT covered**: the removal of any OTHER
    /// `CT_EffectList` child (`a:glow`/`a:reflection`/`a:softEdge`/…) that a
    /// pre-existing `a:effectLst` happened to carry. The primitive's own doc
    /// comment states plainly that such content "is discarded, not merged
    /// with" — so the detector reports it, rather than the contract quietly
    /// absorbing a documented wholesale-discard into `explained`. See
    /// `detects_a_wholesale_discarded_sibling_effect_as_unexplained` in
    /// `crates/xenon-model/tests/loss.rs`.
    ShapeShadowSet,
    /// [`crate::edit::set_paragraph_alignment_and_reserialize`] -- the one
    /// op in this enum anchored at [`EditTarget::Paragraph`] rather than a
    /// run or a shape.
    ///
    /// Contract: an attribute add/change/REMOVE on the target paragraph's
    /// own `a:pPr@algn` (removal is a first-class case here, unlike every
    /// other op in this enum — `align: None` means "delete the attribute,
    /// revert to inherited", that primitive's own doc comment); OR, if the
    /// paragraph had no `a:pPr` at all and `align` was `Some`, a fresh
    /// `a:pPr` insertion directly under `a:p`
    /// (`crate::emit::synthesize_para_props_xml`, which authors exactly one
    /// attribute onto it — so the fresh element's own decomposed
    /// `AttributeAdded{algn}` row is covered by the same `@algn` clause,
    /// with nothing else riding along).
    ParagraphAlignSet,
    /// [`crate::edit::set_paragraph_props_and_reserialize_recording`] with
    /// `level` set. Contract: an attribute add/change on the target
    /// paragraph's own `a:pPr@lvl`; OR, if the paragraph had no `a:pPr`
    /// at all, a fresh one directly under `a:p`.
    ///
    /// The fresh-element clause is exact for the same reason
    /// [`EditOpKind::ParagraphAlignSet`]'s is: each of these ops sets
    /// exactly one field of `ParaPropsEdit`, so the element
    /// `synthesize_para_props_xml` authors carries exactly that one
    /// attribute and nothing rides along with it.
    ParagraphLevelSet,
    /// [`crate::edit::set_paragraph_props_and_reserialize_recording`] with
    /// `margin_l` and/or `indent` set. Contract: an attribute add/change
    /// on `a:pPr@marL` or `a:pPr@indent`; OR a fresh `a:pPr`.
    ///
    /// **Two attributes, one variant**, unlike the field-per-variant rule
    /// the run/transform ops follow. They are one op here because they are
    /// one concept -- a paragraph's indentation is the pair, and setting
    /// a hanging indent means writing both -- so splitting them would
    /// describe a granularity this op does not actually offer.
    ParagraphIndentSet,
    /// [`crate::edit::set_paragraph_props_and_reserialize_recording`] with
    /// `rtl` set. Contract: an attribute add/change on `a:pPr@rtl`; OR a
    /// fresh `a:pPr`.
    ParagraphDirectionSet,
    /// [`crate::edit::set_paragraph_props_and_reserialize_recording`] with
    /// one of the three spacing CHILDREN set. Contract: the fresh
    /// `a:lnSpc`/`a:spcBef`/`a:spcAft` under the target paragraph's own
    /// `a:pPr`, everything inside it, the removal of the one it replaced,
    /// and -- when the paragraph had no `a:pPr` -- a fresh one.
    ///
    /// A PREFIX clause like [`EditOpKind::ShapeGradientSet`]'s, and for
    /// the same reason: the wrapper's one child (`a:spcPct` or
    /// `a:spcPts`) and its `@val` are rows beneath a node that is itself
    /// fresh, so nothing under it can be a loss.
    ParagraphSpacingSet,
    /// [`crate::edit::set_paragraph_props_and_reserialize_recording`]
    /// with one of the three bullet-PRESENTATION children set.
    /// Contract: the fresh `a:buSzPct`/`a:buSzPts`/`a:buClr`/`a:buFont`
    /// under the target paragraph's own `a:pPr`, everything inside it,
    /// the removal of the one it replaced, and -- when the paragraph had
    /// no `a:pPr` -- a fresh one.
    ///
    /// **One variant for three ops**, the same call
    /// [`EditOpKind::ParagraphSpacingSet`] makes one slot over and for
    /// the same reason: three `a:pPr` children written by one
    /// orchestrator, one [`crate::emit::ParaPropsEdit`] field each, and
    /// no delta row reachable from one op that the other two's clauses
    /// would wrongly excuse (each op sets exactly its own field; the
    /// emitter writes only fields that are `Some`).
    ///
    /// Distinct from [`EditOpKind::ParagraphBulletSet`], which is the
    /// bullet CHOICE itself (`a:buNone`/`a:buChar`/`a:buAutoNum`) --
    /// what the bullet IS, rather than how it is drawn. The two are
    /// separate slots in ECMA's own sequence and separate ops here.
    ///
    /// A PREFIX clause, for [`EditOpKind::ShapeGradientSet`]'s reason:
    /// `a:buClr`'s colour child and its `@val` are rows beneath a node
    /// that is itself fresh, so nothing under it can be a loss.
    ParagraphBulletStyleSet,
    /// [`crate::edit::set_shape_gradient_and_reserialize_recording`].
    /// Contract: the fresh `a:gradFill` under the target shape's own
    /// `p:spPr`, everything inside it, and — when the shape already had a
    /// replaceable fill — that fill's removal.
    ///
    /// **This is the first contract here with a PREFIX clause rather
    /// than an enumerated path set**, and the reason is that a gradient's
    /// shape is not fixed: it carries between two and
    /// [`crate::edit::MAX_GRADIENT_STOPS`] `a:gs` children, so the row
    /// paths run `…/a:gsLst#0/a:gs#0`, `#1`, … with no bound this enum
    /// could write down. Enumerating a fixed set would make the contract
    /// wrong for every gradient but the two-stop case.
    ///
    /// The prefix clause is sound for the same reason the enumerated
    /// insertion contracts are: the whole subtree is FRESH. Nothing under
    /// a node that did not exist in the before-document can be a loss,
    /// because there was nothing there to lose. What bounds this op is
    /// the node the prefix is anchored to — `p:spPr`'s own single fill
    /// slot — not the shape of what was written into it.
    ShapeGradientSet,
    /// [`crate::edit::set_shape_picture_fill_and_reserialize_recording`].
    /// Contract, within the EDITED part: the fresh `a:blipFill` under
    /// the target shape's own `p:spPr`, everything inside it, and the
    /// removal of a replaceable fill it displaced.
    ///
    /// The media part, the relationship and the content-type `Default`
    /// this op also writes are in OTHER parts, which this detector does
    /// not see — it compares one part's before and after. They are
    /// declared in the [`xenon_opc::changeset::ChangeSet`] instead, which
    /// is the surface that covers cross-part structure.
    ShapePictureSet,
    /// [`crate::edit::set_body_props_and_reserialize_recording`].
    /// Contract: an attribute add/change on the target shape's own
    /// `p:txBody/a:bodyPr`, limited to the ten scalar attributes
    /// [`crate::edit::BodyPropsEdit`] can write, plus its autofit child.
    ///
    /// **One variant for every `a:bodyPr` op**, unlike the
    /// field-per-variant rule the run/transform ops follow. They all
    /// rewrite one element's start tag through one orchestrator, and the
    /// attribute list below is already exhaustive -- splitting it per op
    /// would restate the same closed set many times over without
    /// narrowing anything, since no delta row can name an attribute
    /// `BodyPropsEdit` cannot write.
    ///
    /// No fresh-element clause: a shape whose `p:txBody` has no
    /// `a:bodyPr` is REFUSED
    /// ([`crate::edit::EditError::ShapeHasNoBodyProps`]) rather than given
    /// one, so this op can never insert an element.
    BodyPropsSet,
    /// [`crate::edit::set_paragraph_bullet_and_reserialize`] -- the
    /// paragraph-level, CHILD-ELEMENT-choice-group counterpart of
    /// [`EditOpKind::ParagraphAlignSet`]'s own attribute-choice contract, one
    /// tree level down: `a:pPr`'s own `EG_TextBullet` slot rather than
    /// `a:pPr@algn` itself.
    ///
    /// Contract, tracking `crate::emit::emit_para_props_with_bullet`'s own
    /// three real output shapes (mirroring [`EditOpKind::ShapeFillSet`]'s own
    /// "(a)/(b)/(c)" structure one tree level over): (a) the target
    /// paragraph had no `a:pPr` at all, so a whole fresh `<a:pPr>` wrapping
    /// exactly one bullet-choice child (`a:buNone`/`a:buChar`/`a:buAutoNum`)
    /// is inserted directly under `a:p`
    /// (`crate::emit::synthesize_fresh_p_pr_xml`); (b) `a:pPr` already
    /// existed with NO bullet-choice child of its own yet, so one of the
    /// same three tags is freshly inserted under it; (c) `a:pPr` already
    /// carried a bullet-choice child, so either its own `@char`/`@type`
    /// value changes in place (same tag, [`crate::emit::BulletWrite::Char`]/
    /// [`crate::emit::BulletWrite::AutoNum`] replacing a same-kind prior
    /// value) or the OLD tag is removed and a DIFFERENT one of the three
    /// inserted in its place (a kind change, e.g. `a:buChar` -> `a:buNone`).
    ///
    /// Only `a:buNone`/`a:buChar`/`a:buAutoNum` are recognized as the
    /// REMOVED tag in case (c) ([`is_bullet_choice_tag`]): ECMA's fourth
    /// `EG_TextBullet` member, `a:buBlip`, is never written by this
    /// primitive AND is not itself [`crate::tree::BulletKind`]-typed on the
    /// read side (`crate::tree::ParaProps::bullet`'s own doc comment lists
    /// only the three this contract names), so a pre-existing `a:buBlip`
    /// can never legitimately be the tag this op's own delta removes — the
    /// same "narrower than the full ECMA choice group, and that narrowness
    /// is what makes the contract exhaustive" reasoning
    /// [`EditOpKind::ShapeFillSet`]'s own doc comment already gives for
    /// `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`.
    ParagraphBulletSet,
    /// [`crate::edit::delete_run_and_reserialize`] -- this crate's first
    /// DELETE-shaped op in this enum; see [`EditOpKind`]'s own doc comment
    /// ("Three more ops cover this crate's first DELETE primitives") for how
    /// its contract shape differs structurally from every REPLACE/INSERT op
    /// above it.
    ///
    /// Contract: a single [`DeltaKind::ElementRemoved`] row, tag
    /// `a:r`/`a:br`/`a:fld` ([`is_run_like_tag`], the same three tags
    /// [`resolve_target_path`]'s own `EditTarget::Run` walk already treats
    /// as "run-like", [`find_run_in_shape`]'s own doc comment), anchored
    /// directly at [`EditTarget::Paragraph`]'s own resolved `a:p` path (the
    /// removed run's own PARENT, [`removed_kind`]'s own single-row,
    /// non-recursive shape).
    ///
    /// **Positional soundness boundary, stated plainly (not silently
    /// assumed general)**: this contract is sound ONLY when the deleted run
    /// was the LAST run-like child of its own exact tag among the target
    /// paragraph's children — i.e. `run_index` named the highest
    /// [`child_paths`]-numbered `a:r#k`/`a:br#k`/`a:fld#k` sibling of its
    /// own tag. [`align_children`]'s own tag-only [`ChildSig`] signature (see
    /// the module doc comment's "remaining single-part primitives" paragraph)
    /// means a deletion from the MIDDLE of a same-tag run instead pairs the
    /// deleted run's own former slot with its shifted successor, diffing two
    /// genuinely different runs' content against each other rather than
    /// reporting one clean removal — real, correct `delete_run_and_reserialize`
    /// behavior that this contract does not yet recognize. This is a
    /// coverage gap (extra rows land in `unexplained` that a smarter,
    /// content-aware diff would not produce), never a silent-loss risk: no
    /// call this contract mis-explains ever explains something that did NOT
    /// happen, only under-explains a real, harmless mid-list shift.
    RunDeleted,
    /// [`crate::edit::delete_paragraph_and_reserialize`] -- the paragraph-
    /// level counterpart of [`EditOpKind::RunDeleted`], one tree level up.
    ///
    /// Contract: a single [`DeltaKind::ElementRemoved`] row, tag `a:p`,
    /// anchored at `{target_path}/p:txBody#0` -- [`EditTarget::Shape`]'s own
    /// resolved path names the shape, so the removed paragraph's own PARENT
    /// (`p:txBody`, one level further in, the same
    /// [`find_paragraph_in_shape`] reaches for [`EditTarget::Paragraph`]
    /// resolution) is a fixed one-segment extension of it -- `p:txBody` is
    /// itself always the shape's own sole occurrence of that tag (one
    /// `p:txBody` per `p:sp`/`p:cxnSp`, [`contract_covers`]'s own
    /// "ONLY occurrence of its own tag" invariant comment), so `#0` is
    /// always correct regardless of which shape.
    ///
    /// **Same positional soundness boundary as [`EditOpKind::RunDeleted`]**,
    /// one tree level up: sound only when `paragraph_index` named the LAST
    /// `a:p` among the shape's own paragraphs. See that variant's own doc
    /// comment for the full [`align_children`]/[`ChildSig`] reasoning,
    /// identical here.
    ParagraphDeleted,
    /// [`crate::edit::delete_shape_and_reserialize`] -- the shape-level
    /// counterpart of [`EditOpKind::RunDeleted`]/[`EditOpKind::ParagraphDeleted`],
    /// one tree level up again, and this enum's only op anchored at a
    /// target whose own resolved path names the REMOVED element itself
    /// rather than its parent.
    ///
    /// Contract: a single [`DeltaKind::ElementRemoved`] row, tag
    /// `p:sp`/`p:cxnSp`/`p:pic`/`p:grpSp`/`p:graphicFrame`
    /// ([`is_shape_node_tag`] -- every [`crate::tree::ShapeNode`] variant
    /// `delete_shape_and_reserialize`'s own "Scope, precisely" section
    /// documents as a valid target, [`crate::tree::ShapeNode`]'s own
    /// variant list), anchored at [`parent_path`]`(target_path)` --
    /// [`EditTarget::Shape`] resolves to the shape's OWN path (correct: the
    /// shape still exists in the BEFORE tree this resolution walks,
    /// [`resolve_target_path`]'s own doc comment), so this op's own contract
    /// is the one place in this module that steps UP one path segment from
    /// `target_path` rather than reading directly at it or one segment
    /// DOWN, to reach the removed shape's own PARENT (`p:spTree` for a
    /// top-level shape, or the containing `p:grpSp` at whatever depth
    /// [`find_shape_in`]'s own recursive walk found it -- `delete_shape_and_reserialize`'s
    /// own "any nesting depth" reach, its own doc comment).
    ///
    /// **Same positional soundness boundary as [`EditOpKind::RunDeleted`]/
    /// [`EditOpKind::ParagraphDeleted`]**: sound only when the deleted shape
    /// was the LAST child of its own exact tag among its own immediate
    /// parent's children (top-level or within one `p:grpSp`). See
    /// [`EditOpKind::RunDeleted`]'s own doc comment for the full
    /// [`align_children`]/[`ChildSig`] reasoning, identical here.
    ShapeDeleted,
    /// [`crate::edit::insert_paragraph_and_reserialize`] -- this module's
    /// first CREATE-shaped (INSERT) op, closing the gap the module doc
    /// comment's own "remaining single-part primitives" paragraph names:
    /// extending the three DELETE ops' own trailing-position soundness
    /// argument to INSERTION by pinning down the fresh element's own exact
    /// `#k` breadcrumb index via a payload field, rather than leaving it
    /// unrecoverable.
    ///
    /// `at_index` is the SAME `at_index` the real
    /// `insert_paragraph_and_reserialize` call used -- the caller-known
    /// splice position, not rediscovered here. Anchored at
    /// [`EditTarget::Shape`]'s own resolved path (the target SHAPE, not the
    /// txBody -- one level shallower than [`EditOpKind::ParagraphDeleted`]'s
    /// own anchor, since this contract needs to name the FRESH paragraph's
    /// own `#k`-suffixed path itself, which [`EditOpKind::ParagraphDeleted`]
    /// never needs to).
    ///
    /// Contract, tracking [`crate::emit::synthesize_new_paragraph_xml`]'s
    /// own fixed `<a:p><a:r><a:t>{text}</a:t></a:r></a:p>` output shape,
    /// decomposed by [`emit_inserted_subtree`] into: a
    /// [`DeltaKind::ElementInserted`] row for `a:p` at `p:txBody`'s own
    /// path; one for `a:r` at the fresh `a:p#{at_index}`'s own path; one
    /// for `a:t` at that `a:r#0`'s own path; and, when `text` is non-empty,
    /// one [`DeltaKind::TextChanged`] row (`before` empty) for that `a:t`'s
    /// own fresh content. No attributes are ever authored on any of the
    /// three fresh elements, so [`emit_inserted_subtree`]'s own
    /// per-attribute rows never fire here.
    ///
    /// **Positional soundness boundary, stated plainly (not silently
    /// assumed general), the INSERT-side mirror of
    /// [`EditOpKind::ParagraphDeleted`]'s own**: THIS clause set (the
    /// `delta.path`/`delta.kind` formulas [`contract_covers`]'s own
    /// `ParagraphInserted` arm checks against a delta the ORDINARY
    /// [`align_children`]-driven walk produced) is sound only when
    /// `at_index == body.paragraphs.len()` at call time -- i.e. the fresh
    /// paragraph became the shape's own new LAST paragraph, so no
    /// pre-existing `a:p` shifts position at all; a MIDDLE insertion would
    /// instead pair each shifted pre-existing paragraph against its own new
    /// same-tag neighbor under [`align_children`]'s own tag-only
    /// [`ChildSig`] signature, producing the identical cascade of spurious
    /// content deltas [`EditOpKind::RunDeleted`]'s own doc comment already
    /// describes for a mid-list DELETE.
    ///
    /// **A LATER round closes the MIDDLE-splice case anyway** — not by
    /// widening this clause set (which remains genuinely trailing-only, as
    /// just stated), but by never routing a middle-position insertion
    /// through [`align_children`] at all: [`detect_losses`]'s own
    /// [`locate_spliced_child_by_position`] precheck locates the fresh
    /// `a:p` directly BY POSITION (the caller-supplied `at_index` itself,
    /// no [`align_children`] guessing needed for this ONE element),
    /// verifies the byte-exact "virtual splice, remainder" congruence
    /// [`EditOpKind::ShapeDuplicated`]'s own precheck already establishes,
    /// and — ONLY then — reuses THIS clause set as a pure content-shape
    /// validator against the fresh subtree's own [`emit_inserted_subtree`]
    /// decomposition, not against anything [`align_children`] produced. So
    /// `insert_paragraph_and_reserialize`'s full `0..=len()` range is sound
    /// end-to-end at the [`detect_losses`] level, even though this one
    /// clause set, read in isolation, still only ever matches a trailing
    /// delta — see the module doc comment's own "A LATER round closes that
    /// MIDDLE-splice-position gap" paragraph for the full argument.
    ParagraphInserted {
        /// The 0-based paragraph index the fresh `<a:p>` was spliced at --
        /// the same index [`locate_spliced_child_by_position`] locates the
        /// fresh element BY, at any position; only when [`contract_covers`]'s
        /// own clause set above is consulted directly against an
        /// [`align_children`]-produced delta (rather than through that
        /// precheck) must it separately equal the shape's own pre-call
        /// paragraph count.
        at_index: u32,
    },
    /// [`crate::edit::insert_run_and_reserialize`] -- the run-level
    /// counterpart of [`EditOpKind::ParagraphInserted`], one tree level
    /// down, sharing its own trailing-position-only soundness boundary and
    /// `#k`-pinning-via-payload design exactly.
    ///
    /// `at_run_index` is the SAME `at_run_index` the real
    /// `insert_run_and_reserialize` call used. Anchored at
    /// [`EditTarget::Paragraph`]'s own resolved `a:p` path (one level
    /// shallower than [`EditOpKind::RunDeleted`]'s own `a:p`-anchor, for the
    /// identical reason [`EditOpKind::ParagraphInserted`]'s own doc comment
    /// gives one level up).
    ///
    /// Contract, tracking [`crate::emit::synthesize_new_run_xml`]'s own
    /// fixed `<a:r><a:t>{text}</a:t></a:r>` output shape (**no `a:rPr` at
    /// all** -- that function's own doc comment: "layer
    /// [`crate::edit::set_run_style_and_reserialize`] on top afterward"):
    /// an [`DeltaKind::ElementInserted`] row for `a:r` at the target
    /// paragraph's own path; one for `a:t` at the fresh `a:r#k`'s own path;
    /// and, when `text` is non-empty, one [`DeltaKind::TextChanged`] row
    /// (`before` empty) for that `a:t`'s own fresh content.
    ///
    /// **Two positional soundness boundaries, both stated plainly**, for
    /// THIS clause set specifically (the formulas [`contract_covers`]'s own
    /// `RunInserted` arm checks against a delta the ORDINARY
    /// [`align_children`]-driven walk produced): (1) the same trailing-only
    /// boundary [`EditOpKind::ParagraphInserted`]'s own doc comment states
    /// -- `at_run_index` must equal the paragraph's own pre-call
    /// `EG_TextRun`-child count (`a:r`/`a:br`/`a:fld` together, this
    /// crate's own combined run-index space, [`EditTarget::Run::run_index`]'s
    /// own doc comment); (2) this contract additionally requires every
    /// PRE-EXISTING run-like child of the target paragraph to be `a:r`
    /// specifically, never `a:br`/`a:fld` -- because the fresh run's own
    /// `#k` (a PER-TAG count, [`child_paths`]'s own scheme) is computed
    /// here as `at_run_index` directly, which only equals the true
    /// pre-existing `a:r`-specific count when `at_run_index`'s own COMBINED
    /// count and the tag-specific `a:r` count coincide -- true whenever no
    /// `a:br`/`a:fld` sibling is mixed in.
    ///
    /// **A LATER round closes the MIDDLE-splice case for (1) anyway**, the
    /// identical [`locate_spliced_child_by_position`]-based technique
    /// [`EditOpKind::ParagraphInserted`]'s own doc comment describes, one
    /// tree level down (a target PARAGRAPH's own direct children, not a
    /// target SHAPE's own `p:txBody` children) -- so
    /// `insert_run_and_reserialize`'s full `0..=len()` range is sound
    /// end-to-end at the [`detect_losses`] level for boundary (1), even
    /// though this clause set, read in isolation, still only ever matches a
    /// trailing delta. Boundary (2) is NOT separately re-checked by that
    /// precheck and still applies exactly as stated: when an `a:br`/`a:fld`
    /// is mixed in, [`locate_spliced_child_by_position`]'s own returned
    /// path carries the fresh run's own TRUE tag-specific `#k` (computed
    /// from the real AFTER-tree structure, not assumed), which then simply
    /// fails to match this clause set's own `at_run_index`-assuming `new_r`
    /// formula -- the precheck falls through safely rather than needing a
    /// second, separate guard for this case.
    /// [`crate::edit::split_run_and_reserialize_recording`]: one `a:r`
    /// became two adjacent ones that differ from it only in their text,
    /// which joined is the original's. Anchored at
    /// [`EditTarget::Paragraph`], like [`Self::RunInserted`].
    ///
    /// **Established entirely by [`detect_losses`]'s own precheck**, never
    /// by a per-delta match: a split changes how many children the
    /// paragraph has, and the precheck verifies the whole shape of the
    /// change at once -- every other child untouched, each half the
    /// original in all but text, the text conserved. A paragraph that
    /// passes has its children exempted from the ordinary walk; one that
    /// does not is walked and reported like any other change.
    RunSplit {
        /// The 0-based index of the run that was split, in this crate's
        /// combined `a:r`/`a:br`/`a:fld` index space.
        run_index: u32,
    },
    RunInserted {
        /// The 0-based run index (this crate's own combined
        /// `a:r`/`a:br`/`a:fld` index space) the fresh `<a:r>` was spliced
        /// at -- the same index [`locate_spliced_child_by_position`]
        /// locates the fresh element BY, at any position (boundary (1)
        /// above); boundary (2) (every pre-existing run must be
        /// `a:r`-tagged) still applies regardless of position.
        at_run_index: u32,
    },
    /// [`crate::edit::set_slide_background_and_reserialize`] -- this
    /// module's first op anchored at [`EditTarget::Part`] rather than any
    /// shape/paragraph/run, and the ONE write primitive this module's own
    /// doc comment's careful per-primitive accounting had, until this
    /// round, left completely unmentioned (neither contracted, nor listed
    /// among the "architecturally outside this narrowing" pair, nor among
    /// the "remaining single-part primitives this module still does not
    /// contract" eight) -- a real gap, not a deliberately-scoped exclusion,
    /// closed here.
    ///
    /// Contract, tracking [`crate::emit::emit_part_with_bg`]'s own two
    /// cases (that function's own doc comment) and
    /// [`crate::emit::synthesize_bg_pr_xml`]'s own two-shape write surface
    /// (`<p:bgPr><a:solidFill><a:srgbClr val="{hex}"/></a:solidFill></p:bgPr>`
    /// or `<p:bgPr><a:noFill/></p:bgPr>`), mirroring
    /// [`EditOpKind::ShapeFillSet`]'s own "(a)/(b)/(c)" structure two tree
    /// levels up (`p:cSld/p:bg/p:bgPr` rather than `p:spPr` directly): (a)
    /// no `p:bg` existed at all, so a whole fresh `<p:bg><p:bgPr>...</p:bgPr></p:bg>`
    /// subtree is inserted as `p:cSld`'s own new FIRST child; (b) `p:bg`
    /// existed holding `p:bgRef` (not `p:bgPr`) -- a different tag, so
    /// `p:bgRef` is removed and a fresh `p:bgPr` subtree inserted in its
    /// place, both anchored at `p:bg`'s own path; (c) `p:bg` existed
    /// already holding `p:bgPr` -- same tag, so [`diff_element`] recurses
    /// INTO it, and the same `a:noFill`/`a:solidFill`/`a:srgbClr@val`
    /// replace-shape [`EditOpKind::ShapeFillSet`]'s own contract already
    /// covers applies one level down, reusing [`is_replaceable_fill_choice_tag`]/
    /// [`is_color_choice_tag`] directly -- **not** a second, independently
    /// written closed-choice-tag check.
    ///
    /// **Deliberately NOT covered** (so it lands in
    /// [`LossSummary::unexplained`], the honest answer, matching
    /// [`EditOpKind::ShapeFillSet`]'s own "deliberately NOT covered"
    /// precedent): unlike [`crate::edit::set_shape_fill_and_reserialize`],
    /// `set_slide_background_and_reserialize` has NO
    /// `UnsupportedExistingFill`-style rejection guard at all -- it
    /// unconditionally overwrites whatever `p:bgPr` content was already
    /// there, including a pre-existing `a:gradFill`/`a:blipFill`/
    /// `a:pattFill` this contract's own `is_replaceable_fill_choice_tag`
    /// gate does not recognize as a removable tag. A call replacing one of
    /// those leaves its own removal unexplained -- narrower than what the
    /// primitive itself can legally overwrite, stated honestly rather than
    /// silently widened to match.
    SlideBackgroundSet,
    /// [`crate::edit::add_shape_and_reserialize`] -- this module's first op
    /// closing the "no PRE-EXISTING identity to anchor against at all"
    /// obstacle the module doc comment's own "remaining single-part
    /// primitives" paragraph named for `add_shape_and_reserialize`/
    /// `add_title_and_reserialize` together, for THIS primitive's own
    /// single write path (always a fresh top-level insertion -- unlike
    /// [`EditOpKind::TitlePlaceholderInserted`]'s own sibling primitive,
    /// there is no pre-existing-target REPLACE branch here at all,
    /// [`crate::edit::add_shape_and_reserialize`]'s own doc comment: "There
    /// is no `ShapeNotFound`-shaped error here at all -- this function
    /// never looks for a PRE-EXISTING shape").
    ///
    /// Anchored at [`EditTarget::Part`] (`p:cSld`'s own path, the same
    /// resolution [`EditOpKind::SlideBackgroundSet`] already uses for
    /// `p:bg`) -- `sp_tree` below is `p:cSld`'s OTHER required-cardinality-
    /// one child, `p:spTree` (ECMA `CT_CommonSlideData`: `name?, bg?,
    /// spTree, ...` -- `spTree` occurs exactly once, same `#0` reasoning
    /// [`EditOpKind::SlideBackgroundSet`]'s own doc comment already gives
    /// for `p:bg`). `new_sp` is the fresh `<p:sp>`'s own `#k`-pinned path,
    /// `at_sp_index` the count of PRE-EXISTING `p:sp`-tagged `p:spTree`
    /// children -- the SAME role [`EditOpKind::ParagraphInserted::at_index`]/
    /// [`EditOpKind::RunInserted::at_run_index`] already play, pinning down
    /// the `#k` breadcrumb `target_path`'s own resolution scheme has no
    /// side channel for (the module doc comment's own "This round closes"
    /// paragraph). Unlike those two payloads, this one carries no TRAILING-
    /// splice precondition for the caller to violate:
    /// [`crate::edit::add_shape_and_reserialize`] takes no index parameter
    /// at all and always appends via
    /// [`crate::emit::emit_part_with_appended_shape`] (that function's own
    /// doc comment: the fresh shape "becomes the tree's new LAST child,
    /// full stop"), so the fresh `p:sp` is always the LAST child of
    /// `p:spTree` overall and therefore always the LAST `p:sp`-tagged child
    /// specifically, regardless of what other [`is_shape_node_tag`] kinds
    /// (`p:pic`/`p:cxnSp`/`p:graphicFrame`/`p:grpSp`) happen to be
    /// interspersed among the pre-existing siblings -- a strictly simpler
    /// soundness argument than [`EditOpKind::RunInserted`]'s own "every
    /// pre-existing run-like child must be `a:r`-tagged" caveat, since
    /// `at_sp_index` here is already a PER-TAG count, never a combined one.
    /// An incorrect `at_sp_index` claim still just fails to explain the
    /// real delta (the same safe-failure shape
    /// `detects_a_wrong_at_index_claim_for_paragraph_inserted_as_unexplained`
    /// already proves one level up), never silently over-claims.
    ///
    /// Contract, tracking [`crate::emit::synthesize_new_shape_xml`]'s own
    /// fixed output shape (that function's own doc comment enumerates every
    /// element/attribute it can ever write) at the same
    /// [`emit_inserted_subtree`]-decomposed, per-attribute granularity
    /// every other fresh-subtree contract in this module already uses: one
    /// [`DeltaKind::ElementInserted`] row each for `p:sp` (at `sp_tree`),
    /// `p:nvSpPr`/`p:spPr`/`p:txBody` (at `new_sp` -- `p:txBody` only when
    /// `spec.text` was `Some`, that function's own `if let Some(text)`
    /// branch), `p:cNvPr`/`p:cNvSpPr`/`p:nvPr` (at `new_sp`'s own
    /// `p:nvSpPr`), `a:xfrm`/`a:prstGeom` (at `new_sp`'s own `p:spPr`),
    /// `a:off`/`a:ext` (at that `a:xfrm`), `a:avLst` (at that
    /// `a:prstGeom`), and, when `p:txBody` is present, `a:bodyPr`/`a:p` (at
    /// `p:txBody`), `a:r` (at that `a:p`), `a:t` (at that `a:r`); one
    /// [`DeltaKind::AttributeAdded`] row each for `p:cNvPr@id`/`@name`, and
    /// (only when `spec.kind` is [`crate::edit::NewShapeKind::TextBox`])
    /// `p:cNvSpPr@txBox`, `a:off@x`/`@y`, `a:ext@cx`/`@cy`,
    /// `a:prstGeom@prst`; and, when `spec.text` was non-empty, one
    /// [`DeltaKind::TextChanged`] row (`before` empty) for the fresh
    /// `a:t`'s own content.
    ShapeInserted {
        /// The count of `p:sp`-tagged `p:spTree` children that existed
        /// BEFORE this call -- the fresh `<p:sp>`'s own `#k`-pinned index.
        at_sp_index: u32,
    },
    /// [`crate::edit::add_shape_and_reserialize`] with
    /// [`crate::edit::NewShapeKind::Line`]: one fresh `<p:cxnSp>` appended
    /// to `p:spTree`. Anchored and indexed exactly as
    /// [`Self::ShapeInserted`] is, by the per-tag count of `p:cxnSp`
    /// children that existed before. The contract tracks
    /// [`crate::emit::synthesize_new_connector_xml`]'s fixed output one
    /// element and one attribute at a time: `p:cxnSp`; `p:nvCxnSpPr` with
    /// `p:cNvPr@id`/`@name`, `p:cNvCxnSpPr`, `p:nvPr`; `p:spPr` with
    /// `a:xfrm` (`a:off@x`/`@y`, `a:ext@cx`/`@cy`), `a:prstGeom@prst` and
    /// its `a:avLst`, and `a:ln@w` with `a:solidFill/a:srgbClr@val`.
    ConnectorInserted {
        /// The count of `p:cxnSp`-tagged `p:spTree` children before.
        at_cxn_index: u32,
    },
    /// [`crate::edit::add_picture_and_reserialize_recording`], seen from
    /// the slide: one fresh top-level `p:pic` appended to `p:spTree`,
    /// indexed by the per-tag count of `p:pic` children before. The
    /// contract is the node and everything under it (the image itself is
    /// a new package part, which the container check accounts for).
    PictureInserted {
        /// The count of `p:pic`-tagged `p:spTree` children before.
        at_pic_index: u32,
    },
    /// [`crate::edit::copy_shape_to_part_and_reserialize_recording`], seen
    /// from the DESTINATION part (the source is not touched and has no
    /// delta to explain): one top-level shape that did not exist, with
    /// whatever it holds. Unlike every synthesized subtree above, what is
    /// under the new node is not this crate's fixed output -- it is another
    /// shape's markup, carried over -- so the contract is the node and
    /// everything beneath it, and nothing anywhere else.
    ShapeCopiedIn {
        /// True for a `p:cxnSp`, false for a `p:sp`.
        connector: bool,
        /// The per-tag count of that kind among `p:spTree`'s children
        /// before the copy arrived.
        at_index: u32,
    },
    /// [`crate::edit::add_title_and_reserialize`]'s own fresh-insert branch
    /// ONLY (no pre-existing `p:ph@type="title"` shape found) -- that
    /// function's own OTHER branch, replacing an already-existing title
    /// placeholder's own `p:txBody` in place, is a genuinely different
    /// shape of edit (a REPLACE at a caller-found existing shape, not a
    /// fresh top-level insertion) and remains un-contracted, an explicit
    /// scope boundary rather than silently folded in here.
    ///
    /// Structurally the SAME shape of contract as
    /// [`EditOpKind::ShapeInserted`], one tree level identical (both reach
    /// [`crate::emit::emit_part_with_appended_shape`] directly, that
    /// function's own doc comment: "the same append mechanism
    /// `add_shape_and_reserialize` itself uses") -- anchored at
    /// [`EditTarget::Part`] the same way, `sp_tree`/`new_sp`/`at_sp_index`
    /// carrying the identical meaning [`EditOpKind::ShapeInserted`]'s own
    /// doc comment already states (a PER-TAG `p:sp` count, immune to
    /// interspersed non-`p:sp` shape-node siblings, with the identical
    /// "always appends, no caller-chosen splice position at all"
    /// unconditional-trailing argument).
    ///
    /// The fresh subtree's own SHAPE differs, tracking
    /// [`crate::emit::synthesize_new_title_placeholder_xml`]'s own fixed
    /// output (that function's own doc comment) rather than
    /// [`crate::emit::synthesize_new_shape_xml`]'s: no `a:xfrm`/
    /// `a:prstGeom` at all (a real title placeholder inherits position from
    /// its own layout chain, never authors it on the slide), `p:cNvSpPr`
    /// carries a fresh `a:spLocks` CHILD (`noGrp="1"`) rather than
    /// `add_shape_and_reserialize`'s own optional `txBox` ATTRIBUTE,
    /// `p:nvPr` carries a fresh `p:ph` child (`type="title"`), and
    /// `p:txBody` is ALWAYS present (`text: String`, not
    /// `Option<&str>` -- [`crate::emit::synthesize_new_txbody_xml`] is
    /// called unconditionally), so the fresh `a:t` row is never absent the
    /// way [`EditOpKind::ShapeInserted`]'s own can be. One
    /// [`DeltaKind::ElementInserted`] row each for `p:sp` (at `sp_tree`),
    /// `p:nvSpPr`/`p:spPr`/`p:txBody` (at `new_sp`), `p:cNvPr`/`p:cNvSpPr`/
    /// `p:nvPr` (at `new_sp`'s own `p:nvSpPr`), `a:spLocks` (at that
    /// `p:cNvSpPr`), `p:ph` (at that `p:nvPr`), `a:bodyPr`/`a:p` (at
    /// `p:txBody`), `a:r` (at that `a:p`), `a:t` (at that `a:r`); one
    /// [`DeltaKind::AttributeAdded`] row each for `p:cNvPr@id`/`@name`
    /// (`@name` always the literal `"Title 1"`), `a:spLocks@noGrp`,
    /// `p:ph@type`; and, when `text` is non-empty, one
    /// [`DeltaKind::TextChanged`] row (`before` empty) for the fresh
    /// `a:t`'s own content. `p:spPr` itself is a bare, childless,
    /// attribute-less element (`<p:spPr/>`) -- its own
    /// [`DeltaKind::ElementInserted`] row at `new_sp` is the whole
    /// contribution, no descent beneath it.
    TitlePlaceholderInserted {
        /// The count of `p:sp`-tagged `p:spTree` children that existed
        /// BEFORE this call -- the fresh `<p:sp>`'s own `#k`-pinned index,
        /// the identical role [`EditOpKind::ShapeInserted::at_sp_index`]
        /// plays.
        at_sp_index: u32,
    },
    /// [`crate::edit::reorder_shape_z_order_and_reserialize`] -- a LATER
    /// round's own addition, and a genuinely DIFFERENT shape of contract
    /// from every op above: every other variant in this enum is verified by
    /// [`contract_covers`] matching individual [`Delta`] rows against a
    /// resolved `target_path` breadcrumb; this one is instead verified by
    /// [`detect_losses`] itself, BEFORE any [`Delta`] row for the affected
    /// sibling list is ever produced (this module's own doc comment, "A
    /// LATER round closes the z-order obstacle" paragraph, states the full
    /// reasoning -- summarized here against this variant specifically).
    ///
    /// **Why [`align_children`] cannot verify a reorder, restated concretely
    /// against this op.** [`align_children`]'s own [`ChildSig`] keys purely
    /// on tag name. A same-tag z-order permutation, e.g. `[A,B,C] ->
    /// [A,C,B]`, still has an IDENTICAL `ChildSig` sequence before and after
    /// (`[p:sp, p:sp, p:sp]`, since every sibling shares one tag) --
    /// [`align_children`]'s greedy LCS backtrack matches `b_sigs[1]`
    /// (originally `B`) against `a_sigs[1]` (now `C`) purely because both
    /// carry the same tag, then [`diff_element`] recurses INTO that pairing
    /// as if it were "the same element, content changed" -- cascading
    /// spurious `AttributeChanged`/`TextChanged` deltas (a `p:cNvPr@id`
    /// "changing" from `B`'s id to `C`'s, `B`'s own text "changing" to
    /// `C`'s own text, ...) for what is actually two unrelated, individually
    /// UNCHANGED shapes. Unlike [`EditOpKind::RunDeleted`]/
    /// [`EditOpKind::ParagraphDeleted`]/[`EditOpKind::ShapeDeleted`]/
    /// [`EditOpKind::ParagraphInserted`]/[`EditOpKind::RunInserted`]'s own
    /// trailing-position soundness argument (only the LAST same-tag sibling
    /// is immune, since nothing after it shifts), a reorder has no
    /// equivalent safe position at all: EVERY sibling the moved shape
    /// crosses is itself pre-existing, unchanged content that collides with
    /// the moved shape's own identity under a tag-only signature, trailing
    /// position included.
    ///
    /// **The real soundness argument: byte-span multiset equality, not
    /// positional matching.** [`crate::edit::reorder_shape_z_order_and_reserialize`]'s
    /// own doc comment guarantees every affected sibling's own bytes are
    /// reused 100% verbatim -- a reorder never touches a single byte
    /// belonging to any shape's own content, only which array position
    /// each one's already-existing span gets concatenated at. That means
    /// the affected container's (the moved shape's own immediate parent --
    /// `p:spTree`, or one `p:grpSp`'s own `children`) direct children form
    /// the exact same MULTISET of raw byte spans (start-tag through
    /// end-tag, or a self-closing element's own whole span, for an element
    /// child; a leaf node's own full span otherwise) before and after --
    /// only their ORDER differs. That is checkable WITHOUT establishing any
    /// per-child identity at all, sidestepping [`align_children`] entirely
    /// rather than trying to out-smart it.
    ///
    /// **Mechanism**: [`detect_losses`] locates `shape_id`'s own immediate
    /// parent container in both the before- and after-tree
    /// ([`find_shape_container`], built on the same walk
    /// [`find_shape_node`] already performs to locate the shape itself, one
    /// level up), collects each container's own direct children's outer
    /// spans ([`element_outer_content`]), sorts and compares the two
    /// `Vec<&[u8]>`s ([`container_children_multiset_equal`]) -- all of this
    /// BEFORE the generic [`diff_element`] walk over the whole part even
    /// starts. Only when the multiset check holds does [`diff_element`]
    /// skip descending into that ONE container's own children entirely
    /// (the container's own attributes, and everything OUTSIDE that one
    /// container, still diff normally, completely unaffected); when it does
    /// NOT hold, no suppression happens at all and the ordinary,
    /// still-[`align_children`]-limited walk runs -- a pure safety net that
    /// only ever SUPPRESSES a diff it has independently proven
    /// byte-identical, never hides a real one. Concretely: a genuine
    /// concurrent edit landing on one of the reordered siblings' own
    /// content (this variant's own contract does not, and structurally
    /// cannot, launder that) breaks the multiset equality, so no
    /// suppression occurs and whatever [`align_children`] produces is left
    /// to fall through to [`LossSummary::unexplained`] exactly as
    /// undecorated as it would be with no `EditOpKind` at all -- see
    /// `shapes_reordered_with_corrupted_content_still_reports_loss` in
    /// `crates/xenon-model/tests/loss.rs` for the real, executed proof this
    /// is not over-forgiving.
    ///
    /// **Contract in [`contract_covers`]**: this variant's own arm always
    /// returns `false`. That is not an oversight -- by the time a [`Delta`]
    /// row ever reaches [`contract_covers`], the multiset-equality case has
    /// ALREADY produced zero rows for the affected container (nothing left
    /// to explain there), and the multiset-INEQUALITY case is exactly the
    /// negative test above, which this contract must NOT explain away by
    /// broadly accepting "anything under this container" -- doing so would
    /// silently swallow the one real-loss case this whole mechanism exists
    /// to catch. This variant's entire soundness argument lives in
    /// [`detect_losses`]'s own pre-check, never in a per-delta pattern
    /// match; the `false` arm exists solely so [`contract_covers`]'s own
    /// documented EXHAUSTIVE match still compiles for this variant.
    ///
    /// **Scope, matching [`find_shape_container`]'s own reach**: this
    /// contract only ever verifies a reorder whose moved shape is a `p:sp`/
    /// `p:cxnSp`, at any `p:grpSp` nesting depth -- the same reach
    /// [`find_shape_node`] already has (see that function's own doc
    /// comment). A reorder of a `p:pic`/`p:graphicFrame`/`p:grpSp` shape
    /// itself is a real gap this variant does not close (`find_shape_node`'s
    /// own pre-existing limitation, not a new one introduced here) -- stated
    /// honestly rather than silently assumed to work.
    ShapesReordered {
        /// The moved shape's own identity -- [`find_shape_container`]'s own
        /// lookup key, resolved against `touched_part` the same way every
        /// other [`ObjectId`]-carrying variant in this enum resolves it.
        shape_id: ObjectId,
    },
    /// [`crate::edit::group_shapes_and_reserialize`] -- a TWO-LEVEL
    /// counterpart of [`EditOpKind::ShapesReordered`]'s own byte-span
    /// multiset soundness argument, not a third instance of the same one.
    /// See the module doc comment's "closes the create-a-group half"
    /// paragraph for the short version; the full argument follows.
    ///
    /// **Why [`align_children`] cannot verify a group creation either.**
    /// [`crate::edit::group_shapes_and_reserialize`]'s own doc comment
    /// guarantees every targeted shape's own element span is relocated
    /// with ZERO modification (`raw_bytes(tree, node.at().node)` in
    /// [`crate::emit::emit_sp_tree_with_group`], spliced verbatim into a
    /// freshly-synthesized `<p:grpSp>` by
    /// [`crate::emit::synthesize_new_group_xml`]) -- but unlike a reorder,
    /// `p:spTree`'s own DIRECT CHILD LIST genuinely changes shape: it loses
    /// `shape_ids.len()` same-tagged children and gains ONE
    /// differently-tagged one (`p:grpSp`) at the earliest target's own
    /// position (that function's own "at the position of the earliest
    /// target" contract). That is a removal+insertion, not a permutation --
    /// [`align_children`]'s own tag-only `ChildSig` LCS has the identical
    /// false-pairing risk [`EditOpKind::ShapesReordered`]'s own doc comment
    /// already proved for a same-tag swap, just triggered here by a
    /// deletion crossing an unrelated same-tag sibling (any target that
    /// is not the earliest one) or by a coincidental `p:grpSp`-tagged
    /// bystander (an already-existing, unrelated group elsewhere in
    /// `p:spTree`) absorbing the LCS match instead of a clean insertion.
    ///
    /// **The real soundness argument: a two-level, "unwrap the new group"
    /// byte-span multiset equality.** [`detect_losses`] locates `p:spTree`
    /// in both trees ([`find_by_tag_suffix`]) and the fresh group's own
    /// node in the AFTER tree by `group_id` ([`find_direct_group_child`]),
    /// then compares `p:spTree`'s own BEFORE direct-children multiset
    /// against a VIRTUAL AFTER multiset built by substituting, in place of
    /// the new `p:grpSp`'s own single span, its own direct children's
    /// spans MINUS its two always-synthesized wrapper children
    /// (`p:nvGrpSpPr`/`p:grpSpPr` -- [`crate::emit::synthesize_new_group_xml`]'s
    /// own doc comment: hand-synthesized from scratch, never sliced from
    /// any source span, so they carry no pre-existing content a
    /// byte-identity check could even be applied to -- this is the "accept
    /// the wrapper's own new content unconditionally" half of the
    /// argument: there is no soundness risk in never comparing it at all,
    /// since nothing PRE-EXISTING is being explained away by that
    /// omission) ([`container_children_multiset_equal_with_group_unwrapped`]).
    /// This is STRICTLY STRONGER than checking only "the group's own
    /// children equal `shape_ids`' own before-spans" in isolation: because
    /// "unwrapping" substitutes into the SAME sorted-multiset comparison
    /// [`EditOpKind::ShapesReordered`]'s own [`container_children_multiset_equal`]
    /// already uses, applied to `p:spTree`'s WHOLE child list rather than a
    /// restricted subset, this one check simultaneously proves (a) every
    /// relocated shape's own bytes are unchanged (mirroring
    /// [`EditOpKind::ShapesReordered`]'s own argument) AND (b) every OTHER,
    /// non-targeted `p:spTree` sibling is untouched -- a concurrent edit
    /// landing on a BYSTANDER sibling (not one of `shape_ids`) breaks this
    /// multiset equality exactly as surely as a concurrent edit landing on
    /// a targeted one does, closing the gap a narrower "only check the
    /// `shape_ids` subset" reading would otherwise leave open.
    /// `shape_ids.len()` is checked against the fresh group's own
    /// non-wrapper child count as a cheap early bail before the
    /// `O(n log n)` sort-and-compare runs.
    ///
    /// **Mechanism, mirroring [`EditOpKind::ShapesReordered`]'s own
    /// suppress-and-fall-through shape.** Only when the multiset check
    /// holds does [`detect_losses`] add `p:spTree`'s own BEFORE-tree node
    /// index to the SAME `suppress_children_of` list
    /// [`EditOpKind::ShapesReordered`] populates, skipping
    /// [`align_children`]'s descent into `p:spTree`'s own children
    /// entirely for that one container (its own attributes, and every
    /// container OUTSIDE `p:spTree`, still diff normally). When the check
    /// does NOT hold -- the group node does not resolve, the child count
    /// mismatches, or the multiset differs -- no suppression happens at
    /// all, and the ordinary, still-[`align_children`]-limited walk runs:
    /// the honest, unexplained-loss answer for a genuine concurrent edit,
    /// exactly the same fallback posture [`EditOpKind::ShapesReordered`]'s
    /// own doc comment states. See
    /// `shapes_grouped_with_corrupted_content_still_reports_loss` in
    /// `crates/xenon-model/tests/loss.rs` for the real, executed proof.
    ///
    /// **Contract in [`contract_covers`]**: always `false`, for the
    /// identical reason [`EditOpKind::ShapesReordered`]'s own arm states --
    /// by the time a [`Delta`] row would reach [`contract_covers`], the
    /// sound case has already produced ZERO rows for `p:spTree`'s own
    /// children at all (nothing left to explain there, wrapper content
    /// included), and the unsound case must not be explained away by
    /// broadly accepting "anything under `p:spTree`". This variant's
    /// entire soundness argument lives in [`detect_losses`]'s own
    /// pre-check; the `false` arm exists solely so [`contract_covers`]'s
    /// own documented EXHAUSTIVE match still compiles for this variant.
    ///
    /// **Why this does NOT extend to
    /// [`crate::edit::ungroup_shapes_and_reserialize`]** -- stated here
    /// because an earlier investigation this round confirmed it, not
    /// because anything below attempts it. Dissolving a group genuinely
    /// REWRITES each promoted child's own `a:off`/`a:ext` to compensate for
    /// the dissolved group's own coordinate transform
    /// (`ungroup_shapes_and_reserialize`'s own doc comment,
    /// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`] --
    /// the SAME two setters [`crate::edit::set_shape_transform_and_reserialize`]
    /// uses for a genuine content edit). A promoted child's own bytes are
    /// therefore provably NOT identical to what the group used to carry --
    /// the byte-span-multiset premise this variant and
    /// [`EditOpKind::ShapesReordered`] both depend on does not hold for
    /// that direction at all.
    ///
    /// **A LATER round closes this direction too, via a different
    /// argument.** The byte-span-multiset premise above genuinely does not
    /// apply to dissolving a group — that reasoning stands unmodified.
    /// [`EditOpKind::ShapesUngrouped`] closes ungrouping anyway, through
    /// positional splice-congruence rather than a multiset: see that
    /// variant's own doc comment for the full argument.
    ///
    /// **Scope**: every target named by `shape_ids` must already be a
    /// TOP-LEVEL `p:spTree` child, per
    /// [`crate::edit::group_shapes_and_reserialize`]'s own v1 boundary --
    /// this contract never looks past `p:spTree`'s own direct children (no
    /// nested-`p:grpSp` recursion the way [`find_shape_container`]'s own
    /// reach needs for a reorder), matching that primitive's own reach
    /// exactly rather than a wider one nothing in this op surface can
    /// produce.
    ShapesGrouped {
        /// Every target shape's own identity, as passed to
        /// [`crate::edit::group_shapes_and_reserialize`] -- used only for
        /// the cheap `shape_ids.len()` early-bail count check
        /// ([`detect_losses`]'s own pre-check; the multiset comparison
        /// itself needs no per-id lookup, see that check's own reasoning
        /// above for why).
        shape_ids: Vec<ObjectId>,
        /// The freshly-created group's own identity --
        /// [`crate::edit::group_shapes_and_reserialize`]'s own returned
        /// `ObjectId`, [`find_direct_group_child`]'s own lookup key.
        group_id: ObjectId,
    },
    /// [`crate::edit::ungroup_shapes_and_reserialize`] -- the DISSOLVE
    /// direction [`EditOpKind::ShapesGrouped`]'s own doc comment names, in
    /// its own "Why this does NOT extend to
    /// `ungroup_shapes_and_reserialize`" section, as genuinely out of reach
    /// for a byte-span-multiset argument: dissolving a group REWRITES every
    /// promoted child's own `a:off`/`a:ext` to compensate for the dissolved
    /// group's own coordinate transform
    /// (`ungroup_shapes_and_reserialize`'s own doc comment,
    /// [`crate::tree::Xfrm::set_off`]/[`crate::tree::Xfrm::set_ext`]), so a
    /// promoted child's own bytes are provably NOT identical to what the
    /// group used to carry -- [`EditOpKind::ShapesReordered`]/
    /// [`EditOpKind::ShapesGrouped`]'s shared premise (every affected
    /// element's own bytes are reused 100% verbatim) does not hold for this
    /// direction at all. This variant closes it anyway, through a
    /// genuinely DIFFERENT soundness argument: **positional
    /// splice-congruence**, not a byte-span multiset.
    ///
    /// **Why [`align_children`] still cannot verify this directly, restated
    /// for THIS direction.** Dissolving a group is, like creating one, a
    /// removal-plus-insertion at the `p:spTree` level (`p:spTree` loses the
    /// dissolved `p:grpSp` and gains `child_ids.len()` freshly-promoted
    /// top-level children at that same position) -- [`align_children`]'s own
    /// tag-only [`ChildSig`] has the identical false-pairing risk
    /// [`EditOpKind::ShapesGrouped`]'s own doc comment already proves for the
    /// CREATE direction, one direction over. Worse here: EVERY promoted
    /// child's own content genuinely DOES change (its own `a:off`/`a:ext`),
    /// so even a correctly-identified pairing would still need its own
    /// dedicated contract -- this variant supplies both the pairing AND the
    /// contract, neither reusable from [`EditOpKind::ShapesGrouped`] as-is.
    ///
    /// **The real soundness argument: positional splice-congruence, derived
    /// from the writer's own documented behavior, then independently
    /// VERIFIED rather than trusted.**
    /// [`crate::emit::emit_sp_tree_with_ungrouped_group`]'s own doc comment
    /// states plainly: every `p:spTree` sibling other than the dissolved
    /// group keeps its own exact position, unmodified; the group's own
    /// children are promoted, in their own ORIGINAL RELATIVE ORDER, into
    /// exactly the group's former slot, nowhere else. That is a
    /// deterministic claim about what the real writer does -- not a guess
    /// [`align_children`] would have to reconstruct after the fact, the way
    /// it does for every op this module's own doc comment already lists as
    /// vulnerable to the same-tag-sibling ambiguity. [`detect_losses`]'s own
    /// precheck does not simply trust that claim: it SPLICES the dissolved
    /// group's own BEFORE-tree children into its own before-slot among
    /// `p:spTree`'s BEFORE-tree children
    /// ([`splice_group_children_into_sp_tree`]), then requires the
    /// resulting VIRTUAL list to match `p:spTree`'s own REAL AFTER-tree
    /// children exactly, position for position, in both length and tag
    /// ([`same_tag_sequence`]) -- a purely structural gate any genuine
    /// concurrent structural edit elsewhere in `p:spTree` (a dropped/added/
    /// reordered sibling, a corrupted tag) cannot pass. Only once that
    /// congruence holds is virtual[i] paired against the real after-tree's
    /// own child at position i DIRECTLY -- no [`align_children`]
    /// tag-matching, no LCS backtrack, nothing left to guess, since the
    /// congruence check just performed is the proof the pairing is correct.
    ///
    /// **Mechanism.** For each paired position, the ordinary [`diff_element`]
    /// walk runs UNCHANGED (empty `suppress_children_of` for this one call --
    /// a full structural descent is exactly what this precheck wants), and
    /// every resulting [`Delta`] must match
    /// [`ungroup_child_delta_conforms`]'s own narrow, per-child `a:xfrm`-only
    /// contract, branched by the promoted child's own tag exactly the way
    /// [`crate::emit::emit_group_child_with_rewritten_xfrm`]'s own match is
    /// branched (`p:spPr`'s own `a:xfrm` for `p:sp`/`p:cxnSp`/`p:pic`, a
    /// direct `p:xfrm` for `p:graphicFrame`, `p:grpSpPr`'s own `a:xfrm` for a
    /// nested `p:grpSp` child). This works cleanly BECAUSE `diff_element`'s
    /// own recursive descent needs no positional soundness argument at ALL
    /// below the top pairing: within one already-correctly-paired shape's
    /// own subtree, `a:xfrm`'s own children (`a:off`/`a:ext`/`a:chOff`/
    /// `a:chExt`) each occur at most once, so [`align_children`]'s own
    /// same-tag-sibling ambiguity never arises there, and a nested group's
    /// own further children -- untouched, byte-identical, by
    /// [`emit_group_child_with_rewritten_xfrm`]'s own `Group` arm -- diff to
    /// nothing regardless of how [`align_children`] happens to pair
    /// identical content. Only when EVERY delta from EVERY pair conforms
    /// does this add `p:spTree`'s own BEFORE-tree node index to the SAME
    /// `suppress_children_of` list [`EditOpKind::ShapesReordered`]/
    /// [`EditOpKind::ShapesGrouped`] already populate (so the top-level
    /// [`diff_element`] walk below never redescends into `p:spTree`'s own
    /// children at all) AND stages every individual per-child [`Delta`]
    /// directly into [`LossSummary::explained`] -- this op's own deltas are
    /// never routed through [`contract_covers`] at all, unlike every
    /// REPLACE/INSERT op earlier in this enum. Any failure at any step --
    /// the group does not resolve as a `p:spTree` direct child, the count
    /// mismatches, the tag sequence does not match position-for-position, or
    /// even ONE delta among all the per-pair diffs fails to conform --
    /// aborts the WHOLE op's own contribution: no suppression, nothing
    /// pre-explained, so the ordinary, still-[`align_children`]-limited walk
    /// covers it exactly as it would with no [`EditOpKind::ShapesUngrouped`]
    /// op present at all -- the honest, unexplained-loss answer for a
    /// genuine concurrent edit. See
    /// `ungroup_with_corrupted_content_still_reports_loss` in
    /// `crates/xenon-model/tests/loss.rs` for the real, executed proof this
    /// is not over-forgiving.
    ///
    /// **Contract in [`contract_covers`]**: always `false`, for the
    /// identical reason [`EditOpKind::ShapesReordered`]'s/
    /// [`EditOpKind::ShapesGrouped`]'s own arms are -- by the time a
    /// [`Delta`] row would reach [`contract_covers`], the sound case has
    /// already left ZERO rows for `p:spTree`'s own children unexplained
    /// (every one it DOES produce was pre-explained directly by the
    /// mechanism above), and the unsound case must not be explained away by
    /// broadly accepting "anything under `p:spTree`". This variant's entire
    /// soundness argument lives in [`detect_losses`]'s own precheck; the
    /// `false` arm exists solely so [`contract_covers`]'s own documented
    /// EXHAUSTIVE match still compiles for this variant.
    ///
    /// **Scope, matching [`crate::edit::ungroup_shapes_and_reserialize`]'s
    /// own v1 boundary**: `group_id` must resolve to a TOP-LEVEL `p:spTree`
    /// direct child ([`find_direct_group_child`]'s own reach -- never
    /// nested, the identical restriction [`EditOpKind::ShapesGrouped`]'s own
    /// doc comment states for its CREATE direction); `rot`/`flipH`/`flipV`
    /// are never touched by the real primitive and therefore never covered
    /// by [`ungroup_child_delta_conforms`] either -- see
    /// `ungroup_with_corrupted_content_still_reports_loss`'s own choice to
    /// corrupt a nested group's own `a:rot` specifically, proving a
    /// concurrent edit landing there is NOT silently absorbed.
    ShapesUngrouped {
        /// The dissolved group's own former identity --
        /// [`crate::edit::ungroup_shapes_and_reserialize`]'s own `group_id`
        /// parameter, [`find_direct_group_child`]'s own BEFORE-tree lookup
        /// key (the AFTER-tree lookup [`EditOpKind::ShapesGrouped::group_id`]'s
        /// own doc comment describes, one direction reversed).
        group_id: ObjectId,
        /// Every promoted child's own identity, as they existed inside the
        /// dissolved group -- used only for the cheap non-wrapper child
        /// COUNT early-bail
        /// ([`splice_group_children_into_sp_tree`]'s own
        /// `expected_child_count` parameter) before the positional-pairing
        /// walk runs; the per-pair diff itself needs no per-id lookup, the
        /// identical "count only" role
        /// [`EditOpKind::ShapesGrouped::shape_ids`]'s own doc comment
        /// already states one direction over.
        child_ids: Vec<ObjectId>,
    },
    /// [`crate::edit::duplicate_shape_and_reserialize`] — this module's own
    /// "remaining primitives this module still does not contract" paragraph
    /// named `duplicate_shape_and_reserialize` for a DIFFERENT reason than
    /// the trailing-position problem every INSERT contract above solves:
    /// the clone's own content is an UNBOUNDED copy of whatever the
    /// original shape happens to carry, not a small fixed-shape output
    /// [`emit_inserted_subtree`] could enumerate the way a freshly-
    /// SYNTHESIZED shape's own fixed template allows (that paragraph's own
    /// reasoning, restated here rather than silently dropped). **This round
    /// closes it anyway — not by enumerating the clone's own content at
    /// all, but by never needing to**: the clone is
    /// [`crate::emit::clone_shape_with_new_id`]'s own literal BYTE-SPAN
    /// copy of the original, substituting only `p:cNvPr@id` (that
    /// function's own doc comment, verbatim: "byte-for-byte identical to
    /// the original except its own `p:cNvPr@id`"), so this contract never
    /// inspects the clone's own internals structurally — it pairs the
    /// ORIGINAL (before-tree) directly against the CLONE (after-tree)
    /// positionally (no [`align_children`] guesswork, the identical "pair
    /// by known identity, not by tag-only LCS" posture
    /// [`EditOpKind::ShapesUngrouped`]'s own per-pair walk already
    /// established one container level up) and requires the resulting
    /// [`diff_element`] walk to produce EXACTLY one delta: an
    /// [`DeltaKind::AttributeChanged`] on `id` at the clone's own
    /// `p:cNvPr`. Any other delta between original and clone — this
    /// primitive is never supposed to produce one, but a genuinely
    /// corrupted output might — fails this op's own contribution entirely
    /// (the honest, unexplained-loss answer for that case, matching every
    /// other precheck in this module).
    ///
    /// **The container-level insertion itself is a THIRD soundness
    /// argument, distinct from every one above** ([`EditOpKind::
    /// ShapesReordered`]/[`EditOpKind::ShapesGrouped`]'s own byte-span
    /// MULTISET — the sibling COUNT never changes for either of those —
    /// and [`EditOpKind::ShapesUngrouped`]'s own positional-splice
    /// congruence against a VIRTUAL reconstruction of a specific known
    /// shape). Here the container's own direct-children COUNT genuinely
    /// grows by exactly one, at a position this contract does NOT need to
    /// predict in advance (unlike [`EditOpKind::ParagraphInserted`]/
    /// [`EditOpKind::RunInserted`]/[`EditOpKind::ShapeInserted`]'s own
    /// TRAILING-only payload-pinned index): [`detect_losses`]'s own
    /// precheck locates the fresh clone directly by `new_id` among the
    /// AFTER-tree container's own children, removes it from that list, and
    /// requires the REMAINDER to equal the BEFORE-tree container's own
    /// children exactly, byte-for-byte, position for position — sound for
    /// an insertion at ANY position, not only a trailing one, because the
    /// clone's own identity (not a guessed index) is what locates it. The
    /// `false` arm in [`contract_covers`] exists solely so that function's
    /// own documented EXHAUSTIVE match still compiles for this variant —
    /// this variant's entire soundness argument lives in
    /// [`detect_losses`]'s own precheck, the same posture
    /// [`EditOpKind::ShapesReordered`]/[`EditOpKind::ShapesGrouped`]/
    /// [`EditOpKind::ShapesUngrouped`] already established.
    ///
    /// # Scope, precisely (this round)
    ///
    /// [`find_shape_node`]/[`find_shape_container`]'s own stated reach is
    /// `p:sp`/`p:cxnSp` only (their own doc comments) — this contract
    /// inherits that reach UNCHANGED rather than widening either walk, so
    /// it covers exactly [`crate::edit::duplicate_shape_and_reserialize`]'s
    /// own `p:sp`/`p:cxnSp` target kinds. `p:pic`/`p:graphicFrame` targets
    /// remain genuinely uncontracted by this round: `p:graphicFrame`'s own
    /// single-splice case is structurally identical to `p:sp`/`p:cxnSp`'s
    /// (real, buildable future work, simply not yet reached because the
    /// locate helpers do not walk that tag at all today), while a `p:pic`
    /// target additionally has TWO real shapes depending on its own
    /// `a:blip@r:embed` resolvability — a resolvable embed mints a FRESH
    /// `.rels` row (that function's own doc comment, "Relationship
    /// handling"), the same multi-part shape this module's own doc comment
    /// already states is architecturally outside [`detect_losses`]'s
    /// current single-part narrowing for
    /// [`crate::edit::set_run_hyperlink_and_reserialize`]/
    /// [`crate::edit::add_slide_and_reserialize`] — stated honestly as a
    /// scope boundary rather than silently assumed complete.
    ShapeDuplicated {
        /// The shape that was cloned —
        /// [`crate::edit::duplicate_shape_and_reserialize`]'s own
        /// `shape_id` parameter, [`find_shape_node`]/[`find_shape_container`]'s
        /// own BEFORE-tree lookup key.
        original_id: ObjectId,
        /// The freshly-minted clone's own identity — the `ObjectId` that
        /// function's own return value carries
        /// (`ObjectId::derive_shape(part_name, minted_id)`, that function's
        /// own doc comment), [`find_shape_node`]/[`find_shape_container`]'s
        /// own AFTER-tree lookup key.
        new_id: ObjectId,
    },
}

/// Where in `touched_part`'s own shape tree an edit's own delta contracts
/// are anchored — mirrors the exact `(shape_id, paragraph_index,
/// run_index)` / `shape_id`-alone identity space
/// [`crate::edit`]'s own four entry points already use. See the module
/// doc comment's "Deliberate deviations" section for why [`detect_losses`]
/// needs this at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTarget {
    /// A run-level edit ([`EditOpKind::RunColorSet`] through
    /// [`EditOpKind::RunTextSet`]), identified the same way
    /// `crate::edit::find_run_mut` locates it.
    Run {
        /// The owning shape's identity.
        shape_id: ObjectId,
        /// The target paragraph's index within the shape's `p:txBody`
        /// (among `a:p` children only).
        paragraph_index: u32,
        /// The target run's index within that paragraph (among
        /// `a:r`/`a:br`/`a:fld` children together, document order).
        run_index: u32,
    },
    /// A paragraph-level edit ([`EditOpKind::ParagraphAlignSet`]),
    /// identified the same `(shape_id, paragraph_index)` way
    /// [`crate::edit::set_paragraph_alignment_and_reserialize`] itself
    /// resolves it (that function indexes `body.paragraphs` directly, the
    /// lifted counterpart of the `a:p`-children-of-`p:txBody` walk
    /// [`find_paragraph_in_shape`] does here).
    ///
    /// A separate variant rather than reusing [`EditTarget::Run`] with a
    /// throwaway `run_index`: a paragraph-level op's deltas anchor at the
    /// `a:p` element itself (`a:p/a:pPr@algn`), one level ABOVE any run, so
    /// resolving to a run's path would put every contract formula one
    /// segment too deep and silently match nothing.
    Paragraph {
        /// The owning shape's identity.
        shape_id: ObjectId,
        /// The target paragraph's index within the shape's `p:txBody`
        /// (among `a:p` children only) — the same index space
        /// [`EditTarget::Run::paragraph_index`] uses.
        paragraph_index: u32,
    },
    /// A shape-level edit ([`EditOpKind::ShapeOffsetSet`] through
    /// [`EditOpKind::ShapeShadowSet`], excluding
    /// [`EditOpKind::ParagraphAlignSet`]), identified the same way
    /// `crate::edit::find_shape_mut` locates it.
    Shape {
        /// The target shape's identity.
        shape_id: ObjectId,
    },
    /// A whole-part edit with no shape/paragraph/run identity at all --
    /// [`EditOpKind::SlideBackgroundSet`]'s own target,
    /// `p:cSld/p:bg` (ECMA `CT_Background`), a SIBLING of `p:spTree` rather
    /// than anything reachable through a shape ([`crate::edit::
    /// set_slide_background_and_reserialize`]'s own doc comment: "the first
    /// entry point in this module for which that is true"). The FIRST
    /// [`EditTarget`] variant with no `shape_id` at all -- see
    /// [`EditTarget::shape_id`]'s own doc comment for how that ripples into
    /// this method's return type, and [`resolve_target_path`]'s own doc
    /// comment for how it resolves (`p:cSld`'s own path directly, never
    /// [`find_shape_node`]). Reused, unchanged, as [`EditOpKind::
    /// ShapeInserted`]/[`EditOpKind::TitlePlaceholderInserted`]'s own
    /// target too -- `p:spTree` is `p:cSld`'s OTHER required-cardinality-one
    /// child, so the identical `p:cSld` resolution already built for `p:bg`
    /// serves both without a new [`EditTarget`] case.
    Part,
}

impl EditTarget {
    /// The target shape's own identity, for the three variants that
    /// address one -- `None` for [`EditTarget::Part`], which addresses no
    /// shape at all (REL-REQ-5: no fabricated `ObjectId` standing in for
    /// "there is no shape here"). Every EXISTING caller of this method
    /// (every `*_target` helper and every direct `target.shape_id()` call
    /// in `crates/xenon-model/tests/loss.rs`) only ever constructs
    /// [`EditTarget::Run`]/[`EditTarget::Paragraph`]/[`EditTarget::Shape`],
    /// so this is `Some` in every case any pre-existing call site actually
    /// reaches -- the `Option` only bites new [`EditTarget::Part`] callers.
    #[must_use]
    pub fn shape_id(&self) -> Option<ObjectId> {
        match self {
            EditTarget::Run { shape_id, .. }
            | EditTarget::Paragraph { shape_id, .. }
            | EditTarget::Shape { shape_id } => Some(*shape_id),
            EditTarget::Part => None,
        }
    }
}

/// One structural delta's own category — the STRUCTURAL vocabulary App K
/// B.20's own recipe describes ("element counts, attr sets, text hashes"),
/// not a byte-diff (see the module doc comment's own citation of B.20's
/// "the inventory is structural... not byte-diff" property).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeltaKind {
    /// A whole part exists in the after-bytes with no before-bytes
    /// counterpart (by raw ZIP member name).
    PartAdded,
    /// A whole part exists in the before-bytes with no after-bytes
    /// counterpart.
    PartDropped,
    /// A part present on both sides (other than `touched_part`) differs --
    /// method, CRC32, or raw compressed bytes (IO-REQ-7's own clean-part
    /// guarantee; see the module doc comment).
    PartContentChanged,
    /// The parts common to both sides keep the same NAME SET but a
    /// different relative ORDER (IO-INV-5/IO-REQ-9: member order is
    /// preserved, clean or dirty). Anchored at [`PACKAGE_LEVEL`], not any
    /// one part.
    MemberOrderChanged,
    /// An element with this tag appears in the after-tree with no
    /// before-tree counterpart at this position (anchored at the PARENT's
    /// own path).
    ElementInserted {
        /// The inserted element's own tag name.
        tag: String,
    },
    /// An element with this tag appears in the before-tree with no
    /// after-tree counterpart at this position (anchored at the PARENT's
    /// own path).
    ElementRemoved {
        /// The removed element's own tag name.
        tag: String,
    },
    /// An attribute present after but not before (anchored at the OWNING
    /// element's own path).
    AttributeAdded {
        /// The attribute's own name.
        attr: String,
        /// Its value in the after-tree (raw, still XML-escaped).
        value: String,
    },
    /// An attribute present before but not after (anchored at the OWNING
    /// element's own path).
    AttributeRemoved {
        /// The attribute's own name.
        attr: String,
        /// Its value in the before-tree (raw, still XML-escaped).
        value: String,
    },
    /// An attribute present on both sides with a different value (anchored
    /// at the OWNING element's own path).
    AttributeChanged {
        /// The attribute's own name.
        attr: String,
        /// Its value before (raw, still XML-escaped).
        before: String,
        /// Its value after (raw, still XML-escaped).
        after: String,
    },
    /// A matched element's own inner content differs (anchored at that
    /// element's own path) — see the module doc comment's "Text-content
    /// comparison" section for why this is a span-based byte compare, not
    /// a child-node alignment.
    TextChanged {
        /// Raw inner content before (still XML-escaped).
        before: String,
        /// Raw inner content after (still XML-escaped).
        after: String,
    },
    /// A non-element node (comment/PI/CDATA/declaration, or the
    /// whole-document root itself when the two roots' own tag names
    /// differ) was inserted, removed, or changed. Collapsed into one
    /// coarse bucket — no [`EditOpKind`] contract in this module's own
    /// current op surface ever needs finer granularity here, stated
    /// honestly as a scope simplification rather than silently
    /// mis-categorized as one of the richer kinds above.
    NonElementNodeChanged,
}

/// One structural delta, fully classified and located — the unit both
/// [`LossSummary::explained`] and [`LossSummary::unexplained`] are made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LossRow {
    /// The part this delta concerns (normalized name, e.g.
    /// `/ppt/slides/slide1.xml`), or [`PACKAGE_LEVEL`] for a
    /// whole-package-level finding.
    pub part: String,
    /// A `/`-joined structural breadcrumb locating the delta within the
    /// part's own XML tree (empty for package/part-level rows that are not
    /// XML-structural at all — [`DeltaKind::PartAdded`]/`PartDropped`/
    /// `PartContentChanged`/`MemberOrderChanged`). See the module doc
    /// comment's "Path anchoring" section for the exact `tag#k` scheme.
    pub path: String,
    /// What kind of structural change this is.
    pub kind: DeltaKind,
}

impl core::fmt::Display for LossRow {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.path.is_empty() {
            write!(f, "{}: {:?}", self.part, self.kind)
        } else {
            write!(f, "{}: {} -- {:?}", self.part, self.path, self.kind)
        }
    }
}

/// SPEC-03 IO-A4 step 6's own output shape: every structural delta this
/// call found, sorted into whether some applied op's own contract covers
/// it.
#[derive(Debug, Clone, Default)]
pub struct LossSummary {
    /// Deltas a claimed [`EditOpKind`] contract accounts for.
    pub explained: Vec<LossRow>,
    /// Deltas no claimed op's contract accounts for — IO-A4 step 6's own
    /// release-blocking predicate: any non-empty `unexplained` is the
    /// zero-silent-loss failure this whole mechanism exists to catch.
    pub unexplained: Vec<LossRow>,
}

impl LossSummary {
    /// `true` iff [`Self::unexplained`] is empty.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.unexplained.is_empty()
    }
}

/// SPEC-03 Algorithm IO-A4, App K B.20's own recipe, against this engine's
/// current part-granularity write primitives — see the module doc comment
/// for the full normative citation, this module's own narrowing of it, and
/// why this signature differs from the originally suggested one.
///
/// `touched_part` uses the same normalized form (leading `/`)
/// [`crate::edit`]'s own `part_name` parameter and
/// [`xenon_opc::container::MemberEntry::part_name`] both use --
/// [`ObjectId::derive_shape`]'s own B.4 formula hashes this exact string,
/// so passing the same value the original edit call used is required for
/// `target` resolution to succeed, not merely convention.
///
/// `target: None` skips per-delta contract matching entirely (every delta
/// found within `touched_part` lands in `unexplained`) — see the module
/// doc comment's "Deliberate deviations" section for the one real caller
/// this serves (`assert_only_named_part_changed`'s own delegation).
///
/// # Errors
/// See [`LossDetectError`]'s own per-variant doc comments.
pub fn detect_losses(
    before_pptx_bytes: &[u8],
    after_pptx_bytes: &[u8],
    touched_part: &str,
    target: Option<EditTarget>,
    applied_ops: &[EditOpKind],
) -> Result<LossSummary, LossDetectError> {
    let opc_limits = OpcLimits::default();
    let xml_limits = XmlLimits::default();

    let before_inv = read_inventory(before_pptx_bytes, &opc_limits).map_err(|error| {
        LossDetectError::Container {
            side: Side::Before,
            error,
        }
    })?;
    let after_inv = read_inventory(after_pptx_bytes, &opc_limits).map_err(|error| {
        LossDetectError::Container {
            side: Side::After,
            error,
        }
    })?;

    let before_touched = before_inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(touched_part))
        .ok_or_else(|| LossDetectError::PartNotFound {
            side: Side::Before,
            name: touched_part.to_string(),
        })?;
    let after_touched = after_inv
        .members
        .iter()
        .find(|m| m.part_name().as_deref() == Some(touched_part))
        .ok_or_else(|| LossDetectError::PartNotFound {
            side: Side::After,
            name: touched_part.to_string(),
        })?;

    // Steps 2-3 (part-set join, common-part byte compare), narrowed to
    // this engine's part-granularity write primitives — see the module
    // doc comment. Every row this produces is unexplained by construction
    // (no EditOpKind contract in this module ever covers a structural
    // package-level change or a part other than touched_part).
    let mut unexplained = Vec::new();
    check_other_parts(
        before_pptx_bytes,
        &before_inv,
        after_pptx_bytes,
        &after_inv,
        &opc_limits,
        touched_part,
        &mut unexplained,
    )?;

    // The touched part's own structural diff.
    let before_bytes =
        read_member_bytes(before_pptx_bytes, before_touched, &opc_limits).map_err(|error| {
            LossDetectError::Container {
                side: Side::Before,
                error,
            }
        })?;
    let after_bytes =
        read_member_bytes(after_pptx_bytes, after_touched, &opc_limits).map_err(|error| {
            LossDetectError::Container {
                side: Side::After,
                error,
            }
        })?;

    let before_tree =
        RawTree::parse(&before_bytes.bytes, &xml_limits).map_err(|error| LossDetectError::Xml {
            side: Side::Before,
            part: touched_part.to_string(),
            error,
        })?;
    let after_tree =
        RawTree::parse(&after_bytes.bytes, &xml_limits).map_err(|error| LossDetectError::Xml {
            side: Side::After,
            part: touched_part.to_string(),
            error,
        })?;

    // EditOpKind::ShapesReordered's own pre-check, BEFORE the generic
    // diff_element walk below ever runs -- see that variant's own doc
    // comment, and the module doc comment's "closes the z-order obstacle"
    // paragraph, for the full soundness argument this establishes. For
    // every ShapesReordered op among applied_ops whose moved shape's own
    // immediate-parent container resolves on BOTH sides and whose direct
    // children form the same byte-span multiset on both sides
    // (container_children_multiset_equal), that container's own
    // BEFORE-tree node index is recorded here so diff_element skips
    // descending into its children entirely -- an op whose container does
    // not resolve, or whose multiset check fails, contributes nothing to
    // this list, so the ordinary walk covers it exactly as it would with no
    // ShapesReordered op present at all (the honest, unexplained-loss
    // answer for a genuine concurrent edit).
    let mut suppress_children_of: Vec<usize> = Vec::new();
    for op in applied_ops {
        if let EditOpKind::ShapesReordered { shape_id } = op {
            if let (Some((b_container, _)), Some((a_container, _))) = (
                find_shape_container(&before_tree, touched_part, *shape_id),
                find_shape_container(&after_tree, touched_part, *shape_id),
            ) {
                if container_children_multiset_equal(
                    &before_tree,
                    b_container,
                    &after_tree,
                    a_container,
                ) {
                    suppress_children_of.push(b_container);
                }
            }
        }
    }

    // EditOpKind::ShapesGrouped's own pre-check, same shape as
    // ShapesReordered's own just above but TWO-LEVEL -- see that variant's
    // own doc comment for the full soundness argument. For every
    // ShapesGrouped op among applied_ops whose fresh group node resolves in
    // the AFTER tree (by group_id, restricted to p:spTree's own DIRECT
    // children -- group_shapes_and_reserialize's own v1 boundary, never
    // nested), whose own non-wrapper child count matches shape_ids.len(),
    // and whose "unwrap the group back into its own children" virtual
    // multiset equals p:spTree's own BEFORE direct-children multiset
    // (container_children_multiset_equal_with_group_unwrapped),
    // p:spTree's own BEFORE-tree node index is recorded the same way --
    // an op whose group node does not resolve, whose count mismatches, or
    // whose multiset check fails contributes nothing, so the ordinary walk
    // covers it exactly as it would with no ShapesGrouped op present at all.
    for op in applied_ops {
        if let EditOpKind::ShapesGrouped {
            shape_ids,
            group_id,
        } = op
        {
            if let (Some((b_sp_tree, _)), Some((a_sp_tree, _))) = (
                find_by_tag_suffix(
                    &before_tree,
                    before_tree.root_index(),
                    &root_path(&before_tree),
                    b"spTree",
                ),
                find_by_tag_suffix(
                    &after_tree,
                    after_tree.root_index(),
                    &root_path(&after_tree),
                    b"spTree",
                ),
            ) {
                if let Some(a_group_node) =
                    find_direct_group_child(&after_tree, a_sp_tree, touched_part, *group_id)
                {
                    let moved_count = element_children(&after_tree, a_group_node)
                        .iter()
                        .filter(|&&gc| {
                            !(has_tag(&after_tree, gc, b"p:nvGrpSpPr")
                                || has_tag(&after_tree, gc, b"p:grpSpPr"))
                        })
                        .count();
                    if moved_count == shape_ids.len()
                        && container_children_multiset_equal_with_group_unwrapped(
                            &before_tree,
                            b_sp_tree,
                            &after_tree,
                            a_sp_tree,
                            a_group_node,
                        )
                    {
                        suppress_children_of.push(b_sp_tree);
                    }
                }
            }
        }
    }

    // EditOpKind::ShapesUngrouped's own precheck, same slot as
    // ShapesReordered's/ShapesGrouped's own just above -- but a genuinely
    // DIFFERENT soundness argument from either (positional splice-
    // congruence, not a byte-span multiset -- see that variant's own doc
    // comment for the full argument, and the module doc comment's "A LATER
    // round closes that other half anyway" paragraph for the short
    // version). For every ShapesUngrouped op among applied_ops whose
    // dissolved group resolves as one of p:spTree's own DIRECT BEFORE-tree
    // children (find_direct_group_child, restricted to top-level --
    // ungroup_shapes_and_reserialize's own v1 boundary, never nested) and
    // whose own non-wrapper child count matches child_ids.len(), this
    // splices that group's own BEFORE-tree children into its own slot among
    // p:spTree's BEFORE-tree children (splice_group_children_into_sp_tree)
    // and requires the resulting VIRTUAL list to match p:spTree's own REAL
    // AFTER-tree children exactly, position for position, in both length
    // AND tag (same_tag_sequence) -- a cheap, purely structural bail before
    // the per-pair structural diff below ever runs. Only when that holds
    // does this pair virtual[i] against real_after[i] directly BY POSITION
    // (no LCS/tag-matching needed at all -- emit_sp_tree_with_ungrouped_group's
    // own doc comment guarantees this exact order, verified rather than
    // trusted by the congruence check just performed) and run the ordinary
    // diff_element walk on each pair (empty suppress_children_of for this
    // one call -- a full structural descent is exactly what this precheck
    // wants), requiring every resulting Delta match
    // ungroup_child_delta_conforms's own narrow xfrm-only contract, branched
    // by the promoted child's own tag exactly the way
    // emit_group_child_with_rewritten_xfrm's own match is branched. Only if
    // EVERY pair's every delta conforms does this add p:spTree's own
    // BEFORE-tree node index to suppress_children_of (so the generic
    // diff_element walk below never descends into it at all -- the same
    // targeted bypass ShapesReordered/ShapesGrouped already use) AND stage
    // every individual per-child delta directly into `pre_explained` below,
    // merged into `explained` once built (this op's contract does not route
    // through contract_covers at all -- see that function's own
    // ShapesUngrouped arm). Any failure at any step -- the group does not
    // resolve, the count mismatches, the tag sequence does not match
    // position-for-position, or even ONE delta among all the per-pair diffs
    // fails to conform -- aborts the WHOLE op's own contribution: no
    // suppression, no pre-explained rows, so the ordinary,
    // still-align_children-limited walk covers it exactly as it would with
    // no ShapesUngrouped op present at all (the honest, unexplained-loss
    // answer for a genuine concurrent edit -- see
    // ungroup_with_corrupted_content_still_reports_loss in
    // crates/xenon-model/tests/loss.rs for the real, executed proof).
    let mut pre_explained: Vec<LossRow> = Vec::new();
    for op in applied_ops {
        if let EditOpKind::ShapesUngrouped {
            group_id,
            child_ids,
        } = op
        {
            let Some((b_sp_tree, _)) = find_by_tag_suffix(
                &before_tree,
                before_tree.root_index(),
                &root_path(&before_tree),
                b"spTree",
            ) else {
                continue;
            };
            let Some((a_sp_tree, a_sp_tree_path)) = find_by_tag_suffix(
                &after_tree,
                after_tree.root_index(),
                &root_path(&after_tree),
                b"spTree",
            ) else {
                continue;
            };
            let Some(b_group_node) =
                find_direct_group_child(&before_tree, b_sp_tree, touched_part, *group_id)
            else {
                continue;
            };
            let Some(virtual_before) = splice_group_children_into_sp_tree(
                &before_tree,
                b_sp_tree,
                b_group_node,
                child_ids.len(),
            ) else {
                continue;
            };
            let after_paths = child_paths(&after_tree, a_sp_tree, &a_sp_tree_path);
            let real_after: Vec<usize> = after_paths.iter().map(|(n, _)| *n).collect();
            if !same_tag_sequence(&before_tree, &virtual_before, &after_tree, &real_after) {
                continue;
            }

            let mut child_deltas: Vec<Delta> = Vec::new();
            let mut conforms = true;
            'pairs: for (i, (&b_node, &a_node)) in
                virtual_before.iter().zip(real_after.iter()).enumerate()
            {
                let Some(child_tag) = tag_name(&before_tree, b_node) else {
                    conforms = false;
                    break 'pairs;
                };
                let child_path = &after_paths[i].1;
                let mut pair_deltas: Vec<Delta> = Vec::new();
                diff_element(
                    &before_tree,
                    b_node,
                    &after_tree,
                    a_node,
                    child_path,
                    &[],
                    &mut pair_deltas,
                );
                for delta in &pair_deltas {
                    if !ungroup_child_delta_conforms(child_tag, child_path, delta) {
                        conforms = false;
                        break 'pairs;
                    }
                }
                child_deltas.extend(pair_deltas);
            }

            if conforms {
                suppress_children_of.push(b_sp_tree);
                for delta in child_deltas {
                    pre_explained.push(LossRow {
                        part: touched_part.to_string(),
                        path: delta.path,
                        kind: delta.kind,
                    });
                }
            }
        }
    }

    // EditOpKind::ShapeDuplicated's own precheck, same slot as the three
    // above -- a THIRD distinct soundness argument again (see that
    // variant's own doc comment for the full reasoning): neither a
    // byte-span MULTISET (ShapesReordered/ShapesGrouped -- the sibling
    // COUNT itself never changes for either of those) nor a positional-
    // splice congruence against a VIRTUAL reconstruction of a KNOWN group
    // (ShapesUngrouped). This is closer to yet simpler than either:
    // duplicate_shape_and_reserialize adds exactly ONE new sibling
    // somewhere in its container's own direct-children list, so removing
    // whichever AFTER-tree child resolves to `new_id` must reproduce the
    // BEFORE-tree's own full children list byte-for-byte, position for
    // position -- no "unwrap a group" bookkeeping needed, since nothing
    // else in the container ever moves. For every ShapeDuplicated op among
    // applied_ops whose `original_id`/`new_id` both resolve (p:sp/p:cxnSp
    // only -- find_shape_node/find_shape_container's own stated reach,
    // this variant's own doc comment states this round's scope boundary)
    // to the SAME container on both sides (by path, not merely by node
    // index -- the two trees never share indices) and whose own children
    // satisfy that removal property, this stages the container-level
    // ElementInserted row AND the clone's own single p:cNvPr@id delta
    // directly into `pre_explained`, then suppresses that container's
    // children the same way the three prechecks above do. Any failure at
    // any step contributes nothing, so the ordinary walk covers it exactly
    // as it would with no ShapeDuplicated op present at all (the honest,
    // unexplained-loss answer for a genuine concurrent edit).
    for op in applied_ops {
        if let EditOpKind::ShapeDuplicated {
            original_id,
            new_id,
        } = op
        {
            let Some((orig_node, _)) = find_shape_node(&before_tree, touched_part, *original_id)
            else {
                continue;
            };
            let Some((before_container, before_container_path)) =
                find_shape_container(&before_tree, touched_part, *original_id)
            else {
                continue;
            };
            let Some((new_node, new_path)) = find_shape_node(&after_tree, touched_part, *new_id)
            else {
                continue;
            };
            let Some((after_container, after_container_path)) =
                find_shape_container(&after_tree, touched_part, *new_id)
            else {
                continue;
            };
            if before_container_path != after_container_path {
                continue;
            }

            let before_children: Vec<usize> =
                element_children(&before_tree, before_container).to_vec();
            let after_children: Vec<usize> =
                element_children(&after_tree, after_container).to_vec();
            if after_children.len() != before_children.len() + 1 {
                continue;
            }
            let Some(new_pos) = after_children.iter().position(|&n| n == new_node) else {
                continue;
            };

            // Every OTHER direct child (element or not -- element_outer_
            // content's own doc comment, the identical "check every direct
            // child, not just elements" conservatism ShapesReordered's own
            // multiset check already established) must reproduce the
            // BEFORE-tree's own children list byte-for-byte, position for
            // position, once the clone itself is removed from the AFTER
            // list.
            let mut rest_matches = true;
            let mut b_iter = before_children.iter();
            for (i, &a_node) in after_children.iter().enumerate() {
                if i == new_pos {
                    continue;
                }
                let Some(&b_node) = b_iter.next() else {
                    rest_matches = false;
                    break;
                };
                if !eq_bytes(
                    element_outer_content(&before_tree, b_node),
                    element_outer_content(&after_tree, a_node),
                ) {
                    rest_matches = false;
                    break;
                }
            }
            if b_iter.next().is_some() {
                rest_matches = false;
            }
            if !rest_matches {
                continue;
            }

            // The clone's own content, paired DIRECTLY against the
            // original (no align_children guesswork -- the identical "pair
            // positionally, not by tag-only LCS" posture
            // EditOpKind::ShapesUngrouped's own per-pair walk already
            // establishes one container level up) must differ by EXACTLY
            // one delta: the minted p:cNvPr@id
            // (crate::emit::clone_shape_with_new_id's own doc comment --
            // "byte-for-byte identical to the original except its own
            // p:cNvPr@id").
            let mut clone_deltas: Vec<Delta> = Vec::new();
            diff_element(
                &before_tree,
                orig_node,
                &after_tree,
                new_node,
                &new_path,
                &[],
                &mut clone_deltas,
            );
            let conforms = clone_deltas.len() == 1
                && clone_deltas[0].path.ends_with("p:cNvPr#0")
                && matches!(
                    &clone_deltas[0].kind,
                    DeltaKind::AttributeChanged { attr, .. } if attr == "id"
                );
            if !conforms {
                continue;
            }
            let Some(tag) = tag_name(&after_tree, new_node) else {
                continue;
            };

            suppress_children_of.push(before_container);
            pre_explained.push(LossRow {
                part: touched_part.to_string(),
                path: before_container_path,
                kind: DeltaKind::ElementInserted {
                    tag: String::from_utf8_lossy(tag).into_owned(),
                },
            });
            for delta in clone_deltas {
                pre_explained.push(LossRow {
                    part: touched_part.to_string(),
                    path: delta.path,
                    kind: delta.kind,
                });
            }
        }
    }

    // EditOpKind::ParagraphInserted's own MIDDLE-splice-position precheck
    // -- closes the module doc comment's own "remains real, buildable
    // future work" gap for this variant, via
    // locate_spliced_child_by_position's own generalization of
    // EditOpKind::ShapeDuplicated's own precheck technique from IDENTITY
    // to POSITION (that function's own doc comment has the full argument).
    // The TRAILING case (at_index == the shape's own pre-call paragraph
    // count) already passes through this precheck too -- it is not a
    // separate code path, since the remainder-congruence check this leans
    // on holds at ANY splice position, trailing included; this precheck
    // simply SUBSUMES what the ordinary align_children-driven walk already
    // got right for that one position, rather than special-casing around
    // it. For every ParagraphInserted op among applied_ops whose `target`
    // (the single `target` parameter this whole call carries) is an
    // EditTarget::Shape resolving to a p:txBody on BOTH sides, whose own
    // children satisfy the removal property, AND whose fresh a:p's own
    // structural decomposition (emit_inserted_subtree) conforms EXACTLY to
    // this variant's own existing contract_covers arm (reused unchanged --
    // the SAME per-attribute validation the trailing-only case already
    // relied on, so a real edit whose fresh subtree carries anything
    // beyond synthesize_new_paragraph_xml's own fixed shape still falls
    // through to unexplained, never silently over-claimed), this stages
    // the fresh a:p's own rows directly into pre_explained and suppresses
    // p:txBody's own children the same way the four prechecks above do.
    // Any failure at any step -- wrong claimed at_index, a genuine
    // concurrent edit to a shifted same-tag sibling, an unrecognized fresh
    // shape -- contributes nothing, so the ordinary walk (and this
    // variant's own OLD trailing-only contract_covers arm) covers it
    // exactly as it would with no this precheck present at all --
    // `paragraph_inserted_in_the_middle_is_explained` and
    // `detects_an_unclaimed_shifted_sibling_edit_alongside_a_middle_paragraph_insert_as_unexplained`
    // (`crates/xenon-model/tests/loss.rs`) are the positive/negative proof
    // pair this is not over-forgiving.
    for op in applied_ops {
        if let EditOpKind::ParagraphInserted { at_index } = op {
            let Some(EditTarget::Shape { shape_id }) = target else {
                continue;
            };
            let Some((before_shape, before_shape_path)) =
                find_shape_node(&before_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((after_shape, after_shape_path)) =
                find_shape_node(&after_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((before_txbody, _)) =
                child_paths(&before_tree, before_shape, &before_shape_path)
                    .into_iter()
                    .find(|(c, _)| has_tag(&before_tree, *c, b"p:txBody"))
            else {
                continue;
            };
            let Some((after_txbody, after_txbody_path)) =
                child_paths(&after_tree, after_shape, &after_shape_path)
                    .into_iter()
                    .find(|(c, _)| has_tag(&after_tree, *c, b"p:txBody"))
            else {
                continue;
            };

            let Some((new_p, new_p_path)) = locate_spliced_child_by_position(
                &before_tree,
                before_txbody,
                &after_tree,
                after_txbody,
                &after_txbody_path,
                *at_index as usize,
                |t| t == b"a:p",
            ) else {
                continue;
            };

            let mut fresh_deltas: Vec<Delta> = Vec::new();
            emit_inserted_subtree(
                &after_tree,
                new_p,
                &after_txbody_path,
                &new_p_path,
                &mut fresh_deltas,
            );
            let conforms = fresh_deltas.iter().all(|d| {
                contract_covers(
                    EditOpKind::ParagraphInserted {
                        at_index: *at_index,
                    },
                    &before_shape_path,
                    d,
                )
            });
            if !conforms {
                continue;
            }

            suppress_children_of.push(before_txbody);
            for delta in fresh_deltas {
                pre_explained.push(LossRow {
                    part: touched_part.to_string(),
                    path: delta.path,
                    kind: delta.kind,
                });
            }
        }
    }

    // EditOpKind::RunInserted's own MIDDLE-splice-position precheck -- the
    // run-level counterpart of the ParagraphInserted precheck just above,
    // one tree level down (a target PARAGRAPH's own direct children,
    // rather than a target SHAPE's own p:txBody children). Reuses the
    // identical locate_spliced_child_by_position/contract_covers-validation
    // shape; `tag_matches` recognizes any of is_run_like_tag's three tags
    // (at_run_index's own combined a:r/a:br/a:fld index space) rather than
    // `a:p` alone. Inherits this variant's own EXISTING "every pre-existing
    // run-like child must be a:r-tagged" v1 scope boundary for free, with
    // no extra check needed: locate_spliced_child_by_position's own
    // `new_r_path` is computed from the REAL after-tree structure (the
    // fresh run's own TRUE tag-specific #k), so when an a:br/a:fld is
    // interspersed and that true #k diverges from the combined
    // `at_run_index`, the conforms check below (which still validates
    // against contract_covers's own `at_run_index`-assuming formula)
    // simply fails to match and this precheck falls through, the identical
    // safe-failure shape every case above already guarantees.
    for op in applied_ops {
        if let EditOpKind::RunInserted { at_run_index } = op {
            let Some(EditTarget::Paragraph {
                shape_id,
                paragraph_index,
            }) = target
            else {
                continue;
            };
            let Some((before_shape, before_shape_path)) =
                find_shape_node(&before_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((after_shape, after_shape_path)) =
                find_shape_node(&after_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((before_para, before_para_path)) = find_paragraph_in_shape(
                &before_tree,
                before_shape,
                &before_shape_path,
                paragraph_index,
            ) else {
                continue;
            };
            let Some((after_para, after_para_path)) = find_paragraph_in_shape(
                &after_tree,
                after_shape,
                &after_shape_path,
                paragraph_index,
            ) else {
                continue;
            };

            let Some((new_r, new_r_path)) = locate_spliced_child_by_position(
                &before_tree,
                before_para,
                &after_tree,
                after_para,
                &after_para_path,
                *at_run_index as usize,
                |t| matches!(t, b"a:r" | b"a:br" | b"a:fld"),
            ) else {
                continue;
            };

            let mut fresh_deltas: Vec<Delta> = Vec::new();
            emit_inserted_subtree(
                &after_tree,
                new_r,
                &after_para_path,
                &new_r_path,
                &mut fresh_deltas,
            );
            let conforms = fresh_deltas.iter().all(|d| {
                contract_covers(
                    EditOpKind::RunInserted {
                        at_run_index: *at_run_index,
                    },
                    &before_para_path,
                    d,
                )
            });
            if !conforms {
                continue;
            }

            suppress_children_of.push(before_para);
            for delta in fresh_deltas {
                pre_explained.push(LossRow {
                    part: touched_part.to_string(),
                    path: delta.path,
                    kind: delta.kind,
                });
            }
        }
    }

    // EditOpKind::RunSplit's own precheck. A split changes the NUMBER of
    // the paragraph's children, so -- like the splice above -- it cannot be
    // judged delta by delta; it is judged whole, here, and soundly:
    //   * the paragraph has exactly one more child than it had;
    //   * every child but the split run is byte-for-byte what it was, in
    //     the same order, around the two halves;
    //   * each half is an `a:r` whose attributes and whose every child
    //     except `a:t` are byte-for-byte the original's;
    //   * the halves' text, joined, is the original's text, with neither
    //     half empty.
    // Anything else falls through to the ordinary walk and is reported.
    for op in applied_ops {
        if let EditOpKind::RunSplit { run_index } = op {
            let Some(EditTarget::Paragraph {
                shape_id,
                paragraph_index,
            }) = target
            else {
                continue;
            };
            let Some((before_shape, before_shape_path)) =
                find_shape_node(&before_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((after_shape, after_shape_path)) =
                find_shape_node(&after_tree, touched_part, shape_id)
            else {
                continue;
            };
            let Some((before_para, _)) = find_paragraph_in_shape(
                &before_tree,
                before_shape,
                &before_shape_path,
                paragraph_index,
            ) else {
                continue;
            };
            let Some((after_para, after_para_path)) = find_paragraph_in_shape(
                &after_tree,
                after_shape,
                &after_shape_path,
                paragraph_index,
            ) else {
                continue;
            };

            let before_children: Vec<usize> = element_children(&before_tree, before_para).to_vec();
            let a_pairs = child_paths(&after_tree, after_para, &after_para_path);
            if a_pairs.len() != before_children.len() + 1 {
                continue;
            }
            let run_like = |t: &[u8]| matches!(t, b"a:r" | b"a:br" | b"a:fld");
            let Some(pos) = before_children
                .iter()
                .enumerate()
                .filter(|(_, n)| tag_name(&before_tree, **n).is_some_and(run_like))
                .nth(*run_index as usize)
                .map(|(i, _)| i)
            else {
                continue;
            };
            let original = before_children[pos];
            let (left, left_path) = a_pairs[pos].clone();
            let (right, right_path) = a_pairs[pos + 1].clone();
            let untouched = before_children.iter().enumerate().all(|(i, &b_node)| {
                if i == pos {
                    return true;
                }
                let a_node = a_pairs[if i < pos { i } else { i + 1 }].0;
                eq_bytes(
                    element_outer_content(&before_tree, b_node),
                    element_outer_content(&after_tree, a_node),
                )
            });
            if !untouched
                || !run_is_half_of(&before_tree, original, &after_tree, left)
                || !run_is_half_of(&before_tree, original, &after_tree, right)
            {
                continue;
            }
            let text_of = |tree: &RawTree, run: usize| -> Vec<u8> {
                element_children(tree, run)
                    .iter()
                    .filter(|&&c| tag_name(tree, c) == Some(b"a:t".as_slice()))
                    .flat_map(|&c| element_inner_content(tree, c).to_vec())
                    .collect()
            };
            let (l_text, r_text) = (text_of(&after_tree, left), text_of(&after_tree, right));
            let mut joined = l_text.clone();
            joined.extend_from_slice(&r_text);
            if l_text.is_empty() || r_text.is_empty() || joined != text_of(&before_tree, original) {
                continue;
            }

            suppress_children_of.push(before_para);
            let mut fresh_deltas: Vec<Delta> = Vec::new();
            emit_inserted_subtree(
                &after_tree,
                right,
                &after_para_path,
                &right_path,
                &mut fresh_deltas,
            );
            for delta in fresh_deltas {
                pre_explained.push(LossRow {
                    part: touched_part.to_string(),
                    path: delta.path,
                    kind: delta.kind,
                });
            }
            pre_explained.push(LossRow {
                part: touched_part.to_string(),
                path: format!("{left_path}/a:t#0"),
                kind: DeltaKind::TextChanged {
                    before: String::from_utf8_lossy(&joined).into_owned(),
                    after: String::from_utf8_lossy(&l_text).into_owned(),
                },
            });
        }
    }

    let mut raw_deltas = Vec::new();
    let b_root = before_tree.root_index();
    let a_root = after_tree.root_index();
    let roots_match = match (
        tag_name(&before_tree, b_root),
        tag_name(&after_tree, a_root),
    ) {
        (Some(bn), Some(an)) => eq_bytes(bn, an),
        _ => false,
    };
    if roots_match {
        diff_element(
            &before_tree,
            b_root,
            &after_tree,
            a_root,
            &root_path(&before_tree),
            &suppress_children_of,
            &mut raw_deltas,
        );
    } else {
        raw_deltas.push(Delta {
            path: String::new(),
            kind: DeltaKind::NonElementNodeChanged,
        });
    }

    let target_path = match target {
        Some(t) => Some(resolve_target_path(&before_tree, touched_part, t).ok_or(
            LossDetectError::TargetNotFound {
                shape_id: t.shape_id(),
            },
        )?),
        None => None,
    };

    let mut explained = Vec::new();
    for delta in raw_deltas {
        let is_explained = match &target_path {
            Some(tp) => applied_ops
                .iter()
                .any(|op| contract_covers(op.clone(), tp, &delta)),
            None => false,
        };
        let row = LossRow {
            part: touched_part.to_string(),
            path: delta.path,
            kind: delta.kind,
        };
        if is_explained {
            explained.push(row);
        } else {
            unexplained.push(row);
        }
    }
    // EditOpKind::ShapesUngrouped's own precheck stages its own per-child
    // rows directly here, bypassing contract_covers entirely (that
    // variant's own doc comment) -- merged in only now, after the ordinary
    // walk above has already run, so a row this precheck pre-explains can
    // never accidentally shadow a genuine unexplained row the ordinary walk
    // would otherwise have produced for the very same delta (the two sets
    // are disjoint by construction: suppress_children_of already kept
    // p:spTree's own children out of raw_deltas whenever pre_explained is
    // non-empty for that container).
    explained.extend(pre_explained);

    Ok(LossSummary {
        explained,
        unexplained,
    })
}

/// IO-A4 steps 2-3/5 as narrowed for this engine's part-granularity writer
/// (see the module doc comment): part-set join (added/dropped, by raw ZIP
/// member name — App K B.20's own "member order... methods" facts feed
/// the same join), a member-order check over the common name sequence
/// (IO-INV-5), and byte-identity (method + CRC32 + raw compressed bytes)
/// for every common part OTHER than `touched_part`. Every row pushed here
/// is unconditionally unexplained — no [`EditOpKind`] in this module's
/// current op surface ever legitimately produces a package-structural or
/// foreign-part change.
fn check_other_parts(
    before_pptx_bytes: &[u8],
    before_inv: &PartInventory,
    after_pptx_bytes: &[u8],
    after_inv: &PartInventory,
    opc_limits: &OpcLimits,
    touched_part: &str,
    unexplained: &mut Vec<LossRow>,
) -> Result<(), LossDetectError> {
    for b in &before_inv.members {
        if !after_inv.members.iter().any(|a| a.name_raw == b.name_raw) {
            unexplained.push(LossRow {
                part: display_part_name(b),
                path: String::new(),
                kind: DeltaKind::PartDropped,
            });
        }
    }
    for a in &after_inv.members {
        if !before_inv.members.iter().any(|b| b.name_raw == a.name_raw) {
            unexplained.push(LossRow {
                part: display_part_name(a),
                path: String::new(),
                kind: DeltaKind::PartAdded,
            });
        }
    }

    let before_common: Vec<&Vec<u8>> = before_inv
        .members
        .iter()
        .map(|m| &m.name_raw)
        .filter(|n| after_inv.members.iter().any(|a| &a.name_raw == *n))
        .collect();
    let after_common: Vec<&Vec<u8>> = after_inv
        .members
        .iter()
        .map(|m| &m.name_raw)
        .filter(|n| before_inv.members.iter().any(|b| &b.name_raw == *n))
        .collect();
    if before_common != after_common {
        unexplained.push(LossRow {
            part: PACKAGE_LEVEL.to_string(),
            path: String::new(),
            kind: DeltaKind::MemberOrderChanged,
        });
    }

    for b in &before_inv.members {
        if b.part_name().as_deref() == Some(touched_part) {
            continue;
        }
        let Some(a) = after_inv.members.iter().find(|a| a.name_raw == b.name_raw) else {
            continue; // already reported PartDropped above
        };
        if b.method != a.method || b.crc32 != a.crc32 {
            unexplained.push(LossRow {
                part: display_part_name(b),
                path: String::new(),
                kind: DeltaKind::PartContentChanged,
            });
            continue;
        }
        let b_raw = read_member_raw_bytes(before_pptx_bytes, b, opc_limits).map_err(|error| {
            LossDetectError::Container {
                side: Side::Before,
                error,
            }
        })?;
        let a_raw = read_member_raw_bytes(after_pptx_bytes, a, opc_limits).map_err(|error| {
            LossDetectError::Container {
                side: Side::After,
                error,
            }
        })?;
        if b_raw.bytes != a_raw.bytes {
            unexplained.push(LossRow {
                part: display_part_name(b),
                path: String::new(),
                kind: DeltaKind::PartContentChanged,
            });
        }
    }
    Ok(())
}

/// Normalized part name when available, else a raw fallback (quarantined /
/// non-UTF8 members — [`MemberEntry::part_name`] returns `None` for
/// these, but this module must still be able to name them in a row).
fn display_part_name(m: &MemberEntry) -> String {
    m.part_name()
        .unwrap_or_else(|| format!("<raw:{}>", String::from_utf8_lossy(&m.name_raw)))
}

/// [`EditOpKind::ParagraphInserted`]/[`EditOpKind::RunInserted`]'s own
/// middle-splice-position precheck ingredient — the module doc comment's
/// own "can a caller-supplied exact index bypass [`align_children`]'s own
/// guessing entirely" question, answered here: yes, by generalizing
/// [`EditOpKind::ShapeDuplicated`]'s own "virtual splice, byte-compare the
/// remainder" technique from IDENTITY-based location (that variant's own
/// `new_id` lookup via [`find_shape_node`]) to POSITION-based location,
/// since [`crate::edit::insert_paragraph_and_reserialize`]/
/// [`crate::edit::insert_run_and_reserialize`] already hand this module
/// the fresh element's own exact splice index (`at_index`/`at_run_index`)
/// — there is no identity left to resolve at all, only a position to
/// trust-but-verify.
///
/// `container`/`container_path` name the AFTER-tree parent whose direct
/// children are being spliced (`p:txBody` for a paragraph insert, the
/// target `a:p` for a run insert); `before_container` is that SAME
/// element's own BEFORE-tree counterpart (already resolved by the caller
/// — this function never itself decides which node on each side
/// corresponds to the other, only what happens once both are known).
/// `index` is the claimed splice position (`at_index`/`at_run_index`,
/// already cast to `usize`); `tag_matches` recognizes which AFTER-tree
/// direct children are candidates for "the fresh element" at all — `a:p`
/// alone for a paragraph insert (paragraph_index's own definition, the
/// same tag [`find_paragraph_in_shape`] filters on), or any of
/// [`is_run_like_tag`]'s three tags for a run insert (`at_run_index`'s own
/// combined index space, the same tags [`find_run_in_shape`] filters on).
///
/// Returns the fresh element's own `(node, path)` pair — `path` computed
/// by the SAME [`child_paths`] scheme every path in this module already
/// uses, so it is guaranteed (not merely expected) to end in
/// `{tag}#{index}` exactly, by construction of how [`child_paths`] numbers
/// same-tag siblings in document order — **only when the remainder
/// congruence holds**: `container`'s own AFTER-tree children, with the
/// `index`-th `tag_matches`-satisfying one removed, must reproduce
/// `before_container`'s own FULL BEFORE-tree children list byte-for-byte
/// ([`element_outer_content`]), position for position — covering every
/// direct child, not only same-tag ones, the identical "check every
/// direct child, not just elements" conservatism
/// [`container_children_multiset_equal`]/[`EditOpKind::ShapeDuplicated`]'s
/// own precheck already apply one container level up. `None` for every
/// failure mode (wrong child-count delta, `index` out of range for
/// `tag_matches`-satisfying children, or any single byte mismatch
/// anywhere in the remainder) — a caller that receives `None` falls
/// through to the ordinary [`align_children`]-driven walk exactly as if
/// this function did not exist, the same safe-failure shape every other
/// precheck in this module already guarantees.
///
/// **Why this is sound at ANY splice position, unlike
/// [`align_children`]'s own tag-only [`ChildSig`]**: this check never asks
/// "which children align with which" at all — it asks the strictly
/// stronger question "does removing exactly one candidate reproduce the
/// other side exactly", which [`align_children`]'s own same-tag-run
/// ambiguity cannot corrupt because no LCS/backtracking is involved.
/// [`crate::emit::emit_txbody_with_paragraph_op`]/
/// [`crate::emit::emit_paragraph_run_op`]'s own doc comments confirm the
/// real writer behavior this leans on: every pre-existing paragraph/run on
/// EITHER side of the splice point is pushed verbatim, by array position
/// alone, with the fresh element's own bytes carrying no source span at
/// all (`ordinal: None`) — so a GENUINE clean splice always satisfies this
/// congruence, and the same-tag-sibling-shifted negative case
/// (`crates/xenon-model/tests/loss.rs`'s own
/// `detects_an_unclaimed_shifted_sibling_edit_alongside_a_middle_paragraph_insert_as_unexplained`)
/// proves a genuine SECOND, unclaimed edit landing on a shifted survivor
/// breaks this congruence rather than being silently absorbed by it.
fn locate_spliced_child_by_position(
    before: &RawTree,
    before_container: usize,
    after: &RawTree,
    after_container: usize,
    after_container_path: &str,
    index: usize,
    tag_matches: fn(&[u8]) -> bool,
) -> Option<(usize, String)> {
    let before_children: Vec<usize> = element_children(before, before_container).to_vec();
    let a_pairs = child_paths(after, after_container, after_container_path);
    if a_pairs.len() != before_children.len() + 1 {
        return None;
    }
    let (new_node, new_path) = a_pairs
        .iter()
        .filter(|(n, _)| tag_name(after, *n).is_some_and(tag_matches))
        .nth(index)?
        .clone();
    let new_pos = a_pairs.iter().position(|(n, _)| *n == new_node)?;

    let mut before_iter = before_children.iter();
    for (i, (a_node, _)) in a_pairs.iter().enumerate() {
        if i == new_pos {
            continue;
        }
        let Some(&b_node) = before_iter.next() else {
            return None;
        };
        if !eq_bytes(
            element_outer_content(before, b_node),
            element_outer_content(after, *a_node),
        ) {
            return None;
        }
    }
    if before_iter.next().is_some() {
        return None;
    }
    Some((new_node, new_path))
}

/// [`EditOpKind::RunSplit`]'s own precheck: is `half` (in `after`) the run
/// `original` (in `before`) in everything but its text? Both must be
/// `a:r`, with equal attributes, the same children in the same order, and
/// every child except `a:t` byte-for-byte equal.
fn run_is_half_of(before: &RawTree, original: usize, after: &RawTree, half: usize) -> bool {
    let is_r = |tree: &RawTree, n: usize| tag_name(tree, n) == Some(b"a:r".as_slice());
    if !is_r(before, original) || !is_r(after, half) {
        return false;
    }
    if element_attrs(before, original) != element_attrs(after, half) {
        return false;
    }
    let b_kids = element_children(before, original);
    let a_kids = element_children(after, half);
    b_kids.len() == a_kids.len()
        && b_kids.iter().zip(a_kids).all(|(&b, &a)| {
            let (b_tag, a_tag) = (tag_name(before, b), tag_name(after, a));
            b_tag == a_tag
                && (b_tag == Some(b"a:t".as_slice())
                    || eq_bytes(
                        element_outer_content(before, b),
                        element_outer_content(after, a),
                    ))
        })
}

// ------------------------------------------------------------- op contracts

/// Per-op delta contracts, table-driven via an exhaustive `match` over
/// [`EditOpKind`] (see that enum's own doc comment for the "adding a
/// variant without a contract fails the build" property this gives). Each
/// arm checks the delta's own `path` against `target_path`-relative
/// locations this op's own real writer behavior can produce (see each
/// [`EditOpKind`] variant's own doc comment for the citation) — path
/// anchoring is what lets this module tell "the target's own color
/// changed" apart from "some UNRELATED element happens to have the same
/// tag/attribute shape", the property the adversarial test in
/// `crates/xenon-model/tests/loss.rs` exists to prove.
// Every element this function's own REPLACE/INSERT-op formulas name below is
// the ONLY occurrence of its own tag among its immediate parent's children
// under this engine's current op surface (one a:rPr per a:r, one fill-choice
// child per a:rPr, one color-choice child per a:solidFill, one a:t per
// a:r, one p:spPr per p:sp, one a:xfrm per p:spPr, one a:off/a:ext per
// a:xfrm, one p:txBody per p:sp/p:cxnSp, one bullet-choice child per
// a:pPr) — so each always carries [`child_paths`]'s own `#0`
// same-tag-sibling suffix, which these formulas must reproduce exactly to
// compare equal against a real delta's own path (`child_paths` is the ONE
// path-naming scheme this module uses; see the module doc comment's "Path
// anchoring" section — a formula here that omitted `#0` would silently
// never match anything, which is exactly the bug a red-then-green pass
// against this module's own test suite caught before this comment was
// written). The three DELETE ops' own formulas (`RunDeleted`/
// `ParagraphDeleted`/`ShapeDeleted`) are a deliberate exception to the
// same-tag-sibling-uniqueness framing above: they match a REMOVED tag by
// NAME-membership in a closed set ([`is_run_like_tag`]/[`is_shape_node_tag`]),
// not a `#0`-suffixed exact path, because [`removed_kind`] never encodes
// which SPECIFIC same-tag sibling was removed in the delta itself — see
// each of those three variants' own doc comment for the positional
// soundness boundary this implies.
fn contract_covers(op: EditOpKind, target_path: &str, delta: &Delta) -> bool {
    let r_pr = format!("{target_path}/a:rPr#0");
    let solid_fill = format!("{r_pr}/a:solidFill#0");
    let srgb_clr = format!("{solid_fill}/a:srgbClr#0");
    let sp_pr = format!("{target_path}/p:spPr#0");
    // A graphic frame's transform is its own `p:xfrm`, not one inside a
    // `p:spPr`; everything below it is spelled the same.
    let is_frame = target_path
        .rsplit('/')
        .next()
        .is_some_and(|leaf| leaf.starts_with("p:graphicFrame#"));
    let xfrm = if is_frame {
        format!("{target_path}/p:xfrm#0")
    } else {
        format!("{sp_pr}/a:xfrm#0")
    };
    let off = format!("{xfrm}/a:off#0");
    let ext = format!("{xfrm}/a:ext#0");
    let t = format!("{target_path}/a:t#0");
    // p:spPr's own fill / line / effect slots (ECMA CT_ShapeProperties'
    // fixed sequence `xfrm?, geometry?, EG_FillProperties?, ln?,
    // EG_EffectProperties?, ...` -- crate::edit::set_shape_fill_and_reserialize's
    // own doc comment cites the schema directly). Every one of these is
    // likewise the ONLY occurrence of its own tag among its parent's
    // children under this op surface, hence the uniform `#0` suffix the
    // comment above this function explains.
    let fill_solid = format!("{sp_pr}/a:solidFill#0");
    let fill_srgb = format!("{fill_solid}/a:srgbClr#0");
    let ln = format!("{sp_pr}/a:ln#0");
    let ln_solid = format!("{ln}/a:solidFill#0");
    let ln_srgb = format!("{ln_solid}/a:srgbClr#0");
    let effect_lst = format!("{sp_pr}/a:effectLst#0");
    let outer_shdw = format!("{effect_lst}/a:outerShdw#0");
    let shdw_srgb = format!("{outer_shdw}/a:srgbClr#0");
    let shdw_alpha = format!("{shdw_srgb}/a:alpha#0");
    // Paragraph-level: anchored at EditTarget::Paragraph's own a:p path.
    let p_pr = format!("{target_path}/a:pPr#0");
    let hl = format!("{r_pr}/a:highlight#0");
    let hl_srgb = format!("{hl}/a:srgbClr#0");
    let latin = format!("{r_pr}/a:latin#0");
    // a:pPr's own bullet-choice-group slot (EG_TextBullet) --
    // EditOpKind::ParagraphBulletSet's own three reachable tags.
    let bu_char = format!("{p_pr}/a:buChar#0");
    let bu_auto_num = format!("{p_pr}/a:buAutoNum#0");
    // ParagraphDeleted: anchored at EditTarget::Shape's own p:sp/p:cxnSp
    // path; the removed a:p's own PARENT is that shape's p:txBody, one
    // fixed segment further in (EditOpKind::ParagraphDeleted's own doc
    // comment explains why `#0` is always correct here).
    let tx_body = format!("{target_path}/p:txBody#0");
    let body_pr = format!("{tx_body}/a:bodyPr#0");

    let attr_touch = |name: &str| {
        matches!(
            &delta.kind,
            DeltaKind::AttributeAdded { attr, .. }
            | DeltaKind::AttributeRemoved { attr, .. }
            | DeltaKind::AttributeChanged { attr, .. }
                if attr == name
        )
    };
    let inserted_tag =
        |expect: &str| matches!(&delta.kind, DeltaKind::ElementInserted { tag } if tag == expect);
    let removed_tag =
        |expect: &str| matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if tag == expect);
    let removed_color_choice =
        || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_color_choice_tag(tag));
    // Only the two fill choices the fill/line primitives actually accept as
    // a pre-existing value can ever be the REMOVED side of a replace -- see
    // is_replaceable_fill_choice_tag's own doc comment.
    let removed_replaceable_fill = || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_replaceable_fill_choice_tag(tag));
    // Shape fills only -- see is_replaceable_shape_fill_tag's own doc
    // comment for why the background and line ops must NOT use this one.
    let removed_replaceable_shape_fill = || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_replaceable_shape_fill_tag(tag));
    // ParagraphBulletSet's own case (c) (a kind-change replace, e.g.
    // a:buChar -> a:buNone) -- see is_bullet_choice_tag's own doc comment
    // for why a:buBlip can never legitimately appear here.
    let removed_bullet_choice =
        || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_bullet_choice_tag(tag));
    // RunDeleted's own single-row contract -- see is_run_like_tag's own doc
    // comment for the three tags this recognizes.
    let removed_run_like =
        || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_run_like_tag(tag));
    // ShapeDeleted's own single-row contract -- see is_shape_node_tag's own
    // doc comment for the five tags this recognizes.
    let removed_shape_node =
        || matches!(&delta.kind, DeltaKind::ElementRemoved { tag } if is_shape_node_tag(tag));
    // Shared across BOTH a:ln ops, exactly as `fresh_xfrm` is shared across
    // the five transform ops: one call inserting a brand-new a:ln bundles
    // whichever of `rgb_hex`/`width_emu` it touched into that one element
    // (crate::emit::emit_fresh_ln). Per-attribute/-child decomposition
    // (emit_inserted_subtree) is what keeps this shared clause from letting
    // either op explain the OTHER one's contribution.
    let fresh_ln = delta.path == sp_pr && inserted_tag("a:ln");
    // Shared across every shape-transform op: a freshly-created a:xfrm
    // bundles whatever subset of off/ext/rot/flipH/flipV this call touched
    // into ONE new element (crate::emit::emit_xfrm's own fresh-insert
    // branch) — see EditOpKind::ShapeOffsetSet's own doc comment.
    let fresh_xfrm = delta.path == sp_pr && inserted_tag("a:xfrm");
    // Both transparency ops: `solid` is the a:solidFill path, and the
    // colour inside it may be any colour choice -- one segment further in.
    let alpha_covers = |solid: &str| {
        let Some(rest) = delta.path.strip_prefix(&format!("{solid}/")) else {
            return false;
        };
        let mut segments = rest.split('/');
        let color_tag = segments
            .next()
            .and_then(|s| s.split('#').next())
            .unwrap_or("");
        if !is_color_choice_tag(color_tag) {
            return false;
        }
        match segments.next() {
            None => {
                inserted_tag("a:alpha")
                    || removed_tag("a:alpha")
                    || removed_tag("a:alphaMod")
                    || removed_tag("a:alphaOff")
            }
            Some("a:alpha#0") => segments.next().is_none() && attr_touch("val"),
            Some(_) => false,
        }
    };

    match op {
        EditOpKind::RunColorSet => {
            (delta.path == r_pr && inserted_tag("a:solidFill"))
                || (delta.path == srgb_clr && attr_touch("val"))
                || (delta.path == solid_fill
                    && (inserted_tag("a:srgbClr") || removed_color_choice()))
        }
        EditOpKind::RunBoldSet => delta.path == r_pr && attr_touch("b"),
        EditOpKind::RunItalicSet => delta.path == r_pr && attr_touch("i"),
        EditOpKind::RunUnderlineSet => delta.path == r_pr && attr_touch("u"),
        EditOpKind::RunSizeSet => delta.path == r_pr && attr_touch("sz"),
        EditOpKind::RunStrikeSet => delta.path == r_pr && attr_touch("strike"),
        EditOpKind::RunCapsSet => delta.path == r_pr && attr_touch("cap"),
        EditOpKind::RunTrackingSet => delta.path == r_pr && attr_touch("spc"),
        EditOpKind::RunBaselineSet => delta.path == r_pr && attr_touch("baseline"),
        EditOpKind::RunHighlightSet => {
            (delta.path == r_pr && (inserted_tag("a:highlight") || removed_tag("a:highlight")))
                || (delta.path == hl && (inserted_tag("a:srgbClr") || removed_color_choice()))
                || (delta.path == hl_srgb && attr_touch("val"))
        }
        EditOpKind::RunFontSet => {
            (delta.path == r_pr && inserted_tag("a:latin"))
                || (delta.path == latin && attr_touch("typeface"))
        }
        EditOpKind::RunTextSet => {
            (delta.path == target_path && inserted_tag("a:t"))
                || (delta.path == t && matches!(&delta.kind, DeltaKind::TextChanged { .. }))
        }
        EditOpKind::ShapeOffsetSet => {
            fresh_xfrm
                || (delta.path == xfrm && inserted_tag("a:off"))
                || (delta.path == off && (attr_touch("x") || attr_touch("y")))
        }
        EditOpKind::ShapeExtentSet => {
            fresh_xfrm
                || (delta.path == xfrm && inserted_tag("a:ext"))
                || (delta.path == ext && (attr_touch("cx") || attr_touch("cy")))
        }
        EditOpKind::ShapeRotationSet => fresh_xfrm || (delta.path == xfrm && attr_touch("rot")),
        EditOpKind::ShapeFlipHSet => fresh_xfrm || (delta.path == xfrm && attr_touch("flipH")),
        EditOpKind::ShapeFlipVSet => fresh_xfrm || (delta.path == xfrm && attr_touch("flipV")),
        EditOpKind::ShapeFillSet => {
            (delta.path == sp_pr
                && (inserted_tag("a:solidFill")
                    || inserted_tag("a:noFill")
                    || removed_replaceable_shape_fill()))
                || (delta.path == fill_solid
                    && (inserted_tag("a:srgbClr") || removed_color_choice()))
                || (delta.path == fill_srgb && attr_touch("val"))
        }
        EditOpKind::ShapeLineColorSet => {
            fresh_ln
                || (delta.path == ln && (inserted_tag("a:solidFill") || removed_replaceable_fill()))
                || (delta.path == ln_solid && (inserted_tag("a:srgbClr") || removed_color_choice()))
                || (delta.path == ln_srgb && attr_touch("val"))
        }
        EditOpKind::ShapeLineWidthSet => fresh_ln || (delta.path == ln && attr_touch("w")),
        EditOpKind::ShapeAdjustSet => {
            let prst_geom = format!("{sp_pr}/a:prstGeom#0");
            let av_lst = format!("{prst_geom}/a:avLst#0");
            (delta.path == prst_geom && (inserted_tag("a:avLst") || removed_tag("a:avLst")))
                || (delta.path == av_lst && (inserted_tag("a:gd") || removed_tag("a:gd")))
                || delta.path.starts_with(&format!("{av_lst}/a:gd"))
        }
        EditOpKind::ShapeSoftEdgeSet => {
            let soft_edge = format!("{effect_lst}/a:softEdge#0");
            (delta.path == sp_pr && (inserted_tag("a:effectLst") || removed_tag("a:effectLst")))
                || (delta.path == effect_lst
                    && (inserted_tag("a:softEdge") || removed_tag("a:softEdge")))
                || (delta.path == soft_edge && attr_touch("rad"))
        }
        EditOpKind::PictureCropSet => {
            let blip_fill = format!("{target_path}/p:blipFill#0");
            let src_rect = format!("{blip_fill}/a:srcRect#0");
            (delta.path == blip_fill && (inserted_tag("a:srcRect") || removed_tag("a:srcRect")))
                || (delta.path == src_rect
                    && (attr_touch("l") || attr_touch("t") || attr_touch("r") || attr_touch("b")))
        }
        EditOpKind::ShapeIdentitySet => {
            is_own_cnvpr(target_path, &delta.path)
                && (attr_touch("name") || attr_touch("descr") || attr_touch("title"))
        }
        EditOpKind::ShapeGeometrySet => {
            let prst_geom = format!("{sp_pr}/a:prstGeom#0");
            (delta.path == sp_pr
                && (inserted_tag("a:prstGeom")
                    || removed_tag("a:prstGeom")
                    || removed_tag("a:custGeom")))
                || delta.path == prst_geom
                || delta.path.starts_with(&format!("{prst_geom}/"))
        }
        EditOpKind::ShapeLineStyleSet => {
            let style_tags = [
                "a:prstDash",
                "a:custDash",
                "a:round",
                "a:bevel",
                "a:miter",
                "a:headEnd",
                "a:tailEnd",
            ];
            let under_style = style_tags
                .iter()
                .any(|tag| delta.path.starts_with(&format!("{ln}/{tag}#0")));
            fresh_ln
                || (delta.path == ln && attr_touch("cap"))
                || (delta.path == ln
                    && style_tags
                        .iter()
                        .any(|tag| inserted_tag(tag) || removed_tag(tag)))
                || under_style
        }
        EditOpKind::ShapeShadowSet => {
            (delta.path == sp_pr && (inserted_tag("a:effectLst") || removed_tag("a:effectLst")))
                || (delta.path == effect_lst
                    && (inserted_tag("a:outerShdw") || removed_tag("a:outerShdw")))
                || (delta.path == outer_shdw
                    && (attr_touch("blurRad")
                        || attr_touch("dist")
                        || attr_touch("dir")
                        || inserted_tag("a:srgbClr")
                        || removed_color_choice()))
                || (delta.path == shdw_srgb && (attr_touch("val") || inserted_tag("a:alpha")))
                || (delta.path == shdw_alpha && attr_touch("val"))
        }
        EditOpKind::ParagraphAlignSet => {
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr && attr_touch("algn"))
        }
        EditOpKind::ParagraphLevelSet => {
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr && attr_touch("lvl"))
        }
        EditOpKind::ParagraphIndentSet => {
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr && (attr_touch("marL") || attr_touch("indent")))
        }
        EditOpKind::ParagraphDirectionSet => {
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr && attr_touch("rtl"))
        }
        EditOpKind::ShapeGradientSet => {
            let grad_fill = format!("{sp_pr}/a:gradFill#0");
            (delta.path == sp_pr
                && (inserted_tag("a:gradFill") || removed_replaceable_shape_fill()))
                || delta.path == grad_fill
                || delta.path.starts_with(&format!("{grad_fill}/"))
        }
        EditOpKind::ShapePictureSet => {
            let blip_fill = format!("{sp_pr}/a:blipFill#0");
            (delta.path == sp_pr
                && (inserted_tag("a:blipFill") || removed_replaceable_shape_fill()))
                || delta.path == blip_fill
                || delta.path.starts_with(&format!("{blip_fill}/"))
        }
        EditOpKind::ParagraphSpacingSet => {
            let spacing_tags = ["a:lnSpc", "a:spcBef", "a:spcAft"];
            let under_spacing = spacing_tags
                .iter()
                .any(|tag| delta.path.starts_with(&format!("{p_pr}/{tag}#0")));
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr
                    && spacing_tags
                        .iter()
                        .any(|tag| inserted_tag(tag) || removed_tag(tag)))
                || under_spacing
        }
        EditOpKind::ParagraphBulletStyleSet => {
            // `a:buSzPct` and `a:buSzPts` are one ECMA slot under two
            // tags, so both are listed: changing the unit removes one
            // and inserts the other.
            let bullet_style_tags = ["a:buSzPct", "a:buSzPts", "a:buClr", "a:buFont"];
            let under_bullet_style = bullet_style_tags
                .iter()
                .any(|tag| delta.path.starts_with(&format!("{p_pr}/{tag}#0")));
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr
                    && bullet_style_tags
                        .iter()
                        .any(|tag| inserted_tag(tag) || removed_tag(tag)))
                || under_bullet_style
        }
        EditOpKind::BodyPropsSet => {
            // Every attribute `BodyPropsEdit` can write, plus the autofit
            // CHILD -- one of three tags, replacing whichever of the
            // three was there.
            let autofit_tags = ["a:noAutofit", "a:spAutoFit", "a:normAutofit"];
            (delta.path == body_pr
                && (attr_touch("anchor")
                    || attr_touch("wrap")
                    || attr_touch("vert")
                    || attr_touch("lIns")
                    || attr_touch("tIns")
                    || attr_touch("rIns")
                    || attr_touch("bIns")
                    || attr_touch("numCol")
                    || attr_touch("spcCol")
                    || attr_touch("anchorCtr")))
                || (delta.path == body_pr
                    && autofit_tags
                        .iter()
                        .any(|tag| inserted_tag(tag) || removed_tag(tag)))
        }
        EditOpKind::ParagraphBulletSet => {
            (delta.path == target_path && inserted_tag("a:pPr"))
                || (delta.path == p_pr
                    && (inserted_tag("a:buNone")
                        || inserted_tag("a:buChar")
                        || inserted_tag("a:buAutoNum")
                        || removed_bullet_choice()))
                || (delta.path == bu_char && attr_touch("char"))
                || (delta.path == bu_auto_num && attr_touch("type"))
        }
        EditOpKind::RunDeleted => delta.path == target_path && removed_run_like(),
        EditOpKind::ParagraphDeleted => delta.path == tx_body && removed_tag("a:p"),
        EditOpKind::ShapeDeleted => delta.path == parent_path(target_path) && removed_shape_node(),
        EditOpKind::ParagraphInserted { at_index } => {
            // Anchored at EditTarget::Shape's own path -- tx_body is the
            // fresh a:p's own PARENT (ParagraphDeleted's own anchor,
            // reused verbatim), new_p/new_r/new_t are the fresh a:p's own
            // #{at_index}-pinned path and its two fresh descendants' own
            // paths (EditOpKind::ParagraphInserted's own doc comment).
            let new_p = format!("{tx_body}/a:p#{at_index}");
            let new_r = format!("{new_p}/a:r#0");
            let new_t = format!("{new_r}/a:t#0");
            (delta.path == tx_body && inserted_tag("a:p"))
                || (delta.path == new_p && inserted_tag("a:r"))
                // `a:rPr` joins `a:t` here because every run this crate
                // synthesizes now carries an empty one -- see
                // `emit::synthesize_new_run_xml`'s own doc comment for why.
                // Without this clause the detector reports a legitimately
                // inserted `a:rPr` as UNEXPLAINED, which is an E_SERIALIZE
                // for any document that gained text.
                || (delta.path == new_r && (inserted_tag("a:rPr") || inserted_tag("a:t")))
                || (delta.path == new_t && matches!(&delta.kind, DeltaKind::TextChanged { .. }))
        }
        EditOpKind::RunInserted { at_run_index } => {
            // Anchored at EditTarget::Paragraph's own path (the fresh
            // a:r's own PARENT, RunDeleted's own anchor one level up,
            // reused verbatim); new_r/new_t are the fresh a:r's own
            // #{at_run_index}-pinned path and its own a:t descendant's own
            // path (EditOpKind::RunInserted's own doc comment).
            let new_r = format!("{target_path}/a:r#{at_run_index}");
            let new_t = format!("{new_r}/a:t#0");
            (delta.path == target_path && inserted_tag("a:r"))
                // `a:rPr` joins `a:t` here because every run this crate
                // synthesizes now carries an empty one -- see
                // `emit::synthesize_new_run_xml`'s own doc comment for why.
                // Without this clause the detector reports a legitimately
                // inserted `a:rPr` as UNEXPLAINED, which is an E_SERIALIZE
                // for any document that gained text.
                || (delta.path == new_r && (inserted_tag("a:rPr") || inserted_tag("a:t")))
                || (delta.path == new_t && matches!(&delta.kind, DeltaKind::TextChanged { .. }))
        }
        EditOpKind::SlideShowSet => delta.path == parent_path(target_path) && attr_touch("show"),
        EditOpKind::SlideNameSet => delta.path == target_path && attr_touch("name"),
        EditOpKind::ShapeHiddenSet => {
            is_own_cnvpr(target_path, &delta.path) && attr_touch("hidden")
        }
        EditOpKind::ShapeFillAlphaSet => alpha_covers(&fill_solid),
        EditOpKind::ShapeLineAlphaSet => alpha_covers(&ln_solid),
        EditOpKind::SlideNotesSet => {
            let sp_tree = format!("{target_path}/p:spTree#0");
            let in_shape = delta.path.strip_prefix(&format!("{sp_tree}/p:sp#"));
            (delta.path == sp_tree && inserted_tag("p:sp"))
                || in_shape.is_some_and(|rest| {
                    rest.contains("/p:txBody#0")
                        || (!rest.contains('/') && inserted_tag("p:txBody"))
                })
        }
        EditOpKind::SlideTransitionSet => {
            let root = parent_path(target_path);
            let transition = format!("{root}/p:transition#0");
            (delta.path == root
                && (inserted_tag("p:transition")
                    || removed_tag("p:transition")
                    || removed_tag("mc:AlternateContent")))
                || delta.path == transition
                || delta.path.starts_with(&format!("{transition}/"))
        }
        EditOpKind::SlideBackgroundSet => {
            // Anchored at EditTarget::Part's own p:cSld path. bg/bg_pr/
            // bg_solid/bg_srgb mirror ShapeFillSet's own sp_pr/fill_solid/
            // fill_srgb ladder two tree levels up (EditOpKind::
            // SlideBackgroundSet's own doc comment).
            let bg = format!("{target_path}/p:bg#0");
            let bg_pr = format!("{bg}/p:bgPr#0");
            let bg_solid = format!("{bg_pr}/a:solidFill#0");
            let bg_srgb = format!("{bg_solid}/a:srgbClr#0");
            (delta.path == target_path && inserted_tag("p:bg"))
                || (delta.path == bg && (inserted_tag("p:bgPr") || removed_tag("p:bgRef")))
                || (delta.path == bg_pr
                    && (inserted_tag("a:solidFill")
                        || inserted_tag("a:noFill")
                        || removed_replaceable_fill()))
                || (delta.path == bg_solid && (inserted_tag("a:srgbClr") || removed_color_choice()))
                || (delta.path == bg_srgb && attr_touch("val"))
        }
        EditOpKind::ShapeInserted { at_sp_index } => {
            // Anchored at EditTarget::Part's own p:cSld path -- sp_tree is
            // p:cSld's OTHER required-cardinality-one child (EditOpKind::
            // ShapeInserted's own doc comment); new_sp is the fresh p:sp's
            // own #{at_sp_index}-pinned path (a PER-TAG p:sp count, immune
            // to interspersed non-p:sp shape-node siblings).
            let sp_tree = format!("{target_path}/p:spTree#0");
            let new_sp = format!("{sp_tree}/p:sp#{at_sp_index}");
            let nv_sp_pr = format!("{new_sp}/p:nvSpPr#0");
            let sh_sp_pr = format!("{new_sp}/p:spPr#0");
            let sh_tx_body = format!("{new_sp}/p:txBody#0");
            let cnv_pr = format!("{nv_sp_pr}/p:cNvPr#0");
            let cnv_sp_pr = format!("{nv_sp_pr}/p:cNvSpPr#0");
            let sh_xfrm = format!("{sh_sp_pr}/a:xfrm#0");
            let sh_off = format!("{sh_xfrm}/a:off#0");
            let sh_ext = format!("{sh_xfrm}/a:ext#0");
            let prst_geom = format!("{sh_sp_pr}/a:prstGeom#0");
            let sh_p = format!("{sh_tx_body}/a:p#0");
            let sh_r = format!("{sh_p}/a:r#0");
            let sh_t = format!("{sh_r}/a:t#0");
            (delta.path == sp_tree && inserted_tag("p:sp"))
                || (delta.path == new_sp
                    && (inserted_tag("p:nvSpPr")
                        || inserted_tag("p:spPr")
                        || inserted_tag("p:txBody")))
                || (delta.path == nv_sp_pr
                    && (inserted_tag("p:cNvPr")
                        || inserted_tag("p:cNvSpPr")
                        || inserted_tag("p:nvPr")))
                || (delta.path == cnv_pr && (attr_touch("id") || attr_touch("name")))
                || (delta.path == cnv_sp_pr && attr_touch("txBox"))
                || (delta.path == sh_sp_pr
                    && (inserted_tag("a:xfrm") || inserted_tag("a:prstGeom")))
                || (delta.path == sh_xfrm && (inserted_tag("a:off") || inserted_tag("a:ext")))
                || (delta.path == sh_off && (attr_touch("x") || attr_touch("y")))
                || (delta.path == sh_ext && (attr_touch("cx") || attr_touch("cy")))
                || (delta.path == prst_geom && (attr_touch("prst") || inserted_tag("a:avLst")))
                || (delta.path == sh_tx_body && (inserted_tag("a:bodyPr") || inserted_tag("a:p")))
                || (delta.path == sh_p && inserted_tag("a:r"))
                // `a:rPr` joins `a:t` here because every run this crate
                // synthesizes now carries an empty one -- see
                // `emit::synthesize_new_run_xml`'s own doc comment for why.
                // Without this clause the detector reports a legitimately
                // inserted `a:rPr` as UNEXPLAINED, which is an E_SERIALIZE
                // for any document that gained text.
                || (delta.path == sh_r && (inserted_tag("a:rPr") || inserted_tag("a:t")))
                || (delta.path == sh_t && matches!(&delta.kind, DeltaKind::TextChanged { .. }))
        }
        EditOpKind::ConnectorInserted { at_cxn_index } => {
            // The connector twin of ShapeInserted's own ladder, element for
            // element against synthesize_new_connector_xml's output.
            let sp_tree = format!("{target_path}/p:spTree#0");
            let new_cxn = format!("{sp_tree}/p:cxnSp#{at_cxn_index}");
            let nv = format!("{new_cxn}/p:nvCxnSpPr#0");
            let cxn_sp_pr = format!("{new_cxn}/p:spPr#0");
            let cnv_pr = format!("{nv}/p:cNvPr#0");
            let cxn_xfrm = format!("{cxn_sp_pr}/a:xfrm#0");
            let cxn_off = format!("{cxn_xfrm}/a:off#0");
            let cxn_ext = format!("{cxn_xfrm}/a:ext#0");
            let prst_geom = format!("{cxn_sp_pr}/a:prstGeom#0");
            let ln = format!("{cxn_sp_pr}/a:ln#0");
            let ln_fill = format!("{ln}/a:solidFill#0");
            let ln_clr = format!("{ln_fill}/a:srgbClr#0");
            (delta.path == sp_tree && inserted_tag("p:cxnSp"))
                || (delta.path == new_cxn
                    && (inserted_tag("p:nvCxnSpPr") || inserted_tag("p:spPr")))
                || (delta.path == nv
                    && (inserted_tag("p:cNvPr")
                        || inserted_tag("p:cNvCxnSpPr")
                        || inserted_tag("p:nvPr")))
                || (delta.path == cnv_pr && (attr_touch("id") || attr_touch("name")))
                || (delta.path == cxn_sp_pr
                    && (inserted_tag("a:xfrm")
                        || inserted_tag("a:prstGeom")
                        || inserted_tag("a:ln")))
                || (delta.path == cxn_xfrm && (inserted_tag("a:off") || inserted_tag("a:ext")))
                || (delta.path == cxn_off && (attr_touch("x") || attr_touch("y")))
                || (delta.path == cxn_ext && (attr_touch("cx") || attr_touch("cy")))
                || (delta.path == prst_geom && (attr_touch("prst") || inserted_tag("a:avLst")))
                || (delta.path == ln && (attr_touch("w") || inserted_tag("a:solidFill")))
                || (delta.path == ln_fill && inserted_tag("a:srgbClr"))
                || (delta.path == ln_clr && attr_touch("val"))
        }
        EditOpKind::PictureInserted { at_pic_index } => {
            let sp_tree = format!("{target_path}/p:spTree#0");
            let new_pic = format!("{sp_tree}/p:pic#{at_pic_index}");
            (delta.path == sp_tree && inserted_tag("p:pic"))
                || delta.path == new_pic
                || delta.path.starts_with(&format!("{new_pic}/"))
        }
        EditOpKind::ShapeCopiedIn {
            connector,
            at_index,
        } => {
            // The node, and everything under it: the copy is another
            // shape's markup, so there is no fixed ladder to walk -- but
            // nothing outside the new node is explained by this op.
            let tag = if connector { "p:cxnSp" } else { "p:sp" };
            let sp_tree = format!("{target_path}/p:spTree#0");
            let new_node = format!("{sp_tree}/{tag}#{at_index}");
            (delta.path == sp_tree && inserted_tag(tag))
                || delta.path == new_node
                || delta.path.starts_with(&format!("{new_node}/"))
        }
        EditOpKind::TitlePlaceholderInserted { at_sp_index } => {
            // Anchored at EditTarget::Part's own p:cSld path, the same
            // sp_tree/new_sp scheme EditOpKind::ShapeInserted's own arm
            // uses (EditOpKind::TitlePlaceholderInserted's own doc
            // comment) -- the fresh subtree's own SHAPE differs
            // (synthesize_new_title_placeholder_xml, not
            // synthesize_new_shape_xml).
            let sp_tree = format!("{target_path}/p:spTree#0");
            let new_sp = format!("{sp_tree}/p:sp#{at_sp_index}");
            let nv_sp_pr = format!("{new_sp}/p:nvSpPr#0");
            let ttl_tx_body = format!("{new_sp}/p:txBody#0");
            let cnv_pr = format!("{nv_sp_pr}/p:cNvPr#0");
            let cnv_sp_pr = format!("{nv_sp_pr}/p:cNvSpPr#0");
            let nv_pr = format!("{nv_sp_pr}/p:nvPr#0");
            let sp_locks = format!("{cnv_sp_pr}/a:spLocks#0");
            let ph = format!("{nv_pr}/p:ph#0");
            let ttl_p = format!("{ttl_tx_body}/a:p#0");
            let ttl_r = format!("{ttl_p}/a:r#0");
            let ttl_t = format!("{ttl_r}/a:t#0");
            (delta.path == sp_tree && inserted_tag("p:sp"))
                || (delta.path == new_sp
                    && (inserted_tag("p:nvSpPr")
                        || inserted_tag("p:spPr")
                        || inserted_tag("p:txBody")))
                || (delta.path == nv_sp_pr
                    && (inserted_tag("p:cNvPr")
                        || inserted_tag("p:cNvSpPr")
                        || inserted_tag("p:nvPr")))
                || (delta.path == cnv_pr && (attr_touch("id") || attr_touch("name")))
                || (delta.path == cnv_sp_pr && inserted_tag("a:spLocks"))
                || (delta.path == sp_locks && attr_touch("noGrp"))
                || (delta.path == nv_pr && inserted_tag("p:ph"))
                || (delta.path == ph && attr_touch("type"))
                || (delta.path == ttl_tx_body && (inserted_tag("a:bodyPr") || inserted_tag("a:p")))
                || (delta.path == ttl_p && inserted_tag("a:r"))
                // `a:rPr` joins `a:t` here because every run this crate
                // synthesizes now carries an empty one -- see
                // `emit::synthesize_new_run_xml`'s own doc comment for why.
                // Without this clause the detector reports a legitimately
                // inserted `a:rPr` as UNEXPLAINED, which is an E_SERIALIZE
                // for any document that gained text.
                || (delta.path == ttl_r && (inserted_tag("a:rPr") || inserted_tag("a:t")))
                || (delta.path == ttl_t && matches!(&delta.kind, DeltaKind::TextChanged { .. }))
        }
        // EditOpKind::ShapesReordered's own contract is established
        // entirely by detect_losses's own pre-check (multiset equality of
        // the affected container's own direct children, checked BEFORE any
        // Delta row for that container is ever produced) -- never by a
        // per-delta pattern match here. Always false: the multiset-equal
        // case already leaves nothing under this op's own container for
        // this arm to see, and the multiset-UNEQUAL case (the negative
        // test's own hand-corrupted byte) must NOT be explained away by
        // broadly accepting "anything under this container" -- see this
        // variant's own doc comment for the full reasoning.
        EditOpKind::ShapesReordered { .. } => false,
        // EditOpKind::ShapesGrouped's own contract is likewise established
        // entirely by detect_losses's own pre-check (the two-level, "unwrap
        // the new group" multiset equality, checked BEFORE any Delta row
        // for p:spTree is ever produced) -- never by a per-delta pattern
        // match here. Always false, for the same reason
        // EditOpKind::ShapesReordered's own arm is: the sound case already
        // leaves nothing under p:spTree for this arm to see (the new
        // group's own freshly-synthesized wrapper content included -- it
        // is accepted by never being compared at all, not by a clause
        // here), and the unsound case must NOT be explained away by
        // broadly accepting "anything under p:spTree" -- see this
        // variant's own doc comment for the full reasoning.
        EditOpKind::ShapesGrouped { .. } => false,
        // EditOpKind::ShapesUngrouped's own contract is likewise
        // established entirely by detect_losses's own precheck (positional
        // splice-congruence, checked BEFORE any Delta row for p:spTree is
        // ever produced -- a genuinely different soundness argument from
        // ShapesReordered's/ShapesGrouped's own byte-span multiset, see
        // that variant's own doc comment) -- never by a per-delta pattern
        // match here. Always false, for the identical reason
        // EditOpKind::ShapesGrouped's own arm is: the sound case already
        // leaves nothing under p:spTree for this arm to see (every
        // per-child delta this op DOES produce is pre-explained directly by
        // detect_losses's own precheck, via ungroup_child_delta_conforms,
        // never routed through this function at all), and the unsound case
        // must NOT be explained away by broadly accepting "anything under
        // p:spTree" here either.
        EditOpKind::ShapesUngrouped { .. } => false,
        // EditOpKind::ShapeDuplicated's own contract is likewise
        // established entirely by detect_losses's own precheck (the clone
        // paired directly against the original by identity, plus a
        // byte-for-byte reconstruction check on the container's own
        // children with the clone removed -- see that variant's own doc
        // comment for the full two-part argument) -- never by a per-delta
        // pattern match here. Always false, for the identical reason every
        // other precheck-only variant's own arm is: the sound case already
        // leaves nothing under the container for this arm to see (the
        // clone's own single p:cNvPr@id delta is pre-explained directly by
        // detect_losses's own precheck, never routed through this function
        // at all), and the unsound case must NOT be explained away by
        // broadly accepting "anything under this container" here either.
        EditOpKind::ShapeDuplicated { .. } => false,
        // Precheck-only, for the reason every precheck-only arm above is:
        // the sound case leaves nothing under the paragraph for this arm to
        // see, and the unsound case must not be waved through here.
        EditOpKind::RunSplit { .. } => false,
    }
}

/// The three `EG_TextBullet` tags [`crate::edit::set_paragraph_bullet_and_reserialize`]
/// can ever write ([`crate::emit::BulletWrite`]'s own three variants) --
/// deliberately narrower than ECMA's own four-member choice group, which
/// also admits `a:buBlip`. See [`EditOpKind::ParagraphBulletSet`]'s own doc
/// comment for why a pre-existing `a:buBlip` can never legitimately be the
/// tag this op's own delta removes.
fn is_bullet_choice_tag(tag: &str) -> bool {
    matches!(tag, "a:buNone" | "a:buChar" | "a:buAutoNum")
}

/// The three run-like tags a paragraph's own runs can carry
/// ([`find_run_in_shape`]'s own doc comment; ECMA `CT_TextParagraph`'s own
/// `(EG_TextRun)*` sequence, `EG_TextRun` = `a:r | a:br | a:fld`) -- used
/// solely by [`EditOpKind::RunDeleted`]'s own contract to recognize which
/// removed tag [`crate::edit::delete_run_and_reserialize`] can produce.
fn is_run_like_tag(tag: &str) -> bool {
    matches!(tag, "a:r" | "a:br" | "a:fld")
}

/// Every [`crate::tree::ShapeNode`] variant's own tag
/// (`p:sp`/`p:cxnSp`/`p:pic`/`p:grpSp`/`p:graphicFrame`) --
/// [`crate::edit::delete_shape_and_reserialize`]'s own "Scope, precisely"
/// section states every one of these is a valid deletion target, unlike
/// every MUTATE-in-place op in this module (`p:sp`/`p:cxnSp` only). Used
/// solely by [`EditOpKind::ShapeDeleted`]'s own contract.
fn is_shape_node_tag(tag: &str) -> bool {
    matches!(
        tag,
        "p:sp" | "p:cxnSp" | "p:pic" | "p:grpSp" | "p:graphicFrame"
    )
}

/// The substring of `path` before its own LAST `/`-separated segment --
/// [`EditOpKind::ShapeDeleted`]'s own one-segment "step up from
/// `target_path` to its PARENT" need, since [`EditTarget::Shape`] resolves
/// to the shape's own path, but a deletion's own delta is anchored at that
/// shape's PARENT ([`removed_kind`]'s own convention, matching every other
/// [`DeltaKind::ElementRemoved`]/[`DeltaKind::ElementInserted`] row in this
/// module). Every path this module ever builds is `/`-joined
/// ([`child_paths`]'s own scheme), so a bare `path` with no `/` at all (only
/// possible for [`root_path`] itself, never a resolved shape path -- a shape
/// is always at least one `p:sld#0/.../p:sp#k` deep) falls back to `""`
/// rather than panicking (REL-REQ-5), a case this function's own one real
/// caller never reaches in practice.
/// Whether `path` is the target node's own `p:cNvPr`: the first child
/// of whichever `p:nvXxPr` wrapper its kind has (`p:nvSpPr` for a shape,
/// `p:nvCxnSpPr` for a connector).
fn is_own_cnvpr(target_path: &str, path: &str) -> bool {
    let Some(rest) = path
        .strip_prefix(target_path)
        .and_then(|r| r.strip_prefix('/'))
    else {
        return false;
    };
    matches!(
        rest.split_once('/'),
        Some((wrapper, "p:cNvPr#0")) if wrapper.starts_with("p:nv") && wrapper.ends_with("Pr#0")
    )
}

fn parent_path(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// ECMA `CT_ColorChoice` group members (`a:solidFill`'s only legal
/// children) — used solely to recognize [`EditOpKind::RunColorSet`]'s own
/// "replaced a non-sRGB color" contract shape (an `ElementRemoved` of
/// whichever one of these was previously authored).
fn is_color_choice_tag(tag: &str) -> bool {
    matches!(
        tag,
        "a:srgbClr" | "a:schemeClr" | "a:sysClr" | "a:prstClr" | "a:scrgbClr" | "a:hslClr"
    )
}

/// The ONLY two `EG_FillProperties` members
/// [`crate::edit::set_shape_fill_and_reserialize`] /
/// [`crate::edit::set_shape_line_and_reserialize`] will accept as an
/// already-authored value and therefore replace — **deliberately narrower
/// than the ECMA group**, which also admits
/// `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill`.
///
/// Both primitives reject what they cannot read up front
/// (`EditError::UnsupportedExistingFill` /
/// `EditError::UnsupportedExistingLineFill`, each checked before
/// `emit_edited_part` is ever called — see the reject blocks in
/// `crate::edit`), so no run of either op can produce a delta that
/// REMOVES one of those. Listing them here anyway would hand a future
/// silently-overwriting regression a ready-made excuse: a fill vanishing
/// from a `p:spPr` would be reported `explained` instead of caught. That
/// is the whole reason this pair of ops is contractible at all — see
/// [`EditOpKind`]'s own doc comment.
///
/// **`a:gradFill` is deliberately absent HERE even though shape fills
/// can now replace one.** That exception belongs to the two shape-fill
/// ops alone, which gate it on a content-aware guard; it lives in
/// [`is_replaceable_shape_fill_tag`], and putting it in this shared list
/// instead would quietly disarm the background op's only protection.
/// `a:blipFill`/`a:pattFill`/`a:grpFill` are absent from both, because
/// no primitive can replace them at all.
fn is_replaceable_fill_choice_tag(tag: &str) -> bool {
    matches!(tag, "a:noFill" | "a:solidFill")
}

/// The same question for the two SHAPE-fill ops, which can replace one
/// more thing than the others can.
///
/// **Why this is a second predicate and not a widening of the first.**
/// The narrow list above is shared by `SlideBackgroundSet` and
/// `ShapeLineColorSet`, and those two have no content-aware guard in
/// front of them: `set_slide_background` will happily overwrite an
/// authored `a:gradFill` background, and this detector reporting that as
/// `unexplained` is the ONLY thing that catches it. Widening the shared
/// list silently removed that net — `loss.rs`'s own
/// `detects_an_unsupported_pre_existing_bg_fill_removal_as_unexplained`
/// caught the regression, which is exactly what it is for.
///
/// The two shape-fill ops are different: each checks
/// `crate::lift::fill_choice_is_replaceable` before emitting anything,
/// so a gradient they remove is by construction one whose every part
/// this crate can write. There, a removal IS explained.
fn is_replaceable_shape_fill_tag(tag: &str) -> bool {
    matches!(
        tag,
        "a:noFill" | "a:solidFill" | "a:gradFill" | "a:blipFill"
    )
}

// ---------------------------------------------------- target-path resolution

/// Recursive walk mirroring `crate::edit::find_shape_mut`'s own traversal
/// (`p:sp`/`p:cxnSp` at any depth inside zero or more `p:grpSp`), but over
/// a raw, not-yet-lifted [`RawTree`] — this module never lifts either
/// side (only [`RawTree::parse`]), keeping its own trust surface to
/// exactly the two things SPEC-03 IO-A4 names (the container reader and a
/// parse), never the model layer above it.
///
/// Returns `(node_index, path)` for the first `p:sp`/`p:cxnSp` whose own
/// `p:nvSpPr/p:cNvPr`/`p:nvCxnSpPr/p:cNvPr` `@id`, run through
/// [`ObjectId::derive_shape`] against `part_name`, equals `shape_id`.
///
/// **Stated limitation**: does not replicate `lift.rs`'s own `:dup`
/// suffixing for duplicate `cNvPr` ids (SPEC-01 §5/B.4/B.23) — the first
/// document-order match wins unconditionally, same as
/// `crate::edit::find_shape_mut`'s own walk for the FIRST occurrence, but
/// this function has no equivalent of B.23's `:dup1` addressing for a
/// SECOND one. Every fixture this module's own tests use has unique ids,
/// so this is a narrow, honestly-stated gap, not a silently-assumed one.
fn find_shape_node(tree: &RawTree, part_name: &str, shape_id: ObjectId) -> Option<(usize, String)> {
    let (sp_tree, sp_tree_path) =
        find_by_tag_suffix(tree, tree.root_index(), &root_path(tree), b"spTree")?;
    find_shape_in(tree, sp_tree, &sp_tree_path, part_name, shape_id)
}

/// Depth-first search from `node` for the first descendant-or-self element
/// whose tag NAME ends with `suffix` — used once, to find `*:spTree`
/// without hardcoding a namespace-URI resolution this module deliberately
/// does not build (see the module doc comment's "Path anchoring" section).
fn find_by_tag_suffix(
    tree: &RawTree,
    node: usize,
    path: &str,
    suffix: &[u8],
) -> Option<(usize, String)> {
    if tag_name(tree, node).is_some_and(|n| n.ends_with(suffix)) {
        return Some((node, path.to_string()));
    }
    for (child, child_path) in child_paths(tree, node, path) {
        if is_element(tree, child) {
            if let Some(found) = find_by_tag_suffix(tree, child, &child_path, suffix) {
                return Some(found);
            }
        }
    }
    None
}

/// Search `node`'s own children for a `p:sp`/`p:cxnSp` matching `shape_id`,
/// recursing into `p:grpSp` children (any depth) exactly like
/// `crate::edit::find_shape_mut`'s own walk over the lifted tree.
fn find_shape_in(
    tree: &RawTree,
    node: usize,
    path: &str,
    part_name: &str,
    shape_id: ObjectId,
) -> Option<(usize, String)> {
    for (child, child_path) in child_paths(tree, node, path) {
        if has_tag(tree, child, b"p:sp") || has_tag(tree, child, b"p:cxnSp") {
            if let Some(id) = cnvpr_id(tree, child) {
                if ObjectId::derive_shape(part_name, id) == shape_id {
                    return Some((child, child_path));
                }
            }
        } else if has_tag(tree, child, b"p:graphicFrame") {
            // A table or chart frame: its id sits under `p:nvGraphicFramePr`.
            if let Some(id) = nv_cnvpr_id(tree, child, b"p:nvGraphicFramePr") {
                if ObjectId::derive_shape(part_name, id) == shape_id {
                    return Some((child, child_path));
                }
            }
        } else if has_tag(tree, child, b"p:pic") {
            // A picture is a transform target too
            // (`crate::edit::find_transform_container_mut`), and the paths
            // a transform's contract names -- `p:spPr/a:xfrm` and its
            // children -- are spelled the same under a `p:pic`. Without
            // this arm a moved picture was a target this module could not
            // find, and so an edit it could not vouch for.
            if let Some(id) = pic_cnvpr_id(tree, child) {
                if ObjectId::derive_shape(part_name, id) == shape_id {
                    return Some((child, child_path));
                }
            }
        } else if has_tag(tree, child, b"p:grpSp") {
            if let Some(found) = find_shape_in(tree, child, &child_path, part_name, shape_id) {
                return Some(found);
            }
        }
    }
    None
}

/// A node's own authored `cNvPr@id`, read from its `nv_tag` child's
/// `p:cNvPr` grandchild -- for the kinds [`cnvpr_id`] deliberately does
/// not reach (see [`pic_cnvpr_id`] for why that one is not widened).
fn nv_cnvpr_id(tree: &RawTree, node: usize, nv_tag: &[u8]) -> Option<u32> {
    for &child in element_children(tree, node) {
        if has_tag(tree, child, nv_tag) {
            for &gc in element_children(tree, child) {
                if has_tag(tree, gc, b"p:cNvPr") {
                    if let Some(attrs) = element_attrs(tree, gc) {
                        for a in attrs {
                            if eq_bytes(&a.name, b"id") {
                                return core::str::from_utf8(&a.value_raw).ok()?.parse().ok();
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// A `p:pic` element's own authored `cNvPr@id`, read from its `p:nvPicPr`
/// child's `p:cNvPr` grandchild -- [`cnvpr_id`]'s scheme one tag over.
/// A function of its own for the reason [`group_cnvpr_id`] is: widening
/// [`cnvpr_id`] itself would widen the reach of every existing caller of
/// it, and only target resolution is meant to reach pictures.
fn pic_cnvpr_id(tree: &RawTree, pic_node: usize) -> Option<u32> {
    for &child in element_children(tree, pic_node) {
        if has_tag(tree, child, b"p:nvPicPr") {
            for &gc in element_children(tree, child) {
                if has_tag(tree, gc, b"p:cNvPr") {
                    if let Some(attrs) = element_attrs(tree, gc) {
                        for a in attrs {
                            if eq_bytes(&a.name, b"id") {
                                return core::str::from_utf8(&a.value_raw).ok()?.parse().ok();
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// [`EditOpKind::ShapesReordered`]'s own locate step: `shape_id`'s own
/// IMMEDIATE PARENT container (the `p:spTree`/`p:grpSp` element whose direct
/// children list `shape_id` is a member of), not the shape itself --
/// [`find_shape_node`] already returns the shape's own node, which is one
/// level too deep for a caller that needs to enumerate the shape's own
/// SIBLINGS ([`container_children_multiset_equal`]'s own need). Same walk,
/// same reach and the same stated `p:sp`/`p:cxnSp`-only limitation
/// [`find_shape_node`]'s own doc comment already states (never modified
/// here -- this is a parallel, differently-shaped return, not an edit to
/// that function or [`find_shape_in`]), just returning the PARENT `node`
/// once a match is found among its own direct children instead of the
/// matched child itself.
fn find_shape_container(
    tree: &RawTree,
    part_name: &str,
    shape_id: ObjectId,
) -> Option<(usize, String)> {
    let (sp_tree, sp_tree_path) =
        find_by_tag_suffix(tree, tree.root_index(), &root_path(tree), b"spTree")?;
    find_shape_container_in(tree, sp_tree, &sp_tree_path, part_name, shape_id)
}

/// [`find_shape_container`]'s own recursive step -- mirrors [`find_shape_in`]
/// exactly, except a match returns `(node, path)` (the PARENT currently
/// being scanned) rather than `(child, child_path)` (the matched shape
/// itself).
fn find_shape_container_in(
    tree: &RawTree,
    node: usize,
    path: &str,
    part_name: &str,
    shape_id: ObjectId,
) -> Option<(usize, String)> {
    for (child, child_path) in child_paths(tree, node, path) {
        if has_tag(tree, child, b"p:sp") || has_tag(tree, child, b"p:cxnSp") {
            if let Some(id) = cnvpr_id(tree, child) {
                if ObjectId::derive_shape(part_name, id) == shape_id {
                    return Some((node, path.to_string()));
                }
            }
        } else if has_tag(tree, child, b"p:grpSp") {
            if let Some(found) =
                find_shape_container_in(tree, child, &child_path, part_name, shape_id)
            {
                return Some(found);
            }
        }
    }
    None
}

/// A `p:sp`/`p:cxnSp` element's own authored `cNvPr@id`, read straight from
/// its `p:nvSpPr`/`p:nvCxnSpPr` child's own `p:cNvPr` grandchild — the raw
/// counterpart of what [`crate::lift`] captures into the typed model, read
/// here without lifting (see [`find_shape_node`]'s own doc comment for
/// why).
fn cnvpr_id(tree: &RawTree, shape_node: usize) -> Option<u32> {
    for &child in element_children(tree, shape_node) {
        if has_tag(tree, child, b"p:nvSpPr") || has_tag(tree, child, b"p:nvCxnSpPr") {
            for &gc in element_children(tree, child) {
                if has_tag(tree, gc, b"p:cNvPr") {
                    if let Some(attrs) = element_attrs(tree, gc) {
                        for a in attrs {
                            if eq_bytes(&a.name, b"id") {
                                return core::str::from_utf8(&a.value_raw).ok()?.parse().ok();
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// A `p:grpSp` element's own authored `cNvPr@id`, read straight from its
/// `p:nvGrpSpPr` child's own `p:cNvPr` grandchild -- [`cnvpr_id`]'s own
/// scheme one tag over, for [`EditOpKind::ShapesGrouped`]'s own AFTER-tree
/// group lookup ([`find_direct_group_child`]). Never shares a body with
/// [`cnvpr_id`]: that function's own reach is deliberately `p:sp`/`p:cxnSp`
/// only (its own doc comment / [`find_shape_node`]'s own doc comment), and
/// widening it to also accept `p:nvGrpSpPr` would silently widen every
/// EXISTING caller's own reach along with it -- a new, narrow function is
/// the smaller, more honest diff.
fn group_cnvpr_id(tree: &RawTree, grp_sp_node: usize) -> Option<u32> {
    for &child in element_children(tree, grp_sp_node) {
        if has_tag(tree, child, b"p:nvGrpSpPr") {
            for &gc in element_children(tree, child) {
                if has_tag(tree, gc, b"p:cNvPr") {
                    if let Some(attrs) = element_attrs(tree, gc) {
                        for a in attrs {
                            if eq_bytes(&a.name, b"id") {
                                return core::str::from_utf8(&a.value_raw).ok()?.parse().ok();
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// [`EditOpKind::ShapesGrouped`]'s own AFTER-tree locate step: `group_id`'s
/// own `p:grpSp` node among `container`'s DIRECT children only --
/// [`crate::edit::group_shapes_and_reserialize`]'s own fresh group is
/// always a brand-new TOP-LEVEL `p:spTree` child (that function's own doc
/// comment: "at the position of the earliest target among the part's own
/// top-level siblings"), never nested, so unlike [`find_shape_container`]'s
/// own recursive reach into `p:grpSp` descendants (needed there because a
/// REORDER target can be nested), this walk never recurses at all.
fn find_direct_group_child(
    tree: &RawTree,
    container: usize,
    part_name: &str,
    group_id: ObjectId,
) -> Option<usize> {
    for &child in element_children(tree, container) {
        if has_tag(tree, child, b"p:grpSp") {
            if let Some(id) = group_cnvpr_id(tree, child) {
                if ObjectId::derive_shape(part_name, id) == group_id {
                    return Some(child);
                }
            }
        }
    }
    None
}

/// From an already-located shape, walk to the `paragraph_index`-th `a:p`
/// (among `a:p` children of `p:txBody` only) — the raw-tree counterpart of
/// [`crate::edit::set_paragraph_alignment_and_reserialize`]'s own
/// `body.paragraphs.get(paragraph_index)` over the lifted model, and the
/// shared first half of [`find_run_in_shape`] (factored out when
/// [`EditTarget::Paragraph`] landed rather than duplicated, so the two
/// target kinds can never disagree about which `a:p` a given index names).
fn find_paragraph_in_shape(
    tree: &RawTree,
    shape_node: usize,
    shape_path: &str,
    paragraph_index: u32,
) -> Option<(usize, String)> {
    let (txbody, txbody_path) = child_paths(tree, shape_node, shape_path)
        .into_iter()
        .find(|(c, _)| has_tag(tree, *c, b"p:txBody"))?;
    child_paths(tree, txbody, &txbody_path)
        .into_iter()
        .filter(|(c, _)| has_tag(tree, *c, b"a:p"))
        .nth(paragraph_index as usize)
}

/// From an already-located shape, walk to the `paragraph_index`-th `a:p`
/// ([`find_paragraph_in_shape`]) then the `run_index`-th run-like child
/// (`a:r`/`a:br`/`a:fld` together, document order) -- exactly the identity
/// `crate::edit::find_run_mut` resolves over the lifted model, walked
/// here over the raw tree instead.
fn find_run_in_shape(
    tree: &RawTree,
    shape_node: usize,
    shape_path: &str,
    paragraph_index: u32,
    run_index: u32,
) -> Option<(usize, String)> {
    let (para, para_path) = find_paragraph_in_shape(tree, shape_node, shape_path, paragraph_index)?;
    child_paths(tree, para, &para_path)
        .into_iter()
        .filter(|(c, _)| {
            has_tag(tree, *c, b"a:r") || has_tag(tree, *c, b"a:br") || has_tag(tree, *c, b"a:fld")
        })
        .nth(run_index as usize)
}

/// [`EditTarget`] resolution entry point — see [`find_shape_node`]/
/// [`find_run_in_shape`]'s own doc comments for the walk itself.
///
/// [`EditTarget::Part`] is resolved FIRST, separately from the other three
/// variants: it names no shape at all
/// ([`EditTarget::shape_id`] returns `None` for it), so it cannot go
/// through [`find_shape_node`] the way [`EditTarget::Run`]/
/// [`EditTarget::Paragraph`]/[`EditTarget::Shape`] do — it resolves
/// directly to `p:cSld`'s own path via [`find_by_tag_suffix`], the same
/// depth-first "find by tag-name suffix" walk [`find_shape_node`] already
/// uses to locate `p:spTree` (one level further UP the tree here: `p:cSld`
/// is `p:spTree`'s own parent, `CT_CommonSlideData`'s root element).
fn resolve_target_path(tree: &RawTree, part_name: &str, target: EditTarget) -> Option<String> {
    if matches!(target, EditTarget::Part) {
        let (_, csld_path) =
            find_by_tag_suffix(tree, tree.root_index(), &root_path(tree), b"cSld")?;
        return Some(csld_path);
    }
    let (shape_node, shape_path) = find_shape_node(tree, part_name, target.shape_id()?)?;
    match target {
        EditTarget::Shape { .. } => Some(shape_path),
        EditTarget::Paragraph {
            paragraph_index, ..
        } => {
            find_paragraph_in_shape(tree, shape_node, &shape_path, paragraph_index).map(|(_, p)| p)
        }
        EditTarget::Run {
            paragraph_index,
            run_index,
            ..
        } => find_run_in_shape(tree, shape_node, &shape_path, paragraph_index, run_index)
            .map(|(_, p)| p),
        // Unreachable: the `matches!` guard above already returned for
        // this arm. Kept as a graceful `None` rather than a panic macro
        // (REL-REQ-5) — this module's own standing "never a default/
        // silently-wrong value, but also never an avoidable panic on an
        // input this function's own control flow already ruled out"
        // posture.
        EditTarget::Part => None,
    }
}

// -------------------------------------------------------- structural diffing

/// One structural delta found while walking the touched part's before/after
/// trees — the private, part-relative counterpart of [`LossRow`] (which
/// additionally carries `part`, attached once the caller's own
/// `touched_part` is known).
struct Delta {
    path: String,
    kind: DeltaKind,
}

/// Recursive structural diff of two matched elements (same tag, established
/// by the caller): attributes via [`diff_attrs`], then either a span-based
/// text-content compare (see the module doc comment's "Text-content
/// comparison" section) when neither side has any Element-kind child, or a
/// child-by-child structural alignment via [`align_children`] otherwise.
///
/// `suppress_children_of` -- [`EditOpKind::ShapesReordered`]'s own bypass:
/// a set of BEFORE-tree node indices whose own children this walk must
/// never descend into (attrs are still diffed normally either way; only the
/// children-alignment step below is skipped). [`detect_losses`] populates
/// this, before this function is ever first called, with exactly the
/// containers whose direct-children-multiset it has already independently
/// proven equal ([`container_children_multiset_equal`]) -- empty for every
/// other caller and every other [`EditOpKind`], so this parameter is a
/// total no-op for the rest of this module's own existing contracts.
fn diff_element(
    before: &RawTree,
    b_node: usize,
    after: &RawTree,
    a_node: usize,
    path: &str,
    suppress_children_of: &[usize],
    rows: &mut Vec<Delta>,
) {
    let (Some(b_attrs), Some(a_attrs)) =
        (element_attrs(before, b_node), element_attrs(after, a_node))
    else {
        return; // caller only ever pairs two elements; defensive (REL-REQ-5)
    };
    diff_attrs(b_attrs, a_attrs, path, rows);

    if suppress_children_of.contains(&b_node) {
        // EditOpKind::ShapesReordered's own bypass: this container's own
        // direct children already independently proven to form the same
        // byte-span multiset before and after (detect_losses's own
        // pre-check) -- skip align_children/diff_element descent entirely
        // rather than let its tag-only ChildSig matching manufacture
        // spurious deltas out of a same-tag permutation. The container's
        // own attrs (just above) are NOT skipped -- only ITS children are.
        return;
    }

    let b_children = element_children(before, b_node);
    let a_children = element_children(after, a_node);
    let b_has_elem = b_children.iter().any(|&c| is_element(before, c));
    let a_has_elem = a_children.iter().any(|&c| is_element(after, c));

    if !b_has_elem && !a_has_elem {
        let bc = element_inner_content(before, b_node);
        let ac = element_inner_content(after, a_node);
        if bc != ac {
            rows.push(Delta {
                path: path.to_string(),
                kind: DeltaKind::TextChanged {
                    before: String::from_utf8_lossy(bc).into_owned(),
                    after: String::from_utf8_lossy(ac).into_owned(),
                },
            });
        }
        return;
    }

    let b_pairs = child_paths(before, b_node, path);
    let a_pairs = child_paths(after, a_node, path);
    let b_ids: Vec<usize> = b_pairs.iter().map(|(i, _)| *i).collect();
    let a_ids: Vec<usize> = a_pairs.iter().map(|(i, _)| *i).collect();
    let aligned = align_children(&b_ids, before, &a_ids, after);

    for (b_opt, a_opt) in aligned {
        match (b_opt, a_opt) {
            (Some(bi), Some(ai)) => match (&before.node(bi).kind, &after.node(ai).kind) {
                (RawKind::Element { .. }, RawKind::Element { .. }) => {
                    let child_path = a_pairs
                        .iter()
                        .find(|(i, _)| *i == ai)
                        .map(|(_, p)| p.clone())
                        .unwrap_or_else(|| path.to_string());
                    diff_element(
                        before,
                        bi,
                        after,
                        ai,
                        &child_path,
                        suppress_children_of,
                        rows,
                    );
                }
                (RawKind::Text, RawKind::Text) => {
                    let bt = before.bytes(before.node(bi).span);
                    let at = after.bytes(after.node(ai).span);
                    if bt != at {
                        rows.push(Delta {
                            path: path.to_string(),
                            kind: DeltaKind::TextChanged {
                                before: String::from_utf8_lossy(bt).into_owned(),
                                after: String::from_utf8_lossy(at).into_owned(),
                            },
                        });
                    }
                }
                _ => {
                    let bt = before.bytes(before.node(bi).span);
                    let at = after.bytes(after.node(ai).span);
                    if bt != at {
                        rows.push(Delta {
                            path: path.to_string(),
                            kind: DeltaKind::NonElementNodeChanged,
                        });
                    }
                }
            },
            (Some(bi), None) => rows.push(Delta {
                path: path.to_string(),
                kind: removed_kind(before, bi),
            }),
            (None, Some(ai)) => {
                let a_path = a_pairs
                    .iter()
                    .find(|(i, _)| *i == ai)
                    .map(|(_, p)| p.clone())
                    .unwrap_or_else(|| path.to_string());
                emit_inserted_subtree(after, ai, path, &a_path, rows);
            }
            (None, None) => {}
        }
    }
}

fn removed_kind(tree: &RawTree, node: usize) -> DeltaKind {
    match tag_name(tree, node) {
        Some(name) => DeltaKind::ElementRemoved {
            tag: String::from_utf8_lossy(name).into_owned(),
        },
        None => DeltaKind::NonElementNodeChanged,
    }
}

/// Recursively decomposes a freshly-inserted subtree into the same
/// granularity [`contract_covers`]'s existing clauses already expect for an
/// insert under an EXISTING parent ([`diff_attrs`]/the text-content-compare
/// branch of [`diff_element`]) — one [`DeltaKind::ElementInserted`] row per
/// element (anchored at its own parent's path, the same convention
/// [`removed_kind`] already uses), one [`DeltaKind::AttributeAdded`] row per
/// attribute (anchored at the OWNING element's own path), and either one
/// [`DeltaKind::TextChanged`] row for a text-only element's own fresh
/// content or a recursive descent into every element child — mirroring
/// [`diff_element`]'s own "does either side have an element child"
/// branch exactly, so a freshly-inserted `<a:t>Hello</a:t>` still produces
/// the identical `TextChanged`-at-`a:t`'s-own-path shape an existing `<a:t>`
/// gaining new text already does.
///
/// **Why this exists**: a whole freshly-inserted subtree used to collapse
/// into ONE coarse [`DeltaKind::ElementInserted`] row with no attribute
/// detail — silently letting ANY ONE contract that recognizes the
/// subtree's own top tag explain the WHOLE subtree regardless of which
/// attributes it actually carries. Concretely, [`EditOpKind::
/// ShapeOffsetSet`] through [`EditOpKind::ShapeFlipVSet`] all share one
/// `fresh_xfrm` clause for "a fresh `<a:xfrm>` appeared" — so claiming
/// only [`EditOpKind::ShapeRotationSet`] against a call that *also* set a
/// fresh offset used to report the whole edit clean, the offset silently
/// unclaimed. An independent review of this module found and demonstrated
/// this by direct execution before this function existed. Recursing into
/// the fresh subtree gives every attribute its own path-anchored row,
/// which the existing per-attribute clauses (`delta.path == off &&
/// (attr_touch("x") || attr_touch("y")))`, already written for the
/// "attribute added to an EXISTING element" case) now also correctly gate
/// for the "element itself is fresh" case, with no change to
/// [`contract_covers`] itself needed — the coarse top-level
/// `ElementInserted` row remains cheaply explained by any contributing op
/// (correctly — *something* did create the element), but the attributes
/// nested inside it are no longer free.
fn emit_inserted_subtree(
    tree: &RawTree,
    node: usize,
    anchor_path: &str,
    own_path: &str,
    rows: &mut Vec<Delta>,
) {
    let RawKind::Element { name, attrs, .. } = &tree.node(node).kind else {
        rows.push(Delta {
            path: anchor_path.to_string(),
            kind: DeltaKind::NonElementNodeChanged,
        });
        return;
    };
    rows.push(Delta {
        path: anchor_path.to_string(),
        kind: DeltaKind::ElementInserted {
            tag: String::from_utf8_lossy(name).into_owned(),
        },
    });
    for attr in attrs.iter() {
        rows.push(Delta {
            path: own_path.to_string(),
            kind: DeltaKind::AttributeAdded {
                attr: String::from_utf8_lossy(&attr.name).into_owned(),
                value: String::from_utf8_lossy(&attr.value_raw).into_owned(),
            },
        });
    }

    if element_children(tree, node)
        .iter()
        .any(|&c| is_element(tree, c))
    {
        for (child, child_path) in child_paths(tree, node, own_path) {
            if is_element(tree, child) {
                emit_inserted_subtree(tree, child, own_path, &child_path, rows);
            }
        }
    } else {
        let content = element_inner_content(tree, node);
        if !content.is_empty() {
            rows.push(Delta {
                path: own_path.to_string(),
                kind: DeltaKind::TextChanged {
                    before: String::new(),
                    after: String::from_utf8_lossy(content).into_owned(),
                },
            });
        }
    }
}

/// Order-independent attribute-map diff (name -> value), document-order
/// input, name-keyed comparison — App K B.20's own "attr sets" fact.
fn diff_attrs(before: &[RawAttr], after: &[RawAttr], path: &str, rows: &mut Vec<Delta>) {
    for b in before {
        match after.iter().find(|a| a.name == b.name) {
            None => rows.push(Delta {
                path: path.to_string(),
                kind: DeltaKind::AttributeRemoved {
                    attr: String::from_utf8_lossy(&b.name).into_owned(),
                    value: String::from_utf8_lossy(&b.value_raw).into_owned(),
                },
            }),
            Some(a) if a.value_raw != b.value_raw => rows.push(Delta {
                path: path.to_string(),
                kind: DeltaKind::AttributeChanged {
                    attr: String::from_utf8_lossy(&b.name).into_owned(),
                    before: String::from_utf8_lossy(&b.value_raw).into_owned(),
                    after: String::from_utf8_lossy(&a.value_raw).into_owned(),
                },
            }),
            Some(_) => {}
        }
    }
    for a in after {
        if !before.iter().any(|b| b.name == a.name) {
            rows.push(Delta {
                path: path.to_string(),
                kind: DeltaKind::AttributeAdded {
                    attr: String::from_utf8_lossy(&a.name).into_owned(),
                    value: String::from_utf8_lossy(&a.value_raw).into_owned(),
                },
            });
        }
    }
}

/// One child's alignment signature: element kind is keyed by its own exact
/// tag name; every non-element kind is keyed by a fixed per-kind label.
/// Two children align (are treated as "the same position, diff their own
/// content") iff their signatures are equal.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ChildSig<'a> {
    Element(&'a [u8]),
    Other(&'a str),
}

fn child_sig(tree: &RawTree, node: usize) -> ChildSig<'_> {
    match &tree.node(node).kind {
        RawKind::Element { name, .. } => ChildSig::Element(name),
        other => ChildSig::Other(non_element_kind_label(other)),
    }
}

fn non_element_kind_label(kind: &RawKind) -> &'static str {
    match kind {
        RawKind::Element { .. } => "#element",
        RawKind::Text => "#text",
        RawKind::CData => "#cdata",
        RawKind::Comment => "#comment",
        RawKind::Pi => "#pi",
        RawKind::Decl => "#decl",
        RawKind::Ref => "#ref",
    }
}

/// LCS-alignment of two children lists by [`ChildSig`] equality: standard
/// dynamic-programming longest-common-subsequence, backtracked into a
/// sequence of matched/removed/inserted pairs. Quadratic in sibling-list
/// length (`O(n*m)` per level) — a deliberate, honestly-noted divergence
/// from IO-A4's own stated `O(total bytes)` complexity bound for the WHOLE
/// package-level algorithm: that bound describes the streaming byte
/// compare across parts (steps 1-3), not a per-part structural diff, which
/// App K B.20's own recipe leaves `diff()` abstract — this is genuinely
/// new work this module adds. Realistic slide XML (dozens of shapes/runs
/// per sibling list, not thousands) keeps this fast in practice; this is a
/// diagnostic tool, not a hot render/layout path.
fn align_children(
    b_ids: &[usize],
    before: &RawTree,
    a_ids: &[usize],
    after: &RawTree,
) -> Vec<(Option<usize>, Option<usize>)> {
    let b_sigs: Vec<ChildSig> = b_ids.iter().map(|&i| child_sig(before, i)).collect();
    let a_sigs: Vec<ChildSig> = a_ids.iter().map(|&i| child_sig(after, i)).collect();
    let n = b_sigs.len();
    let m = a_sigs.len();

    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if b_sigs[i] == a_sigs[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if b_sigs[i] == a_sigs[j] {
            out.push((Some(b_ids[i]), Some(a_ids[j])));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push((Some(b_ids[i]), None));
            i += 1;
        } else {
            out.push((None, Some(a_ids[j])));
            j += 1;
        }
    }
    while i < n {
        out.push((Some(b_ids[i]), None));
        i += 1;
    }
    while j < m {
        out.push((None, Some(a_ids[j])));
        j += 1;
    }
    out
}

// ------------------------------------------------------------ tree helpers

fn tag_name(tree: &RawTree, node: usize) -> Option<&[u8]> {
    match &tree.node(node).kind {
        RawKind::Element { name, .. } => Some(name),
        _ => None,
    }
}

fn is_element(tree: &RawTree, node: usize) -> bool {
    matches!(tree.node(node).kind, RawKind::Element { .. })
}

fn element_children(tree: &RawTree, node: usize) -> &[usize] {
    match &tree.node(node).kind {
        RawKind::Element { children, .. } => children,
        _ => &[],
    }
}

fn element_attrs(tree: &RawTree, node: usize) -> Option<&[RawAttr]> {
    match &tree.node(node).kind {
        RawKind::Element { attrs, .. } => Some(attrs),
        _ => None,
    }
}

/// Raw bytes strictly between an element's own start and end tags (empty
/// for a self-closing element) — IO-REQ-25's own "no normalization"
/// span-tiling property applied directly, the same mechanism
/// [`crate::emit`]'s own `wrap_element`/`original_run_props_content`
/// already use to reuse untouched content verbatim.
fn element_inner_content(tree: &RawTree, node: usize) -> &[u8] {
    match &tree.node(node).kind {
        RawKind::Element {
            start_tag,
            end_tag,
            empty_form,
            ..
        } => {
            if *empty_form {
                return &[];
            }
            match end_tag {
                Some(et) => tree.bytes(Span {
                    start: start_tag.end,
                    end: et.start,
                }),
                None => &[],
            }
        }
        _ => &[],
    }
}

/// [`EditOpKind::ShapesReordered`]'s own multiset ingredient -- mirrors
/// [`element_inner_content`] one level WIDER: the element's own start tag
/// through its own end tag INCLUDING both tags themselves (or, for a
/// self-closing element, the whole `<name .../>` span), rather than only
/// what sits strictly between them. Also exact, with no per-kind branch
/// needed at all, for any NON-element node
/// ([`RawKind::Text`]/[`RawKind::Comment`]/[`RawKind::CData`]/...): every
/// [`xenon_xml::rawtree::RawNode::span`] already covers that node's own full extent by
/// construction ([`RawTree::parse`]'s own per-kind push -- an element's
/// `span` is specifically patched to the end-tag's own end once its
/// closing event arrives, exactly reproducing "start tag through end tag";
/// a leaf node's `span` is set once, directly, to its own full extent, no
/// patch needed). So this helper needs no per-kind match at all to be
/// exact for every direct child [`container_children_multiset_equal`]
/// compares -- element siblings AND any interstitial text/whitespace
/// sibling alike.
fn element_outer_content(tree: &RawTree, node: usize) -> &[u8] {
    tree.bytes(tree.node(node).span)
}

/// [`EditOpKind::ShapesReordered`]'s own soundness check: are `b_container`'s
/// (in `before`) and `a_container`'s (in `after`) own DIRECT children the
/// same MULTISET of raw byte spans, order aside? Every direct child
/// (element or not -- [`element_outer_content`]'s own doc comment) is
/// included, not only [`is_element`] ones: a text/whitespace sibling
/// anchored to a reordered shape travels WITH it
/// ([`crate::emit`]'s own top-of-file doc comment, "first REORDER path"
/// paragraph: "an unknown sibling anchored `AfterTyped(k)` follows
/// whichever surviving child originally carried ordinal `k` to that
/// child's NEW array position"), so restricting this check to element
/// children alone would still be sound for a LEGITIMATE reorder, but
/// checking every direct child instead is the more conservative, more
/// literal reading of "the container's direct children form the same
/// multiset" -- it also catches a hand-corrupted byte landing in
/// interstitial whitespace, not only inside a shape's own tags, at no
/// extra cost (this whole check is already `O(n log n)` in one container's
/// own sibling count, not the whole part).
///
/// Sorting before comparing is what makes this ORDER-INDEPENDENT --
/// [`std::vec::Vec::sort_unstable`] is a fine choice here since `&[u8]` has
/// no equal-but-distinguishable elements this check would need to keep
/// stable between (two identical byte spans really are interchangeable for
/// this purpose).
fn container_children_multiset_equal(
    before: &RawTree,
    b_container: usize,
    after: &RawTree,
    a_container: usize,
) -> bool {
    let mut b_spans: Vec<&[u8]> = element_children(before, b_container)
        .iter()
        .map(|&c| element_outer_content(before, c))
        .collect();
    let mut a_spans: Vec<&[u8]> = element_children(after, a_container)
        .iter()
        .map(|&c| element_outer_content(after, c))
        .collect();
    b_spans.sort_unstable();
    a_spans.sort_unstable();
    b_spans == a_spans
}

/// [`EditOpKind::ShapesGrouped`]'s own soundness check -- the two-level
/// counterpart of [`container_children_multiset_equal`] just above. Are
/// `b_container`'s (in `before`) own direct children the same MULTISET of
/// raw byte spans as `a_container`'s (in `after`) own direct children, with
/// ONE substitution: `a_group_node` (which must itself be one of
/// `a_container`'s own direct children -- every call site locates it via
/// [`find_direct_group_child`], which only ever returns a direct child)
/// does not contribute its OWN span to the AFTER side at all; instead, EACH
/// of its own direct children contributes its own span individually,
/// EXCEPT its two always-synthesized wrapper children
/// (`p:nvGrpSpPr`/`p:grpSpPr` -- never pre-existing content, see
/// [`EditOpKind::ShapesGrouped`]'s own doc comment for why that makes them
/// safe to exclude from a byte-identity check entirely).
///
/// "Unwrapping" this way, then comparing the two resulting multisets with
/// the exact same sort-and-compare [`container_children_multiset_equal`]
/// already uses, is what makes this ONE check simultaneously prove both
/// halves of [`EditOpKind::ShapesGrouped`]'s own soundness argument: every
/// relocated shape's own bytes are unchanged, AND every other,
/// non-targeted sibling of `b_container`/`a_container` is unchanged too --
/// see that variant's own doc comment for the full reasoning why a
/// narrower "only compare the targeted subset" check would not, on its
/// own, catch a concurrent edit landing on an untargeted sibling.
fn container_children_multiset_equal_with_group_unwrapped(
    before: &RawTree,
    b_container: usize,
    after: &RawTree,
    a_container: usize,
    a_group_node: usize,
) -> bool {
    let mut b_spans: Vec<&[u8]> = element_children(before, b_container)
        .iter()
        .map(|&c| element_outer_content(before, c))
        .collect();
    let mut a_spans: Vec<&[u8]> = Vec::new();
    for &c in element_children(after, a_container) {
        if c == a_group_node {
            for &gc in element_children(after, a_group_node) {
                if !(has_tag(after, gc, b"p:nvGrpSpPr") || has_tag(after, gc, b"p:grpSpPr")) {
                    a_spans.push(element_outer_content(after, gc));
                }
            }
        } else {
            a_spans.push(element_outer_content(after, c));
        }
    }
    b_spans.sort_unstable();
    a_spans.sort_unstable();
    b_spans == a_spans
}

/// [`EditOpKind::ShapesUngrouped`]'s own locate+splice step — the
/// BEFORE-tree mirror of
/// [`container_children_multiset_equal_with_group_unwrapped`]'s own
/// AFTER-tree "unwrap the group" construction, but building an ORDERED LIST
/// rather than an unordered multiset (see that variant's own doc comment
/// for why the two directions need genuinely different checks: dissolving
/// a group's own children are NOT byte-identical to what the group used to
/// carry, so there is no multiset to compare here at all — only whether
/// they land in the RIGHT POSITIONS).
///
/// Builds `sp_tree`'s own direct-children list as it would read if
/// `group_node` (which must itself be one of `sp_tree`'s own direct
/// children — every call site locates it via [`find_direct_group_child`],
/// which only ever returns a direct child) had already been dissolved and
/// its own real children promoted, in original relative order, into its
/// exact former slot — [`crate::emit::emit_sp_tree_with_ungrouped_group`]'s
/// own documented behavior, verified rather than assumed by the caller's
/// own subsequent tag-sequence congruence check ([`same_tag_sequence`])
/// against the REAL after-tree.
///
/// `group_node`'s own real (non-wrapper) children are its direct element
/// children other than `p:nvGrpSpPr`/`p:grpSpPr` — the same filter
/// [`EditOpKind::ShapesGrouped`]'s own precheck already uses one direction
/// over (`moved_count`), reused here rather than re-derived. `None` when
/// that count does not equal `expected_child_count` — the cheap early bail
/// [`EditOpKind::ShapesGrouped`]'s own precheck already establishes the
/// pattern for, one direction over.
fn splice_group_children_into_sp_tree(
    tree: &RawTree,
    sp_tree: usize,
    group_node: usize,
    expected_child_count: usize,
) -> Option<Vec<usize>> {
    let group_children: Vec<usize> = element_children(tree, group_node)
        .iter()
        .copied()
        .filter(|&gc| !(has_tag(tree, gc, b"p:nvGrpSpPr") || has_tag(tree, gc, b"p:grpSpPr")))
        .collect();
    if group_children.len() != expected_child_count {
        return None;
    }
    let sp_tree_children = element_children(tree, sp_tree);
    let mut out = Vec::with_capacity(sp_tree_children.len() + group_children.len());
    for &c in sp_tree_children {
        if c == group_node {
            out.extend_from_slice(&group_children);
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// [`EditOpKind::ShapesUngrouped`]'s own cheap structural bail, run BEFORE
/// the per-pair [`diff_element`] walk that follows it: do `b_ids` (in
/// `before`) and `a_ids` (in `after`) name the exact same TAG at every
/// position, length included? A pure position-for-position check,
/// deliberately NOT a multiset ([`container_children_multiset_equal`]'s own
/// sort-and-compare shape) — this variant's own positional-pairing
/// argument depends on ORDER being preserved exactly
/// ([`crate::emit::emit_sp_tree_with_ungrouped_group`]'s own documented
/// behavior), so a permutation that happened to preserve the same MULTISET
/// of tags would still be a real, WRONG pairing here, unlike
/// [`EditOpKind::ShapesReordered`]/[`EditOpKind::ShapesGrouped`]'s own
/// checks, for which order is exactly what changed and is therefore exactly
/// what must be ignored.
fn same_tag_sequence(before: &RawTree, b_ids: &[usize], after: &RawTree, a_ids: &[usize]) -> bool {
    b_ids.len() == a_ids.len()
        && b_ids.iter().zip(a_ids).all(|(&b, &a)| {
            matches!(
                (tag_name(before, b), tag_name(after, a)),
                (Some(bn), Some(an)) if eq_bytes(bn, an)
            )
        })
}

/// [`EditOpKind::ShapesUngrouped`]'s own per-CHILD delta contract — the
/// per-promoted-child counterpart of [`contract_covers`]'s own per-op
/// formulas, called directly from [`detect_losses`]'s own precheck rather
/// than through [`contract_covers`] itself (this op's own arm in that
/// function is always `false` — see that variant's own doc comment). Keyed
/// by the promoted child's own tag (never an [`EditTarget`] — this precheck
/// has no per-child `EditTarget` to resolve against, and does not need one:
/// `child_path` alone, resolved directly against the AFTER tree by the
/// caller, already anchors it correctly), tracking
/// [`crate::emit::emit_group_child_with_rewritten_xfrm`]'s own four-way
/// match exactly: `p:spPr`'s own `a:xfrm` for `p:sp`/`p:cxnSp`/`p:pic`
/// ([`crate::tree::ShapeNode::Shape`]/[`crate::tree::ShapeNode::Connector`]/
/// [`crate::tree::ShapeNode::Picture`]), a DIRECT `p:xfrm` for
/// `p:graphicFrame` ([`crate::tree::ShapeNode::GraphicFrame`] — no
/// `p:spPr` wrapper at all, [`crate::tree::GraphicFrame`]'s own doc
/// comment), `p:grpSpPr`'s own `a:xfrm` for a nested `p:grpSp` child
/// ([`crate::tree::ShapeNode::Group`] — its own further children are
/// copied verbatim, untouched, by
/// [`crate::emit::emit_group_child_with_rewritten_xfrm`]'s own `Group` arm,
/// so this function needs no recursive case at all, only the nested
/// group's own ONE rewritten `a:xfrm`).
///
/// `ungroup_shapes_and_reserialize`'s own read-only validation pass already
/// rejects every child with no PRE-EXISTING `a:xfrm`
/// ([`crate::edit::EditError::UngroupChildHasNoXfrm`]) before ever mutating
/// one — so, unlike [`EditOpKind::ShapeOffsetSet`]'s own contract one level
/// up, this function never needs a "fresh `a:xfrm` insertion" clause:
/// `a:xfrm` itself always already exists on this whole path, only its own
/// `a:off`/`a:ext` CHILDREN are ever freshly inserted (when the
/// pre-existing `a:xfrm` lacked one or the other) or have their own
/// `@x`/`@y`/`@cx`/`@cy` value changed. `rot`/`flipH`/`flipV` are NEVER
/// touched by this primitive
/// (`ungroup_shapes_and_reserialize`'s own [`crate::emit::XfrmEdit::attrs`]
/// is always built as [`crate::emit::XfrmAttrsEdit::default`]) — a delta
/// touching any of the three is, correctly, never covered here. Only
/// [`DeltaKind::AttributeAdded`]/[`DeltaKind::AttributeChanged`] are
/// recognized for `@x`/`@y`/`@cx`/`@cy`, deliberately NOT
/// [`DeltaKind::AttributeRemoved`] — [`crate::tree::Xfrm::set_off`]/
/// [`crate::tree::Xfrm::set_ext`] always WRITE a value, never delete one,
/// so a removal can never legitimately be this op's own doing.
fn ungroup_child_delta_conforms(child_tag: &[u8], child_path: &str, delta: &Delta) -> bool {
    let xfrm = if child_tag == b"p:graphicFrame" {
        format!("{child_path}/p:xfrm#0")
    } else if child_tag == b"p:grpSp" {
        format!("{child_path}/p:grpSpPr#0/a:xfrm#0")
    } else {
        // p:sp / p:cxnSp / p:pic -- every other ShapeNode kind
        // emit_group_child_with_rewritten_xfrm's own match recognizes.
        format!("{child_path}/p:spPr#0/a:xfrm#0")
    };
    let off = format!("{xfrm}/a:off#0");
    let ext = format!("{xfrm}/a:ext#0");
    let inserted_tag =
        |expect: &str| matches!(&delta.kind, DeltaKind::ElementInserted { tag } if tag == expect);
    let attr_touch = |name: &str| {
        matches!(
            &delta.kind,
            DeltaKind::AttributeAdded { attr, .. } | DeltaKind::AttributeChanged { attr, .. }
                if attr == name
        )
    };
    (delta.path == xfrm && (inserted_tag("a:off") || inserted_tag("a:ext")))
        || (delta.path == off && (attr_touch("x") || attr_touch("y")))
        || (delta.path == ext && (attr_touch("cx") || attr_touch("cy")))
}

/// Byte-exact name/tag comparison — a single named helper (rather than ad
/// hoc `==`) so every comparison site in this module works against the
/// same concrete `&[u8]`-vs-`&[u8]` type pairing regardless of whether the
/// caller's own bytes live in a `Vec<u8>` field, a `RawTree`-borrowed
/// slice, or a `b"..."` literal.
fn eq_bytes(a: &[u8], b: &[u8]) -> bool {
    a == b
}

fn has_tag(tree: &RawTree, node: usize, expected: &[u8]) -> bool {
    tag_name(tree, node).is_some_and(|n| eq_bytes(n, expected))
}

/// This module's own breadcrumb label for one node: its tag name if an
/// element, else [`non_element_kind_label`]'s fixed per-kind marker.
fn child_label(tree: &RawTree, node: usize) -> String {
    match &tree.node(node).kind {
        RawKind::Element { name, .. } => String::from_utf8_lossy(name).into_owned(),
        other => non_element_kind_label(other).to_string(),
    }
}

/// Breadcrumb path segments for each of `node`'s own children, keyed by
/// same-tag-sibling position (`label#k` = the k-th child with that exact
/// label, 0-based, [`BTreeMap`] for deterministic-order counting per
/// ARCH-REQ-18 — never `HashMap`) — the ONE path-naming scheme this
/// whole module uses, shared by the generic structural walk
/// ([`diff_element`]) and the target-locating walk ([`find_shape_node`]/
/// [`find_run_in_shape`]) so a contract can compare path strings the two
/// independently compute without any risk of the two schemes drifting
/// apart. See the module doc comment's "Path anchoring" section.
fn child_paths(tree: &RawTree, node: usize, parent_path: &str) -> Vec<(usize, String)> {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    element_children(tree, node)
        .iter()
        .map(|&child| {
            let label = child_label(tree, child);
            let idx = counts.entry(label.clone()).or_insert(0);
            let seg = format!("{label}#{idx}");
            *idx += 1;
            (child, format!("{parent_path}/{seg}"))
        })
        .collect()
}

/// The root element's own breadcrumb starting segment (`tag#0` — there is
/// always exactly one root, so its own same-tag-sibling index is trivially
/// `0`).
fn root_path(tree: &RawTree) -> String {
    match tag_name(tree, tree.root_index()) {
        Some(name) => format!("{}#0", String::from_utf8_lossy(name)),
        None => "root#0".to_string(),
    }
}
