//! post_game_save (m2da_base 288, PostGameSave): the row a post-campaign save's entry is read from.

use super::table;
use crate::world::game::Data;

table! { post_game_save = 288 {
    /// The area list a post-campaign save comes back to. Its one exe reader, `CCModule::WriteToSave` 0x005FEC00, keeps
    /// the list it had where the cell is absent (`PUSH 0x64210c1b` at 0x005FEDA6; the string getter at 0x005FEDAF
    /// writes only a cell it finds), so it answers none and that reader's port says what it keeps.
    area_list: Text "AreaList" 0x64210C1B, absent by reader;
    /// The area a post-campaign save comes back to; absent, as `area_list` (`PUSH 0x4f978e51` at 0x005FEDBE, the getter
    /// at 0x005FEDC7).
    area: Text "Area" 0x4F978E51, absent by reader;
    /// The x of the place a post-campaign save writes the hero at; 0.0 where absent (`GameModeLoading::Worker`
    /// 0x006C6520: the float getter's out `FLDZ` at 0x006C6781; `PUSH 0xcf96218c` at 0x006C6799, the y's at 0x006C67AE,
    /// the z's at 0x006C67C3).
    position_x: Float "PositionX" 0xCF96218C, absent 0.0;
    position_y: Float "PositionY" 0xD68D10CD, absent 0.0;
    position_z: Float "PositionZ" 0xFDA0430E, absent 0.0;
    /// The x of the vector a post-campaign save writes the hero turned along; 0.0 where absent (0x006C6520: `FLDZ` at
    /// 0x006C67DC; `PUSH 0x256d749b` at 0x006C67F4, the y's at 0x006C6809, the z's at 0x006C681E).
    orientation_x: Float "OrientationX" 0x256D749B, absent 0.0;
    orientation_y: Float "OrientationY" 0x3C7645DA, absent 0.0;
    orientation_z: Float "OrientationZ" 0x175B1619, absent 0.0;
} }

/// Whether the tables hold the table, as the post-campaign save's two readers find it before they read it
/// (`GdaStore::FindTable` 0x004DF580 through the rules: the `JZ` at 0x005FED97 in `CCModule::WriteToSave` and at
/// 0x006C677B in `GameModeLoading::Worker`).
pub fn present(tables: &dyn Data) -> bool {
    super::present(tables, ID)
}
