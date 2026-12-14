//! The module's party picker table and entry rows.

use paragon_data::tables::{Row, Tables};

struct PickerTable {
    rows: Vec<Row>,
    order_column: Option<u32>,
}

impl PickerTable {
    /// SetPartyPickerStage can name a merged worksheet (Origins) or a standalone GDA
    /// (Awakening's gxapartypicker). Preserve worksheet precedence and file row order.
    fn read(install: &paragon_assets::Index, name: &str) -> Option<Self> {
        let (rows, order_column) = if let Some(sheet) = paragon_data::install_data::worksheet_named(install, name) {
            let rows = install
                .worksheet_rows(sheet)
                .ok()?
                .into_iter()
                .map(|id| install.worksheet_row(sheet, id))
                .collect::<Result<_, _>>()
                .ok()?;
            (rows, install.worksheet_columns(sheet).ok()?.get(2).copied())
        } else {
            let file = format!("{}.gda", name.trim());
            let rows = install
                .table_rows(&file)
                .ok()?
                .into_iter()
                .map(|id| install.table_row(&file, id))
                .collect::<Result<_, _>>()
                .ok()?;
            (rows, install.worksheet_column_types(&file).ok()?.get(2).map(|c| c.0))
        };
        Some(Self { rows, order_column })
    }

    fn tags(&self) -> Vec<Option<String>> {
        (0..self.rows.len())
            .map(|i| self.text(i, paragon_core::gui::panels::party::ENTRY_TAG_COLUMN))
            .collect()
    }

    fn text(&self, index: usize, column: u32) -> Option<String> {
        Some(self.rows.get(index)?.hashed(column)?.text()?.to_owned())
    }

    fn int(&self, index: usize, column: u32) -> Option<i32> {
        Some(self.rows.get(index)?.hashed(column)?.number()? as i32)
    }
}

/// CCParty::BuildPartyPickerList (0x00638580) reads the third column by index,
/// unlike the stage which looks up Tag by hash.
pub(crate) fn picker_order(install: &paragon_assets::Index, table: &str) -> Vec<String> {
    let Some(data) = PickerTable::read(install, table) else {
        return Vec::new();
    };
    (0..data.rows.len())
        .filter_map(|i| data.text(i, data.order_column?))
        .collect()
}

/// ReadEntryRows (0x00767830) supplies the add/remove animations and sounds.
pub(super) fn entry_row(
    install: &paragon_assets::Index,
    table: &str,
    tag: Option<&str>,
) -> Option<paragon_core::gui::panels::party::EntryRow> {
    let data = PickerTable::read(install, table)?;
    paragon_core::gui::panels::party::read_entry_rows(table, tag, |_| {
        Some((data.tags(), |index, column| data.int(index, column)))
    })
}

/// BuildEntries (0x0076C170) matches each party member to its stage row.
pub(crate) fn build_entries(
    install: &paragon_assets::Index,
    world: &paragon_core::world::World,
    table: &str,
) -> Option<paragon_core::gui::panels::party::BuiltEntries> {
    let data = PickerTable::read(install, table)?;
    paragon_core::gui::panels::party::build_entries(world, table, |_| {
        Some((
            data.tags(),
            |index, column| data.int(index, column),
            |index, column| data.text(index, column),
        ))
    })
}
