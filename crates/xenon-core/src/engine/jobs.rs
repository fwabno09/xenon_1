//! Pictures drawn away from the engine.
//!
//! A render reads the document and changes nothing in it, yet
//! [`Engine::render_png`] needs the engine for as long as the picture
//! takes -- and an application that keeps one engine behind one lock then
//! draws one picture at a time, with every edit and every question waiting
//! behind whichever picture is being drawn.
//!
//! A *job* is everything one picture needs, copied out of the engine in a
//! moment. Its owner lets go of the engine and runs the job wherever it
//! likes, several at once if it likes: the job holds its own copy of the
//! document's bytes, so nothing it does can touch the engine and nothing
//! the engine does afterwards can touch it. What a job draws is the
//! document as it was when the job was made; whether that is still the
//! document is the owner's to know.
//!
//! A job runs the same pipeline with the same arguments as the call it
//! stands in for, so their pictures are the same bytes.

use super::Engine;
use crate::error::{map_render_slide_error, XnError};
use crate::render::render_slide_png_with_theme;

/// One [`Engine::render_png`], to be run away from the engine.
#[derive(Debug, Clone)]
pub struct RenderJob {
    bytes: Vec<u8>,
    part_name: String,
    scale_fx: i64,
}

impl Engine {
    /// The render [`Engine::render_png`] would make for these arguments,
    /// as a job: checked now, drawn when [`RenderJob::run`] is called.
    ///
    /// # Errors
    /// What [`Engine::render_png`] returns before it starts to draw:
    /// `E_INVALID_ARG` for options it refuses, `E_RANGE` for a slide
    /// outside the deck.
    pub fn render_job(&self, slide: u32, opts_json: &str) -> Result<RenderJob, XnError> {
        let (part_name, scale_fx) = self.render_target(slide, opts_json)?;
        Ok(RenderJob {
            bytes: self.current.clone(),
            part_name,
            scale_fx,
        })
    }
}

impl RenderJob {
    /// Draw the picture: the PNG [`Engine::render_png`] would have
    /// returned, byte for byte, had it been called when this job was made.
    ///
    /// # Errors
    /// What [`Engine::render_png`] returns for a slide it cannot draw.
    pub fn run(&self) -> Result<Vec<u8>, XnError> {
        render_slide_png_with_theme(&self.bytes, &self.part_name, self.scale_fx)
            .map_err(|e| map_render_slide_error("render_png", &e))
    }
}
