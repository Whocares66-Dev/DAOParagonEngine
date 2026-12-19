//! The module's party picker table and entry rows.

use paragon_data::tables::{Row, Tables};
use paragon_formats::gda;

enum PickerTable {
    Worksheet { rows: Vec<Row>, order_column: Option<u32> },
    Standalone(gda::Table),
}

impl PickerTable {
    /// SetPartyPickerStage can name a merged worksheet (Origins) or a standalone GDA
    /// (Awakening's gxapartypicker). Preserve worksheet precedence and raw standalone row order.
    fn read(install: &paragon_assets::Index, name: &str) -> Option<Self> {
        if let Some(sheet) = paragon_data::install_data::worksheet_named(install, name) {
            let rows = install
                .worksheet_rows(sheet)
                .ok()?
                .into_iter()
                .map(|id| install.worksheet_row(sheet, id))
                .collect::<Result<_, _>>()
                .ok()?;
            let order_column = install.worksheet_columns(sheet).ok()?.get(2).copied();
            Some(Self::Worksheet { rows, order_column })
        } else {
            let file = format!("{}.gda", name.trim());
            let bytes = install.read(&file).ok()?;
            Some(Self::Standalone(gda::Table::parse(bytes).ok()?))
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Worksheet { rows, .. } => rows.len(),
            Self::Standalone(table) => table.row_count(),
        }
    }

    fn tags(&self) -> Vec<Option<String>> {
        (0..self.len())
            .map(|i| self.text(i, paragon_core::gui::panels::party::ENTRY_TAG_COLUMN))
            .collect()
    }

    fn order_text(&self, index: usize) -> Option<String> {
        match self {
            Self::Worksheet { order_column, .. } => self.text(index, (*order_column)?),
            Self::Standalone(table) => table.string(index, 2),
        }
    }

    fn text(&self, index: usize, column: u32) -> Option<String> {
        match self {
            Self::Worksheet { rows, .. } => Some(rows.get(index)?.hashed(column)?.text()?.to_owned()),
            Self::Standalone(table) => table.string(index, table.find_column(column)?),
        }
    }

    fn int(&self, index: usize, column: u32) -> Option<i32> {
        match self {
            Self::Worksheet { rows, .. } => Some(rows.get(index)?.hashed(column)?.number()? as i32),
            Self::Standalone(table) => table.int(index, table.find_column(column)?),
        }
    }
}

/// CCParty::BuildPartyPickerList (0x00638580) reads the third column by index,
/// unlike the stage which looks up Tag by hash.
pub(crate) fn picker_order(install: &paragon_assets::Index, table: &str) -> Vec<String> {
    let Some(data) = PickerTable::read(install, table) else {
        return Vec::new();
    };
    (0..data.len()).filter_map(|i| data.order_text(i)).collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::install_data::test_table;
    use paragon_formats::gda::Cell::{Int, Text};

    #[test]
    fn standalone_gda_preserves_duplicate_row_ids_and_reads_column_two() {
        let dir = std::env::temp_dir().join(format!("paragon-picker-entries-{}", std::process::id()));
        let install = paragon_assets::Index::build(&dir, None, None).unwrap();
        install.add_virtual_file(
            "test",
            "custompicker.gda",
            test_table(
                &["ID", "Label", "ThirdCol"],
                &[
                    &[Int(1), Text("first".into()), Text("comp_a".into())],
                    &[Int(1), Text("duplicate_id".into()), Text("comp_b".into())],
                ],
            ),
        );
        assert_eq!(picker_order(&install, "custompicker"), ["comp_a", "comp_b"]);
    }
}
