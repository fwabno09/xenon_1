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
//! Both are *jobs* (see [`super::jobs`]): made from the engine in a
//! moment, run away from it. Taking a slide apart is two or three renders
//! and a preview is an open, an edit and a render; an editor asks for
//! them while the pointer is merely near a shape, and they must not hold
//! up the edit the person then makes.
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

/// The name these calls report themselves under in an error.
const STAGE: &str = "lift_shapes_png";

/// A slide in layers, for showing some of its shapes being moved.
///
/// Laid one over the other in this order -- the backdrop, the lifted
/// shapes, the shapes above them -- with nothing moved, they are the
/// slide as it is, pixel for pixel. Moving the middle layer shows the
/// lifted shapes somewhere else, passing under what lies over them.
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

/// One slide to be taken apart round some of its shapes, away from the
/// engine: [`Engine::lift_job`] makes it, [`LiftJob::run`] does it.
///
/// The three pictures it is made of can also be drawn one by one
/// ([`LiftJob::full`], [`LiftJob::uncovered`], [`LiftJob::backdrop`]) --
/// they do not depend on each other, so an owner with threads to spare
/// can draw them side by side -- and then put together
/// ([`LiftJob::layers`]).
#[derive(Debug, Clone)]
pub struct LiftJob {
    bytes: Vec<u8>,
    part: String,
    scale_fx: i64,
    lifted: Vec<ObjectId>,
    above: Vec<ObjectId>,
}

impl LiftJob {
    /// The slide with `hidden` left out.
    fn without(&self, hidden: &[ObjectId]) -> Result<Vec<u8>, XnError> {
        if hidden.is_empty() {
            return render_slide_png_with_theme(&self.bytes, &self.part, self.scale_fx)
                .map_err(|e| map_render_slide_error(STAGE, &e));
        }
        let bytes = with_shapes_hidden(&self.bytes, &self.part, hidden)
            .map_err(|e| map_edit_error(STAGE, &e))?;
        render_slide_png_with_theme(&bytes, &self.part, self.scale_fx)
            .map_err(|e| map_render_slide_error(STAGE, &e))
    }

    /// The slide as it is.
    ///
    /// # Errors
    /// What a render of the slide returns.
    pub fn full(&self) -> Result<Vec<u8>, XnError> {
        self.without(&[])
    }

    /// The slide without the shapes that lie over the lifted ones, so
    /// that the lifted ones are whole in it. `None` when no shape was
    /// named as lying over them: the slide as it is then serves.
    ///
    /// # Errors
    /// What a render of the slide returns.
    pub fn uncovered(&self) -> Result<Option<Vec<u8>>, XnError> {
        if self.above.is_empty() {
            return Ok(None);
        }
        self.without(&self.above).map(Some)
    }

    /// The slide with neither the lifted shapes nor the ones over them.
    ///
    /// # Errors
    /// What a render of the slide returns.
    pub fn backdrop(&self) -> Result<Vec<u8>, XnError> {
        let mut both = self.lifted.clone();
        both.extend(&self.above);
        self.without(&both)
    }

    /// The layers, from the pictures this job's other methods draw. The
    /// lifted shapes are what the uncovered slide has that the backdrop
    /// has not; what lies over them is what the slide as it is has that
    /// the uncovered slide has not. Laid back in order the three are then
    /// the slide as it is, exactly.
    #[must_use]
    pub fn layers(full: &[u8], uncovered: Option<&[u8]>, backdrop_png: Vec<u8>) -> LiftedLayers {
        match uncovered {
            None => LiftedLayers {
                lifted: cut_out_png(full, &backdrop_png),
                above: None,
                backdrop_png,
            },
            Some(uncovered) => LiftedLayers {
                lifted: cut_out_png(uncovered, &backdrop_png),
                above: cut_out_png(full, uncovered),
                backdrop_png,
            },
        }
    }

    /// Take the slide apart, one picture after another. `full_png`, when
    /// the caller already has it, is the render of this slide as it is at
    /// this job's scale; it saves drawing the slide again.
    ///
    /// # Errors
    /// What a render of the slide returns.
    pub fn run(&self, full_png: Option<&[u8]>) -> Result<LiftedLayers, XnError> {
        let drawn;
        let full = match full_png {
            Some(png) => png,
            None => {
                drawn = self.full()?;
                &drawn
            }
        };
        let uncovered = self.uncovered()?;
        Ok(Self::layers(full, uncovered.as_deref(), self.backdrop()?))
    }
}

/// One slide to be drawn as a transaction would leave it, away from the
/// engine: [`Engine::preview_job`] makes it, [`PreviewJob::run`] draws it.
#[derive(Debug, Clone)]
pub struct PreviewJob {
    bytes: Vec<u8>,
    txn_json: String,
    slide: u32,
    opts_json: String,
}

impl PreviewJob {
    /// Draw the preview. The transaction is applied to this job's own
    /// copy of the document, opened for the purpose and dropped after.
    ///
    /// # Errors
    /// What [`Engine::apply_transaction`] returns for a transaction it
    /// refuses, and what [`Engine::render_png`] returns for the slide and
    /// options.
    pub fn run(&self) -> Result<Vec<u8>, XnError> {
        let blobs = [Blob {
            name: "document",
            bytes: &self.bytes,
        }];
        let mut copy = Engine::open(&blobs, "{}")?;
        copy.apply_transaction(&self.txn_json)?;
        copy.render_png(self.slide, &self.opts_json)
    }
}

impl Engine {
    /// Slide `slide` (0-based) to be taken apart round the shapes
    /// `lifted`: the slide without them, and them without the slide.
    ///
    /// `above` names shapes drawn over the lifted ones. They are taken
    /// out of the backdrop too and returned as a layer of their own, so
    /// that the lifted shapes can be shown whole and still under them.
    /// Leave it empty when nothing is drawn over the lifted shapes: the
    /// answer then costs one render instead of two.
    ///
    /// Ids are object ids in hex, of shapes of any kind and at any depth
    /// on this slide.
    ///
    /// # Errors
    /// `E_INVALID_ARG` for options [`Engine::render_png`] would refuse,
    /// `E_RANGE` for a slide outside the deck, and `E_UNKNOWN_OBJECT` for
    /// an id that names no shape on this slide.
    pub fn lift_job(
        &self,
        slide: u32,
        opts_json: &str,
        lifted: &[&str],
        above: &[&str],
    ) -> Result<LiftJob, XnError> {
        let scale_fx = crate::render_opts::parse_render_opts(STAGE, opts_json)?.scale_fx;
        let part = self.slide_part_name(slide).ok_or_else(|| {
            slide_index_range_error(STAGE, slide, self.ordered_slide_part_names().len())
        })?;
        Ok(LiftJob {
            lifted: self.shapes_on(&part, lifted)?,
            above: self.shapes_on(&part, above)?,
            bytes: self.current.clone(),
            part,
            scale_fx,
        })
    }

    /// [`Engine::lift_job`], run at once: the slide taken apart.
    /// `full_png` is as for [`LiftJob::run`].
    ///
    /// # Errors
    /// What [`Engine::lift_job`] and [`LiftJob::run`] return.
    pub fn lift_shapes_png(
        &self,
        slide: u32,
        opts_json: &str,
        lifted: &[&str],
        above: &[&str],
        full_png: Option<&[u8]>,
    ) -> Result<LiftedLayers, XnError> {
        self.lift_job(slide, opts_json, lifted, above)?
            .run(full_png)
    }

    /// The picture of slide `slide` as it would be after `txn_json`, a
    /// transaction [`Engine::apply_transaction`] takes -- without applying
    /// it -- as a job. An editor shows such pictures while a shape is
    /// being resized, so that its text can be seen fitting itself to the
    /// box before the box is let go.
    ///
    /// This document, its change set and its history are not touched,
    /// whatever the transaction does and whether or not it is accepted:
    /// the job works on its own copy.
    #[must_use]
    pub fn preview_job(&self, txn_json: &str, slide: u32, opts_json: &str) -> PreviewJob {
        PreviewJob {
            bytes: self.current.clone(),
            txn_json: txn_json.to_string(),
            slide,
            opts_json: opts_json.to_string(),
        }
    }

    /// [`Engine::preview_job`], run at once.
    ///
    /// # Errors
    /// What [`PreviewJob::run`] returns.
    pub fn preview_png(
        &self,
        txn_json: &str,
        slide: u32,
        opts_json: &str,
    ) -> Result<Vec<u8>, XnError> {
        self.preview_job(txn_json, slide, opts_json).run()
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
