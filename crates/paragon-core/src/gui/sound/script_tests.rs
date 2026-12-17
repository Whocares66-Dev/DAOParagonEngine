use super::SoundRequest;
use crate::gui::tests::{action, run, s};
use crate::math::Vec3;
use crate::scripting::commands::gui::sound_tests_support::tests::{
    creature_world, run_script, sound_set, sound_world, stop_sound, text,
};
use crate::scripting::commands::names::{PLAY_SOUND, PLAY_SOUND_SET, SET_MUSIC_INTENSITY, SET_SOUND_SET};
use crate::scripting::machine::Op;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::state::object::ObjectType;

fn set_music_intensity() -> Op {
    Op::Action {
        command: SET_MUSIC_INTENSITY,
        args: 1,
    }
}

/// MUSIC_SETINTENSITY (0x0065D070): a top cell that is not an int fails the pop (0x0065D082, -0x27F): the script
/// fails and the music is not asked anything.
#[test]
fn music_setintensity_0x0065d070_fails_the_script_without_an_int() {
    let mut world = World::default();
    assert!(run_script(&mut world, vec![text("3"), set_music_intensity()]).is_err());
    assert!(run_script(&mut world, vec![Op::Const(Value::Float(3.0)), set_music_intensity()]).is_err());
    assert!(run_script(&mut world, vec![Op::Const(Value::Object(1)), set_music_intensity()]).is_err());
    assert!(world.told::<SoundRequest>().is_empty());
}

/// The int becomes the state as a float (`FILD` at 0x0065D0A5, stored at +0x8C by 0x005B6CD0) as it is: no clamp, 0
/// and negatives kept.
#[test]
fn music_setintensity_0x0065d070_hands_the_int_on_as_a_float_unclamped() {
    for n in [3, 0, -2, 100] {
        let mut world = World::default();
        run_script(&mut world, vec![Op::Const(Value::Int(n)), set_music_intensity()]).unwrap();
        assert_eq!(
            world.told::<SoundRequest>(),
            [SoundRequest::MusicIntensity(
                crate::audio::music_volume_trigger::MusicStateOrder { state: n, delay_s: 0.0 }
            )],
            "{n}"
        );
    }
}

/// The state goes with a transition of 0 (`FLDZ` at 0x0065D09C into +0x88): the request is the state alone, and
/// only the state; no other music request (a region's state, with its delay) is made.
#[test]
fn music_setintensity_0x0065d070_asks_the_state_with_no_delay() {
    let mut world = World::default();
    run_script(&mut world, vec![Op::Const(Value::Int(2)), set_music_intensity()]).unwrap();
    assert!(
        matches!(world.told::<SoundRequest>().as_slice(), [SoundRequest::MusicIntensity(s)] if s.state == 2 && s.delay_s == 0.0)
    );
}

/// Each call writes the state again (0x005B6CD0 overwrites +0x88 and +0x8C): one request per call, in the script's
/// order, so the host applying them in order leaves the last.
#[test]
fn music_setintensity_0x0065d070_each_call_writes_again_the_last_winning() {
    let mut world = World::default();
    run_script(
        &mut world,
        vec![
            Op::Const(Value::Int(1)),
            set_music_intensity(),
            Op::Const(Value::Int(4)),
            set_music_intensity(),
            Op::Const(Value::Int(1)),
            set_music_intensity(),
        ],
    )
    .unwrap();
    assert_eq!(
        world.told::<SoundRequest>(),
        [
            SoundRequest::MusicIntensity(crate::audio::music_volume_trigger::MusicStateOrder {
                state: 1,
                delay_s: 0.0
            }),
            SoundRequest::MusicIntensity(crate::audio::music_volume_trigger::MusicStateOrder {
                state: 4,
                delay_s: 0.0
            }),
            SoundRequest::MusicIntensity(crate::audio::music_volume_trigger::MusicStateOrder {
                state: 1,
                delay_s: 0.0
            }),
        ]
    );
}

/// The command answers 0 and pushes nothing (0x0065D0B1): what lay under its argument is left as it was.
#[test]
fn music_setintensity_0x0065d070_pushes_nothing() {
    let mut world = World::default();
    let stack = run_script(
        &mut world,
        vec![
            Op::Const(Value::Int(9)),
            Op::Const(Value::Int(3)),
            set_music_intensity(),
        ],
    )
    .unwrap();
    assert_eq!(stack, [Value::Int(9)]);
}

fn play_sound() -> Op {
    Op::Action {
        command: PLAY_SOUND,
        args: 2,
    }
}

/// PLAYSOUND (0x0065CEB0) run on `o` with `event`: the event pushed first, the object last (popped first).
fn play_on(o: u32, event: &str) -> Vec<Op> {
    vec![text(event), Op::Const(Value::Object(o)), play_sound()]
}

/// PLAYSOUND (0x0065CEB0) pops the object first: a top cell that is not an object fails the script (0x0065CF0B,
/// -0x27F) and nothing plays.
#[test]
fn playsound_0x0065ceb0_fails_the_script_without_an_object() {
    let (mut world, _, _) = sound_world();
    let ops = vec![text("amb/fire"), Op::Const(Value::Int(5)), play_sound()];
    assert!(run_script(&mut world, ops).is_err());
    // The string on top where the object should be: the object pop is what fails.
    let (mut world, _, sound) = sound_world();
    let ops = vec![Op::Const(Value::Object(sound)), text("amb/fire"), play_sound()];
    assert!(run_script(&mut world, ops).is_err());
    assert!(world.told::<SoundRequest>().is_empty());
}

/// The string is popped second: a cell under the object that is not a string fails the script (0x0065CF32, -0x27F).
#[test]
fn playsound_0x0065ceb0_fails_the_script_without_a_string() {
    let (mut world, _, sound) = sound_world();
    let ops = vec![Op::Const(Value::Int(5)), Op::Const(Value::Object(sound)), play_sound()];
    assert!(run_script(&mut world, ops).is_err());
    assert!(world.told::<SoundRequest>().is_empty());
}

/// An id `GetObjectById` (0x005D5BE0) answers null for plays nothing (0x0065CF5E), and the script goes on: an
/// invalid or unknown id, an area, the module, the party (none of them a CCObject).
#[test]
fn playsound_0x0065ceb0_no_object_plays_nothing() {
    let (mut world, area, sound) = sound_world();
    let module = world.module();
    let party = world.party();
    let mut ops = Vec::new();
    for o in [
        crate::scripting::value::OBJECT_INVALID,
        sound + 1000,
        area,
        module,
        party,
    ] {
        ops.extend(play_on(o, "amb/fire"));
    }
    ops.push(Op::Const(Value::Int(1)));
    let stack = run_script(&mut world, ops).unwrap();
    assert_eq!(stack, [Value::Int(1)]);
    assert!(world.told::<SoundRequest>().is_empty());
}

/// The event plays at the object's position as it is at the call (+0x120..+0x128, 0x0065CF60), in its area: moving
/// the object after does not move the request.
#[test]
fn playsound_0x0065ceb0_plays_at_the_objects_place_at_the_call() {
    let (mut world, area, _) = sound_world();
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 2.0, 3.0));
    run_script(&mut world, play_on(c, "amb/fire")).unwrap();
    world.place_mut(c).unwrap().position = Vec3::new(7.0, 8.0, 9.0);
    assert_eq!(
        world.told::<SoundRequest>(),
        [SoundRequest::Play {
            event: "amb/fire".into(),
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
        }]
    );
}

/// The path goes on as it was popped (not trimmed, not lowered), one play per call in order.
#[test]
fn playsound_0x0065ceb0_hands_the_path_on_as_it_is_once_per_call() {
    let (mut world, area, sound) = sound_world();
    let mut ops = play_on(sound, " AMB/Fire\t");
    ops.extend(play_on(sound, "b"));
    ops.extend(play_on(sound, " AMB/Fire\t"));
    run_script(&mut world, ops).unwrap();
    let play = |event: &str| SoundRequest::Play {
        event: event.into(),
        area,
        position: Vec3::ZERO,
    };
    assert_eq!(
        world.told::<SoundRequest>(),
        [play(" AMB/Fire\t"), play("b"), play(" AMB/Fire\t")]
    );
}

/// An empty path plays nothing: `ForScript_PlaySound` returns before it makes an instance (0x005BC819). The command
/// still succeeds; a blank path is not empty and plays.
#[test]
fn playsound_0x0065ceb0_empty_path_plays_nothing() {
    let (mut world, area, sound) = sound_world();
    let mut ops = play_on(sound, "");
    ops.push(Op::Const(Value::Int(1)));
    let stack = run_script(&mut world, ops).unwrap();
    assert_eq!(stack, [Value::Int(1)]);
    assert!(world.told::<SoundRequest>().is_empty());
    run_script(&mut world, play_on(sound, " ")).unwrap();
    assert_eq!(
        world.told::<SoundRequest>(),
        [SoundRequest::Play {
            event: " ".into(),
            area,
            position: Vec3::ZERO,
        }]
    );
}

/// Every CCObject plays, whatever its kind: the command tests nothing past `GetObjectById`.
#[test]
fn playsound_0x0065ceb0_any_ccobject_plays() {
    let (mut world, area, sound) = sound_world();
    let kinds = [
        ObjectType::Creature,
        ObjectType::Placeable,
        ObjectType::Trigger,
        ObjectType::Waypoint,
    ];
    let mut objects = vec![sound];
    for k in kinds {
        objects.push(world.add(k, "o", "o", area, Vec3::ZERO));
    }
    let ops = objects.iter().flat_map(|&o| play_on(o, "e")).collect();
    run_script(&mut world, ops).unwrap();
    assert_eq!(world.told::<SoundRequest>().len(), objects.len());
}

/// The command answers 0 and pushes nothing (0x0065CFA9): what lay under its arguments is left, played or not.
#[test]
fn playsound_0x0065ceb0_pushes_nothing() {
    let (mut world, area, sound) = sound_world();
    for o in [sound, area, crate::scripting::value::OBJECT_INVALID] {
        let mut ops = vec![Op::Const(Value::Int(9))];
        ops.extend(play_on(o, "e"));
        assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)], "{o}");
    }
}

/// PLAYSOUNDSET (0x006624C0) with its three arguments: the probability pushed first, then the entry, the object
/// last (popped first).
fn sound_set_on(o: u32, entry: i32, probability: f32) -> Vec<Op> {
    vec![
        Op::Const(Value::Float(probability)),
        Op::Const(Value::Int(entry)),
        Op::Const(Value::Object(o)),
        Op::Action {
            command: PLAY_SOUND_SET,
            args: 3,
        },
    ]
}

/// The object is popped first (0x0066251A), the entry second (0x00662549), the probability third (0x00662564):
/// each lands in its own field, and the cell under the three is left.
#[test]
fn playsoundset_0x006624c0_pops_object_then_entry_then_probability() {
    let (mut world, _, c) = creature_world();
    let mut ops = vec![Op::Const(Value::Int(9))];
    ops.extend(sound_set_on(c, 4, 0.25));
    assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)]);
    assert_eq!(world.told::<SoundRequest>(), [sound_set(c, 4, 0.25)]);
}

/// `GetCreatureById` (0x005D58C0) answers only a creature: any other kind, an unknown or invalid id, an area or the
/// module requests nothing (`JZ` at 0x00662581), and the script goes on.
#[test]
fn playsoundset_0x006624c0_only_a_creature_plays() {
    let (mut world, area, c) = creature_world();
    let module = world.module();
    let mut others = vec![crate::scripting::value::OBJECT_INVALID, c + 1000, area, module];
    for k in [
        ObjectType::Placeable,
        ObjectType::Sound,
        ObjectType::Trigger,
        ObjectType::Waypoint,
    ] {
        others.push(world.add(k, "o", "o", area, Vec3::ZERO));
    }
    let mut ops: Vec<Op> = others.iter().flat_map(|&o| sound_set_on(o, 4, 0.5)).collect();
    ops.push(Op::Const(Value::Int(1)));
    assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(1)]);
    assert!(world.told::<SoundRequest>().is_empty());
}

/// A creature asks the backend (0x006B5740) once per call with force 0 (`PUSH 0x0` at 0x006625C6) and the
/// probability as popped, unclamped.
#[test]
fn playsoundset_0x006624c0_asks_the_backend_once_per_call_unforced_unclamped() {
    let (mut world, _, c) = creature_world();
    let mut ops = sound_set_on(c, 1, 2.5);
    ops.extend(sound_set_on(c, 1, -1.0));
    ops.extend(sound_set_on(c, 1, 2.5));
    run_script(&mut world, ops).unwrap();
    assert_eq!(
        world.told::<SoundRequest>(),
        [sound_set(c, 1, 2.5), sound_set(c, 1, -1.0), sound_set(c, 1, 2.5)]
    );
}

/// The entry goes on unchecked (0x006625C9): a negative or large one is requested as it is.
#[test]
fn playsoundset_0x006624c0_hands_the_entry_on_unchecked() {
    let (mut world, _, c) = creature_world();
    let mut ops = sound_set_on(c, -3, 0.0);
    ops.extend(sound_set_on(c, 1000, 0.0));
    run_script(&mut world, ops).unwrap();
    assert_eq!(
        world.told::<SoundRequest>(),
        [sound_set(c, -3, 0.0), sound_set(c, 1000, 0.0)]
    );
}

/// The command answers 0 and pushes nothing (0x006625E9), whether a line was asked or not.
#[test]
fn playsoundset_0x006624c0_pushes_nothing() {
    let (mut world, area, c) = creature_world();
    for o in [c, area, crate::scripting::value::OBJECT_INVALID] {
        let mut ops = vec![Op::Const(Value::Int(9))];
        ops.extend(sound_set_on(o, 4, 0.5));
        assert_eq!(run_script(&mut world, ops).unwrap(), [Value::Int(9)], "{o}");
    }
}

/// STOPSOUND (0x00651190) pops its one string (0x006511DA) and asks the backend to stop that event (0x00651203).
#[test]
fn stopsound_0x00651190_pops_the_event_and_asks_its_stop() {
    let mut world = World::default();
    let stack = run_script(&mut world, vec![text("amb/fire"), stop_sound()]).unwrap();
    assert!(stack.is_empty());
    assert_eq!(
        world.told::<SoundRequest>(),
        [SoundRequest::Stop {
            event: "amb/fire".into()
        }]
    );
}

/// The string goes to the backend as it was popped: not trimmed, not lowered, the empty one too (0x006511FB).
#[test]
fn stopsound_0x00651190_hands_the_string_on_as_it_is() {
    let mut world = World::default();
    run_script(
        &mut world,
        vec![text(" AMB/Fire\t"), stop_sound(), text(""), stop_sound()],
    )
    .unwrap();
    assert_eq!(
        world.told::<SoundRequest>(),
        [
            SoundRequest::Stop {
                event: " AMB/Fire\t".into()
            },
            SoundRequest::Stop { event: String::new() },
        ]
    );
}

/// A top cell that is not a string fails the pop (0x006511E5): nothing is stopped and the script fails (-0x27F).
#[test]
fn stopsound_0x00651190_fails_the_script_without_a_string() {
    let mut world = World::default();
    assert!(run_script(&mut world, vec![Op::Const(Value::Int(5)), stop_sound()]).is_err());
    assert!(world.told::<SoundRequest>().is_empty());
    let mut world = World::default();
    assert!(run_script(&mut world, vec![Op::Const(Value::Float(1.0)), stop_sound()]).is_err());
    assert!(world.told::<SoundRequest>().is_empty());
}

/// The command answers 0 and pushes nothing (0x00651219): what lay under its argument is left as it was.
#[test]
fn stopsound_0x00651190_pushes_nothing() {
    let mut world = World::default();
    let stack = run_script(&mut world, vec![Op::Const(Value::Int(9)), text("a"), stop_sound()]).unwrap();
    assert_eq!(stack, [Value::Int(9)]);
}

#[test]
fn set_sound_set_gives_a_creature_its_set_and_default_and_a_save_only_its_set() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    // The template load: both (0x006C06F0).
    crate::world::creature::set_sound_set::load_sound_set(&mut world, hero, "ss_pc_default");
    assert_eq!(
        crate::world::creature::set_sound_set::sound_set(&world, hero),
        "ss_pc_default"
    );
    // SetSoundSet(oCreature, sSoundSet): the object popped first, the name as given, set and default.
    let set = |o: u32, name: &str| vec![s(name), Op::Const(Value::Object(o)), action(SET_SOUND_SET, 2), Op::Retn];
    let (log, stack) = run(&mut world, set(hero, "ss_pc_mHuman_wise"));
    assert!(log.is_empty() && stack.is_empty(), "{log:?} {stack:?}");
    let voice = &world.creature_data(hero).voice;
    assert_eq!(voice.sound_set, "ss_pc_mHuman_wise");
    assert_eq!(voice.default_sound_set, "ss_pc_mHuman_wise");
    // Not a creature: nothing.
    run(&mut world, set(chest, "ss_x"));
    assert!(world.creature(chest).is_none_or(|c| c.voice.sound_set.is_empty()));
    // The save load's 16951 (and the GUI's message): the set alone, the default kept.
    crate::world::creature::set_sound_set::set_sound_set(&mut world, hero, "ss_pc_mhuman_cocky", false);
    let voice = &world.creature_data(hero).voice;
    assert_eq!(voice.sound_set, "ss_pc_mhuman_cocky");
    assert_eq!(voice.default_sound_set, "ss_pc_mHuman_wise");
    // The template's name cut at its first '.' (0x006C0972).
    crate::world::creature::set_sound_set::load_sound_set(&mut world, hero, "ss_pc_mhuman_cocky.fev");
    assert_eq!(
        crate::world::creature::set_sound_set::sound_set(&world, hero),
        "ss_pc_mhuman_cocky"
    );
    // The template load stores its default even when the set is the same name (+0x988 before the call).
    crate::world::creature::set_sound_set::set_sound_set(&mut world, hero, "ss_pc_default", false);
    crate::world::creature::set_sound_set::load_sound_set(&mut world, hero, "ss_pc_default");
    assert_eq!(world.creature_data(hero).voice.default_sound_set, "ss_pc_default");
}
