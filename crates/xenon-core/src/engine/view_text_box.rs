//! What an editor asks about a shape's text BOX, as against its text.
//!
//! Two things the `"text"` view does not say, because neither is about
//! text that is there:
//!
//! * **where in the box the text sits** -- at the top, in the middle or at
//!   the bottom. A box nobody has typed in still has an answer, and an
//!   editor has to put its caret there;
//! * **what text typed into an EMPTY box will look like** -- its size,
//!   colour, typeface, alignment and bullet. A placeholder states none of
//!   that itself: it comes down the chain from the layout, the master and
//!   the theme. An editor needs it twice: to show the box's "click to add"
//!   prompt the way the text will look, and to show the first letter typed
//!   the way the engine is going to draw it.
//!
//! Both are answered by the resolvers the picture is drawn from. The
//! second is put to them in the only form they take: a copy of the slide
//! in which each empty box holds one letter. So the answer is, by
//! construction, the one they give once a letter really is there.

use super::view_chain::TextChain;
use super::Engine;
use crate::error::json_string;
use crate::model_view::{align_kind_wire_str, TextBulletView};
use crate::text::{
    resolve_slide_paragraph_aligns_with_provenance, resolve_slide_paragraph_bullets_with_chain,
    resolve_slide_run_styles, resolve_slide_text_insets_with_chain,
    resolve_slide_text_runs_with_chain,
};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_model::tree::{AnchorKind, ChildRef, Run, RunKind, ShapeNode, ShapeTree, TextBody};
use xenon_xml::emit::UnknownBag;
use xenon_xml::rawtree::RawTree;

/// The letter an empty box is asked about. Which letter it is does not
/// matter: nothing read back depends on its shape.
const LETTER: &str = "x";

/// `a:bodyPr@anchor`'s own spelling.
fn anchor_wire_str(anchor: AnchorKind) -> &'static str {
    match anchor {
        AnchorKind::Top => "t",
        AnchorKind::Center => "ctr",
        AnchorKind::Bottom => "b",
        AnchorKind::Justify => "just",
        AnchorKind::Distribute => "dist",
    }
}

/// Whether a text body shows nothing: no run of it has a character. The
/// rule the `"shape"` view's `has_text` follows.
fn is_empty(body: &TextBody) -> bool {
    !body
        .paragraphs
        .iter()
        .any(|p| p.runs.iter().any(|r| !r.text.is_empty()))
}

/// Put one letter into the first paragraph of `body`, where typing would
/// put it: into the run already there, which keeps its own properties, or
/// into a new and plain one -- what `insert_run` makes. False when that
/// paragraph cannot be typed in as it stands: there is none, or it opens
/// with a line break or a field.
fn put_letter(body: &mut TextBody) -> bool {
    let Some(first) = body.paragraphs.first_mut() else {
        return false;
    };
    match first.runs.first_mut() {
        Some(run) if matches!(run.kind, RunKind::Text) => run.text = LETTER.to_string(),
        Some(_) => return false,
        None => first.runs.push(Run {
            kind: RunKind::Text,
            text: LETTER.to_string(),
            t: None,
            r_pr: None,
            unknown_attrs: Vec::new(),
            unknown: UnknownBag::new(),
            // The copy is read by the resolvers and thrown away: nothing
            // is ever written through this run's place in a source tree,
            // and it has none.
            at: ChildRef {
                ordinal: 0,
                node: 0,
            },
        }),
    }
    true
}

/// Give every empty text body under `nodes` its one letter, and take the
/// runs of every other body away: the resolvers then answer for the
/// letters alone, and do no work on text nobody asked about. `out` gets
/// the id of each shape given a letter.
fn letter_the_empty(nodes: &mut [ShapeNode], out: &mut Vec<ObjectId>) {
    for node in nodes {
        match node {
            ShapeNode::Shape(shape) | ShapeNode::Connector(shape) => {
                let id = shape.id;
                let Some(body) = shape.body.as_mut() else {
                    continue;
                };
                if is_empty(body) && put_letter(body) {
                    out.push(id);
                } else {
                    for paragraph in &mut body.paragraphs {
                        paragraph.runs.clear();
                    }
                }
            }
            ShapeNode::Group(group) => letter_the_empty(&mut group.children, out),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

/// What text typed into an empty box will look like.
struct TypedLook {
    align: &'static str,
    sz_centipt: i32,
    color: (u8, u8, u8),
    typeface: Option<String>,
    bullet: TextBulletView,
}

impl TypedLook {
    fn json(&self) -> String {
        let (r, g, b) = self.color;
        format!(
            "{{\"align\":{},\"sz_centipt\":{},\"color\":\"{r:02X}{g:02X}{b:02X}\",\
             \"typeface\":{},\"bullet\":{}}}",
            json_string(self.align),
            self.sz_centipt,
            self.typeface
                .as_deref()
                .map_or_else(|| "null".to_string(), json_string),
            self.bullet.json(),
        )
    }
}

/// The look of typed text for every empty text body of the slide `tree`:
/// the first paragraph's, which is where typing starts.
fn typed_looks(
    tree: &ShapeTree,
    slide_raw: &RawTree,
    chain: &TextChain<'_>,
) -> Vec<(ObjectId, TypedLook)> {
    let mut lettered = tree.clone();
    let mut ids = Vec::new();
    letter_the_empty(&mut lettered.shapes, &mut ids);
    if ids.is_empty() {
        return Vec::new();
    }
    let (layout, master) = (chain.layout.as_ref(), chain.master.as_ref());
    let runs = resolve_slide_text_runs_with_chain(
        &lettered,
        layout,
        master,
        chain.master_raw,
        Some(slide_raw),
        chain.presentation_raw,
        &chain.clr_map,
        &chain.scheme,
    );
    let styles = resolve_slide_run_styles(&lettered, &chain.font_scheme);
    let aligns = resolve_slide_paragraph_aligns_with_provenance(
        &lettered,
        layout,
        master,
        chain.master_raw,
        chain.presentation_raw,
    );
    let bullets =
        resolve_slide_paragraph_bullets_with_chain(&lettered, layout, master, chain.master_raw);

    ids.into_iter()
        .filter_map(|id| {
            let run = runs
                .iter()
                .find(|r| r.shape_id == id && r.paragraph_index == 0 && r.run_index == 0)?;
            let align = aligns
                .iter()
                .find(|a| a.shape_id == id && a.paragraph_index == 0)?;
            let look = TypedLook {
                align: align_kind_wire_str(align.align),
                sz_centipt: run.sz_centipt,
                color: (run.color.r, run.color.g, run.color.b),
                typeface: styles
                    .iter()
                    .find(|s| s.shape_id == id && s.paragraph_index == 0 && s.run_index == 0)
                    .and_then(|s| s.typeface.clone()),
                bullet: TextBulletView::of(
                    bullets
                        .iter()
                        .find(|b| b.shape_id == id && b.paragraph_index == 0)
                        .and_then(|b| b.kind.as_ref()),
                ),
            };
            Some((id, look))
        })
        .collect()
}

impl Engine {
    /// The text boxes of the slide at `part_name`, as one JSON object
    /// keyed by object id, in drawing order:
    ///
    /// ```json
    /// {"<hex>": {"anchor": "ctr",
    ///            "typed": {"align": "l", "sz_centipt": 4400,
    ///                      "color": "1F2937", "typeface": "Calibri Light",
    ///                      "bullet": "none"}},
    ///  "<hex>": {"anchor": "t", "typed": null}}
    /// ```
    ///
    /// One entry for each shape with a text body. `anchor` is where its
    /// text sits (`t`, `ctr`, `b`, `just` or `dist`), resolved as the
    /// picture resolves it: the shape's own, else its placeholder's on the
    /// layout or the master, else the top. `typed` is `null` for a box
    /// that has text; for an empty one it is what text typed into it will
    /// look like -- `bullet` in the words `set_paragraph_bullet` takes,
    /// `typeface` the name asked for, `null` when none resolves.
    ///
    /// `{}` when the slide's part is not there or does not lift.
    pub(super) fn text_boxes_json(&self, part_name: &str) -> String {
        let Some(slide_raw) = self
            .package
            .part(part_name)
            .and_then(|p| p.xml(&self.xml_limits).ok())
        else {
            return "{}".to_string();
        };
        let mut diags = Vec::new();
        let Ok(Some(lifted)) = lift_part(slide_raw, part_name, &mut diags) else {
            return "{}".to_string();
        };
        let chain = self.text_chain(part_name, slide_raw);
        let anchors = resolve_slide_text_insets_with_chain(
            &lifted.tree,
            chain.layout.as_ref(),
            chain.master.as_ref(),
        );
        let looks = typed_looks(&lifted.tree, slide_raw, &chain);

        let mut out = String::from("{");
        for (i, (id, insets)) in anchors.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let typed = looks
                .iter()
                .find(|(looked, _)| looked == id)
                .map_or_else(|| "null".to_string(), |(_, look)| look.json());
            out.push_str(&format!(
                "{}:{{\"anchor\":\"{}\",\"typed\":{typed}}}",
                json_string(&id.to_hex()),
                anchor_wire_str(insets.anchor),
            ));
        }
        out.push('}');
        out
    }
}
