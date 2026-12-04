//! The slide mutations: a slide's own properties, and adding, deleting,
//! reordering and duplicating slides.

use super::Engine;
use crate::error::{map_edit_error, XnError};
use xenon_model::edit::{
    add_layout_slide_and_reserialize_recording, add_slide_and_reserialize_recording,
    add_title_and_reserialize_recording, delete_slide_and_reserialize_recording,
    duplicate_slide_and_reserialize_recording, reorder_slide_and_reserialize_recording,
    set_slide_background_and_reserialize_recording, set_slide_name_and_reserialize_recording,
    set_slide_notes_and_reserialize_recording, set_slide_show_and_reserialize_recording,
    set_slide_size_and_reserialize_recording, set_slide_transition_and_reserialize_recording,
    SlideBackgroundEdit, SlideLayoutKind, TransitionWrite,
};
use xenon_model::object_id::ObjectId;

impl Engine {
    /// `set_slide_size`: change the whole deck's page setup.
    ///
    /// Nothing on any slide moves -- see the primitive's own doc
    /// comment for why rescaling content is not this op's business.
    ///
    /// # Errors
    /// `E_MUTATION_REJECTED` for a non-positive extent or a
    /// presentation part with no `p:sldSz`.
    pub fn set_slide_size(
        &mut self,
        cx_emu: i64,
        cy_emu: i64,
        size_type: Option<&str>,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_slide_size_and_reserialize_recording(&self.current, cx_emu, cy_emu, size_type)
                .map_err(|e| map_edit_error("set_slide_size", &e))?;
        self.adopt_mutation("set_slide_size", bytes, unit)
    }

    /// `set_slide_hidden`: skip this slide when the deck is presented.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve.
    pub fn set_slide_show(&mut self, part_name: &str, show: bool) -> Result<(), XnError> {
        let (bytes, unit) =
            set_slide_show_and_reserialize_recording(&self.current, part_name, show)
                .map_err(|e| map_edit_error("set_slide_hidden", &e))?;
        self.adopt_mutation("set_slide_hidden", bytes, unit)
    }

    /// `set_slide_name`: label one slide.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve,
    /// `E_MUTATION_REJECTED` for a slide with no `p:cSld`.
    pub fn set_slide_name(&mut self, part_name: &str, name: &str) -> Result<(), XnError> {
        let (bytes, unit) =
            set_slide_name_and_reserialize_recording(&self.current, part_name, name)
                .map_err(|e| map_edit_error("set_slide_name", &e))?;
        self.adopt_mutation("set_slide_name", bytes, unit)
    }

    /// `set_slide_transition` / `set_slide_advance`: write one slide's
    /// `p:transition`. `stage` is the op's own name, so a refusal names
    /// the op the caller sent.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve.
    pub fn set_slide_transition(
        &mut self,
        stage: &str,
        part_name: &str,
        edit: TransitionWrite,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_slide_transition_and_reserialize_recording(&self.current, part_name, edit)
                .map_err(|e| map_edit_error(stage, &e))?;
        self.adopt_mutation(stage, bytes, unit)
    }

    /// `set_slide_notes`: the slide's speaker notes, creating its notes
    /// page (and the deck's notes master) when it has none.
    ///
    /// # Errors
    /// `E_RANGE` past the last slide; `E_MUTATION_REJECTED` for text XML
    /// cannot carry, or a deck with no theme for a new notes master.
    pub fn set_slide_notes(&mut self, slide: u32, text: &str) -> Result<(), XnError> {
        let (bytes, unit) = set_slide_notes_and_reserialize_recording(&self.current, slide, text)
            .map_err(|e| map_edit_error("set_slide_notes", &e))?;
        self.adopt_mutation("set_slide_notes", bytes, unit)
    }

    /// `set_slide_background`: a solid colour, or an explicit "no fill",
    /// for one slide's own `p:bg`.
    ///
    /// The one op on this surface that addresses a **slide** rather than
    /// anything on it, which is why its transaction form takes a slide
    /// index the way `add_shape` does.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve,
    /// `E_MUTATION_REJECTED` for a malformed colour.
    pub fn set_slide_background(
        &mut self,
        part_name: &str,
        fill: SlideBackgroundEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_slide_background_and_reserialize_recording(&self.current, part_name, fill)
                .map_err(|e| map_edit_error("set_slide_background", &e))?;
        self.adopt_mutation("set_slide_background", bytes, unit)
    }

    /// `add_title`: add a title shape to one slide, positioned by the
    /// slide's own layout title placeholder, and return its [`ObjectId`].
    ///
    /// **Depends on the layout, not just the slide.** The new shape is a
    /// `ph type="title"` bound to the layout's own title placeholder, so a
    /// slide whose layout has none cannot take one — the refusal says so
    /// rather than inventing a position.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve;
    /// `E_MUTATION_REJECTED` for a layout with no title placeholder or text
    /// carrying a character XML 1.0 forbids.
    pub fn add_title(&mut self, part_name: &str, text: String) -> Result<ObjectId, XnError> {
        let (bytes, title_id, unit) =
            add_title_and_reserialize_recording(&self.current, part_name, text)
                .map_err(|e| map_edit_error("add_title", &e))?;
        self.adopt_mutation("add_title", bytes, unit)?;
        Ok(title_id)
    }

    /// Append a new, empty slide to the deck; returns its freshly minted
    /// OPC part name (`/ppt/slides/slideN.xml`).
    ///
    /// Not one of `crate::transaction`'s transaction ops — it is exposed
    /// here because it is the only primitive in `xenon-model` that changes
    /// the package's PART SET, and therefore the only one whose
    /// declaration exercises the structural half of [`ChangeSet`](xenon_opc::changeset::ChangeSet)
    /// (`PartAdded`/`RelAdded`/`ContentTypeChanged`). A `last_changeset`
    /// that could only ever contain touches would be an untested half of
    /// IO-REQ-22.
    ///
    /// [`Engine::slide_count`] reflects the new slide immediately: the
    /// package is re-opened from the mutated bytes before this returns, so
    /// the presentation-order read path sees the real, updated
    /// `p:sldIdLst`.
    ///
    /// # Errors
    /// `E_MUTATION_REJECTED` for the primitive's v1-boundary refusals (no
    /// `p:sldIdLst` on `presentation.xml`, no resolvable `p`/`r` namespace
    /// prefix, no slideLayout relationship on slide 1, a minted part name
    /// that somehow collides), `E_UNKNOWN_OBJECT` when one of the four
    /// required infrastructure parts is missing, and the container/
    /// serialize classes otherwise.
    pub fn add_slide(&mut self) -> Result<String, XnError> {
        let (bytes, new_part, unit) = add_slide_and_reserialize_recording(&self.current)
            .map_err(|e| map_edit_error("add_slide", &e))?;
        self.adopt_mutation("add_slide", bytes, unit)?;
        Ok(new_part)
    }

    /// `add_slide` with a `layout`: append a slide of `kind`, with that
    /// kind's placeholders, each empty; returns its part name.
    ///
    /// The slide is on the deck's own layout of that kind -- the one on
    /// the master of the slide at `near` (the last slide when none is
    /// named) before any other master's -- and a deck with no such layout
    /// gains one, which the next slide of the kind then uses.
    ///
    /// # Errors
    /// `E_RANGE` for a `near` past the last slide; `E_MUTATION_REJECTED`
    /// for a deck with no slide list or no slide master to build on;
    /// `E_UNKNOWN_OBJECT` when a part the deck names is missing.
    pub fn add_layout_slide(
        &mut self,
        kind: SlideLayoutKind,
        near: Option<u32>,
    ) -> Result<String, XnError> {
        let (bytes, new_part, unit) =
            add_layout_slide_and_reserialize_recording(&self.current, kind, near)
                .map_err(|e| map_edit_error("add_slide", &e))?;
        self.adopt_mutation("add_slide", bytes, unit)?;
        Ok(new_part)
    }

    /// `delete_slide`: remove the slide at `slide` (0-based, presentation
    /// order) and everything that made it exist.
    ///
    /// # Errors
    /// `E_RANGE` for an index past the end, `E_MUTATION_REJECTED` for the
    /// deck's only slide — a presentation must keep at least one.
    pub fn delete_slide(&mut self, slide: u32) -> Result<(), XnError> {
        let (bytes, unit) = delete_slide_and_reserialize_recording(&self.current, slide)
            .map_err(|e| map_edit_error("delete_slide", &e))?;
        self.adopt_mutation("delete_slide", bytes, unit)
    }

    /// `reorder_slide`: move the slide at `from` to position `to` (both
    /// 0-based, presentation order).
    ///
    /// # Errors
    /// `E_RANGE` for either index past the end.
    pub fn reorder_slide(&mut self, from: u32, to: u32) -> Result<(), XnError> {
        let (bytes, unit) = reorder_slide_and_reserialize_recording(&self.current, from, to)
            .map_err(|e| map_edit_error("reorder_slide", &e))?;
        self.adopt_mutation("reorder_slide", bytes, unit)
    }

    /// `duplicate_slide`: copy the slide at `slide`, inserting the copy
    /// directly after it. Returns the new slide's part name.
    ///
    /// # Errors
    /// `E_RANGE` for an index past the end.
    pub fn duplicate_slide(&mut self, slide: u32) -> Result<String, XnError> {
        let (bytes, new_part, unit) =
            duplicate_slide_and_reserialize_recording(&self.current, slide)
                .map_err(|e| map_edit_error("duplicate_slide", &e))?;
        self.adopt_mutation("duplicate_slide", bytes, unit)?;
        Ok(new_part)
    }
}
