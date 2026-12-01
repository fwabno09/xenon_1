//! The text mutations: runs, paragraphs and text bodies.

use super::Engine;
use crate::error::{map_edit_error, XnError};
use xenon_model::edit::{
    delete_paragraph_and_reserialize_recording, delete_run_and_reserialize_recording,
    insert_paragraph_and_reserialize_recording, insert_run_and_reserialize_recording,
    set_body_props_and_reserialize_recording, set_paragraph_alignment_and_reserialize_recording,
    set_paragraph_bullet_and_reserialize_recording, set_paragraph_props_and_reserialize_recording,
    set_run_hyperlink_and_reserialize_recording, set_run_style_and_reserialize_recording,
    set_run_text_and_reserialize_recording, split_run_and_reserialize_recording, BodyPropsEdit,
    ParaPropsEdit, ParagraphBulletEdit, RunStyleEdit,
};
use xenon_model::object_id::ObjectId;
use xenon_model::tree::AlignKind;

impl Engine {
    /// `set_run_style`: change one run's bold/italic/underline/size/colour
    /// in place, then re-open the mutated package and record the edit.
    ///
    /// **Five fields, each independently optional**, and an
    /// [`RunStyleEdit`] with none set is
    /// `E_MUTATION_REJECTED` rather than a silent success — the write
    /// primitive's own `NoStyleChangeRequested`, kept rather than softened
    /// here for the reason that variant's doc comment gives.
    ///
    /// Underline is a plain on/off here, not
    /// `xenon_model::tree::UnderlineKind`'s full 18-value vocabulary. That
    /// narrowing is the write primitive's, restated rather than invented:
    /// a caller wanting a double or dotted underline has no route to it
    /// through this method or through the transaction grammar above it.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph or run ordinal past the end, `E_MUTATION_REJECTED`
    /// for a font size outside `RunProps::SZ_CENTIPT_RANGE` and for an
    /// empty edit.
    pub fn set_run_style(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        run: u32,
        edit: RunStyleEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_run_style_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            run,
            edit,
        )
        .map_err(|e| map_edit_error("set_run_style", &e))?;
        self.adopt_mutation("set_run_style", bytes, unit)
    }

    /// `set_paragraph_align`: set or clear one paragraph's `a:pPr@algn`.
    ///
    /// **`None` is a real operation, not a no-op** — it REMOVES the
    /// attribute, restoring whatever the layout/master chain specifies.
    /// That is why the parameter is `Option<AlignKind>` rather than a
    /// required value: "inherit" is a state a caller may legitimately want
    /// to return to, and there is no `AlignKind` that spells it.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph ordinal past the end, `E_MUTATION_REJECTED` for a
    /// shape with no text body.
    pub fn set_paragraph_align(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        align: Option<AlignKind>,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_paragraph_alignment_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            align,
        )
        .map_err(|e| map_edit_error("set_paragraph_align", &e))?;
        self.adopt_mutation("set_paragraph_align", bytes, unit)
    }

    /// `set_paragraph_props`: write any subset of one paragraph's
    /// `a:pPr` scalar attributes (`@lvl`/`@marL`/`@indent`/`@rtl`).
    ///
    /// The general form of [`Engine::set_paragraph_align`], which stays as
    /// its own method because `@algn` alone can be REMOVED and the others
    /// cannot — see [`ParaPropsEdit`]'s own doc comment.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph ordinal past the end or an outline level above 8,
    /// `E_MUTATION_REJECTED` for a shape with no text body or an edit that
    /// names no attribute.
    pub fn set_paragraph_props(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        edit: ParaPropsEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_paragraph_props_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            edit,
        )
        .map_err(|e| map_edit_error("set_paragraph_props", &e))?;
        self.adopt_mutation("set_paragraph_props", bytes, unit)
    }

    /// `set_body_props`: write any subset of one shape's `a:bodyPr`
    /// scalar attributes — how its text sits in its box.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve,
    /// `E_MUTATION_REJECTED` for a shape with no text body, a text body
    /// with no usable `a:bodyPr`, or an edit that names no attribute.
    pub fn set_body_props(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: BodyPropsEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) =
            set_body_props_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_edit_error("set_body_props", &e))?;
        self.adopt_mutation("set_body_props", bytes, unit)
    }

    /// `insert_paragraph`: splice a new `a:p` into one shape's text body at
    /// `at_index`, carrying `text` as its single run.
    ///
    /// **`0..=len` splice semantics**: an `at_index` equal to the current
    /// paragraph count appends, and anything past that is `E_RANGE`. That
    /// is the write primitive's own rule, and it is what makes "add a line
    /// at the end" expressible without a separate append op.
    ///
    /// An empty `text` is accepted, not rejected — a paragraph holding one
    /// empty run is a legal, authorable thing.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for an `at_index` outside `0..=len`, `E_MUTATION_REJECTED` for a
    /// shape with no text body or text carrying a character XML 1.0 forbids.
    pub fn insert_paragraph(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        at_index: u32,
        text: String,
    ) -> Result<(), XnError> {
        let (bytes, unit) = insert_paragraph_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            at_index,
            text,
        )
        .map_err(|e| map_edit_error("insert_paragraph", &e))?;
        self.adopt_mutation("insert_paragraph", bytes, unit)
    }

    /// `delete_paragraph`: remove one `a:p` from a shape's text body.
    ///
    /// **Deleting the last paragraph is allowed**, leaving a `p:txBody`
    /// with none. That is a valid document per ECMA and the write
    /// primitive permits it; refusing it here would be this layer
    /// inventing a rule the format does not have.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph ordinal past the end.
    pub fn delete_paragraph(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
    ) -> Result<(), XnError> {
        let (bytes, unit) = delete_paragraph_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
        )
        .map_err(|e| map_edit_error("delete_paragraph", &e))?;
        self.adopt_mutation("delete_paragraph", bytes, unit)
    }

    /// `insert_run`: splice a new `a:r` into one paragraph at
    /// `at_run_index`, with the same `0..=len` semantics
    /// [`Engine::insert_paragraph`] has.
    ///
    /// **The new run carries an empty `<a:rPr/>`**, and that is deliberate.
    /// The run-level mutate primitives need an `a:rPr` to write into, so a
    /// run emitted without one could be re-typed but never styled or
    /// linked — text this engine created was text this engine could not
    /// format, across all four creating ops ([`Engine::add_shape`]'s
    /// initial text, [`Engine::add_title`], [`Engine::insert_paragraph`]
    /// and this one). An empty `a:rPr` is schema-legal and means exactly
    /// what its absence meant (inherit everything); the difference is that
    /// it can be edited.
    /// `every_run_can_be_styled_including_ones_this_engine_created` sweeps
    /// all five ways a run can come into existence so a future creating op
    /// that forgets it reintroduces the split loudly.
    /// [`Engine::set_run_text`] does not — it reaches `a:t`, not `a:rPr` —
    /// so an inserted run's *text* is editable while its style is not.
    ///
    /// Closing that would mean synthesizing an empty `<a:rPr/>` here,
    /// which changes the emitted bytes for every existing caller of the
    /// write primitive and is a deliberate decision with its own golden
    /// expectations to re-baseline — not something to slip in as a side
    /// effect of wiring this op up. Recorded here, and surfaced in the
    /// viewer's own panel, rather than left for a caller to discover.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph ordinal past the end or a run index outside
    /// `0..=len`, `E_MUTATION_REJECTED` for text carrying a character XML
    /// 1.0 forbids.
    pub fn insert_run(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        at_run_index: u32,
        text: String,
    ) -> Result<(), XnError> {
        let (bytes, unit) = insert_run_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            at_run_index,
            text,
        )
        .map_err(|e| map_edit_error("insert_run", &e))?;
        self.adopt_mutation("insert_run", bytes, unit)
    }

    /// `split_run`: turn one run into two adjacent runs with identical
    /// formatting, the first keeping its first `at` characters.
    ///
    /// Nothing visible changes. The point is what comes next: a run-level
    /// op can then reach one half and not the other, which is how part of
    /// a run is made bold, coloured or set in another face.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph or run ordinal past the end, `E_MUTATION_REJECTED`
    /// for a line break or field, or a split point not strictly inside the
    /// run's text.
    pub fn split_run(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        run: u32,
        at: u32,
    ) -> Result<(), XnError> {
        let (bytes, unit) = split_run_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            run,
            at,
        )
        .map_err(|e| map_edit_error("split_run", &e))?;
        self.adopt_mutation("split_run", bytes, unit)
    }

    /// `delete_run`: remove one `a:r` from a paragraph.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph or run ordinal past the end.
    pub fn delete_run(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        run: u32,
    ) -> Result<(), XnError> {
        let (bytes, unit) = delete_run_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            run,
        )
        .map_err(|e| map_edit_error("delete_run", &e))?;
        self.adopt_mutation("delete_run", bytes, unit)
    }

    /// `set_run_hyperlink`: attach an external URL to one run, replace the
    /// one it has, or remove it.
    ///
    /// **The only op on this surface that both adds and removes a package
    /// relationship**, and which it does depends on what the run already
    /// carried — see
    /// [`set_run_hyperlink_and_reserialize_recording`](xenon_model::edit::set_run_hyperlink_and_reserialize_recording)'s
    /// own doc comment for the four-case table. Clearing a run that has no
    /// link is `E_MUTATION_REJECTED`, not a silent success: there was
    /// nothing to clear, and reporting success would tell a caller a change
    /// happened that did not.
    ///
    /// External URLs only (`a:hlinkClick@r:id` to a `TargetMode="External"`
    /// relationship). Internal jumps to another slide use the same
    /// attribute with a different relationship type and are not reachable
    /// here.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph or run ordinal past the end, `E_MUTATION_REJECTED`
    /// for an empty or XML-illegal URL and for clearing a link that is not
    /// there.
    pub fn set_run_hyperlink(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        run: u32,
        url: Option<String>,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_run_hyperlink_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            run,
            url,
        )
        .map_err(|e| map_edit_error("set_run_hyperlink", &e))?;
        self.adopt_mutation("set_run_hyperlink", bytes, unit)
    }

    /// `set_paragraph_bullet`: give one paragraph a glyph bullet, an
    /// auto-numbered one, or an explicit "no bullet".
    ///
    /// [`ParagraphBulletEdit::None`] writes `<a:buNone/>` — an explicit
    /// override of an inherited bullet — rather than removing the
    /// bullet-choice slot. There is no op for returning a paragraph to
    /// inheriting its bullet, because no write primitive offers one.
    ///
    /// # Errors
    /// `E_UNKNOWN_OBJECT` for a part/shape that does not resolve, `E_RANGE`
    /// for a paragraph ordinal past the end, `E_MUTATION_REJECTED` for an
    /// auto-number scheme outside ECMA's `ST_TextAutonumberScheme`.
    pub fn set_paragraph_bullet(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph: u32,
        bullet: ParagraphBulletEdit,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_paragraph_bullet_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph,
            bullet,
        )
        .map_err(|e| map_edit_error("set_paragraph_bullet", &e))?;
        self.adopt_mutation("set_paragraph_bullet", bytes, unit)
    }

    /// DM-REQ-17's first frozen transaction op, `set_run_text`, as a real
    /// `Engine` method: replace one run's text in place, then re-open the
    /// mutated package and record the edit into this session's
    /// [`Engine::last_changeset`] log.
    ///
    /// The identity space is `xenon_model::edit`'s own: `part_name` is an
    /// OPC part name (`/ppt/slides/slide1.xml`), `shape_id` an
    /// [`ObjectId`], and the two indexes are 0-based (API-REQ-4/5 freezes
    /// 0-based indexes "everywhere"). It is deliberately NOT re-expressed
    /// as a JSON target here: `apply_transaction`, which is where the
    /// spec's own JSON `target` grammar belongs, does not exist yet, and
    /// inventing a second target syntax for it to later contradict would
    /// be worse than exposing the typed identity this engine actually
    /// resolves.
    ///
    /// # Errors
    /// Every `xenon_model::edit::EditError` this primitive can raise,
    /// classified by [`map_edit_error`] — `E_UNKNOWN_OBJECT` for an
    /// unresolvable part/shape, `E_RANGE` for an out-of-range paragraph or
    /// run index, `E_MUTATION_REJECTED` for text carrying a character XML
    /// 1.0 forbids, and the container/serialize classes for a package that
    /// cannot be read or rewritten.
    pub fn set_run_text(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        paragraph_index: u32,
        run_index: u32,
        text: &str,
    ) -> Result<(), XnError> {
        let (bytes, unit) = set_run_text_and_reserialize_recording(
            &self.current,
            part_name,
            shape_id,
            paragraph_index,
            run_index,
            text,
        )
        .map_err(|e| map_edit_error("set_run_text", &e))?;
        self.adopt_mutation("set_run_text", bytes, unit)
    }
}
