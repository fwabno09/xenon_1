//! `ModelIndex`: id → object lookup (SPEC-01 §5.1 Algorithm DM-A1 step 5,
//! "Register (id → arena slot) in `ModelIndex`"; §13 DM-REQ-20(c), the
//! arena's own "O(1) id → object lookup" clause).
//!
//! **Honest scope of this slice** (DM-REQ-20 has three clauses; only one
//! is addressed here):
//! - **(c) id → object lookup: covered**, for [`ShapeNode`]s only —
//!   [`ModelIndex::build`] walks one [`LiftedPart`]'s shape tree
//!   (recursing through [`crate::tree::GroupShape::children`], the same
//!   traversal every other consumer of this tree already writes, e.g.
//!   `xenon_layout::scene::walk_with_chain`) and registers every node's
//!   [`ShapeNode::id`]. Paragraph/run identities are *not* included: per
//!   §5.1 they are computed (`parent_id.run_id(para, run)`,
//!   [`crate::object_id::ObjectId::run_id`]), not stored anywhere on
//!   [`crate::tree::Paragraph`]/[`crate::tree::Run`] — indexing them
//!   would need either giving those structs a stored id field or
//!   threading paragraph/run position through this walk, both left for a
//!   follow-up so this slice's diff stays focused on the one thing DM-A1
//!   step 5 actually names ("arena slot" — shapes are what this crate
//!   currently arena-indexes at all).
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
use crate::tree::{LiftedPart, ShapeNode};

/// Id → [`ShapeNode`] lookup over one [`LiftedPart`]'s shape tree. See
/// the module doc comment for exactly what is and is not covered.
#[derive(Debug)]
pub struct ModelIndex<'p> {
    by_id: BTreeMap<ObjectId, &'p ShapeNode>,
}

impl<'p> ModelIndex<'p> {
    /// Walk `part`'s shape tree (top-level shapes, then recursively
    /// through every [`ShapeNode::Group`]'s children, document order —
    /// the same traversal DM-A1's own "walk the raw tree in document
    /// order" step takes, just over the already-lifted typed tree
    /// instead of the raw one) and register every node's derived id.
    pub fn build(part: &'p LiftedPart) -> Self {
        let mut by_id = BTreeMap::new();
        walk(&part.tree.shapes, &mut by_id);
        ModelIndex { by_id }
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

    /// Total registered objects (top-level shapes plus every nested
    /// group child, at every depth).
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// True iff the source part's shape tree was empty.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

fn walk<'p>(nodes: &'p [ShapeNode], by_id: &mut BTreeMap<ObjectId, &'p ShapeNode>) {
    for node in nodes {
        by_id.insert(node.id(), node);
        if let ShapeNode::Group(g) = node {
            walk(&g.children, by_id);
        }
    }
}
