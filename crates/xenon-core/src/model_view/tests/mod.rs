//! `model_view`'s own tests: the query reader, then each kind's response.

mod query;
mod shape;
mod text;

use super::*;
use xenon_model::object_id::ObjectId;
use xenon_model::tree::{ChildRef, GraphicFrame, GroupShape, Picture, SrcRect};

fn at() -> ChildRef {
    ChildRef {
        ordinal: 0,
        node: 0,
    }
}

fn bare_shape(key: &str, cnvpr_id: u32, name: &str) -> Shape {
    Shape {
        id: ObjectId::from_key(key),
        cnvpr_id,
        name: name.to_string(),
        ph: None,
        sp_pr: None,
        body: None,
        unknown_attrs: vec![],
        unknown: UnknownBag::default(),
        at: at(),
    }
}

fn bare_picture(key: &str) -> Picture {
    Picture {
        id: ObjectId::from_key(key),
        cnvpr_id: 9,
        name: "Pic".to_string(),
        ph: None,
        image_rel: None,
        image_link: None,
        src_rect: SrcRect::default(),
        grayscale: false,
        sp_pr: None,
        unknown_attrs: vec![],
        unknown: UnknownBag::default(),
        at: at(),
    }
}

fn bare_graphic_frame(key: &str) -> GraphicFrame {
    GraphicFrame {
        id: ObjectId::from_key(key),
        cnvpr_id: 9,
        name: "Frame".to_string(),
        ph: None,
        xfrm: None,
        graphic_ref: None,
        table: None,
        ole_spid: None,
        unknown_attrs: vec![],
        unknown: UnknownBag::default(),
        at: at(),
    }
}

fn bare_group(key: &str, children: Vec<ShapeNode>) -> GroupShape {
    GroupShape {
        id: ObjectId::from_key(key),
        cnvpr_id: 9,
        name: "Group".to_string(),
        grp_sp_pr: None,
        children,
        unknown_attrs: vec![],
        unknown: UnknownBag::default(),
        at: at(),
    }
}

fn bag_with_span(xml: &str) -> UnknownBag {
    let mut bag = UnknownBag::default();
    bag.push(xenon_xml::emit::Anchor::AtEnd, xml.as_bytes().to_vec());
    bag
}
