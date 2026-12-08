//! The dialogue's depth of field's values from the install's conversation tables, as core's frame effects take them.

use crate::tables::Tables;
use paragon_core::rendering::frame_effects::dialogue_dof::{
    DOF_PARAMETER, DOF_PARAMETERS_TABLE, DOF_VALUES_TABLE, dialogue_dof_values,
};

/// The dialogue's own da_dof's values (`GameModeDialog::InitDepthOfField` 0x0068FA70, core's `dialogue_dof_values`)
/// over the install's merged tables 203 and 204 (conversation_dof_values, conversation_dof_parameters), each walked by
/// row index, a place in its rows sorted by ID. A table the install lacks gives no rows, so no values.
pub fn values(install: &paragon_assets::Index) -> Vec<(String, f32)> {
    let rows = install.worksheet_rows(DOF_VALUES_TABLE).unwrap_or_default();
    let value = |row: usize, column: &str| {
        install
            .worksheet_cell(DOF_VALUES_TABLE, rows[row], column)
            .ok()
            .and_then(|c| c.number())
            .map(|v| v as f32)
    };
    let parameters = install
        .worksheet_rows(DOF_PARAMETERS_TABLE)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| {
            install
                .worksheet_cell(DOF_PARAMETERS_TABLE, id, DOF_PARAMETER)
                .ok()?
                .text()
                .map(str::to_owned)
        });
    dialogue_dof_values(rows.len(), value, parameters)
}
