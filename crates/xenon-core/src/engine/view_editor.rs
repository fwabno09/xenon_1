//! What an editor asks after every change, answered in one call each.
//!
//! An editor that has just changed a slide wants to know where every shape
//! on it now is, and one that has reordered, added or removed slides wants
//! to know what each slide now is. Both are already answerable through
//! [`Engine::model_view`] -- one `"slide"` query, then one `"shape"` query
//! per shape; or one `"slide"` query per slide -- but a slide of thirty
//! shapes then costs thirty-one calls, and across a process boundary
//! thirty-one round trips, after every single edit.
//!
//! The two methods here are those same queries, run in one call and joined
//! into one answer. Every view in the answer is `model_view`'s own text,
//! byte for byte, so nothing here can come to disagree with it. Like
//! [`Engine::slide_text_layout`], they are Rust-surface helpers for an
//! editor and not among App L C.2's frozen calls.
//!
//! One thing rides along that no view carries, because only an editor
//! asks it: where each text box's text sits, and what an empty box's text
//! will look like (`text_boxes`, [`Engine::text_boxes_json`]); and what is
//! in each table (`tables`, [`Engine::tables_json`]).

use super::Engine;
use crate::error::{json_string, XnError};
use xenon_model::lift::lift_part;
use xenon_model::tree::ShapeNode;

/// One shape's place in a slide's flattened shape list.
struct ShapeRow {
    hex: String,
    kind: &'static str,
    depth: u32,
}

/// The shapes of a slide in drawing order, a group followed by what is in
/// it, each with how many groups deep it sits. The element names are the
/// ones the `"slide"` view gives as `node_kind`.
fn flatten(nodes: &[ShapeNode], depth: u32, out: &mut Vec<ShapeRow>) {
    for node in nodes {
        let kind = match node {
            ShapeNode::Shape(_) => "sp",
            ShapeNode::Picture(_) => "pic",
            ShapeNode::Connector(_) => "cxnSp",
            ShapeNode::GraphicFrame(_) => "graphicFrame",
            ShapeNode::Group(_) => "grpSp",
        };
        out.push(ShapeRow {
            hex: node.id().to_hex(),
            kind,
            depth,
        });
        if let ShapeNode::Group(group) = node {
            flatten(&group.children, depth + 1, out);
        }
    }
}

impl Engine {
    /// The `"slide"` view of slide `slide` (0-based) and, with it, the
    /// `"shape"` view of every shape on that slide:
    ///
    /// ```json
    /// {"slide": <the "slide" view>,
    ///  "shapes": [{"object_id": "..", "node_kind": "sp", "depth": 0,
    ///              "shape": <the "shape" view>}, ..],
    ///  "text_boxes": {"<object id>": {"anchor": "..", "typed": ..}, ..},
    ///  "tables": {"<object id>": {"cols": [..], "rows": [..], "cells": ..}, ..}}
    /// ```
    ///
    /// `shapes` is the slide's shape tree flattened in drawing order, a
    /// group followed by its members one `depth` further in. A shape the
    /// `"shape"` view refuses carries `"refused": <the error record>` in
    /// place of `"shape"`, so one shape that cannot be described does not
    /// cost the answer for the others. `text_boxes` has an entry for each
    /// shape that has a text body -- see [`Engine::text_boxes_json`] -- and
    /// `tables` one for each table: its grid and what each cell holds --
    /// see [`Engine::tables_json`].
    ///
    /// # Errors
    /// What the `"slide"` view returns for this index: `E_RANGE` when it
    /// is outside the deck.
    pub fn slide_shapes_json(&mut self, slide: u32) -> Result<String, XnError> {
        let slide_view = self.model_view(&format!("{{\"kind\":\"slide\",\"index\":{slide}}}"))?;
        let part = self.slide_part_name(slide);
        let rows = part
            .as_deref()
            .map_or_else(Vec::new, |p| self.shape_rows(p));
        let mut out = String::with_capacity(slide_view.len() + rows.len() * 700 + 32);
        out.push_str("{\"slide\":");
        out.push_str(&slide_view);
        out.push_str(",\"shapes\":[");
        for (i, row) in rows.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let id = json_string(&row.hex);
            out.push_str(&format!(
                "{{\"object_id\":{id},\"node_kind\":\"{}\",\"depth\":{},",
                row.kind, row.depth
            ));
            match self.model_view(&format!("{{\"kind\":\"shape\",\"object_id\":{id}}}")) {
                Ok(view) => {
                    out.push_str("\"shape\":");
                    out.push_str(&view);
                }
                Err(refusal) => {
                    out.push_str("\"refused\":");
                    out.push_str(refusal.record());
                }
            }
            out.push('}');
        }
        out.push_str("],\"text_boxes\":");
        match part.as_deref() {
            Some(part) => out.push_str(&self.text_boxes_json(part)),
            None => out.push_str("{}"),
        }
        out.push_str(",\"tables\":");
        match part.as_deref() {
            Some(part) => out.push_str(&self.tables_json(part)),
            None => out.push_str("{}"),
        }
        out.push('}');
        Ok(out)
    }

    /// The `"slide"` view of every slide, in presentation order:
    /// `{"slides": [<the "slide" view of slide 0>, ..]}`. A slide whose
    /// view cannot be given is `null` in its place, so the list always has
    /// one entry per slide.
    pub fn slides_json(&mut self) -> String {
        let count = self.slide_count();
        let mut out = String::from("{\"slides\":[");
        for slide in 0..count {
            if slide > 0 {
                out.push(',');
            }
            match self.model_view(&format!("{{\"kind\":\"slide\",\"index\":{slide}}}")) {
                Ok(view) => out.push_str(&view),
                Err(_) => out.push_str("null"),
            }
        }
        out.push_str("]}");
        out
    }

    /// The shapes of the slide at `part`, flattened; none when its part
    /// does not lift.
    fn shape_rows(&self, part: &str) -> Vec<ShapeRow> {
        let mut rows = Vec::new();
        let Some(tree) = self
            .package
            .part(part)
            .and_then(|p| p.xml(&self.xml_limits).ok())
        else {
            return rows;
        };
        let mut diags = Vec::new();
        if let Ok(Some(lifted)) = lift_part(tree, part, &mut diags) {
            flatten(&lifted.tree.shapes, 0, &mut rows);
        }
        rows
    }
}
