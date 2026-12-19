//! bitm_base (m2da_base 6, Items): one row a base item, read by the item's base item (+0x464).

use super::table;

/// The range a ranged attack approaches to where its weapon's row has no `Range`: the float at 0x00B07ECC, loaded at
/// 0x0074305D by `Commands::AttackStart` before its read.
pub const NO_RANGE: f32 = 65505.0;

table! { bitm_base = 6 {
    /// Where the row or the column is absent, `inv_slot_width` shall answer -1: `CItem::GetInventorySize` 0x00A66570
    /// stores -1 in its out before the read and ignores the answer (0x00A66579).
    inv_slot_width: Int "InvSlotWidth" 0xABC4B477, absent -1;
    /// As [`inv_slot_width`], the item's height in the inventory's grid (0x00A66570).
    inv_slot_height: Int "InvSlotHeight" 0xDC0F6A8A, absent -1;
    /// The kind of the base item (2 a melee weapon, 3 a shield, 5 a staff, 6 a bow or crossbow, 7 ammunition). Where
    /// absent it shall answer 0: `CCCreature::HasRangedWeapon` 0x006A2AD0 reads it into a zero (0x006A2B04), and no
    /// other reader's test takes 0 for a kind.
    type_: Int "Type" 0x12A02374, absent 0;
    /// The equipment slots the item fits, a mask. Where absent it shall answer 0, no slot: `CItem::GetEquippableSlots`
    /// 0x00A66440, read by `CCCreature::CanEquipItemInSlot` 0x006AF630 (0x006AF664) and `CItem::IsTwoHanded`
    /// 0x00A664C0.
    equippable_slots: Int "EquippableSlots" 0xD5B0AE22, absent 0;
    /// The property the item's first requirement asks; 0 where absent, no requirement (`CCItem::GetRequirementCount`
    /// 0x007531C0, `CCItem::GetRequirement` 0x00755270).
    req_prop1: Int "ReqProp1" 0x4F10F824, absent 0;
    /// The property of the second requirement; 0 where absent (0x007531C0, 0x00755270).
    req_prop2: Int "ReqProp2" 0x643DABE7, absent 0;
    /// The value the first requirement asks; 0.0 where absent (`CCItem::GetRequirement` 0x00755270).
    req_prop1_val: Float "ReqProp1Val" 0xE9CD3A6C, absent 0.0;
    /// The value the second requirement asks; 0.0 where absent (0x00755270).
    req_prop2_val: Float "ReqProp2Val" 0x67423D8F, absent 0.0;
    /// The base item's rune slots; 0 where absent: `CCItem::GetRuneSlotCount` 0x00753D90 stores 0 before its read.
    rune_count: Int "RuneCount" 0x017132EC, absent 0;
    /// The most a stack of the base item holds; 0 where absent, so the item does not stack (`IsStackable` 0x00753C60).
    stack_size: Int "StackSize" 0x39974122, absent 0;
    /// The template ammunition of the base item is loaded from; empty where absent, the item kept as made
    /// (`CCCreature::MakeAmmunition` 0x006A0750, 0x006A0832).
    default_resource: Text "DefaultResource" 0x575CB751, absent "";
    /// How far along its hold node an attack's projectile is held; 0.0 where absent, the value
    /// `CCCreature::OnAnimEventProjectileLoad` 0x006B6F60 gives its local first (0x006B6F99).
    projectile_offset: Float "ProjectileOffset" 0xFA66B18D, absent 0.0;
    /// The prj_base row a shot of the ammunition flies as; 0 where absent, no projectile
    /// (`CCCreature::ConsumeAmmunition` 0x006A6740 at 0x006A67D6, and the shot's projectile 0x006B6FF1).
    projectile: Int "Projectile" 0x015032BB, absent 0;
    /// The ammunition's base item a launcher shoots; 0 where absent, none (`Equipment::OnItemAdded` 0x00797D10 at
    /// 0x00797DA1, `Equipment::OnItemRemoved` 0x00797E20 at 0x00797E91, `CCCreature::Equip` 0x006BC7F0).
    ammo: Int "Ammo" 0xE6203B7E, absent 0;
    /// The worksheet of the base item's variations ([`crate::tables::item_variations`]). Its readers branch where it is
    /// absent: `CCCreature::MakeAmmunition` 0x006A0750 hands `GetInt` an out it stores nothing in first (the `LEA` at
    /// 0x006A085E) and looks the number up as a table (0x006A088D), and `EquipmentVariationTable` 0x00748550 finds no
    /// table; so it answers none, and each reader's port says what it does then.
    variation_worksheet: Int "Variation_Worksheet" 0x43B54707, absent by reader;
    /// The blade or blunt kind of the weapon; 0 where absent (`CCItem::GetPiercingType` 0x007532A0, 0x007532AE).
    piercing_type: Int "PiercingType" 0x97F088C1, absent 0;
    /// `GetWeaponAttackRating`'s answer (the script command's handler 0x0066A3B0); 0.0 where absent.
    combat_rating: Float "CombatRating" 0xA2CE7725, absent 0.0;
    /// `GetWeaponBaseDamage`'s answer (0x0066A3B0); 0 where absent.
    base_damage: Int "BaseDamage" 0x3F1A84F6, absent 0;
    /// `GetWeaponArmorPenetration`'s answer (`GetHandWeaponArmourPenetration` 0x006A87E0); 0.0 where absent. The
    /// shipped bitm_base has no such column, so in the game it always answers 0.0 (seen in play 2026-10-18).
    armour_penetration: Float "ArmourPenetration" 0x16731BCD, absent 0.0, not shipped;
    /// Whether the item takes a material when it is scaled to a level; 0 where absent, it does not
    /// (`CCItem::GetShowMaterial` 0x00752C80).
    show_material: Int "ShowMaterial" 0x66F63962, absent 0;
    /// Whether a one-handed weapon is heavy; 0 where absent (`CItem::IsHeavyOneHanded` 0x00A664E0).
    is_heavy: Int "IsHeavy" 0x89DE51F1, absent 0;
    /// The reach of a ranged weapon; [`NO_RANGE`] where absent (`Commands::AttackStart` 0x00742FD0 at 0x0074307E).
    range: Float "Range" 0x81F2A384, absent NO_RANGE;
    /// The variation of the equip and unequip sounds; 0 where absent (`CCItem::GetSoundVariation` 0x00753170).
    sound_variation: Int "SoundVariation" 0xEC2488DC, absent 0;
    /// Whether a held item lets a mode's blend tree play, 1 where it does; 1 where absent: `Engine_SetModalAbilityGUI`
    /// 0x0071DA90 stores 1 in each hand's out before its read, and an empty hand counts as 1.
    modalability_blend_tree: Int "ModalabilityBlendTree" 0x074DC804, absent 1;
    /// The item property VFX application permits the visual where the flag is absent.
    suppress_property_vfx: Bool "SuppressPropertyVFX" 0x6E6F65B3, absent false;
    /// The weapon animation tree, empty where absent.
    wield_model: Text "WieldModel", absent "";
    /// The weapon overlay animation tree, empty where absent.
    wield_model_overlay: Text "WieldModelOverlay", absent "";
    /// `SetSoundMaterials` 0x006A0910 uses -1 for a weapon without a sound material (0x006A0BF3).
    inv_sound_type: Int "InvSoundType" 0x7E0505A1, absent -1;
    /// Fallback model loaded by `CCItem::LoadModel` (0x007539B0) when the item's variation model fails to load;
    /// empty where absent.
    default_model: Text "DefaultModel" 0xE7779C8C, absent "";
} }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Tables;

    /// `CCItem::LoadModel` (`0x007539B0`) reads `bitm_base.DefaultModel` (`0xE7779C8C`) when the item's variation
    /// model fails to load, skipping the fallback when absent or empty.
    #[test]
    fn default_model_reads_column_0xe7779c8c_and_defaults_to_empty() {
        assert_eq!(crate::tables::column_hash("DefaultModel"), 0xE777_9C8C);
        let tables = Tables {
            strings: &[(ID, "DefaultModel", 2, "w_lsw_fallback")],
            ..Tables::NONE
        };
        assert_eq!(default_model(&tables, 2), "w_lsw_fallback");
        assert_eq!(default_model(&tables, 99), "");
    }
}
