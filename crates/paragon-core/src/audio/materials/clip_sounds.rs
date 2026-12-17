use super::impacts::material_column;
use super::{Materials, cell_text, trim_owned};
use crate::tables::sound_movement_scuffing;
use crate::world::game::Data;
use crate::{SPACE_AND_TAB, trim};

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

/// The mark in a foot down's text that asks for a scuff (`BuildFootDownSoundKey` 0x006AAAA0 finds the string at
/// 0x00B0FC1C, case-sensitive, anywhere in the text).
pub const SCUFF_MARK: &str = "|Scuff";

/// A foot down's event (clip event 14), the key `CCCreature::BuildFootDownSoundKey` (0x006AAAA0) builds: the ground's
/// scuff where the event's text holds [`SCUFF_MARK`] (the key's +0xC), else the ground's row under the creature's
/// footstep type (+0x950, the key's +8). `surface` is the row of the ground's sound byte ([`surface_of`], the key's
/// +4).
pub fn footstep(data: &dyn Data, m: &Materials, surface: i32, text: &str) -> Option<String> {
    if text.contains(SCUFF_MARK) {
        trim_owned(
            sound_movement_scuffing::scuffing_sound(data, surface)?,
            char::is_whitespace,
        )
    } else {
        cell_text(data, "sound_movement_footsteps", surface, &m.footstep)
    }
}

/// The footstep type whose steps each take a new instance (`CMP dword ptr [ESI + 0x950], 0x9378FA6A` at 0x006B6445 of
/// `CCCreature::PlayAnimationEventSound`: the column hash of `Spider`, `Crc32Wide` 0x004CA9A0 of the lowered name).
pub(super) const SPIDER_FOOTSTEP_TYPE: &str = "Spider";

/// Whether a creature's foot downs each play a new instance on the body's emitter (0x006B64E7..0x006B65CF: made,
/// resolved, given the walk/run parameter, attached to +0x870 and started with the cutscene scale), with no foot's
/// slot, no gap and no clip keeping it: its footstep type is [`SPIDER_FOOTSTEP_TYPE`], compared as the column hash it
/// is kept as (lowered by `SetSoundMaterials` 0x006A0910, so in any case). Every other creature's step takes its foot's
/// slot.
pub fn steps_take_new_instances(m: &Materials) -> bool {
    m.footstep.eq_ignore_ascii_case(SPIDER_FOOTSTEP_TYPE)
}

/// A foley's event (clip event 17, `CCCreature::BuildMovementSoundKey` 0x0069E7F0 into `LookupSoundEventPaths` case 2):
/// the armour's row (+0x930) of sound_movement_foley (table 0x97) under the column the event's text names, the text cut
/// of spaces and tabs only (`ECString::Trim` 0x004C3310 with 0x00ADEE0C) before it is lowercased into the column's hash
/// ([`Data`]'s columns ignore case). A text of nothing but spaces and tabs is the empty column, which no table has.
pub fn foley(data: &dyn Data, m: &Materials, text: &str) -> Option<String> {
    cell_text(data, "sound_movement_foley", m.armour, trim(text, &SPACE_AND_TAB))
}

/// A body fall's two events (clip event 18): the ground's row under the creature's size, and under its armour's label.
pub fn bodyfall(data: &dyn Data, m: &Materials, surface: i32) -> [Option<String>; 2] {
    [
        cell_text(data, "sound_bodyfall_creat_size", surface, &m.size),
        cell_text(data, "sound_bodyfall_foley", surface, &material_column(data, m.armour)),
    ]
}

/// A weapon's own sound (clip events 19 Swish, 9 LoadProjectile, 10 Fire, 3 to 6 Sheath and Unsheath): the hand's
/// material's row under the action's column.
pub fn weapon_action(data: &dyn Data, m: &Materials, left: bool, column: &str) -> Option<String> {
    cell_text(data, "sound_weapon_actions", m.hand(left), column)
}

/// The vegetation's rustle (`CCCreature::UpdateVegetationSound` 0x006A5510): the vegetation's row under the creature's
/// size.
pub fn vegetation(data: &dyn Data, m: &Materials, vegetation: i32) -> Option<String> {
    cell_text(data, "sound_vegetation_type", vegetation, &m.size)
}

/// A placeable's own sound (clip event 27, `CCPlaceable::OnAnimationEvent` 0x0074C360): its placeable_types row under
/// the column the event's text names (`ClosedToOpened`). An empty text plays nothing (0x0074C3DD). The text is cut of
/// spaces and tabs only (`ECString::Trim` 0x004C3310 with 0x00ADEE0C, at 0x0074C43A) before it is lowercased into the
/// column's hash (0x0074C459, 0x0074C47A; [`Data`]'s columns ignore case), and the row is the appearance's word
/// (+0x4F0, 0x0074C47F); a row without the cell plays nothing (0x0074C491). A text of nothing but spaces and tabs is
/// not empty: it passes the test and trims to the empty column.
///
/// Left: event 13 on a door (+0x638 == 1) clears +0x6B0 (0x0074C6E6) before it goes on to `CCObject::OnAnimationEvent`
/// (0x00694EE0), as every event but 27 does. No function stores a non-zero value there (the one other writer is the
/// copy constructor 0x00752110, copying the field itself), so its one reader, the door's leave branch of
/// `CPhysicsTriggerReport::OnTrigger` (0x007E97A7), always finds 0 and the clear changes nothing: no state is kept for
/// it.
pub fn placeable_sound(data: &dyn Data, appearance: i32, text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    cell_text(data, "placeable_types", appearance, trim(text, &SPACE_AND_TAB))
}
