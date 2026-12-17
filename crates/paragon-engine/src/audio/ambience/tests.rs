use super::Ambience;
use super::object::Object;
use super::reverb::ListenerReverbState;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use paragon_assets::AreaSound;
use paragon_core::audio::reverb_regions::{AreaReverb, ReverbRegion, ReverbRegionKind};
use paragon_core::audio::sound_object_pannable::Pannable;
use paragon_core::math::Vec2 as CoreVec2;
use paragon_core::world::objects::sound::SoundObjects;

#[test]
fn highway_wind_prefers_authored_event_and_falls_back_only_to_global_wind() {
    use super::playback::area_event;
    let wind = "generic_ambience/ext_air_tones_wind/amb_ext_airtone2_lp";
    let global = "global_amb_glo/exterior_air_wind/amb_ext_airtone2_lp";
    assert_eq!(area_event(wind, |path| Some(path.to_owned())).as_deref(), Some(wind));
    let bank = |path: &str| (path == global).then_some(42);
    assert_eq!(area_event(wind, bank), Some(42));
    assert_eq!(area_event(wind, |_| None::<u32>), None);
    assert_eq!(area_event("other/ext_air_tones_wind/amb_ext_airtone2_lp", bank), None);
    let unknown = "generic_ambience/ext_air_tones_wind/unrelated";
    assert_eq!(area_event(unknown, |path| (path != unknown).then_some(1)), None);
}

#[test]
fn listener_reverb_matches_core_when_regions_overlap_and_cross_in_one_step() {
    let region = |id, preset: &str, x| ReverbRegion {
        id,
        kind: ReverbRegionKind::Reverb,
        preset: preset.into(),
        outline: [(x, 0.0), (x + 2.0, 0.0), (x + 2.0, 2.0), (x, 2.0)]
            .map(|(x, y)| CoreVec2::new(x, y))
            .to_vec(),
    };
    let regions = vec![region(0, "hall", 0.0), region(2, "cave", 1.0), region(3, "room", 2.0)];
    let mut core = AreaReverb::new("outside", regions.clone());
    let mut expected = Default::default();
    core.make_current(&mut expected);
    let mut state = ListenerReverbState {
        groups: expected.clone(),
        own: "outside".into(),
        holding: vec![false; regions.len()],
        regions,
        ..Default::default()
    };
    for x in [0.5, 1.5, 2.5, 2.5, 4.5, 3.5, 0.5, -0.5] {
        let point = CoreVec2::new(x, 1.0);
        core.update_at_listener(point, &mut expected);
        state.update_at_listener(point);
        assert_eq!(state.groups, expected, "listener at x={x}");
        expected.update_fade(0.1);
        state.groups.update_fade(0.1);
    }
}

pub(super) fn object(tag: &str, trigger: Option<usize>) -> Object {
    Object {
        sound: AreaSound {
            tag: tag.into(),
            active: true,
            ..Default::default()
        },
        event: None,
        region: None,
        pannable: Pannable::default(),
        heard: Vec3::ZERO,
        direction: Vec3::NEG_Y,
        reverb: String::new(),
        voices: Vec::new(),
        trigger,
        started: false,
        object: None,
        in_world: true,
    }
}

/// A script's `ActivateSoundByTag` changes the area's own sound object in the script world (core's command over
/// `CCArea::ActivateSoundByTag` 0x0067C230, which walks the area's list), and the audio host plays and saves the
/// object as that object stands (the writer 0x007C2970 writes Active as it is): one object, not two. A sounds
/// region's object of the same tag is not on the area's list (0x0079A620 never adds it) and is left on. The tick's
/// start (`AIUpdate` 0x007C2150 calling `PlaySoundObject`) goes back to the object's playing flag.
#[test]
fn the_areas_own_sound_objects_follow_their_objects_in_the_script_world() {
    let mut world = paragon_core::world::World::default();
    let module = world.module();
    let area = world.add(
        paragon_core::world::state::object::ObjectType::Area,
        "tst100ar_audio",
        "tst100ar_audio",
        module,
        paragon_core::math::Vec3::ZERO,
    );
    let amb = paragon_core::world::area::add_sound(
        &mut world,
        area,
        paragon_core::world::area::SoundObject {
            id: None,
            tag: "amb",
            at: paragon_core::math::Vec3::ZERO,
            turn: paragon_core::math::Quat::IDENTITY,
            active: true,
        },
    );
    let mut ambience = Ambience {
        objects: vec![object("amb", None), object("amb", Some(3))],
        playing: 0,
        area: "tst100ar_audio".into(),
        linked: None,
    };
    assert!(
        !ambience.link(&mut world, area, "another_area", &[amb]),
        "another area's objects"
    );
    assert!(
        !ambience.link(&mut world, area, "TST100AR_AUDIO", &[]),
        "not before the area's load made them"
    );
    assert!(ambience.link(&mut world, area, "TST100AR_AUDIO", &[amb]));
    assert!(
        world.sound(amb).unwrap().in_world,
        "the link puts the area's objects in the world"
    );
    // ActivateSoundByTag("amb", FALSE), as core keeps it on the object.
    world.sound_mut(amb).unwrap().active = false;
    ambience.follow(&mut world);
    let (own, regions) = ambience.saved("TST100AR_AUDIO").expect("the area's");
    assert!(!own[0].active, "the object a script switched off");
    assert_eq!((regions[0].0, regions[0].1[0].active), (3, true));
    assert!(ambience.saved("another_area").is_none());
    // No event resolved (CreateEventInstance 0x007C23D0). SetActive stores Active without a start.
    assert_eq!(world.sound_mut(amb).unwrap().set_active(true), None);
    ambience.follow(&mut world);
    assert!(ambience.objects[1].sound.active && !ambience.objects[1].started);
    ambience.give_back(&mut world);
    let sound = world.sound(amb).cloned().unwrap();
    assert_eq!((sound.active, sound.playing), (true, false));
    // Exercise the parallel system's component access against the same core-created objects.
    let mut app = App::new();
    crate::scripting::rules::rules_into(app.world_mut(), world);
    app.world_mut()
        .run_system_once(move |mut sounds: SoundObjects| {
            assert!(sounds.get_mut(amb, module).is_none(), "another area's sound is refused");
            sounds.set_in_world(module, false);
            assert!(sounds.get_mut(amb, area).unwrap().in_world, "a non-area is ignored");
            sounds.set_in_world(area, false);
            {
                let sound = sounds.get_mut(amb, area).unwrap();
                assert!(!sound.in_world && !sound.playing && sound.active);
            }
            sounds.set_in_world(area, true);
            let sound = sounds.get_mut(amb, area).unwrap();
            assert!(sound.in_world && !sound.playing && sound.active);
        })
        .unwrap();
}

/// Placed sound objects derive their cone forward axis from the Y-axis of their GFF quaternion (`CCObject::ReadFields`
/// `placementRotation.GetYAxis()`, 0x005BF660), while invalid/zero quaternions fall back to `(0, -1, 0)`.
#[test]
fn sound_forward_extracts_quaternion_y_axis_and_falls_back_on_zero() {
    use super::object::sound_forward;

    assert!((sound_forward([0.0, 0.0, 0.0, 1.0]) - Vec3::Y).length() < 1e-5);
    let q_left = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    assert!((sound_forward(q_left.to_array()) - Vec3::NEG_X).length() < 1e-5);
    assert_eq!(sound_forward([0.0, 0.0, 0.0, 0.0]), Vec3::NEG_Y);
}
