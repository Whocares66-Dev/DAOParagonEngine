//! The ModuleOverrides worksheet and the permitted overrides it lists.

use crate::tables::Tables;

/// Part of `GdaStore::FindTableByName` (0x004E0590). Only a worksheet has a numeric ID.
pub fn worksheet_named(install: &paragon_assets::Index, name: &str) -> Option<i32> {
    paragon_assets::GdaTables::of(install)
        .store(install)
        .find_table_id_by_name(name)
}

/// The ModuleOverrides table's rows, each (ModuleName 0xC9112DDA, the column 0x4612C7F7: the overrides the module
/// allows), as `SaveLoadProxy::RefreshHeroes` (0x006CFB60) finds the table by its name (`GdaStore::FindTableByName`
/// 0x004E0590); none where the install has no such table. Only an add-in has one: its m2da_base_<tag>.gda gives a row
/// labelled "ModuleOverrides", whose ID names the worksheet; the table is that worksheet as core merges it
/// (`Index::Worksheet`, DAOLib 0206a7e: every m2da_base file the game merges, an add-in's among them; of one ID the
/// first file's row, the rows by ID).
pub fn module_overrides(install: &paragon_assets::Index) -> Option<Vec<(String, String)>> {
    const OVERRIDES: u32 = 0x4612_C7F7;
    module_overrides_column(install, OVERRIDES)
}

/// The ModuleOverrides table's rows as (ModuleName, the tag column 0x634D845D), which
/// `GetModuleOverrideListWithCurrent` (0x0062A560) adds to a save's override list.
pub fn module_override_tags(install: &paragon_assets::Index) -> Option<Vec<(String, String)>> {
    const TAG: u32 = 0x634D_845D; // the tag column read at 0x0062A560's loop
    module_overrides_column(install, TAG)
}

/// The ModuleOverrides table's rows as (ModuleName, the column 0x8CB2BE08), what the names of the module's own interface
/// files start with ([`paragon_core::gui::panels::saves::module_file_prefix`]).
pub fn module_file_prefixes(install: &paragon_assets::Index) -> Option<Vec<(String, String)>> {
    const PREFIX: u32 = 0x8CB2_BE08;
    module_overrides_column(install, PREFIX)
}

fn module_overrides_column(install: &paragon_assets::Index, column: u32) -> Option<Vec<(String, String)>> {
    const MODULE_NAME: u32 = 0xC911_2DDA; // ModuleName, 0x0062A560's and 0x006CFB60's tests
    let worksheet = worksheet_named(install, "ModuleOverrides")?;
    let rows = install.worksheet_rows(worksheet).ok()?;
    Some(
        rows.into_iter()
            .filter_map(|id| {
                let row = install.worksheet_row(worksheet, id).ok()?;
                let module = row.hashed(MODULE_NAME)?.text()?.to_owned();
                let value = row.hashed(column)?.text()?.to_owned();
                Some((module, value))
            })
            .collect(),
    )
}
