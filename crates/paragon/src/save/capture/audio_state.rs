//! The audio's state kept for a save: the sounds playing, the audio triggers.

use bevy::prelude::*;
use daolib_sys::save::{SavedArea, SavedMusic, SavedSound, SavedTrigger};
use paragon_core::world::state::object::ObjectType;

/// An area's audio carried from its earlier struct (`before`): what the script world does not hold whole, since a sound
/// object's fields (its event, volume, cones) and the reverb and sounds regions' are the audio host's (a music region is a
/// script object, and takes its states and its kind from the earlier trigger of its id). The shown area's is then laid
/// over from the host and the area's sound objects in the script world ([`AudioNow`]).
pub(crate) fn keep_audio(saved: &mut SavedArea, before: &SavedArea) {
    saved.sound_objects.clone_from(&before.sound_objects);
    saved.sounds = saved.sound_objects.len();
    for t in &mut saved.triggers {
        if let Some(b) = before.triggers.iter().find(|b| b.id == t.id) {
            t.kind.clone_from(&b.kind);
            t.reverb.clone_from(&b.reverb);
            t.sounds.clone_from(&b.sounds);
            t.music = b.music;
        }
    }
    for b in &before.triggers {
        if (b.reverb.is_some() || !b.sounds.is_empty()) && !saved.triggers.iter().any(|t| t.id == b.id) {
            saved.triggers.push(b.clone());
        }
    }
}

/// A sound object as the save holds it (0x007C2970).
fn sound_of(s: &daolib_sys::AreaSound) -> SavedSound {
    SavedSound {
        id: s.id,
        tag: s.tag.clone(),
        event: s.event.clone(),
        position: s.at,
        orientation: s.turn,
        active: s.active,
        volume: s.volume,
        pitch: s.pitch,
        fade_in_ms: s.fade_in_ms,
        fade_out_ms: s.fade_out_ms,
        max_distance_mult: s.max_distance_mult,
        cone_inside: s.cone_inside,
        cone_outside: s.cone_outside,
        cone_volume: s.cone_volume,
        priority: s.priority,
        occludable: s.occludable,
    }
}

/// An audio trigger of the area shown, as the audio host holds it.
struct AudioTrigger {
    kind: i32,
    tag: String,
    template: String,
    at: [f32; 3],
    turn: [f32; 4],
    active: bool,
    /// Its points less its place, x, y and z (16101).
    geometry: Vec<[f32; 3]>,
    /// The id a save gave it.
    saved_id: Option<u32>,
    reverb: String,
    sounds: Vec<SavedSound>,
    music: Option<SavedMusic>,
}

/// The audio of the area shown, as the host holds it now: the sound objects with the Active flag a script left
/// (`ActivateSoundByTag`, core's `SoundObjectState::set_active`), the reverb and sounds regions' presets and sounds, the
/// music regions' states (`SetMusicVolumeStateByTag`). What the writers 0x007C2970, 0x0079A450, 0x0079A600 (its sound list
/// 0x00799B90) and 0x00799FA0 write of them.
pub(crate) struct AudioNow {
    tag: String,
    /// The area was made without a save's struct, so a trigger the save lacks is the file's own and may be added.
    unsaved: bool,
    sounds: Option<Vec<SavedSound>>,
    /// The area's sound objects as its load made them, for a struct held whole when the ambience made none (the
    /// engine's writer 0x00683C80 writes every sound object of the area).
    own_sounds: Vec<SavedSound>,
    triggers: Vec<AudioTrigger>,
}

/// The area's own sound objects as the save writes them (0x007C2970), each over its object in the script world (`objects`,
/// the area's load's, in the list's order), which is what the scripts' sound commands change: its id and its Active flag
/// (`SOUND_ACTIVE`). One with no such object is written as the list holds it.
fn own_sounds_of(
    script: Option<&paragon_core::world::World>,
    list: &[daolib_sys::AreaSound],
    objects: &[u32],
) -> Vec<SavedSound> {
    list.iter()
        .enumerate()
        .map(|(i, s)| {
            let mut saved = sound_of(s);
            let object = objects
                .get(i)
                .and_then(|&id| script?.get(id))
                .filter(|o| o.kind == ObjectType::Sound);
            if let Some(o) = object {
                saved.id = o.id;
                saved.active = o.sound_active();
            }
            saved
        })
        .collect()
}

impl AudioNow {
    /// An area's audio, with what the ambience and the music host hold of it (`music`, the music regions' states) and its
    /// own sound objects as the script world holds them (`objects`, `KeptArea::sounds`).
    fn of_area(
        world: &bevy::ecs::world::World,
        shown: &crate::world::area::Area,
        music: &[(usize, paragon_core::audio::music_volume_trigger::MusicVolumeTrigger)],
        objects: &[u32],
    ) -> Self {
        let ambience = world.get_resource::<crate::audio::ambience::Ambience>();
        let script = world.get_resource::<crate::scripting::ScriptWorld>().map(|s| &s.0);
        let made = ambience.and_then(|a| a.saved(&shown.tag));
        let triggers = shown
            .triggers
            .iter()
            .enumerate()
            .filter(|(_, t)| matches!(t.kind, 3..=5))
            .map(|(i, t)| {
                let at = t.placed.at;
                let sounds = match &made {
                    Some((_, regions)) => regions
                        .iter()
                        .find(|(r, _)| *r == i)
                        .map(|(_, l)| l.iter().map(sound_of).collect())
                        .unwrap_or_default(),
                    None => t.sounds.iter().map(sound_of).collect(),
                };
                let music = (t.kind == 5).then(|| {
                    music.iter().find(|(r, _)| *r == i).map_or_else(
                        || {
                            t.saved_music.unwrap_or_else(|| {
                                let m = paragon_core::audio::music_volume_trigger::MusicVolumeTrigger::from_file(
                                    t.music.enter_state,
                                    t.music.exit_state,
                                    t.music.enter_delay_ms,
                                    t.music.exit_delay_ms,
                                );
                                SavedMusic {
                                    enter_state: m.enter_state,
                                    exit_state: m.exit_state,
                                    enter_delay_s: m.enter_delay_s,
                                    exit_delay_s: m.exit_delay_s,
                                }
                            })
                        },
                        |(_, m)| SavedMusic {
                            enter_state: m.enter_state,
                            exit_state: m.exit_state,
                            enter_delay_s: m.enter_delay_s,
                            exit_delay_s: m.exit_delay_s,
                        },
                    )
                });
                AudioTrigger {
                    kind: t.kind,
                    tag: t.placed.tag.clone(),
                    template: t.placed.template.clone(),
                    at: at.to_array(),
                    turn: t.placed.turn.to_array(),
                    active: t.placed.active,
                    geometry: t.geometry.clone(),
                    saved_id: t.placed.saved.as_ref().map(|s| s.id()),
                    reverb: t.reverb.clone(),
                    sounds,
                    music,
                }
            })
            .collect();
        Self {
            tag: shown.tag.clone(),
            unsaved: shown.saved_id.is_none(),
            sounds: made.map(|(own, _)| own_sounds_of(script, &own, objects)),
            own_sounds: own_sounds_of(script, &shown.sounds, objects),
            triggers,
        }
    }

    /// The audio of the area shown, if one is: what the area's writer (`CCArea::WriteToSave` 0x00683C80) asks of each sound
    /// object and audio region through its slot 21.
    pub(crate) fn of(world: &bevy::ecs::world::World) -> Option<Self> {
        let shown = world.get_resource::<crate::world::level::AreaToShow>()?.0.as_ref()?;
        let music = world
            .get_resource::<crate::audio::music::Music>()
            .map(|m| m.saved_regions())
            .unwrap_or_default();
        // Its own sound objects, the ones its load made (the area object shown, while it is this area).
        let objects = world
            .get_resource::<crate::world::level::ShownArea>()
            .and_then(|s| s.0)
            .and_then(|id| world.get_resource::<crate::world::area::KeptAreas>()?.0.get(&id))
            .filter(|k| k.area.tag.eq_ignore_ascii_case(&shown.tag))
            .map(|k| k.sounds.clone())
            .unwrap_or_default();
        Some(Self::of_area(world, shown, &music, &objects))
    }

    /// The audio of an area of the list in memory that is not shown: its load's, as the audio host holds only the area
    /// shown's (every area of the list is built whole at the list's load, its sound objects too), with its own sound
    /// objects as the script world holds them.
    pub(crate) fn of_kept(world: &bevy::ecs::world::World, kept: &crate::world::area::KeptArea) -> Self {
        Self::of_area(world, &kept.area, &[], &kept.sounds)
    }

    /// Lays it over the area's saved struct, if it is the area shown.
    pub(crate) fn apply(&self, saved: &mut SavedArea) {
        if !saved.tag.eq_ignore_ascii_case(&self.tag) {
            return;
        }
        if let Some(sounds) = self.sounds.as_ref().or(saved.whole.then_some(&self.own_sounds)) {
            saved.sounds = sounds.len();
            saved.sound_objects.clone_from(sounds);
        }
        for t in &self.triggers {
            // The same trigger as the load pairs them (`overlay_area`): the tag or template, within a metre.
            let found = saved
                .triggers
                .iter()
                .enumerate()
                .filter(|(_, s)| s.tag.eq_ignore_ascii_case(&t.tag) || s.template.eq_ignore_ascii_case(&t.template))
                .map(|(i, s)| (i, Vec3::from_array(s.position).distance(Vec3::from_array(t.at))))
                .filter(|(_, d)| *d < 1.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
            let at = match found {
                Some(i) => i,
                // A region the audio host makes alone is added when the save knows its id, or has no struct of the area
                // (a new game): else the file's own record of it stays as it is.
                None if t.kind != 5 && (t.saved_id.is_some() || self.unsaved) => {
                    saved.triggers.push(SavedTrigger {
                        id: t.saved_id.unwrap_or(0),
                        template: t.template.clone(),
                        tag: t.tag.clone(),
                        position: t.at,
                        orientation: t.turn,
                        active: t.active,
                        geometry: t.geometry.clone(),
                        ..SavedTrigger::default()
                    });
                    saved.triggers.len() - 1
                }
                None => continue,
            };
            let s = &mut saved.triggers[at];
            s.kind = match t.kind {
                3 => "TRAR",
                4 => "TRAV",
                _ => "TRAM",
            }
            .into();
            if t.kind != 5 {
                s.reverb = Some(t.reverb.clone());
            }
            if t.kind == 4 {
                s.sounds.clone_from(&t.sounds);
            }
            s.music = t.music;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::save::capture::tests_support::audio_area;
    use crate::save::savegame;

    use super::*;

    /// The audio host's state reaches a saved area and comes back on the area made from the save: a region's preset, its
    /// sounds and a music region's states (the loads 0x0079A9D0, 0x0079AB40, 0x0079AAA0), and an area's sound objects
    /// replace the file's when the save holds them (0x007C2BE0). A save of Paragon's from before them reads as it did.
    #[test]
    fn the_audio_regions_come_back_from_a_saved_area() {
        let mut host = bevy::ecs::world::World::new();
        host.insert_resource(crate::world::level::AreaToShow(Some(audio_area())));
        let now = AudioNow::of(&host).expect("an area is shown");
        // The script world holds the music region as a trigger, with an id.
        let mut saved = SavedArea {
            tag: "tst100ar_audio".into(),
            id: 9,
            triggers: vec![SavedTrigger {
                id: 0x7F00_0002,
                kind: "TRGR".into(),
                tag: "music_region".into(),
                position: [30.0, 10.0, 0.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        // The sound objects the host made, one of them switched off by a script.
        saved.sound_objects = vec![daolib_sys::save::SavedSound {
            tag: "amb_a".into(),
            active: false,
            ..Default::default()
        }];
        now.apply(&mut saved);
        let kinds: Vec<&str> = saved.triggers.iter().map(|t| t.kind.as_str()).collect();
        assert_eq!(kinds, ["TRAM", "TRAV"]);
        let json = serde_json::to_vec(&saved).expect("json");
        let saved: SavedArea = serde_json::from_slice(&json).expect("reads");
        let mut again = audio_area();
        again.triggers.iter_mut().for_each(|t| t.reverb.clear());
        savegame::area_overlay::overlay_area(&mut again, &saved, 1);
        assert_eq!(again.triggers[0].reverb, "cave");
        assert_eq!(again.triggers[0].sounds.len(), 1);
        let music = again.triggers[1].saved_music.expect("the music region's states");
        assert_eq!((music.enter_state, music.exit_state, music.enter_delay_s), (3, 1, 0.5));
        assert!(!again.sounds[0].active, "the object a script switched off stays off");
    }

    /// The area's own sound object is written as its object in the script world stands: the writer 0x007C2970 writes the
    /// object's Active as a script's `ActivateSoundByTag` left it (`CCArea::ActivateSoundByTag` 0x0067C230 over the area's
    /// list) and its id, the one it was read with (`CCArea::ReadSoundList` 0x0067DA40), for the area shown and for one the
    /// list keeps in memory alike; the fields the save also holds are the audio host's.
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
        script
            .get_mut(sound)
            .unwrap()
            .state
            .insert(paragon_core::gui::sound::SOUND_ACTIVE, 0);
        let mut host = bevy::ecs::world::World::new();
        host.insert_resource(crate::scripting::ScriptWorld(script));
        host.insert_resource(crate::world::level::AreaToShow(Some(audio_area())));
        host.insert_resource(crate::world::level::ShownArea(Some(area)));
        let kept = crate::world::area::KeptArea {
            area: audio_area(),
            outlines: Vec::new(),
            sounds: vec![sound],
            rooms_viewed: Vec::new(),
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
        let of_kept = written(AudioNow::of_kept(&host, &kept));
        host.insert_resource(crate::world::area::KeptAreas([(area, kept)].into_iter().collect()));
        let shown = written(AudioNow::of(&host).expect("an area is shown"));
        for sounds in [shown, of_kept] {
            assert_eq!(sounds.len(), 1);
            assert_eq!((sounds[0].id, sounds[0].active), (READ_ID, false));
            assert_eq!(sounds[0].tag, "amb_a");
        }
    }

    /// The sounds region (TRAV) of `audio_area` with `sounds`, saved as the area's writer lays the audio host over it.
    fn saved_sounds_region(sounds: Vec<daolib_sys::AreaSound>) -> SavedTrigger {
        let mut area = audio_area();
        area.triggers[0].sounds = sounds;
        let mut host = bevy::ecs::world::World::new();
        host.insert_resource(crate::world::level::AreaToShow(Some(area)));
        let now = AudioNow::of(&host).expect("an area is shown");
        let mut saved = SavedArea {
            tag: "tst100ar_audio".into(),
            ..Default::default()
        };
        now.apply(&mut saved);
        saved
            .triggers
            .into_iter()
            .find(|t| t.kind == "TRAV")
            .expect("the sounds region is saved")
    }

    /// `CCTriggerAudioVolume::WriteSoundListToSave` (0x00799B90) resizes the 16111 list to the region's sound count (+0x53C,
    /// 0x00799BB0) and fills entry i with the region's i-th sound object (+0x538, 0x00799BEE; the entry by the same index,
    /// 0x00799BD0): one entry for each sound, in the region's order.
    #[test]
    fn a_sounds_regions_list_holds_each_of_its_sounds_in_its_order() {
        let sound = |tag: &str| daolib_sys::AreaSound {
            tag: tag.into(),
            active: true,
            ..Default::default()
        };
        let region = saved_sounds_region(vec![sound("first"), sound("second"), sound("third")]);
        let tags: Vec<&str> = region.sounds.iter().map(|s| s.tag.as_str()).collect();
        assert_eq!(tags, ["first", "second", "third"]);
    }

    /// Each entry is the sound object as its own writer writes it (slot +0x54 on the object `GetSoundObjectById` returns,
    /// 0x00799C15, `CCSoundObject`'s 0x007C2970): every field it holds, its Active flag as it was left among them.
    #[test]
    fn each_entry_is_its_sound_object_written_whole() {
        let s = daolib_sys::AreaSound {
            id: 7,
            event: "amb/cave/drip".into(),
            tag: "drip".into(),
            at: [1.0, 2.0, 3.0],
            turn: [0.0, 0.0, 0.5, 0.5],
            active: false,
            volume: -6.0,
            pitch: 0.25,
            fade_in_ms: 100,
            fade_out_ms: 200,
            max_distance_mult: 1.5,
            cone_inside: 30.0,
            cone_outside: 90.0,
            cone_volume: -3.0,
            present: 0xF,
            priority: 4,
            occludable: true,
        };
        let region = saved_sounds_region(vec![s]);
        assert_eq!(
            region.sounds,
            [daolib_sys::save::SavedSound {
                id: 7,
                tag: "drip".into(),
                event: "amb/cave/drip".into(),
                position: [1.0, 2.0, 3.0],
                orientation: [0.0, 0.0, 0.5, 0.5],
                active: false,
                volume: -6.0,
                pitch: 0.25,
                fade_in_ms: 100,
                fade_out_ms: 200,
                max_distance_mult: 1.5,
                cone_inside: 30.0,
                cone_outside: 90.0,
                cone_volume: -3.0,
                priority: 4,
                occludable: true,
            }]
        );
    }

    /// `audio_area` with its sounds region made a reverb region (kind 3, `CCTriggerAudioReverb`) of preset `reverb`, and the
    /// area's structs as the audio host lays itself over `saved`.
    fn saved_reverb_region(reverb: &str, saved: Vec<SavedTrigger>) -> Vec<SavedTrigger> {
        let mut area = audio_area();
        let t = &mut area.triggers[0];
        t.kind = 3;
        t.class = 3;
        t.sounds.clear();
        t.reverb = reverb.into();
        t.placed.active = false;
        t.geometry = vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]];
        let mut host = bevy::ecs::world::World::new();
        host.insert_resource(crate::world::level::AreaToShow(Some(area)));
        let now = AudioNow::of(&host).expect("an area is shown");
        let mut area = SavedArea {
            tag: "tst100ar_audio".into(),
            triggers: saved,
            ..Default::default()
        };
        now.apply(&mut area);
        area.triggers
    }

    /// `CCTriggerAudioReverb::SaveToStruct` (0x0079A450) writes the plain trigger's struct first (`CCTrigger::SaveToStruct`
    /// 0x00799E10, 0x0079A459) and then the preset (16108, 0x0079A46C): a reverb region the audio host alone holds is saved
    /// with a trigger's fields, its tag, place, orientation, Active flag and points, and its preset.
    #[test]
    fn a_reverb_region_saves_a_triggers_fields_and_its_preset() {
        let triggers = saved_reverb_region("cave", Vec::new());
        let t = triggers
            .iter()
            .find(|t| t.tag == "sounds_region")
            .expect("the reverb region is saved");
        assert_eq!(t.kind, "TRAR");
        assert_eq!(t.position, [10.0, 10.0, 0.0]);
        assert_eq!(t.orientation, [0.0, 0.0, 0.0, 1.0]);
        assert!(!t.active);
        assert_eq!(t.geometry, [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]]);
        assert_eq!(t.reverb.as_deref(), Some("cave"));
    }

    /// The base writer's fields of a trigger the script world saved stay as they are, and the preset written after them
    /// (0x0079A465, the region's +0x510 as it is now) replaces the one an earlier save held.
    #[test]
    fn a_reverb_regions_current_preset_is_written_over_its_trigger_struct() {
        let before = SavedTrigger {
            id: 0x7F00_0001,
            kind: "TRGR".into(),
            tag: "sounds_region".into(),
            position: [10.0, 10.0, 0.0],
            event_script: "trg_region".into(),
            active: true,
            reverb: Some("cave".into()),
            ..Default::default()
        };
        let triggers = saved_reverb_region("hall", vec![before]);
        assert_eq!(triggers.len(), 1, "the region is the trigger already saved");
        let t = &triggers[0];
        assert_eq!(
            (t.id, t.event_script.as_str(), t.active),
            (0x7F00_0001, "trg_region", true)
        );
        assert_eq!(t.kind, "TRAR");
        assert_eq!(t.reverb.as_deref(), Some("hall"));
    }

    /// A sounds region's writer (`CCTriggerAudioVolume::SaveToStruct` 0x0079A600) calls the reverb region's first, so its
    /// struct carries the preset (16108) as well as its sound list (16111).
    #[test]
    fn a_sounds_region_carries_its_reverb_preset() {
        let region = saved_sounds_region(vec![daolib_sys::AreaSound {
            tag: "in_region".into(),
            ..Default::default()
        }]);
        assert_eq!(region.reverb.as_deref(), Some("cave"));
        assert_eq!(region.sounds.len(), 1);
    }

    /// `CCTriggerAudioVolume::SaveToStruct` (0x0079A600) writes the reverb region's struct first (0x0079A450 at 0x0079A609):
    /// a sounds region the audio host alone holds is saved with a trigger's fields, its tag, place, orientation and Active
    /// flag, and its preset (16108).
    #[test]
    fn a_sounds_region_saves_a_triggers_fields_and_its_preset() {
        let region = saved_sounds_region(Vec::new());
        assert_eq!(region.kind, "TRAV");
        assert_eq!(region.tag, "sounds_region");
        assert_eq!(region.position, [10.0, 10.0, 0.0]);
        assert_eq!(region.orientation, [0.0, 0.0, 0.0, 1.0]);
        assert!(region.active);
        assert_eq!(region.reverb.as_deref(), Some("cave"));
    }

    /// The preset and then the sound list (0x00799B90 at 0x0079A611) are written into the one struct (blockRef, EDI, passed
    /// to both): a sounds region the script world saved keeps its trigger fields, and the same struct gains the preset and
    /// the sounds, with no second struct made for it.
    #[test]
    fn a_sounds_regions_trigger_fields_preset_and_sounds_share_one_struct() {
        let mut area = audio_area();
        area.triggers.truncate(1);
        area.triggers[0].sounds = vec![
            daolib_sys::AreaSound {
                tag: "first".into(),
                ..Default::default()
            },
            daolib_sys::AreaSound {
                tag: "second".into(),
                ..Default::default()
            },
        ];
        let mut host = bevy::ecs::world::World::new();
        host.insert_resource(crate::world::level::AreaToShow(Some(area)));
        let now = AudioNow::of(&host).expect("an area is shown");
        let mut saved = SavedArea {
            tag: "tst100ar_audio".into(),
            triggers: vec![SavedTrigger {
                id: 0x7F00_0001,
                kind: "TRGR".into(),
                tag: "sounds_region".into(),
                position: [10.0, 10.0, 0.0],
                event_script: "trg_region".into(),
                active: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        now.apply(&mut saved);
        assert_eq!(saved.triggers.len(), 1, "one struct for the region");
        let t = &saved.triggers[0];
        assert_eq!((t.id, t.event_script.as_str()), (0x7F00_0001, "trg_region"));
        assert_eq!(t.kind, "TRAV");
        assert_eq!(t.reverb.as_deref(), Some("cave"));
        let tags: Vec<&str> = t.sounds.iter().map(|s| s.tag.as_str()).collect();
        assert_eq!(tags, ["first", "second"]);
    }

    /// A region with no sound objects resizes the list to 0 and writes nothing into it (0x00799BC9 skips the loop).
    #[test]
    fn a_sounds_region_without_sounds_saves_an_empty_list() {
        let region = saved_sounds_region(Vec::new());
        assert!(region.sounds.is_empty());
    }
}
