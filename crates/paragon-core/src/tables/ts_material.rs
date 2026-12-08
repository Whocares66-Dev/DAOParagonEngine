//! ts_material (m2da_base 199, Treasure System Material): one row a material progression (an item's MaterialProgress),
//! a column for each band of three levels, giving the material an item of that progression takes at those levels.

use super::table;
use crate::world::game::Data;

table! { ts_material = 199 {
    /// The material of levels 0 to 2; 0 where absent, which `ScaleEquippedItems` 0x006A88F0 skips. As each of the
    /// eight.
    material1: Int "Material1" 0xEE7D8E65, absent 0;
    /// Levels 3 to 5.
    material2: Int "Material2" 0xC550DDA6, absent 0;
    /// Levels 6 to 8.
    material3: Int "Material3" 0xDC4BECE7, absent 0;
    /// Levels 9 to 11.
    material4: Int "Material4" 0x930A7A20, absent 0;
    /// Levels 12 to 14.
    material5: Int "Material5" 0x8A114B61, absent 0;
    /// Levels 15 to 17.
    material6: Int "Material6" 0xA13C18A2, absent 0;
    /// Levels 18 to 20.
    material7: Int "Material7" 0xB82729E3, absent 0;
    /// Levels 21 to 23.
    material8: Int "Material8" 0x3FBF352C, absent 0;
} }

/// How many bands there are: `ScaleEquippedItems` 0x006A88F0 reads a static array of eight column hashes
/// (`s_materialColumnHashes`), and ends the call for a band past it (the bound `CMP EBP, 0x7` at 0x006A89A3).
pub const BANDS: usize = 8;

/// The bands' columns in order.
const BAND_COLUMNS: [fn(&dyn Data, i32) -> i32; BANDS] = [
    material1, material2, material3, material4, material5, material6, material7, material8,
];

/// The material of `band` (a level divided by three, below [`BANDS`]) for the progression `row`: the band's column, 0
/// where absent.
pub fn material(tables: &dyn Data, band: usize, row: i32) -> i32 {
    BAND_COLUMNS[band](tables, row)
}
