//! The shape mutations: one method per edit a shape can take.

use super::Engine;
use crate::error::{map_edit_error, XnError};
use xenon_model::edit::{
    add_picture_and_reserialize_recording, add_shape_and_reserialize_recording,
    copy_shape_to_part_and_reserialize_recording, delete_shape_and_reserialize_recording,
    duplicate_shape_and_reserialize_recording, group_shapes_and_reserialize_recording,
    reorder_shape_z_order_and_reserialize_recording, set_picture_crop_and_reserialize_recording,
    set_shape_adjust_and_reserialize_recording, set_shape_alpha_and_reserialize_recording,
    set_shape_fill_and_reserialize_recording, set_shape_geometry_and_reserialize_recording,
    set_shape_gradient_and_reserialize_recording, set_shape_identity_and_reserialize_recording,
    set_shape_line_and_reserialize_recording, set_shape_picture_fill_and_reserialize_recording,
    set_shape_shadow_and_reserialize_recording, set_shape_soft_edge_and_reserialize_recording,
    set_shape_transform_and_reserialize_recording, ungroup_shapes_and_reserialize_recording,
    AdjustWrite, AlphaTarget, IdentityWrite, ImageFormat, NewShapeSpec, ShapeFillEdit,
    ShapeGradientEdit, ShapeLineEdit, ShapeShadowEdit, ShapeTransformEdit, ZOrderMove,
};
use xenon_model::object_id::ObjectId;

impl Engine {
    /// DM-REQ-17's fourth transaction op, `add_shape`: synthesize one new
    /// shape as the named part's last top-level `p:spTree` child, then
    /// re-open the mutated package and record the edit.
    ///
    /// Returns the new shape's own [`ObjectId`] — the one mutation on this
    /// surface whose caller cannot name the thing it just asked for, and
    /// therefore the one that must hand the identity back. That value is
    /// what a follow-up `set_run_text`/`set_shape_transform` targets, and
    /// it is also what `apply_transaction`'s result JSON reports in the
    /// op's `created` field.
    ///
    /// Scope is [`add_shape_and_reserialize`](xenon_model::edit::add_shape_and_reserialize)'s
    /// own and is deliberately not widened here: three shape kinds, top-level
    /// insertion only, position and size both required, at most one plain
    /// paragraph of initial text, and no fill or line. Those limits belong
    /// to the write primitive, and restating them as engine-level policy
    /// would give a reader two places to check that could disagree.
    ///
    /// # Errors
    /// Whatever [`crate::error::map_edit_error`] classifies the primitive's
    /// own refusal as — `E_UNKNOWN_OBJECT` for a part name that names no
    /// shape-bearing part, `E_MUTATION_REJECTED` for a negative extent or
    /// for text/name carrying a character XML 1.0 forbids.
    /// `add_picture`: store `image` in the package and show it on the slide
    /// `part_name` in a new picture with the frame `spec` (EMU).
    ///
    /// # Errors
    /// Whatever [`map_edit_error`] makes of the write primitive's refusal:
    /// an empty or oversized image, a frame that is not positive, a part
    /// that is not a slide.
    pub fn add_picture(
        &mut self,
        part_name: &str,
        spec: &xenon_model::edit::NewPictureSpec,
        image: &[u8],
        format: ImageFormat,
    ) -> Result<ObjectId, XnError> {
        let (bytes, new_id, unit) =
            add_picture_and_reserialize_recording(&self.current, part_name, spec, image, format)
                .map_err(|e| map_edit_error("add_picture", &e))?;
        self.adopt_mutation("add_picture", bytes, unit)?;
        Ok(new_id)
    }

    pub fn add_shape(&mut self, part_name: &str, spec: NewShapeSpec) -> Result<ObjectId, XnError> {
        let (bytes, new_id, unit) =
            add_shape_and_reserialize_recording(&self.current, part_name, spec)
                .map_err(|e| map_edit_error("add_shape", &e))?;
        self.adopt_mutation("add_shape", bytes, unit)?;
        Ok(new_id)
    }

    /// `set_shape_gradient`: write an `a:gradFill` into one shape's fill
    /// slot.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a malformed gradient (too few or too
    /// many stops, a stop position or colour out of range) or for a shape
    /// whose existing fill is one the engine cannot read and therefore
    /// will not overwrite.
    pub fn set_shape_gradient(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: &ShapeGradientEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_gradient_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_edit_error("set_shape_gradient", &e))?;
        self.adopt_mutation("set_shape_gradient", bytes, unit)
    }

    /// `set_shape_picture_fill`: fill one shape with an image, embedding
    /// the image in the package.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for empty or oversized image bytes, for a
    /// part that declares no relationships namespace, or for a shape
    /// whose existing fill the engine will not overwrite.
    pub fn set_shape_picture_fill(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        image: &[u8],
        format: ImageFormat,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_shape_picture_fill_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            image,
            format,
        )
        .map_err(|e| map_edit_error("set_shape_picture_fill", &e))?;
        self.adopt_mutation("set_shape_picture_fill", bytes, unit)
    }

    /// `set_shape_fill`: write a solid RGB fill, or an explicit `a:noFill`,
    /// into one shape's `p:spPr`.
    ///
    /// [`ShapeFillEdit::None`] writes `<a:noFill/>` rather than deleting
    /// the fill child — "paint nothing here" is a different document from
    /// "say nothing about fill here", and only the first is expressible.
    /// A caller wanting to return a shape to pure inheritance has no op
    /// for that, and this method does not pretend otherwise.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a malformed colour or for an existing fill
    /// choice the write primitive declines to overwrite (a gradient or
    /// picture fill — see its own doc comment for the list).
    pub fn set_shape_fill(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        fill: ShapeFillEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_fill_and_reserialize_recording(&self.current, part_name, shape_id, fill)
                .map_err(|e| map_edit_error("set_shape_fill", &e))?;
        self.adopt_mutation("set_shape_fill", bytes, unit)
    }

    /// `reorder_shape_z`: move one shape within its own parent's child
    /// list — one step either way, or all the way to either end.
    ///
    /// **Within its own parent, not within the slide.** A shape nested in a
    /// `p:grpSp` moves among that group's children; it cannot be promoted
    /// out of the group by this op, and `ToFront` on such a shape puts it
    /// on top of its siblings, not on top of the slide. Z-order in
    /// PresentationML is document order within a parent, so this is the
    /// only reading the format supports.
    ///
    /// A move that is already at the boundary succeeds and changes
    /// nothing, which is the write primitive's documented behaviour rather
    /// than an error this layer invents.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when the part or shape does not resolve.
    pub fn reorder_shape_z(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        direction: ZOrderMove,
    ) -> Result<(), XnError> {
        let (bytes, unit) = reorder_shape_z_order_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            direction,
        )
        .map_err(|e| map_edit_error("reorder_shape_z", &e))?;
        self.adopt_mutation("reorder_shape_z", bytes, unit)
    }

    /// `duplicate_shape`: copy one shape, append the copy as its parent's
    /// new last child, and return the copy's own [`ObjectId`].
    ///
    /// Like [`Engine::add_shape`], this is a mutation whose caller cannot
    /// name the thing it asked for until afterwards, so the identity comes
    /// back out — and `apply_transaction` reports it in the op's `created`
    /// field.
    ///
    /// **Duplicating a picture also mints a relationship.** The copy gets
    /// its own `r:embed` pointing at the same image part, so the slide's
    /// `.rels` member changes too and the ChangeSet declares a `RelAdded`.
    /// No image bytes are copied: both pictures reference one part, which
    /// is what PowerPoint itself does.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when the part or shape does not resolve;
    /// `E_INTERNAL` on a detected disagreement between the primitive's
    /// locate step and its clone step.
    pub fn duplicate_shape(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
    ) -> Result<ObjectId, XnError> {
        let (bytes, new_id, unit) =
            duplicate_shape_and_reserialize_recording(&self.current, part_name, shape_id)
                .map_err(|e| map_edit_error("duplicate_shape", &e))?;
        self.adopt_mutation("duplicate_shape", bytes, unit)?;
        Ok(new_id)
    }

    /// `duplicate_shape` with a destination: put a copy of one shape on
    /// another slide, and return the copy's own [`ObjectId`] there.
    ///
    /// The source slide is not changed. What can be carried is narrower
    /// than what can be duplicated in place -- a `p:sp` or a line, with no
    /// picture fill and no link -- because those lean on the source slide's
    /// own relationships; anything else is refused with the reason rather
    /// than copied broken.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when either part or the shape does not resolve;
    /// `E_MUTATION_REJECTED` for a shape that cannot be carried.
    pub fn copy_shape_to_slide(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        dest_part_name: &str,
    ) -> Result<ObjectId, XnError> {
        let (bytes, new_id, unit) = copy_shape_to_part_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            dest_part_name,
        )
        .map_err(|e| map_edit_error("duplicate_shape", &e))?;
        self.adopt_mutation("duplicate_shape", bytes, unit)?;
        Ok(new_id)
    }

    /// `set_shape_line`: write a solid outline colour and/or width into one
    /// shape's `a:ln`.
    ///
    /// The natural pair to [`Engine::set_shape_fill`], and narrower in the
    /// same way: solid colours only, no dash pattern, cap, join, or
    /// compound type. A caller wanting a dashed border has no op for it.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a malformed colour, a negative width, or
    /// an edit naming neither field.
    pub fn set_shape_line(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        line: ShapeLineEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_line_and_reserialize_recording(&self.current, part_name, shape_id, line)
                .map_err(|e| map_edit_error("set_shape_line", &e))?;
        self.adopt_mutation("set_shape_line", bytes, unit)
    }

    /// `set_shape_fill_alpha` / `set_shape_line_alpha`: how opaque one
    /// shape's own solid fill or outline colour is.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a shape with no solid colour of its own
    /// in that slot or an opacity outside `0..=100000`.
    pub fn set_shape_alpha(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        which: AlphaTarget,
        alpha_pct1000: i64,
    ) -> Result<(), XnError> {
        let stage = crate::transaction::alpha_op_name(which);
        let (bytes, unit) = set_shape_alpha_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            which,
            alpha_pct1000,
        )
        .map_err(|e| map_edit_error(stage, &e))?;
        self.adopt_mutation(stage, bytes, unit)
    }

    /// `set_shape_soft_edge`: feather one shape's outline, or
    /// `None` to remove the effect.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a negative radius or an `a:effectDag`.
    pub fn set_shape_soft_edge(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        radius_emu: Option<i64>,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_shape_soft_edge_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            radius_emu,
        )
        .map_err(|e| map_edit_error("set_shape_soft_edge", &e))?;
        self.adopt_mutation("set_shape_soft_edge", bytes, unit)
    }

    /// `set_picture_crop`: which part of one picture's own image its
    /// frame shows. The frame itself is `set_shape_transform`'s to move,
    /// in the same transaction.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or object that does not resolve,
    /// `E_MUTATION_REJECTED` for an object that is not a picture, a
    /// tiled picture, or a crop that leaves nothing of it.
    pub fn set_picture_crop(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        crop: xenon_model::tree::SrcRect,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_picture_crop_and_reserialize_recording(&self.current, part_name, shape_id, crop)
                .map_err(|e| map_edit_error("set_picture_crop", &e))?;
        self.adopt_mutation("set_picture_crop", bytes, unit)
    }

    /// `set_shape_adjust`: move one shape's adjustment handles.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a shape with no preset geometry or a
    /// guide its preset does not define.
    pub fn set_shape_adjust(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: AdjustWrite,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_adjust_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_edit_error("set_shape_adjust", &e))?;
        self.adopt_mutation("set_shape_adjust", bytes, unit)
    }

    /// `set_shape_name`/`set_shape_alt_text`: write one shape's
    /// `p:cNvPr` identity attributes.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or shape that does not resolve.
    pub fn set_shape_identity(
        &mut self,
        stage: &str,
        part_name: &str,
        shape_id: ObjectId,
        edit: IdentityWrite,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_identity_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_edit_error(stage, &e))?;
        self.adopt_mutation(stage, bytes, unit)
    }

    /// `set_shape_geometry`: change which preset shape one `p:sp` is
    /// drawn as, keeping its position, size, fill, outline and text.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part or shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a shape with no `p:spPr`.
    pub fn set_shape_geometry(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        preset: String,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_shape_geometry_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            preset,
        )
        .map_err(|e| map_edit_error("set_shape_geometry", &e))?;
        self.adopt_mutation("set_shape_geometry", bytes, unit)
    }

    /// `group_shapes`: wrap two or more top-level shapes in a new `p:grpSp`
    /// and return the group's own [`ObjectId`].
    ///
    /// **Every target must be a top-level `p:spTree` child on the same
    /// slide** — the write primitive does not nest groups or reach across
    /// parts. Two or more targets, none repeated. The members keep their
    /// own identities, so every id a caller held before the group still
    /// addresses the same shape after it.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part that does not resolve;
    /// `E_MUTATION_REJECTED` for fewer than two targets, a repeated target,
    /// a target that is not top-level, or one that does not exist.
    pub fn group_shapes(
        &mut self,
        part_name: &str,
        shape_ids: &[ObjectId],
    ) -> Result<ObjectId, XnError> {
        let (bytes, group_id, unit) =
            group_shapes_and_reserialize_recording(&self.current, part_name, shape_ids)
                .map_err(|e| map_edit_error("group_shapes", &e))?;
        self.adopt_mutation("group_shapes", bytes, unit)?;
        Ok(group_id)
    }

    /// `ungroup_shapes`: dissolve one group, promoting its children into
    /// the group's own parent.
    ///
    /// The children keep their identities, so ids a caller held for them
    /// still resolve afterwards; only the group's own id stops resolving.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when the part or the group does not resolve;
    /// `E_MUTATION_REJECTED` when the target is not a group.
    pub fn ungroup_shapes(&mut self, part_name: &str, group_id: ObjectId) -> Result<(), XnError> {
        let (bytes, unit) =
            ungroup_shapes_and_reserialize_recording(&self.current, part_name, group_id)
                .map_err(|e| map_edit_error("ungroup_shapes", &e))?;
        self.adopt_mutation("ungroup_shapes", bytes, unit)
    }

    /// `set_shape_shadow`: write an outer drop shadow onto one shape, or
    /// remove the one it has (`None`).
    ///
    /// Outer shadows only — no inner shadow, glow, reflection or soft edge,
    /// because the write primitive offers none of them.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a malformed colour, a negative blur or
    /// distance, an alpha above 100 000, or a direction outside a full turn.
    pub fn set_shape_shadow(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        shadow: Option<ShapeShadowEdit>,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_shadow_and_reserialize_recording(&self.current, part_name, shape_id, shadow)
                .map_err(|e| map_edit_error("set_shape_shadow", &e))?;
        self.adopt_mutation("set_shape_shadow", bytes, unit)
    }

    /// DM-REQ-17's fifth transaction op, `delete_shape`: remove one node
    /// from the named part's shape tree, then re-open the mutated package
    /// and record the edit.
    ///
    /// **Reaches more kinds than any other op on this surface.** Deletion
    /// needs no typed field inside the target, so every
    /// [`ShapeNode`](xenon_model::tree::ShapeNode) variant is a valid
    /// target — `p:sp`/`p:cxnSp`/`p:pic`/`p:grpSp`/`p:graphicFrame` alike,
    /// at any `p:grpSp` nesting depth — where `set_shape_transform` reaches
    /// only the three that own a transform container. A caller can
    /// therefore delete a picture it cannot move, which is asymmetric but
    /// honest: the asymmetry is the write primitives', and hiding it by
    /// refusing deletable-but-not-movable targets would remove a real
    /// capability to make a table look tidier.
    ///
    /// Deleting a group deletes its whole subtree. Deleting a group's only
    /// child leaves the now-empty group in place — the primitive never
    /// recursively removes an ancestor, and a caller wanting that applies a
    /// second op against the group's own id.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` when `part_name` names no shape-bearing part or
    /// `shape_id` resolves nowhere in its tree; `E_INTERNAL` on a detected
    /// disagreement between the primitive's locate step and its re-emit.
    pub fn delete_shape(&mut self, part_name: &str, shape_id: ObjectId) -> Result<(), XnError> {
        let (bytes, unit) =
            delete_shape_and_reserialize_recording(&self.current, part_name, shape_id)
                .map_err(|e| map_edit_error("delete_shape", &e))?;
        self.adopt_mutation("delete_shape", bytes, unit)
    }

    /// DM-REQ-17's second frozen transaction op, `set_shape_transform`:
    /// apply any subset of position/size/rotation/flipH/flipV to one shape
    /// in one re-save, recording one touch per field actually written (see
    /// `xenon_model::edit::set_shape_transform_and_reserialize_recording`'s
    /// own doc comment for why per-field and not per-call).
    ///
    /// # Errors
    /// As [`Engine::set_run_text`]'s own classification, plus
    /// `E_MUTATION_REJECTED` for an all-`None` `edit` (the primitive treats
    /// "no change requested" as a named error, never a silent success) and
    /// for a negative extent.
    pub fn set_shape_transform(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: ShapeTransformEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_shape_transform_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_edit_error("set_shape_transform", &e))?;
        self.adopt_mutation("set_shape_transform", bytes, unit)
    }
}
