//! equipmentlayout (m2da_base 161, Equipment Layout): the equipment a creature's tag gives it, row 0 every creature's
//! (`CCCreature::LoadEquipmentLayout` 0x006A3EB0).

use super::table;
use crate::world::game::Data;

table! { equipmentlayout = 161 {
    /// The tag of the creatures a row is for. Empty where absent: `LoadEquipmentLayout` 0x006A3EB0 reads it into an
    /// empty string it makes first, and compares that with the creature's tag.
    tag: Text "Tag" 0x88578372, absent "";
    /// The creature's equipment layout. `LoadEquipmentLayout` 0x006A3EB0 keeps what the creature had where a row lacks
    /// it, so it answers none and the load says what it keeps.
    layout: Int "Layout" 0x35A753C0, absent by reader;
    /// Whether the creature may switch weapon sets (`!= 0`, the `SETNZ` at 0x006A3F9F); none where absent, as
    /// [`layout`].
    enable_weapon_sets: Int "EnableWeaponSets" 0xAF79BA5C, absent by reader;
    /// The creature's available equipment slots, a mask (+0xCB0); none where absent, as [`layout`].
    available_equipment_slots: Int "AvailableEquipmentSlots" 0xBF749E61, absent by reader;
} }

/// The rows' ids in the table's order, as `LoadEquipmentLayout` 0x006A3EB0 walks them; none where there is no table.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}
