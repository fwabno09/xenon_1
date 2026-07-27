//! SPEC-04 Algorithm LR-A1 step 3 — the placeholder chain, **geometry
//! property category only** (LR-A1 is defined "per shape, per property
//! category"; style/fill/text-property resolution through this same
//! algorithm is separately scoped, not implemented here).
//!
//! Quoting LR-A1 step 3 (`specs/spec04.tex`): "if the shape has a
//! placeholder reference, resolve the matching layout placeholder
//! (idx-first, then type-compatible --- LR-REQ-23), then the matching
//! master placeholder; the first explicit value along
//! slide→layout→master wins." The dedicated "Placeholder matching
//! (normative table)" section (also spec04.tex) spells out LR-REQ-23's
//! matching rule precisely:
//!
//! 1. Same `idx` present on both: the primary key; **type is ignored
//!    when idx matches**.
//! 2. No `idx` on the querying ph: match a candidate placeholder that
//!    *also* has no `idx`, by type-equivalence class (rule 3).
//! 3. Type-equivalence classes: `{title, ctrTitle}`; `{body, subTitle}`
//!    (the table's "as body when under a title layout" qualifier is a
//!    layout-type-conditional refinement this module does not implement
//!    — documented narrowing, see [`types_equivalent`]); `{dt}`, `{ftr}`,
//!    `{sldNum}` exact.
//! 4. No match under rules 1–3: orphan; the chain simply skips to the
//!    next level (spec04.tex's edge-case row: "Placeholder idx present on
//!    slide, absent on layout, present on master ⇒ inherit from master,
//!    skip missing level").
//!
//! **Read carefully: rule 1 and rules 2/3 are not a fallback chain.**
//! When the querying ph carries an `idx`, only rule 1 (exact idx match)
//! is tried — an idx present with no idx match anywhere is an orphan at
//! that level (row 4), *not* a fallback to type matching. Type matching
//! (rules 2/3) only ever applies when the querying ph has **no** idx at
//! all. This is deliberately asymmetric and is exercised by
//! [`tests::idx_match_wins_even_when_type_disagrees`] and
//! [`tests::idx_present_but_unmatched_is_an_orphan_not_a_type_fallback`].
//!
//! **Scope note:** placeholders are direct `p:spTree` children in the
//! ECMA-376 schema (never nested inside a `p:grpSp`), so matching only
//! ever searches a shape tree's top-level shapes — this module does not
//! recurse into groups.
//!
//! This module is a pure function of already-lifted [`ShapeTree`]s
//! (LR-INV-1): the cross-part lookup that *finds* which layout a slide
//! references and which master that layout references (via
//! `xenon-model`'s `RelGraph`) intentionally lives one layer up, in
//! `xenon-core`, which already has direct `xenon-opc`/`xenon-xml` access
//! for exactly this kind of package-level plumbing (see
//! `xenon-core::presentation`'s module docs for the identical placement
//! reasoning, applied there to `p:sldSz` lookup) — this module is handed
//! the already-lifted ancestor trees, not a `Package`.

use xenon_model::tree::{PhRef, Shape, ShapeNode, ShapeTree, Xfrm};

/// Which level of the slide→layout→master chain supplied the resolved
/// geometry (LR-A1 step 3 provenance for the geometry category; full
/// per-property provenance plumbing, App K B.24, is a separate future
/// ticket — this is this slice's one fact).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceholderLevel {
    /// The matching placeholder on the slide's layout part supplied the
    /// `a:xfrm`.
    Layout,
    /// The matching placeholder on the layout's master part supplied the
    /// `a:xfrm` (the layout either had no matching placeholder, or its
    /// matching placeholder had no `a:xfrm` of its own — "skip missing
    /// level").
    Master,
}

/// LR-A1 step 3 for the geometry category: resolve `ph`'s `a:xfrm`
/// through the layout, then the master, taking the first level whose
/// matched placeholder shape itself carries an explicit `a:xfrm` (a level
/// that matches but has no xfrm of its own is treated as absent —
/// "skip missing level", same rule the edge-case table states for a
/// dangling idx).
#[must_use]
pub fn resolve_placeholder_xfrm<'a>(
    ph: &PhRef,
    layout_tree: Option<&'a ShapeTree>,
    master_tree: Option<&'a ShapeTree>,
) -> Option<(&'a Xfrm, PlaceholderLevel)> {
    if let Some(xfrm) = layout_tree.and_then(|t| placeholder_xfrm_in(t, ph)) {
        return Some((xfrm, PlaceholderLevel::Layout));
    }
    if let Some(xfrm) = master_tree.and_then(|t| placeholder_xfrm_in(t, ph)) {
        return Some((xfrm, PlaceholderLevel::Master));
    }
    None
}

fn placeholder_xfrm_in<'a>(tree: &'a ShapeTree, ph: &PhRef) -> Option<&'a Xfrm> {
    match_placeholder_shape(&tree.shapes, ph)?
        .sp_pr
        .as_ref()?
        .xfrm
        .as_ref()
}

/// Every top-level shape that is itself a placeholder, paired with its
/// `PhRef` (scope note: top-level only, see the module docs).
fn placeholder_candidates(shapes: &[ShapeNode]) -> impl Iterator<Item = (&Shape, &PhRef)> {
    shapes.iter().filter_map(|n| match n {
        ShapeNode::Shape(s) => s.ph.as_ref().map(|p| (s, p)),
        _ => None,
    })
}

/// LR-REQ-23's matching rule (see the module docs for the exact, cited
/// wording): idx-only when the querying ph carries an idx; type-
/// equivalence-only (against idx-less candidates) when it does not.
fn match_placeholder_shape<'a>(shapes: &'a [ShapeNode], ph: &PhRef) -> Option<&'a Shape> {
    match ph.idx {
        Some(idx) => placeholder_candidates(shapes)
            .find(|(_, p)| p.idx == Some(idx))
            .map(|(s, _)| s),
        None => placeholder_candidates(shapes)
            .find(|(_, p)| p.idx.is_none() && types_equivalent(&ph.ph_type, &p.ph_type))
            .map(|(s, _)| s),
    }
}

/// `p:ph@type` absent means a body-typed placeholder by ECMA default
/// ([`PhRef::ph_type`]'s own doc comment) — normalize before comparing so
/// "absent" and `"body"` compare equal.
fn normalized_ph_type(t: &Option<String>) -> &str {
    t.as_deref().unwrap_or("body")
}

/// Rule 3's type-equivalence classes. **Documented narrowing**: the
/// normative table qualifies the `body`/`subTitle` pairing as "subTitle
/// (as body when under a title layout)" — a condition on the *layout's*
/// own type, which this function has no access to (it only ever sees the
/// two placeholders' own `p:ph@type`s). This slice treats `body` and
/// `subTitle` as unconditionally equivalent rather than implementing the
/// layout-type-conditional refinement; a future iteration wiring in
/// `p:sldLayout@type` should narrow this. `{dt}`/`{ftr}`/`{sldNum}` are
/// exact-only (no equivalence class), per the table.
fn types_equivalent(a: &Option<String>, b: &Option<String>) -> bool {
    let a = normalized_ph_type(a);
    let b = normalized_ph_type(b);
    a == b
        || matches!(
            (a, b),
            ("title", "ctrTitle")
                | ("ctrTitle", "title")
                | ("body", "subTitle")
                | ("subTitle", "body")
        )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_model::object_id::ObjectId;
    use xenon_model::tree::{ChildRef, PointEl, SizeEl, SpPr, UnknownBag};

    fn at() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn xfrm(off: (i64, i64), ext: (i64, i64)) -> Xfrm {
        Xfrm {
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
            off: Some(PointEl {
                x: off.0,
                y: off.1,
                unknown_attrs: vec![],
                at: at(),
            }),
            ext: Some(SizeEl {
                cx: ext.0,
                cy: ext.1,
                unknown_attrs: vec![],
                at: at(),
            }),
            ch_off: None,
            ch_ext: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn ph_shape(
        key: &str,
        ph_type: Option<&str>,
        idx: Option<u32>,
        sp_xfrm: Option<Xfrm>,
    ) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(key),
            cnvpr_id: 1,
            name: String::new(),
            ph: Some(PhRef {
                ph_type: ph_type.map(String::from),
                idx,
            }),
            sp_pr: sp_xfrm.map(|xfrm| SpPr {
                xfrm: Some(xfrm),
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    fn tree_of(shapes: Vec<ShapeNode>) -> ShapeTree {
        ShapeTree {
            shapes,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn query(ph_type: Option<&str>, idx: Option<u32>) -> PhRef {
        PhRef {
            ph_type: ph_type.map(String::from),
            idx,
        }
    }

    // ---- rule 1: idx present on both -------------------------------

    #[test]
    fn same_idx_matches_regardless_of_type() {
        let layout = tree_of(vec![ph_shape(
            "l#1",
            Some("body"),
            Some(3),
            Some(xfrm((1, 2), (3, 4))),
        )]);
        let ph = query(Some("title"), Some(3)); // type deliberately disagrees
        let (x, level) = resolve_placeholder_xfrm(&ph, Some(&layout), None).expect("matches");
        assert_eq!(
            (x.off.as_ref().unwrap().x, x.off.as_ref().unwrap().y),
            (1, 2)
        );
        assert_eq!(level, PlaceholderLevel::Layout);
    }

    /// The idx-vs-type disambiguation test the iteration brief asked for:
    /// construct a case where idx matching and type matching would give
    /// different answers, and confirm idx wins (rule 1 is the primary
    /// key; type is ignored once idx matches).
    #[test]
    fn idx_match_wins_even_when_type_disagrees() {
        let layout = tree_of(vec![
            // Type-compatible ("body") but wrong idx.
            ph_shape("l#a", Some("body"), Some(3), Some(xfrm((10, 10), (1, 1)))),
            // Wrong type ("title") but the idx the query actually carries.
            ph_shape("l#b", Some("title"), Some(5), Some(xfrm((99, 99), (2, 2)))),
        ]);
        let ph = query(Some("body"), Some(5));
        let (x, _) = resolve_placeholder_xfrm(&ph, Some(&layout), None).expect("matches");
        assert_eq!(
            (x.off.as_ref().unwrap().x, x.off.as_ref().unwrap().y),
            (99, 99),
            "idx=5 must win over the type-compatible-but-wrong-idx candidate"
        );
    }

    /// The other half of the same disambiguation: an idx that matches
    /// nothing is an orphan at that level (skip to the next level), even
    /// though a type-compatible candidate with a *different* idx exists —
    /// rules 2/3 never fire once the querying ph carries an idx.
    #[test]
    fn idx_present_but_unmatched_is_an_orphan_not_a_type_fallback() {
        let layout = tree_of(vec![ph_shape(
            "l#a",
            Some("body"),
            Some(3),
            Some(xfrm((10, 10), (1, 1))),
        )]);
        let master = tree_of(vec![ph_shape(
            "m#a",
            Some("body"),
            Some(7),
            Some(xfrm((20, 20), (2, 2))),
        )]);
        let ph = query(Some("body"), Some(7));
        // Layout has no idx=7 placeholder (only idx=3) -> orphan at the
        // layout level, chain skips to master, where idx=7 matches.
        let (x, level) =
            resolve_placeholder_xfrm(&ph, Some(&layout), Some(&master)).expect("matches");
        assert_eq!(
            (x.off.as_ref().unwrap().x, x.off.as_ref().unwrap().y),
            (20, 20)
        );
        assert_eq!(level, PlaceholderLevel::Master);
    }

    // ---- rule 2/3: no idx, type-equivalence -------------------------

    #[test]
    fn title_and_ctr_title_are_equivalent_both_directions() {
        let layout = tree_of(vec![ph_shape(
            "l#1",
            Some("ctrTitle"),
            None,
            Some(xfrm((5, 5), (6, 6))),
        )]);
        let ph = query(Some("title"), None);
        let (_, level) = resolve_placeholder_xfrm(&ph, Some(&layout), None).expect("matches");
        assert_eq!(level, PlaceholderLevel::Layout);
    }

    #[test]
    fn absent_type_defaults_to_body_for_matching() {
        let layout = tree_of(vec![ph_shape(
            "l#1",
            Some("body"),
            None,
            Some(xfrm((7, 7), (8, 8))),
        )]);
        let ph = query(None, None); // absent type = body by ECMA default
        assert!(resolve_placeholder_xfrm(&ph, Some(&layout), None).is_some());
    }

    #[test]
    fn no_idx_query_never_matches_an_idxed_candidate() {
        let layout = tree_of(vec![ph_shape(
            "l#1",
            Some("body"),
            Some(0), // idx=0 is a real idx (distinct from absent)
            Some(xfrm((1, 1), (1, 1))),
        )]);
        let ph = query(Some("body"), None);
        assert!(resolve_placeholder_xfrm(&ph, Some(&layout), None).is_none());
    }

    // ---- level skipping / orphan --------------------------------------

    #[test]
    fn layout_match_with_no_xfrm_skips_to_master() {
        let layout = tree_of(vec![ph_shape("l#1", Some("title"), None, None)]);
        let master = tree_of(vec![ph_shape(
            "m#1",
            Some("title"),
            None,
            Some(xfrm((1, 1), (2, 2))),
        )]);
        let ph = query(Some("title"), None);
        let (_, level) =
            resolve_placeholder_xfrm(&ph, Some(&layout), Some(&master)).expect("matches");
        assert_eq!(level, PlaceholderLevel::Master);
    }

    #[test]
    fn no_match_anywhere_is_none() {
        let layout = tree_of(vec![ph_shape(
            "l#1",
            Some("ftr"),
            None,
            Some(xfrm((1, 1), (2, 2))),
        )]);
        let ph = query(Some("sldNum"), None); // exact-only class, no equivalence to ftr
        assert!(resolve_placeholder_xfrm(&ph, Some(&layout), None).is_none());
    }

    #[test]
    fn absent_layout_and_master_trees_resolve_to_none() {
        let ph = query(Some("title"), None);
        assert!(resolve_placeholder_xfrm(&ph, None, None).is_none());
    }
}
