//! Pictures for an editor's hand: a slide taken apart so that the shapes
//! being dragged can follow the pointer, and a slide as it WOULD be after
//! a change that has not been made.
//!
//! Neither changes the document. Each renders a copy of it -- with some
//! shapes hidden, or with a transaction applied -- and throws the copy
//! away; the open document, its change set and its history are as they
//! were. And every pixel either returns is this engine's own: the layers
//! are whole renders, or the part of one render that another does not
//! have ([`xenon_raster::raster::cut_out_png`]), never anything drawn by
//! a second hand.
//!
//! Like [`Engine::slide_text_layout`], these are Rust-surface helpers for
//! an editor and not among App L C.2's frozen calls.

use super::{find_shape_by_hex, slide_index_range_error, Blob, Engine};
use crate::error::{map_edit_error, map_render_slide_error, XnError};
use crate::render::render_slide_png_with_theme;
use xenon_model::edit::with_shapes_hidden;
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;
use xenon_raster::raster::cut_out_png;
pub use xenon_raster::raster::CutOut;

/// A slide in layers, for showing some of its shapes being moved.
///
/// Laid one over the other in this order -- the backdrop, the lifted
/// shapes, the shapes above them -- with nothing moved, they are the
/// slide as it is. Moving the middle layer shows the lifted shapes
/// somewhere else, passing under what lies over them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiftedLayers {
    /// The slide with neither the lifted shapes nor the ones named as
    /// lying over them: the ground the other layers lie on. A PNG the
    /// size of the slide's own render.
    pub backdrop_png: Vec<u8>,
    /// The lifted shapes by themselves, whole -- including whatever part
    /// of them the shapes above cover. `None` when they draw nothing.
    pub lifted: Option<CutOut>,
    /// The shapes named as lying over the lifted ones, by themselves.
    /// `None` when none were named, or they draw nothing.
    pub above: Option<CutOut>,
}

impl Engine {
    /// Take slide `slide` (0-based) apart round the shapes `lifted`: the
    /// slide without them, and them without the slide.
    ///
    /// `above` names shapes that lie over the lifted ones where they are
    /// now. They are taken out of the backdrop too and returned as a
    /// layer of their own, so that the lifted shapes can be shown whole
    /// and still under them. Leave it empty when nothing lies over the
    /// lifted shapes: the answer then costs one render instead of two.
    ///
    /// `full_png`, when the caller already has it, is the render of this
    /// slide as it is at the scale `opts_json` names ([`Engine::render_png`]
    /// with the same options); it saves drawing the slide again. It is
    /// the caller's to keep in step with the document.
    ///
    /// Ids are object ids in hex, of shapes of any kind and at any depth
    /// on this slide.
    ///
    /// # Errors
    /// `E_INVALID_ARG` for options [`Engine::render_png`] would refuse,
    /// `E_RANGE` for a slide outside the deck, `E_UNKNOWN_OBJECT` for an
    /// id that names no shape on this slide, and whatever a render of the
    /// slide returns.
    pub fn lift_shapes_png(
        &self,
        slide: u32,
        opts_json: &str,
        lifted: &[&str],
        above: &[&str],
        full_png: Option<&[u8]>,
    ) -> Result<LiftedLayers, XnError> {
        const STAGE: &str = "lift_shapes_png";
        let scale_fx = crate::render_opts::parse_render_opts(STAGE, opts_json)?.scale_fx;
        let part = self.slide_part_name(slide).ok_or_else(|| {
            slide_index_range_error(STAGE, slide, self.ordered_slide_part_names().len())
        })?;
        let lifted = self.shapes_on(&part, lifted)?;
        let above = self.shapes_on(&part, above)?;

        // The slide with `hidden` left out.
        let without = |hidden: &[ObjectId]| -> Result<Vec<u8>, XnError> {
            let bytes = with_shapes_hidden(&self.current, &part, hidden)
                .map_err(|e| map_edit_error(STAGE, &e))?;
            render_slide_png_with_theme(&bytes, &part, scale_fx)
                .map_err(|e| map_render_slide_error(STAGE, &e))
        };

        // The slide as it is: the caller's picture of it, or one drawn now.
        let drawn;
        let full = match full_png {
            Some(png) => png,
            None => {
                drawn = without(&[])?;
                &drawn
            }
        };

        if above.is_empty() {
            let backdrop_png = without(&lifted)?;
            return Ok(LiftedLayers {
                lifted: cut_out_png(full, &backdrop_png),
                above: None,
                backdrop_png,
            });
        }

        // With what lies over them out of the way, the lifted shapes are
        // whole; and what lies over them is what the slide as it is has
        // that this picture has not. Laid back in order the three are
        // then the slide as it is, exactly.
        let uncovered = without(&above)?;
        let mut both = lifted.clone();
        both.extend(&above);
        let backdrop_png = without(&both)?;
        Ok(LiftedLayers {
            lifted: cut_out_png(&uncovered, &backdrop_png),
            above: cut_out_png(full, &uncovered),
            backdrop_png,
        })
    }

    /// The picture of slide `slide` as it would be after `txn_json`, a
    /// transaction [`Engine::apply_transaction`] takes -- without applying
    /// it. An editor shows it while a shape is being resized, so that the
    /// text can be seen fitting itself to the box before the box is let
    /// go.
    ///
    /// The transaction is applied to a copy of the document, opened for
    /// the purpose and dropped afterwards: this document, its change set
    /// and its history are not touched, whatever the transaction does and
    /// whether or not it is accepted.
    ///
    /// # Errors
    /// What [`Engine::apply_transaction`] returns for a transaction it
    /// refuses, and what [`Engine::render_png`] returns for the slide and
    /// options.
    pub fn preview_png(
        &self,
        txn_json: &str,
        slide: u32,
        opts_json: &str,
    ) -> Result<Vec<u8>, XnError> {
        let blobs = [Blob {
            name: "document",
            bytes: &self.current,
        }];
        let mut copy = Engine::open(&blobs, "{}")?;
        copy.apply_transaction(txn_json)?;
        copy.render_png(slide, opts_json)
    }

    /// The shapes of slide part `part` that `hexes` name, in the order
    /// given, each once.
    fn shapes_on(&self, part: &str, hexes: &[&str]) -> Result<Vec<ObjectId>, XnError> {
        let mut found: Vec<ObjectId> = Vec::with_capacity(hexes.len());
        if hexes.is_empty() {
            return Ok(found);
        }
        let shapes = self
            .package
            .part(part)
            .and_then(|p| p.xml(&self.xml_limits).ok())
            .and_then(|tree| {
                let mut diags = Vec::new();
                lift_part(tree, part, &mut diags).ok().flatten()
            })
            .map(|lifted| lifted.tree.shapes)
            .unwrap_or_default();
        for hex in hexes {
            let id = find_shape_by_hex(&shapes, &hex.to_lowercase())
                .ok_or_else(|| crate::model_view::unknown_object_error(hex))?;
            if !found.contains(&id) {
                found.push(id);
            }
        }
        Ok(found)
    }
}
