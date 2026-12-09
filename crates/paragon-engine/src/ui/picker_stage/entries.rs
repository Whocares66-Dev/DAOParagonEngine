//! The module's party picker table and entry rows.

use paragon_data::tables::Tables;

/// The module's picker table found by its name (`name`, none where there is no such table): its worksheet, its rows'
/// ids by index and each row's Tag, as `ReadEntryRows` and `BuildEntries` both read it.
fn picker_table(install: &paragon_assets::Index, name: &str) -> Option<(i32, Vec<i32>, Vec<Option<String>>)> {
    let worksheet = paragon_data::install_data::worksheet_named(install, name)?;
    let ids = install.worksheet_rows(worksheet).unwrap_or_default();
    let tags = ids
        .iter()
        .map(|&id| {
            install
                .worksheet_cell_hashed(worksheet, id, paragon_core::gui::panels::party::ENTRY_TAG_COLUMN)
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
        })
        .collect();
    Some((worksheet, ids, tags))
}

/// The cell of the picker table's row at `index` as the int the table's getter (slot +0x48) writes: none for a cell
/// that is no number, a read that writes nothing.
fn int_cell(install: &paragon_assets::Index, worksheet: i32, ids: &[i32], index: usize, column: u32) -> Option<i32> {
    let cell = install
        .worksheet_cell_hashed(worksheet, *ids.get(index)?, column)
        .ok()?;
    cell.number().map(|n| n as i32)
}

/// An entry's AddAnimation, RemoveAnimation, AddSound and RemoveSound as `ReadEntryRows` (0x00767830, core's
/// `read_entry_rows`) reads them: from the module's picker table ([`picker_table`]); none where there is no such table
/// (0x007678DE: the entry is left as it is).
pub(super) fn entry_row(
    install: &paragon_assets::Index,
    table: &str,
    tag: Option<&str>,
) -> Option<paragon_core::gui::panels::party::EntryRow> {
    paragon_core::gui::panels::party::read_entry_rows(table, tag, |name| {
        let (worksheet, ids, tags) = picker_table(install, name)?;
        Some((tags, move |index: usize, column: u32| {
            int_cell(install, worksheet, &ids, index, column)
        }))
    })
}

/// The stage's entries as `BuildEntries` (0x0076C170, core's `build_entries`) makes them, from the module's picker
/// table ([`picker_table`]; none where there is no such table): a cell's int ([`int_cell`]) or string (slot +0x40), a
/// cell of neither kind a read that writes nothing.
pub(crate) fn build_entries(
    install: &paragon_assets::Index,
    world: &paragon_core::world::World,
    table: &str,
) -> Option<paragon_core::gui::panels::party::BuiltEntries> {
    paragon_core::gui::panels::party::build_entries(world, table, |name| {
        let (worksheet, ids, tags) = picker_table(install, name)?;
        let int_ids = ids.clone();
        let int = move |index: usize, column: u32| int_cell(install, worksheet, &int_ids, index, column);
        let text = move |index: usize, column: u32| {
            let cell = install
                .worksheet_cell_hashed(worksheet, *ids.get(index)?, column)
                .ok()?;
            cell.text().map(str::to_owned)
        };
        Some((tags, int, text))
    })
}
