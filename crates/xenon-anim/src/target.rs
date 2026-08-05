//! `p:spTgt@spid` -> `ObjectId` resolution.
//!
//! v1.9 node-mapping table: "targets via `spTgt@spid` through the B.4
//! `cNvPr` identity". AC-REQ-2: an unresolvable target keeps its owning
//! node (never dropped) with a `broken-reference` diagnostic and the
//! target itself `null`/`None`.

use xenon_model::object_id::ObjectId;
use xenon_model::tree::{ShapeNode, ShapeTree};

/// Every `cNvPr@id` authored anywhere in `nodes`, walked recursively
/// through group shapes — a `p:spTgt@spid` can name a shape nested inside
/// a `p:grpSp`, not just a top-level one, and a group shape itself is
/// targetable too (it has its own `cNvPr@id`).
fn collect_cnvpr_ids(nodes: &[ShapeNode], out: &mut Vec<u32>) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => out.push(s.cnvpr_id),
            ShapeNode::Picture(p) => out.push(p.cnvpr_id),
            ShapeNode::GraphicFrame(gf) => out.push(gf.cnvpr_id),
            ShapeNode::Group(g) => {
                out.push(g.cnvpr_id);
                collect_cnvpr_ids(&g.children, out);
            }
        }
    }
}

/// Resolve one `p:spTgt@spid` against `tree` (the slide's own shape
/// tree).
///
/// `Some(id)` when `spid` names a `cNvPr@id` actually present somewhere
/// in the tree (top-level or nested inside a group) — the id returned is
/// [`ObjectId::derive_shape`]'s **first-occurrence** form, even on a
/// slide that happens to carry a duplicate `cNvPr@id` (SPEC-01 §5.1 /
/// B.4's own `:dup<N>` disambiguation for the *second* occurrence is not
/// replayed here — a documented, narrow simplification: an animation
/// targeting a shape whose own id is duplicated within the same slide is
/// a genuine authoring anomaly independent of this simplification, and
/// disambiguating which of the two occurrences an animation *means* would
/// need PowerPoint's own resolution order, not stated anywhere this
/// module's own spec section cites — left for a follow-up slice rather
/// than guessed at here).
///
/// `None` when no shape in the tree carries that id at all (AC-REQ-2's
/// broken-reference case; the caller pushes the diagnostic and keeps the
/// owning node with `target: None`).
#[must_use]
pub fn resolve_spid(part_name: &str, spid: u32, tree: &ShapeTree) -> Option<ObjectId> {
    let mut ids = Vec::new();
    collect_cnvpr_ids(&tree.shapes, &mut ids);
    if ids.contains(&spid) {
        Some(ObjectId::derive_shape(part_name, spid))
    } else {
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::test_support::{lift, slide_xml, PART_NAME};

    fn sp(id: u32) -> String {
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"S{id}\"/><p:cNvSpPr/><p:nvPr/>\
             </p:nvSpPr><p:spPr/></p:sp>"
        )
    }

    #[test]
    fn resolves_a_top_level_shape() {
        let xml = slide_xml(&sp(5), "");
        let lifted = lift(&xml);
        assert_eq!(
            resolve_spid(PART_NAME, 5, &lifted.tree),
            Some(ObjectId::derive_shape(PART_NAME, 5))
        );
    }

    #[test]
    fn unresolvable_spid_is_none() {
        let xml = slide_xml(&sp(5), "");
        let lifted = lift(&xml);
        assert_eq!(resolve_spid(PART_NAME, 999, &lifted.tree), None);
    }

    /// A shape nested two levels inside a group must still resolve — not
    /// just top-level `spTree` children.
    #[test]
    fn resolves_a_shape_nested_inside_a_group() {
        let xml = slide_xml(
            &format!(
                "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"10\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/>\
                 </p:nvGrpSpPr><p:grpSpPr/>{}</p:grpSp>",
                sp(11)
            ),
            "",
        );
        let lifted = lift(&xml);
        // The group itself is targetable...
        assert_eq!(
            resolve_spid(PART_NAME, 10, &lifted.tree),
            Some(ObjectId::derive_shape(PART_NAME, 10))
        );
        // ...and so is its nested child, not just the group's own id.
        assert_eq!(
            resolve_spid(PART_NAME, 11, &lifted.tree),
            Some(ObjectId::derive_shape(PART_NAME, 11))
        );
    }

    /// The id returned must be the *real* B.4 derivation, not merely
    /// "some" non-`None` value — independently recomputed here via the
    /// same [`ObjectId::derive_shape`] the production code calls, on a
    /// different `cnvpr_id`/part name than the other tests use, so a
    /// hard-coded/constant-returning implementation would not pass.
    #[test]
    fn resolved_id_is_exactly_derive_shape_not_some_other_value() {
        let xml = slide_xml(&sp(42), "");
        let lifted = lift(&xml);
        let resolved = resolve_spid(PART_NAME, 42, &lifted.tree).expect("42 resolves");
        assert_eq!(resolved, ObjectId::derive_shape(PART_NAME, 42));
        assert_ne!(
            resolved,
            ObjectId::derive_shape(PART_NAME, 43),
            "must not collapse distinct spids to the same id"
        );
    }

    #[test]
    fn empty_shape_tree_resolves_nothing() {
        let xml = slide_xml("", "");
        let lifted = lift(&xml);
        assert_eq!(resolve_spid(PART_NAME, 1, &lifted.tree), None);
    }
}
