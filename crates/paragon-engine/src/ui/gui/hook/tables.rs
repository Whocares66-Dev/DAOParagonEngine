use super::Hook;
use paragon_assets::GdaTables;
use paragon_core::gui::system::{self, CellAsk, CellColumn, M2daCell, M2daValue};
use paragon_data::tables::Cell;
use paragon_formats::gda;
use paragon_gui::player::{ExternalValue, Reply};

impl Hook {
    /// GetNum2DARows and GetNumM2DARows count the worksheet's merged rows (0x0051C4B0).
    pub(super) fn worksheet_rows(&self, args: &str) -> Reply {
        let install = self.current_install();
        let rows = system::gui_fs_command_get_num_2da_rows(args, |table| {
            GdaTables::of(&install)
                .worksheet(&install, table)
                .map(paragon_formats::m2da::Merged::row_count)
        });
        ExternalValue::Number(rows).into()
    }

    pub(super) fn worksheet_value(&self, name: &str, args: &str) -> Option<Reply> {
        let ask = system::gui_fs_command_cell_ask(name, args)?;
        let found = self.worksheet_cell(ask);
        let value = match found {
            // Both routes return text unchanged. The cell already owns it.
            Some((Cell::Text(text), _)) => ExternalValue::String(text),
            found if ask.typed => {
                // The data layer exposes bool cells as integers, which the bridge returns as numbers 0 and 1.
                let cell = found.map(|(cell, float)| {
                    let value = cell.number().unwrap_or_default();
                    if float {
                        M2daCell::Float(value as f32)
                    } else {
                        M2daCell::Int(value as i32)
                    }
                });
                match system::gui_fs_command_get_m2da_value(cell) {
                    M2daValue::Null => ExternalValue::Null,
                    M2daValue::Bool(b) => ExternalValue::Bool(b),
                    M2daValue::Number(v) => ExternalValue::Number(v),
                    M2daValue::String(s) => ExternalValue::String(s),
                }
            }
            found => ExternalValue::String(system::gui_fs_command_get_2da_value(
                found.map(|(cell, float)| (cell.number(), None, float)),
            )),
        };
        Some(value.into())
    }

    /// Resolve an index through the worksheet's stored row order and a column place through its first part.
    fn worksheet_cell(&self, ask: CellAsk<'_>) -> Option<(Cell, bool)> {
        let install = self.current_install();
        let tables = GdaTables::of(&install);
        let table = tables.worksheet(&install, ask.table)?;
        let id = if ask.row_is_index {
            table.rows().get(usize::try_from(ask.row).ok()?)?.id
        } else {
            ask.row
        };
        let hash = match ask.column {
            CellColumn::Name(name) => gda::hash(name),
            CellColumn::Hash(hash) => hash,
            CellColumn::Place(place) => table.parts().first()?.columns().get(usize::try_from(place).ok()?)?.hash,
        };
        let row = table.find_row(id)?;
        let column = table.find_column(hash)?;
        let cell = Cell::from(table.cell(row, column)?);
        let float = cell.number().is_some() && table.cell_type(row, column) == Some(gda::CellType::Float);
        Some((cell, float))
    }
}
