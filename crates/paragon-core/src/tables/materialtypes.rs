//! materialtypes (m2da_base 89, Material Types): one row a material an item is made of (the item's +0x478).

use super::table;

table! { materialtypes = 89 {
    /// The materialrules row of a material. Its exe readers hold different values where it is absent: 0 in
    /// `CCItem::GetMaterialTypeMaterial` 0x00753C90 (which `CCItem::GetRequirement` 0x00755270 and
    /// `CCItem::GetRuneSlotCount` 0x00753D90 call, and whose 0 `ForScript_GetItemStat` 0x00753CE0 and
    /// `CCCreatureStats::ApplyItemStats` 0x0071B3C0 hold too), 1 in `CCItem::RecalculateCost` 0x00755430 (0x00755443).
    /// So it answers none, and each reader's port holds its own.
    material: Int "Material" 0x56BCE3D9, absent by reader;
    /// `SetSoundMaterials` 0x006A0910 keeps the appearance material. `PlayImpactSound` 0x006A0220 keeps the chest material.
    sound_mat_type: Int "Sound_MatType" 0xBB8AD13B via file, absent by reader;
} }
