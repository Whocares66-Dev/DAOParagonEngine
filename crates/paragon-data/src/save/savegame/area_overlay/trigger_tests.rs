use super::overlay_area;
use super::placement_tests::file_area;
use crate::save::area::Area;
use glam::Vec3;
use paragon_core::math::Vec2;
use paragon_core::world::area::{REVERB_REGION, SOUNDS_REGION};
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{SavedArea, SavedMusic, SavedSound, SavedTrigger};

fn saved_trigger_of(tag: &str, at: [f32; 3]) -> SavedTrigger {
    SavedTrigger {
        tag: Some(tag.into()),
        template: Some(tag.into()),
        position: Some(at),
        orientation: Some([0.0, 0.0, 0.0, 1.0]),
        active: Some(true),
        ..Default::default()
    }
}

fn tags(triggers: &[crate::save::area::Trigger]) -> Vec<&str> {
    triggers.iter().map(|t| t.placed.tag.as_str()).collect()
}

/// A one-shot trigger that destroyed itself before the save is not made again by its load (#433): the area's
/// triggers are the save's alone (`CCArea::ReadTriggerList` 0x00687AC0: with a struct, 0x00687B10 `JZ 0x00687d1a`
/// is not taken, and the save's branch leaves at 0x00687D15 `JMP 0x00687e98`, the .are's TriggerList unread).
#[test]
fn a_trigger_destroyed_before_the_save_stays_destroyed() {
    let mut area = file_area();
    let saved = SavedArea {
        whole: true,
        triggers: vec![saved_trigger_of("trig_first", [1.0, 1.0, 0.0])],
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    assert_eq!(tags(&area.triggers), ["trig_first"]);
    assert!(area.triggers[0].placed.saved.is_some());
}

/// A saved region comes back as its class makes it (16112, `PUSH 0x3ef0` at 0x00687C26 into `CCTrigger::Create`
/// 0x0067A690's cases 3 to 5): a music region with its states and delays, a sounds region with its preset and
/// sounds, each outline its saved points laid at its place (`CCTrigger::LoadFromStruct` 0x0079A7E0); and the area's
/// sound objects are the save's (`CCArea::ReadSoundList` 0x0067DA40, 0x0067DAC7 `JZ 0x0067db8c` passing on the
/// field and 0x0067DB87 `JMP 0x0067dc81` past the .are's).
#[test]
fn a_saved_region_keeps_its_kind_and_shape() {
    let mut area = file_area();
    let music = SavedMusic {
        enter_state: Some(4),
        exit_state: Some(2),
        enter_delay_s: Some(1.5),
        exit_delay_s: Some(0.0),
    };
    let saved = SavedArea {
        whole: true,
        triggers: vec![
            SavedTrigger {
                trigger_type: Some(5),
                geometry: vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
                music: Some(music),
                ..saved_trigger_of("", [10.0, 20.0, 0.0])
            },
            SavedTrigger {
                trigger_type: Some(4),
                reverb: Some("hall".into()),
                sounds: vec![SavedSound::default()],
                ..saved_trigger_of("", [0.0, 0.0, 0.0])
            },
        ],
        sound_objects: vec![SavedSound {
            event: "saved_sound".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    let (m, r) = (&area.triggers[0], &area.triggers[1]);
    assert_eq!((m.kind, m.saved_music), (5, Some(music)));
    assert_eq!(m.outline[0], Vec2::new(9.0, 19.0));
    assert_eq!((r.kind, r.reverb.as_str(), r.sounds.len()), (4, "hall", 1));
    assert_eq!(area.sounds[0].event, "saved_sound");
}

/// Load one region over a file region with a different preset and, for sound volumes, a different sound.
fn region_loaded(kind: i32, region: SavedTrigger) -> crate::save::area::Trigger {
    let mut area = file_area();
    let file = &mut area.triggers[2];
    file.kind = kind;
    file.class = kind;
    file.reverb = "file_preset".into();
    if kind == SOUNDS_REGION {
        file.sounds.push(paragon_assets::AreaSound {
            event: "file_region_sound".into(),
            ..Default::default()
        });
    }
    let saved = SavedArea {
        whole: true,
        triggers: vec![SavedTrigger {
            trigger_type: Some(kind),
            ..region
        }],
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    assert_eq!(area.triggers.len(), 1, "the save's region alone");
    area.triggers.remove(0)
}

/// CCTriggerAudioVolume (0x0079AB40) loads CCTriggerAudioReverb (0x0079A9D0), which loads the base trigger
/// (0x0079A7E0) and reads preset 16108 with an empty default. Both kinds replace the file's preset.
#[test]
fn audio_regions_restore_the_trigger_and_preset() {
    for (kind, tag) in [(REVERB_REGION, "reverb_hall"), (SOUNDS_REGION, "sounds_room")] {
        for (preset, expected) in [(Some("cave"), "cave"), (None, "")] {
            let t = region_loaded(
                kind,
                SavedTrigger {
                    orientation: Some([0.0, 0.0, 1.0, 0.0]),
                    active: Some(false),
                    geometry: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
                    reverb: preset.map(str::to_owned),
                    ..saved_trigger_of(tag, [5.0, 6.0, 0.0])
                },
            );
            assert_eq!(t.kind, kind);
            assert_eq!(t.placed.tag, tag);
            assert_eq!(t.placed.at, Vec3::new(5.0, 6.0, 0.0));
            assert_eq!(t.placed.turn.to_array(), [0.0, 0.0, 1.0, 0.0]);
            assert!(!t.placed.active);
            assert_eq!(
                t.outline,
                [Vec2::new(5.0, 6.0), Vec2::new(7.0, 6.0), Vec2::new(5.0, 8.0)]
            );
            assert_eq!(t.reverb, expected, "{tag} with {preset:?}");
        }
    }
}

fn saved_sound(event: &str, at: [f32; 3]) -> SavedSound {
    SavedSound {
        event: event.into(),
        position: at,
        ..Default::default()
    }
}

/// Only CCTriggerAudioVolume (0x0079AB40) loads list 16111. LoadSoundListFromSave (0x0079A620) resizes
/// to the saved count and puts every sound at the region after loading it, preserving order and duplicates.
#[test]
fn only_sound_volumes_restore_the_sound_list_at_the_region() {
    let at = [10.0, 20.0, 3.0];
    let first = saved_sound("first", [1.0, 2.0, 3.0]);
    let second = saved_sound("second", [7.0, 8.0, 9.0]);
    let third = saved_sound("third", [0.0; 3]);
    for (kind, sounds, expected) in [
        (REVERB_REGION, vec![first.clone()], vec![]),
        (SOUNDS_REGION, vec![], vec![]),
        (
            SOUNDS_REGION,
            vec![first.clone(), second.clone()],
            vec!["first", "second"],
        ),
        (
            SOUNDS_REGION,
            vec![first, second, third.clone()],
            vec!["first", "second", "third"],
        ),
        (SOUNDS_REGION, vec![third.clone(), third], vec!["third", "third"]),
    ] {
        let t = region_loaded(
            kind,
            SavedTrigger {
                reverb: Some("cave".into()),
                sounds,
                ..saved_trigger_of("sounds_room", at)
            },
        );
        assert_eq!((t.kind, t.reverb.as_str()), (kind, "cave"));
        let events: Vec<_> = t.sounds.iter().map(|s| s.event.as_str()).collect();
        assert_eq!(events, expected, "region class {kind}");
        for sound in t.sounds {
            assert_eq!(sound.at, at, "{}", sound.event);
        }
    }
}

/// A save of Paragon's from before its lists were whole kept every trigger its script world had but no reverb or
/// sounds region: the file's regions stand in, and a file trigger the save does not keep (destroyed) is not made
/// again.
#[test]
fn an_older_save_of_paragons_keeps_the_file_regions_and_not_a_destroyed_trigger() {
    let mut area = file_area();
    let saved = SavedArea {
        triggers: vec![saved_trigger_of("trig_first", [1.0, 1.0, 0.0])],
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    assert_eq!(tags(&area.triggers), ["trig_first", "reverb_hall"]);
    assert_eq!(area.sounds[0].event, "file_sound");
}

/// Each sound keeps its saved object id (field 0x17, given to `CCSoundObjectPannable` 0x007C2B20 at 0x0079A6D6) and
/// the fields its load reads (0x007C2BE0): tag, event, active flag, volume, pitch, fades, priority, occlusion.
#[test]
fn a_sounds_regions_sounds_keep_their_saved_id_and_fields() {
    let sound = SavedSound {
        id: 0x7F00_0010,
        tag: "amb_drip".into(),
        event: "amb/drip".into(),
        orientation: [0.0, 0.0, 1.0, 0.0],
        active: false,
        volume: -6.0,
        pitch: 2.0,
        fade_in_ms: 300,
        fade_out_ms: 400,
        max_distance_mult: 1.5,
        cone_inside: 30.0,
        cone_outside: 90.0,
        cone_volume: -3.0,
        priority: 7,
        occludable: true,
        ..Default::default()
    };
    let region = region_loaded(
        SOUNDS_REGION,
        SavedTrigger {
            sounds: vec![sound],
            ..saved_trigger_of("reverb_hall", [0.0; 3])
        },
    );
    let s = &region.sounds[0];
    assert_eq!(
        (s.id, s.tag.as_str(), s.event.as_str()),
        (0x7F00_0010, "amb_drip", "amb/drip")
    );
    assert_eq!(s.turn, [0.0, 0.0, 1.0, 0.0]);
    assert!(!s.active);
    assert_eq!((s.volume, s.pitch, s.fade_in_ms, s.fade_out_ms), (-6.0, 2.0, 300, 400));
    assert_eq!(
        (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume),
        (1.5, 30.0, 90.0, -3.0)
    );
    assert_eq!((s.priority, s.occludable), (7, true));
}

/// The file area (with its one sound object, "file_sound") loaded from a whole save holding these sound objects.
fn area_with_saved_sounds(sounds: Vec<SavedSound>) -> Area {
    let mut area = file_area();
    let saved = SavedArea {
        whole: true,
        sound_objects: sounds,
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    area
}

/// CCArea::ReadSoundList (0x0067DA40) keeps the saved order. Unlike a region, the area leaves each
/// sound at its own position. CCSoundObject::LoadFromSaveStruct (0x007C2BE0) reads all four orientation
/// floats verbatim, keeps the Active flag, and treats even a zero cone field as present.
#[test]
fn area_sounds_keep_their_own_placement_and_playback_settings_in_order() {
    let fire = SavedSound {
        id: 0x7F00_0020,
        tag: "amb_fire".into(),
        orientation: [0.1, 0.2, 0.3, 0.4],
        active: false,
        volume: -12.0,
        pitch: 0.5,
        fade_in_ms: 250,
        fade_out_ms: 1000,
        max_distance_mult: 2.0,
        cone_inside: 45.0,
        cone_outside: 0.0,
        cone_volume: -9.0,
        priority: 3,
        occludable: true,
        ..saved_sound("amb/fire_loop", [1.0, 2.0, 3.0])
    };
    let rain = SavedSound {
        active: true,
        ..saved_sound("rain", [-4.0, 5.5, 0.25])
    };
    let area = area_with_saved_sounds(vec![fire, rain, saved_sound("wind", [0.0; 3])]);
    let sounds: Vec<_> = area.sounds.iter().map(|s| (s.event.as_str(), s.at, s.active)).collect();
    assert_eq!(
        sounds,
        [
            ("amb/fire_loop", [1.0, 2.0, 3.0], false),
            ("rain", [-4.0, 5.5, 0.25], true),
            ("wind", [0.0; 3], false),
        ]
    );
    let s = &area.sounds[0];
    assert_eq!((s.id, s.tag.as_str()), (0x7F00_0020, "amb_fire"));
    assert_eq!(s.turn, [0.1, 0.2, 0.3, 0.4]);
    assert_eq!(
        (s.volume, s.pitch, s.fade_in_ms, s.fade_out_ms),
        (-12.0, 0.5, 250, 1000)
    );
    assert_eq!((s.priority, s.occludable), (3, true));
    assert_eq!(
        (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume),
        (2.0, 45.0, 0.0, -9.0)
    );
    assert_eq!(s.present, 0x0F);
}

/// An area with a saved struct takes its sound objects from the save alone, an empty list too
/// (`CCArea::ReadSoundList` 0x0067DA40: 0x0067DAC7 passes on the field and 0x0067DB87 jumps past the .are's
/// SoundList): the file's do not stand in.
#[test]
fn a_whole_save_with_no_sound_objects_has_none() {
    let area = area_with_saved_sounds(Vec::new());
    assert!(area.sounds.is_empty());
}

/// What a save keeps of a trigger its object does not hold comes back from its own save: the class and the points
/// survive a capture and a load (capture.rs `area_of`, `overlay_area`; 16112 and 16101).
#[test]
fn a_regions_shape_survives_a_save_of_paragons() {
    let mut world = paragon_core::world::World::default();
    let area = world.add(
        ObjectType::Area,
        "area",
        "area",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let id = world.add(
        ObjectType::Trigger,
        "music",
        "",
        area,
        paragon_core::math::Vec3::new(10.0, 20.0, 0.0),
    );
    let shape = crate::save::area::TriggerShape {
        trigger_type: 5,
        geometry: vec![[-1.0, -1.0, 0.5], [1.0, -1.0, 0.5], [0.0, 1.0, 0.5]],
    };
    let fixtures = crate::save::area::Fixtures {
        areas: [area].into(),
        triggers: [(id, shape.clone())].into(),
    };
    let saved = crate::save::capture::area_record::area_of(&world, area, &fixtures, &|_, _| None).expect("area");
    assert!(saved.whole);
    let mut again = Area::default();
    overlay_area(&mut again, &saved, 1);
    let t = &again.triggers[0];
    assert_eq!((t.kind, &t.geometry), (5, &shape.geometry));
    assert_eq!(t.outline[0], Vec2::new(9.0, 19.0));
}
