//! A creature's portrait record (`PortraitProperties`, the `CCCreature` member at +0x598): the seven floats its
//! portrait is framed by, which the player character's save struct carries (`SavegamePlayerPortrait*`, 0x3FCC to
//! 0x3FD2, the CRP1 template's alone: `SaveSchema::AddCRP1Fields` 0x006B80B0 adds all seven).
//!
//! The exe keeps the hero's record in two places it copies between: the creature's own and the fields of the save
//! game's player struct, written by character creation (`SavePortraitSettingsToPlayerChar` 0x007FECF0), copied onto the
//! creature at each portrait update (`CCCreature::ApplySavedPortraitSettings` 0x006ADA50) and written back from it at
//! each save (`CCCreature::SaveToStruct` 0x006B2470). Here the creature's is the one record: what a load, an import or
//! character creation gives it is what the next save writes, with no save file held in between.

use crate::game_modes::chargen::gui_paperdoll::PortraitRecord;
use crate::world::World;
use bevy_ecs::component::Component;
use paragon_formats::save::SavedPortrait;

/// The camera's distance as `PortraitProperties`' constructor (0x006A9F10) leaves it: the float at 0x00B0F27C.
const CONSTRUCTED_DISTANCE: f32 = 0.6;

/// The backdrop as `PortraitProperties`' constructor (0x006A9F10) leaves it (`portraitTint(0.0f)`).
const CONSTRUCTED_BACKGROUND: f32 = 0.0;

/// The six floats of a creature's portrait record beside its backdrop. The backdrop (+0x6C, `PortraitTint`) is the
/// creature's own [`portrait_background`](crate::game::combat::CreatureData::portrait_background), which
/// `SetPortraitBackground` (0x007FF450) writes; [`World::portrait_record`] gives the seven as one record.
///
/// A creature holds this once something has written its record (a save's load, [`World::set_portrait_record`]); one
/// without it has the record as its constructor made it ([`PortraitSettings::CONSTRUCTED`]).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct PortraitSettings {
    /// Look up or down: the record's +0x58 (SavegamePlayerPortraitPitch, 0x3FCC).
    pub pitch: f32,
    /// Turn left or right: +0x5C (SavegamePlayerPortraitYaw, 0x3FCD).
    pub yaw: f32,
    /// The camera's distance: +0x60 (SavegamePlayerPortraitDistance, 0x3FD0).
    pub distance: f32,
    /// Move left or right: +0x64 (SavegamePlayerPortraitPositionH, 0x3FD1).
    pub move_h: f32,
    /// Move up or down: +0x68 (SavegamePlayerPortraitPositionV, 0x3FD2).
    pub move_v: f32,
    /// The expression's time: +0x7C (SavegamePlayerPortraitExpression, 0x3FCF).
    pub expression: f32,
}

impl PortraitSettings {
    /// The six as `PortraitProperties`' constructor (0x006A9F10) makes them: the distance 0.6, the rest 0.
    pub const CONSTRUCTED: Self = Self {
        pitch: 0.0,
        yaw: 0.0,
        distance: CONSTRUCTED_DISTANCE,
        move_h: 0.0,
        move_v: 0.0,
        expression: 0.0,
    };
}

impl Default for PortraitSettings {
    fn default() -> Self {
        Self::CONSTRUCTED
    }
}

impl World {
    /// The portrait settings something has written the creature of id `id`: none for one whose record is still its
    /// constructor's, and for no creature.
    pub fn portrait_settings(&self, id: u32) -> Option<&PortraitSettings> {
        self.part(id)
    }

    /// The portrait record of the creature of id `id`, all seven floats: its [`PortraitSettings`] and its backdrop,
    /// each as its constructor made it where nothing has written it. None for no creature.
    pub fn portrait_record(&self, id: u32) -> Option<PortraitRecord> {
        let creature = self.creature(id)?;
        let settings = self.portrait_settings(id).copied().unwrap_or_default();
        Some(PortraitRecord {
            pitch: settings.pitch,
            yaw: settings.yaw,
            distance: settings.distance,
            move_h: settings.move_h,
            move_v: settings.move_v,
            background: creature.portrait_background.unwrap_or(CONSTRUCTED_BACKGROUND),
            expression: settings.expression,
        })
    }

    /// The creature of id `id` given `record` as its portrait record, all seven floats: what character creation's
    /// paper creature hands the hero (the seven `SavePortraitSettingsToPlayerChar` 0x007FECF0 writes the player's
    /// struct, which `CCCreature::ApplySavedPortraitSettings` 0x006ADA50 then copies onto the hero), and a seeded
    /// character's list. False, with nothing written, for no creature.
    pub fn set_portrait_record(&mut self, id: u32, record: PortraitRecord) -> bool {
        let Some(creature) = self.creature_mut(id) else {
            return false;
        };
        creature.portrait_background = Some(record.background);
        self.insert_part(
            id,
            PortraitSettings {
                pitch: record.pitch,
                yaw: record.yaw,
                distance: record.distance,
                move_h: record.move_h,
                move_v: record.move_v,
                expression: record.expression,
            },
        );
        true
    }
}

/// Part of `CCCreature::LoadFromStruct` (0x006BE980): the portrait record's read (0x006BF0C6 to 0x006BF271). Each of
/// the seven is stored in the creature's record (+0x598) where the save's struct has its field (`HasField` before
/// each: pitch 0x3FCC, yaw 0x3FCD, distance 0x3FD0, the two moves 0x3FD1 and 0x3FD2, the backdrop 0x3FCE, the
/// expression 0x3FCF); a field the struct lacks leaves the record's value, the constructor's for a creature just made.
/// A field the struct has unset is `saved`'s none as well and is left alike: `CCCreature::ApplySavedPortraitSettings`
/// (0x006ADA50), which copies the same struct onto the hero at each portrait update, passes over an unset field
/// (`IsFieldUnset` before each), and no save the game writes holds one (`SaveToStruct` 0x006B2470 sets all seven).
///
/// A record with none of the seven writes nothing: the creature keeps no [`PortraitSettings`]. Not a creature: nothing.
pub fn load_portrait_properties(world: &mut World, id: u32, saved: &SavedPortrait) {
    if *saved == SavedPortrait::default() || world.creature(id).is_none() {
        return;
    }
    let mut settings = world.portrait_settings(id).copied().unwrap_or_default();
    let fields = [
        (&mut settings.pitch, saved.pitch),
        (&mut settings.yaw, saved.yaw),
        (&mut settings.distance, saved.distance),
        (&mut settings.move_h, saved.position_h),
        (&mut settings.move_v, saved.position_v),
        (&mut settings.expression, saved.expression),
    ];
    for (field, value) in fields {
        if let Some(value) = value {
            *field = value;
        }
    }
    world.insert_part(id, settings);
    if let Some(tint) = saved.tint
        && let Some(creature) = world.creature_mut(id)
    {
        creature.portrait_background = Some(tint);
    }
}

/// The seven portrait fields as `CCCreature::SaveToStruct` (0x006B2470) writes them from the creature's record
/// (0x006B2AE1 to 0x006B2C11): every one set, whatever the record holds (a `SetFloat` under each `HasField`), so a
/// creature nothing has written a record saves its constructor's (`paragon_formats::save::SavedPortrait::CONSTRUCTED`).
/// None for no creature.
pub fn saved_portrait(world: &World, id: u32) -> Option<SavedPortrait> {
    let record = world.portrait_record(id)?;
    Some(SavedPortrait {
        pitch: Some(record.pitch),
        yaw: Some(record.yaw),
        tint: Some(record.background),
        expression: Some(record.expression),
        distance: Some(record.distance),
        position_h: Some(record.move_h),
        position_v: Some(record.move_v),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// Fixture: a record whose seven floats all differ, and differ from the constructor's.
    const CHOSEN: PortraitRecord = PortraitRecord {
        pitch: 0.15,
        yaw: -0.25,
        distance: 0.62,
        move_h: -0.1,
        move_v: 0.2,
        background: 4.0,
        expression: 0.75,
    };

    fn creature(world: &mut World) -> u32 {
        world.add(ObjectType::Creature, "c", "c", u32::MAX, Vec3::ZERO)
    }

    /// A creature nothing has written a portrait record shall save the record its constructor made: the distance 0.6
    /// and the rest 0, every field set. [`PortraitProperties::PortraitProperties` 0x006A9F10; `SaveToStruct`
    /// 0x006B2470 writes each of the seven under `HasField` alone, 0x006B2AE1 to 0x006B2C11]
    #[test]
    fn a_creature_never_written_a_record_saves_the_constructed_one() {
        let mut world = World::default();
        let c = creature(&mut world);
        assert_eq!(world.portrait_settings(c), None);
        assert_eq!(saved_portrait(&world, c), Some(SavedPortrait::CONSTRUCTED));
    }

    /// When character creation hands a creature its paper creature's record, the creature shall hold all seven floats
    /// and its next save shall write them, with no save file held. [`SavePortraitSettingsToPlayerChar` 0x007FECF0
    /// writes all seven, the CRP1 template having each (`AddCRP1Fields` 0x006B80B0); `ApplySavedPortraitSettings`
    /// 0x006ADA50 copies them onto the hero; `SaveToStruct` 0x006B2470 writes them back]
    #[test]
    fn a_record_given_at_creation_is_held_and_saved() {
        let mut world = World::default();
        let hero = world.hero();
        assert!(world.set_portrait_record(hero, CHOSEN));
        assert_eq!(world.portrait_record(hero), Some(CHOSEN));
        assert_eq!(
            world.creature(hero).unwrap().portrait_background,
            Some(CHOSEN.background)
        );
        assert_eq!(
            saved_portrait(&world, hero),
            Some(SavedPortrait {
                pitch: Some(CHOSEN.pitch),
                yaw: Some(CHOSEN.yaw),
                tint: Some(CHOSEN.background),
                expression: Some(CHOSEN.expression),
                distance: Some(CHOSEN.distance),
                position_h: Some(CHOSEN.move_h),
                position_v: Some(CHOSEN.move_v),
            })
        );
    }

    /// The Background slider's write of the hero's backdrop shall be the backdrop the record saves, the other six
    /// untouched. [`GUIPaperdoll::SetPortraitBackground` 0x007FF450 writes the hero's `PortraitTint` (+0x6C), which
    /// `SaveToStruct` writes as 0x3FCE at 0x006B2BB8]
    #[test]
    fn the_background_sliders_backdrop_is_the_one_saved() {
        let mut world = World::default();
        let hero = world.hero();
        assert!(crate::game_modes::chargen::gui_paperdoll::set_portrait_background(
            &mut world, 3.0
        ));
        let saved = saved_portrait(&world, hero).unwrap();
        assert_eq!(
            saved,
            SavedPortrait {
                tint: Some(3.0),
                ..SavedPortrait::CONSTRUCTED
            }
        );
    }

    /// When a save's struct has all seven fields, the load shall store each in the creature's record, and a save
    /// straight after shall write the same seven. [`LoadFromStruct` 0x006BE980, 0x006BF0C6 to 0x006BF271;
    /// `SaveToStruct` 0x006B2470]
    #[test]
    fn a_loaded_record_is_written_back_as_read() {
        let saved = SavedPortrait {
            pitch: Some(0.15),
            yaw: Some(-0.25),
            tint: Some(4.0),
            expression: Some(0.75),
            distance: Some(0.62),
            position_h: Some(-0.1),
            position_v: Some(0.2),
        };
        let mut world = World::default();
        let c = creature(&mut world);
        load_portrait_properties(&mut world, c, &saved);
        assert_eq!(world.portrait_record(c), Some(CHOSEN));
        assert_eq!(saved_portrait(&world, c), Some(saved));
    }

    /// A field the save's struct lacks shall leave the record's value: the constructor's on a creature just made, the
    /// one it had on a creature already written. [each read of `LoadFromStruct` 0x006BE980 is under its own
    /// `HasField`]
    #[test]
    fn a_field_the_save_lacks_leaves_the_records_value() {
        let partial = SavedPortrait {
            yaw: Some(0.5),
            position_v: Some(-0.3),
            ..Default::default()
        };
        let mut world = World::default();
        let fresh = creature(&mut world);
        load_portrait_properties(&mut world, fresh, &partial);
        assert_eq!(
            world.portrait_settings(fresh),
            Some(&PortraitSettings {
                yaw: 0.5,
                move_v: -0.3,
                ..PortraitSettings::CONSTRUCTED
            })
        );
        assert_eq!(world.creature(fresh).unwrap().portrait_background, None);

        let written = creature(&mut world);
        world.set_portrait_record(written, CHOSEN);
        load_portrait_properties(&mut world, written, &partial);
        assert_eq!(
            world.portrait_record(written),
            Some(PortraitRecord {
                yaw: 0.5,
                move_v: -0.3,
                ..CHOSEN
            })
        );
    }

    /// A save's struct with none of the seven fields shall write the creature no record. [no `HasField` of
    /// 0x006BF0C6 to 0x006BF271 passes]
    #[test]
    fn a_save_with_no_portrait_field_writes_no_record() {
        let mut world = World::default();
        let c = creature(&mut world);
        load_portrait_properties(&mut world, c, &SavedPortrait::default());
        assert_eq!(world.portrait_settings(c), None);
        assert_eq!(world.creature(c).unwrap().portrait_background, None);
    }

    /// An id that names no creature has no record to read, write or save.
    #[test]
    fn no_creature_has_no_record() {
        let mut world = World::default();
        let module = world.module();
        assert_eq!(world.portrait_record(module), None);
        assert!(!world.set_portrait_record(module, CHOSEN));
        load_portrait_properties(&mut world, module, &SavedPortrait::CONSTRUCTED);
        assert_eq!(world.portrait_settings(module), None);
        assert_eq!(saved_portrait(&world, module), None);
    }
}
