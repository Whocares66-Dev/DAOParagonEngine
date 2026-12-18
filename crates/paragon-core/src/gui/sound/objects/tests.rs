use crate::gui::sound::SoundRequest;
use crate::gui::tests::{action, int, run, s};
use crate::math::Vec3;
use crate::scripting::commands::gui::sound_tests_support::tests::{run_script, sound_world, text};
use crate::scripting::commands::names::{
    ACTIVATE_SOUND_BY_TAG, PLAY_SOUND, PLAY_SOUND_OBJECT, PLAY_SOUND_SET, SET_MUSIC_INTENSITY,
    SET_MUSIC_VOLUME_STATE_BY_TAG, STOP_SOUND, STOP_SOUND_OBJECT,
};
use crate::scripting::machine::Op;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::objects::trigger::{Trigger, TriggerClass};
use crate::world::state::object::ObjectType;

/// A sound object's flags, (Active, playing).
fn flags(world: &crate::world::World, o: u32) -> (bool, bool) {
    let s = world.sound(o).expect("a sound object");
    (s.active, s.playing)
}

/// A sound object's flags set as a script or a load leaves them.
fn set_flags(world: &mut crate::world::World, o: u32, active: bool, playing: bool) {
    let sound = world.sound_mut(o).expect("a sound object");
    (sound.active, sound.playing) = (active, playing);
}

fn play_sound_object() -> Op {
    Op::Action {
        command: PLAY_SOUND_OBJECT,
        args: 1,
    }
}

/// A sound object is handed to `ForScript_PlaySoundObject` (0x0065BD7F): the host is asked to start it, once per
/// call.
#[test]
fn soundobjectplay_0x0065bd40_starts_a_sound_object() {
    let (mut world, _, sound) = sound_world();
    world.sound_set_in_world(sound, true);
    run_script(
        &mut world,
        vec![
            Op::Const(Value::Object(sound)),
            play_sound_object(),
            Op::Const(Value::Object(sound)),
            play_sound_object(),
        ],
    )
    .unwrap();
    assert_eq!(
        world.told::<SoundRequest>(),
        [SoundRequest::StartObject(sound), SoundRequest::StartObject(sound)]
    );
}

fn stop_sound_object() -> Op {
    Op::Action {
        command: STOP_SOUND_OBJECT,
        args: 1,
    }
}

/// The two commands on one sound object each, as (name, op).
const OBJECT_COMMANDS: [(&str, fn() -> Op); 2] = [
    ("SOUNDOBJECTPLAY 0x0065BD40", play_sound_object),
    ("SOUNDOBJECTSTOP 0x0065BD90", stop_sound_object),
];

/// SOUNDOBJECTPLAY (0x0065BD52) and SOUNDOBJECTSTOP (0x0065BDA4): a top cell that is not an object fails the pop
/// (-0x27F): the script fails, nothing plays or stops, and the object's flags are left.
#[test]
fn soundobject_commands_fail_the_script_without_an_object() {
    for (name, op) in OBJECT_COMMANDS {
        let (mut world, _, sound) = sound_world();
        set_flags(&mut world, sound, true, true);
        assert!(
            run_script(&mut world, vec![Op::Const(Value::Int(5)), op()]).is_err(),
            "{name}"
        );
        assert!(run_script(&mut world, vec![text("fire"), op()]).is_err(), "{name}");
        assert!(world.told::<SoundRequest>().is_empty(), "{name}");
        assert_eq!(flags(&world, sound), (true, true), "{name}");
    }
}

/// An id with no object (`GetObjectById` null, 0x0065BD6E and 0x0065BDBE) plays or stops nothing, and the script
/// goes on.
#[test]
fn soundobject_commands_with_no_object_do_nothing() {
    for (name, op) in OBJECT_COMMANDS {
        let (mut world, _, sound) = sound_world();
        let stack = run_script(
            &mut world,
            vec![
                Op::Const(Value::Object(crate::scripting::value::OBJECT_INVALID)),
                op(),
                Op::Const(Value::Object(sound + 1000)),
                op(),
                Op::Const(Value::Int(1)),
            ],
        )
        .unwrap();
        assert_eq!(stack, [Value::Int(1)], "{name}");
        assert!(world.told::<SoundRequest>().is_empty(), "{name}");
    }
}

/// An object that is not a sound object plays or stops nothing: its cast (slot +0x40) answers null (0x0065BD7B,
/// 0x0065BDCB).
#[test]
fn soundobject_commands_on_other_kinds_do_nothing() {
    for (name, op) in OBJECT_COMMANDS {
        let (mut world, area, _) = sound_world();
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let trigger = world.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        let module = world.module();
        let mut ops = Vec::new();
        for o in [creature, placeable, trigger, area, module] {
            ops.push(Op::Const(Value::Object(o)));
            ops.push(op());
        }
        run_script(&mut world, ops).unwrap();
        assert!(world.told::<SoundRequest>().is_empty(), "{name}");
        for o in [creature, placeable, trigger, area, module] {
            assert!(world.sound(o).is_none(), "{name}: {o}: no sound object's flags");
        }
    }
}

/// Both commands answer 0 and push nothing, whether or not something played or stopped (0x0065BD84, 0x0065BDD4):
/// what lay under the argument is left.
#[test]
fn soundobject_commands_push_nothing() {
    for (name, op) in OBJECT_COMMANDS {
        let (mut world, area, sound) = sound_world();
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for o in [sound, creature, crate::scripting::value::OBJECT_INVALID] {
            let ops = vec![Op::Const(Value::Int(9)), Op::Const(Value::Object(o)), op()];
            assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)], "{name}: {o}");
        }
    }
}

/// A new sound has no event instance (0x007C1F10). Play (0x007C20F0) only sets playingAsked inside
/// the eventInstance guard. SetActive(inWorld) (0x007C2090) supplies the instance in the live cases below (and in
/// [`sound_world`]'s sound, which is why this one is made new).
#[test]
fn play_without_an_event_instance_leaves_playing_clear() {
    let (mut world, area, _) = sound_world();
    let sound = world.add(ObjectType::Sound, "new", "new", area, Vec3::ZERO);
    run_script(&mut world, vec![Op::Const(Value::Object(sound)), play_sound_object()]).unwrap();
    assert_eq!(flags(&world, sound), (true, false));
}

/// Stop (0x007C1FF0) has the same guard. Seed the playing flag so a write past that guard is visible.
#[test]
fn stop_without_an_event_instance_preserves_playing() {
    let (mut world, area, _) = sound_world();
    let sound = world.add(ObjectType::Sound, "new", "new", area, Vec3::ZERO);
    set_flags(&mut world, sound, false, true);
    run_script(&mut world, vec![Op::Const(Value::Object(sound)), stop_sound_object()]).unwrap();
    assert_eq!(flags(&world, sound), (false, true));
}

/// The play and the stop leave Active (+0x4A0) as it was: `ForScript_PlaySoundObject` (0x007C20F0) and 0x007C1FF0
/// write the playing flag (+0x4A1) alone.
#[test]
fn soundobject_commands_leave_active_as_it_was() {
    // (name, op, flags before, flags after, flags after on a fresh object, as made).
    let rows: [(&str, fn() -> Op, (bool, bool), (bool, bool), (bool, bool)); 2] = [
        ("play", play_sound_object, (false, false), (false, true), (true, true)),
        ("stop", stop_sound_object, (true, true), (true, false), (true, false)),
    ];
    for (name, op, before, after, after_fresh) in rows {
        let (mut world, _, sound) = sound_world();
        world.sound_set_in_world(sound, true);
        set_flags(&mut world, sound, before.0, before.1);
        run_script(&mut world, vec![Op::Const(Value::Object(sound)), op()]).unwrap();
        assert_eq!(flags(&world, sound), after, "{name}");
        let (mut world, _, sound) = sound_world();
        world.sound_set_in_world(sound, true);
        run_script(&mut world, vec![Op::Const(Value::Object(sound)), op()]).unwrap();
        assert_eq!(flags(&world, sound), after_fresh, "{name}: the Active it was made with");
    }
}

/// A sound object is handed to `ForScript_StopSoundObject` (0x0065BDCF): its playing flag cleared and the host
/// asked to stop its event, once per call.
#[test]
fn soundobjectstop_0x0065bd90_stops_a_sound_object() {
    let (mut world, _, sound) = sound_world();
    world.sound_set_in_world(sound, true);
    set_flags(&mut world, sound, false, true);
    run_script(
        &mut world,
        vec![
            Op::Const(Value::Object(sound)),
            stop_sound_object(),
            Op::Const(Value::Object(sound)),
            stop_sound_object(),
        ],
    )
    .unwrap();
    assert_eq!(flags(&world, sound), (false, false));
    assert_eq!(
        world.told::<SoundRequest>(),
        [SoundRequest::StopObject(sound), SoundRequest::StopObject(sound)]
    );
}

#[test]
fn sounds_kept_on_their_objects_and_queued_for_the_host() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
    world.put_in_area(hero, area);
    let other = world.add(ObjectType::Area, "other", "other", world.module(), Vec3::ZERO);
    let fire = world.add(ObjectType::Sound, "fire", "fire", area, Vec3::new(1.0, 2.0, 3.0));
    world.sound_set_in_world(fire, true);
    world.sound_mut(fire).unwrap().has_instance = true;
    let far = world.add(ObjectType::Sound, "fire", "fire", other, Vec3::ZERO);
    let music = world.add(ObjectType::Trigger, "mus", "mus", area, Vec3::ZERO);
    let plain = world.add(ObjectType::Trigger, "mus", "mus", area, Vec3::ZERO);
    world.insert_part(music, Trigger::made(crate::world::area::MUSIC_REGION));
    run(
        &mut world,
        vec![
            // PlaySound(fire, "amb/fire"); PlaySound(fire, ""); StopSound("amb/fire").
            s("amb/fire"),
            Op::Const(Value::Object(fire)),
            action(PLAY_SOUND, 2),
            s(""),
            Op::Const(Value::Object(fire)),
            action(PLAY_SOUND, 2),
            s("amb/fire"),
            action(STOP_SOUND, 1),
            // ActivateSoundByTag("fire", FALSE) twice: the player's area alone, once.
            int(0),
            s("fire"),
            action(ACTIVATE_SOUND_BY_TAG, 2),
            int(0),
            s("fire"),
            action(ACTIVATE_SOUND_BY_TAG, 2),
            // PlaySoundObject(fire): playing, Active left off.
            Op::Const(Value::Object(fire)),
            action(PLAY_SOUND_OBJECT, 1),
            // SetMusicIntensity(3); SetMusicVolumeStateByTag("mus", 2).
            int(3),
            action(SET_MUSIC_INTENSITY, 1),
            int(2),
            s("mus"),
            action(SET_MUSIC_VOLUME_STATE_BY_TAG, 2),
            // PlaySoundSet(hero, 18, 0.0); on a sound object, nothing.
            Op::Const(Value::Float(0.0)),
            int(18),
            Op::Const(Value::Object(hero)),
            action(PLAY_SOUND_SET, 3),
            Op::Const(Value::Float(0.0)),
            int(18),
            Op::Const(Value::Object(fire)),
            action(PLAY_SOUND_SET, 3),
            Op::Retn,
        ],
    );
    assert_eq!(
        world.told::<crate::gui::sound::SoundRequest>(),
        [
            SoundRequest::Play {
                event: "amb/fire".into(),
                area,
                position: Vec3::new(1.0, 2.0, 3.0)
            },
            SoundRequest::Stop {
                event: "amb/fire".into()
            },
            SoundRequest::StopObject(fire),
            SoundRequest::StartObject(fire),
            // The music region stores the state; no one is inside it, so it asks nothing (0x00799350).
            SoundRequest::MusicIntensity(crate::audio::music_volume_trigger::MusicStateOrder {
                state: 3,
                delay_s: 0.0
            }),
            SoundRequest::SoundSet {
                creature: hero,
                set: String::new(),
                entry: 18,
                probability: 0.0,
                force: false
            },
        ]
    );
    let flags = |id: u32| world.sound(id).cloned().map(|s| (s.active, s.playing));
    assert_eq!(flags(fire), Some((false, true)));
    assert_eq!(flags(far), Some((true, false)), "another area's, as it was made");
    let enter_state = |id: u32| match world.trigger(id).map(|t| &t.class) {
        Some(TriggerClass::MusicVolume(music)) => Some(music.enter_state),
        _ => None,
    };
    assert_eq!((enter_state(music), enter_state(plain)), (Some(2), None));
}

/// The area's load makes each sound object of its own list an object of the area (`CCArea::ReadSoundList`
/// 0x0067DA40, each added by `CCSoundObject::AddToArea` 0x007C3110), so `ActivateSoundByTag` (0x0065D0C0 over
/// `CCArea::ActivateSoundByTag` 0x0067C230, which walks the area's list) finds it under the id it was read with:
/// the `.are`'s ObjectId or a save's. Read Active, a script's FALSE switches it off once and queues the host's
/// stop. Read inactive, the same FALSE is no change (`SetActive` 0x007C2190) and nothing is queued.
#[test]
fn an_areas_sound_objects_are_the_ones_activate_sound_by_tag_reaches() {
    const FILE_ID: u32 = 0x7F00_0010;
    const SAVED_OFF_ID: u32 = 0x7F00_0011;
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
    world.put_in_area(hero, area);
    let sound = |id, active| crate::world::area::SoundObject {
        id: Some(id),
        tag: "amb_fire",
        at: Vec3::new(4.0, 5.0, 0.5),
        turn: crate::math::Quat::IDENTITY,
        active,
    };
    let lit = crate::world::area::add_sound(&mut world, area, sound(FILE_ID, true));
    let off = crate::world::area::add_sound(&mut world, area, sound(SAVED_OFF_ID, false));
    world.set_area_sounds_in_world(area, true);
    world.sound_mut(lit).unwrap().has_instance = true;
    world.sound_mut(off).unwrap().has_instance = true;
    assert_eq!((lit, off), (FILE_ID, SAVED_OFF_ID), "the ids they were read with");
    let flags = |w: &World, id: u32| w.sound(id).cloned().map(|s| (s.active, s.playing));
    assert_eq!(
        flags(&world, lit),
        Some((true, false)),
        "Active as read, the playing flag clear (0x007C1F10)"
    );
    assert_eq!(world.place(lit).unwrap().area, area);
    run(
        &mut world,
        vec![int(0), s("amb_fire"), action(ACTIVATE_SOUND_BY_TAG, 2), Op::Retn],
    );
    assert_eq!(
        world.told::<crate::gui::sound::SoundRequest>(),
        [SoundRequest::StopObject(lit)]
    );
    assert_eq!(
        (flags(&world, lit), flags(&world, off)),
        (Some((false, false)), Some((false, false)))
    );
}

/// A sound object's flags as the audio host and a save read them: Active 1 and playing clear where none is given,
/// as the constructor (0x007C1F10) leaves them; the host reaches a sound object of the area it follows only, not an
/// object of another area or kind under the id.
#[test]
fn a_sound_objects_flags_and_its_object_of_the_area() {
    use crate::world::objects::sound::SoundObjects;
    use bevy_ecs::system::RunSystemOnce;

    let mut world = World::default();
    let area = world.add(ObjectType::Area, "here", "here", world.module(), Vec3::ZERO);
    let other_area = world.add(ObjectType::Area, "there", "there", world.module(), Vec3::ZERO);
    let bare = world.add(ObjectType::Sound, "amb", "", area, Vec3::ZERO);
    let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world
        .ecs_mut()
        .run_system_once(move |mut sounds: SoundObjects| {
            let sound = sounds
                .get_mut(bare, area)
                .expect("the audio host finds this area's sound");
            assert_eq!((sound.active, sound.playing), (true, false));
            assert!(sounds.get_mut(bare, other_area).is_none(), "another area's");
            assert!(sounds.get_mut(creature, area).is_none(), "no sound object");
        })
        .unwrap();
}

/// CCSoundObject::Play (0x007C20F0) and Stop (0x007C1FF0) do nothing before an instance exists.
#[test]
fn play_before_instance_stays_silent() {
    let (mut world, area, sound) = sound_world();
    world.sound_set_in_world(sound, false);
    assert!(!world.sound(sound).unwrap().has_instance);
    set_flags(&mut world, sound, false, true);
    run_script(&mut world, vec![Op::Const(Value::Object(sound)), stop_sound_object()]).unwrap();
    let after_stop = flags(&world, sound);
    set_flags(&mut world, sound, false, false);
    run_script(&mut world, vec![Op::Const(Value::Object(sound)), play_sound_object()]).unwrap();
    world.set_area_sounds_in_world(area, true);
    assert_eq!((after_stop, flags(&world, sound)), ((false, true), (false, false)));
    assert!(world.told::<SoundRequest>().is_empty());
}
