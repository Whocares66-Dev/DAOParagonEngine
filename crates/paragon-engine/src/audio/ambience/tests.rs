use super::Ambience;
use super::object::{Object, ObjectEvent};
use super::reverb::ListenerReverbState;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use paragon_assets::AreaSound;
use paragon_core::audio::sound_object_pannable::Pannable;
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
        instance: None,
        trigger,
        started: false,
        object: None,
        in_world: true,
    }
}

/// A script's `ActivateSoundByTag` changes every matching sound object in the script world — both the area's own
/// sound objects and Type 4 sounds region pannable sound objects (`CCTriggerAudioVolume::SetLocation` 0x0079B7D0 ->
/// `CCSoundObject::AddToArea` 0x007C3110 puts them on the area's object list that `CCArea::ActivateSoundByTag`
/// 0x0067C230 walks) — and the audio host plays and saves each object as its script-world object stands (the writer
/// 0x007C2970 writes Active as it is). The tick's start (`AIUpdate` 0x007C2150 calling `PlaySoundObject`) goes back
/// to the object's playing flag.
#[test]
fn the_areas_own_sound_objects_follow_their_objects_in_the_script_world() {
    use super::playback::play_sounds;
    use crate::scripting::rules::{rules, rules_mut};
    use crate::world::area::{Area, KeptArea, KeptAreas};
    use crate::world::level::ShownArea;
    use paragon_core::world::area::{SoundObject, add_sound};

    let mut app = App::new();
    let ecs = app.world_mut();
    let world = paragon_core::world::World::install(ecs);
    let module = world.module();
    let tag = "tst100ar_audio";
    let area = world.add(
        paragon_core::world::state::object::ObjectType::Area,
        tag,
        tag,
        module,
        paragon_core::math::Vec3::ZERO,
    );
    let mut add = |tag: &str| {
        add_sound(
            world,
            area,
            SoundObject {
                id: None,
                tag,
                at: paragon_core::math::Vec3::ZERO,
                turn: paragon_core::math::Quat::IDENTITY,
                active: true,
            },
        )
    };
    let amb = add("amb");
    let looping = add("loop");
    let region_amb = add("amb");
    let (mixer, mut ambience, mut listener) = looping_object();
    ambience.objects.insert(0, object("amb", None));
    ambience.objects.push(object("amb", Some(3)));
    ambience.area = tag.into();
    assert!(!ambience.link_objects(area, "another_area", &[amb, looping, region_amb]));
    assert!(
        !ambience.link_objects(area, tag, &[]),
        "not before the area's load made them"
    );

    let mut kept = KeptAreas::default();
    kept.0.insert(
        area,
        KeptArea {
            area: Area {
                tag: "TST100AR_AUDIO".into(),
                ..default()
            },
            outlines: vec![],
            sounds: vec![amb, looping, region_amb],
        },
    );
    // ActivateSoundByTag("amb", FALSE) before the listener is placed: switches off both own and region sounds.
    world.sound_mut(amb).unwrap().active = false;
    world.sound_mut(region_amb).unwrap().active = false;
    listener.placed = false;
    ecs.insert_resource(kept);
    ecs.insert_resource(ShownArea(Some(area)));
    ecs.insert_resource(mixer);
    ecs.insert_resource(ambience);
    ecs.insert_resource(listener);
    ecs.init_resource::<Time>();
    ecs.insert_resource(State::new(paragon_core::gui::GameMode::Explore));
    ecs.run_system_once(play_sounds).unwrap();
    let ambience = ecs.resource::<Ambience>();
    let (own, regions) = ambience.saved("TST100AR_AUDIO").expect("the area's");
    assert!(!own[0].active, "the own object a script switched off");
    assert_eq!(
        (regions[0].0, regions[0].1[0].active, regions[0].1[0].id),
        (3, false, region_amb),
        "the region object a script switched off follows its script-world object"
    );
    assert!(ambience.saved("another_area").is_none());
    assert!(rules(ecs).sound(amb).unwrap().in_world);
    assert!(rules(ecs).sound(region_amb).unwrap().in_world);
    assert!(!rules(ecs).sound(looping).unwrap().playing);

    // No event resolved for amb. SetActive stores Active without a start.
    assert_eq!(rules_mut(ecs).sound_mut(amb).unwrap().set_active(true), None);
    ecs.resource_mut::<super::Listener>().placed = true;
    ecs.run_system_once(play_sounds).unwrap();
    let sound = rules(ecs).sound(amb).unwrap();
    assert!(sound.active && !sound.playing);
    assert!(
        rules(ecs).sound(looping).unwrap().playing,
        "the tick reports a real start"
    );
    let instance = ecs.resource::<Ambience>().objects[1].instance.unwrap();
    ecs.run_system_once(play_sounds).unwrap();
    assert_eq!(ecs.resource::<Ambience>().objects[1].instance, Some(instance));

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

// Resolve 0x005BA530 rejects the music category outside the cutscene group, the area objects' as well
// (`CCSoundObject::CreateEventInstance` 0x007C23D0).
#[test]
fn ambient_rejects_theme_music() {
    use super::playback::area_event;
    use crate::audio::creature_sound::resolve_event;
    use crate::audio::mixer::tests::{event_named, test_mixer};
    use std::sync::Arc;

    let mixer = test_mixer();
    let path = "music/main_theme/track";
    let mut event = event_named(path, &[]);
    Arc::make_mut(&mut event.fev).events[0].event.category = "music".into();
    mixer.bank.cache_test_project("music", event.fev);
    assert!(area_event(path, |p| resolve_event(&mixer, p, "ambience")).is_none());
}

/// An active looping object of the area's own list (object 42) whose event rolls off at 10 m, the listener placed at it.
fn looping_object() -> (crate::audio::mixer::Mixer, Ambience, crate::audio::mixer::Listener) {
    use paragon_core::audio::event::{MODE_3D, MODE_CUSTOM_ROLLOFF};
    let mixer = crate::audio::mixer::tests::test_mixer();
    crate::audio::mixer::tests::cache_test_sound(&mixer);
    let mut event = mixer.bank.event("fixture/loop").unwrap();
    std::sync::Arc::make_mut(&mut event.fev).events[0].event.mode = MODE_3D | MODE_CUSTOM_ROLLOFF;
    let mut o = object("loop", None);
    o.object = Some(42);
    o.sound.event = event.asked.clone();
    o.event = Some(ObjectEvent::new(event, &o.sound, false));
    let ambience = Ambience {
        objects: vec![o],
        ..Default::default()
    };
    let listener = crate::audio::mixer::Listener {
        placed: true,
        ..Default::default()
    };
    (mixer, ambience, listener)
}

pub(super) fn tick(
    ambience: &mut Ambience,
    mixer: &mut crate::audio::mixer::Mixer,
    listener: &crate::audio::mixer::Listener,
) {
    let mut random = paragon_core::random::Randoms::default();
    let mut region_at_listener = None;
    for o in &mut ambience.objects {
        super::playback::play(
            o,
            &mut random,
            mixer,
            listener,
            0.016,
            paragon_core::gui::GameMode::Explore,
            &mut region_at_listener,
        );
    }
}

/// `CCSoundObject::AIUpdate` (0x007C2150) tests the playing flag `Play` (0x007C20F0) set, never the listener's
/// distance: walking out of the event's range and back neither stops nor starts it again.
#[test]
fn ambient_boundary_does_not_retrigger() {
    let (mut mixer, mut ambience, mut listener) = looping_object();
    tick(&mut ambience, &mut mixer, &listener);
    let first = ambience.objects[0].instance.unwrap();
    for distance in [11.0, 0.0, 11.0, 0.0] {
        listener.at = Vec3::Y * distance;
        tick(&mut ambience, &mut mixer, &listener);
    }
    assert_eq!(ambience.objects[0].instance, Some(first));
    assert!(!mixer.is_stopping(first));
}

/// `CCSoundObject::Play` (0x007C20F0) calls `Start` on every explicit request, the playing flag set or not: a one-shot
/// played to its end plays again.
#[test]
fn replay_finished_sound_object() {
    let (mut mixer, mut ambience, listener) = looping_object();
    let o = &mut ambience.objects[0];
    let event = crate::audio::mixer::tests::event_named("fixture/time", &["Time"]);
    o.event = Some(ObjectEvent::new(event, &o.sound, false));
    tick(&mut ambience, &mut mixer, &listener);
    let first = ambience.objects[0].instance.unwrap();
    mixer.finish_timed_event(&listener);
    assert!(!mixer.alive(first));
    ambience.play(42, &mut mixer, &listener);
    assert!(mixer.alive(ambience.objects[0].instance.unwrap()));
}

/// `CContent_FMOD::LoadEvent` (0x005C3390) and `SoundEventInstance::Resolve` (0x005BA530) come before the object's own
/// fields (`CCSoundObject::CreateEventInstance` 0x007C23D0), which replace the fades as they are and scale the maximum;
/// the instance keeps that maximum (+0x10) for `UpdatePlaybackLimits` (0x005BBFF0).
#[test]
fn object_overrides_survive_registration() {
    let (mut mixer, mut ambience, listener) = looping_object();
    let o = &mut ambience.objects[0];
    let mut event = o.event.take().unwrap().source;
    let e = &mut std::sync::Arc::make_mut(&mut event.fev).events[0].event;
    e.properties.push(paragon_formats::fev::Property {
        name: paragon_core::audio::playback_limits::USE_MAX_PLAYBACKS_FIX.into(),
        value: paragon_formats::fev::PropertyValue::Integer(1),
    });
    let max = event.effective_max_distance();
    o.sound.max_distance_mult = 2.0;
    o.sound.fade_in_ms = 5;
    o.sound.fade_out_ms = 0;
    o.event = Some(ObjectEvent::new(event, &o.sound, false));
    tick(&mut ambience, &mut mixer, &listener);
    let id = ambience.objects[0].instance.unwrap();
    assert_eq!(mixer.registered_fades_and_limit(id), (0.005, 0.0, max * 2.0));
}

/// UpdateSound (0x005D54B0) enters and leaves regions (0x00682020) before the renderer advances
/// fades (0x005BD880 → 0x005C19A0 → 0x005C09A0). A point takes the smallest region (0x0067DCB0)
/// even when the listener hears the most recently entered one (0x0079B3D0, 0x0079AB70).
#[test]
fn live_reverb_matches_area_reverb() {
    use super::reverb::{area_reverb_preset_at, listener_reverb};
    use crate::audio::mixer::Listener;
    use crate::world::level::AreaToShow;
    use paragon_formats::save::{SavedArea, SavedTrigger};

    let region = |name: &str, left, right, kind| SavedTrigger {
        tag: Some(name.into()),
        position: Some([0.0; 3]),
        orientation: Some([0.0, 0.0, 0.0, 1.0]),
        active: Some(true),
        trigger_type: Some(kind),
        geometry: vec![[left, 0.0, 0.0], [right, 0.0, 0.0], [right, 2.0, 0.0], [left, 2.0, 0.0]],
        reverb: Some(name.into()),
        ..Default::default()
    };
    let saved = SavedArea {
        whole: true,
        triggers: vec![region("hall", 0.0, 3.0, 3), region("cave", 1.0, 5.0, 4)],
        ..Default::default()
    };
    let mut area = crate::world::area::Area {
        reverb_preset: "outside".into(),
        ..Default::default()
    };
    crate::save::savegame::area_overlay::overlay_area(&mut area, &saved, 1);
    assert_eq!(area_reverb_preset_at(&area, Vec2::new(2.0, 1.0)), "hall");
    let mut time = Time::<crate::frame::Frame>::default();
    time.advance_by(std::time::Duration::from_millis(165));
    let mut app = App::new();
    app.insert_resource(AreaToShow(Some(area)))
        .insert_resource(time)
        .init_resource::<Listener>()
        .init_resource::<ListenerReverbState>()
        .add_systems(PostUpdate, listener_reverb);
    for (x, name) in [
        (2.0, "cave"),
        (4.0, "cave"),
        (6.0, "outside"),
        (2.0, "cave"),
        (6.0, "outside"),
    ] {
        app.world_mut().resource_mut::<Listener>().at = Vec3::new(x, 1.0, 0.0);
        app.update();
        let groups = &app.world().resource::<ListenerReverbState>().groups;
        assert_eq!(groups.name(1), name);
        assert_eq!(groups.fade_progress(1), Some(0.5), "half of the 330 ms fade at x={x}");
    }
}

/// A listener outside the original 10 m reach but within the doubled reach moves the
/// playing region voice. Entering the region then updates only the position.
#[test]
fn pannable_uses_the_same_scaled_range_as_the_playing_voice() {
    use super::object::Region;
    use paragon_core::math::{Vec2 as Point, Vec3 as Position};

    let (mut mixer, mut ambience, mut listener) = looping_object();
    mixer.mode = paragon_core::gui::GameMode::Explore;
    let o = &mut ambience.objects[0];
    o.trigger = Some(0);
    let outline = vec![
        Point::new(-1., -1.),
        Point::new(1., -1.),
        Point::new(1., 1.),
        Point::new(-1., 1.),
    ];
    o.region = Some(std::sync::Arc::new(Region {
        at: Position::ZERO,
        corners: outline.iter().map(|p| Position::new(p.x, p.y, 0.)).collect(),
        outline,
        radius: 6.0,
    }));
    let event = o.event.take().unwrap().source;
    o.sound.max_distance_mult = 2.0;
    o.sound.cone_volume = -60.0;
    o.event = Some(ObjectEvent::new(event, &o.sound, true));
    listener.at = Vec3::X * 27.0;
    tick(&mut ambience, &mut mixer, &listener);
    assert_eq!(ambience.objects[0].heard, Vec3::ZERO);
    let id = ambience.objects[0].instance.unwrap();
    for (distance, expected) in [(19.0, Vec3::X), (0.5, Vec3::X * 0.5)] {
        listener.at = Vec3::X * distance;
        tick(&mut ambience, &mut mixer, &listener);
        assert_eq!(ambience.objects[0].instance, Some(id));
        let mut heard = None;
        mixer.each_spatial(&default(), |s, _, _| {
            heard = Some((s.at, s.max, s.cone.direction, s.cone.outside_volume));
        });
        assert_eq!(heard, Some((expected, 20.0, Position::X, 1.0)));
    }
}

/// `CContent_FMOD::GetEventProperties` (0x005BE8E0): a 2-D FEV event (lacking `MODE_3D`) placed on an area sound
/// object must not be forced into spatial attenuation or occlusion.
#[test]
fn non_3d_sound_object_is_not_spatialized() {
    let (mut mixer, mut ambience, listener) = looping_object();
    let o = &mut ambience.objects[0];
    let mut event = o.event.take().unwrap().source;
    std::sync::Arc::make_mut(&mut event.fev).events[0].event.mode = 0;
    o.event = Some(ObjectEvent::new(event, &o.sound, false));
    tick(&mut ambience, &mut mixer, &listener);
    let id = ambience.objects[0].instance.expect("2-D sound object starts");
    assert_eq!(mixer.place_and_preset(id).expect("alive").0, None);
    let mut spatial_count = 0usize;
    mixer.each_spatial(&default(), |_, _, _| spatial_count += 1);
    assert_eq!(spatial_count, 0);
}
