//! The table mutations: a new table, and the seven edits a table takes.

use super::Engine;
use crate::error::{map_edit_error, XnCode, XnError};
use xenon_model::edit::{
    add_table_and_reserialize_recording, edit_table_and_reserialize_recording, NewTableSpec,
    TableEdit, TableEditError,
};
use xenon_model::object_id::ObjectId;

/// A table primitive's refusal as a catalog error.
///
/// A row or column past the end is `E_RANGE`, as a paragraph or a slide
/// past the end is. Everything else a table refuses is a well-formed
/// request it will not carry out -- its last row deleted, a column
/// narrower than can be pointed at, the rows of a table with merged cells
/// -- which is what `E_MUTATION_REJECTED` is for. What every edit can
/// meet (a part or a shape that is not there, a container that does not
/// read) is classified where every edit's is.
fn map_table_error(stage: &str, e: &TableEditError) -> XnError {
    match e {
        TableEditError::Edit(inner) => map_edit_error(stage, inner),
        TableEditError::OutOfRange { .. } => {
            XnError::new(XnCode::Range, stage, format!("E_RANGE: {e}"))
        }
        _ => XnError::new(
            XnCode::MutationRejected,
            stage,
            format!("E_MUTATION_REJECTED: {e}"),
        ),
    }
}

impl Engine {
    /// `add_table`: a new table on the slide `part_name`, in front of
    /// everything on it. Returns the table's id, which is what the seven
    /// table edits and `set_shape_transform` then target.
    ///
    /// # Errors
    /// `E_MUTATION_REJECTED` for a count of rows or columns a table cannot
    /// have, or room too small or too large to share among them;
    /// `E_UNKNOWN_OBJECT` for a part that is not a slide.
    pub fn add_table(&mut self, part_name: &str, spec: NewTableSpec) -> Result<ObjectId, XnError> {
        let (bytes, new_id, unit) =
            add_table_and_reserialize_recording(&self.current, part_name, spec)
                .map_err(|e| map_table_error("add_table", &e))?;
        self.adopt_mutation("add_table", bytes, unit)?;
        Ok(new_id)
    }

    /// One edit to the table `shape_id` on the slide `part_name`: the
    /// text of a cell, a row or column added or removed, a column's width
    /// or a row's height.
    ///
    /// # Errors
    /// `E_RANGE` for a row or column the table does not have;
    /// `E_MUTATION_REJECTED` for a target that is not a table, the last
    /// row or column deleted, a size out of bounds, text XML cannot carry,
    /// and the rows and columns of a table with merged cells;
    /// `E_UNKNOWN_OBJECT` for a target that is not there.
    pub fn edit_table(
        &mut self,
        part_name: &str,
        shape_id: ObjectId,
        edit: &TableEdit,
    ) -> Result<(), XnError> {
        let stage = edit.op_name();
        let (bytes, unit) =
            edit_table_and_reserialize_recording(&self.current, part_name, shape_id, edit)
                .map_err(|e| map_table_error(stage, &e))?;
        self.adopt_mutation(stage, bytes, unit)
    }
}
