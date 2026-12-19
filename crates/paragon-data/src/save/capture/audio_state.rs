use glam::Vec3;
use paragon_formats::save::{SavedArea, SavedSound, SavedTrigger};
pub type AmbienceSnapshot = (
    Vec<paragon_assets::AreaSound>,
    Vec<(usize, Vec<paragon_assets::AreaSound>)>,
);

/// An area's audio carried from its earlier struct (`before`): what the script world does not hold whole, since a sound
/// object's fields (its event, volume, cones) and the reverb and sounds regions' are the audio host's (a music region
/// is a script object, whose states are its own, and takes its kind from the earlier trigger of its id). The shown area's is then
/// laid over from the host and the area's sound objects in the script world.
pub fn keep_audio(saved: &mut SavedArea, before: &SavedArea) {
    saved.sound_objects.clone_from(&before.sound_objects);
    for t in &mut saved.triggers {
        if let Some(b) = before.triggers.iter().find(|b| b.id == t.id) {
            t.kind.clone_from(&b.kind);
            t.reverb.clone_from(&b.reverb);
            t.sounds.clone_from(&b.sounds);
        }
    }
    for b in &before.triggers {
        if (b.reverb.is_some() || !b.sounds.is_empty()) && !saved.triggers.iter().any(|t| t.id == b.id) {
            saved.triggers.push(b.clone());
        }
    }
}

/// A sound object as the save holds it (0x007C2970).
fn sound_of(s: &paragon_assets::AreaSound) -> SavedSound {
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
}

/// The audio of the area shown, as the host holds it now: the sound objects with the Active flag a script left
/// (`ActivateSoundByTag`, core's `SoundObjectState::set_active`), the reverb and sounds regions' presets and sounds.
/// What the writers 0x007C2970, 0x0079A450 and 0x0079A600 (its sound list 0x00799B90) write of them.
pub struct AudioNow {
    tag: String,
    /// The area was made without a save's struct, so a trigger the save lacks is the file's own and may be added.
    unsaved: bool,
    sounds: Option<Vec<SavedSound>>,
    /// The area's sound objects as its load made them, for a struct held whole when the ambience made none (the
    /// engine's writer 0x00683C80 writes every sound object of the area).
    own_sounds: Vec<SavedSound>,
    triggers: Vec<AudioTrigger>,
}

/// A list of sound objects, the area's own or a sounds region's, as the save writes them (0x007C2970), each over its
/// object in the script world (`objects`, the area's load's, in the list's order), which is what the scripts' sound
/// commands change: its id and its Active flag (core's `Sound::active`). One with no such object is written as the list
/// holds it.
fn sounds_over_objects(
    sound_of_id: impl Fn(u32) -> Option<bool>,
    list: &[paragon_assets::AreaSound],
    objects: &[u32],
) -> Vec<SavedSound> {
    list.iter()
        .enumerate()
        .map(|(i, s)| {
            let mut saved = sound_of(s);
            let object = objects.get(i).and_then(|&id| Some((id, sound_of_id(id)?)));
            if let Some((id, active)) = object {
                saved.id = id;
                saved.active = active;
            }
            saved
        })
        .collect()
}

impl AudioNow {
    /// An area's audio, with what the ambience holds of it and its sound objects as the script world holds them
    /// (`objects`, `KeptArea::sounds`): the area's own list's, then each sounds region's in the triggers' order, as the
    /// area's load made them (`CCTriggerAudioVolume::SetLocation` 0x0079B7D0 adds a region's sound objects to the area,
    /// `CCSoundObject::AddToArea` 0x007C3110, so a script's `ActivateSoundByTag` reaches them as it does the area's
    /// own). A region's sounds are written over their objects whether the ambience holds the area or not: an area of
    /// the list that is not shown has no ambience, and its regions' sounds are its load's with the ids and the Active
    /// flags the script world holds. A music region is the script world's (the trigger's own record).
    pub fn of_area(
        shown: &crate::save::area::Area,
        ambience: Option<AmbienceSnapshot>,
        active: impl Fn(u32) -> Option<bool>,
        objects: &[u32],
    ) -> Self {
        let made = ambience;
        // Where the next sounds region's objects begin among `objects`: past the area's own.
        let mut region_objects = shown.sounds.len();
        let triggers = shown
            .triggers
            .iter()
            .enumerate()
            .filter(|(_, t)| matches!(t.kind, 3 | 4))
            .map(|(i, t)| {
                let at = t.placed.at;
                let list = match &made {
                    Some((_, regions)) => regions
                        .iter()
                        .find(|(r, _)| *r == i)
                        .map_or_default(|(_, l)| l.as_slice()),
                    None => t.sounds.as_slice(),
                };
                let sounds = if t.kind == paragon_core::world::area::SOUNDS_REGION {
                    let end = region_objects + t.sounds.len();
                    let ids = objects.get(region_objects..end).unwrap_or_default();
                    region_objects = end;
                    sounds_over_objects(&active, list, ids)
                } else {
                    list.iter().map(sound_of).collect()
                };
                AudioTrigger {
                    kind: t.kind,
                    tag: t.placed.tag.clone(),
                    template: t.placed.template.clone(),
                    at: at.to_array(),
                    turn: t.placed.turn.to_array(),
                    active: t.placed.active,
                    geometry: t.geometry.clone(),
                    saved_id: t.placed.saved.as_ref().map(crate::save::savegame::SavedObject::id),
                    reverb: t.reverb.clone(),
                    sounds,
                }
            })
            .collect();
        Self {
            tag: shown.tag.clone(),
            unsaved: shown.saved_id.is_none(),
            sounds: made.map(|(own, _)| sounds_over_objects(&active, &own, objects)),
            own_sounds: sounds_over_objects(active, &shown.sounds, objects),
            triggers,
        }
    }

    /// Lays it over the area's saved struct, if it is the area shown.
    pub fn apply(&self, saved: &mut SavedArea) {
        if !saved.tag.eq_ignore_ascii_case(&self.tag) {
            return;
        }
        if let Some(sounds) = self.sounds.as_ref().or(saved.whole.then_some(&self.own_sounds)) {
            saved.sound_objects.clone_from(sounds);
        }
        for t in &self.triggers {
            // The same trigger as the load pairs them (`overlay_area`): the tag or template, within a metre.
            let found = saved
                .triggers
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    s.tag.as_deref().unwrap_or("").eq_ignore_ascii_case(&t.tag)
                        || s.template.as_deref().unwrap_or("").eq_ignore_ascii_case(&t.template)
                })
                .map(|(i, s)| {
                    (
                        i,
                        Vec3::from_array(s.position.unwrap_or_default()).distance(Vec3::from_array(t.at)),
                    )
                })
                .filter(|(_, d)| *d < 1.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
            let at = match found {
                Some(i) => i,
                // A region the audio host makes alone is added when the save knows its id, or has no struct of the area
                // (a new game): else the file's own record of it stays as it is.
                None if t.saved_id.is_some() || self.unsaved => {
                    saved.triggers.push(SavedTrigger {
                        id: Some(t.saved_id.unwrap_or(0)),
                        template: Some(t.template.clone()),
                        tag: Some(t.tag.clone()),
                        position: Some(t.at),
                        orientation: Some(t.turn),
                        active: Some(t.active),
                        geometry: t.geometry.clone(),
                        ..SavedTrigger::default()
                    });
                    saved.triggers.len() - 1
                }
                None => continue,
            };
            let s = &mut saved.triggers[at];
            s.kind = paragon_core::world::area::trigger_save_label(Some(t.kind)).into();
            s.trigger_type = Some(t.kind);
            s.reverb = Some(t.reverb.clone());
            if t.kind == 4 {
                s.sounds.clone_from(&t.sounds);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::{savegame, test_support::audio_area};
    /// `saved` with the audio host of the shown `area` laid over it, as the area's writer lays it.
    fn laid_over(area: crate::save::area::Area, mut saved: SavedArea) -> SavedArea {
        AudioNow::of_area(&area, None, |_| None, &[]).apply(&mut saved);
        saved
    }

    /// The audio host's state reaches a saved area and comes back on the area made from the save: a region's preset,
    /// its sounds and a music region's states (the loads 0x0079A9D0, 0x0079AB40, 0x0079AAA0), and an area's sound
    /// objects replace the file's when the save holds them (0x007C2BE0). A save of Paragon's from before them reads as
    /// it did.
    #[test]
    fn the_audio_regions_come_back_from_a_saved_area() {
        // The sound object in the script world, switched off by a script (`ActivateSoundByTag`).
        let mut saved = SavedArea {
            tag: "tst100ar_audio".into(),
            id: 9,
            whole: true,
            // The music region as its object's record writes it (0x00799FA0).
            triggers: vec![SavedTrigger {
                id: Some(0x7F00_0002),
                kind: "TRAM".into(),
                tag: Some("music_region".into()),
                position: Some([30.0, 10.0, 0.0]),
                trigger_type: Some(5),
                music: Some(paragon_formats::save::SavedMusic {
                    enter_state: Some(3),
                    exit_state: Some(1),
                    enter_delay_s: Some(0.5),
                    exit_delay_s: Some(2.0),
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        AudioNow::of_area(&audio_area(), None, |id| (id == 100).then_some(false), &[100]).apply(&mut saved);
        let kinds: Vec<&str> = saved.triggers.iter().map(|t| t.kind.as_str()).collect();
        assert_eq!(kinds, ["TRAM", "TRAV"]);
        let mut save = crate::save::test_support::hero_save();
        save.areas.push(saved);
        let from_das = crate::save::test_support::through_das(&save);
        let saved = from_das.area("tst100ar_audio").expect("das area");
        let mut again = audio_area();
        again.triggers.iter_mut().for_each(|t| t.reverb.clear());
        savegame::area_overlay::overlay_area(&mut again, saved, 1);
        let sounds_region = again
            .triggers
            .iter()
            .find(|t| t.placed.tag == "sounds_region")
            .expect("the sounds region");
        let music_region = again
            .triggers
            .iter()
            .find(|t| t.placed.tag == "music_region")
            .expect("the music region");
        assert_eq!(sounds_region.reverb, "cave");
        assert_eq!(sounds_region.sounds.len(), 1);
        let music = music_region.saved_music.expect("the music region's states");
        assert_eq!(
            (music.enter_state, music.exit_state, music.enter_delay_s),
            (Some(3), Some(1), Some(0.5))
        );
        assert!(!again.sounds[0].active, "the object a script switched off stays off");
    }

    /// A music region's states are its file's, the delays from milliseconds (`CCTriggerAudioMusicVolume::ReadFields`
    /// 0x00799AD0), and a whole save's over them: 16113 to 16116 into the enter and exit states and the delays, in
    /// seconds, each 0 where the save lacks it (`LoadFromStruct` 0x0079AAA0: `PUSH 0x3ef1` at 0x0079AABC, the defaults
    /// at 0x0079AAC3, 0x0079AAE2, `FLDZ` at 0x0079AAEF and 0x0079AB12); neither writes the inside byte (+0x520).
    #[test]
    fn a_music_regions_states_are_its_files_or_a_whole_saves() {
        let file = audio_area().triggers.remove(1).music_volume();
        assert_eq!(
            (
                file.enter_state,
                file.exit_state,
                file.enter_delay_s,
                file.exit_delay_s,
                file.inside
            ),
            (3, 1, 0.5, 2.0, false)
        );
        let loaded = |music| {
            let saved = SavedArea {
                whole: true,
                triggers: vec![SavedTrigger {
                    tag: Some("music_region".into()),
                    position: Some([10.0, 20.0, 0.0]),
                    trigger_type: Some(5),
                    geometry: vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
                    music,
                    ..Default::default()
                }],
                ..Default::default()
            };
            let mut area = crate::save::area::Area::default();
            savegame::area_overlay::overlay_area(&mut area, &saved, 1);
            let t = area.triggers[0].music_volume();
            (t.enter_state, t.exit_state, t.enter_delay_s, t.exit_delay_s, t.inside)
        };
        let all = paragon_formats::save::SavedMusic {
            enter_state: Some(4),
            exit_state: Some(2),
            enter_delay_s: Some(1.5),
            exit_delay_s: Some(0.000_25),
        };
        let exit_alone = paragon_formats::save::SavedMusic {
            exit_state: Some(6),
            ..Default::default()
        };
        assert_eq!(loaded(Some(all)), (4, 2, 1.5, 0.000_25, false), "all four");
        assert_eq!(loaded(None), (0, 0, 0.0, 0.0, false), "none");
        assert_eq!(
            loaded(Some(exit_alone)),
            (0, 6, 0.0, 0.0, false),
            "the exit state alone"
        );
    }

    /// The sounds region (TRAV) of `audio_area` with `sounds`, saved as the area's writer lays the audio host over it.
    fn saved_sounds_region(sounds: Vec<paragon_assets::AreaSound>) -> SavedTrigger {
        let mut area = audio_area();
        area.triggers[0].sounds = sounds;
        let saved = SavedArea {
            tag: "tst100ar_audio".into(),
            ..Default::default()
        };
        laid_over(area, saved)
            .triggers
            .into_iter()
            .find(|t| t.kind == "TRAV")
            .expect("the sounds region is saved")
    }

    /// `CCTriggerAudioVolume::WriteSoundListToSave` (0x00799B90) resizes the 16111 list to the region's sound count
    /// (+0x53C, 0x00799BB0) and fills entry i with the region's i-th sound object (+0x538, 0x00799BEE; the entry by the
    /// same index, 0x00799BD0): one entry for each sound, in the region's order.
    #[test]
    fn a_sounds_regions_list_holds_each_of_its_sounds_in_its_order() {
        let sound = |tag: &str| paragon_assets::AreaSound {
            tag: tag.into(),
            active: true,
            ..Default::default()
        };
        let region = saved_sounds_region(vec![sound("first"), sound("second"), sound("third")]);
        let tags: Vec<&str> = region.sounds.iter().map(|s| s.tag.as_str()).collect();
        assert_eq!(tags, ["first", "second", "third"]);
    }

    /// Each entry is the sound object as its own writer writes it (slot +0x54 on the object `GetSoundObjectById`
    /// returns, 0x00799C15, `CCSoundObject`'s 0x007C2970): every field it holds, its Active flag as it was left among
    /// them.
    #[test]
    fn each_entry_is_its_sound_object_written_whole() {
        let s = paragon_assets::AreaSound {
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
            [paragon_formats::save::SavedSound {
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

    /// `audio_area` with its sounds region made a reverb region (kind 3, `CCTriggerAudioReverb`) of preset `reverb`,
    /// and the area's structs as the audio host lays itself over `saved`.
    fn saved_reverb_region(reverb: &str, saved: Vec<SavedTrigger>) -> Vec<SavedTrigger> {
        let mut area = audio_area();
        let t = &mut area.triggers[0];
        t.kind = 3;
        t.class = 3;
        t.sounds.clear();
        t.reverb = reverb.into();
        t.placed.active = false;
        t.geometry = vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]];
        let saved = SavedArea {
            tag: "tst100ar_audio".into(),
            triggers: saved,
            ..Default::default()
        };
        laid_over(area, saved).triggers
    }

    /// `CCTriggerAudioReverb::SaveToStruct` (0x0079A450) writes the plain trigger's struct first
    /// (`CCTrigger::SaveToStruct` 0x00799E10, 0x0079A459) and then the preset (16108, 0x0079A46C): a reverb region the
    /// audio host alone holds is saved with a trigger's fields, its tag, place, orientation, Active flag and points,
    /// and its preset.
    #[test]
    fn a_reverb_region_saves_a_triggers_fields_and_its_preset() {
        let triggers = saved_reverb_region("cave", Vec::new());
        let t = triggers
            .iter()
            .find(|t| t.tag.as_deref() == Some("sounds_region"))
            .expect("the reverb region is saved");
        assert_eq!(t.kind, "TRAR");
        assert_eq!(t.position, Some([10.0, 10.0, 0.0]));
        assert_eq!(t.orientation, Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(t.active, Some(false));
        assert_eq!(t.geometry, [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]]);
        assert_eq!(t.reverb.as_deref(), Some("cave"));
    }

    /// The base writer's fields of a trigger the script world saved stay as they are, and the preset written after them
    /// (0x0079A465, the region's +0x510 as it is now) replaces the one an earlier save held.
    #[test]
    fn a_reverb_regions_current_preset_is_written_over_its_trigger_struct() {
        let before = SavedTrigger {
            id: Some(0x7F00_0001),
            kind: "TRGR".into(),
            tag: Some("sounds_region".into()),
            position: Some([10.0, 10.0, 0.0]),
            event_script: Some("trg_region".into()),
            active: Some(true),
            reverb: Some("cave".into()),
            ..Default::default()
        };
        let triggers = saved_reverb_region("hall", vec![before]);
        assert_eq!(triggers.len(), 1, "the region is the trigger already saved");
        let t = &triggers[0];
        assert_eq!(
            (t.id, t.event_script.as_deref(), t.active),
            (Some(0x7F00_0001), Some("trg_region"), Some(true))
        );
        assert_eq!(t.kind, "TRAR");
        assert_eq!(t.reverb.as_deref(), Some("hall"));
    }

    /// A sounds region's writer (`CCTriggerAudioVolume::SaveToStruct` 0x0079A600) calls the reverb region's first, so
    /// its struct carries the preset (16108) as well as its sound list (16111).
    #[test]
    fn a_sounds_region_carries_its_reverb_preset() {
        let region = saved_sounds_region(vec![paragon_assets::AreaSound {
            tag: "in_region".into(),
            ..Default::default()
        }]);
        assert_eq!(region.reverb.as_deref(), Some("cave"));
        assert_eq!(region.sounds.len(), 1);
    }

    /// `CCTriggerAudioVolume::SaveToStruct` (0x0079A600) writes the reverb region's struct first (0x0079A450 at
    /// 0x0079A609): a sounds region the audio host alone holds is saved with a trigger's fields, its tag, place,
    /// orientation and Active flag, and its preset (16108).
    #[test]
    fn a_sounds_region_saves_a_triggers_fields_and_its_preset() {
        let region = saved_sounds_region(Vec::new());
        assert_eq!(region.kind, "TRAV");
        assert_eq!(region.tag.as_deref(), Some("sounds_region"));
        assert_eq!(region.position, Some([10.0, 10.0, 0.0]));
        assert_eq!(region.orientation, Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(region.active, Some(true));
        assert_eq!(region.reverb.as_deref(), Some("cave"));
    }

    /// The preset and then the sound list (0x00799B90 at 0x0079A611) are written into the one struct (blockRef, EDI,
    /// passed to both): a sounds region the script world saved keeps its trigger fields, and the same struct gains the
    /// preset and the sounds, with no second struct made for it.
    #[test]
    fn a_sounds_regions_trigger_fields_preset_and_sounds_share_one_struct() {
        let mut area = audio_area();
        area.triggers.truncate(1);
        area.triggers[0].sounds = vec![
            paragon_assets::AreaSound {
                tag: "first".into(),
                ..Default::default()
            },
            paragon_assets::AreaSound {
                tag: "second".into(),
                ..Default::default()
            },
        ];
        let saved = SavedArea {
            tag: "tst100ar_audio".into(),
            triggers: vec![SavedTrigger {
                id: Some(0x7F00_0001),
                kind: "TRGR".into(),
                tag: Some("sounds_region".into()),
                position: Some([10.0, 10.0, 0.0]),
                event_script: Some("trg_region".into()),
                active: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        };
        let saved = laid_over(area, saved);
        assert_eq!(saved.triggers.len(), 1, "one struct for the region");
        let t = &saved.triggers[0];
        assert_eq!(
            (t.id, t.event_script.as_deref()),
            (Some(0x7F00_0001), Some("trg_region"))
        );
        assert_eq!(t.kind, "TRAV");
        assert_eq!(t.reverb.as_deref(), Some("cave"));
        let tags: Vec<&str> = t.sounds.iter().map(|s| s.tag.as_str()).collect();
        assert_eq!(tags, ["first", "second"]);
    }

    /// A sounds region's sound objects are objects of the area (`CCTriggerAudioVolume::SetLocation` 0x0079B7D0,
    /// `CCSoundObject::AddToArea` 0x007C3110), so a script's `ActivateSoundByTag` reaches them, and the region's list
    /// (`WriteSoundListToSave` 0x00799B90) writes each as its object stands. For an area of the list that is not shown
    /// (no ambience) and for the one shown alike, each region's sounds take the ids and the Active flags of their
    /// objects, which follow the area's own in the triggers' order; a region whose objects the script world lacks is
    /// written as its list holds it.
    #[test]
    fn a_sounds_regions_sounds_are_saved_as_their_objects_in_the_script_world_stand() {
        /// The script world's ids: the area's own sound, then the two regions' sounds in the triggers' order.
        const OWN: u32 = 100;
        const FIRST_REGION: [u32; 2] = [200, 201];
        const SECOND_REGION: [u32; 1] = [300];

        let sound = |tag: &str| paragon_assets::AreaSound {
            tag: tag.into(),
            active: true,
            ..Default::default()
        };
        let mut area = audio_area();
        area.triggers[0].sounds = vec![sound("first_a"), sound("first_b")];
        // A second sounds region past the music region, which holds no sound objects.
        let mut second = audio_area().triggers.remove(0);
        second.placed.tag = "second_region".into();
        second.placed.at = glam::Vec3::new(50.0, 10.0, 0.0);
        second.sounds = vec![sound("second_a")];
        area.triggers.push(second);
        // A script switched the first region's second sound and the second region's sound off.
        let active = |id: u32| match id {
            OWN | 200 => Some(true),
            201 | 300 => Some(false),
            _ => None,
        };
        let saved_regions = |ambience: Option<AmbienceSnapshot>, objects: &[u32]| {
            let mut saved = SavedArea {
                tag: "tst100ar_audio".into(),
                ..Default::default()
            };
            AudioNow::of_area(&area, ambience, active, objects).apply(&mut saved);
            saved
                .triggers
                .iter()
                .filter(|t| t.kind == "TRAV")
                .map(|t| t.sounds.iter().map(|s| (s.id, s.active)).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        let objects: Vec<u32> = [OWN].into_iter().chain(FIRST_REGION).chain(SECOND_REGION).collect();
        let stood = [vec![(200, true), (201, false)], vec![(300, false)]];
        assert_eq!(saved_regions(None, &objects), stood, "an area not shown");
        let ambience = (
            area.sounds.clone(),
            vec![
                (0, area.triggers[0].sounds.clone()),
                (2, area.triggers[2].sounds.clone()),
            ],
        );
        assert_eq!(saved_regions(Some(ambience), &objects), stood, "the area shown");
        // The first region's objects alone: the second region's sound is its list's.
        assert_eq!(
            saved_regions(None, &objects[..3]),
            [vec![(200, true), (201, false)], vec![(0, true)]],
            "a region with no objects"
        );
    }

    /// A region with no sound objects resizes the list to 0 and writes nothing into it (0x00799BC9 skips the loop).
    #[test]
    fn a_sounds_region_without_sounds_saves_an_empty_list() {
        let region = saved_sounds_region(Vec::new());
        assert!(region.sounds.is_empty());
    }
}
