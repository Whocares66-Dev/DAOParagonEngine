use super::appearance::{CHEST_APPEARANCE_SLOT, armour_material};
use super::{BY_FILE, Materials, UNKNOWN_LABEL, cell_int, cell_text, trim_label};
use crate::game::combat::CreatureData;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::projectile::RESULT_NO_TARGET;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use crate::{SPACE_AND_TAB, trim};
use std::borrow::Cow;

/// The label the tables hold for a row with none.
pub(super) const INVALID_LABEL: &str = "INVALID";

/// The clip event an attack's impact is (events.gda 1).
pub const EVENT_IMPACT: u32 = 1;

/// The clip event a cast's hit is where its text holds `|PlayHit` (events.gda 7).
pub const EVENT_CAST: u32 = 7;

/// An attack hand's result where the hand made no attack (`SetAttackResult`'s record, 0).
pub(super) const NO_ATTACK: i32 = 0;

/// The material a cast's hit is keyed by where its target is no creature (`XOR EBX, EBX` at 0x006A5B16 of
/// `MakeAbilityCastSoundKey`): sound_item_materials' row 0.
const NO_BODY_MATERIAL: i32 = 0;

/// The label `CCreature::PlayImpactSound` (0x006A0220) looks the hit up by for a creature target: slot 0's material
/// type (`GetSlotMaterialType` 0x00747DB0, the chest's appearance slot; a slot nothing has written holds the appearance
/// constructor's -1) turned to its SoundMatType by materialtypes (table 0x59, column 0xBB8AD13B; kept as it is where
/// the row has none), then that row's Label in sound_item_materials (table 0x99). The material is read at 0x006A0270,
/// the label's test at 0x006A02E6 and 0x006A0343: an empty label or "INVALID" is "Unknown" (0x006A0341 to 0x006A035E),
/// a row the table cannot read leaving the label empty. The test is on the label as the table holds it; only then is it
/// trimmed of spaces and tabs (`ECString::Trim` 0x004C3310 with 0x00ADEE0C, at 0x006A0382) and lowercased into the
/// column's hash (0x006A0397, 0x006A03A6; [`Data`]'s columns ignore case). A label of only spaces or tabs makes the
/// trim's `substr` throw: none, and nothing plays.
pub fn impact_armour_label(data: &dyn Data, target: &CreatureData) -> Option<String> {
    impact_armour_column(data, target).map(Cow::into_owned)
}

fn impact_armour_column(data: &dyn Data, target: &CreatureData) -> Option<Cow<'static, str>> {
    let mut material = target.slot_looks.get_slot_material_type(CHEST_APPEARANCE_SLOT);
    if let Some(m) = cell_int(data, "materialtypes", material, "Sound_MatType") {
        material = m;
    }
    let label = data
        .m2da_string(BY_FILE, "Label", material, "sound_item_materials")
        .unwrap_or_default();
    if label.is_empty() || label == INVALID_LABEL {
        return Some(Cow::Borrowed(UNKNOWN_LABEL));
    }
    trim_label(label).map(Cow::Owned)
}

/// The impact a projectile makes on a wall (0x007E67F0 to 0x005BCAB0): the row is the projectile's prj_base
/// `SoundMatType` (`material`, none when its cell cannot be read), the column the surface's `sound_geometry_mat_types`
/// `Label` (none when the row cannot be read; an empty label or "INVALID" is "Unknown"), trimmed of spaces and tabs
/// (0x00ADEE0C), found in `sound_weapon_hits` by name (the table's column hash ignores case: "Hollow_wood" is
/// "Hollow_Wood"). The empty/INVALID test is on the untrimmed label (0x005BCB34); the trim (`ECString::Trim`) follows,
/// so a label of only spaces or tabs makes the exe's `substr` throw: nothing plays. A negative row reads nothing
/// (`CRules::GetStringByRowId` 0x005B6BA0, the `JL` at 0x005B6BBC). The cell is the event as the table holds it, not
/// trimmed (0x005BCC3E hands it straight to `ForScript_PlaySound` at 0x005BCC53), and an empty one plays nothing
/// (0x005BC7F0 returns at once on a length of 0).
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
pub fn play_impact_sound(data: &dyn Data, world: &World, target: u32, material: i32) -> Option<String> {
    match world.get(target)?.kind {
        ObjectType::Creature => impact_armour_column(data, world.creature(target)?)
            .and_then(|l| cell_text(data, "sound_weapon_hits", material, &l)),
        ObjectType::Placeable => play_impact_sound_placeable(data, world.model_state(target)?.appearance, material),
        _ => None,
    }
}

/// `CCPlaceable::PlayImpactSound` (0x0074C110): the material's Label in sound_item_materials (table 0x99, the read at
/// 0x0074C1B0), cut of spaces and tabs at its ends (`ECString::Trim` 0x004C3310 with 0x00ADEE0C at 0x0074C1CB; a label
/// of only those, the empty one among them, makes the trim throw, so nothing plays) and lowercased into the column's
/// hash (0x0074C1DF, 0x0074C1EE; [`Data`]'s columns ignore case); then the placeable's appearance row (+0x4F0) of
/// placeable_types (table 0x5D, the read at 0x0074C229) under that column, as the table holds it: the event played
/// (0x0074C243). Either read failing skips the play (the `JZ` at 0x0074C1B7 and 0x0074C230), and an empty event plays
/// nothing (`ForScript_PlaySound` 0x005BC7F0 returns at once on a length of 0, +0x14).
fn play_impact_sound_placeable(data: &dyn Data, appearance: i32, material: i32) -> Option<String> {
    let label = data.m2da_string(BY_FILE, "Label", material, "sound_item_materials")?;
    let column = trim(&label, &SPACE_AND_TAB)?;
    data.m2da_string(BY_FILE, column, appearance, "placeable_types")
        .filter(|event| !event.is_empty())
}

/// The column a material names in the hit tables, as `SoundManager::GetMaterialLabelHash` (0x005B6F60) makes it: the
/// material's Label in sound_item_materials (table 0x99, column 0xB49CA166), "Unknown" (the string at 0x00AFEBC8) where
/// the row has none or an empty one (the length's test at 0x005B6FBD, its only test: "INVALID" stays itself here,
/// unlike [`impact_armour_label`]'s), then cut of spaces and tabs and lowercased into the column's hash ([`Data`]'s
/// columns ignore case). A label of nothing but spaces and tabs makes the exe's trim throw: none, and nothing plays.
pub(super) fn material_column(data: &dyn Data, material: i32) -> Option<Cow<'static, str>> {
    match data.m2da_string(BY_FILE, "Label", material, "sound_item_materials") {
        Some(label) if !label.is_empty() => trim_label(label).map(Cow::Owned),
        _ => Some(Cow::Borrowed(UNKNOWN_LABEL)),
    }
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
/// [`super::set_sound_materials`] keeps (the default armour of its appearance, its chest's material or variation over it,
/// Flesh for a value the tables have no row for). An object that is no creature has none.
fn body_sound_material(data: &dyn Data, world: &World, id: u32) -> Option<i32> {
    Some(armour_material(
        data,
        world.creature(id)?,
        world.model_state(id)?.appearance,
    ))
}

/// The event of an attack's impact ([`EVENT_IMPACT`], `CCCreature::BuildAttackImpactSoundKey` 0x006A04A0) or a cast's
/// hit ([`EVENT_CAST`], `CCCreature::MakeAbilityCastSoundKey` 0x006A5B00), which `PlayAnimationEventSound` (0x006B6290)
/// looks up as a hit key ([`hit_cell`]). The outer none is no sound asked for at all, the inner none an event the
/// tables do not have.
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
/// weapon's row under the column of the target's body sound material where the target is a creature (`GetCreatureById`
/// at 0x006A5B37), of material 0 where it is anything else or nothing; the hand's attack record plays no part.
pub fn hit(
    data: &dyn Data,
    world: &World,
    attacker: u32,
    m: &Materials,
    event: u32,
    text: &str,
    left: bool,
) -> Option<Option<String>> {
    // The records are the creature's (+0xC60): an attacker of another class asks for no sound.
    let records = world.creature(attacker)?;
    let weapon = m.hand(left);
    if event == EVENT_CAST {
        if !text.contains("|PlayHit") || records.cast.target == attacker {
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
