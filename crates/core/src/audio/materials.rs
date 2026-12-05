//! What a creature's sounds are made of, and the event each of its clips' sound events names in the sound tables (DAOLib
//! dev/AUDIO.md, section 8): the materials `CCCreature::SetSoundMaterials` (0x006A0910) keeps, the labels the hit tables
//! are read by, and the table, row and column of each event `CCCreature::PlayAnimationEventSound` (0x006B6290) plays. The
//! host reads the cells ([`Data`]) and plays what these name.

use crate::animation::character::{NO_BASE_ITEM, slot_of_inventory_slot};
use crate::audio::movement_sounds::clamp_armour;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::projectile::RESULT_NO_TARGET;
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::Object;
use crate::world::state::object::ObjectType;
use crate::world::state::object::model_state::ModelState;
use crate::{SPACE_AND_TAB, trim};

/// The table number [`Data`]'s reads take for a table named by its file (`GetM2DA*`'s -1).
const BY_FILE: i32 = -1;

/// The worksheet `CAppearance::EquipmentVariationTable` (0x00748550) answers for a slot with no variation or no base item.
const DEFAULT_VARIATION_SHEET: i32 = 0x50;

/// The footstep type and the size `SetSoundMaterials` (0x006A0910) gives a creature whose apr_base row lacks the cell: the
/// default its `CRules::GetString` calls are handed ("Unknown", the string at 0x00AFEBC8).
const MISSING_SOUND_LABEL: &str = "Unknown";

/// A hand's sound material when none is read (`SetSoundMaterials` 0x006A0910 sets +0x938 and +0x93C to -1 at 0x006A0ABE).
const NO_HAND_MATERIAL: i32 = -1;

/// The chest's appearance slot, whose material and variation the armour's sound is read from (`GetSlotMaterialType`
/// 0x00747DB0 and `GetSlotSoundMatType` 0x007485D0 with slot 0).
const CHEST_APPEARANCE_SLOT: u8 = 0;

/// The label `PlayImpactSound` uses for an empty or "INVALID" one (the string at 0x006A0341).
const UNKNOWN_LABEL: &str = "Unknown";

/// The label the tables hold for a row with none.
const INVALID_LABEL: &str = "INVALID";

/// The clip event an attack's impact is (events.gda 1).
pub const EVENT_IMPACT: u32 = 1;

/// The clip event a cast's hit is where its text holds `|PlayHit` (events.gda 7).
pub const EVENT_CAST: u32 = 7;

/// An attack hand's result where the hand made no attack (`SetAttackResult`'s record, 0).
const NO_ATTACK: i32 = 0;

/// The material a cast's hit is keyed by where its target is no creature (`XOR EBX, EBX` at 0x006A5B16 of
/// `MakeAbilityCastSoundKey`): sound_item_materials' row 0.
const NO_BODY_MATERIAL: i32 = 0;

/// The surface under a creature, a row of the movement sounds' tables: the low half of the ground's sound byte (the
/// creature's +0xB6C).
pub fn surface_of(sound_byte: u8) -> i32 {
    i32::from(sound_byte & 0xF)
}

/// The vegetation a creature goes through, a row of sound_vegetation_type: the high half of the ground's sound byte
/// (`CCCreature::UpdateVegetationSound` 0x006A5510), 0 for none.
pub fn vegetation_of(sound_byte: u8) -> i32 {
    i32::from(sound_byte >> 4)
}

/// What a creature's sounds are made of, from its appearance, its items and the ground.
#[derive(Clone, Debug, PartialEq)]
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

/// A table's cell as text, trimmed; none when it is missing, not text, or empty.
pub fn cell_text(data: &dyn Data, table: &str, row: i32, column: &str) -> Option<String> {
    let text = data.m2da_string(BY_FILE, column, row, table)?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn cell_int(data: &dyn Data, table: &str, row: i32, column: &str) -> Option<i32> {
    data.m2da_int(BY_FILE, column, row, table)
}

/// A slot's item's variation row's SoundMatType (`CAppearance::GetSlotSoundMatType` 0x007485D0 over
/// `EquipmentVariationTable` 0x00748550): the row of the worksheet bitm_base's Variation_Worksheet names for the base
/// item; no variation (a byte of 0xFF) or no base item (0xFFFF) reads table 0x50's row, not none (0x007485A9); none for a
/// base item without a worksheet.
fn get_slot_sound_mat_type(data: &dyn Data, base_item: u16, variation: u8) -> Option<i32> {
    let sheet = if variation as i8 == -1 || base_item == NO_BASE_ITEM {
        DEFAULT_VARIATION_SHEET
    } else {
        cell_int(data, "bitm_base", i32::from(base_item), "Variation_Worksheet")?
    };
    data.m2da_int(sheet, "SoundMatType", i32::from(variation), "")
}

/// `CCCreature::SetSoundMaterials` (0x006A0910): apr_base's footstep type and size, the hands' materials and the armour's.
///
/// The apr_base row is the appearance's word (+0x58) as it is, row 0 included (0x006A095B). The footstep type and the size
/// are "Unknown" where the row lacks the cell (the string 0x00AFEBC8 pushed at 0x006A096E and 0x006A0A00), and are cut
/// of spaces and tabs only (`ECString::Trim` 0x004C3310 with 0x00ADEE0C, at 0x006A09B0 and 0x006A0A44) before they are
/// lowercased into the column hash they are kept as ([`Data`]'s columns ignore case). A cell of nothing but spaces and
/// tabs, or an empty one, makes the exe's trim throw out of the whole function, leaving what was set before; Paragon keeps
/// no earlier materials to leave, and such a label is "Unknown".
///
/// Both hands start at -1 (0x006A0ABE). With apr_base's Disabled_Weapon_Sounds set, or the hand's appearance slot empty
/// (`GetSlotBaseItem` 0x00747CF0 answering 0xFFFF), the hand reads Sound_Unarmed (0x7D86F95A), which overwrites it only
/// where the read succeeds; a held item stores bitm_base's InvSoundType (0x7E0505A1), -1 where the cell is missing
/// (0x006A0BE0, 0x006A0BF3).
///
/// The armour starts at 0 and takes Sound_Default_Armor where the row has it. Then, unless Disabled_Armor_Sounds is set,
/// and only where the chest slot's material type (`GetSlotMaterialType` 0x00747DB0, slot 0, as the equips wrote it) is
/// above 0: materialtypes' Sound_MatType of that material is written over it as read, whatever its value (the table's read
/// at 0x006A0C5C writes its out argument), and the slot's variation row's SoundMatType replaces it where that is above 0
/// (`GetSlotSoundMatType` 0x007485D0). A value the sound tables have no row for is Flesh ([`clamp_armour`]).
///
/// The function is `CCCreature`'s: none for an object of another class.
pub fn set_sound_materials(data: &dyn Data, o: &Object, model: &ModelState) -> Option<Materials> {
    let a = model.appearance;
    let apr = "apr_base";
    let flag = |c: &str| cell_int(data, apr, a, c).unwrap_or(0) != 0;
    let unarmed = cell_int(data, apr, a, "Sound_Unarmed");
    let looks = &o.creature_data()?.slot_looks;
    let mut armour = cell_int(data, apr, a, "Sound_Default_Armor").unwrap_or(0);
    let material = looks.get_slot_material_type(CHEST_APPEARANCE_SLOT);
    if !flag("Disabled_Armor_Sounds") && material > 0 {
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
    let silent_weapons = flag("Disabled_Weapon_Sounds");
    let hand = |slot: u8| {
        let base_item = looks.get_slot_base_item(slot);
        if silent_weapons || base_item == NO_BASE_ITEM {
            return unarmed.unwrap_or(NO_HAND_MATERIAL);
        }
        cell_int(data, "bitm_base", i32::from(base_item), "InvSoundType").unwrap_or(NO_HAND_MATERIAL)
    };
    let label = |column: &str| {
        let text = data.m2da_string(BY_FILE, column, a, apr);
        let text = text.as_deref().unwrap_or(MISSING_SOUND_LABEL);
        trim(text, &SPACE_AND_TAB).unwrap_or(MISSING_SOUND_LABEL).to_owned()
    };
    Some(Materials {
        footstep: label("Sound_Footstep_Type"),
        size: label("Sound_Monster_Size"),
        armour: clamp_armour(armour),
        // The appearance slots of the hands (`SlotOfInventorySlot` 0x007480D0), whose base items the rule reads.
        right: hand(slot_of_inventory_slot(SLOT_MAIN)),
        left: hand(slot_of_inventory_slot(SLOT_OFFHAND)),
    })
}

impl Materials {
    /// The material of a hand's weapon, the left's or the right's.
    pub fn hand(&self, left: bool) -> i32 {
        if left { self.left } else { self.right }
    }
}

/// The label of a `sound_item_materials` row, the column its materials name in the hit and body fall tables
/// (`Armor-Chain`).
pub fn material_label(data: &dyn Data, row: i32) -> Option<String> {
    cell_text(data, "sound_item_materials", row, "Label")
}

/// The label `CCreature::PlayImpactSound` (0x006A0220) looks the hit up by for a creature target: slot 0's material type
/// (`GetSlotMaterialType` 0x00747DB0, the chest's appearance slot; a slot nothing has written holds the appearance
/// constructor's -1) turned to its SoundMatType by materialtypes (table 0x59, column 0xBB8AD13B; kept as it is where the
/// row has none), then that row's Label in sound_item_materials (table 0x99). The material is read at 0x006A0270, the
/// label's test at 0x006A02E6 and 0x006A0343: an empty label or "INVALID" is "Unknown" (0x006A0341 to 0x006A035E), a row
/// the table cannot read leaving the label empty. The test is on the label as the table holds it; only then is it trimmed
/// of spaces and tabs (`ECString::Trim` 0x004C3310 with 0x00ADEE0C, at 0x006A0382) and lowercased into the column's hash
/// (0x006A0397, 0x006A03A6; [`Data`]'s columns ignore case). A label of only spaces or tabs makes the trim's `substr`
/// throw: none, and nothing plays.
pub fn impact_armour_label(data: &dyn Data, target: &Object) -> Option<String> {
    let mut material = target
        .creature_data()?
        .slot_looks
        .get_slot_material_type(CHEST_APPEARANCE_SLOT);
    if let Some(m) = cell_int(data, "materialtypes", material, "Sound_MatType") {
        material = m;
    }
    let label = data
        .m2da_string(BY_FILE, "Label", material, "sound_item_materials")
        .unwrap_or_default();
    if label.is_empty() || label == INVALID_LABEL {
        return Some(UNKNOWN_LABEL.to_owned());
    }
    trim(&label, &SPACE_AND_TAB).map(str::to_owned)
}

/// The impact a projectile makes on a wall (0x007E67F0 to 0x005BCAB0): the row is the projectile's prj_base `SoundMatType`
/// (`material`, none when its cell cannot be read), the column the surface's `sound_geometry_mat_types` `Label` (none when
/// the row cannot be read; an empty label or "INVALID" is "Unknown"), trimmed of spaces and tabs (0x00ADEE0C), found in
/// `sound_weapon_hits` by name (the table's column hash ignores case: "Hollow_wood" is "Hollow_Wood"). The empty/INVALID
/// test is on the untrimmed label (0x005BCB34); the trim (`ECString::Trim`) follows, so a label of only spaces or tabs
/// makes the exe's `substr` throw: nothing plays. A negative row reads nothing (`CRules::GetStringByRowId` 0x005B6BA0,
/// the `JL` at 0x005B6BBC). The cell is the event as the table holds it, not trimmed (0x005BCC3E hands it straight to
/// `ForScript_PlaySound` at 0x005BCC53), and an empty one plays nothing (0x005BC7F0 returns at once on a length of 0).
pub fn wall_impact(data: &dyn Data, material: Option<i32>, surface: i32) -> Option<String> {
    let material = material.filter(|m| *m >= 0)?;
    let label = data.m2da_string(BY_FILE, "Label", surface, "sound_geometry_mat_types")?;
    let column = if label.is_empty() || label == INVALID_LABEL {
        UNKNOWN_LABEL
    } else {
        trim(&label, &SPACE_AND_TAB)?
    };
    data.m2da_string(BY_FILE, column, material, "sound_weapon_hits")
        .filter(|event| !event.is_empty())
}

/// The impact a thing of `material` (a row of sound_weapon_hits and sound_item_materials) makes on `target`, the event
/// its slot +0xD8 plays: a creature's (`CCCreature::PlayImpactSound` 0x006A0220) is sound_weapon_hits' cell of the
/// material's row under its armour's label ([`impact_armour_label`]; the read at 0x006A040A); a placeable's
/// (`CCPlaceable::PlayImpactSound` 0x0074C110) is its placeable_types row's cell (its appearance, +0x4F0) under the
/// material's own label in sound_item_materials (0x0074C1B0, 0x0074C229). None where the table has no such cell (the
/// `JZ` after each read skips the play), and for any
/// other object: the two are the slot's only implementations.
pub fn play_impact_sound(data: &dyn Data, target: &Object, model: &ModelState, material: i32) -> Option<String> {
    match target.kind {
        ObjectType::Creature => {
            impact_armour_label(data, target).and_then(|l| cell_text(data, "sound_weapon_hits", material, &l))
        }
        ObjectType::Placeable => play_impact_sound_placeable(data, model.appearance, material),
        _ => None,
    }
}

/// `CCPlaceable::PlayImpactSound` (0x0074C110): the material's Label in sound_item_materials (table 0x99, the read at
/// 0x0074C1B0), cut of spaces and tabs at its ends (`ECString::Trim` 0x004C3310 with 0x00ADEE0C at 0x0074C1CB; a label
/// of only those, the empty one among them, makes the trim throw, so nothing plays) and lowercased into the column's hash
/// (0x0074C1DF, 0x0074C1EE; [`Data`]'s columns ignore case); then the placeable's appearance row (+0x4F0) of
/// placeable_types (table 0x5D, the read at 0x0074C229) under that column, as the table holds it: the event played
/// (0x0074C243). Either read failing skips the play (the `JZ` at 0x0074C1B7 and 0x0074C230), and an empty event plays
/// nothing (`ForScript_PlaySound` 0x005BC7F0 returns at once on a length of 0, +0x14).
fn play_impact_sound_placeable(data: &dyn Data, appearance: i32, material: i32) -> Option<String> {
    let label = data.m2da_string(BY_FILE, "Label", material, "sound_item_materials")?;
    let column = trim(&label, &SPACE_AND_TAB)?;
    data.m2da_string(BY_FILE, column, appearance, "placeable_types")
        .filter(|event| !event.is_empty())
}

/// The mark in a foot down's text that asks for a scuff (`BuildFootDownSoundKey` 0x006AAAA0 finds the string at
/// 0x00B0FC1C, case-sensitive, anywhere in the text).
pub const SCUFF_MARK: &str = "|Scuff";

/// A foot down's event (clip event 14), the key `CCCreature::BuildFootDownSoundKey` (0x006AAAA0) builds: the ground's
/// scuff where the event's text holds [`SCUFF_MARK`] (the key's +0xC), else the ground's row under the creature's footstep
/// type (+0x950, the key's +8). `surface` is the row of the ground's sound byte ([`surface_of`], the key's +4).
pub fn footstep(data: &dyn Data, m: &Materials, surface: i32, text: &str) -> Option<String> {
    if text.contains(SCUFF_MARK) {
        cell_text(data, "sound_movement_scuffing", surface, "ScuffingSound")
    } else {
        cell_text(data, "sound_movement_footsteps", surface, &m.footstep)
    }
}

/// The footstep type whose steps each take a new instance (`CMP dword ptr [ESI + 0x950], 0x9378FA6A` at 0x006B6445 of
/// `CCCreature::PlayAnimationEventSound`: the column hash of `Spider`, `Crc32Wide` 0x004CA9A0 of the lowered name).
const SPIDER_FOOTSTEP_TYPE: &str = "Spider";

/// Whether a creature's foot downs each play a new instance on the body's emitter (0x006B64E7..0x006B65CF: made, resolved,
/// given the walk/run parameter, attached to +0x870 and started with the cutscene scale), with no foot's slot, no gap and no
/// clip keeping it: its footstep type is [`SPIDER_FOOTSTEP_TYPE`], compared as the column hash it is kept as (lowered by
/// `SetSoundMaterials` 0x006A0910, so in any case). Every other creature's step takes its foot's slot.
pub fn steps_take_new_instances(m: &Materials) -> bool {
    m.footstep.eq_ignore_ascii_case(SPIDER_FOOTSTEP_TYPE)
}

/// A foley's event (clip event 17, `CCCreature::BuildMovementSoundKey` 0x0069E7F0 into `LookupSoundEventPaths` case 2):
/// the armour's row (+0x930) of sound_movement_foley (table 0x97) under the column the event's text names, the text cut
/// of spaces and tabs only (`ECString::Trim` 0x004C3310 with 0x00ADEE0C) before it is lowercased into the column's hash
/// ([`Data`]'s columns ignore case). A text of nothing but spaces and tabs, the empty one among them, makes the exe's
/// trim throw: none, and nothing plays.
pub fn foley(data: &dyn Data, m: &Materials, text: &str) -> Option<String> {
    cell_text(data, "sound_movement_foley", m.armour, trim(text, &SPACE_AND_TAB)?)
}

/// A body fall's two events (clip event 18): the ground's row under the creature's size, and under its armour's label.
pub fn bodyfall(data: &dyn Data, m: &Materials, surface: i32) -> [Option<String>; 2] {
    [
        cell_text(data, "sound_bodyfall_creat_size", surface, &m.size),
        material_column(data, m.armour).and_then(|l| cell_text(data, "sound_bodyfall_foley", surface, &l)),
    ]
}

/// A weapon's own sound (clip events 19 Swish, 9 LoadProjectile, 10 Fire, 3 to 6 Sheath and Unsheath): the hand's
/// material's row under the action's column.
pub fn weapon_action(data: &dyn Data, m: &Materials, left: bool, column: &str) -> Option<String> {
    cell_text(data, "sound_weapon_actions", m.hand(left), column)
}

/// The vegetation's rustle (`CCCreature::UpdateVegetationSound` 0x006A5510): the vegetation's row under the creature's size.
pub fn vegetation(data: &dyn Data, m: &Materials, vegetation: i32) -> Option<String> {
    cell_text(data, "sound_vegetation_type", vegetation, &m.size)
}

/// A placeable's own sound (clip event 27, `CCPlaceable::OnAnimationEvent` 0x0074C360): its placeable_types row under the
/// column the event's text names (`ClosedToOpened`). An empty text plays nothing (0x0074C3DD). The text is cut of spaces
/// and tabs only (`ECString::Trim` 0x004C3310 with 0x00ADEE0C, at 0x0074C43A) before it is lowercased into the column's
/// hash (0x0074C459, 0x0074C47A; [`Data`]'s columns ignore case), and the row is the appearance's word (+0x4F0, 0x0074C47F);
/// a row without the cell plays nothing (0x0074C491). A text of nothing but spaces and tabs makes the exe's trim throw:
/// none, and nothing plays.
///
/// Left: event 13 on a door (+0x638 == 1) clears +0x6B0 (0x0074C6E6) before it goes on to `CCObject::OnAnimationEvent`
/// (0x00694EE0), as every event but 27 does. No function stores a non-zero value there (the one other writer is the copy
/// constructor 0x00752110, copying the field itself), so its one reader, the door's leave branch of
/// `CPhysicsTriggerReport::OnTrigger` (0x007E97A7), always finds 0 and the clear changes nothing: no state is kept for it.
pub fn placeable_sound(data: &dyn Data, appearance: i32, text: &str) -> Option<String> {
    cell_text(data, "placeable_types", appearance, trim(text, &SPACE_AND_TAB)?)
}

/// The column a material names in the hit tables, as `SoundManager::GetMaterialLabelHash` (0x005B6F60) makes it: the
/// material's Label in sound_item_materials (table 0x99, column 0xB49CA166), "Unknown" (the string at 0x00AFEBC8) where
/// the row has none or an empty one (the length's test at 0x005B6FBD, its only test: "INVALID" stays itself here, unlike
/// [`impact_armour_label`]'s), then cut of spaces and tabs and lowercased into the column's hash ([`Data`]'s columns
/// ignore case). A label of nothing but spaces and tabs makes the exe's trim throw: none, and nothing plays.
fn material_column(data: &dyn Data, material: i32) -> Option<String> {
    let held = data
        .m2da_string(BY_FILE, "Label", material, "sound_item_materials")
        .unwrap_or_default();
    let label = if held.is_empty() { UNKNOWN_LABEL } else { held.as_str() };
    trim(label, &SPACE_AND_TAB).map(str::to_owned)
}

/// A hit key's event (`SoundManager::LookupSoundEventPaths` 0x005B8C60, case 4): the cell of `table` at `row` under the
/// column `material` names ([`material_column`]), as the table holds it (`AppendTableCellPath` 0x005B8BB0); none where
/// the table has no such cell, and an empty event plays nothing.
fn hit_cell(data: &dyn Data, table: &str, row: i32, material: i32) -> Option<String> {
    let column = material_column(data, material)?;
    data.m2da_string(BY_FILE, &column, row, table)
        .filter(|event| !event.is_empty())
}

/// What a creature is made of for a blow's sound: its body's sound material (+0x930), the armour
/// [`set_sound_materials`] keeps (the default armour of its appearance, its chest's material or variation over it,
/// Flesh for a value the tables have no row for). An object that is no creature has none.
fn body_sound_material(data: &dyn Data, world: &World, id: u32) -> Option<i32> {
    set_sound_materials(data, world.get(id)?, world.model_state(id)?).map(|m| m.armour)
}

/// The event of an attack's impact ([`EVENT_IMPACT`], `CCCreature::BuildAttackImpactSoundKey` 0x006A04A0) or a cast's
/// hit ([`EVENT_CAST`], `CCCreature::MakeAbilityCastSoundKey` 0x006A5B00), which `PlayAnimationEventSound` (0x006B6290)
/// looks up as a hit key ([`hit_cell`]). The outer none is no sound asked for at all, the inner none an event the tables
/// do not have.
///
/// An impact asks nothing where its hand's record made no attack, missed, or struck no target (the record's result 0, 3
/// or 8, 0x006A04D2 to 0x006A04E8). Its target is the object the record names (`AttackRecord::GetTarget` 0x006A0480):
/// - a creature (slot +0x10): sound_weapon_hits (table 0x9A) at the hand's weapon's row, under the column of the
///   target's body sound material (`MOV EBX, [EAX+0x930]` at 0x006A0517), which an unarmoured creature has too (its
///   appearance's default armour: Flesh, Fur, Scale), where a projectile's impact asks the chest slot alone
///   ([`play_impact_sound`], `CCCreature::PlayImpactSound` 0x006A0220);
/// - a placeable (slot +0x24): placeable_types (table 0x5D) at its appearance's row (the word +0x4F0, 0x006A0559),
///   under the column of the hand's weapon's material;
/// - anything else, or no object: a key naming table 0, which has no cell.
///
/// A cast's event asks nothing without `|PlayHit` in its text (`EventStringHasPlayHit` 0x0069E720), and nothing where
/// the cast record's target (+4) is the caster itself (0x006A5B2C). Otherwise it is sound_weapon_hits at the hand's
/// weapon's row under the column of the target's body sound material where the target is a creature
/// (`GetCreatureById` at 0x006A5B37), of material 0 where it is anything else or nothing; the hand's attack record plays
/// no part.
pub fn hit(
    data: &dyn Data,
    world: &World,
    attacker: &Object,
    m: &Materials,
    event: u32,
    text: &str,
    left: bool,
) -> Option<Option<String>> {
    // The records are the creature's (+0xC60): an attacker of another class asks for no sound.
    let records = attacker.creature_data()?;
    let weapon = m.hand(left);
    if event == EVENT_CAST {
        if !text.contains("|PlayHit") || records.cast.target == attacker.id {
            return None;
        }
        let struck = world
            .get(records.cast.target)
            .filter(|t| t.kind == ObjectType::Creature)
            .and_then(|_| body_sound_material(data, world, records.cast.target))
            .unwrap_or(NO_BODY_MATERIAL);
        return Some(hit_cell(data, "sound_weapon_hits", weapon, struck));
    }
    let record = records.attack.hands[usize::from(left)];
    if matches!(record.result, NO_ATTACK | RESULT_MISS | RESULT_NO_TARGET) {
        return None;
    }
    Some(match world.get(record.target) {
        Some(t) if t.kind == ObjectType::Creature => body_sound_material(data, world, record.target)
            .and_then(|struck| hit_cell(data, "sound_weapon_hits", weapon, struck)),
        Some(t) if t.kind == ObjectType::Placeable => world
            .model_state(record.target)
            .and_then(|m| hit_cell(data, "placeable_types", m.appearance, weapon)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::projectile::RESULT_BLOCKED;
    use crate::math::Vec3;
    use std::collections::HashMap;

    /// Cells by (table file or worksheet number, row, column in lower case).
    #[derive(Default)]
    struct Cells {
        ints: HashMap<(String, i32, String), i32>,
        texts: HashMap<(String, i32, String), String>,
    }

    impl Cells {
        fn key(table: i32, file: &str, row: i32, column: &str) -> (String, i32, String) {
            let table = if table == BY_FILE {
                file.to_owned()
            } else {
                table.to_string()
            };
            (table, row, column.to_ascii_lowercase())
        }

        fn int(mut self, table: &str, row: i32, column: &str, v: i32) -> Self {
            self.ints.insert((table.into(), row, column.to_ascii_lowercase()), v);
            self
        }

        fn text(mut self, table: &str, row: i32, column: &str, v: &str) -> Self {
            self.texts
                .insert((table.into(), row, column.to_ascii_lowercase()), v.into());
            self
        }
    }

    impl Data for Cells {
        fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
            self.ints.get(&Self::key(table, file, row, column)).copied()
        }

        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }

        fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
            self.texts.get(&Self::key(table, file, row, column)).cloned()
        }
    }

    /// Fixture: an appearance row, a base item for the main hand and one for the chest, a chest material type.
    const APPEARANCE: i32 = 14;
    const SWORD: u16 = 7;
    const CHEST: u16 = 30;
    const CHAIN_MATERIAL: i32 = 5;

    /// A creature of the fixture's appearance in a world of its own: its main hand's base item, its chest's material and
    /// variation.
    fn creature_in(world: &mut World, main: Option<u16>, chest_material: i32, chest_variation: u8) -> u32 {
        let id = world.add(ObjectType::Creature, "creature", "", 0, Vec3::ZERO);
        world.model_state_mut(id).expect("the creature").appearance = APPEARANCE;
        let o = world.get_mut(id).expect("the creature");
        let looks = &mut crate::test_support::creature_data_mut(o).slot_looks;
        if let Some(item) = main {
            looks.base_item[usize::from(slot_of_inventory_slot(SLOT_MAIN))] = item;
        }
        looks.base_item[usize::from(CHEST_APPEARANCE_SLOT)] = CHEST;
        looks.material[usize::from(CHEST_APPEARANCE_SLOT)] = chest_material;
        looks.variation[usize::from(CHEST_APPEARANCE_SLOT)] = chest_variation;
        id
    }

    fn creature(main: Option<u16>, chest_material: i32, chest_variation: u8) -> Object {
        let mut world = World::default();
        let id = creature_in(&mut world, main, chest_material, chest_variation);
        world.get(id).expect("the creature").clone()
    }

    /// A creature's materials (`CCCreature::SetSoundMaterials` 0x006A0910 makes them for a creature alone).
    #[track_caller]
    fn materials(data: &dyn Data, o: &Object) -> Materials {
        set_sound_materials(data, o, &fixture_model()).expect("a creature's materials")
    }

    /// The model state [`creature_in`] gives its creature: the fixture's appearance.
    fn fixture_model() -> ModelState {
        ModelState {
            appearance: APPEARANCE,
            ..ModelState::default()
        }
    }

    fn tables() -> Cells {
        Cells::default()
            .text("apr_base", APPEARANCE, "Sound_Footstep_Type", " Humanoid_Large ")
            .int("apr_base", APPEARANCE, "Sound_Unarmed", 9)
            .int("apr_base", APPEARANCE, "Sound_Default_Armor", 17)
            .int("bitm_base", i32::from(SWORD), "InvSoundType", 1)
            .int("materialtypes", CHAIN_MATERIAL, "Sound_MatType", 12)
            .text("sound_item_materials", 12, "Label", "Armor-Chain")
            .text("sound_item_materials", 0, "Label", "INVALID")
            .text("sound_weapon_hits", 1, "Armor-Chain", "hits/sword/chain")
            .text("sound_weapon_hits", 1, "Unknown", "hits/sword/unknown")
    }

    /// 0x006A0910: the labels with their "Unknown" default, a held item's InvSoundType, an empty hand's Sound_Unarmed, the
    /// chest's material over the default armour.
    #[test]
    fn set_sound_materials_reads_the_appearance_the_hands_and_the_chest() {
        let m = materials(&tables(), &creature(Some(SWORD), CHAIN_MATERIAL, 0xFF));
        assert_eq!(m.footstep, "Humanoid_Large", "trimmed");
        assert_eq!(m.size, "Unknown", "the default where the row lacks the cell");
        assert_eq!(
            (m.right, m.left),
            (1, 9),
            "the sword's material, the empty hand's unarmed"
        );
        assert_eq!(m.armour, 12);
        // No material on the chest: the appearance's default armour.
        assert_eq!(materials(&tables(), &creature(None, 0, 0xFF)).armour, 17);
    }

    /// 0x006A0ABE and 0x006A0BF3: a hand whose cell cannot be read stays at -1.
    #[test]
    fn set_sound_materials_leaves_a_hand_at_minus_one_where_its_cell_is_missing() {
        let bare = Cells::default();
        let m = materials(&bare, &creature(Some(SWORD), 0, 0xFF));
        assert_eq!((m.right, m.left), (NO_HAND_MATERIAL, NO_HAND_MATERIAL));
        assert_eq!(
            m.armour, 16,
            "no default armour is 0, which the tables have no row for: Flesh"
        );
    }

    /// 0x006A0AFC: with the weapons' sounds disabled both hands are the unarmed material, whatever they hold.
    #[test]
    fn set_sound_materials_reads_unarmed_for_both_hands_where_weapon_sounds_are_disabled() {
        let t = tables().int("apr_base", APPEARANCE, "Disabled_Weapon_Sounds", 1);
        let m = materials(&t, &creature(Some(SWORD), 0, 0xFF));
        assert_eq!((m.right, m.left), (9, 9));
    }

    /// 0x006A0C5C: the material's Sound_MatType is written over the armour as it is read, so one of 0 leaves the tables no
    /// row and the armour is Flesh, not the appearance's default; and Disabled_Armor_Sounds keeps the default.
    #[test]
    fn set_sound_materials_takes_the_materials_sound_type_whatever_its_value() {
        let zero = tables().int("materialtypes", CHAIN_MATERIAL, "Sound_MatType", 0);
        let m = materials(&zero, &creature(None, CHAIN_MATERIAL, 0xFF));
        assert_eq!(m.armour, 16, "not the default armour's 17");
        let silent = tables().int("apr_base", APPEARANCE, "Disabled_Armor_Sounds", 1);
        assert_eq!(materials(&silent, &creature(None, CHAIN_MATERIAL, 0xFF)).armour, 17);
    }

    /// 0x006A096E and 0x006A0A00: a label the row lacks is "Unknown"; one it holds is read as it is.
    #[test]
    fn set_sound_materials_reads_the_footstep_type_and_size_or_unknown() {
        let t = tables().text("apr_base", APPEARANCE, "Sound_Monster_Size", "Large");
        let m = materials(&t, &creature(None, 0, 0xFF));
        assert_eq!((m.footstep.as_str(), m.size.as_str()), ("Humanoid_Large", "Large"));
        let bare = materials(&Cells::default(), &creature(None, 0, 0xFF));
        assert_eq!(
            (bare.footstep.as_str(), bare.size.as_str()),
            (MISSING_SOUND_LABEL, MISSING_SOUND_LABEL)
        );
    }

    /// 0x006A09B0 and 0x006A0A44: the labels are cut of spaces and tabs at their ends only; a newline and what lies between
    /// are kept.
    #[test]
    fn set_sound_materials_trims_only_spaces_and_tabs_from_the_labels() {
        let t = tables()
            .text("apr_base", APPEARANCE, "Sound_Footstep_Type", "\t Humanoid Large \t")
            .text("apr_base", APPEARANCE, "Sound_Monster_Size", " Large\n");
        let m = materials(&t, &creature(None, 0, 0xFF));
        assert_eq!(m.footstep, "Humanoid Large");
        assert_eq!(m.size, "Large\n");
    }

    /// 0x006A0B63 to 0x006A0BF9: a held item's InvSoundType, each hand from its own slot (3 the right, 4 the left), -1 where
    /// the cell is missing.
    #[test]
    fn a_held_items_hand_takes_its_inventory_sound_type_or_minus_one() {
        const SHIELD: u16 = 8;
        let t = tables().int("bitm_base", i32::from(SHIELD), "InvSoundType", 4);
        let mut o = creature(Some(SWORD), 0, 0xFF);
        crate::test_support::creature_data_mut(&mut o).slot_looks.base_item
            [usize::from(slot_of_inventory_slot(SLOT_OFFHAND))] = SHIELD;
        let m = materials(&t, &o);
        assert_eq!((m.right, m.left), (1, 4));
        assert_eq!((m.hand(false), m.hand(true)), (1, 4));
        let mut unknown = creature(Some(99), 0, 0xFF);
        crate::test_support::creature_data_mut(&mut unknown)
            .slot_looks
            .base_item[usize::from(slot_of_inventory_slot(SLOT_OFFHAND))] = SHIELD;
        let m = materials(&tables(), &unknown);
        assert_eq!((m.right, m.left), (NO_HAND_MATERIAL, NO_HAND_MATERIAL));
    }

    /// 0x006A0AFE to 0x006A0B53: an empty hand takes Sound_Unarmed, -1 where the row lacks it.
    #[test]
    fn an_empty_hand_takes_the_unarmed_sound_or_minus_one() {
        let m = materials(&tables(), &creature(None, 0, 0xFF));
        assert_eq!((m.right, m.left), (9, 9));
        let m = materials(&Cells::default(), &creature(None, 0, 0xFF));
        assert_eq!((m.right, m.left), (NO_HAND_MATERIAL, NO_HAND_MATERIAL));
    }

    /// 0x006A0AFC and 0x006A0B58: with the weapons' sounds disabled no InvSoundType is read, even where Sound_Unarmed is
    /// missing: the hands stay -1.
    #[test]
    fn disabled_weapon_sounds_read_no_inventory_sound_type() {
        let t = Cells::default()
            .int("apr_base", APPEARANCE, "Disabled_Weapon_Sounds", 1)
            .int("bitm_base", i32::from(SWORD), "InvSoundType", 1);
        let m = materials(&t, &creature(Some(SWORD), 0, 0xFF));
        assert_eq!((m.right, m.left), (NO_HAND_MATERIAL, NO_HAND_MATERIAL));
    }

    /// 0x006A0C0D and 0x006A0C29: the armour is Sound_Default_Armor where the row has it, else 0 (which is Flesh).
    #[test]
    fn the_armour_starts_at_the_default_armour_or_zero() {
        let t = tables().int("apr_base", APPEARANCE, "Sound_Default_Armor", 11);
        assert_eq!(materials(&t, &creature(None, 0, 0xFF)).armour, 11);
        assert_eq!(materials(&Cells::default(), &creature(None, 0, 0xFF)).armour, 16);
    }

    /// 0x006A0C52: a chest material of 0 or below (a cleared slot's -1) reads neither materialtypes nor the variation.
    #[test]
    fn a_chest_material_not_above_zero_keeps_the_default_armour() {
        const SHEET: i32 = 400;
        let t = tables()
            .int("materialtypes", -1, "Sound_MatType", 12)
            .int("materialtypes", 0, "Sound_MatType", 12)
            .int("bitm_base", i32::from(CHEST), "Variation_Worksheet", SHEET)
            .int(&SHEET.to_string(), 3, "SoundMatType", 23);
        for material in [0, -1] {
            assert_eq!(materials(&t, &creature(None, material, 3)).armour, 17);
        }
    }

    /// 0x006A0C89 to 0x006A0CA9: an armour the sound tables have no row for (below 10, 14, 15, 19 to 22, above 25) is
    /// Flesh, 16.
    #[test]
    fn an_armour_outside_the_sound_tables_rows_is_flesh() {
        for (default, armour) in [
            (9, 16),
            (10, 10),
            (13, 13),
            (14, 16),
            (15, 16),
            (18, 18),
            (19, 16),
            (22, 16),
            (23, 23),
            (25, 25),
            (26, 16),
            (-5, 16),
        ] {
            let t = Cells::default().int("apr_base", APPEARANCE, "Sound_Default_Armor", default);
            assert_eq!(materials(&t, &creature(None, 0, 0xFF)).armour, armour, "{default}");
        }
    }

    /// Fixture for `EquipmentVariationTable` (0x00748550): the chest's own worksheet, and the variation the slot holds.
    const SHEET: i32 = 400;
    const VARIATION: u8 = 3;

    /// The chest's armour where its base item's worksheet's rows answer 23 and the default worksheet's 24, both at the
    /// variation and at 0xFF; the materialtypes row alone would give 12.
    fn armour_by_sheet(t: Cells, base_item: u16, variation: u8) -> i32 {
        let t = t
            .int(&SHEET.to_string(), i32::from(VARIATION), "SoundMatType", 23)
            .int(&SHEET.to_string(), 0xFF, "SoundMatType", 23)
            .int(
                &DEFAULT_VARIATION_SHEET.to_string(),
                i32::from(VARIATION),
                "SoundMatType",
                24,
            )
            .int(&DEFAULT_VARIATION_SHEET.to_string(), 0xFF, "SoundMatType", 24);
        let mut o = creature(None, CHAIN_MATERIAL, variation);
        crate::test_support::creature_data_mut(&mut o).slot_looks.base_item[usize::from(CHEST_APPEARANCE_SLOT)] =
            base_item;
        materials(&t, &o).armour
    }

    fn with_sheet() -> Cells {
        tables().int("bitm_base", i32::from(CHEST), "Variation_Worksheet", SHEET)
    }

    /// 0x00748567 and 0x007485A9: no variation (0xFF) reads the default worksheet 0x50, though the base item names its own.
    #[test]
    fn no_variation_reads_the_default_worksheet() {
        assert_eq!(armour_by_sheet(with_sheet(), CHEST, 0xFF), 24);
    }

    /// 0x0074856B and 0x007485A9: no base item (0xFFFF) reads the default worksheet 0x50, whatever the variation.
    #[test]
    fn no_base_item_reads_the_default_worksheet() {
        assert_eq!(armour_by_sheet(with_sheet(), NO_BASE_ITEM, VARIATION), 24);
    }

    /// 0x00748572 to 0x0074859F: a base item and a variation read the worksheet bitm_base's Variation_Worksheet names.
    #[test]
    fn a_base_item_and_variation_read_the_items_worksheet() {
        assert_eq!(armour_by_sheet(with_sheet(), CHEST, VARIATION), 23);
    }

    /// 0x0074858F and 0x007485C1: a base item with no Variation_Worksheet cell has no worksheet, not the default one: the
    /// materialtypes' value stands.
    #[test]
    fn a_base_item_without_a_worksheet_reads_no_worksheet() {
        assert_eq!(armour_by_sheet(tables(), CHEST, VARIATION), 12);
    }

    /// 0x0074859F: a worksheet number the store has no table for reads nothing: the materialtypes' value stands.
    #[test]
    fn a_worksheet_with_no_table_reads_nothing() {
        let t = tables().int("bitm_base", i32::from(CHEST), "Variation_Worksheet", 999);
        assert_eq!(armour_by_sheet(t, CHEST, VARIATION), 12);
    }

    /// The chest's armour with its variation `variation` and the item's worksheet's SoundMatType cells `cells`; the
    /// materialtypes row alone gives 12.
    fn armour_by_variation(variation: u8, cells: &[(i32, i32)]) -> i32 {
        let t = cells.iter().fold(with_sheet(), |t, (row, v)| {
            t.int(&SHEET.to_string(), *row, "SoundMatType", *v)
        });
        materials(&t, &creature(None, CHAIN_MATERIAL, variation)).armour
    }

    /// 0x007485F0 to 0x00748610: the row is the variation byte read unsigned, a byte above 0x7F its own row; 0xFF is row
    /// 255 of the default worksheet.
    #[test]
    fn the_sound_mat_type_row_is_the_variation_read_unsigned() {
        assert_eq!(armour_by_variation(200, &[(200, 25), (-56, 23)]), 25);
        assert_eq!(armour_by_variation(VARIATION, &[(i32::from(VARIATION), 23)]), 23);
        let default = with_sheet().int(&DEFAULT_VARIATION_SHEET.to_string(), 255, "SoundMatType", 24);
        assert_eq!(materials(&default, &creature(None, CHAIN_MATERIAL, 0xFF)).armour, 24);
    }

    /// 0x00748614 to 0x00748618: a SoundMatType of 0 or below is no answer; the materialtypes' value stands.
    #[test]
    fn a_sound_mat_type_not_above_zero_is_no_answer() {
        for v in [0, -1, -5] {
            assert_eq!(armour_by_variation(VARIATION, &[(i32::from(VARIATION), v)]), 12, "{v}");
        }
        assert_eq!(
            armour_by_variation(VARIATION, &[(i32::from(VARIATION), 1)]),
            16,
            "1 is an answer, then Flesh"
        );
    }

    /// 0x0074860E: a worksheet without the variation's cell is no answer.
    #[test]
    fn a_missing_sound_mat_type_cell_is_no_answer() {
        assert_eq!(armour_by_variation(VARIATION, &[(4, 23)]), 12);
    }

    /// 0x007485EB: no worksheet is no answer, whatever another worksheet holds at the variation's row.
    #[test]
    fn no_worksheet_is_no_sound_mat_type() {
        let t = tables()
            .int(&SHEET.to_string(), i32::from(VARIATION), "SoundMatType", 23)
            .int(
                &DEFAULT_VARIATION_SHEET.to_string(),
                i32::from(VARIATION),
                "SoundMatType",
                24,
            );
        assert_eq!(materials(&t, &creature(None, CHAIN_MATERIAL, VARIATION)).armour, 12);
    }

    /// 0x007485D0 over 0x00748550: the variation's row of the base item's worksheet replaces the armour where above 0; a
    /// slot with no variation reads the default worksheet 0x50.
    #[test]
    fn the_chests_variation_row_replaces_the_armour_where_it_is_above_zero() {
        const SHEET: i32 = 400;
        const VARIATION: u8 = 3;
        let t = tables()
            .int("bitm_base", i32::from(CHEST), "Variation_Worksheet", SHEET)
            .int(&SHEET.to_string(), i32::from(VARIATION), "SoundMatType", 23);
        assert_eq!(materials(&t, &creature(None, CHAIN_MATERIAL, VARIATION)).armour, 23);
        let none = t.int(&SHEET.to_string(), i32::from(VARIATION), "SoundMatType", 0);
        assert_eq!(materials(&none, &creature(None, CHAIN_MATERIAL, VARIATION)).armour, 12);
        // No variation (0xFF): the default sheet's row 0xFF.
        let default = tables().int(&DEFAULT_VARIATION_SHEET.to_string(), 0xFF, "SoundMatType", 24);
        assert_eq!(materials(&default, &creature(None, CHAIN_MATERIAL, 0xFF)).armour, 24);
    }

    /// The impact a thing of the sword's material makes on a creature whose chest holds `chest_material`, as the
    /// creature's `PlayImpactSound` (0x006A0220) plays it for a projectile that strikes it. (A blow's own impact, clip
    /// event 1, is keyed by the struck creature's body material instead: `BuildAttackImpactSoundKey` 0x006A04A0.)
    fn impact_on(t: &Cells, chest_material: i32) -> Option<String> {
        /// Fixture: the sword's row of sound_weapon_hits (its bitm_base InvSoundType in `tables`).
        const SWORD_SOUND: i32 = 1;
        play_impact_sound(t, &creature(None, chest_material, 0xFF), &fixture_model(), SWORD_SOUND)
    }

    /// 0x006A026B: the material is the chest appearance slot's (slot 0), not another slot's.
    #[test]
    fn the_impact_label_reads_the_chest_slots_material() {
        let t = tables().text("sound_item_materials", 13, "Label", "Armor-Plate");
        let mut o = creature(None, CHAIN_MATERIAL, 0xFF);
        crate::test_support::creature_data_mut(&mut o).slot_looks.material[1] = 13;
        assert_eq!(impact_armour_label(&t, &o).as_deref(), Some("Armor-Chain"));
    }

    /// 0x006A0287 to 0x006A029D: materialtypes' Sound_MatType replaces the material where the row has it; a material with
    /// no materialtypes row is looked up as it is.
    #[test]
    fn the_impact_label_takes_the_materials_sound_type_or_keeps_the_material() {
        let t = tables();
        assert_eq!(
            impact_armour_label(&t, &creature(None, CHAIN_MATERIAL, 0xFF)).as_deref(),
            Some("Armor-Chain")
        );
        assert_eq!(
            impact_armour_label(&t, &creature(None, 12, 0xFF)).as_deref(),
            Some("Armor-Chain"),
            "kept as it is"
        );
    }

    /// 0x006A02DF: the label is the row's Label in sound_item_materials; a row the table cannot read leaves it empty, which
    /// is "Unknown".
    #[test]
    fn the_impact_label_is_the_rows_label_or_unknown_where_the_row_is_missing() {
        let t = tables().text("sound_item_materials", 30, "Label", "Armor-Leather");
        assert_eq!(
            impact_armour_label(&t, &creature(None, 30, 0xFF)).as_deref(),
            Some("Armor-Leather")
        );
        assert_eq!(
            impact_armour_label(&t, &creature(None, 77, 0xFF)).as_deref(),
            Some(UNKNOWN_LABEL)
        );
    }

    /// 0x006A02E1 to 0x006A035E: an empty label or one that is exactly "INVALID" is "Unknown".
    #[test]
    fn an_empty_or_invalid_impact_label_is_unknown() {
        let t = tables().text("sound_item_materials", 30, "Label", "");
        assert_eq!(
            impact_armour_label(&t, &creature(None, 30, 0xFF)).as_deref(),
            Some(UNKNOWN_LABEL)
        );
        assert_eq!(
            impact_armour_label(&t, &creature(None, 0, 0xFF)).as_deref(),
            Some(UNKNOWN_LABEL),
            "INVALID"
        );
    }

    /// 0x006A02E1 then 0x006A0382: the INVALID test is on the label as stored; only then are spaces and tabs cut from its
    /// ends, so " INVALID" is the column "INVALID", not "Unknown"; what lies between and other blanks are kept.
    #[test]
    fn the_impact_label_is_trimmed_of_spaces_and_tabs_after_the_invalid_test() {
        let t = tables()
            .text("sound_item_materials", 30, "Label", " INVALID")
            .text("sound_item_materials", 31, "Label", "\t Armor-Chain ")
            .text("sound_item_materials", 32, "Label", " Armor Chain\n");
        assert_eq!(
            impact_armour_label(&t, &creature(None, 30, 0xFF)).as_deref(),
            Some(INVALID_LABEL)
        );
        assert_eq!(
            impact_armour_label(&t, &creature(None, 31, 0xFF)).as_deref(),
            Some("Armor-Chain")
        );
        assert_eq!(
            impact_armour_label(&t, &creature(None, 32, 0xFF)).as_deref(),
            Some("Armor Chain\n")
        );
    }

    /// 0x006A0382: a label of only spaces and tabs makes the trim throw; nothing plays.
    #[test]
    fn an_impact_label_of_only_blanks_plays_nothing() {
        let t = tables().text("sound_item_materials", 30, "Label", " \t ");
        assert_eq!(impact_armour_label(&t, &creature(None, 30, 0xFF)), None);
        assert_eq!(impact_on(&t, 30), None);
    }

    /// 0x006A0397 to 0x006A040A: the label is lowercased into sound_weapon_hits' column, the row the weapon's material.
    #[test]
    fn the_impact_is_the_weapons_row_under_the_label_ignoring_case() {
        let t = tables().text("sound_item_materials", 30, "Label", "ARMOR-chain");
        assert_eq!(impact_on(&t, 30).as_deref(), Some("hits/sword/chain"));
        assert_eq!(impact_on(&t, CHAIN_MATERIAL).as_deref(), Some("hits/sword/chain"));
        assert_eq!(
            impact_on(&t, 0).as_deref(),
            Some("hits/sword/unknown"),
            "INVALID is Unknown"
        );
    }

    /// 0x006A040C: no cell at the weapon's material and the label plays nothing.
    #[test]
    fn an_impact_the_hits_table_lacks_plays_nothing() {
        let t = tables().text("sound_item_materials", 30, "Label", "Armor-Leather");
        assert_eq!(impact_on(&t, 30), None);
    }

    /// `CProjectile::PlaySurfaceHitSound` (0x007E67F0): a projectile whose prj_base row has no SoundMatType cell
    /// (`CRules::GetInt` false, 0x007E6818) plays nothing, where the same wall sounds for one that has it.
    #[test]
    fn play_surface_hit_sound_0x007e67f0_no_sound_mat_type_plays_nothing() {
        let t = tables().text("sound_geometry_mat_types", 5, "Label", "Armor-Chain");
        assert_eq!(wall_impact(&t, None, 5), None);
        assert_eq!(wall_impact(&t, Some(1), 5).as_deref(), Some("hits/sword/chain"));
    }

    /// `CProjectile::PlaySurfaceHitSound` (0x007E67F0) hands `PlayWeaponHitSound` (0x005BCAB0) the SoundMatType as the row
    /// of sound_weapon_hits and the surface, whose sound_geometry_mat_types Label names the column (0x007E682F, 0x007E6830).
    #[test]
    fn play_surface_hit_sound_0x007e67f0_the_material_is_the_row_and_the_surface_the_column() {
        let t = Cells::default()
            .text("sound_geometry_mat_types", 3, "Label", "Stone")
            .text("sound_geometry_mat_types", 4, "Label", "Wood")
            .text("sound_weapon_hits", 1, "Stone", "arrow/stone")
            .text("sound_weapon_hits", 1, "Wood", "arrow/wood")
            .text("sound_weapon_hits", 2, "Stone", "bolt/stone")
            .text("sound_weapon_hits", 2, "Wood", "bolt/wood");
        assert_eq!(wall_impact(&t, Some(1), 3).as_deref(), Some("arrow/stone"));
        assert_eq!(wall_impact(&t, Some(1), 4).as_deref(), Some("arrow/wood"));
        assert_eq!(wall_impact(&t, Some(2), 3).as_deref(), Some("bolt/stone"));
        assert_eq!(wall_impact(&t, Some(2), 4).as_deref(), Some("bolt/wood"));
    }

    /// `PlayWeaponHitSound` (0x005BCAB0): the cell of sound_weapon_hits at the material's row under the surface's Label.
    #[test]
    fn play_weapon_hit_sound_plays_the_hits_cell_at_the_material_under_the_surfaces_label() {
        let t = Cells::default()
            .text("sound_geometry_mat_types", 3, "Label", "Stone")
            .text("sound_weapon_hits", 2, "Stone", "bolt/stone")
            .text("sound_weapon_hits", 2, "Wood", "bolt/wood")
            .text("sound_weapon_hits", 1, "Stone", "arrow/stone");
        assert_eq!(wall_impact(&t, Some(2), 3).as_deref(), Some("bolt/stone"));
    }

    /// 0x005BCB2A: a surface whose Label cannot be read plays nothing, though the hits table has an Unknown column.
    #[test]
    fn play_weapon_hit_sound_plays_nothing_when_the_surface_label_cannot_be_read() {
        let t = tables();
        assert_eq!(wall_impact(&t, Some(1), 99), None);
    }

    /// 0x005BCB30: an empty Label is the "Unknown" column.
    #[test]
    fn play_weapon_hit_sound_an_empty_label_is_unknown() {
        let t = tables().text("sound_geometry_mat_types", 6, "Label", "");
        assert_eq!(wall_impact(&t, Some(1), 6).as_deref(), Some("hits/sword/unknown"));
    }

    /// 0x005BCB5E: a Label equal to "INVALID" is the "Unknown" column; the test is exact and before the trim, so a padded
    /// INVALID is trimmed into the column "INVALID" itself.
    #[test]
    fn play_weapon_hit_sound_an_invalid_label_is_unknown_only_when_exact() {
        let t = tables()
            .text("sound_geometry_mat_types", 6, "Label", INVALID_LABEL)
            .text("sound_geometry_mat_types", 7, "Label", " INVALID ")
            .text("sound_weapon_hits", 1, INVALID_LABEL, "hits/sword/invalid");
        assert_eq!(wall_impact(&t, Some(1), 6).as_deref(), Some("hits/sword/unknown"));
        assert_eq!(wall_impact(&t, Some(1), 7).as_deref(), Some("hits/sword/invalid"));
    }

    /// 0x005BCBCC: any other Label is cut of spaces and tabs at both ends before it names the column.
    #[test]
    fn play_weapon_hit_sound_trims_spaces_and_tabs_from_the_label() {
        let t = tables().text("sound_geometry_mat_types", 5, "Label", " \tArmor-Chain\t ");
        assert_eq!(wall_impact(&t, Some(1), 5).as_deref(), Some("hits/sword/chain"));
    }

    /// 0x005BCBCC: a Label of only spaces and tabs makes the trim throw: nothing plays, not even Unknown.
    #[test]
    fn play_weapon_hit_sound_a_blank_label_plays_nothing() {
        let t = tables().text("sound_geometry_mat_types", 7, "Label", " \t ");
        assert_eq!(wall_impact(&t, Some(1), 7), None);
    }

    /// 0x005BCBE1: the column is lowercased into its hash, so the Label's case does not matter.
    #[test]
    fn play_weapon_hit_sound_finds_the_column_whatever_its_case() {
        let t = tables().text("sound_geometry_mat_types", 12, "Label", "ARMOR-chain");
        assert_eq!(wall_impact(&t, Some(1), 12).as_deref(), Some("hits/sword/chain"));
    }

    /// 0x005B6BBC, 0x005BCC49: a negative row, a row the table lacks or a cell it lacks plays nothing.
    #[test]
    fn play_weapon_hit_sound_plays_nothing_for_a_row_or_cell_the_hits_table_lacks() {
        let t = tables()
            .text("sound_geometry_mat_types", 5, "Label", "Armor-Chain")
            .text("sound_geometry_mat_types", 8, "Label", "Stone")
            .text("sound_weapon_hits", -1, "Armor-Chain", "hits/negative");
        assert_eq!(wall_impact(&t, Some(-1), 5), None);
        assert_eq!(wall_impact(&t, Some(40), 5), None);
        assert_eq!(wall_impact(&t, Some(1), 8), None);
    }

    /// 0x005BCC53: the event is played as the table holds it, not trimmed.
    #[test]
    fn play_weapon_hit_sound_plays_the_cell_untrimmed() {
        let t = tables().text("sound_geometry_mat_types", 8, "Label", "Stone").text(
            "sound_weapon_hits",
            1,
            "Stone",
            " hits/sword/stone\t",
        );
        assert_eq!(wall_impact(&t, Some(1), 8).as_deref(), Some(" hits/sword/stone\t"));
    }

    /// 0x005BC7F0 returns at once on an empty path: an empty cell plays nothing.
    #[test]
    fn play_weapon_hit_sound_an_empty_cell_plays_nothing() {
        let t =
            tables()
                .text("sound_geometry_mat_types", 8, "Label", "Stone")
                .text("sound_weapon_hits", 1, "Stone", "");
        assert_eq!(wall_impact(&t, Some(1), 8), None);
    }

    #[test]
    fn the_grounds_sound_byte_holds_the_surface_low_and_the_vegetation_high() {
        assert_eq!((surface_of(0x35), vegetation_of(0x35)), (5, 3));
        assert_eq!(vegetation_of(0x05), 0);
    }

    #[test]
    fn a_clips_sound_events_name_their_tables_rows_and_columns() {
        let t = tables()
            .text("sound_movement_footsteps", 5, "Humanoid_Large", "fs/large/stone")
            .text("sound_movement_scuffing", 5, "ScuffingSound", "fs/scuff/stone")
            .text("sound_movement_foley", 12, "Run", "foley/chain/run")
            .text("sound_bodyfall_creat_size", 5, "Unknown", "fall/unknown/stone")
            .text("sound_bodyfall_foley", 5, "Armor-Chain", "fall/chain/stone")
            .text("sound_weapon_actions", 1, "Swish", "sword/swish")
            .text("sound_weapon_actions", 9, "Swish", "fist/swish")
            .text("sound_vegetation_type", 2, "Unknown", "veg/grass")
            .text("placeable_types", 40, "ClosedToOpened", "door/open");
        let m = materials(&t, &creature(Some(SWORD), CHAIN_MATERIAL, 0xFF));
        assert_eq!(footstep(&t, &m, 5, "").as_deref(), Some("fs/large/stone"));
        assert_eq!(footstep(&t, &m, 5, SCUFF_MARK).as_deref(), Some("fs/scuff/stone"));
        assert_eq!(foley(&t, &m, " Run ").as_deref(), Some("foley/chain/run"));
        assert_eq!(foley(&t, &m, "\nRun"), None, "only spaces and tabs are cut");
        assert_eq!(
            bodyfall(&t, &m, 5),
            [Some("fall/unknown/stone".into()), Some("fall/chain/stone".into())]
        );
        assert_eq!(weapon_action(&t, &m, false, "Swish").as_deref(), Some("sword/swish"));
        assert_eq!(weapon_action(&t, &m, true, "Swish").as_deref(), Some("fist/swish"));
        assert_eq!(vegetation(&t, &m, 2).as_deref(), Some("veg/grass"));
        assert_eq!(placeable_sound(&t, 40, " ClosedToOpened").as_deref(), Some("door/open"));
        assert_eq!(footstep(&t, &m, 6, ""), None, "a surface the table has no row for");
    }

    /// A door's row of placeable_types for the placeable's sound tests.
    fn door_sounds() -> Cells {
        Cells::default().text("placeable_types", 40, "ClosedToOpened", "door/open")
    }

    /// 0x0074C47F..0x0074C48D: event 27's sound is the cell of the appearance's row under the column its text names.
    #[test]
    fn a_placeables_sound_is_its_placeable_types_row_under_the_column_the_text_names() {
        let t = door_sounds().text("placeable_types", 41, "ClosedToOpened", "gate/open");
        assert_eq!(placeable_sound(&t, 40, "ClosedToOpened").as_deref(), Some("door/open"));
        assert_eq!(placeable_sound(&t, 41, "ClosedToOpened").as_deref(), Some("gate/open"));
    }

    /// 0x0074C43A: `ECString::Trim` with the set at 0x00ADEE0C cuts spaces and tabs at the ends, and nothing else: a
    /// newline stays in the column's name, which then names no column.
    #[test]
    fn a_placeables_sound_text_is_cut_of_spaces_and_tabs_only() {
        let t = door_sounds();
        assert_eq!(
            placeable_sound(&t, 40, " \tClosedToOpened\t ").as_deref(),
            Some("door/open")
        );
        assert_eq!(placeable_sound(&t, 40, "ClosedToOpened\n"), None);
        assert_eq!(placeable_sound(&t, 40, "\r\nClosedToOpened"), None);
        assert_eq!(
            placeable_sound(&t, 40, "Closed ToOpened"),
            None,
            "only the ends are cut"
        );
    }

    /// 0x0074C459, 0x0074C47A: the trimmed text is lowercased before it is hashed, so the column matches in any case.
    #[test]
    fn a_placeables_sound_column_matches_in_any_case() {
        let t = door_sounds();
        assert_eq!(placeable_sound(&t, 40, "CLOSEDTOOPENED").as_deref(), Some("door/open"));
        assert_eq!(placeable_sound(&t, 40, "closedtoopened").as_deref(), Some("door/open"));
    }

    /// 0x0074C3DD: an empty text returns before the table is read; one of only spaces and tabs makes the trim throw.
    #[test]
    fn a_placeables_sound_with_an_empty_or_blank_text_plays_nothing() {
        // A column with an empty name, which only a text not refused could read.
        let t = door_sounds().text("placeable_types", 40, "", "door/none");
        assert_eq!(placeable_sound(&t, 40, ""), None);
        assert_eq!(placeable_sound(&t, 40, " \t "), None);
    }

    /// 0x0074C491: the table's read failing (no such cell in the row, or no such row) plays nothing.
    #[test]
    fn a_placeables_sound_without_the_cell_plays_nothing() {
        let t = door_sounds();
        assert_eq!(placeable_sound(&t, 40, "OpenedToClosed"), None);
        assert_eq!(placeable_sound(&t, 39, "ClosedToOpened"), None);
    }

    /// 0x006B6445: the footstep type's column hash against `Spider`'s (0x9378FA6A); the label is hashed lowered, so any
    /// case of it matches, and any other type takes its foot's slot.
    #[test]
    fn only_a_spider_footstep_type_takes_a_new_instance_each_step() {
        let with_type = |label: &str| {
            let t = Cells::default().text("apr_base", APPEARANCE, "Sound_Footstep_Type", label);
            materials(&t, &creature(None, 0, 0xFF))
        };
        assert!(steps_take_new_instances(&with_type(SPIDER_FOOTSTEP_TYPE)));
        assert!(steps_take_new_instances(&with_type("spider")));
        assert!(
            steps_take_new_instances(&with_type(" SPIDER\t")),
            "trimmed of spaces and tabs first"
        );
        assert!(!steps_take_new_instances(&with_type("Humanoid_Large")));
        assert!(!steps_take_new_instances(&with_type("Spiders")));
        assert!(
            !steps_take_new_instances(&materials(&Cells::default(), &creature(None, 0, 0xFF))),
            "no cell is Unknown"
        );
    }

    /// 0x006B6445: the literal the footstep type's hash is compared with, 0x9378FA6A, is `Crc32Wide` (0x004CA9A0) of the
    /// lowered `Spider`, the hash a column's name is kept as.
    #[test]
    fn the_hash_the_handler_compares_the_footstep_type_with_is_spiders() {
        let lowered: Vec<u16> = SPIDER_FOOTSTEP_TYPE.to_ascii_lowercase().encode_utf16().collect();
        assert_eq!(crate::world::pool::crc_32_wide(&lowered), 0x9378_FA6A);
    }

    /// `BuildFootDownSoundKey` (0x006AAAA0): the key's scuff flag is `|Scuff` found anywhere in the event's text, case
    /// and all (0x006AAB33-0x006AAB4A); a scuff reads sound_movement_scuffing by the surface, else sound_movement_footsteps'
    /// row under the footstep type (+0x950).
    #[test]
    fn build_foot_down_sound_key_scuffs_where_the_text_holds_the_mark() {
        let t = tables()
            .text("sound_movement_footsteps", 5, "Humanoid_Large", "fs/large/stone")
            .text("sound_movement_scuffing", 5, "ScuffingSound", "fs/scuff/stone");
        let m = materials(&t, &creature(Some(SWORD), CHAIN_MATERIAL, 0xFF));
        assert_eq!(footstep(&t, &m, 5, "Left|Scuff").as_deref(), Some("fs/scuff/stone"));
        assert_eq!(footstep(&t, &m, 5, "|Scuff|Right").as_deref(), Some("fs/scuff/stone"));
        assert_eq!(
            footstep(&t, &m, 5, "Left|scuff").as_deref(),
            Some("fs/large/stone"),
            "case-sensitive"
        );
        assert_eq!(
            footstep(&t, &m, 5, "Left Scuff").as_deref(),
            Some("fs/large/stone"),
            "the bar is part of it"
        );
        assert_eq!(footstep(&t, &m, 5, "Left").as_deref(), Some("fs/large/stone"));
    }

    /// `GetSurfaceSoundRow` (0x006A0590), the key's surface: the sound byte's low nibble, whatever vegetation is above it.
    #[test]
    fn build_foot_down_sound_key_takes_the_surface_from_the_low_nibble() {
        let t = tables().text("sound_movement_footsteps", 5, "Humanoid_Large", "fs/large/stone");
        let m = materials(&t, &creature(Some(SWORD), CHAIN_MATERIAL, 0xFF));
        assert_eq!(surface_of(0x05), 5);
        assert_eq!(surface_of(0xF5), 5);
        assert_eq!(
            footstep(&t, &m, surface_of(0x75), "").as_deref(),
            Some("fs/large/stone")
        );
    }

    /// Fixture: the default armour of the fixture's appearance, a beast's hide.
    const FUR: i32 = 17;

    /// The hit tables: a sword (material 1) against chain, fur and material 0, and against a crate.
    fn hit_tables() -> Cells {
        tables()
            .text("sound_item_materials", FUR, "Label", "Fur")
            .text("sound_item_materials", 1, "Label", "Sword")
            .text("sound_weapon_hits", 1, "Fur", "hits/sword/fur")
            .text("sound_weapon_hits", 1, "INVALID", "hits/sword/nothing")
            .text("placeable_types", 40, "Sword", "crate/hit")
    }

    /// A melee blow that lands shall sound as the weapon against what the struck creature's body is made of, its
    /// appearance's own hide where it wears no armour, and as the struck placeable's own sound for the weapon; a hand
    /// that made no attack, missed or had no target shall ask for no sound (`BuildAttackImpactSoundKey` 0x006A04A0).
    #[test]
    fn a_blows_impact_sounds_by_the_struck_creatures_body_or_the_struck_placeable() {
        let t = hit_tables();
        let mut world = World::default();
        let armoured = creature_in(&mut world, None, CHAIN_MATERIAL, 0xFF);
        let beast = creature_in(&mut world, None, 0, 0xFF);
        let crate_ = world.add(ObjectType::Placeable, "crate", "", 0, Vec3::ZERO);
        world.model_state_mut(crate_).expect("the crate").appearance = 40;
        let mut attacker = creature(Some(SWORD), 0, 0xFF);
        let m = materials(&t, &attacker);
        let mut struck = |target: u32, result: i32| {
            let hand = &mut crate::test_support::creature_data_mut(&mut attacker).attack.hands[0];
            (hand.target, hand.result) = (target, result);
            hit(&t, &world, &attacker, &m, EVENT_IMPACT, "", false)
        };
        const HIT: i32 = 1;
        assert_eq!(struck(armoured, HIT), Some(Some("hits/sword/chain".into())));
        assert_eq!(
            struck(beast, HIT),
            Some(Some("hits/sword/fur".into())),
            "no armour worn: the appearance's default armour, not the unknown material"
        );
        assert_eq!(struck(armoured, RESULT_BLOCKED), Some(Some("hits/sword/chain".into())));
        assert_eq!(struck(crate_, HIT), Some(Some("crate/hit".into())));
        assert_eq!(
            struck(crate::scripting::value::OBJECT_INVALID, HIT),
            Some(None),
            "a blow on no object has no event"
        );
        for silent in [NO_ATTACK, RESULT_MISS, RESULT_NO_TARGET] {
            assert_eq!(struck(armoured, silent), None);
        }
    }

    /// A cast's hit shall sound only where its clip event says `|PlayHit`, as the caster's weapon against the body of the
    /// creature its cast record names, against material 0 where that names no creature, and not at all where the caster
    /// cast on itself; whom its hand last attacked shall play no part (`MakeAbilityCastSoundKey` 0x006A5B00).
    #[test]
    fn a_casts_hit_sounds_by_the_cast_records_target_and_never_for_a_cast_on_oneself() {
        let t = hit_tables();
        let mut world = World::default();
        let armoured = creature_in(&mut world, None, CHAIN_MATERIAL, 0xFF);
        let beast = creature_in(&mut world, None, 0, 0xFF);
        let caster = creature_in(&mut world, Some(SWORD), 0, 0xFF);
        // The caster's hand last struck the armoured one.
        let struck_before = world.get_mut(caster).expect("the caster");
        let hand = &mut crate::test_support::creature_data_mut(struck_before).attack.hands[0];
        (hand.target, hand.result) = (armoured, 1);
        let mut cast_at = |target: u32, text: &str| {
            crate::test_support::creature_data_mut(world.get_mut(caster).expect("the caster"))
                .cast
                .target = target;
            let caster = world.get(caster).expect("the caster");
            hit(&t, &world, caster, &materials(&t, caster), EVENT_CAST, text, false)
        };
        assert_eq!(cast_at(beast, "x|PlayHit"), Some(Some("hits/sword/fur".into())));
        assert_eq!(cast_at(beast, "x"), None, "no |PlayHit");
        assert_eq!(cast_at(caster, "x|PlayHit"), None, "a cast on oneself");
        assert_eq!(
            cast_at(crate::scripting::value::OBJECT_INVALID, "x|PlayHit"),
            Some(Some("hits/sword/nothing".into())),
            "no creature: material 0's label names the column"
        );
    }

    /// Fixture: a placeable's appearance row and a material row.
    const CRATE: i32 = 40;
    const WOOD: i32 = 3;

    /// An object of `kind` with the appearance [`CRATE`], and its model state.
    fn struck_object(kind: ObjectType) -> (Object, ModelState) {
        let mut world = World::default();
        let id = world.add(kind, "o", "", 0, Vec3::ZERO);
        world.model_state_mut(id).expect("the object").appearance = CRATE;
        (
            world.get(id).expect("the object").clone(),
            world.model_state(id).expect("the object").clone(),
        )
    }

    /// [`play_impact_sound`] of [`WOOD`] on an object of `kind` made by [`struck_object`].
    fn impact_on_kind(t: &Cells, kind: ObjectType) -> Option<String> {
        let (o, m) = struck_object(kind);
        play_impact_sound(t, &o, &m, WOOD)
    }

    /// The placeable's sound for [`WOOD`] where sound_item_materials' Label is `label` and placeable_types' row [`CRATE`]
    /// holds `event` under the column `column`.
    fn placeable_impact(label: Option<&str>, column: &str, event: &str) -> Option<String> {
        let mut t = Cells::default().text("placeable_types", CRATE, column, event);
        if let Some(label) = label {
            t = t.text("sound_item_materials", WOOD, "Label", label);
        }
        impact_on_kind(&t, ObjectType::Placeable)
    }

    /// `CCPlaceable::PlayImpactSound` (0x0074C110): the placeable_types cell at its appearance row (+0x4F0, 0x0074C15F)
    /// under the column sound_item_materials' Label of the material names (0x0074C1B0, 0x0074C229).
    #[test]
    fn play_impact_sound_0x0074c110_plays_the_appearance_rows_cell_under_the_materials_label() {
        let t = Cells::default()
            .text("sound_item_materials", WOOD, "Label", "Wood")
            .text("sound_item_materials", 4, "Label", "Stone")
            .text("placeable_types", CRATE, "Wood", "crate/wood")
            .text("placeable_types", CRATE, "Stone", "crate/stone")
            .text("placeable_types", 41, "Wood", "barrel/wood");
        let (o, m) = struck_object(ObjectType::Placeable);
        assert_eq!(play_impact_sound(&t, &o, &m, WOOD).as_deref(), Some("crate/wood"));
        assert_eq!(play_impact_sound(&t, &o, &m, 4).as_deref(), Some("crate/stone"));
    }

    /// 0x0074C1DF..0x0074C1EE: the trimmed label is lowercased into the column's hash, so the column is found whatever
    /// the label's case.
    #[test]
    fn play_impact_sound_0x0074c110_finds_the_column_in_any_case() {
        assert_eq!(
            placeable_impact(Some("WOOD"), "wood", "crate/wood").as_deref(),
            Some("crate/wood")
        );
        assert_eq!(
            placeable_impact(Some("wood"), "Wood", "crate/wood").as_deref(),
            Some("crate/wood")
        );
    }

    /// 0x0074C1CB: the label is cut of spaces and tabs (0x00ADEE0C) at its ends, its inside kept; nothing else is cut.
    #[test]
    fn play_impact_sound_0x0074c110_trims_spaces_and_tabs_off_the_label() {
        assert_eq!(
            placeable_impact(Some(" \tWood Plank\t "), "Wood Plank", "crate/wood").as_deref(),
            Some("crate/wood")
        );
        assert_eq!(
            placeable_impact(Some("\nWood"), "Wood", "crate/wood"),
            None,
            "a newline is not in the set: the column is \"\\nWood\""
        );
    }

    /// 0x0074C1CB: a label of only spaces and tabs, or an empty one, makes the trim's `substr` throw: nothing plays, even
    /// where placeable_types has a column of that name.
    #[test]
    fn play_impact_sound_0x0074c110_an_empty_or_blank_label_plays_nothing() {
        assert_eq!(placeable_impact(Some(""), "", "crate/empty"), None);
        assert_eq!(placeable_impact(Some(" \t "), "", "crate/empty"), None);
        assert_eq!(placeable_impact(Some(" \t "), " \t ", "crate/blank"), None);
    }

    /// 0x0074C1B7: a material with no Label cell plays nothing.
    #[test]
    fn play_impact_sound_0x0074c110_no_label_plays_nothing() {
        assert_eq!(placeable_impact(None, "Wood", "crate/wood"), None);
    }

    /// 0x0074C230: no placeable_types cell at the appearance row under the label's column plays nothing: another column,
    /// or the column on another row.
    #[test]
    fn play_impact_sound_0x0074c110_no_cell_under_the_column_plays_nothing() {
        assert_eq!(placeable_impact(Some("Wood"), "Stone", "crate/stone"), None);
        let t = Cells::default()
            .text("sound_item_materials", WOOD, "Label", "Wood")
            .text("placeable_types", CRATE + 1, "Wood", "barrel/wood");
        assert_eq!(impact_on_kind(&t, ObjectType::Placeable), None);
    }

    /// 0x0074C23C: the cell is handed to `ForScript_PlaySound` as the table holds it, not trimmed; an empty one plays
    /// nothing (0x005BC7F0 returns on a length of 0).
    #[test]
    fn play_impact_sound_0x0074c110_plays_the_cell_untrimmed_and_an_empty_one_not_at_all() {
        assert_eq!(
            placeable_impact(Some("Wood"), "Wood", " crate/wood ").as_deref(),
            Some(" crate/wood ")
        );
        assert_eq!(placeable_impact(Some("Wood"), "Wood", ""), None);
    }

    /// 0x0074C1B0..0x0074C1CB: the label is used as it is, with none of the creature's (0x006A0220) "INVALID" or empty to
    /// "Unknown": an "INVALID" label names the column "INVALID".
    #[test]
    fn play_impact_sound_0x0074c110_takes_no_unknown_for_an_invalid_label() {
        assert_eq!(
            placeable_impact(Some(INVALID_LABEL), INVALID_LABEL, "crate/invalid").as_deref(),
            Some("crate/invalid")
        );
        assert_eq!(
            placeable_impact(Some(INVALID_LABEL), UNKNOWN_LABEL, "crate/unknown"),
            None
        );
        assert_eq!(placeable_impact(Some(""), UNKNOWN_LABEL, "crate/unknown"), None);
    }

    /// The slot +0xD8 `play_impact_sound` stands for: a placeable's is 0x0074C110's (placeable_types), a creature's
    /// 0x006A0220's (sound_weapon_hits), whatever the other table holds; any other kind plays nothing.
    #[test]
    fn play_impact_sound_0x0074c110_is_the_placeables_alone() {
        let t = Cells::default()
            .text("sound_item_materials", WOOD, "Label", "Wood")
            .text("placeable_types", CRATE, "Wood", "crate/wood")
            .text("sound_weapon_hits", WOOD, "Wood", "hits/wood");
        assert_eq!(impact_on_kind(&t, ObjectType::Placeable).as_deref(), Some("crate/wood"));
        assert_ne!(impact_on_kind(&t, ObjectType::Creature).as_deref(), Some("crate/wood"));
        for kind in [ObjectType::Waypoint, ObjectType::Item, ObjectType::Projectile] {
            assert_eq!(impact_on_kind(&t, kind), None, "{kind:?}");
        }
    }
}
