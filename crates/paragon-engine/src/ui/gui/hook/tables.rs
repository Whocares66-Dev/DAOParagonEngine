use super::Hook;
use paragon_assets::GdaTables;
use paragon_core::gui::system::{self, CellAsk, CellColumn, M2daCell, M2daValue};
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
        if ask.table == paragon_core::tables::abi_base::ID && !ask.row_is_index && ask.row > 0 {
            let _ = self.lend.with(|lent| {
                if lent.world.detailed_stats() {
                    lent.world.note_inspected_ability(ask.row);
                }
            });
        }
        let mut text = String::new();
        let cell = self.worksheet_cell(ask, &mut text);
        let value = if ask.typed {
            match system::gui_fs_command_get_m2da_value(cell) {
                M2daValue::Null => ExternalValue::Null,
                M2daValue::Bool(b) => ExternalValue::Bool(b),
                M2daValue::Number(v) => ExternalValue::Number(v),
                M2daValue::String(s) => ExternalValue::String(s),
            }
        } else {
            let cell = cell.map(|cell| match cell {
                M2daCell::Int(v) => (Some(f64::from(v)), None, false),
                M2daCell::Float(v) => (Some(f64::from(v)), None, true),
                M2daCell::Bool(b) => (Some(f64::from(u8::from(b))), None, false),
                M2daCell::Text(text) => (None, Some(text), false),
            });
            ExternalValue::String(system::gui_fs_command_get_2da_value(cell))
        };
        Some(value.into())
    }

    /// Resolve a row (by merged row index or row ID) and column (by name, hash, or direct merged column index)
    /// directly against `Merged` (`GetM2DAValue` 0x00520AD0, `GetM2DAValueByIndex` 0x00520870): preserves `Bool`
    /// cells as Flash booleans and returns type-zero defaults when a secondary M2DA part omits a field. A text cell's
    /// string is the table's to make: it is put in `text`, which the cell answered borrows.
    fn worksheet_cell<'t>(&self, ask: CellAsk<'_>, text: &'t mut String) -> Option<M2daCell<'t>> {
        let install = self.current_install();
        let tables = GdaTables::of(&install);
        let table = tables.worksheet(&install, ask.table)?;
        let row = if ask.row_is_index {
            usize::try_from(ask.row).ok().filter(|&r| r < table.row_count())?
        } else {
            table.find_row(ask.row)?
        };
        let column = match ask.column {
            CellColumn::Name(name) => table.find_column(gda::hash(name))?,
            CellColumn::Hash(hash) => table.find_column(hash)?,
            CellColumn::Place(place) => usize::try_from(place).ok().filter(|&c| c < table.column_count())?,
        };
        match table.cell_type(row, column)? {
            gda::CellType::Int => {
                let mut value = table.int(row, column).unwrap_or(0);
                // Awakening's `worldmaps_gxa.gda` (table 171, row 10) leaves `NameStrref` (`0x3273F70D`)
                // at 0, so console `gp_map.gfx` / `gp_worldmap.gfx` `WorldMap.GetMapName` gets an empty
                // Y-button label and map header. Fall back to row 1's "World Map" strref (`396061`).
                if ask.table == 171
                    && !ask.row_is_index
                    && ask.row > 0
                    && matches!(ask.column, CellColumn::Hash(0x3273_F70D))
                    && value == 0
                    && let Some(fallback_row) = table.find_row(1)
                {
                    value = table.int(fallback_row, column).unwrap_or(0);
                }
                Some(M2daCell::Int(value))
            }
            gda::CellType::Float => Some(M2daCell::Float(table.float(row, column).unwrap_or(0.0))),
            gda::CellType::Bool => Some(M2daCell::Bool(table.bool(row, column).unwrap_or(false))),
            gda::CellType::String | gda::CellType::Resource => {
                *text = table.string(row, column).unwrap_or_default();
                Some(M2daCell::Text(text))
            }
            gda::CellType::Other(_) => None,
        }
    }
}
