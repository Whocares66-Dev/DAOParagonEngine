use super::{BY_FILE, cell_int, trim_label};
use crate::animation::character::{NO_BASE_ITEM, slot_of_inventory_slot};
use crate::audio::movement_sounds::clamp_armour;
use crate::game::combat::CreatureData;
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND};
use crate::world::game::Data;
use crate::world::state::object::model_state::ModelState;

/// The worksheet `CAppearance::EquipmentVariationTable` (0x00748550) answers for a slot with no variation or no base
/// item.
pub(super) const DEFAULT_VARIATION_SHEET: i32 = 0x50;

/// The footstep type and the size `SetSoundMaterials` (0x006A0910) gives a creature whose apr_base row lacks the cell:
/// the default its `CRules::GetString` calls are handed ("Unknown", the string at 0x00AFEBC8).
pub(super) const MISSING_SOUND_LABEL: &str = "Unknown";

/// A hand's sound material when none is read (`SetSoundMaterials` 0x006A0910 sets +0x938 and +0x93C to -1 at
/// 0x006A0ABE).
pub(super) const NO_HAND_MATERIAL: i32 = -1;

/// The chest's appearance slot, whose material and variation the armour's sound is read from (`GetSlotMaterialType`
/// 0x00747DB0 and `GetSlotSoundMatType` 0x007485D0 with slot 0).
pub(super) const CHEST_APPEARANCE_SLOT: u8 = 0;

/// What a creature's sounds are made of, from its appearance, its items and the ground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Materials {
    /// apr_base's Sound_Footstep_Type (+0x950), a column of sound_movement_footsteps.
    pub footstep: String,
    /// apr_base's Sound_Monster_Size (+0x934).
    pub size: String,
    /// The armour's material (+0x930), a row of sound_item_materials.
    pub armour: i32,
    /// The hands' materials (+0x938 and +0x93C), rows of sound_weapon_actions and sound_weapon_hits.
    pub right: i32,
    pub left: i32,
}

/// A slot's item's variation row's SoundMatType (`CAppearance::GetSlotSoundMatType` 0x007485D0 over
/// `EquipmentVariationTable` 0x00748550): the row of the worksheet bitm_base's Variation_Worksheet names for the base
/// item; no variation (a byte of 0xFF) or no base item (0xFFFF) reads table 0x50's row, not none (0x007485A9); none for
/// a base item without a worksheet.
fn get_slot_sound_mat_type(data: &dyn Data, base_item: u16, variation: u8) -> Option<i32> {
    let sheet = if variation as i8 == -1 || base_item == NO_BASE_ITEM {
        DEFAULT_VARIATION_SHEET
    } else {
        cell_int(data, "bitm_base", i32::from(base_item), "Variation_Worksheet")?
    };
    data.m2da_int(sheet, "SoundMatType", i32::from(variation), "")
}

/// `CCCreature::SetSoundMaterials` (0x006A0910): apr_base's footstep type and size, the hands' materials and the
/// armour's.
///
/// The apr_base row is the appearance's word (+0x58) as it is, row 0 included (0x006A095B). The footstep type and the
/// size are "Unknown" where the row lacks the cell (the string 0x00AFEBC8 pushed at 0x006A096E and 0x006A0A00), and are
/// cut of spaces and tabs only (`ECString::Trim` 0x004C3310 with 0x00ADEE0C, at 0x006A09B0 and 0x006A0A44) before they
/// are lowercased into the column hash they are kept as ([`Data`]'s columns ignore case). A cell of nothing but spaces
/// and tabs, or an empty one, makes the exe's trim throw out of the whole function, leaving what was set before;
/// Paragon keeps no earlier materials to leave, and such a label is "Unknown".
///
/// Both hands start at -1 (0x006A0ABE). With apr_base's Disabled_Weapon_Sounds set, or the hand's appearance slot empty
/// (`GetSlotBaseItem` 0x00747CF0 answering 0xFFFF), the hand reads Sound_Unarmed (0x7D86F95A), which overwrites it only
/// where the read succeeds; a held item stores bitm_base's InvSoundType (0x7E0505A1), -1 where the cell is missing
/// (0x006A0BE0, 0x006A0BF3).
///
/// The armour starts at 0 and takes Sound_Default_Armor where the row has it. Then, unless Disabled_Armor_Sounds is
/// set, and only where the chest slot's material type (`GetSlotMaterialType` 0x00747DB0, slot 0, as the equips wrote
/// it) is above 0: materialtypes' Sound_MatType of that material is written over it as read, whatever its value (the
/// table's read at 0x006A0C5C writes its out argument), and the slot's variation row's SoundMatType replaces it where
/// that is above 0 (`GetSlotSoundMatType` 0x007485D0). A value the sound tables have no row for is Flesh
/// ([`clamp_armour`]).
///
/// The function is `CCCreature`'s: none for an object of another class.
pub fn set_sound_materials(data: &dyn Data, creature: &CreatureData, model: &ModelState) -> Option<Materials> {
    let a = model.appearance;
    let apr = "apr_base";
    let flag = |c: &str| cell_int(data, apr, a, c).unwrap_or(0) != 0;
    let unarmed = cell_int(data, apr, a, "Sound_Unarmed");
    let looks = &creature.slot_looks;
    let armour = armour_material(data, creature, a);
    let silent_weapons = flag("Disabled_Weapon_Sounds");
    let hand = |slot: u8| {
        let base_item = looks.get_slot_base_item(slot);
        if silent_weapons || base_item == NO_BASE_ITEM {
            return unarmed.unwrap_or(NO_HAND_MATERIAL);
        }
        cell_int(data, "bitm_base", i32::from(base_item), "InvSoundType").unwrap_or(NO_HAND_MATERIAL)
    };
    let label = |column: &str| {
        data.m2da_string(BY_FILE, column, a, apr)
            .and_then(trim_label)
            .unwrap_or_else(|| MISSING_SOUND_LABEL.to_owned())
    };
    Some(Materials {
        footstep: label("Sound_Footstep_Type"),
        size: label("Sound_Monster_Size"),
        armour,
        // The appearance slots of the hands (`SlotOfInventorySlot` 0x007480D0), whose base items the rule reads.
        right: hand(slot_of_inventory_slot(SLOT_MAIN)),
        left: hand(slot_of_inventory_slot(SLOT_OFFHAND)),
    })
}

/// The equipped armour's sound material, with the appearance's default as a fallback.
pub(super) fn armour_material(data: &dyn Data, creature: &CreatureData, appearance: i32) -> i32 {
    let looks = &creature.slot_looks;
    let mut armour = cell_int(data, "apr_base", appearance, "Sound_Default_Armor").unwrap_or(0);
    let material = looks.get_slot_material_type(CHEST_APPEARANCE_SLOT);
    let disabled = cell_int(data, "apr_base", appearance, "Disabled_Armor_Sounds").unwrap_or(0) != 0;
    if !disabled && material > 0 {
        if let Some(m) = cell_int(data, "materialtypes", material, "Sound_MatType") {
            armour = m;
        }
        if let Some(m) = get_slot_sound_mat_type(
            data,
            looks.get_slot_base_item(CHEST_APPEARANCE_SLOT),
            looks.get_slot_variation(CHEST_APPEARANCE_SLOT),
        ) && m > 0
        {
            armour = m;
        }
    }
    clamp_armour(armour)
}

impl Materials {
    /// The material of a hand's weapon, the left's or the right's.
    pub fn hand(&self, left: bool) -> i32 {
        if left { self.left } else { self.right }
    }
}
