//! The audio's state kept for a save: the sounds playing, the audio triggers.

use bevy::prelude::*;
use paragon_data::save::capture::audio_state::AudioNow;
pub(crate) use paragon_data::save::capture::audio_state::keep_audio;

fn of_area(
    world: &World,
    shown: &crate::world::area::Area,
    music: &[(usize, paragon_core::audio::music_volume_trigger::MusicVolumeTrigger)],
    objects: &[u32],
) -> AudioNow {
    let ambience = world
        .get_resource::<crate::audio::ambience::Ambience>()
        .and_then(|a| a.saved(&shown.tag));
    let table = world.get_resource::<paragon_core::world::state::object_table::Objects>();
    let active = |id| {
        let entity = table?.entity(id)?;
        world
            .get::<paragon_core::world::objects::sound::Sound>(entity)
            .map(|sound| sound.active)
    };
    AudioNow::of_area(shown, ambience, active, music, objects)
}

/// The audio of the area shown, if one is: what the area's writer (`CCArea::WriteToSave` 0x00683C80) asks of each
/// sound object and audio region through its slot 21.
pub(crate) fn of(world: &bevy::ecs::world::World) -> Option<AudioNow> {
    let shown = world.get_resource::<crate::world::level::AreaToShow>()?.0.as_ref()?;
    let music = world
        .get_resource::<crate::audio::music::Music>()
        .map_or_default(crate::audio::music::Music::saved_regions);
    // Its own sound objects, the ones its load made (the area object shown, while it is this area).
    let objects = world
        .get_resource::<crate::world::level::ShownArea>()
        .and_then(|s| s.0)
        .and_then(|id| world.get_resource::<crate::world::area::KeptAreas>()?.0.get(&id))
        .filter(|k| k.area.tag.eq_ignore_ascii_case(&shown.tag))
        .map_or_default(|k| k.sounds.clone());
    Some(of_area(world, shown, &music, &objects))
}

/// The audio of an area of the list in memory that is not shown: its load's, as the audio host holds only the area
/// shown's (every area of the list is built whole at the list's load, its sound objects too), with its own sound
/// objects as the script world holds them.
pub(crate) fn of_kept(world: &bevy::ecs::world::World, kept: &crate::world::area::KeptArea) -> AudioNow {
    of_area(world, &kept.area, &[], &kept.sounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::world::state::object::ObjectType;
    use paragon_formats::save::SavedArea;

    /// The area's own sound object is written as its object in the script world stands: the writer 0x007C2970 writes
    /// the object's Active as a script's `ActivateSoundByTag` left it (`CCArea::ActivateSoundByTag` 0x0067C230 over the
    /// area's list) and its id, the one it was read with (`CCArea::ReadSoundList` 0x0067DA40), for the area shown and
    /// for one the list keeps in memory alike; the fields the save also holds are the audio host's.
    #[test]
    fn an_areas_sound_object_is_saved_as_its_object_in_the_script_world_stands() {
        const READ_ID: u32 = 0x7F00_0020;
        let mut script = paragon_core::world::World::default();
        let module = script.module();
        let area = script.add(
            ObjectType::Area,
            "tst100ar_audio",
            "tst100ar_audio",
            module,
            paragon_core::math::Vec3::ZERO,
        );
        let sound = paragon_core::world::area::add_sound(
            &mut script,
            area,
            paragon_core::world::area::SoundObject {
                id: Some(READ_ID),
                tag: "amb_a",
                at: paragon_core::math::Vec3::ZERO,
                turn: paragon_core::math::Quat::IDENTITY,
                active: true,
            },
        );
        // ActivateSoundByTag("amb_a", FALSE), as core keeps it on the object.
        script.sound_mut(sound).unwrap().active = false;
        let area_file = crate::world::area::Area {
            tag: "tst100ar_audio".into(),
            sounds: vec![paragon_assets::AreaSound {
                tag: "amb_a".into(),
                active: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut host = bevy::ecs::world::World::new();
        script.move_into(&mut host);
        host.insert_resource(crate::world::level::AreaToShow(Some(area_file.clone())));
        host.insert_resource(crate::world::level::ShownArea(Some(area)));
        let kept = crate::world::area::KeptArea {
            area: area_file,
            outlines: Vec::new(),
            sounds: vec![sound],
        };
        let written = |now: AudioNow| {
            let mut saved = SavedArea {
                tag: "tst100ar_audio".into(),
                whole: true,
                ..Default::default()
            };
            now.apply(&mut saved);
            saved.sound_objects
        };
        let of_kept = written(of_kept(&host, &kept));
        host.insert_resource(crate::world::area::KeptAreas([(area, kept)].into_iter().collect()));
        let shown = written(of(&host).expect("an area is shown"));
        for sounds in [shown, of_kept] {
            assert_eq!(sounds.len(), 1);
            assert_eq!((sounds[0].id, sounds[0].active), (READ_ID, false));
            assert_eq!(sounds[0].tag, "amb_a");
        }
    }
}
