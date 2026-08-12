//! SPEC-04 Algorithm LR-A1 step 3 — the placeholder chain. LR-A1 is defined
//! "per shape, per property category"; the matching rule itself (LR-REQ-23)
//! and the slide→layout→master level-walk are identical across every
//! category, so this module factors that shared machinery into one generic
//! function, [`resolve_placeholder_property`], rather than one
//! implementation per category:
//!
//! - [`resolve_placeholder_xfrm`] is the geometry instance (this module's
//!   original, still-narrowest reader — extracts `a:xfrm`).
//! - `xenon-core::theme`'s fill/style-matrix inheritance
//!   (`resolve_slide_fills_with_chain`) is a second instance, added once
//!   fill resolution existed to inherit *from* — it lives one crate up
//!   because the color math (`p:spPr/a:solidFill`, `p:style/a:fillRef`,
//!   theme/clrMap resolution) is `xenon-core`'s, not this crate's, to know
//!   (see this module's "pure function" note below): it supplies its own
//!   per-shape fill-resolution closure to `resolve_placeholder_property`
//!   instead of this module re-implementing a parallel fill-aware lookup.
//! - Any future property category (stroke color via `a:lnRef`, text
//!   styling, …) should do the same: write the category's own per-shape
//!   extraction logic wherever that logic already lives, and drive it
//!   through this one matching/level-walk function.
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
//! **Read carefully: a rule-1 idx miss falls back to type matching at
//! the same level.** When the querying ph carries an `idx`, rule 1
//! (exact idx match) is tried first and wins outright when it lands
//! (type is ignored — [`tests::idx_match_wins_even_when_type_disagrees`]).
//! When *no* candidate at the level carries that idx, the level is not
//! abandoned: matching falls back to rule 3's type-equivalence classes,
//! this time against every candidate **regardless of the candidate's own
//! idx** (rule 2's idx-less-candidate restriction is scoped to idx-less
//! queries, where "absent on both" is itself the shared key). This is
//! LR-A1 step 3's literal "idx-first, then type-compatible" chain, and
//! real PowerPoint output demands it: `Test_Examples/pptx/
//! lo_sd_tdf106638.pptx`'s slide+layout sldNum placeholders carry
//! `idx="10"` with no `a:xfrm` at either level, and the only geometry in
//! the chain sits on the master's sldNum at `idx="4"` — PowerPoint's own
//! 960×720 export renders the "1" at that master geometry (~(912,684)px),
//! reachable only through the type fallback
//! ([`tests::idx_miss_falls_back_to_type_match_lo_sd_tdf106638_sldnum_chain`],
//! plus `xenon-core`'s `render_sldnum_placeholder_fallback_e2e` through
//! the real render path). An earlier revision of this module read the
//! normative table's row 4 as forbidding exactly that fallback
//! ("idx present with no idx match is an orphan, full stop"); the fixture
//! disproved that reading against real PowerPoint renders, the same way
//! the objectDefaults-on-placeholders tier was disproven and flipped
//! (`docs/PROGRESS.md`, hundred-fourteenth run). Row 4 still exists — it
//! now fires only when idx *and* type both find nothing at every level
//! ([`tests::idx_and_type_both_unmatched_is_still_an_orphan`]), and the
//! same-level fallback also means a type-equivalent candidate at the
//! layout level wins before the walk ever consults the master
//! ([`tests::idx_miss_falls_back_to_type_at_the_same_level_before_walking_up`]).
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

/// LR-A1 step 3, generalized past any one property category: resolve
/// `ph`'s matching placeholder shape in `layout_tree` via LR-REQ-23
/// ([`match_placeholder_shape`]), and — if `extract` finds a value on it —
/// return that value at [`PlaceholderLevel::Layout`]; otherwise repeat
/// against `master_tree` at [`PlaceholderLevel::Master`]; otherwise `None`.
/// This is the exact "first explicit value along slide->layout->master
/// wins" walk LR-A1 step 3 specifies, independent of *which* property
/// `extract` reads off the matched shape — a matched placeholder that has
/// no value of its own for that property (`extract` returns `None` on it)
/// is correctly treated as absent at that level ("skip missing level", the
/// same rule the edge-case table states for a dangling idx), letting the
/// walk continue to the next level rather than stopping at a match with
/// nothing to inherit.
#[must_use]
pub fn resolve_placeholder_property<'a, T>(
    ph: &PhRef,
    layout_tree: Option<&'a ShapeTree>,
    master_tree: Option<&'a ShapeTree>,
    mut extract: impl FnMut(&'a Shape) -> Option<T>,
) -> Option<(T, PlaceholderLevel)> {
    if let Some(shape) = layout_tree.and_then(|t| match_placeholder_shape(&t.shapes, ph)) {
        if let Some(value) = extract(shape) {
            return Some((value, PlaceholderLevel::Layout));
        }
    }
    if let Some(shape) = master_tree.and_then(|t| match_placeholder_shape(&t.shapes, ph)) {
        if let Some(value) = extract(shape) {
            return Some((value, PlaceholderLevel::Master));
        }
    }
    None
}

/// LR-A1 step 3 for the geometry category: resolve `ph`'s `a:xfrm`
/// through the layout, then the master, taking the first level whose
/// matched placeholder shape itself carries an explicit `a:xfrm` (a level
/// that matches but has no xfrm of its own is treated as absent —
/// "skip missing level", same rule the edge-case table states for a
/// dangling idx). Now a thin instance of [`resolve_placeholder_property`]
/// rather than its own walk — see the module docs for why the walk itself
/// was factored out.
#[must_use]
pub fn resolve_placeholder_xfrm<'a>(
    ph: &PhRef,
    layout_tree: Option<&'a ShapeTree>,
    master_tree: Option<&'a ShapeTree>,
) -> Option<(&'a Xfrm, PlaceholderLevel)> {
    resolve_placeholder_property(ph, layout_tree, master_tree, |s| {
        s.sp_pr.as_ref()?.xfrm.as_ref()
    })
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
/// wording): idx-first with a same-level type-equivalence fallback (the
/// candidate's own idx ignored) when the querying ph carries an idx —
/// LR-A1 step 3's "idx-first, then type-compatible" — and
/// type-equivalence against idx-less candidates only when it does not.
fn match_placeholder_shape<'a>(shapes: &'a [ShapeNode], ph: &PhRef) -> Option<&'a Shape> {
    match ph.idx {
        Some(idx) => placeholder_candidates(shapes)
            .find(|(_, p)| p.idx == Some(idx))
            .or_else(|| {
                placeholder_candidates(shapes)
                    .find(|(_, p)| types_equivalent(&ph.ph_type, &p.ph_type))
            })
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

    /// The other half of the same disambiguation, **flipped by the
    /// tdf106638 sldNum-geometry fix** (this test originally pinned the
    /// opposite, idx-miss-is-an-orphan reading, which
    /// `Test_Examples/pptx/lo_sd_tdf106638.pptx` disproved against real
    /// PowerPoint output — see
    /// [`idx_miss_falls_back_to_type_match_lo_sd_tdf106638_sldnum_chain`]):
    /// an idx miss at a level falls back to type-equivalence matching *at
    /// that same level* before the walk moves up — LR-A1 step 3's
    /// "idx-first, then type-compatible" is a per-level fallback chain,
    /// not a per-query mode switch. The type-compatible idx=3 candidate
    /// at the layout level therefore wins over the exact-idx match
    /// waiting at the master level.
    #[test]
    fn idx_miss_falls_back_to_type_at_the_same_level_before_walking_up() {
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
        let (x, level) =
            resolve_placeholder_xfrm(&ph, Some(&layout), Some(&master)).expect("matches");
        assert_eq!(
            (x.off.as_ref().unwrap().x, x.off.as_ref().unwrap().y),
            (10, 10),
            "the layout's own type-equivalent candidate must win before \
             the walk ever reaches the master"
        );
        assert_eq!(level, PlaceholderLevel::Layout);
    }

    /// The real-world chain the fallback exists for, reduced to its
    /// exact shape: `Test_Examples/pptx/lo_sd_tdf106638.pptx` slide 1's
    /// slide-number placeholder (the hundred-fourteenth run's flagged
    /// follow-up — "sldNum geometry needs layout-idx-10 → master-idx-4
    /// type-fallback matching"). Slide and layout both author
    /// `p:ph type="sldNum" idx="10"` with no `a:xfrm` anywhere; the
    /// master's sldNum is `idx="4"` and carries the only geometry in the
    /// chain. Exact-idx matching alone finds the layout shape (no xfrm →
    /// skip level) and then *nothing* at the master, dropping geometry
    /// real PowerPoint renders (the "1" at ~(912,684)px in its own
    /// 960×720 export). idx-first-then-type must recover the master's
    /// xfrm: idx=10 misses, the type pass (sldNum ↔ sldNum, exact class)
    /// finds idx=4 regardless of the candidate's own idx.
    #[test]
    fn idx_miss_falls_back_to_type_match_lo_sd_tdf106638_sldnum_chain() {
        let layout = tree_of(vec![ph_shape("l#sldnum", Some("sldNum"), Some(10), None)]);
        let master = tree_of(vec![ph_shape(
            "m#sldnum",
            Some("sldNum"),
            Some(4),
            Some(xfrm((8_688_388, 6_515_100), (258_762, 254_000))),
        )]);
        let ph = query(Some("sldNum"), Some(10));
        let (x, level) = resolve_placeholder_xfrm(&ph, Some(&layout), Some(&master))
            .expect("must inherit the master sldNum's geometry through the type fallback");
        assert_eq!(
            (x.off.as_ref().unwrap().x, x.off.as_ref().unwrap().y),
            (8_688_388, 6_515_100)
        );
        assert_eq!(level, PlaceholderLevel::Master);
    }

    /// Row 4 (orphan) still exists for idx-carrying queries after the
    /// fallback: an idx miss whose type pass *also* finds nothing
    /// type-equivalent (sldNum is an exact-only class — no equivalence
    /// to ftr) skips the level, and a chain that is all misses resolves
    /// to `None` rather than grabbing a type-incompatible candidate.
    #[test]
    fn idx_and_type_both_unmatched_is_still_an_orphan() {
        let layout = tree_of(vec![ph_shape(
            "l#ftr",
            Some("ftr"),
            Some(11),
            Some(xfrm((1, 1), (2, 2))),
        )]);
        let ph = query(Some("sldNum"), Some(10));
        assert!(resolve_placeholder_xfrm(&ph, Some(&layout), None).is_none());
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

    // ---- resolve_placeholder_property: genuinely generic, not just xfrm --

    /// A placeholder shape with a caller-chosen `cnvpr_id`, standing in for
    /// some other per-shape property `resolve_placeholder_xfrm` never
    /// touches -- proving [`resolve_placeholder_property`] is not secretly
    /// specialized to `Xfrm` despite `resolve_placeholder_xfrm` being its
    /// only caller elsewhere in this crate today (`xenon-core::theme`'s
    /// fill inheritance is the other real caller, one crate up, exercised
    /// by that crate's own tests).
    fn ph_shape_with_id(key: &str, ph_type: Option<&str>, idx: Option<u32>, id: u32) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(key),
            cnvpr_id: id,
            name: String::new(),
            ph: Some(PhRef {
                ph_type: ph_type.map(String::from),
                idx,
            }),
            sp_pr: None,
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    #[test]
    fn resolve_placeholder_property_extracts_an_arbitrary_field_not_just_xfrm() {
        let layout = tree_of(vec![ph_shape_with_id("l#1", Some("title"), Some(3), 42)]);
        let ph = query(Some("title"), Some(3));
        let (value, level) =
            resolve_placeholder_property(&ph, Some(&layout), None, |s| Some(s.cnvpr_id))
                .expect("matches");
        assert_eq!(value, 42);
        assert_eq!(level, PlaceholderLevel::Layout);
    }

    #[test]
    fn resolve_placeholder_property_skips_a_level_whose_extract_returns_none() {
        // `cnvpr_id == 0` stands in for "this level's placeholder matched,
        // but has no value of its own for the property being resolved" --
        // exactly the "skip missing level" rule `resolve_placeholder_xfrm`
        // encodes for a missing `a:xfrm`, but here for a property this
        // crate has never heard of.
        let layout = tree_of(vec![ph_shape_with_id("l#1", Some("title"), Some(3), 0)]);
        let master = tree_of(vec![ph_shape_with_id("m#1", Some("title"), Some(3), 7)]);
        let ph = query(Some("title"), Some(3));
        let extract = |s: &Shape| (s.cnvpr_id != 0).then_some(s.cnvpr_id);
        let (value, level) =
            resolve_placeholder_property(&ph, Some(&layout), Some(&master), extract)
                .expect("matches at master");
        assert_eq!(value, 7);
        assert_eq!(level, PlaceholderLevel::Master);
    }
}
