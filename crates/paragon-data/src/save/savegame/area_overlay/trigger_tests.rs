use super::overlay_area;
use super::placement_tests::file_area;
use crate::save::area::Area;
use glam::{Vec2, Vec3};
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

fn region_loaded(
    kind: i32,
    configure: impl FnOnce(&mut crate::save::area::Trigger),
    region: SavedTrigger,
) -> crate::save::area::Trigger {
    let mut area = file_area();
    area.triggers[2].kind = kind;
    area.triggers[2].reverb = "file_preset".into();
    configure(&mut area.triggers[2]);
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

/// The file's reverb region (`reverb_hall`, preset "file_preset") and a whole save holding `region` in its place.
fn reverb_region_loaded(region: SavedTrigger) -> crate::save::area::Trigger {
    region_loaded(paragon_core::world::area::REVERB_REGION, |_| {}, region)
}

/// `CCTriggerAudioReverb::LoadFromStruct` (0x0079A9D0) loads the plain trigger's struct first
/// (`CCTrigger::LoadFromStruct` 0x0079A7E0, CALL at 0x0079AA01): a saved reverb region takes its tag, place,
/// orientation, Active flag and points from the save.
#[test]
fn a_saved_reverb_region_takes_a_triggers_fields_from_its_struct() {
    let t = reverb_region_loaded(SavedTrigger {
        orientation: Some([0.0, 0.0, 1.0, 0.0]),
        active: Some(false),
        geometry: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
        reverb: Some("cave".into()),
        ..saved_trigger_of("reverb_hall", [5.0, 6.0, 0.0])
    });
    assert_eq!(t.kind, paragon_core::world::area::REVERB_REGION);
    assert_eq!(t.placed.tag, "reverb_hall");
    assert_eq!(t.placed.at, Vec3::new(5.0, 6.0, 0.0));
    assert!(!t.placed.active);
    assert_eq!(
        t.outline,
        [Vec2::new(5.0, 6.0), Vec2::new(7.0, 6.0), Vec2::new(5.0, 8.0)]
    );
}

/// Its preset (+0x510) is the struct's 16108 (GetStringById at 0x0079AA2D, assigned at 0x0079AA3E), not the file's.
#[test]
fn a_saved_reverb_regions_preset_is_the_saves() {
    let t = reverb_region_loaded(SavedTrigger {
        reverb: Some("cave".into()),
        ..saved_trigger_of("reverb_hall", [0.0, 0.0, 0.0])
    });
    assert_eq!(t.reverb, "cave");
}

/// A struct without 16108 leaves the preset empty, not the file's: GetStringById's default is L"" (0x00ADEF14,
/// pushed at 0x0079AA06).
#[test]
fn a_saved_reverb_region_without_a_preset_has_none() {
    let t = reverb_region_loaded(saved_trigger_of("reverb_hall", [0.0, 0.0, 0.0]));
    assert_eq!(t.reverb, "");
}

/// The file's sounds region (`reverb_hall` at the origin, preset "file_preset", one sound "file_region_sound") and
/// a whole save holding `region` in its place.
fn sounds_region_loaded(region: SavedTrigger) -> crate::save::area::Trigger {
    region_loaded(
        paragon_core::world::area::SOUNDS_REGION,
        |t| {
            t.sounds = vec![paragon_assets::AreaSound {
                event: "file_region_sound".into(),
                ..Default::default()
            }];
        },
        region,
    )
}

fn saved_sound(event: &str, at: [f32; 3]) -> SavedSound {
    SavedSound {
        event: event.into(),
        position: at,
        ..Default::default()
    }
}

/// `CCTriggerAudioVolume::LoadFromStruct` (0x0079AB40) first loads the reverb region's struct (CALL 0x0079A9D0 at
/// 0x0079AB4E), which in turn loads the plain trigger's (0x0079A7E0): a saved sounds region takes its tag, place,
/// Active flag and points from the save.
#[test]
fn a_saved_sounds_region_takes_a_triggers_fields_from_its_struct() {
    let t = sounds_region_loaded(SavedTrigger {
        active: Some(false),
        geometry: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
        ..saved_trigger_of("sounds_room", [5.0, 6.0, 0.0])
    });
    assert_eq!(t.kind, paragon_core::world::area::SOUNDS_REGION);
    assert_eq!(t.placed.tag, "sounds_room");
    assert_eq!(t.placed.at, Vec3::new(5.0, 6.0, 0.0));
    assert!(!t.placed.active);
    assert_eq!(
        t.outline,
        [Vec2::new(5.0, 6.0), Vec2::new(7.0, 6.0), Vec2::new(5.0, 8.0)]
    );
}

/// Through the reverb load (0x0079A9D0), a sounds region's preset is the struct's 16108, not the file's. When the
/// struct holds none, the preset is GetStringById's default L"" (0x00ADEF14).
#[test]
fn a_saved_sounds_regions_preset_is_the_saves_or_empty() {
    let t = sounds_region_loaded(SavedTrigger {
        reverb: Some("cave".into()),
        ..saved_trigger_of("sounds_room", [0.0, 0.0, 0.0])
    });
    assert_eq!(t.reverb, "cave");
    let t = sounds_region_loaded(saved_trigger_of("sounds_room", [0.0, 0.0, 0.0]));
    assert_eq!(t.reverb, "");
}

/// After the reverb load, the sound list is rebuilt from the save (CALL 0x0079A620 at 0x0079AB56). There is one
/// object for each saved sound, in the saved order, and each is put at the region's position (SetPosition at
/// 0x0079A708), not where the sound was saved. The file's sounds are not kept.
#[test]
fn a_saved_sounds_regions_sounds_are_the_saves_at_the_region() {
    let t = sounds_region_loaded(SavedTrigger {
        reverb: Some("cave".into()),
        sounds: vec![
            saved_sound("first", [1.0, 2.0, 3.0]),
            saved_sound("second", [7.0, 8.0, 9.0]),
        ],
        ..saved_trigger_of("sounds_room", [5.0, 6.0, 0.0])
    });
    let sounds: Vec<(&str, [f32; 3])> = t.sounds.iter().map(|s| (s.event.as_str(), s.at)).collect();
    assert_eq!(sounds, [("first", [5.0, 6.0, 0.0]), ("second", [5.0, 6.0, 0.0])]);
    assert_eq!(
        t.reverb, "cave",
        "the sound list's load leaves the preset the reverb's load set"
    );
}

/// A saved list with no sounds resizes the region's list to 0 (FixedArray Resize at 0x0079A67D): the region has no
/// sounds, and the file's sounds are not kept.
#[test]
fn a_saved_sounds_region_with_no_sounds_has_none() {
    let t = sounds_region_loaded(saved_trigger_of("sounds_room", [0.0, 0.0, 0.0]));
    assert!(t.sounds.is_empty());
}

/// Only the sounds region's load reads the sound list: 0x0079AB40 is the one caller of 0x0079A620 (CALL at
/// 0x0079AB56). A reverb region's struct loads through 0x0079A9D0 alone, which reads the preset (16108) and no
/// 16111: it makes no sound objects, whatever list the struct holds, and still takes its preset.
#[test]
fn a_saved_reverb_region_loads_no_sound_list() {
    use paragon_core::world::area::REVERB_REGION;
    let mut area = file_area();
    let saved = SavedArea {
        whole: true,
        triggers: vec![SavedTrigger {
            trigger_type: Some(REVERB_REGION),
            reverb: Some("cave".into()),
            sounds: vec![saved_sound("stray", [1.0, 2.0, 3.0])],
            ..saved_trigger_of("reverb_room", [5.0, 6.0, 0.0])
        }],
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    assert_eq!(area.triggers.len(), 1, "the save's region alone");
    let t = &area.triggers[0];
    assert_eq!((t.kind, t.reverb.as_str()), (REVERB_REGION, "cave"));
    assert!(t.sounds.is_empty());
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

/// A whole save holding one sounds region (class 4) with these sound objects, the region at `at`.
fn area_with_sounds_region(at: [f32; 3], sounds: Vec<SavedSound>) -> Area {
    let mut area = file_area();
    area.triggers[2].sounds = vec![paragon_assets::AreaSound {
        event: "file_region_sound".into(),
        ..Default::default()
    }];
    let saved = SavedArea {
        whole: true,
        triggers: vec![SavedTrigger {
            trigger_type: Some(4),
            sounds,
            ..saved_trigger_of("reverb_hall", at)
        }],
        ..Default::default()
    };
    overlay_area(&mut area, &saved, 1);
    area
}

fn sound_named(event: &str) -> SavedSound {
    saved_sound(event, [0.0; 3])
}

/// Every entry of a sounds region's saved list (16111) becomes one of its sounds, in the saved order: the loop
/// makes one object for each (0x0079A694 to 0x0079A73D), and none is dropped, since
/// `CCSoundObject::LoadFromSaveStruct` 0x007C2BE0 always answers nonzero (0x007C2C28 `OR EBP,1`), so the delete at
/// 0x0079A72C never runs.
#[test]
fn a_sounds_region_has_each_saved_sound_in_order() {
    let area = area_with_sounds_region([0.0; 3], vec![sound_named("a"), sound_named("b"), sound_named("c")]);
    let events: Vec<&str> = area.triggers[0].sounds.iter().map(|s| s.event.as_str()).collect();
    assert_eq!(events, ["a", "b", "c"]);
}

/// Each sound loaded with a sounds region is placed at the region's own position, not where the sound saved itself:
/// `CCObject::SetPosition` 0x00695540 with the trigger's position (this+0x120, 0x0079A6FF) after the load.
#[test]
fn a_sounds_regions_sounds_are_put_at_the_region() {
    let sound = SavedSound {
        position: [5.0, 6.0, 7.0],
        ..sound_named("a")
    };
    let area = area_with_sounds_region([10.0, 20.0, 3.0], vec![sound.clone(), sound]);
    let at: Vec<[f32; 3]> = area.triggers[0].sounds.iter().map(|s| s.at).collect();
    assert_eq!(at, [[10.0, 20.0, 3.0], [10.0, 20.0, 3.0]]);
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
    let area = area_with_sounds_region([0.0; 3], vec![sound]);
    let s = &area.triggers[0].sounds[0];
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

/// A sounds region saved with an empty list has no sounds: the list is resized to its count, 0 (0x0079A67D), and
/// the loop is skipped (0x0079A686 `JBE`); the file's region's sounds do not stand in.
#[test]
fn a_sounds_region_saved_with_no_sounds_has_none() {
    let area = area_with_sounds_region([0.0; 3], Vec::new());
    assert_eq!(area.triggers[0].kind, 4);
    assert!(area.triggers[0].sounds.is_empty());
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

/// A saved sound object sits at its own saved position (0x4207-0x4209 stored at +0x120..+0x128, 0x007C2CCD to
/// 0x007C2D03), over what the object's base load gave it.
#[test]
fn a_saved_sound_object_sits_at_its_saved_position() {
    let at = |p| SavedSound {
        position: p,
        ..sound_named("a")
    };
    let area = area_with_saved_sounds(vec![at([1.0, 2.0, 3.0]), at([-4.0, 5.5, 0.25])]);
    let at: Vec<[f32; 3]> = area.sounds.iter().map(|s| s.at).collect();
    assert_eq!(at, [[1.0, 2.0, 3.0], [-4.0, 5.5, 0.25]]);
}

/// A saved sound object's orientation is its four saved floats, w as saved (0x420A-0x420D at +0x130..+0x13C,
/// 0x007C2D1E to 0x007C2D6F): nothing normalises or rebuilds it.
#[test]
fn a_saved_sound_objects_orientation_is_its_four_saved_floats() {
    let sound = SavedSound {
        orientation: [0.1, 0.2, 0.3, 0.4],
        ..sound_named("a")
    };
    let area = area_with_saved_sounds(vec![sound]);
    assert_eq!(area.sounds[0].turn, [0.1, 0.2, 0.3, 0.4]);
}

/// A saved sound object's Active is the saved flag (0x4205 as a bool, 0x007C2C73 to 0x007C2C84), not reset by the
/// load: one switched off stays off, one on stays on.
#[test]
fn a_saved_sound_objects_active_is_as_saved() {
    let active = |a| SavedSound {
        active: a,
        ..sound_named("a")
    };
    let area = area_with_saved_sounds(vec![active(false), active(true)]);
    let flags: Vec<bool> = area.sounds.iter().map(|s| s.active).collect();
    assert_eq!(flags, [false, true]);
}

/// A saved sound object's tag (SoundTag 0x4204) and event (SoundName 0x4206) are the saved strings (0x007C2C2F to
/// 0x007C2CA2), the two kept apart.
#[test]
fn a_saved_sound_objects_tag_and_event_are_as_saved() {
    let sound = SavedSound {
        tag: "amb_fire".into(),
        ..sound_named("amb/fire_loop")
    };
    let area = area_with_saved_sounds(vec![sound]);
    let s = &area.sounds[0];
    assert_eq!((s.tag.as_str(), s.event.as_str()), ("amb_fire", "amb/fire_loop"));
}

/// A saved sound object keeps its volume and pitch (0x420E, 0x420F), its fades in ms (0x4210, 0x4211), its priority
/// (0x4216) and whether it is occludable (0x4217), as saved (0x007C2D85 to 0x007C2E85), and its saved object id.
#[test]
fn a_saved_sound_object_keeps_its_saved_playback_fields() {
    let sound = SavedSound {
        id: 0x7F00_0020,
        volume: -12.0,
        pitch: 0.5,
        fade_in_ms: 250,
        fade_out_ms: 1000,
        priority: 3,
        occludable: true,
        ..sound_named("a")
    };
    let area = area_with_saved_sounds(vec![sound]);
    let s = &area.sounds[0];
    assert_eq!(s.id, 0x7F00_0020);
    assert_eq!(
        (s.volume, s.pitch, s.fade_in_ms, s.fade_out_ms),
        (-12.0, 0.5, 250, 1000)
    );
    assert_eq!((s.priority, s.occludable), (3, true));
}

/// The four optional fields (MaxDistanceMult, ConeInside, ConeOutside, ConeVolume: 0x4212-0x4215) are read from the
/// save with no check of whether it holds them (0x007C2DF1 to 0x007C2E47), so all four count as present (bits 0 to
/// 3), zeros too.
#[test]
fn a_saved_sound_objects_cone_fields_are_always_taken() {
    let sound = SavedSound {
        max_distance_mult: 2.0,
        cone_inside: 45.0,
        cone_outside: 0.0,
        cone_volume: -9.0,
        ..sound_named("a")
    };
    let area = area_with_saved_sounds(vec![sound]);
    let s = &area.sounds[0];
    assert_eq!(
        (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume),
        (2.0, 45.0, 0.0, -9.0)
    );
    assert_eq!(s.present, 0x0F);
}

/// The load never fails (its answer ORed with 1, 0x007C2C28): every saved sound object is made, in the saved order.
#[test]
fn every_saved_sound_object_is_made_in_order() {
    let area = area_with_saved_sounds(vec![sound_named("a"), sound_named("b"), sound_named("c")]);
    let events: Vec<&str> = area.sounds.iter().map(|s| s.event.as_str()).collect();
    assert_eq!(events, ["a", "b", "c"]);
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
