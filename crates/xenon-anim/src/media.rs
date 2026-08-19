//! `media_deps[]` collection (AC-REQ-9/AC-REQ-10): the last of the three
//! `p:timing`-carried envelope fields this crate's own top-level doc
//! comment used to list as flatly absent (`"p:transition`, `p:bldLst`,
//! `media_deps` collection, ..."`) -- closed here, for `media_deps`
//! specifically (`p:transition`/`p:bldLst` remain out of scope, unchanged).
//!
//! ## What "the name" is, precisely
//!
//! spec08.tex's own v1.9 node-mapping table (`specs/spec08.tex:73`):
//! `p:audio`/`p:video` -> `media{object_id}` -- "target by ObjectId; media
//! itself per SPEC-17". That `object_id` is [`crate::node::BehaviorNode::
//! target`], already resolved by [`crate::target::resolve_spid`] against
//! the *shape* the media node's own `p:tgtEl/p:spTgt@spid` names (a
//! `p:pic` carrying the play-button icon PowerPoint renders for embedded
//! audio/video) -- **not** the media file itself. The actual media-file
//! reference (`a:videoFile`/`a:audioFile@r:link`, ECMA-376 `CT_VideoFile`/
//! `CT_AudioFile` -- always `r:link`, never `r:embed`, despite the
//! relationship's `Target` typically pointing at an *internal* package
//! part in real-world decks) lives on that **shape**, nested inside
//! `p:nvPicPr/p:nvPr`, not anywhere in the timing tree at all.
//!
//! `xenon-model`'s P0 lift does not type `p:nvPicPr`'s own `p:nvPr`
//! children (SPEC-01's field table names `image_rel`/`image_link` for
//! `p:blipFill/a:blip` only -- a `p:pic`'s *picture* relationship, a
//! different attribute on a different element than a video/audio file's
//! own). `p:nvPicPr` therefore lands wholesale, byte-verbatim, in
//! [`Picture::unknown`](xenon_model::tree::Picture::unknown) (see that
//! field's own doc comment, which names `p:nvPicPr` explicitly among the
//! unmodeled children it captures) -- so this module reaches into that
//! raw byte span with the identical SEC-REQ-2-hardened parser
//! [`crate::raw`] already uses for `p:timing` itself
//! ([`crate::raw::find_element_bytes`]/[`crate::raw::find_child`]/
//! [`crate::raw::attr`], all reused verbatim, no new parsing surface).
//! This is the same "reach into the raw byte span rather than wait for a
//! typed field that doesn't exist" posture this crate's own top-level doc
//! comment already states as its working method for `p:timing`; this
//! module is the second real application of it, one level deeper (into a
//! *shape's* own unknown bag rather than the part root's).
//!
//! ## Why `&[RelEdge]`, not `&RelGraph`
//!
//! Turning an `r:link` relationship id into an OPC part name needs the
//! owning part's own relationship edges -- [`xenon_model::rels::RelGraph`]
//! is the crate's real answer, but it has no public constructor outside
//! `Package::open` (its own `edges: Vec<RelEdge>` field is private, and
//! `rels::build_graph`/`rels::parse_rels_tree` are `pub(crate)` to
//! `xenon-model`), so a `xenon-anim`-side unit test could never build one
//! without a full OPC zip. [`xenon_model::rels::RelEdge`] itself, by
//! contrast, has every field `pub` and derives `Clone` -- a real,
//! independently-constructible value this module's own tests build
//! directly (matching this crate's own established "compile through the
//! real front door, never a hand-rolled mock tree" posture for the parts
//! that *are* reachable that way; `RelGraph`'s own construction barrier is
//! the one place that posture cannot reach, so this module takes the
//! narrowest slice of it that both a real caller and a real test can
//! supply). A real caller ([`xenon_core::engine::Engine::compile_timeline`])
//! passes `package.rel_graph().edges_from(part_name)`, cloned -- the
//! identical edge set a full `&RelGraph` would expose for this one part,
//! just without this crate ever needing to depend on `RelGraph` itself.
//!
//! ## `requires_media_runtime`, precisely
//!
//! spec08.tex \S "Self-contained core reference (v1.9)"
//! (`specs/spec08.tex:124`) names `requires_media_runtime:bool` as an IR
//! envelope field, and \S 8's own prose ties it to `media_deps` with the
//! same trigger: "media triggers $\Rightarrow$ \texttt{requires\_media\_
//! runtime} + \texttt{media\_deps}". Read literally, the trigger is *the
//! presence of a media node*, not *whether this pass could resolve a name
//! for it* -- so [`collect_media_deps`] sets it `true` the moment it visits
//! any `p:audio`/`p:video` behavior at all, even one whose own `p:spTgt`
//! itself never resolves (AC-REQ-2's broken-target case, see
//! [`collect_media_deps`]'s own doc comment on why *that* specific case
//! contributes no name to `media_deps`) -- a deck that authors a broken
//! media trigger still genuinely declares "I have a media trigger", which
//! is exactly what a player-tier consumer needs `requires_media_runtime`
//! to answer honestly.

use crate::diag::Diagnostic;
use crate::node::{BehaviorNode, TimingNode};
use crate::raw;
use xenon_model::object_id::ObjectId;
use xenon_model::rels::{RelEdge, TargetClass};
use xenon_model::tree::{RawTree, ShapeNode, ShapeTree, XmlLimits};

/// Walk the compiled (pre-flatten) timing tree [`crate::node::compile_timing`]
/// produced, find every `p:audio`/`p:video` behavior leaf, and resolve each
/// one's own referenced media part name -- **even a broken one**
/// (spec08.tex's own edge-case table, `specs/spec08.tex:40`: "Media trigger
/// to absent part -> broken-reference; `media_deps` still lists the name").
///
/// Returns `(media_deps, requires_media_runtime)`:
///
/// - `media_deps` is AC-REQ-10-sorted (`specs/spec08.tex:25`,
///   "`media_deps[]` sorted lexicographically") **and deduplicated** -- a
///   documented policy call this slice makes since the spec text names it
///   a dependency list, not a per-trigger event log: two `p:video`
///   elements naming the same underlying media part are one dependency,
///   not two identical entries. Plain `Vec<String>::sort` is exactly
///   "lexicographically" here (byte-wise `Ord` on UTF-8 `String`, the same
///   posture this codebase's AC-INV-1 byte-stability discipline already
///   takes everywhere else it sorts strings).
/// - `requires_media_runtime` is `true` the instant any `p:audio`/
///   `p:video` behavior is visited at all -- see this module's own top doc
///   comment's last section for why that trigger is deliberately wider
///   than "`media_deps` ended up non-empty".
///
/// **What contributes no name at all, and why that's not a silent drop**:
/// a `p:audio`/`p:video` node whose own `p:spTgt@spid` never resolves to
/// any shape (`b.target: None`) has nothing to look a media file up
/// *from* -- there is no shape, so no `p:nvPicPr`, so no `a:videoFile`/
/// `a:audioFile` to read at all. That case is already fully diagnosed by
/// [`crate::node::compile_behavior`]'s own [`Diagnostic::BrokenTarget`]
/// push (AC-REQ-2) at compile time, on the *shape* reference; this pass
/// does not invent a second, redundant diagnostic or a fabricated name for
/// it -- `requires_media_runtime` alone still records that a media trigger
/// was present.
#[must_use]
pub fn collect_media_deps(
    root: &TimingNode,
    shapes: &ShapeTree,
    rels: &[RelEdge],
    limits: &XmlLimits,
    diags: &mut Vec<Diagnostic>,
) -> (Vec<String>, bool) {
    let mut names = Vec::new();
    let mut requires_media_runtime = false;
    walk(
        root,
        shapes,
        rels,
        limits,
        diags,
        &mut names,
        &mut requires_media_runtime,
    );
    names.sort();
    names.dedup();
    (names, requires_media_runtime)
}

fn walk(
    node: &TimingNode,
    shapes: &ShapeTree,
    rels: &[RelEdge],
    limits: &XmlLimits,
    diags: &mut Vec<Diagnostic>,
    names: &mut Vec<String>,
    requires_media_runtime: &mut bool,
) {
    match node {
        TimingNode::Container(c) => {
            for child in &c.children {
                walk(
                    child,
                    shapes,
                    rels,
                    limits,
                    diags,
                    names,
                    requires_media_runtime,
                );
            }
        }
        TimingNode::Behavior(b) if b.element == "audio" || b.element == "video" => {
            *requires_media_runtime = true;
            if let Some(name) = resolve_media_dep(b, shapes, rels, limits, diags) {
                names.push(name);
            }
        }
        TimingNode::Behavior(_) | TimingNode::Unmapped { .. } => {}
    }
}

/// Resolve one `p:audio`/`p:video` behavior's own media dependency name,
/// pushing [`Diagnostic::BrokenMediaReference`] for either broken shape
/// this function can distinguish:
///
/// - the `r:link`/`r:embed` id names no `Relationship` row at all in
///   `rels` -- nothing but the raw id itself is left to report, so that id
///   *is* the name;
/// - the id resolves to a real `RelEdge` whose own class is
///   [`TargetClass::Dangling`] (the row exists, names a `Target`, but that
///   target part is not actually present in the package -- MEDIA-REQ-6's
///   "missing media part" case, `specs/spec17.tex:63`) -- the edge's own
///   `target_raw` (the authored `Target` string, unresolved/unjoined) is
///   the best remaining name, since [`RelEdge::resolved`] is `None` for a
///   dangling edge by construction ([`xenon_model::rels`]'s own
///   `build_graph`, which this module does not and must not reach into --
///   `xenon-model/src/rels.rs` stays untouched).
///
/// A resolvable or cycle-member edge, or an external one, is not broken at
/// all: [`RelEdge::resolved`] (internal) or `target_raw` (external -- an
/// externally-linked media URL is a real, if never-fetched, dependency
/// name per MEDIA-REQ-6, not an error this spec's own AC-REQ-9 names) is
/// the name, no diagnostic pushed.
fn resolve_media_dep(
    b: &BehaviorNode,
    shapes: &ShapeTree,
    rels: &[RelEdge],
    limits: &XmlLimits,
    diags: &mut Vec<Diagnostic>,
) -> Option<String> {
    let target = b.target?;
    let shape = find_shape_by_id(&shapes.shapes, target)?;
    let rid = extract_media_rid(shape, limits)?;
    match rels.iter().find(|e| e.id == rid) {
        Some(edge) => {
            let name = edge
                .resolved
                .clone()
                .unwrap_or_else(|| edge.target_raw.clone());
            if edge.class == TargetClass::Dangling {
                diags.push(Diagnostic::BrokenMediaReference {
                    rid: rid.clone(),
                    name: name.clone(),
                });
            }
            Some(name)
        }
        None => {
            diags.push(Diagnostic::BrokenMediaReference {
                rid: rid.clone(),
                name: rid.clone(),
            });
            Some(rid)
        }
    }
}

/// Find the [`ShapeNode`] whose own derived identity is `target`, walked
/// recursively through group shapes -- the exact mirror of
/// [`crate::target::resolve_spid`]'s own `collect_cnvpr_ids` walk, just
/// matching on [`ShapeNode::id`] directly rather than recomputing
/// [`ObjectId::derive_shape`] by hand: [`ShapeNode::id`] is already that
/// exact value for a shape's *first* occurrence of its own `cNvPr@id`
/// (`xenon_model::lift::Ctx::alloc_id`'s own `count == 0` arm), which is
/// the identical form `resolve_spid` itself always returns regardless of
/// any later duplicate -- so the two stay consistent by construction, not
/// by coincidence.
fn find_shape_by_id(nodes: &[ShapeNode], target: ObjectId) -> Option<&ShapeNode> {
    for node in nodes {
        if node.id() == target {
            return Some(node);
        }
        if let ShapeNode::Group(g) = node {
            if let Some(found) = find_shape_by_id(&g.children, target) {
                return Some(found);
            }
        }
    }
    None
}

/// Mine `shape`'s own `p:nvPicPr/p:nvPr/a:videoFile`(or `a:audioFile`)
/// `@r:link`(or, non-normatively, `@r:embed`) -- see this module's own top
/// doc comment for why this reaches into [`ShapeNode::unknown_bag`]
/// (`p:nvPicPr` is never typed by `xenon-model`'s P0 lift) rather than any
/// typed `xenon-model` field. `None` for every shape kind other than
/// `p:pic` (nothing else even has an `p:nvPicPr`), and for a `p:pic` whose
/// own `p:nvPr` authors neither element (a picture, not a media
/// placeholder -- a real, if unusual, authoring state this function must
/// not fabricate a name for).
fn extract_media_rid(shape: &ShapeNode, limits: &XmlLimits) -> Option<String> {
    let nvpicpr_bytes = raw::find_element_bytes(shape.unknown_bag(), b"nvPicPr", limits)?;
    let tree = RawTree::parse(nvpicpr_bytes, limits).ok()?;
    let root = tree.root_index();
    let nv_pr = raw::find_child(&tree, root, b"nvPr")?;
    let media_el = raw::find_child(&tree, nv_pr, b"videoFile")
        .or_else(|| raw::find_child(&tree, nv_pr, b"audioFile"))?;
    raw::attr(&tree, media_el, b"link").or_else(|| raw::attr(&tree, media_el, b"embed"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::node::compile_timing_bytes;
    use crate::test_support::{lift, slide_xml, PART_NAME};
    use xenon_model::rels::RelMode;
    use xenon_model::tree::XmlLimits;

    /// One `p:pic` shaped like a real embedded-video placeholder:
    /// `p:nvPicPr/p:nvPr/a:videoFile@r:link`, plus the minimal
    /// `p:blipFill`/`p:spPr` real PowerPoint always writes alongside it
    /// (not read by this module at all -- included only so the fixture is
    /// a realistic `p:pic`, not a hand-trimmed shape no real file would
    /// author).
    fn video_pic(cnvpr_id: u32, rid: &str) -> String {
        format!(
            "<p:pic><p:nvPicPr><p:cNvPr id=\"{cnvpr_id}\" name=\"Video {cnvpr_id}\"/>\
             <p:cNvPicPr/><p:nvPr><a:videoFile r:link=\"{rid}\"/></p:nvPr></p:nvPicPr>\
             <p:blipFill><a:blip r:embed=\"rIdBlip\"/><a:stretch><a:fillRect/></a:stretch>\
             </p:blipFill><p:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"100\" cy=\"100\"/>\
             </a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>"
        )
    }

    fn audio_pic(cnvpr_id: u32, rid: &str) -> String {
        format!(
            "<p:pic><p:nvPicPr><p:cNvPr id=\"{cnvpr_id}\" name=\"Audio {cnvpr_id}\"/>\
             <p:cNvPicPr/><p:nvPr><a:audioFile r:link=\"{rid}\"/></p:nvPr></p:nvPicPr>\
             <p:blipFill><a:blip r:embed=\"rIdBlip\"/><a:stretch><a:fillRect/></a:stretch>\
             </p:blipFill><p:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"100\" cy=\"100\"/>\
             </a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>"
        )
    }

    fn video_timing(spid: u32) -> String {
        format!(
            "<p:timing><p:tnLst><p:par><p:cTn id=\"1\"><p:childTnLst>\
             <p:video><p:cMediaNode><p:cTn id=\"2\" dur=\"1000\"/>\
             <p:tgtEl><p:spTgt spid=\"{spid}\"/></p:tgtEl></p:cMediaNode></p:video>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
        )
    }

    fn resolvable_edge(id: &str, target: &str) -> RelEdge {
        RelEdge {
            source: PART_NAME.to_string(),
            id: id.to_string(),
            type_uri: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video"
                .to_string(),
            target_raw: format!("../media/{target}"),
            mode: RelMode::Internal,
            resolved: Some(format!("/ppt/media/{target}")),
            class: TargetClass::Resolvable,
        }
    }

    fn dangling_edge(id: &str, target_raw: &str) -> RelEdge {
        RelEdge {
            source: PART_NAME.to_string(),
            id: id.to_string(),
            type_uri: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/audio"
                .to_string(),
            target_raw: target_raw.to_string(),
            mode: RelMode::Internal,
            resolved: None,
            class: TargetClass::Dangling,
        }
    }

    /// The headline scenario the task itself names: one resolvable video
    /// and one broken audio reference in the same real timing tree, both
    /// surviving into `media_deps`, sorted, deduplicated-by-construction
    /// (only one of each here), with the broken one also producing
    /// [`Diagnostic::BrokenMediaReference`] -- never a silent drop.
    #[test]
    fn media_deps_lists_both_a_resolvable_and_a_broken_reference_sorted() {
        let timing = format!(
            "<p:timing><p:tnLst><p:par><p:cTn id=\"1\"><p:childTnLst>\
             <p:video><p:cMediaNode><p:cTn id=\"2\" dur=\"1000\"/>\
             <p:tgtEl><p:spTgt spid=\"10\"/></p:tgtEl></p:cMediaNode></p:video>\
             <p:audio><p:cMediaNode><p:cTn id=\"3\" dur=\"1000\"/>\
             <p:tgtEl><p:spTgt spid=\"11\"/></p:tgtEl></p:cMediaNode></p:audio>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"
        );
        let sp_tree = format!(
            "{}{}",
            video_pic(10, "rIdVideo"),
            audio_pic(11, "rIdAudioBroken")
        );
        let xml = slide_xml(&sp_tree, &timing);
        let lifted = lift(&xml);
        let mut compile_diags = Vec::new();
        let root = compile_timing_bytes(
            timing.as_bytes(),
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut compile_diags,
        )
        .expect("compiles");
        assert!(
            compile_diags.is_empty(),
            "both spTgts resolve cleanly at compile time: {compile_diags:?}"
        );

        let rels = vec![
            resolvable_edge("rIdVideo", "media1.mp4"),
            dangling_edge("rIdAudioBroken", "../media/media2.mp3"),
        ];
        let mut media_diags = Vec::new();
        let (deps, requires) = collect_media_deps(
            &root,
            &lifted.tree,
            &rels,
            &XmlLimits::default(),
            &mut media_diags,
        );

        assert!(
            requires,
            "two real media triggers -> requires_media_runtime"
        );
        assert_eq!(
            deps,
            vec![
                "../media/media2.mp3".to_string(),
                "/ppt/media/media1.mp4".to_string()
            ],
            "sorted lexicographically -- '.' (0x2E) sorts before '/' (0x2F)"
        );
        assert_eq!(
            media_diags,
            vec![Diagnostic::BrokenMediaReference {
                rid: "rIdAudioBroken".to_string(),
                name: "../media/media2.mp3".to_string(),
            }],
            "exactly one broken-reference-adjacent diagnostic, for the dangling one only"
        );
    }

    /// A `r:link` id with no matching `Relationship` row at all (as
    /// opposed to a row whose own `Target` is dangling) is the *other*
    /// broken shape this module distinguishes -- still not a silent drop:
    /// the raw relationship id itself becomes the reported name.
    #[test]
    fn media_deps_lists_the_raw_rid_when_no_relationship_row_matches_it_at_all() {
        let timing = video_timing(20);
        let xml = slide_xml(&video_pic(20, "rIdNowhere"), &timing);
        let lifted = lift(&xml);
        let mut compile_diags = Vec::new();
        let root = compile_timing_bytes(
            timing.as_bytes(),
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut compile_diags,
        )
        .expect("compiles");

        let mut diags = Vec::new();
        let (deps, requires) =
            collect_media_deps(&root, &lifted.tree, &[], &XmlLimits::default(), &mut diags);
        assert!(requires);
        assert_eq!(deps, vec!["rIdNowhere".to_string()]);
        assert_eq!(
            diags,
            vec![Diagnostic::BrokenMediaReference {
                rid: "rIdNowhere".to_string(),
                name: "rIdNowhere".to_string(),
            }]
        );
    }

    /// AC-REQ-2's own broken-target case (an unresolvable `p:spTgt@spid`)
    /// contributes no `media_deps` name at all -- but `requires_media_
    /// runtime` still flips true, and this pass pushes no *second*,
    /// redundant diagnostic on top of the compile-time `BrokenTarget` one.
    #[test]
    fn a_media_node_with_no_resolvable_target_shape_contributes_no_name_but_still_requires_runtime()
    {
        let timing = video_timing(999);
        let xml = slide_xml("", &timing);
        let lifted = lift(&xml);
        let mut compile_diags = Vec::new();
        let root = compile_timing_bytes(
            timing.as_bytes(),
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut compile_diags,
        )
        .expect("compiles");
        assert_eq!(compile_diags.len(), 1, "the spTgt=999 BrokenTarget push");

        let mut media_diags = Vec::new();
        let (deps, requires) = collect_media_deps(
            &root,
            &lifted.tree,
            &[],
            &XmlLimits::default(),
            &mut media_diags,
        );
        assert!(deps.is_empty(), "no shape to look a media file up from");
        assert!(requires, "a media trigger was still present");
        assert!(
            media_diags.is_empty(),
            "no redundant second diagnostic on top of BrokenTarget: {media_diags:?}"
        );
    }

    /// Two `p:video` elements naming the *same* underlying media part
    /// collapse to one `media_deps` entry -- the documented dedup policy
    /// this module's own top doc comment states.
    #[test]
    fn media_deps_deduplicates_the_same_part_named_by_two_triggers() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\"><p:childTnLst>\
             <p:video><p:cMediaNode><p:cTn id=\"2\" dur=\"1000\"/>\
             <p:tgtEl><p:spTgt spid=\"30\"/></p:tgtEl></p:cMediaNode></p:video>\
             <p:video><p:cMediaNode><p:cTn id=\"3\" dur=\"1000\"/>\
             <p:tgtEl><p:spTgt spid=\"31\"/></p:tgtEl></p:cMediaNode></p:video>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let sp_tree = format!("{}{}", video_pic(30, "rIdA"), video_pic(31, "rIdB"));
        let xml = slide_xml(&sp_tree, timing);
        let lifted = lift(&xml);
        let mut compile_diags = Vec::new();
        let root = compile_timing_bytes(
            timing.as_bytes(),
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut compile_diags,
        )
        .expect("compiles");

        // Both rIdA and rIdB happen to resolve to the identical real part
        // -- e.g. the same clip reused for two triggers on the same
        // slide.
        let rels = vec![
            resolvable_edge("rIdA", "shared.mp4"),
            resolvable_edge("rIdB", "shared.mp4"),
        ];
        let mut diags = Vec::new();
        let (deps, _requires) = collect_media_deps(
            &root,
            &lifted.tree,
            &rels,
            &XmlLimits::default(),
            &mut diags,
        );
        assert_eq!(deps, vec!["/ppt/media/shared.mp4".to_string()]);
    }

    /// A `p:timing` with no media triggers at all: `requires_media_
    /// runtime` stays `false` and `media_deps` stays empty -- the
    /// "nothing to see here" baseline every positive case above is
    /// checked against.
    #[test]
    fn no_media_triggers_means_no_media_deps_and_no_runtime_requirement() {
        let timing = "<p:timing><p:tnLst><p:par><p:cTn id=\"1\"><p:childTnLst>\
             <p:set><p:cBhvr><p:cTn id=\"2\" dur=\"1\"/></p:cBhvr></p:set>\
             </p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>";
        let xml = slide_xml("", timing);
        let lifted = lift(&xml);
        let mut compile_diags = Vec::new();
        let root = compile_timing_bytes(
            timing.as_bytes(),
            PART_NAME,
            &lifted.tree,
            &XmlLimits::default(),
            &mut compile_diags,
        )
        .expect("compiles");

        let mut diags = Vec::new();
        let (deps, requires) =
            collect_media_deps(&root, &lifted.tree, &[], &XmlLimits::default(), &mut diags);
        assert!(deps.is_empty());
        assert!(!requires);
        assert!(diags.is_empty());
    }
}
