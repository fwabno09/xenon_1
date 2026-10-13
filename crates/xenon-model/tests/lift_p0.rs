//! P0 typed-tree lift suite (SPEC-01 §4/§5/§17, App K B.3/B.4/B.5; plan
//! W3–4 "model lift P0 subset (sp/pic/grpSp, txBody, xfrm); ObjectId;
//! UnknownBag").
//!
//! ObjectId vectors below were computed OUTSIDE the implementation under
//! test (PowerShell / .NET `System.Security.Cryptography.SHA256` over the
//! UTF-8 key strings, first 16 bytes, lowercase hex) so the tests pin the
//! B.4 formula, not whatever the crate happens to compute.
//!
//! Headline pin (the B.5 capture contract driven by the real lift): for
//! every element the lift types, re-emitting its typed children (raw span
//! bytes) merged with its recorded UnknownBag reproduces the element's
//! content region byte-for-byte, across every part of every 00_smoke deck
//! the lift accepts.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use xenon_model::diag::Diagnostic;
use xenon_model::lift::{
    lift_part, MAX_BAG_ENTRIES_PER_OBJECT, MAX_GROUP_DEPTH, MAX_SHAPES_PER_SLIDE,
};
use xenon_model::object_id::ObjectId;
use xenon_model::package::Package;
use xenon_model::tree::{
    AlignKind, AnchorKind, AutofitKind, BulletKind, CapsKind, ChildRef, ColorValue, GroupShape,
    LiftedPart, PctOrPts, Picture, PointEmu, RunKind, Shape, ShapeNode, SizeEmu, StrikeKind,
    TabAlignKind, UnderlineKind, VertKind, WrapKind,
};
use xenon_opc::container::OpcLimits;
use xenon_xml::emit::{emit_children, RawTypedChild, UnknownBag};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree};

// ---------------------------------------------------------------- helpers

fn corpus_deck(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("corpus")
        .join("00_smoke")
        .join(name);
    fs::read(&path).expect("corpus deck exists")
}

fn open(bytes: &[u8]) -> Package {
    Package::open(bytes, &OpcLimits::default(), &XmlLimits::default()).expect("deck opens")
}

fn parse(bytes: &[u8]) -> RawTree {
    RawTree::parse(bytes, &XmlLimits::default()).expect("test XML parses")
}

/// Wrap shape-tree children into a minimal transitional-namespace slide.
fn slide_xml(sp_tree_children: &str) -> Vec<u8> {
    format!(
        concat!(
            "<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ",
            "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" ",
            "xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">",
            "<p:cSld><p:spTree>{}</p:spTree></p:cSld></p:sld>"
        ),
        sp_tree_children
    )
    .into_bytes()
}

fn lift_ok(tree: &RawTree, part: &str, diags: &mut Vec<Diagnostic>) -> LiftedPart {
    lift_part(tree, part, diags)
        .expect("no internal error")
        .expect("part is shape-bearing")
}

/// The element's content region (between start and end tag; empty for the
/// self-closing form) — what typed children + bag must reproduce.
fn content_region(tree: &RawTree, idx: usize) -> &[u8] {
    match &tree.node(idx).kind {
        RawKind::Element {
            start_tag,
            end_tag: Some(end),
            ..
        } => &tree.src()[start_tag.end..end.start],
        _ => &[],
    }
}

/// One emit-identity checkpoint: an element, its typed children (as the
/// model recorded them), and its bag.
struct Checkpoint<'a> {
    element: usize,
    typed: Vec<ChildRef>,
    bag: &'a UnknownBag,
}

fn shape_checkpoints<'a>(node: &'a ShapeNode, out: &mut Vec<Checkpoint<'a>>) {
    match node {
        ShapeNode::Shape(sp) | ShapeNode::Connector(sp) => {
            let mut typed: Vec<ChildRef> = Vec::new();
            if let Some(sp_pr) = &sp.sp_pr {
                typed.push(sp_pr.at);
                sppr_checkpoints(sp_pr, out);
            }
            if let Some(body) = &sp.body {
                typed.push(body.at);
                let mut body_typed: Vec<ChildRef> = Vec::new();
                if let Some(body_pr) = &body.body_pr {
                    body_typed.push(body_pr.at);
                    // body_pr's own typed children: the autofit choice
                    // (`a:prstTxWarp` stays in body_pr's own bag).
                    let mut body_pr_leaves: Vec<ChildRef> = Vec::new();
                    body_pr_leaves.extend(body_pr.autofit.as_ref().map(|a| a.at));
                    body_pr_leaves.sort_by_key(|c| c.ordinal);
                    out.push(Checkpoint {
                        element: body_pr.at.node,
                        typed: body_pr_leaves,
                        bag: &body_pr.unknown,
                    });
                }
                for para in &body.paragraphs {
                    body_typed.push(para.at);
                    let mut para_typed: Vec<ChildRef> = Vec::new();
                    if let Some(props) = &para.props {
                        para_typed.push(props.at);
                        // props's own typed children: spacing/bullet/
                        // tab-stop/color (`a:buClr` typed as of the
                        // ColorSpec slice).
                        let mut props_leaves: Vec<ChildRef> = Vec::new();
                        props_leaves.extend(props.line_spacing.as_ref().map(|s| s.at));
                        props_leaves.extend(props.space_before.as_ref().map(|s| s.at));
                        props_leaves.extend(props.space_after.as_ref().map(|s| s.at));
                        props_leaves.extend(props.bullet.as_ref().map(|b| b.at));
                        props_leaves.extend(props.bullet_size.as_ref().map(|s| s.at));
                        props_leaves.extend(props.bullet_font.as_ref().map(|f| f.at));
                        props_leaves.extend(props.bullet_clr.as_ref().map(|c| c.at));
                        props_leaves.extend(props.tab_lst.as_ref().map(|t| t.at));
                        props_leaves.sort_by_key(|c| c.ordinal);
                        out.push(Checkpoint {
                            element: props.at.node,
                            typed: props_leaves,
                            bag: &props.unknown,
                        });
                    }
                    for run in &para.runs {
                        para_typed.push(run.at);
                        let mut run_typed: Vec<ChildRef> = run.t.into_iter().collect();
                        if let Some(r_pr) = &run.r_pr {
                            run_typed.push(r_pr.at);
                            // r_pr's own typed children: font-face + color
                            // (`a:hlinkClick`'s `@r:id` is mined but the
                            // element itself stays in r_pr's own bag).
                            let mut r_pr_leaves: Vec<ChildRef> = Vec::new();
                            r_pr_leaves.extend(r_pr.latin.as_ref().map(|f| f.at));
                            r_pr_leaves.extend(r_pr.ea.as_ref().map(|f| f.at));
                            r_pr_leaves.extend(r_pr.cs.as_ref().map(|f| f.at));
                            r_pr_leaves.extend(r_pr.color.as_ref().map(|c| c.at));
                            r_pr_leaves.extend(r_pr.highlight.as_ref().map(|c| c.at));
                            r_pr_leaves.sort_by_key(|c| c.ordinal);
                            out.push(Checkpoint {
                                element: r_pr.at.node,
                                typed: r_pr_leaves,
                                bag: &r_pr.unknown,
                            });
                        }
                        run_typed.sort_by_key(|c| c.ordinal);
                        out.push(Checkpoint {
                            element: run.at.node,
                            typed: run_typed,
                            bag: &run.unknown,
                        });
                    }
                    para_typed.sort_by_key(|c| c.ordinal);
                    out.push(Checkpoint {
                        element: para.at.node,
                        typed: para_typed,
                        bag: &para.unknown,
                    });
                }
                body_typed.sort_by_key(|c| c.ordinal);
                out.push(Checkpoint {
                    element: body.at.node,
                    typed: body_typed,
                    bag: &body.unknown,
                });
            }
            typed.sort_by_key(|c| c.ordinal);
            out.push(Checkpoint {
                element: sp.at.node,
                typed,
                bag: &sp.unknown,
            });
        }
        ShapeNode::Picture(pic) => {
            let mut typed: Vec<ChildRef> = Vec::new();
            if let Some(sp_pr) = &pic.sp_pr {
                typed.push(sp_pr.at);
                sppr_checkpoints(sp_pr, out);
            }
            out.push(Checkpoint {
                element: pic.at.node,
                typed,
                bag: &pic.unknown,
            });
        }
        ShapeNode::Group(grp) => {
            let mut typed: Vec<ChildRef> = Vec::new();
            if let Some(pr) = &grp.grp_sp_pr {
                typed.push(pr.at);
                sppr_checkpoints(pr, out);
            }
            for child in &grp.children {
                typed.push(child.at());
                shape_checkpoints(child, out);
            }
            typed.sort_by_key(|c| c.ordinal);
            out.push(Checkpoint {
                element: grp.at.node,
                typed,
                bag: &grp.unknown,
            });
        }
        ShapeNode::GraphicFrame(gf) => {
            let mut typed: Vec<ChildRef> = Vec::new();
            if let Some(xfrm) = &gf.xfrm {
                typed.push(xfrm.at);
                let mut leaves: Vec<ChildRef> = Vec::new();
                leaves.extend(xfrm.off.as_ref().map(|p| p.at));
                leaves.extend(xfrm.ext.as_ref().map(|s| s.at));
                leaves.extend(xfrm.ch_off.as_ref().map(|p| p.at));
                leaves.extend(xfrm.ch_ext.as_ref().map(|s| s.at));
                leaves.sort_by_key(|c| c.ordinal);
                out.push(Checkpoint {
                    element: xfrm.at.node,
                    typed: leaves,
                    bag: &xfrm.unknown,
                });
            }
            out.push(Checkpoint {
                element: gf.at.node,
                typed,
                bag: &gf.unknown,
            });
        }
    }
}

fn sppr_checkpoints<'a>(sp_pr: &'a xenon_model::tree::SpPr, out: &mut Vec<Checkpoint<'a>>) {
    let mut typed: Vec<ChildRef> = Vec::new();
    if let Some(xfrm) = &sp_pr.xfrm {
        typed.push(xfrm.at);
        let mut leaves: Vec<ChildRef> = Vec::new();
        leaves.extend(xfrm.off.as_ref().map(|p| p.at));
        leaves.extend(xfrm.ext.as_ref().map(|s| s.at));
        leaves.extend(xfrm.ch_off.as_ref().map(|p| p.at));
        leaves.extend(xfrm.ch_ext.as_ref().map(|s| s.at));
        leaves.sort_by_key(|c| c.ordinal);
        out.push(Checkpoint {
            element: xfrm.at.node,
            typed: leaves,
            bag: &xfrm.unknown,
        });
    }
    out.push(Checkpoint {
        element: sp_pr.at.node,
        typed,
        bag: &sp_pr.unknown,
    });
}

fn all_checkpoints(lp: &LiftedPart) -> Vec<Checkpoint<'_>> {
    let mut out = Vec::new();
    out.push(Checkpoint {
        element: lp.root_node,
        typed: vec![lp.csld],
        bag: &lp.root_unknown,
    });
    // p:cSld's own typed children: p:spTree always, plus p:bg when this
    // part has one (LiftedPart::bg's own doc comment) -- both must be
    // listed here for the B.5 identity check below to hold at this level;
    // omitting a present p:bg would understate what capture actually
    // claimed as typed, so the merge could never reproduce the original
    // content region (the missing p:bg's own bytes are no longer
    // duplicated in csld_unknown once claimed, so replaying only the bag
    // plus spTree would silently drop them).
    out.push(Checkpoint {
        element: lp.csld.node,
        typed: match lp.bg {
            Some(bg) => vec![bg, lp.tree.at],
            None => vec![lp.tree.at],
        },
        bag: &lp.csld_unknown,
    });
    let mut shape_refs: Vec<ChildRef> = Vec::new();
    for shape in &lp.tree.shapes {
        shape_refs.push(shape.at());
        shape_checkpoints(shape, &mut out);
    }
    out.push(Checkpoint {
        element: lp.tree.at.node,
        typed: shape_refs,
        bag: &lp.tree.unknown,
    });
    out
}

/// Assert the B.5 identity at every checkpoint of a lifted part.
fn assert_emit_identity(tree: &RawTree, lp: &LiftedPart, ctx: &str) {
    for cp in all_checkpoints(lp) {
        let mut typed = cp.typed.clone();
        typed.sort_by_key(|c| c.ordinal);
        let raw: Vec<RawTypedChild> = typed
            .iter()
            .map(|c| RawTypedChild {
                ordinal: Some(c.ordinal),
                bytes: tree.bytes(tree.node(c.node).span).to_vec(),
            })
            .collect();
        let mut got = Vec::new();
        emit_children(&mut got, &raw, cp.bag);
        assert_eq!(
            got.as_slice(),
            content_region(tree, cp.element),
            "content region mismatch at node {} ({ctx})",
            cp.element
        );
    }
}

fn only_shape(lp: &LiftedPart) -> &Shape {
    assert_eq!(lp.tree.shapes.len(), 1, "exactly one shape expected");
    match &lp.tree.shapes[0] {
        ShapeNode::Shape(sp) => sp,
        other => panic!("expected generic shape, got {other:?}"),
    }
}

fn only_picture(lp: &LiftedPart) -> &Picture {
    assert_eq!(lp.tree.shapes.len(), 1, "exactly one shape expected");
    match &lp.tree.shapes[0] {
        ShapeNode::Picture(pic) => pic,
        other => panic!("expected picture, got {other:?}"),
    }
}

fn bag_texts(bag: &UnknownBag) -> Vec<String> {
    bag.entries()
        .iter()
        .map(|e| String::from_utf8_lossy(&e.bytes).into_owned())
        .collect()
}

// ------------------------------------------------------- ObjectId (B.4)

/// SPEC-01 §5.1 worked example 1, vector computed outside the crate.
#[test]
fn object_id_worked_example_1_vector() {
    let id = ObjectId::derive_shape("/ppt/slides/slide3.xml", 5);
    assert_eq!(id.to_hex(), "d27c7f79ae4a3ce24c02b5294545171a");
    assert_eq!(id.to_hex().len(), 32);
    assert_eq!(id.as_bytes()[0], 0xd2);
}

/// Worked example 3 (`:dup1` suffix) and worked example 2 (run keys),
/// vectors computed outside the crate.
#[test]
fn object_id_dup_and_run_key_vectors() {
    let first = ObjectId::derive_shape("/ppt/slides/slide3.xml", 7);
    assert_eq!(first.to_hex(), "2809fee043d1d3aeab4b35aa703ab472");
    let dup = ObjectId::derive_shape_dup("/ppt/slides/slide3.xml", 7, 1);
    assert_eq!(dup.to_hex(), "84a593c1bd2ac96c337f31ab180b88ef");

    // Run key: hex(parent) + ":p0:r2", hashed the same way (§5.1: elements
    // without a cNvPr key off their parent; the parent renders in its
    // canonical 32-lowercase-hex form).
    let parent = ObjectId::derive_shape("/ppt/slides/slide3.xml", 5);
    let run = parent.run_id(0, 2);
    assert_eq!(run.to_hex(), "b35baa71bf2aae9dc8c5c63955b5ac74");
}

/// `ObjectId::paragraph_id`'s own vector (see that method's doc comment
/// for the interpretation this represents — §5.1 only spells out the
/// combined run form verbatim). Same parent as the vector above, so this
/// also cross-checks that dropping the `:r<run_index>` suffix really does
/// change the hash input (and thus the id) rather than coincidentally
/// aliasing the run key; vector computed outside the crate
/// (PowerShell `System.Security.Cryptography.SHA256`, first 16 bytes).
#[test]
fn object_id_paragraph_key_vector() {
    let parent = ObjectId::derive_shape("/ppt/slides/slide3.xml", 5);
    let para0 = parent.paragraph_id(0);
    assert_eq!(para0.to_hex(), "acd4bf639465666ef884a9f7d472b6c7");
    assert_ne!(
        para0.to_hex(),
        parent.run_id(0, 2).to_hex(),
        "paragraph and run keys off the same parent/paragraph index must not collide"
    );
}

/// Field table: ObjectId ordering is byte order of the 128-bit value.
#[test]
fn object_id_ordering_is_byte_order() {
    let a = ObjectId::derive_shape("/ppt/slides/slide3.xml", 5);
    let b = ObjectId::derive_shape("/ppt/slides/slide3.xml", 7);
    assert_eq!(a < b, a.as_bytes() < b.as_bytes());
    assert_eq!(a.to_hex() < b.to_hex(), a < b, "hex order == byte order");
}

// ---------------------------------------------------- corpus lifts (B.3)

/// one-title: every P0 field of the single title shape, and the unmodeled
/// children in their recorded bags.
#[test]
fn one_title_slide_lifts_p0_fields() {
    let pkg = open(&corpus_deck("one-title.pptx"));
    let part = pkg.part("/ppt/slides/slide1.xml").expect("slide part");
    let tree = part.xml(&XmlLimits::default()).expect("slide parses");
    let mut diags = Vec::new();
    let lp = lift_ok(tree, "/ppt/slides/slide1.xml", &mut diags);
    assert!(diags.is_empty(), "clean fixture lifts clean: {diags:?}");
    assert_eq!(lp.part_name, "/ppt/slides/slide1.xml");

    let sp = only_shape(&lp);
    assert_eq!(sp.cnvpr_id, 2);
    assert_eq!(sp.name, "Title 1");
    // Vector computed outside the crate: H("/ppt/slides/slide1.xml#cNvPr:2").
    assert_eq!(sp.id.to_hex(), "5329802510274a490de252469825e827");
    let ph = sp.ph.as_ref().expect("title placeholder");
    assert_eq!(ph.ph_type.as_deref(), Some("title"));
    assert_eq!(ph.idx, None);

    // spPr present, empty: no xfrm (absent => inherit; SPEC-01 §4.3).
    let sp_pr = sp.sp_pr.as_ref().expect("spPr typed");
    assert!(sp_pr.xfrm.is_none());

    // txBody: one paragraph, one text run.
    let body = sp.body.as_ref().expect("txBody typed");
    assert_eq!(body.paragraphs.len(), 1);
    let para = &body.paragraphs[0];
    assert_eq!(para.runs.len(), 1);
    let run = &para.runs[0];
    assert_eq!(run.kind, RunKind::Text);
    assert_eq!(run.text, "Hello Xenon");

    // Unmodeled content sits in the right bags, byte-verbatim.
    let sp_bag = bag_texts(&sp.unknown);
    assert!(
        sp_bag.iter().any(|s| s.contains("<p:nvSpPr>")),
        "nvSpPr preserved in the sp bag: {sp_bag:?}"
    );
    let body_bag = bag_texts(&body.unknown);
    // `<a:bodyPr/>` now lifts typed (SPEC-01 §16's a:bodyPr table): it has
    // no children and no attributes at all, so its (vacuous) trial
    // succeeds and it leaves the body's bag entirely — same transition
    // `a:rPr` made below for the run.
    assert!(
        !body_bag.iter().any(|s| s.contains("<a:bodyPr")),
        "a:bodyPr now lifts typed, not left in the body bag: {body_bag:?}"
    );
    let body_pr = body.body_pr.as_ref().expect("bodyPr typed (no attrs)");
    assert_eq!(body_pr.inset_l, None);
    assert_eq!(body_pr.anchor, None);
    assert_eq!(body_pr.wrap, None);
    assert!(
        body_pr.unknown.is_empty(),
        "no children on this fixture's bodyPr"
    );
    assert!(body_bag.iter().any(|s| s.contains("<a:lstStyle")));
    let para_bag = bag_texts(&para.unknown);
    assert!(para_bag.iter().any(|s| s.contains("<a:endParaRPr")));
    // This fixture's `<a:p>` has no `a:pPr` child at all: `props` stays
    // `None` (absent-vs-empty, not a synthesized empty value).
    assert!(para.props.is_none(), "no a:pPr authored on this fixture");
    // `<a:rPr lang="en-US"/>` now lifts typed (SPEC-01 §16's a:rPr table):
    // it has no children and its one attribute (`@lang`) parses fine, so
    // the trial succeeds and it leaves the run's bag entirely.
    let run_bag = bag_texts(&run.unknown);
    assert!(
        !run_bag.iter().any(|s| s.contains("<a:rPr")),
        "a:rPr now lifts typed, not left in the run bag: {run_bag:?}"
    );
    let r_pr = run.r_pr.as_ref().expect("rPr typed (lang parses)");
    assert_eq!(r_pr.lang.as_deref(), Some("en-US"));
    assert_eq!(r_pr.sz_centipt, None);
    assert_eq!(r_pr.bold, None);
    assert_eq!(r_pr.italic, None);
    assert_eq!(r_pr.underline, None);
    assert_eq!(r_pr.strike, None);
    assert_eq!(r_pr.caps, None);
    assert!(r_pr.unknown.is_empty(), "no children on this fixture's rPr");
}

/// ascii-text: the typed xfrm subset carries the authored EMU integers.
#[test]
fn ascii_text_xfrm_lifts_authored_emu() {
    let pkg = open(&corpus_deck("ascii-text.pptx"));
    let part = pkg.part("/ppt/slides/slide1.xml").expect("slide part");
    let tree = part.xml(&XmlLimits::default()).expect("slide parses");
    let mut diags = Vec::new();
    let lp = lift_ok(tree, "/ppt/slides/slide1.xml", &mut diags);
    let sp = only_shape(&lp);
    let xfrm = sp
        .sp_pr
        .as_ref()
        .and_then(|p| p.xfrm.as_ref())
        .expect("xfrm typed");
    assert_eq!(xfrm.off_emu().x, 914_400);
    assert_eq!(xfrm.off_emu().y, 914_400);
    assert_eq!(xfrm.ext_emu().cx, 6_096_000);
    assert_eq!(xfrm.ext_emu().cy, 1_143_000);
    assert_eq!(xfrm.rot_60kdeg, 0);
    assert!(!xfrm.flip_h && !xfrm.flip_v);
    // prstGeom / noFill are not in the P0 subset: preserved in spPr's bag.
    let sppr_bag = bag_texts(&sp.sp_pr.as_ref().expect("spPr").unknown);
    assert!(sppr_bag.iter().any(|s| s.contains("<a:prstGeom")));
    assert!(sppr_bag.iter().any(|s| s.contains("<a:noFill")));
}

/// The headline: across all four 00_smoke decks, every part the lift
/// accepts satisfies the emit identity at every typed element, and every
/// shape id is unique across the whole deck (DM-A1 postcondition).
#[test]
fn emit_identity_across_all_smoke_decks() {
    let mut lifted_parts = 0usize;
    for deck in [
        "minimal.pptx",
        "one-title.pptx",
        "ascii-text.pptx",
        "three-slides.pptx",
    ] {
        let pkg = open(&corpus_deck(deck));
        let mut deck_ids: Vec<ObjectId> = Vec::new();
        for part in pkg.parts() {
            let Ok(tree) = part.xml(&XmlLimits::default()) else {
                continue; // non-XML parts (none in 00_smoke, but total)
            };
            let mut diags = Vec::new();
            let lifted = lift_part(tree, part.name(), &mut diags).expect("no internal error");
            let Some(lp) = lifted else { continue };
            lifted_parts += 1;
            assert_emit_identity(tree, &lp, &format!("{deck} {}", part.name()));
            collect_ids(&lp.tree.shapes, &mut deck_ids);
        }
        let total = deck_ids.len();
        deck_ids.sort();
        deck_ids.dedup();
        assert_eq!(deck_ids.len(), total, "{deck}: shape ids unique deck-wide");
    }
    // Exactly the shape-bearing parts of the corpus: every slide,
    // layout, and master (3+3+3+5), pinned so a silently skipped part
    // can never pass as coverage.
    assert_eq!(
        lifted_parts, 14,
        "expected all 14 shape-bearing smoke parts to lift"
    );
}

fn collect_ids(shapes: &[ShapeNode], out: &mut Vec<ObjectId>) {
    for s in shapes {
        out.push(s.id());
        if let ShapeNode::Group(g) = s {
            collect_ids(&g.children, out);
        }
    }
}

/// Lift is a pure function of (bytes, part name): two parses, equal ids
/// and equal diagnostics (DM-REQ-2 posture, ids stable across parses).
#[test]
fn lift_is_deterministic_across_parses() {
    let pkg = open(&corpus_deck("one-title.pptx"));
    let part = pkg.part("/ppt/slides/slide1.xml").expect("slide part");
    let bytes = part.bytes().to_vec();
    let run = |bytes: &[u8]| {
        let tree = parse(bytes);
        let mut diags = Vec::new();
        let lp = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
        let mut ids = Vec::new();
        collect_ids(&lp.tree.shapes, &mut ids);
        (ids, diags.len())
    };
    assert_eq!(run(&bytes), run(&bytes));
}

// ------------------------------------------------- synthetic edge cases

/// Attribute-lift table `a:xfrm`: rot/flips typed, unknown attr recorded
/// in order, values verbatim-typed.
#[test]
fn xfrm_attrs_typed_and_unknown_attr_recorded() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"S\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr><a:xfrm rot=\"60000\" flipH=\"1\" weird=\"x\">",
        "<a:off x=\"-100\" y=\"200\"/><a:ext cx=\"300\" cy=\"400\"/>",
        "</a:xfrm></p:spPr></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let xfrm = sp
        .sp_pr
        .as_ref()
        .and_then(|p| p.xfrm.as_ref())
        .expect("xfrm");
    assert_eq!(xfrm.rot_60kdeg, 60_000);
    assert!(xfrm.flip_h);
    assert!(!xfrm.flip_v, "absent flipV defaults false");
    assert_eq!(xfrm.off_emu().x, -100, "negative EMU preserved in model");
    assert_eq!(xfrm.ext_emu().cy, 400);
    assert_eq!(xfrm.unknown_attrs.len(), 1, "weird attr recorded");
    assert_eq!(xfrm.unknown_attrs[0].name, b"weird".to_vec());
    assert_emit_identity(&tree, &lp, "xfrm attrs");
}

// ---------------------------------------------------- a:scene3d camera rot

/// The narrow `a:scene3d/a:camera[prst=orthographicFront][lat=0][lon=0]
/// [rev!=0]` substitution ([`xenon_model::lift`]'s own
/// `scene3d_camera_rot_60kdeg`, private but exercised here through the
/// public `lift_part` surface): fixture bytes are `TextBox 3`'s own exact
/// `p:spPr` from `Test_Examples/pptx/lo_oox_camera-rotation-revolution-
/// nonwps.pptx` slide1 (`rev="5400000"`, no `a:xfrm@rot` of its own). Real
/// PowerPoint (COM-automation PNG export, this fix's own verification)
/// renders that shape's text reading bottom-to-top -- a 90-degree
/// COUNTERCLOCKWISE turn, `-90` degrees in this crate's clockwise-positive
/// convention -- so the qualifying `rev="5400000"` (90 deg) must resolve
/// to exactly `-5_400_000`, not `+5_400_000` (the naive, unnegated
/// reading) and not some normalized-to-`[0, 21_600_000)` positive
/// spelling (`Xfrm::rot_60kdeg` is "as authored", any `i32` — see that
/// field's own doc comment; normalization is `xenon_layout::affine::
/// normalize_rot_60k`'s job downstream, not this lift-time step's).
#[test]
fn scene3d_orthographic_front_qualifying_pattern_supplies_rotation_when_xfrm_has_none() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"TextBox 3\"/><p:cNvSpPr txBox=\"1\"/>",
        "<p:nvPr/></p:nvSpPr><p:spPr>",
        "<a:xfrm><a:off x=\"941033\" y=\"2714802\"/><a:ext cx=\"4438835\" cy=\"369332\"/></a:xfrm>",
        "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/>",
        "<a:scene3d><a:camera prst=\"orthographicFront\"><a:rot lat=\"0\" lon=\"0\" rev=\"5400000\"/>",
        "</a:camera><a:lightRig rig=\"threePt\" dir=\"t\"/></a:scene3d>",
        "</p:spPr></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let sp_pr = sp.sp_pr.as_ref().expect("spPr");
    let xfrm = sp_pr.xfrm.as_ref().expect("xfrm");
    assert_eq!(
        xfrm.rot_60kdeg, -5_400_000,
        "rev=5400000 (90 deg) must resolve to -90 deg (counterclockwise), \
         the empirically measured real-PowerPoint direction, not the naive \
         unnegated +90"
    );
    assert!(!xfrm.flip_h, "scene3d carries no flip signal");
    assert!(!xfrm.flip_v);
    // The a:scene3d element itself is never claimed out of the bag --
    // this is a read-only peek, not a typed field (see
    // `scene3d_camera_rot_60kdeg`'s own doc comment) -- so it must still
    // be present, byte-verbatim, and emit-identity must still hold.
    assert!(
        bag_texts(&sp_pr.unknown)
            .iter()
            .any(|t| t.starts_with("<a:scene3d>")),
        "a:scene3d must stay in SpPr::unknown, byte-verbatim, regardless \
         of this peek finding a qualifying rotation in it"
    );
    assert_emit_identity(&tree, &lp, "scene3d qualifying rotation");
}

/// [`scene3d_orthographic_front_qualifying_pattern_supplies_rotation_when_xfrm_has_none`]'s
/// negative-space sibling: every one of the ways a real `a:scene3d` can
/// fail to qualify (REL-REQ-5 -- "no rotation from this source", never a
/// guess) must leave [`xenon_model::tree::Xfrm::rot_60kdeg`] at its
/// untouched `0`, not some approximated angle. Five sub-cases in one test
/// (each its own bare `p:sp`, same shared assertion) rather than five
/// separate `#[test]` functions -- purely a readability call, since they
/// share every helper call and only the one `scene3d` fragment differs.
#[test]
fn scene3d_non_qualifying_patterns_are_correctly_ignored() {
    let cases: &[(&str, &str)] = &[
        (
            "wrong camera preset (not orthographicFront)",
            concat!(
                "<a:scene3d><a:camera prst=\"isometricLeftUp\">",
                "<a:rot lat=\"0\" lon=\"0\" rev=\"5400000\"/></a:camera></a:scene3d>"
            ),
        ),
        (
            "nonzero lat -- a genuine 3-D tilt, out of scope",
            concat!(
                "<a:scene3d><a:camera prst=\"orthographicFront\">",
                "<a:rot lat=\"600000\" lon=\"0\" rev=\"5400000\"/></a:camera></a:scene3d>"
            ),
        ),
        (
            "nonzero lon -- a genuine 3-D tilt, out of scope",
            concat!(
                "<a:scene3d><a:camera prst=\"orthographicFront\">",
                "<a:rot lat=\"0\" lon=\"600000\" rev=\"5400000\"/></a:camera></a:scene3d>"
            ),
        ),
        (
            "rev=0 -- no revolution authored, nothing to contribute",
            concat!(
                "<a:scene3d><a:camera prst=\"orthographicFront\">",
                "<a:rot lat=\"0\" lon=\"0\" rev=\"0\"/></a:camera></a:scene3d>"
            ),
        ),
        (
            "no a:rot child at all under a:camera",
            "<a:scene3d><a:camera prst=\"orthographicFront\"/></a:scene3d>",
        ),
    ];
    for (label, scene3d_fragment) in cases {
        let xml = slide_xml(&format!(
            concat!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"S\"/><p:cNvSpPr/>",
                "<p:nvPr/></p:nvSpPr><p:spPr>",
                "<a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"100\" cy=\"100\"/></a:xfrm>",
                "{}</p:spPr></p:sp>"
            ),
            scene3d_fragment
        ));
        let tree = parse(&xml);
        let mut diags = Vec::new();
        let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
        let sp = only_shape(&lp);
        let xfrm = sp
            .sp_pr
            .as_ref()
            .and_then(|p| p.xfrm.as_ref())
            .expect("xfrm");
        assert_eq!(
            xfrm.rot_60kdeg, 0,
            "non-qualifying scene3d case [{label}] must leave rot_60kdeg untouched"
        );
        assert_emit_identity(&tree, &lp, label);
    }
}

/// Precedence: an already-nonzero `a:xfrm@rot` always wins outright over
/// a qualifying `a:scene3d` sibling -- the explicit, unambiguous, already-
/// correctly-handled ECMA mechanism is never overridden by a derived
/// approximation of a niche substitute one (see `build_sppr`'s own doc
/// comment for the full reasoning). Not expected to co-occur on any real
/// file this engine has seen, but covered defensively regardless.
#[test]
fn scene3d_never_overrides_an_already_nonzero_xfrm_rot() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"4\" name=\"S\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr><a:xfrm rot=\"1200000\">",
        "<a:off x=\"0\" y=\"0\"/><a:ext cx=\"100\" cy=\"100\"/></a:xfrm>",
        "<a:scene3d><a:camera prst=\"orthographicFront\">",
        "<a:rot lat=\"0\" lon=\"0\" rev=\"5400000\"/></a:camera></a:scene3d>",
        "</p:spPr></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let xfrm = sp
        .sp_pr
        .as_ref()
        .and_then(|p| p.xfrm.as_ref())
        .expect("xfrm");
    assert_eq!(
        xfrm.rot_60kdeg, 1_200_000,
        "the explicit a:xfrm@rot must win outright, unmodified by the \
         qualifying scene3d sibling"
    );
    assert_emit_identity(&tree, &lp, "xfrm rot wins over scene3d");
}

/// A group's own `p:grpSpPr` is deliberately never scanned for this
/// substitution ([`build_sppr`]'s own `allow_scene3d_rotation: false` for
/// its one `p:grpSpPr` caller) -- this fix was only ever verified against
/// real `p:sp` shapes, and silently rotating a group here would risk
/// surprising a caller of `crate::edit`'s own ungroup primitive (see
/// `build_sppr`'s own doc comment). A qualifying `a:scene3d` directly
/// under `p:grpSpPr` must leave the group's own rotation at `0`.
#[test]
fn scene3d_under_group_grpsppr_is_never_scanned() {
    let xml = slide_xml(concat!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"10\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/>",
        "</p:nvGrpSpPr><p:grpSpPr><a:xfrm>",
        "<a:off x=\"0\" y=\"0\"/><a:ext cx=\"100\" cy=\"100\"/>",
        "<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"100\" cy=\"100\"/></a:xfrm>",
        "<a:scene3d><a:camera prst=\"orthographicFront\">",
        "<a:rot lat=\"0\" lon=\"0\" rev=\"5400000\"/></a:camera></a:scene3d>",
        "</p:grpSpPr>",
        "<p:sp><p:nvSpPr><p:cNvPr id=\"11\" name=\"C\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/></p:sp></p:grpSp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert_eq!(lp.tree.shapes.len(), 1);
    let grp = match &lp.tree.shapes[0] {
        ShapeNode::Group(g) => g,
        other => panic!("expected group, got {other:?}"),
    };
    let xfrm = grp
        .grp_sp_pr
        .as_ref()
        .and_then(|p| p.xfrm.as_ref())
        .expect("group xfrm");
    assert_eq!(
        xfrm.rot_60kdeg, 0,
        "a qualifying scene3d directly under p:grpSpPr must never be scanned"
    );
    assert_emit_identity(&tree, &lp, "scene3d under grpSpPr ignored");
}

/// Group lift: child coordinate space (chOff/chExt) typed, nested shape
/// lifted with its own part-scoped id.
#[test]
fn group_child_space_and_nested_ids() {
    let xml = slide_xml(concat!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"10\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/>",
        "</p:nvGrpSpPr><p:grpSpPr><a:xfrm>",
        "<a:off x=\"1000000\" y=\"1000000\"/><a:ext cx=\"4000000\" cy=\"2000000\"/>",
        "<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"2000000\" cy=\"1000000\"/>",
        "</a:xfrm></p:grpSpPr>",
        "<p:sp><p:nvSpPr><p:cNvPr id=\"11\" name=\"C\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/></p:sp></p:grpSp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert_eq!(lp.tree.shapes.len(), 1);
    let grp = match &lp.tree.shapes[0] {
        ShapeNode::Group(g) => g,
        other => panic!("expected group, got {other:?}"),
    };
    assert_eq!(grp.cnvpr_id, 10);
    assert_eq!(grp.id, ObjectId::derive_shape("/ppt/slides/slideX.xml", 10));
    let xfrm = grp
        .grp_sp_pr
        .as_ref()
        .and_then(|p| p.xfrm.as_ref())
        .expect("group xfrm");
    let ch_off = xfrm.ch_off.as_ref().expect("chOff typed");
    let ch_ext = xfrm.ch_ext.as_ref().expect("chExt typed");
    assert_eq!((ch_off.x, ch_off.y), (0, 0));
    assert_eq!((ch_ext.cx, ch_ext.cy), (2_000_000, 1_000_000));
    assert_eq!(grp.children.len(), 1);
    match &grp.children[0] {
        ShapeNode::Shape(c) => {
            assert_eq!(c.cnvpr_id, 11);
            assert_eq!(c.id, ObjectId::derive_shape("/ppt/slides/slideX.xml", 11));
        }
        other => panic!("expected nested sp, got {other:?}"),
    }
    assert_emit_identity(&tree, &lp, "group");
}

/// `p:cxnSp` lift: built as a [`ShapeNode::Connector`] wrapping a plain
/// [`Shape`] (SPEC-01 §17's own reference listing), mirroring
/// [`build_pic`]-style mining (`cNvPr`/`p:ph` out of `p:nvCxnSpPr`, `p:spPr`
/// typed) rather than [`build_sp`]'s (no `p:txBody` at all — `body` is
/// always `None`, never a special case for the caller). Fixture shape
/// (rot/flipH `a:xfrm`, `bentConnector5` `prstGeom`, `a:stCxn`/`a:endCxn`
/// connection anchors, `p:ph`) mirrors a real found file byte-for-byte
/// (`lo_oox_connectorConnection.pptx` slide1's own "Connector: Elbow 6",
/// hand-verified against the fixture's raw bytes; the `p:ph` here is this
/// test's own addition, not present on that real shape, to also exercise
/// placeholder mining on a connector).
#[test]
fn cxnsp_lifts_as_connector_with_ph_and_own_xfrm() {
    let xml = slide_xml(concat!(
        "<p:cxnSp><p:nvCxnSpPr>",
        "<p:cNvPr id=\"7\" name=\"Connector: Elbow 6\"/>",
        "<p:cNvCxnSpPr><a:cxnSpLocks/><a:stCxn id=\"8\" idx=\"0\"/>",
        "<a:endCxn id=\"9\" idx=\"2\"/></p:cNvCxnSpPr>",
        "<p:nvPr><p:ph type=\"body\" idx=\"3\"/></p:nvPr>",
        "</p:nvCxnSpPr>",
        "<p:spPr><a:xfrm rot=\"16200000\" flipH=\"1\">",
        "<a:off x=\"4788764\" y=\"1292439\"/><a:ext cx=\"2179467\" cy=\"3784849\"/>",
        "</a:xfrm><a:prstGeom prst=\"bentConnector5\"><a:avLst/></a:prstGeom>",
        "<a:ln><a:tailEnd type=\"triangle\"/></a:ln></p:spPr>",
        "<p:style><a:lnRef idx=\"2\"><a:schemeClr val=\"accent1\"/></a:lnRef></p:style>",
        "</p:cxnSp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert_eq!(
        lp.tree.shapes.len(),
        1,
        "the cxnSp lifts, not left in the bag"
    );
    let cxn = match &lp.tree.shapes[0] {
        ShapeNode::Connector(c) => c,
        other => panic!("expected Connector, got {other:?}"),
    };
    assert_eq!(cxn.cnvpr_id, 7, "authored cNvPr@id verbatim");
    assert_eq!(cxn.name, "Connector: Elbow 6");
    assert_eq!(
        cxn.id,
        ObjectId::derive_shape("/ppt/slides/slideX.xml", 7),
        "same B.4 derivation every other shape kind uses"
    );
    assert_eq!(
        cxn.ph.as_ref().map(|p| (p.ph_type.clone(), p.idx)),
        Some((Some(String::from("body")), Some(3))),
        "p:ph mines identically to a p:sp's"
    );
    assert!(
        cxn.body.is_none(),
        "a real CT_Connector has no p:txBody at all -- always None, not just absent-this-fixture"
    );
    let xfrm = cxn
        .sp_pr
        .as_ref()
        .and_then(|p| p.xfrm.as_ref())
        .expect("a:xfrm typed");
    assert_eq!(xfrm.rot_60kdeg, 16_200_000);
    assert!(xfrm.flip_h);
    assert!(!xfrm.flip_v);
    assert_eq!(
        xfrm.off_emu(),
        PointEmu {
            x: 4_788_764,
            y: 1_292_439
        }
    );
    assert_eq!(
        xfrm.ext_emu(),
        SizeEmu {
            cx: 2_179_467,
            cy: 3_784_849
        }
    );
    // a:prstGeom/a:ln/p:style are not in the P0 subset -- they stay in
    // spPr's own bag, same as for a p:sp.
    let sp_pr_bag = bag_texts(&cxn.sp_pr.as_ref().unwrap().unknown);
    assert!(sp_pr_bag.iter().any(|s| s.starts_with("<a:prstGeom")));
    assert!(sp_pr_bag.iter().any(|s| s.starts_with("<a:ln>")));
    // p:cNvCxnSpPr's own stCxn/endCxn connection anchors have no typed
    // representation at all (no SPEC-01 field-table row names them) --
    // preserved wholesale in the shape's own bag alongside p:style.
    let bag = bag_texts(&cxn.unknown);
    assert!(bag.iter().any(|s| s.contains("cNvCxnSpPr")));
    assert!(bag.iter().any(|s| s.starts_with("<p:style>")));
    assert_emit_identity(&tree, &lp, "cxnSp");
}

/// Worked example 3, end to end: duplicate cNvPr ids within one part —
/// first keeps the id, second gets `:dup1`, `duplicate-id` diagnostic,
/// both authored ids stay verbatim on the nodes.
#[test]
fn duplicate_cnvpr_ids_get_dup_suffix_and_diag() {
    let sp = |name: &str| {
        format!(
            concat!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"7\" name=\"{}\"/><p:cNvSpPr/><p:nvPr/>",
                "</p:nvSpPr><p:spPr/></p:sp>"
            ),
            name
        )
    };
    let xml = slide_xml(&format!("{}{}", sp("A"), sp("B")));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slide3.xml", &mut diags);
    assert_eq!(lp.tree.shapes.len(), 2);
    let ids: Vec<String> = lp.tree.shapes.iter().map(|s| s.id().to_hex()).collect();
    assert_eq!(
        ids,
        vec![
            String::from("2809fee043d1d3aeab4b35aa703ab472"),
            String::from("84a593c1bd2ac96c337f31ab180b88ef"),
        ],
        "first keeps the key, second takes :dup1 (external vectors)"
    );
    for s in &lp.tree.shapes {
        match s {
            ShapeNode::Shape(sp) => assert_eq!(sp.cnvpr_id, 7, "authored id verbatim"),
            other => panic!("expected sp, got {other:?}"),
        }
    }
    assert!(
        diags
            .iter()
            .any(|d| matches!(d, Diagnostic::DuplicateId { cnvpr_id: 7, .. })),
        "duplicate-id diagnostic: {diags:?}"
    );
    assert_emit_identity(&tree, &lp, "dup ids");
}

/// `p:oleObj@spid` is read through the markup-compatibility wrapper
/// PowerPoint really writes it in.
///
/// The markup below is `Test_Examples/pptx/poi_bug54570.pptx`'s own
/// `p:graphicFrame`, trimmed to the elements that matter: PowerPoint
/// wraps `p:oleObj` in `mc:AlternateContent/mc:Choice[@Requires="v"]`
/// whenever the OLE frame carries a legacy VML preview, and puts an
/// `mc:Fallback` beside it. **Only the wrapped `mc:Choice` copy carries
/// `spid`** — the `mc:Fallback` copy in that real file has none — so a
/// reader that looks only at `a:graphicData`'s direct children comes away
/// with `ole_spid: None` and can never resolve the frame's `vmlDrawing`
/// preview. That is not hypothetical: it is why that fixture's embedded
/// Excel chart painted a placeholder grid rather than its `image1.emf`.
///
/// Both forms are pinned here — the direct child (already supported) and
/// the wrapped one — so neither can regress into the other's behavior.
#[test]
fn ole_spid_is_read_whether_or_not_powerpoint_wrapped_it_in_alternate_content() {
    let frame = |ole: &str| {
        format!(
            concat!(
                "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"4\" name=\"Object 3\"/>",
                "<p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>",
                "<p:xfrm><a:off x=\"1262063\" y=\"1049338\"/>",
                "<a:ext cx=\"8793162\" cy=\"4756150\"/></p:xfrm>",
                "<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/",
                "presentationml/2006/ole\">{}</a:graphicData></a:graphic></p:graphicFrame>"
            ),
            ole
        )
    };
    let spid_of = |xml: Vec<u8>| {
        let tree = parse(&xml);
        let mut diags = Vec::new();
        let lp = lift_ok(&tree, "/ppt/slides/slide1.xml", &mut diags);
        match &lp.tree.shapes[0] {
            ShapeNode::GraphicFrame(gf) => gf.ole_spid.clone(),
            other => panic!("expected a GraphicFrame, got {other:?}"),
        }
    };

    // The plain, unwrapped form -- unchanged behavior.
    let bare = slide_xml(&frame(
        "<p:oleObj spid=\"_x0000_s1026\" name=\"Worksheet\" r:id=\"rId3\"/>",
    ));
    assert_eq!(
        spid_of(bare).as_deref(),
        Some("_x0000_s1026"),
        "a p:oleObj directly under a:graphicData must still be read"
    );

    // The wrapped form, exactly as poi_bug54570.pptx authors it: the
    // `mc:Choice` copy carries `spid`, the `mc:Fallback` copy does not.
    let wrapped = slide_xml(&frame(concat!(
        "<mc:AlternateContent ",
        "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
        "<mc:Choice xmlns:v=\"urn:schemas-microsoft-com:vml\" Requires=\"v\">",
        "<p:oleObj spid=\"_x0000_s1026\" name=\"Worksheet\" r:id=\"rId3\"/>",
        "</mc:Choice>",
        "<mc:Fallback><p:oleObj name=\"Worksheet\" r:id=\"rId3\"/></mc:Fallback>",
        "</mc:AlternateContent>"
    )));
    assert_eq!(
        spid_of(wrapped).as_deref(),
        Some("_x0000_s1026"),
        "the mc:AlternateContent-wrapped p:oleObj is the form PowerPoint \
         actually writes for a VML-previewed OLE frame; missing it means \
         the frame's preview image can never be resolved"
    );

    // A graphic frame with no p:oleObj anywhere still reports None --
    // this widening must not invent a spid for every graphic frame.
    let none = slide_xml(&frame("<a:tbl/>"));
    assert_eq!(
        spid_of(none),
        None,
        "a non-OLE graphicData must not acquire an ole_spid"
    );
}

/// Same-local-name elements from a foreign namespace stay in the spTree
/// bag, byte-verbatim; the lift types only what it can own (DM-REQ-8:
/// survival never depends on subset membership). `p:cxnSp` and
/// `p:graphicFrame` are **not** out-of-subset any more (joined as
/// [`ShapeNode::Connector`]/[`ShapeNode::GraphicFrame`] respectively) —
/// this test's own fixture carries one of each specifically to pin that
/// both now lift alongside the real `p:sp`, not to assert either stays
/// bagged. This fixture's `p:graphicFrame` has neither its own `p:xfrm`
/// nor an `a:graphic` at all (an anomalous but not fatal input — ECMA
/// marks both required) — it still lifts, framed, with `xfrm: None` and
/// `graphic_ref: None`, an `invalid-value` diagnostic recording the
/// missing `a:graphic/a:graphicData@uri` (the lift table marks it
/// required; xfrm gets no diagnostic here since it is *absent*, not
/// present-but-unparseable — [`build_graphic_frame`]'s own diagnostic only
/// fires on the latter, mirroring [`build_sppr`]'s identical posture).
#[test]
fn unknown_kinds_and_foreign_namespace_stay_in_bag() {
    let xml = slide_xml(concat!(
        "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"20\" name=\"\"/><p:cNvCxnSpPr/><p:nvPr/>",
        "</p:nvCxnSpPr><p:spPr/></p:cxnSp>",
        "<x:sp xmlns:x=\"http://example.com/not-pml\"><x:nvSpPr/></x:sp>",
        "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"21\" name=\"\"/>",
        "<p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr></p:graphicFrame>",
        "<p:sp><p:nvSpPr><p:cNvPr id=\"22\" name=\"real\"/><p:cNvSpPr/><p:nvPr/>",
        "</p:nvSpPr><p:spPr/></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert_eq!(
        lp.tree.shapes.len(),
        3,
        "the p:cxnSp, the p:graphicFrame, and the p:sp all lift in P0; \
         only the foreign-ns sp does not"
    );
    match &lp.tree.shapes[0] {
        ShapeNode::Connector(c) => assert_eq!(c.cnvpr_id, 20),
        other => panic!("expected the cxnSp to lift as a Connector, got {other:?}"),
    }
    match &lp.tree.shapes[1] {
        ShapeNode::GraphicFrame(gf) => {
            assert_eq!(gf.cnvpr_id, 21);
            assert!(gf.xfrm.is_none(), "no p:xfrm in this fixture");
            assert!(gf.graphic_ref.is_none(), "no a:graphic in this fixture");
        }
        other => panic!("expected the graphicFrame to lift as a GraphicFrame, got {other:?}"),
    }
    match &lp.tree.shapes[2] {
        ShapeNode::Shape(s) => assert_eq!(s.cnvpr_id, 22),
        other => panic!("expected the plain sp to lift as a Shape, got {other:?}"),
    }
    let bag = bag_texts(&lp.tree.unknown);
    assert!(
        !bag.iter().any(|s| s.starts_with("<p:cxnSp>")),
        "p:cxnSp is typed now, not bagged: {bag:?}"
    );
    assert!(
        !bag.iter().any(|s| s.starts_with("<p:graphicFrame>")),
        "p:graphicFrame is typed now, not bagged: {bag:?}"
    );
    assert!(
        bag.iter().any(|s| s.starts_with("<x:sp ")),
        "foreign-namespace sp is NOT typed: {bag:?}"
    );
    assert!(
        diags.iter().any(|d| matches!(
            d,
            Diagnostic::InvalidValue { detail }
                if detail.contains("graphicFrame without a parseable")
        )),
        "missing a:graphic/a:graphicData@uri should be diagnosed: {diags:?}"
    );
    assert_emit_identity(&tree, &lp, "unknown kinds");
}

/// IO-REQ-19 read posture: ISO Strict namespace URIs lift identically.
#[test]
fn strict_namespace_slide_lifts() {
    let xml: Vec<u8> = concat!(
        "<p:sld xmlns:a=\"http://purl.oclc.org/ooxml/drawingml/main\" ",
        "xmlns:p=\"http://purl.oclc.org/ooxml/presentationml/main\">",
        "<p:cSld><p:spTree>",
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"T\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>Strict</a:t></a:r></a:p></p:txBody>",
        "</p:sp></p:spTree></p:cSld></p:sld>"
    )
    .as_bytes()
    .to_vec();
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideS.xml", &mut diags);
    let sp = only_shape(&lp);
    let body = sp.body.as_ref().expect("strict txBody typed");
    assert_eq!(body.paragraphs[0].runs[0].text, "Strict");
    assert_emit_identity(&tree, &lp, "strict ns");
}

/// A run whose `a:t` carries structured children (here: a comment) cannot
/// be typed without loss — the whole run stays in the paragraph's bag with
/// a diagnostic, and the identity still holds (zero-silent-loss posture).
/// A shape without a parseable cNvPr id does the same at shape level.
#[test]
fn unliftable_run_and_shape_fall_back_to_bags() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/>",
        "<a:p><a:r><a:t>ok</a:t></a:r><a:r><a:t>bad<!--x--></a:t></a:r></a:p>",
        "</p:txBody></p:sp>",
        "<p:sp><p:nvSpPr><p:cNvPr name=\"no id\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert_eq!(lp.tree.shapes.len(), 1, "id-less sp is not typed");
    let bag = bag_texts(&lp.tree.unknown);
    assert!(bag.iter().any(|s| s.contains("no id")));

    let sp = only_shape(&lp);
    let para = &sp.body.as_ref().expect("body").paragraphs[0];
    assert_eq!(para.runs.len(), 1, "the structured-t run is not typed");
    assert_eq!(para.runs[0].text, "ok");
    let para_bag = bag_texts(&para.unknown);
    assert!(para_bag.iter().any(|s| s.contains("bad<!--x-->")));
    assert!(
        diags
            .iter()
            .any(|d| matches!(d, Diagnostic::InvalidValue { .. })),
        "invalid-value diagnostics recorded: {diags:?}"
    );
    assert_emit_identity(&tree, &lp, "unliftable run");
}

/// B.3 rows `a:fld` / `a:br`: field runs keep the cached text + verbatim
/// GUID + type; breaks are run-position nodes with no text.
#[test]
fn field_and_break_runs_lift() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"5\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p>",
        "<a:fld id=\"{5AC53BD0-0000-0000-0000-000000000000}\" type=\"slidenum\">",
        "<a:t>4</a:t></a:fld>",
        "<a:br/><a:r><a:t>x</a:t></a:r>",
        "</a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let runs = &sp.body.as_ref().expect("body").paragraphs[0].runs;
    assert_eq!(runs.len(), 3);
    match &runs[0].kind {
        RunKind::Field { ftype, guid } => {
            assert_eq!(ftype.as_deref(), Some("slidenum"));
            assert_eq!(guid, "{5AC53BD0-0000-0000-0000-000000000000}");
        }
        other => panic!("expected field run, got {other:?}"),
    }
    assert_eq!(runs[0].text, "4", "field renders the cached text");
    assert_eq!(runs[1].kind, RunKind::LineBreak);
    assert_eq!(runs[1].text, "");
    assert_eq!(runs[2].kind, RunKind::Text);
    assert_eq!(runs[2].text, "x");
    assert_emit_identity(&tree, &lp, "fld/br");
}

/// The exact real-world pattern `Test_Examples/pptx/
/// poi_ae.ac.uaeu.faculty_nafaachbili_GeomLec1.pptx` slide1's title
/// authors, `a:r`/`a:br`/`a:r` in one paragraph (`<a:r>Math 260</a:r>
/// <a:br><a:rPr b="1"/></a:br><a:r>Foundations of Geometry</a:r>`),
/// hand-verified directly against the real file's raw XML -- a forced
/// line break sitting strictly between two ordinary text runs, not paired
/// with an `a:fld` like the test above. Pins the exact run count/kind/text
/// sequence `xenon_core::text::resolve_paragraph_text_runs` depends on to
/// flag the middle run as a hard break rather than silently concatenating
/// all three.
#[test]
fn run_break_run_lifts_with_a_hard_break_strictly_between_two_text_runs() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"7\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p>",
        "<a:r><a:rPr b=\"1\"/><a:t>Math 260</a:t></a:r>",
        "<a:br><a:rPr b=\"1\"/></a:br>",
        "<a:r><a:rPr b=\"1\"/><a:t>Foundations of Geometry</a:t></a:r>",
        "</a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let runs = &sp.body.as_ref().expect("body").paragraphs[0].runs;
    assert_eq!(runs.len(), 3, "text/break/text -- none merged, none dropped");
    assert_eq!(runs[0].kind, RunKind::Text);
    assert_eq!(runs[0].text, "Math 260");
    assert_eq!(
        runs[1].kind,
        RunKind::LineBreak,
        "the middle run is a real forced line break, not another text run"
    );
    assert_eq!(runs[1].text, "", "a:br never carries a character");
    assert!(
        runs[1].r_pr.is_some(),
        "the break's own a:rPr (formatting for text typed after it, ECMA's \
         a:endParaRPr convention) must not be dropped"
    );
    assert_eq!(runs[2].kind, RunKind::Text);
    assert_eq!(runs[2].text, "Foundations of Geometry");
    assert_emit_identity(&tree, &lp, "r/br/r");
}

/// SPEC-01 TextBody invariants: `Run.text` is the decoded content —
/// references resolved, never re-normalized.
#[test]
fn text_refs_decode_in_run_text() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"6\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p><a:r>",
        "<a:t>A&amp;B &#x41;</a:t>",
        "</a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    assert_eq!(
        sp.body.as_ref().expect("body").paragraphs[0].runs[0].text,
        "A&B A"
    );
    assert_emit_identity(&tree, &lp, "refs");
}

/// SPEC-01 §16 `a:rPr` table: every modeled scalar attribute lifts typed
/// when present and parseable, an unmodeled attribute (`dirty`, real
/// ECMA-376 vocabulary this slice doesn't type) stays in `unknown_attrs`,
/// and the emit-identity checkpoint still reproduces the run's content
/// region byte-for-byte with `a:rPr` now a typed sibling of `a:t` rather
/// than bag content.
#[test]
fn run_props_lifts_every_scalar_field_when_all_present() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"7\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p><a:r>",
        "<a:rPr sz=\"1234\" b=\"1\" i=\"0\" u=\"dbl\" strike=\"sngStrike\" spc=\"-50\" \
         baseline=\"30000\" cap=\"all\" lang=\"en-US\" altLang=\"fr-FR\" dirty=\"0\"/>",
        "<a:t>styled</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(
        diags.is_empty(),
        "a fully-parseable rPr lifts clean: {diags:?}"
    );
    let sp = only_shape(&lp);
    let run = &sp.body.as_ref().expect("body").paragraphs[0].runs[0];
    let r_pr = run.r_pr.as_ref().expect("rPr typed");
    assert_eq!(r_pr.sz_centipt, Some(1234));
    assert_eq!(r_pr.bold, Some(true));
    assert_eq!(r_pr.italic, Some(false));
    assert_eq!(r_pr.underline, Some(UnderlineKind::Double));
    assert_eq!(r_pr.strike, Some(StrikeKind::SingleStrike));
    assert_eq!(r_pr.tracking_centipt, Some(-50));
    assert_eq!(r_pr.baseline_pct1000, Some(30000));
    assert_eq!(r_pr.caps, Some(CapsKind::All));
    assert_eq!(r_pr.lang.as_deref(), Some("en-US"));
    assert_eq!(r_pr.alt_lang.as_deref(), Some("fr-FR"));
    assert!(
        r_pr.unknown_attrs.iter().any(|a| a.name == b"dirty"),
        "the unmodeled dirty attr is recorded, not dropped: {:?}",
        r_pr.unknown_attrs
    );
    assert_emit_identity(&tree, &lp, "rPr all scalar fields");
}

/// Every one of the 18 named `@u` values (SPEC-01 §16 / ECMA
/// `ST_TextUnderlineType`) parses to its own distinct
/// [`xenon_model::tree::UnderlineKind`] — the exact 18-vs-the-table's-own
/// "enum(17)" discrepancy this run's own `UnderlineKind` doc comment
/// flags, pinned as a real test vector rather than just asserted in prose.
#[test]
fn run_props_reads_every_named_underline_value() {
    let cases: &[(&str, UnderlineKind)] = &[
        ("none", UnderlineKind::None),
        ("words", UnderlineKind::Words),
        ("sng", UnderlineKind::Single),
        ("dbl", UnderlineKind::Double),
        ("heavy", UnderlineKind::Heavy),
        ("dotted", UnderlineKind::Dotted),
        ("dottedHeavy", UnderlineKind::DottedHeavy),
        ("dash", UnderlineKind::Dash),
        ("dashHeavy", UnderlineKind::DashHeavy),
        ("dashLong", UnderlineKind::DashLong),
        ("dashLongHeavy", UnderlineKind::DashLongHeavy),
        ("dotDash", UnderlineKind::DotDash),
        ("dotDashHeavy", UnderlineKind::DotDashHeavy),
        ("dotDotDash", UnderlineKind::DotDotDash),
        ("dotDotDashHeavy", UnderlineKind::DotDotDashHeavy),
        ("wavy", UnderlineKind::Wavy),
        ("wavyHeavy", UnderlineKind::WavyHeavy),
        ("wavyDbl", UnderlineKind::WavyDouble),
    ];
    assert_eq!(cases.len(), 18, "the full named vocabulary, pinned");
    for (val, want) in cases {
        let xml = slide_xml(&format!(
            concat!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"8\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
                "<p:spPr/><p:txBody><a:bodyPr/><a:p><a:r>",
                "<a:rPr u=\"{}\"/><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
            ),
            val
        ));
        let tree = parse(&xml);
        let mut diags = Vec::new();
        let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
        let sp = only_shape(&lp);
        let run = &sp.body.as_ref().expect("body").paragraphs[0].runs[0];
        let r_pr = run
            .r_pr
            .as_ref()
            .unwrap_or_else(|| panic!("rPr typed for u={val}"));
        assert_eq!(r_pr.underline, Some(*want), "u={val}");
    }
}

/// SPEC-01 §16's own "preserve authored value beats a lossy guess" rule
/// (the same one `a:xfrm`'s typed attributes already follow): an `a:rPr`
/// with an unrecognized `@u` value fails its *whole* trial and stays in
/// the run's bag, verbatim, with an `invalid-value` diagnostic — not a
/// partially-typed struct with the bad field silently dropped.
#[test]
fn run_props_unparseable_attr_falls_back_to_the_run_bag() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"9\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p><a:r>",
        "<a:rPr u=\"not-a-real-value\" sz=\"1200\"/><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let run = &sp.body.as_ref().expect("body").paragraphs[0].runs[0];
    assert!(run.r_pr.is_none(), "unparseable rPr does not lift typed");
    let run_bag = bag_texts(&run.unknown);
    assert!(
        run_bag.iter().any(|s| s.contains("not-a-real-value")),
        "the authored rPr bytes are preserved verbatim: {run_bag:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| matches!(d, Diagnostic::InvalidValue { .. })),
        "invalid-value diagnostic recorded: {diags:?}"
    );
    assert_emit_identity(&tree, &lp, "unparseable rPr falls back to bag");
}

/// `Run.r_pr` is `None` (not a synthesized empty value) when the source
/// simply has no `a:rPr` at all — the same absent-vs-empty discipline
/// `Shape.sp_pr`'s `xfrm: None` already follows.
#[test]
fn run_props_none_when_run_has_no_rpr_at_all() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"10\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>bare</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(diags.is_empty());
    let sp = only_shape(&lp);
    let run = &sp.body.as_ref().expect("body").paragraphs[0].runs[0];
    assert!(run.r_pr.is_none());
    assert_emit_identity(&tree, &lp, "no rPr at all");
}

/// `a:rPr` lifts the same way on `a:br` and `a:fld` runs as it does on
/// plain `a:r` runs (all three share one `Run` struct and one content
/// model row per SPEC-01 §17) — not just wired for the text-run case.
#[test]
fn run_props_lifts_on_break_and_field_runs_too() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"11\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p>",
        "<a:fld id=\"{00000000-0000-0000-0000-000000000000}\" type=\"slidenum\">",
        "<a:rPr b=\"1\"/><a:t>4</a:t></a:fld>",
        "<a:br><a:rPr i=\"1\"/></a:br>",
        "</a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(diags.is_empty(), "{diags:?}");
    let sp = only_shape(&lp);
    let runs = &sp.body.as_ref().expect("body").paragraphs[0].runs;
    assert_eq!(runs.len(), 2);
    assert_eq!(
        runs[0].r_pr.as_ref().expect("fld rPr typed").bold,
        Some(true)
    );
    assert_eq!(
        runs[1].r_pr.as_ref().expect("br rPr typed").italic,
        Some(true)
    );
    assert_emit_identity(&tree, &lp, "rPr on fld/br");
}

/// SPEC-01 §16 `a:pPr` table: every modeled scalar attribute lifts typed
/// when present and parseable, an unmodeled attribute (`fontAlgn`, real
/// ECMA-376 vocabulary this slice doesn't type) stays in `unknown_attrs`,
/// and the emit-identity checkpoint still reproduces the paragraph's
/// content region byte-for-byte with `a:pPr` now a typed sibling of
/// `a:r`/`a:endParaRPr` rather than bag content.
#[test]
fn para_props_lifts_every_scalar_field_when_all_present() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"12\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p>",
        "<a:pPr algn=\"ctr\" lvl=\"2\" marL=\"457200\" marR=\"12700\" indent=\"-457200\" \
         rtl=\"1\" defTabSz=\"914400\" fontAlgn=\"base\"/>",
        "<a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(
        diags.is_empty(),
        "a fully-parseable pPr lifts clean: {diags:?}"
    );
    let sp = only_shape(&lp);
    let para = &sp.body.as_ref().expect("body").paragraphs[0];
    let props = para.props.as_ref().expect("pPr typed");
    assert_eq!(props.align, Some(AlignKind::Center));
    assert_eq!(props.level, Some(2));
    assert_eq!(props.margin_l, Some(457_200));
    assert_eq!(props.margin_r, Some(12_700));
    assert_eq!(props.indent, Some(-457_200));
    assert_eq!(props.rtl, Some(true));
    assert_eq!(props.def_tab_sz, Some(914_400));
    assert!(
        props.unknown_attrs.iter().any(|a| a.name == b"fontAlgn"),
        "the unmodeled fontAlgn attr is recorded, not dropped: {:?}",
        props.unknown_attrs
    );
    assert_eq!(para.runs.len(), 1, "the run sibling still lifts too");
    assert_emit_identity(&tree, &lp, "pPr all scalar fields");
}

/// Every one of the 7 named `@algn` values (SPEC-01 §16 / ECMA
/// `ST_TextAlignType`) parses to its own distinct
/// [`xenon_model::tree::AlignKind`] — the same "count the real lexical
/// space, don't round to the table's own shorter listing" posture the
/// `@u` underline test already pins for `a:rPr`.
#[test]
fn para_props_reads_every_named_align_value() {
    let cases: &[(&str, AlignKind)] = &[
        ("l", AlignKind::Left),
        ("ctr", AlignKind::Center),
        ("r", AlignKind::Right),
        ("just", AlignKind::Justify),
        ("justLow", AlignKind::JustifyLow),
        ("dist", AlignKind::Distribute),
        ("thaiDist", AlignKind::ThaiDistribute),
    ];
    assert_eq!(cases.len(), 7, "the full named vocabulary, pinned");
    for (val, want) in cases {
        let xml = slide_xml(&format!(
            concat!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"13\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
                "<p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr algn=\"{}\"/>",
                "<a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
            ),
            val
        ));
        let tree = parse(&xml);
        let mut diags = Vec::new();
        let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
        let sp = only_shape(&lp);
        let para = &sp.body.as_ref().expect("body").paragraphs[0];
        let props = para
            .props
            .as_ref()
            .unwrap_or_else(|| panic!("pPr typed for algn={val}"));
        assert_eq!(props.align, Some(*want), "algn={val}");
    }
}

/// Same "preserve authored value beats a lossy guess" rule `a:rPr`'s own
/// test follows: an `a:pPr` with an unrecognized `@algn` value fails its
/// *whole* trial and stays in the paragraph's bag, verbatim, with an
/// `invalid-value` diagnostic.
#[test]
fn para_props_unparseable_attr_falls_back_to_the_paragraph_bag() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"14\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p>",
        "<a:pPr algn=\"not-a-real-value\" lvl=\"1\"/>",
        "<a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let para = &sp.body.as_ref().expect("body").paragraphs[0];
    assert!(para.props.is_none(), "unparseable pPr does not lift typed");
    let para_bag = bag_texts(&para.unknown);
    assert!(
        para_bag.iter().any(|s| s.contains("not-a-real-value")),
        "the authored pPr bytes are preserved verbatim: {para_bag:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| matches!(d, Diagnostic::InvalidValue { .. })),
        "invalid-value diagnostic recorded: {diags:?}"
    );
    assert_eq!(para.runs.len(), 1, "the run sibling still lifts fine");
    assert_emit_identity(&tree, &lp, "unparseable pPr falls back to bag");
}

/// `Paragraph.props` is `None` (not a synthesized empty value) when the
/// source simply has no `a:pPr` at all — the same absent-vs-empty
/// discipline `Run.r_pr`'s `None` already follows.
#[test]
fn para_props_none_when_paragraph_has_no_ppr_at_all() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"15\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>bare</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(diags.is_empty());
    let sp = only_shape(&lp);
    let para = &sp.body.as_ref().expect("body").paragraphs[0];
    assert!(para.props.is_none());
    assert_emit_identity(&tree, &lp, "no pPr at all");
}

/// SPEC-01 §16 `a:pPr` table's remaining rows: spacing
/// (`a:lnSpc`/`a:spcBef`/`a:spcAft`), bullet size (`a:buSzPct`), bullet
/// face (`a:buFont`), bullet color (`a:buClr`, a [`ColorValue::Srgb`]
/// here), the bullet-kind choice (`a:buChar` here), and `a:tabLst` all
/// lift typed in the same element — SPEC-01's `a:pPr` table is now closed
/// in full. The emit-identity checkpoint still reproduces the paragraph's
/// content region byte-for-byte with every one of these now a typed
/// sibling of `a:r` rather than bag content.
#[test]
fn para_props_lifts_spacing_bullet_size_font_and_tablst() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"30\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p>",
        "<a:pPr>",
        "<a:lnSpc><a:spcPct val=\"110000\"/></a:lnSpc>",
        "<a:spcBef><a:spcPts val=\"600\"/></a:spcBef>",
        "<a:spcAft><a:spcPct val=\"50000\"/></a:spcAft>",
        "<a:buClr><a:srgbClr val=\"FF0000\"/></a:buClr>",
        "<a:buSzPct val=\"90000\"/>",
        "<a:buFont typeface=\"Wingdings\"/>",
        "<a:buChar char=\"\u{2022}\"/>",
        "<a:tabLst><a:tab pos=\"914400\" algn=\"l\"/><a:tab pos=\"1828800\" algn=\"r\"/></a:tabLst>",
        "</a:pPr>",
        "<a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(
        diags.is_empty(),
        "fully-parseable pPr children lift clean: {diags:?}"
    );
    let sp = only_shape(&lp);
    let para = &sp.body.as_ref().expect("body").paragraphs[0];
    let props = para.props.as_ref().expect("pPr typed");
    assert_eq!(
        props.line_spacing.map(|s| s.value),
        Some(PctOrPts::Pct(110_000))
    );
    assert_eq!(
        props.space_before.map(|s| s.value),
        Some(PctOrPts::Pts(600))
    );
    assert_eq!(
        props.space_after.map(|s| s.value),
        Some(PctOrPts::Pct(50_000))
    );
    assert_eq!(
        props.bullet_size.map(|s| s.value),
        Some(PctOrPts::Pct(90_000))
    );
    assert_eq!(
        props.bullet_font.as_ref().map(|f| f.typeface.as_str()),
        Some("Wingdings")
    );
    assert_eq!(
        props.bullet.as_ref().map(|b| b.kind.clone()),
        Some(BulletKind::Char("\u{2022}".to_string()))
    );
    let tabs = &props.tab_lst.as_ref().expect("tabLst typed").stops;
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0].pos, 914_400);
    assert_eq!(tabs[0].algn, Some(TabAlignKind::Left));
    assert_eq!(tabs[1].pos, 1_828_800);
    assert_eq!(tabs[1].algn, Some(TabAlignKind::Right));
    // `a:buClr` is typed as of the ColorSpec slice (was: asserted unmodeled
    // in the bag; SPEC-01's `a:pPr` table's one remaining row closed).
    assert_eq!(
        props.bullet_clr.as_ref().map(|c| c.value.clone()),
        Some(ColorValue::Srgb("FF0000".to_string()))
    );
    let bag = bag_texts(&props.unknown);
    assert!(
        !bag.iter().any(|s| s.contains("buClr")),
        "a:buClr is now typed, not left in props's own bag: {bag:?}"
    );
    assert_emit_identity(&tree, &lp, "pPr spacing/bullet/tablst children");
}

/// `a:buNone` and `a:buAutoNum@type,@startAt` (the other two members of
/// the bullet-kind choice — `a:buChar` is covered by the combined test
/// above) each lift to their own [`BulletKind`] variant.
#[test]
fn para_props_reads_bullet_none_and_auto_num() {
    let xml_none = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"31\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p><a:pPr><a:buNone/></a:pPr>",
        "<a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml_none);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let props = sp.body.as_ref().expect("body").paragraphs[0]
        .props
        .as_ref()
        .expect("pPr typed");
    assert_eq!(
        props.bullet.as_ref().map(|b| b.kind.clone()),
        Some(BulletKind::None)
    );
    assert_emit_identity(&tree, &lp, "buNone");

    let xml_auto = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"32\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p>",
        "<a:pPr><a:buAutoNum type=\"arabicPeriod\" startAt=\"3\"/></a:pPr>",
        "<a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml_auto);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let props = sp.body.as_ref().expect("body").paragraphs[0]
        .props
        .as_ref()
        .expect("pPr typed");
    assert_eq!(
        props.bullet.as_ref().map(|b| b.kind.clone()),
        Some(BulletKind::AutoNum {
            scheme: "arabicPeriod".to_string(),
            start_at: Some(3),
        })
    );
    assert_emit_identity(&tree, &lp, "buAutoNum");
}

/// Same "preserve authored value beats a lossy guess" rule every other
/// typed leaf here follows, applied to a *child* rather than an
/// attribute: an `a:lnSpc` whose own inner `a:spcPct@val` fails to parse
/// stays raw in `a:pPr`'s own bag (not a whole-`a:pPr` trial failure —
/// `a:pPr`'s scalar attributes and its other, well-formed children still
/// lift typed alongside it).
#[test]
fn para_props_spacing_wrapper_with_bad_val_stays_in_bag_others_still_typed() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"33\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p>",
        "<a:pPr><a:lnSpc><a:spcPct val=\"not-a-number\"/></a:lnSpc>",
        "<a:spcBef><a:spcPts val=\"600\"/></a:spcBef></a:pPr>",
        "<a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let props = sp.body.as_ref().expect("body").paragraphs[0]
        .props
        .as_ref()
        .expect("pPr itself still typed (only lnSpc's own trial failed)");
    assert!(
        props.line_spacing.is_none(),
        "the malformed lnSpc stays unpromoted"
    );
    assert_eq!(
        props.space_before.map(|s| s.value),
        Some(PctOrPts::Pts(600)),
        "the sibling spcBef is unaffected"
    );
    let bag = bag_texts(&props.unknown);
    assert!(
        bag.iter().any(|s| s.contains("not-a-number")),
        "the malformed lnSpc's bytes are preserved verbatim in props's bag: {bag:?}"
    );
    assert_emit_identity(&tree, &lp, "malformed lnSpc falls back to props's bag");
}

/// A single unrecognized element child inside `a:tabLst` fails the whole
/// list back to `a:pPr`'s bag (same posture [`para_props_spacing_wrapper_
/// with_bad_val_stays_in_bag_others_still_typed`] pins for spacing) —
/// interleaved whitespace, not asserted here directly, is tolerated (see
/// `tab_lst_fields`'s own doc comment).
#[test]
fn para_props_tablst_with_unrecognized_child_stays_in_bag() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"34\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr/><a:p>",
        "<a:pPr><a:tabLst><a:tab pos=\"914400\"/><a:notATab/></a:tabLst></a:pPr>",
        "<a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let props = sp.body.as_ref().expect("body").paragraphs[0]
        .props
        .as_ref()
        .expect("pPr itself still typed");
    assert!(
        props.tab_lst.is_none(),
        "the malformed tabLst stays unpromoted"
    );
    let bag = bag_texts(&props.unknown);
    assert!(
        bag.iter().any(|s| s.contains("notATab")),
        "the whole tabLst's bytes are preserved verbatim: {bag:?}"
    );
    assert_emit_identity(&tree, &lp, "tabLst with an unrecognized child");
}

/// SPEC-01 §16 `a:bodyPr` table: every modeled scalar attribute lifts
/// typed when present and parseable, an unmodeled attribute (`rot`, real
/// ECMA-376 vocabulary this slice doesn't type) stays in `unknown_attrs`,
/// and the emit-identity checkpoint still reproduces the txBody's content
/// region byte-for-byte with `a:bodyPr` now a typed sibling of `a:p`
/// rather than bag content.
#[test]
fn body_pr_lifts_every_scalar_field_when_all_present() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"16\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody>",
        "<a:bodyPr lIns=\"12700\" tIns=\"25400\" rIns=\"38100\" bIns=\"50800\" \
         anchor=\"ctr\" anchorCtr=\"1\" wrap=\"none\" vert=\"vert270\" numCol=\"2\" \
         spcCol=\"91440\" rot=\"5400000\"/>",
        "<a:p><a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(
        diags.is_empty(),
        "a fully-parseable bodyPr lifts clean: {diags:?}"
    );
    let sp = only_shape(&lp);
    let body = sp.body.as_ref().expect("body");
    let body_pr = body.body_pr.as_ref().expect("bodyPr typed");
    assert_eq!(body_pr.inset_l, Some(12_700));
    assert_eq!(body_pr.inset_t, Some(25_400));
    assert_eq!(body_pr.inset_r, Some(38_100));
    assert_eq!(body_pr.inset_b, Some(50_800));
    assert_eq!(body_pr.anchor, Some(AnchorKind::Center));
    assert_eq!(body_pr.anchor_ctr, Some(true));
    assert_eq!(body_pr.wrap, Some(WrapKind::None));
    assert_eq!(body_pr.vert, Some(VertKind::Vert270));
    assert_eq!(body_pr.num_col, Some(2));
    assert_eq!(body_pr.spc_col, Some(91_440));
    assert!(
        body_pr.unknown_attrs.iter().any(|a| a.name == b"rot"),
        "the unmodeled rot attr is recorded, not dropped: {:?}",
        body_pr.unknown_attrs
    );
    assert_eq!(
        body.paragraphs.len(),
        1,
        "the paragraph sibling still lifts"
    );
    assert_emit_identity(&tree, &lp, "bodyPr all scalar fields");
}

/// Every one of the 7 named `@vert` values (SPEC-01 §16 / ECMA
/// `ST_TextVerticalType`) parses to its own distinct
/// [`xenon_model::tree::VertKind`].
#[test]
fn body_pr_reads_every_named_vert_value() {
    let cases: &[(&str, VertKind)] = &[
        ("horz", VertKind::Horz),
        ("vert", VertKind::Vert),
        ("vert270", VertKind::Vert270),
        ("wordArtVert", VertKind::WordArtVert),
        ("eaVert", VertKind::EaVert),
        ("mongolianVert", VertKind::MongolianVert),
        ("wordArtVertRtl", VertKind::WordArtVertRtl),
    ];
    assert_eq!(cases.len(), 7, "the full named vocabulary, pinned");
    for (val, want) in cases {
        let xml = slide_xml(&format!(
            concat!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"17\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
                "<p:spPr/><p:txBody><a:bodyPr vert=\"{}\"/>",
                "<a:p><a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
            ),
            val
        ));
        let tree = parse(&xml);
        let mut diags = Vec::new();
        let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
        let sp = only_shape(&lp);
        let body_pr = sp
            .body
            .as_ref()
            .expect("body")
            .body_pr
            .as_ref()
            .unwrap_or_else(|| panic!("bodyPr typed for vert={val}"));
        assert_eq!(body_pr.vert, Some(*want), "vert={val}");
    }
}

/// Same "preserve authored value beats a lossy guess" rule as every other
/// typed element here: an `a:bodyPr` with an unrecognized `@anchor` value
/// fails its *whole* trial and stays in the body's bag, verbatim, with an
/// `invalid-value` diagnostic.
#[test]
fn body_pr_unparseable_attr_falls_back_to_the_body_bag() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"18\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr anchor=\"not-a-real-value\" wrap=\"square\"/>",
        "<a:p><a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let body = sp.body.as_ref().expect("body");
    assert!(
        body.body_pr.is_none(),
        "unparseable bodyPr does not lift typed"
    );
    let body_bag = bag_texts(&body.unknown);
    assert!(
        body_bag.iter().any(|s| s.contains("not-a-real-value")),
        "the authored bodyPr bytes are preserved verbatim: {body_bag:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| matches!(d, Diagnostic::InvalidValue { .. })),
        "invalid-value diagnostic recorded: {diags:?}"
    );
    assert_eq!(
        body.paragraphs.len(),
        1,
        "the paragraph sibling still lifts"
    );
    assert_emit_identity(&tree, &lp, "unparseable bodyPr falls back to bag");
}

/// `TextBody.body_pr` is `None` (not a synthesized empty value) when the
/// source simply has no `a:bodyPr` at all (a malformed-but-parseable
/// input per SPEC-01 §18's absent-vs-empty note: the defaults table
/// applies at resolution, never synthesized here).
#[test]
fn body_pr_none_when_txbody_has_no_bodypr_at_all() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"19\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:p><a:r><a:t>bare</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(diags.is_empty());
    let sp = only_shape(&lp);
    let body = sp.body.as_ref().expect("body");
    assert!(body.body_pr.is_none());
    assert_emit_identity(&tree, &lp, "no bodyPr at all");
}

/// `a:normAutofit@fontScale,@lnSpcReduction`: both attributes lift typed
/// when authored, and default to the table's own `100000`/`0` when the
/// element is present but bare (`<a:normAutofit/>`, same "literal,
/// non-chain, table-given default" posture [`Xfrm::rot_60kdeg`] already
/// takes for `@rot`).
#[test]
fn body_pr_lifts_autofit_normal_explicit_and_default_values() {
    let xml_explicit = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"40\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr>",
        "<a:normAutofit fontScale=\"90000\" lnSpcReduction=\"10000\"/></a:bodyPr>",
        "<a:p><a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml_explicit);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let body_pr = sp
        .body
        .as_ref()
        .expect("body")
        .body_pr
        .as_ref()
        .expect("bodyPr typed");
    assert_eq!(
        body_pr.autofit.map(|a| a.kind),
        Some(AutofitKind::Normal {
            font_scale_pct1000: 90_000,
            ln_spc_reduction_pct1000: 10_000,
        })
    );
    assert_emit_identity(&tree, &lp, "normAutofit explicit values");

    let xml_bare = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"41\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr><a:normAutofit/></a:bodyPr>",
        "<a:p><a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml_bare);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let body_pr = sp
        .body
        .as_ref()
        .expect("body")
        .body_pr
        .as_ref()
        .expect("bodyPr typed");
    assert_eq!(
        body_pr.autofit.map(|a| a.kind),
        Some(AutofitKind::Normal {
            font_scale_pct1000: 100_000,
            ln_spc_reduction_pct1000: 0,
        }),
        "a bare normAutofit synthesizes the table's own 100000/0 default"
    );
    assert_emit_identity(&tree, &lp, "bare normAutofit defaults");
}

/// `a:spAutoFit` and `a:noAutofit` (the other two members of the autofit
/// choice — `a:normAutofit` is covered by the test above) each lift to
/// their own [`AutofitKind`] variant.
#[test]
fn body_pr_reads_spautofit_and_noautofit() {
    let xml_shape = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"42\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr><a:spAutoFit/></a:bodyPr>",
        "<a:p><a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml_shape);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let body_pr = sp
        .body
        .as_ref()
        .expect("body")
        .body_pr
        .as_ref()
        .expect("bodyPr typed");
    assert_eq!(body_pr.autofit.map(|a| a.kind), Some(AutofitKind::Shape));
    assert_emit_identity(&tree, &lp, "spAutoFit");

    let xml_none = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"43\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr><a:noAutofit/></a:bodyPr>",
        "<a:p><a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml_none);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let body_pr = sp
        .body
        .as_ref()
        .expect("body")
        .body_pr
        .as_ref()
        .expect("bodyPr typed");
    assert_eq!(body_pr.autofit.map(|a| a.kind), Some(AutofitKind::None));
    assert_emit_identity(&tree, &lp, "noAutofit");
}

/// SPEC-01's own table declares `a:prstTxWarp` `U (declared A-row)` — a
/// spec-declared gap, not one this slice left behind (see [`BodyPr`]'s
/// own doc comment). It stays in `a:bodyPr`'s own bag, verbatim, while a
/// sibling autofit child lifts typed fine alongside it.
#[test]
fn body_pr_prst_tx_warp_stays_unmodeled_while_autofit_lifts() {
    let xml = slide_xml(concat!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"44\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
        "<p:spPr/><p:txBody><a:bodyPr><a:prstTxWarp prst=\"textArchUp\"/><a:spAutoFit/></a:bodyPr>",
        "<a:p><a:r><a:t>x</a:t></a:r></a:p></p:txBody></p:sp>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let sp = only_shape(&lp);
    let body_pr = sp
        .body
        .as_ref()
        .expect("body")
        .body_pr
        .as_ref()
        .expect("bodyPr typed");
    assert_eq!(body_pr.autofit.map(|a| a.kind), Some(AutofitKind::Shape));
    let bag = bag_texts(&body_pr.unknown);
    assert!(
        bag.iter().any(|s| s.contains("prstTxWarp")),
        "a:prstTxWarp stays unmodeled, verbatim: {bag:?}"
    );
    assert_emit_identity(&tree, &lp, "prstTxWarp beside a typed autofit");
}

/// SPEC-01 edge row: groups nested past the DFS depth bound stay opaque
/// (subtree preserved in the deepest lifted group's bag) with an
/// invalid-structure diagnostic. The guard's own depth ceiling is raised
/// for the test so the model's bound is what binds.
#[test]
fn group_depth_bound_makes_deep_subtree_opaque() {
    let mut open_tags = String::new();
    let mut close_tags = String::new();
    for k in 0..300u32 {
        open_tags.push_str(&format!(
            concat!(
                "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{}\" name=\"\"/>",
                "<p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"
            ),
            k + 10
        ));
        close_tags.push_str("</p:grpSp>");
    }
    let xml = slide_xml(&format!("{open_tags}{close_tags}"));
    let limits = XmlLimits {
        max_depth: 2048,
        ..XmlLimits::default()
    };
    let tree = RawTree::parse(&xml, &limits).expect("deep XML parses under raised guard");
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);

    let mut depth = 0u32;
    let mut cursor: &GroupShape = match &lp.tree.shapes[0] {
        ShapeNode::Group(g) => {
            depth += 1;
            g
        }
        other => panic!("expected group, got {other:?}"),
    };
    while let Some(ShapeNode::Group(next)) = cursor.children.first() {
        depth += 1;
        cursor = next;
    }
    assert_eq!(depth, MAX_GROUP_DEPTH, "lifted chain stops at the bound");
    assert!(
        bag_texts(&cursor.unknown)
            .iter()
            .any(|s| s.starts_with("<p:grpSp>")),
        "the too-deep subtree is opaque in the deepest lifted group's bag"
    );
    assert!(diags
        .iter()
        .any(|d| matches!(d, Diagnostic::InvalidStructure { .. })));
    assert_emit_identity(&tree, &lp, "depth bound");
}

/// DM-REQ-19: an element with more unknown children than the per-object
/// bag ceiling stops the part's lift entirely — bytes stay opaque, one
/// resource-limit diagnostic, no partial model.
#[test]
fn bag_ceiling_aborts_part_lift() {
    let mut children = String::with_capacity(70_000 * 4);
    for _ in 0..70_000 {
        children.push_str("<z/>");
    }
    let xml = slide_xml(&children);
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, "/ppt/slides/slideX.xml", &mut diags).expect("no internal error");
    assert!(
        lifted.is_none(),
        "part lift aborted, bytes stay authoritative"
    );
    assert!(
        diags
            .iter()
            .any(|d| matches!(d, Diagnostic::ResourceLimit { .. })),
        "resource-limit diagnostic: {diags:?}"
    );
}

/// DM-REQ-19's own phrase is "Breach ⇒ **stop** lifting that part" — an
/// early-exit requirement, not just an eventual-discard one. Unlike
/// [`bag_ceiling_aborts_part_lift`] above (whose breach comes from 70,000
/// unclaimed children sitting directly under `p:spTree`, so nothing about
/// timing is exercised), this crafts the breach into the part's very
/// FIRST top-level shape and then appends many more legitimate shapes
/// behind it. Those trailing shapes all share one authored `cNvPr@id`, so
/// *if the walk ever reaches any of them past the first*, `alloc_id`
/// leaves a `DuplicateId` diagnostic behind (SPEC-01 B.4) — and
/// diagnostics accumulate into the caller's `Vec` even for a part whose
/// lift ultimately fails and gets discarded (`lift_part`'s own doc
/// comment: "Diagnostics accumulate into `diags` in processing order").
/// Their *absence* here is therefore a direct, non-timing proof that the
/// short-circuit fired immediately after shape 0 and never touched any of
/// the shapes behind it, rather than merely "still discarding correctly"
/// after paying to build all of them (which `bag_ceiling_aborts_part_lift`
/// already covers and does not distinguish).
#[test]
fn bag_ceiling_breach_on_first_shape_short_circuits_the_rest() {
    const DUP_ID: u32 = 999;
    const TRAILING: usize = 2_000;

    // Shape 0: one legitimate shape whose OWN unknown-child bag alone
    // exceeds the per-object ceiling -- breach fires from inside
    // `build_sp`'s own `note_bag` call, partway through building this
    // very first shape, before any shape behind it is ever looked at.
    let mut breaching_shape = String::from(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"1\" name=\"breach\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>",
    );
    for _ in 0..=MAX_BAG_ENTRIES_PER_OBJECT {
        breaching_shape.push_str("<z/>");
    }
    breaching_shape.push_str("</p:sp>");

    // TRAILING more top-level shapes, all sharing one authored id so any
    // one of them reached past the first leaves a telltale `DuplicateId`
    // diagnostic.
    let mut trailing_shapes = String::with_capacity(TRAILING * 80);
    for i in 0..TRAILING {
        trailing_shapes.push_str(&format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{DUP_ID}\" name=\"t{i}\"/><p:cNvSpPr/><p:nvPr/>\
             </p:nvSpPr></p:sp>"
        ));
    }

    let xml = slide_xml(&format!("{breaching_shape}{trailing_shapes}"));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lifted = lift_part(&tree, "/ppt/slides/slideX.xml", &mut diags).expect("no internal error");

    // Outcome is unchanged from the last-shape-breach case: whole part
    // discarded, bytes stay authoritative, one resource-limit diagnostic.
    assert!(
        lifted.is_none(),
        "part lift still aborts, bytes stay authoritative -- outcome unchanged by the fix"
    );
    assert!(
        diags
            .iter()
            .any(|d| matches!(d, Diagnostic::ResourceLimit { .. })),
        "resource-limit diagnostic still emitted: {diags:?}"
    );

    // The proof: how much work happened is NOT unchanged. Zero of the
    // TRAILING shapes should ever have been built.
    let dup_diags = diags
        .iter()
        .filter(|d| matches!(d, Diagnostic::DuplicateId { cnvpr_id, .. } if *cnvpr_id == DUP_ID))
        .count();
    assert_eq!(
        dup_diags, 0,
        "expected none of the {TRAILING} trailing shapes to be built after the breach fired \
         on shape 0 (near-immediate short-circuit), but {dup_diags} duplicate-id diagnostics \
         leaked through -- the walk kept processing shapes past the one that breached: {diags:?}"
    );
}

// -------------------------------------------- SPEC-14 max_shapes ceiling

/// One minimal, otherwise-legitimate top-level shape candidate: exactly
/// what [`shape_liftable`]/`build_sp` need (`p:nvSpPr/p:cNvPr@id`) and
/// nothing else, so every byte of it is attributable to this helper alone
/// when a test compares excess shapes against it byte-for-byte.
fn one_shape_xml(id: u32, i: usize) -> String {
    format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"s{i}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr></p:sp>")
}

/// `n` shapes, ids `base_id..base_id+n` in document order.
fn many_shapes(n: usize, base_id: u32) -> String {
    let mut s = String::with_capacity(n * 80);
    for i in 0..n {
        s.push_str(&one_shape_xml(base_id + i as u32, i));
    }
    s
}

/// SPEC-14 "Ceiling quick-reference" table, "shapes per slide" row
/// (default 100,000, error-detail key `max_shapes`): the boundary itself
/// must still lift in full, no ceiling diagnostic -- the same "boundary is
/// inclusive" property `xenon_raster::raster::check_pixel_cap`'s own unit
/// tests pin for the sibling render-pixel row (`crates/xenon-raster/src/
/// raster.rs`'s `pixel_cap_boundary_is_inclusive_not_rejected`).
#[test]
fn shapes_per_slide_ceiling_boundary_is_inclusive_not_rejected() {
    const BASE_ID: u32 = 5_000;
    let xml = slide_xml(&many_shapes(MAX_SHAPES_PER_SLIDE, BASE_ID));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);

    assert!(
        !diags
            .iter()
            .any(|d| matches!(d, Diagnostic::ResourceLimit { .. })),
        "exactly at the ceiling must not breach it: {diags:?}"
    );
    assert_eq!(
        lp.tree.shapes.len(),
        MAX_SHAPES_PER_SLIDE,
        "every shape at the boundary must be typed, none held back early"
    );
    assert!(
        lp.tree.unknown.is_empty(),
        "no shape should spill to the bag exactly at the boundary"
    );
    for (k, node) in lp.tree.shapes.iter().enumerate() {
        match node {
            ShapeNode::Shape(sp) => assert_eq!(
                sp.cnvpr_id,
                BASE_ID + k as u32,
                "document order must be preserved at index {k}"
            ),
            other => panic!("expected a plain shape at index {k}, got {other:?}"),
        }
    }
    assert_emit_identity(&tree, &lp, "shapes-per-slide boundary");
}

/// SPEC-14 "shapes per slide" row, breach side. Unlike the DM-REQ-19 bag
/// ceiling above (whole-part opaque, `Ok(None)`), this ceiling's breach
/// follows the narrower group-depth-bound precedent instead: a partial
/// degrade, not a whole-part drop (see `xenon_model::lift`'s own module
/// doc comment "Ceilings" paragraph). Exactly `MAX_SHAPES_PER_SLIDE`
/// shapes stay typed, unchanged, in document order; every shape past the
/// ceiling -- 250 of them here, chosen well clear of both this ceiling and
/// the unrelated 65,536-entry bag ceiling so only one ceiling is ever in
/// play -- stays in the shape tree's own `UnknownBag`, byte-verbatim (zero
/// silent loss), and exactly one `resource-limit` diagnostic is pushed,
/// not one per excess shape (which would itself be a diagnostics-ceiling-
/// shaped DoS the table's own next row exists for).
#[test]
fn shapes_per_slide_ceiling_breach_caps_typed_shapes_keeps_extras_unknown() {
    const BASE_ID: u32 = 6_000;
    const EXTRA: usize = 250;
    let total = MAX_SHAPES_PER_SLIDE + EXTRA;
    let xml = slide_xml(&many_shapes(total, BASE_ID));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);

    let resource_limits: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| matches!(d, Diagnostic::ResourceLimit { .. }))
        .collect();
    assert_eq!(
        resource_limits.len(),
        1,
        "exactly one resource-limit diagnostic regardless of how far past \
         the ceiling the part goes -- no per-shape flood: {diags:?}"
    );
    match resource_limits[0] {
        Diagnostic::ResourceLimit { part, detail } => {
            assert_eq!(part, "/ppt/slides/slideX.xml");
            assert!(
                detail.contains("max_shapes"),
                "diagnostic must name the SPEC-14 error-detail key: {detail:?}"
            );
        }
        other => panic!("expected ResourceLimit, got {other:?}"),
    }

    assert_eq!(
        lp.tree.shapes.len(),
        MAX_SHAPES_PER_SLIDE,
        "typed shapes cap at the ceiling, not the authored total"
    );
    for (k, node) in lp.tree.shapes.iter().enumerate() {
        match node {
            ShapeNode::Shape(sp) => assert_eq!(
                sp.cnvpr_id,
                BASE_ID + k as u32,
                "typed shapes keep document order up to the ceiling, index {k}"
            ),
            other => panic!("expected a plain shape at index {k}, got {other:?}"),
        }
    }

    // The excess shapes are neither dropped nor reordered: they land in
    // the shape tree's own bag, in document order, byte-identical to their
    // authored source -- this checks the *exact* raw bytes of each excess
    // shape (structure, not just "some bag entries exist").
    assert_eq!(
        lp.tree.unknown.len(),
        EXTRA,
        "exactly the excess shapes spill to the bag, not more, not fewer"
    );
    for (j, entry) in lp.tree.unknown.entries().iter().enumerate() {
        let expected_i = MAX_SHAPES_PER_SLIDE + j;
        let expected = one_shape_xml(BASE_ID + expected_i as u32, expected_i);
        assert_eq!(
            String::from_utf8_lossy(&entry.bytes),
            expected,
            "excess shape at bag position {j} must be preserved byte-verbatim"
        );
    }

    assert_emit_identity(&tree, &lp, "shapes-per-slide breach");
}

/// Non-shape-bearing XML parts (theme, content types, rels) are simply not
/// shape-lifted: `Ok(None)`, no diagnostics, no panic (totality).
#[test]
fn non_shape_parts_lift_to_none() {
    let pkg = open(&corpus_deck("minimal.pptx"));
    for name in [
        "/ppt/theme/theme1.xml",
        "/[Content_Types].xml",
        "/ppt/presentation.xml",
    ] {
        let part = pkg.part(name).expect("part exists");
        let tree = part.xml(&XmlLimits::default()).expect("parses");
        let mut diags = Vec::new();
        let lifted = lift_part(tree, name, &mut diags).expect("no internal error");
        assert!(lifted.is_none(), "{name} is not shape-bearing");
        assert!(
            diags.is_empty(),
            "{name}: no diagnostics for non-shape parts"
        );
    }
}

/// A `p:pic`'s `p:nvPicPr/p:nvPr/p:ph` mines the same way `p:sp`'s own
/// `p:nvSpPr/p:nvPr/p:ph` does (`mine_ph`, shared code) — proves
/// `build_pic` actually threads its `nvPicPr` node index through, not
/// just that `mine_ph` itself works (already proven by the shape-side
/// tests above). This is what lets a picture placeholder inherit its
/// layout/master placeholder's position (`xenon_layout::scene`'s own
/// `picture_placeholder_without_xfrm_inherits_from_matching_layout_
/// placeholder` test proves the inheritance half; this proves the XML
/// mining half feeding it).
#[test]
fn picture_ph_lifts_the_same_way_a_shapes_own_ph_does() {
    let xml = slide_xml(concat!(
        "<p:pic><p:nvPicPr>",
        "<p:cNvPr id=\"5\" name=\"Picture 1\"/><p:cNvPicPr/>",
        "<p:nvPr><p:ph type=\"pic\" idx=\"1\"/></p:nvPr>",
        "</p:nvPicPr>",
        "<p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill>",
        "<p:spPr/></p:pic>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let pic = only_picture(&lp);
    assert_eq!(pic.image_rel.as_deref(), Some("rId2"));
    let ph = pic.ph.as_ref().expect("picture placeholder link");
    assert_eq!(ph.ph_type.as_deref(), Some("pic"));
    assert_eq!(ph.idx, Some(1));
    assert_emit_identity(&tree, &lp, "picture ph");
}

/// A `p:pic` with no `p:ph` at all lifts with `ph: None` — the common
/// case (most pictures are not placeholders), unaffected by this
/// field's addition.
#[test]
fn picture_without_ph_lifts_to_none() {
    let xml = slide_xml(concat!(
        "<p:pic><p:nvPicPr>",
        "<p:cNvPr id=\"5\" name=\"Picture 1\"/><p:cNvPicPr/><p:nvPr/>",
        "</p:nvPicPr>",
        "<p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill>",
        "<p:spPr/></p:pic>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let pic = only_picture(&lp);
    assert!(pic.ph.is_none());
}

/// **A `p:pic` may hold its `p:blipFill` inside `mc:AlternateContent`,
/// and the `mc:Fallback` branch is the one to take.**
///
/// `mc:Choice@Requires` names the extension namespace a consumer must
/// implement to use that branch, and this engine implements none of them
/// -- so by MCE's own rule every `mc:Choice` in this corpus is unusable
/// and the fallback is the branch that applies. The branches carry
/// genuinely different payloads here, unlike the OLE case `find_ole_obj`
/// handles where both state the same `spid`.
///
/// `Test_Examples/pptx/poi_2411-Performance_Up.pptx` slide5 is the
/// fixture, verbatim in shape: `<mc:Choice Requires="ma">` pointing at
/// `media/image3.pdf`, which this engine has no decoder for, with
/// `<mc:Fallback>` pointing at `media/image4.png`. PowerPoint's own
/// export and LibreOffice's both paint the PNG; this engine, finding no
/// direct `p:blipFill`, painted nothing where they paint a revolver
/// across the middle of the slide.
#[test]
fn picture_blip_fill_inside_alternate_content_takes_the_fallback_branch() {
    let xml = slide_xml(concat!(
        "<p:pic><p:nvPicPr>",
        "<p:cNvPr id=\"5\" name=\"Picture 1\"/><p:cNvPicPr/><p:nvPr/>",
        "</p:nvPicPr>",
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
        "<mc:Choice Requires=\"ma\">",
        "<p:blipFill><a:blip r:embed=\"rIdChoice\"/></p:blipFill>",
        "</mc:Choice>",
        "<mc:Fallback>",
        "<p:blipFill><a:blip r:embed=\"rIdFallback\"/></p:blipFill>",
        "</mc:Fallback>",
        "</mc:AlternateContent>",
        "<p:spPr/></p:pic>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let pic = only_picture(&lp);
    assert_eq!(
        pic.image_rel.as_deref(),
        Some("rIdFallback"),
        "the fallback branch is the one this engine can actually use"
    );
}

/// With no `mc:Fallback` at all, the first `mc:Choice` is better than
/// nothing -- it is what a consumer that happened to implement that
/// namespace would have used, and the alternative is painting an empty
/// box.
#[test]
fn picture_blip_fill_falls_back_to_the_first_choice_when_no_fallback_exists() {
    let xml = slide_xml(concat!(
        "<p:pic><p:nvPicPr>",
        "<p:cNvPr id=\"5\" name=\"Picture 1\"/><p:cNvPicPr/><p:nvPr/>",
        "</p:nvPicPr>",
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
        "<mc:Choice Requires=\"v\">",
        "<p:blipFill><a:blip r:embed=\"rIdOnly\"/></p:blipFill>",
        "</mc:Choice>",
        "</mc:AlternateContent>",
        "<p:spPr/></p:pic>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let pic = only_picture(&lp);
    assert_eq!(pic.image_rel.as_deref(), Some("rIdOnly"));
}

/// A DIRECT `p:blipFill` still wins outright, so every picture in this
/// corpus that authors one -- which is all but a single shape -- lifts
/// bit-for-bit as it did.
#[test]
fn a_direct_blip_fill_outranks_any_alternate_content() {
    let xml = slide_xml(concat!(
        "<p:pic><p:nvPicPr>",
        "<p:cNvPr id=\"5\" name=\"Picture 1\"/><p:cNvPicPr/><p:nvPr/>",
        "</p:nvPicPr>",
        "<p:blipFill><a:blip r:embed=\"rIdDirect\"/></p:blipFill>",
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Fallback>",
        "<p:blipFill><a:blip r:embed=\"rIdWrapped\"/></p:blipFill>",
        "</mc:Fallback></mc:AlternateContent>",
        "<p:spPr/></p:pic>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let pic = only_picture(&lp);
    assert_eq!(pic.image_rel.as_deref(), Some("rIdDirect"));
}

/// `p:blipFill/a:blip/a:grayscl` mines to `Picture::grayscale: true` --
/// the exact real-file XML shape `Test_Examples/pptx/
/// oxpt_PB001-Input1.pptx` slide1's own layout picture authors
/// (`<a:blip r:embed="rId2" cstate="print"><a:grayscl/></a:blip>`),
/// proving the presence check works with an unrelated `cstate` attribute
/// also present on `a:blip`.
#[test]
fn picture_blip_grayscl_mines_true_when_authored() {
    let xml = slide_xml(concat!(
        "<p:pic><p:nvPicPr>",
        "<p:cNvPr id=\"5\" name=\"Picture 1\"/><p:cNvPicPr/><p:nvPr/>",
        "</p:nvPicPr>",
        "<p:blipFill><a:blip r:embed=\"rId2\" cstate=\"print\"><a:grayscl/></a:blip></p:blipFill>",
        "<p:spPr/></p:pic>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let pic = only_picture(&lp);
    assert!(
        pic.grayscale,
        "a direct a:grayscl child must mine to grayscale: true"
    );
    assert_emit_identity(&tree, &lp, "picture blip grayscl");
}

/// The common case -- no `a:grayscl` child at all -- must mine to
/// `false`, never fabricated (REL-REQ-5).
#[test]
fn picture_blip_grayscl_defaults_false_when_absent() {
    let xml = slide_xml(concat!(
        "<p:pic><p:nvPicPr>",
        "<p:cNvPr id=\"5\" name=\"Picture 1\"/><p:cNvPicPr/><p:nvPr/>",
        "</p:nvPicPr>",
        "<p:blipFill><a:blip r:embed=\"rId2\"/></p:blipFill>",
        "<p:spPr/></p:pic>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let pic = only_picture(&lp);
    assert!(!pic.grayscale);
}

/// A real ECMA `EG_ColorTransform` sibling this narrow first slice does
/// NOT recognize (`a:duotone`) must still mine to `false` -- proves this
/// is a specific `a:grayscl` presence check, not "any color transform
/// child at all" (disclosed follow-up scope, `docs/PROGRESS.md`).
#[test]
fn picture_blip_grayscl_stays_false_for_an_unrecognized_sibling_color_transform() {
    let xml = slide_xml(concat!(
        "<p:pic><p:nvPicPr>",
        "<p:cNvPr id=\"5\" name=\"Picture 1\"/><p:cNvPicPr/><p:nvPr/>",
        "</p:nvPicPr>",
        "<p:blipFill><a:blip r:embed=\"rId2\"><a:duotone/></a:blip></p:blipFill>",
        "<p:spPr/></p:pic>"
    ));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    let pic = only_picture(&lp);
    assert!(!pic.grayscale);
}

/// A minimal `p:sp` with a `p:ph@idx` (no `@type`, defaulting to body per
/// ECMA) at a given `cNvPr@id` — the fixture builder for the DM-A2 step 5
/// tests below.
fn sp_with_ph_idx(cnvpr_id: u32, idx: u32) -> String {
    format!(
        concat!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{}\" name=\"\"/><p:cNvSpPr/>",
            "<p:nvPr><p:ph idx=\"{}\"/></p:nvPr>",
            "</p:nvSpPr><p:spPr/></p:sp>"
        ),
        cnvpr_id, idx
    )
}

/// SPEC-01 DM-A2 step 5: two top-level shapes sharing the same `p:ph@idx`
/// get exactly one `duplicate-placeholder` diagnostic (the 2nd occurrence
/// — mirroring `Ctx::alloc_id`'s own duplicate-id counting shape); both
/// keep their authored `idx` unchanged (this is diagnosis, not repair —
/// SPEC-04's own matching rule still decides resolution).
#[test]
fn duplicate_placeholder_idx_across_a_slide_gets_diag() {
    let xml = slide_xml(&format!("{}{}", sp_with_ph_idx(7, 0), sp_with_ph_idx(8, 0)));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slide9.xml", &mut diags);
    assert_eq!(lp.tree.shapes.len(), 2);
    for s in &lp.tree.shapes {
        match s {
            ShapeNode::Shape(sp) => assert_eq!(sp.ph.as_ref().and_then(|p| p.idx), Some(0)),
            other => panic!("expected sp, got {other:?}"),
        }
    }
    let dup_count = diags
        .iter()
        .filter(|d| matches!(d, Diagnostic::DuplicatePlaceholder { idx: 0, .. }))
        .count();
    assert_eq!(
        dup_count, 1,
        "exactly one duplicate-placeholder diagnostic for idx 0: {diags:?}"
    );
    assert_emit_identity(&tree, &lp, "duplicate ph idx");
}

/// Negative case (the false-positive guard every diagnostic in this file
/// needs): two top-level shapes with *distinct* `p:ph@idx` values get no
/// `duplicate-placeholder` diagnostic at all.
#[test]
fn distinct_placeholder_idx_values_get_no_diag() {
    let xml = slide_xml(&format!("{}{}", sp_with_ph_idx(7, 0), sp_with_ph_idx(8, 1)));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let _lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| matches!(d, Diagnostic::DuplicatePlaceholder { .. })),
        "distinct idx values must not diagnose: {diags:?}"
    );
}

/// Scope pin: a placeholder `idx` repeated only *inside* a nested
/// `p:grpSp` (never at spTree's top level) is **not** flagged — this
/// check's scope deliberately matches
/// `xenon_layout::placeholder::placeholder_candidates`'s own
/// non-recursive top-level-only scan (real-world placeholders are never
/// authored inside a group; SPEC-04's own placeholder-matching algorithm
/// never looks inside one either). The nested shape's own `idx` still
/// lifts normally — this test would be vacuous otherwise.
#[test]
fn placeholder_idx_duplicated_only_inside_a_nested_group_is_not_flagged() {
    let group = format!(
        concat!(
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"9\" name=\"G\"/><p:cNvGrpSpPr/><p:nvPr/>",
            "</p:nvGrpSpPr><p:grpSpPr/>{}</p:grpSp>"
        ),
        sp_with_ph_idx(10, 0)
    );
    let xml = slide_xml(&format!("{}{}", sp_with_ph_idx(7, 0), group));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert_eq!(lp.tree.shapes.len(), 2);
    match &lp.tree.shapes[1] {
        ShapeNode::Group(g) => match &g.children[0] {
            ShapeNode::Shape(c) => assert_eq!(
                c.ph.as_ref().and_then(|p| p.idx),
                Some(0),
                "nested shape must really carry idx 0, or this test proves nothing"
            ),
            other => panic!("expected nested sp, got {other:?}"),
        },
        other => panic!("expected group, got {other:?}"),
    }
    assert!(
        !diags
            .iter()
            .any(|d| matches!(d, Diagnostic::DuplicatePlaceholder { .. })),
        "top-level-only scope must not flag a group-nested duplicate: {diags:?}"
    );
}

// ---------------------------------------------------- p:cSld/p:bg lift tests
//
// `LiftedPart::bg` -- promoted out of `csld_unknown` into its own typed
// `ChildRef` slot for `set_slide_background_and_reserialize`. None of the
// four real 00_smoke decks author a `p:bg` at all (confirmed directly
// against each fixture before writing this section), so
// `emit_identity_across_all_smoke_decks` above never previously exercised
// this field at all -- these are this crate's first p:bg-bearing lift
// fixtures.

/// `p:bg`, when present, must be captured as `p:cSld`'s own FIRST typed
/// child (ordinal 0), with `p:spTree` shifted to ordinal 1 -- ECMA's own
/// `CT_CommonSlideData` fixed sequence (`bg?, spTree, ...`). Also proves
/// the B.5 capture-identity contract holds at the `p:cSld` level with a
/// real `p:bg` present (`all_checkpoints`'s own updated `p:cSld` entry,
/// this section's own reason for existing).
#[test]
fn bg_present_is_captured_as_csld_first_typed_child_ordinal_shifted() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="336699"/></a:solidFill></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:sld>"#;
    let tree = parse(xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

    let bg = lp
        .bg
        .expect("p:bg must be captured as typed, not left in the bag");
    assert_eq!(
        bg.ordinal, 0,
        "p:bg must be ordinal 0 -- ECMA's own first-child position"
    );
    assert_eq!(
        lp.tree.at.ordinal, 1,
        "p:spTree must shift to ordinal 1 once p:bg joins the typed set"
    );
    assert_eq!(
        lp.csld_unknown.len(),
        0,
        "p:bg must be fully claimed out of the bag, not merely duplicated into it"
    );

    assert_emit_identity(&tree, &lp, "p:bg present, solid fill");
}

/// The common real-world case: no `p:bg` at all on this part (every real
/// 00_smoke fixture). `LiftedPart::bg` must be `None`, and `p:spTree`
/// must keep its own pre-existing ordinal 0 -- unaffected by `p:bg`
/// joining this crate's typed subset in the case where a part simply
/// never authors one.
#[test]
fn bg_absent_leaves_sptree_at_ordinal_zero_unaffected() {
    let xml = slide_xml("");
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(diags.is_empty());

    assert!(lp.bg.is_none(), "fixture authors no p:bg at all");
    assert_eq!(
        lp.tree.at.ordinal, 0,
        "p:spTree stays ordinal 0 when p:bg is absent"
    );

    assert_emit_identity(&tree, &lp, "p:bg absent");
}

/// `p:bgRef` (a style-matrix reference, no direct color at all) must
/// still be captured the same way `p:bgPr` is -- `LiftedPart::bg` only
/// ever records `p:bg`'s own provenance, never which of the two
/// `CT_Background` choice-group alternatives it holds, so this must be
/// indistinguishable from the `p:bgPr` case at the lift layer.
#[test]
fn bg_ref_variant_is_captured_identically_to_bg_pr() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:bg showMasterBg="0"><p:bgRef idx="1001"><a:schemeClr val="accent1"/></p:bgRef></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:sld>"#;
    let tree = parse(xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(diags.is_empty());

    let bg = lp
        .bg
        .expect("p:bg must be captured as typed even for the bgRef variant");
    assert_eq!(bg.ordinal, 0);

    assert_emit_identity(
        &tree,
        &lp,
        "p:bg present, bgRef variant, showMasterBg=\"0\"",
    );
}

/// `p:cSld`-level content AFTER `p:spTree` (`p:custDataLst`/`p:controls`/
/// `p:extLst`) must still round-trip correctly once `p:bg` has shifted
/// `p:spTree`'s own ordinal from 0 to 1 -- the concrete B.5 proof that
/// every `AfterTyped` bag anchor at this level was recomputed against the
/// NEW ordinal, not left pointing at the old one.
#[test]
fn bg_present_preserves_trailing_csld_content_after_the_ordinal_shift() {
    let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:bg><p:bgPr><a:noFill/></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree><p:custDataLst/></p:cSld></p:sld>"#;
    let tree = parse(xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);
    assert!(diags.is_empty());

    assert!(lp.bg.is_some());
    assert_eq!(
        lp.csld_unknown.len(),
        1,
        "p:custDataLst stays in the bag, unclaimed"
    );

    assert_emit_identity(
        &tree,
        &lp,
        "p:bg present, trailing p:custDataLst after p:spTree",
    );
}

/// `GraphicFrame::ole_spid` is mined whether the `p:oleObj` is authored as
/// a **direct** child of `a:graphicData` or wrapped one markup-
/// compatibility level down inside `mc:AlternateContent/mc:Choice`.
///
/// Both forms are written by real PowerPoint. The direct one is what
/// `Test_Examples/pptx/poi_45541_Footer.pptx` slide1 authors; the wrapped
/// one is what `Test_Examples/pptx/poi_alterman_security.pptx`'s own
/// `slideLayout1` authors for both of its OLE frames, reduced here to the
/// element nesting that matters. `ole_spid` is the only key
/// `xenon_core::vml`'s legacy-preview lookup has, so a frame that mines
/// `None` can never resolve the picture PowerPoint paints in its place --
/// it falls through to the placeholder grid instead. That was the whole
/// defect on that fixture, which is why the wrapped form is pinned here
/// rather than left to the end-to-end render test alone.
#[test]
fn ole_spid_is_mined_from_a_direct_and_from_an_mc_alternatecontent_wrapped_oleobj() {
    let frame = |inner: &str, cnvpr: u32| {
        format!(
            concat!(
                "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{}\" name=\"\"/>",
                "<p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>",
                "<p:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"100\" cy=\"100\"/></p:xfrm>",
                "<a:graphic><a:graphicData ",
                "uri=\"http://schemas.openxmlformats.org/presentationml/2006/ole\">",
                "{}",
                "</a:graphicData></a:graphic></p:graphicFrame>"
            ),
            cnvpr, inner
        )
    };
    let direct = frame(r#"<p:oleObj spid="_x0000_s584709" name="Object" r:id="rId2"/>"#, 30);
    let wrapped = frame(
        concat!(
            "<mc:AlternateContent ",
            "xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">",
            "<mc:Choice xmlns:v=\"urn:schemas-microsoft-com:vml\" Requires=\"v\">",
            "<p:oleObj spid=\"_x0000_s37899\" name=\"Image\" r:id=\"rId3\"><p:embed/></p:oleObj>",
            "</mc:Choice><mc:Fallback>",
            "<p:oleObj name=\"Image\" r:id=\"rId3\"><p:embed/></p:oleObj>",
            "</mc:Fallback></mc:AlternateContent>"
        ),
        31,
    );
    let xml = slide_xml(&format!("{direct}{wrapped}"));
    let tree = parse(&xml);
    let mut diags = Vec::new();
    let lp = lift_ok(&tree, "/ppt/slides/slideX.xml", &mut diags);

    let spids: Vec<Option<&str>> = lp
        .tree
        .shapes
        .iter()
        .map(|n| match n {
            ShapeNode::GraphicFrame(gf) => gf.ole_spid.as_deref(),
            other => panic!("expected two graphic frames, got {other:?}"),
        })
        .collect();
    assert_eq!(
        spids,
        vec![Some("_x0000_s584709"), Some("_x0000_s37899")],
        "both the direct and the mc:AlternateContent-wrapped p:oleObj mine \
         their own spid; the wrapped one takes mc:Choice's, in document order"
    );

    assert_emit_identity(&tree, &lp, "direct and mc-wrapped p:oleObj frames");
}
