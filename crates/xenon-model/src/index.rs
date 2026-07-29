//! `ModelIndex`: id → object lookup (SPEC-01 §5.1 Algorithm DM-A1 step 5,
//! "Register (id → arena slot) in `ModelIndex`"; §13 DM-REQ-20(c), the
//! arena's own "O(1) id → object lookup" clause).
//!
//! **Honest scope of this slice** (DM-REQ-20 has three clauses; only one
//! is addressed here):
//! - **(c) id → object lookup: covered**, for [`ShapeNode`]s **and**, as
//!   of this slice, paragraph/run identities too.
//!   [`ModelIndex::build`] walks one [`LiftedPart`]'s shape tree
//!   (recursing through [`crate::tree::GroupShape::children`], the same
//!   traversal every other consumer of this tree already writes, e.g.
//!   `xenon_layout::scene::walk_with_chain`) and registers every node's
//!   [`ShapeNode::id`]; for every [`ShapeNode::Shape`] that carries a
//!   [`crate::tree::TextBody`], it additionally walks
//!   [`crate::tree::TextBody::paragraphs`] and each paragraph's
//!   [`crate::tree::Paragraph::runs`], registering the id each would have
//!   per §5.1's parent-relative scheme
//!   ([`crate::object_id::ObjectId::paragraph_id`]/
//!   [`crate::object_id::ObjectId::run_id`]) even though neither
//!   [`crate::tree::Paragraph`] nor [`crate::tree::Run`] stores that id on
//!   itself (both ids are recomputed during this walk from the owning
//!   shape's id plus document-order position, the same "computed, not
//!   stored" posture this module's very first slice already used for
//!   nothing — there was no computed-elsewhere precedent before this —
//!   but now establishes: neither struct grows a field, this module is
//!   simply the first place in the crate that needs the position-derived
//!   id at all). `ShapeNode::Picture`/`ShapeNode::Group` never carry a
//!   `TextBody` in the current typed tree, so only the `Shape`/`Connector`
//!   arm walks text — merged into one match arm since `ShapeNode::
//!   Connector` wraps the identical `Shape` struct (a lifted `p:cxnSp`'s
//!   own `body` field is always `None`, so this arm's existing `if let
//!   Some(body)` guard already does the right, no-op thing for it without
//!   any special-casing). **The paragraph key itself is an interpretation,
//!   not a literal
//!   transcription** — see [`crate::object_id::ObjectId::paragraph_id`]'s
//!   own doc comment for why (§5.1's normative text gives the combined
//!   run form only; there is no separate worked example for a paragraph
//!   key alone). The run key has no such gap: it is the exact,
//!   already-vector-pinned [`crate::object_id::ObjectId::run_id`] worked
//!   example 2 uses.
//! - **(a) reserve-by-estimate from part sizes** and **(b) per-slide
//!   subgraph materialization and release**: **not attempted**. Both
//!   describe the underlying shape-tree *storage* itself being
//!   arena-backed (allocate once from an estimate, release a slide's
//!   subgraph on demand); [`crate::tree::ShapeTree`] is a plain owned
//!   `Vec<ShapeNode>` tree (confirmed against the DM-A2 step 3 finding
//!   already on record in `docs/PROGRESS.md`: "not an arena-plus-indices
//!   graph"), and this module deliberately does not change that — it
//!   only adds a read-only lookup *over* the existing tree. A real (a)/
//!   (b) implementation is a separate, much larger ticket (also one that
//!   would touch `ShapeNode` itself, the same exhaustive-match collision
//!   shape `p:graphicFrame`/`p:cxnSp` typing already ran into).
//!
//! **Why `BTreeMap`, not a literal O(1) `HashMap`, even though
//! [`ObjectId`] derives `Hash` specifically** (its own doc comment: "the
//! only hashable identity", DM-REQ-14) **and DM-REQ-14's own fallback
//! text would permit a `HashMap` here** ("any container iterated on an
//! output-affecting path must be `Vec` or an ordered map…" — a pure
//! `.get()`-only index, never iterated, is not on an output-affecting
//! path by that test): the workspace's own `clippy.toml`
//! (`disallowed-types`, ARCH-REQ-18) bans `std::collections::HashMap`
//! outright, with no carve-out for point-lookup-only uses, and every
//! other lookup/membership structure in this crate already follows that
//! same blanket rule (`xenon_model::rels::build_graph`'s own
//! `BTreeMap<(&str, &str), u32>`, explicitly commented "keys are only a
//! membership device" and still `BTreeMap`). Matching that precedent
//! here means this index is **O(log n) per lookup, not the literal O(1)
//! DM-REQ-20(c) states** — a deliberate, documented gap against the
//! spec's exact wording (flagged per this loop's "follow the spec text
//! exactly; flag any spec ambiguity or apparent error honestly" rule),
//! not a silent substitution. `ObjectId`'s 128-bit keys make `n` the
//! shape count of one part (DM-REQ-19 ceiling: 2^22 lifted elements),
//! so the practical difference is small, but it is real and unresolved
//! until either `clippy.toml`'s ban is revisited for this exact
//! never-iterated case or a non-`std::collections` O(1) structure is
//! brought in in its own dependency-intake ticket.
//!
//! **Uniqueness precondition** (relied on, not re-checked here): a
//! [`LiftedPart`] that exists at all already has DM-A1-unique
//! [`ShapeNode`] ids — `lift::Ctx::alloc_id`'s own `seen: BTreeSet
//! <ObjectId>` check fails the whole lift loud
//! ([`crate::lift::LiftError::Internal`]) on any residual collision, so
//! [`ModelIndex::build`] never silently overwrites one object's entry
//! with another's.
//!
//! **No consumer yet** (flagged honestly, same posture SPEC-01 §16's
//! `a:rPr`/`a:pPr` color/typeface fields are already in per
//! `docs/PROGRESS.md`): nothing in this workspace resolves a `Ref<T>`
//! (SPEC-01 §9's own sketch — not itself implemented in this crate yet)
//! or a mutation-op target by id today; this index exists so that when
//! either does land, the O(log n) lookup described above is already
//! there rather than every future caller re-deriving its own tree walk.

use std::collections::BTreeMap;

use crate::object_id::ObjectId;
use crate::tree::{LiftedPart, Paragraph, Run, ShapeNode};

/// Id → object lookup over one [`LiftedPart`]'s shape tree, **plus** its
/// paragraph/run identities. See the module doc comment for exactly what
/// is and is not covered.
#[derive(Debug)]
pub struct ModelIndex<'p> {
    by_id: BTreeMap<ObjectId, &'p ShapeNode>,
    by_paragraph_id: BTreeMap<ObjectId, &'p Paragraph>,
    by_run_id: BTreeMap<ObjectId, &'p Run>,
}

impl<'p> ModelIndex<'p> {
    /// Walk `part`'s shape tree (top-level shapes, then recursively
    /// through every [`ShapeNode::Group`]'s children, document order —
    /// the same traversal DM-A1's own "walk the raw tree in document
    /// order" step takes, just over the already-lifted typed tree
    /// instead of the raw one), registering every node's derived id, plus
    /// — for every [`ShapeNode::Shape`] with a [`crate::tree::TextBody`]
    /// — every paragraph's and run's derived id (see the module doc
    /// comment for the exact key forms and the paragraph-key
    /// interpretation this represents).
    pub fn build(part: &'p LiftedPart) -> Self {
        let mut by_id = BTreeMap::new();
        let mut by_paragraph_id = BTreeMap::new();
        let mut by_run_id = BTreeMap::new();
        walk(
            &part.tree.shapes,
            &mut by_id,
            &mut by_paragraph_id,
            &mut by_run_id,
        );
        ModelIndex {
            by_id,
            by_paragraph_id,
            by_run_id,
        }
    }

    /// `O(log n)` lookup (see the module doc comment for why this is
    /// not the literal O(1) DM-REQ-20(c) asks for). `None` for any id
    /// not registered by [`Self::build`] — including a syntactically
    /// valid [`ObjectId`] that simply never occurred in this part.
    pub fn get(&self, id: ObjectId) -> Option<&'p ShapeNode> {
        self.by_id.get(&id).copied()
    }

    /// Membership check without materializing the node reference.
    pub fn contains(&self, id: ObjectId) -> bool {
        self.by_id.contains_key(&id)
    }

    /// Total registered shape objects (top-level shapes plus every nested
    /// group child, at every depth — paragraphs/runs are **not** counted
    /// here; see [`Self::paragraph_len`]/[`Self::run_len`]).
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// True iff the source part's shape tree was empty.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// `O(log n)` lookup by paragraph id
    /// ([`crate::object_id::ObjectId::paragraph_id`]). `None` for any id
    /// not registered by [`Self::build`].
    pub fn get_paragraph(&self, id: ObjectId) -> Option<&'p Paragraph> {
        self.by_paragraph_id.get(&id).copied()
    }

    /// Membership check for a paragraph id, without materializing the
    /// reference.
    pub fn contains_paragraph(&self, id: ObjectId) -> bool {
        self.by_paragraph_id.contains_key(&id)
    }

    /// Total registered paragraphs across every [`ShapeNode::Shape`] this
    /// index's part contains (at every group depth).
    pub fn paragraph_len(&self) -> usize {
        self.by_paragraph_id.len()
    }

    /// `O(log n)` lookup by run id ([`crate::object_id::ObjectId::run_id`],
    /// SPEC-01 §5.1 worked example 2). `None` for any id not registered by
    /// [`Self::build`].
    pub fn get_run(&self, id: ObjectId) -> Option<&'p Run> {
        self.by_run_id.get(&id).copied()
    }

    /// Membership check for a run id, without materializing the
    /// reference.
    pub fn contains_run(&self, id: ObjectId) -> bool {
        self.by_run_id.contains_key(&id)
    }

    /// Total registered runs across every paragraph this index's part
    /// contains.
    pub fn run_len(&self) -> usize {
        self.by_run_id.len()
    }
}

fn walk<'p>(
    nodes: &'p [ShapeNode],
    by_id: &mut BTreeMap<ObjectId, &'p ShapeNode>,
    by_paragraph_id: &mut BTreeMap<ObjectId, &'p Paragraph>,
    by_run_id: &mut BTreeMap<ObjectId, &'p Run>,
) {
    for node in nodes {
        let id = node.id();
        by_id.insert(id, node);
        match node {
            ShapeNode::Shape(shape) | ShapeNode::Connector(shape) => {
                if let Some(body) = &shape.body {
                    for (para_idx, para) in body.paragraphs.iter().enumerate() {
                        // Saturating, not panicking, on the (astronomically
                        // unreachable under DM-REQ-19's 2^22-element
                        // per-part ceiling) chance a position overflows
                        // `u32` -- same posture `rels.rs`'s own
                        // `u32::try_from(sizes.len()).unwrap_or(u32::MAX)`
                        // already takes, since this crate's `clippy.toml`
                        // denies `expect`/`unwrap` on a `Result`/`Option`.
                        let para_idx = u32::try_from(para_idx).unwrap_or(u32::MAX);
                        by_paragraph_id.insert(id.paragraph_id(para_idx), para);
                        for (run_idx, run) in para.runs.iter().enumerate() {
                            let run_idx = u32::try_from(run_idx).unwrap_or(u32::MAX);
                            by_run_id.insert(id.run_id(para_idx, run_idx), run);
                        }
                    }
                }
            }
            ShapeNode::Group(g) => walk(&g.children, by_id, by_paragraph_id, by_run_id),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}
