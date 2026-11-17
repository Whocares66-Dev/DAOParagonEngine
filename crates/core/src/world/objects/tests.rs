//! Tests of objects: their script functions, place and shapes, creating them, placeables and plot actions.

use super::plot_actions::PlotActions;
use super::script_commands::{ITEM_PROPERTY, OBJECTS, PLAYER, SAFE_POSITION_REACH, get_plot_summary};
use super::shapes::{CONE_WIDEST, foot_on_segment, in_cone_2d, in_shape, touches_edge};
use super::shapes::{SHAPE_CONE, SHAPE_SPHERE, STEALTH_RADIUS};
use super::*;
use crate::game::combat::perception::rebuild_creature_trees;
use crate::game::commands::Location;
use crate::game::effects::EFFECT;
use crate::gui::GameMode;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    APPLY_EFFECT_VISUAL_EFFECT, BEGIN_CONVERSATION, CHECK_LINE_OF_SIGHT_OBJECT, CHECK_LINE_OF_SIGHT_VECTOR,
    CREATE_OBJECT, DESTROY_OBJECT, FILTER_OBJECTS_IN_SHAPE, GET_ANGLE_BETWEEN_OBJECTS, GET_LOCAL_ITEM_PROPERTY,
    GET_LOCAL_LOCATION, GET_LOCAL_PLAYER, GET_LOCAL_RESOURCE, GET_LOCATION, GET_NAME, GET_OBJECTS_IN_AREA,
    GET_OBJECTS_IN_SHAPE, GET_ORIENTATION, GET_PC_SPEAKER, GET_PLACEABLE_ACTION, GET_PLACEABLE_BASE_TYPE,
    GET_PLACEABLE_STATE, GET_PLOT_ACTION_STATE, GET_TEAM, GET_TRAP_DETECTION_DIFFICULTY, GET_VISUAL_EFFECT_LOCATION,
    IS_LOCATION_SAFE, IS_OBJECT_HOSTILE, IS_OBJECT_VALID, LOCATION as LOCATION_COMMAND, SET_FACING_OBJECT,
    SET_FACING_POSITION, SET_LOCAL_ITEM_PROPERTY, SET_LOCAL_LOCATION, SET_LOCAL_PLAYER, SET_LOCAL_RESOURCE,
    SET_LOCATION_AREA, SET_LOCATION_FACING, SET_LOCATION_ORIENTATION, SET_NAME, SET_OBJECT_ACTIVE, SET_ORIENTATION,
    SET_PLACEABLE_ACTION_RESULT, SET_PLACEABLE_STATE, SET_PLOT_ACTION_STATE, SET_POSITION, SET_TAG, SET_TEAM_ID,
    SET_TRAP_DETECTED, UT_GET_NEAREST_OBJECT_BY_TAG,
};
use crate::scripting::commands::{Functions, NO_PERM_DEATH_CLEAR};
use crate::scripting::machine::Machine;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

fn s(text: &str) -> Op {
    Op::Const(Value::String(Arc::from(text)))
}

fn int(i: i32) -> Op {
    Op::Const(Value::Int(i))
}

fn float(f: f32) -> Op {
    Op::Const(Value::Float(f))
}

fn object(o: u32) -> Op {
    // 0 is the script's OBJECT_SELF (the decoder makes it `Op::SelfObject`).
    if o == 0 {
        Op::SelfObject
    } else {
        Op::Const(Value::Object(o))
    }
}

/// Runs the instructions for `caller` and gives what they left on the stack.
fn run(world: &mut World, caller: u32, mut ops: Vec<Op>) -> Vec<Value> {
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut functions = Functions::new(world);
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// Appearance 27's clip for row 648 is 4.1667 s (c_ragedemon.appr.ani), the wisps' row 1 3.3 s (as a float a hair under,
/// so 3299 whole ms).
struct AppearClips;

impl crate::world::game::Data for AppearClips {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn animation_length(&self, _appearance: i32, _gender: i32, row: i32) -> Option<f32> {
        match row {
            648 => Some(4.1667),
            1 => Some(3.3),
            _ => None,
        }
    }
}

/// SetObjectActive (140) deactivating with no animation is SetActive(false) at once, whose ClearAllCommands(1, 1)
/// (0x0073C930 -> 0x0073C730) ends a static command under way: a death not yet finished (a ghost's, deactivated by its
/// own DEATH handler) raises no DEATH of the engine's while it stays so, its step waiting for an ExecuteEffect that only an
/// update of the creature active again queues (0x006BE6FF); another creature's death is left, and so is the death of one
/// in the active party, which SetActive(false) does not deactivate (0x006B5D90).
#[test]
fn deactivating_ends_a_death_under_way() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let ghost = world.add(ObjectType::Creature, "ghost", "g", area, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "other", "o", area, Vec3::ZERO);
    let dying = |creature, killer| crate::world::state::death_effect::Dying {
        creature,
        killer,
        due: Some(0.0),
    };
    world.dying.push(dying(ghost, other));
    world.dying.push(dying(other, ghost));
    let ops = vec![
        int(0),
        int(0),
        int(0),
        object(ghost),
        Op::Action {
            command: SET_OBJECT_ACTIVE,
            args: 4,
        },
        Op::Retn,
    ];
    run(&mut world, ghost, ops);
    assert!(!world.get(ghost).unwrap().active);
    let waiting = crate::world::state::death_effect::Dying {
        due: None,
        ..dying(ghost, other)
    };
    assert_eq!(world.dying, [waiting, dying(other, ghost)]);
    // In the active party: the death goes on.
    world.get_mut(other).unwrap().state.insert("follower_state", 1);
    let ops = vec![
        int(0),
        int(0),
        int(0),
        object(other),
        Op::Action {
            command: SET_OBJECT_ACTIVE,
            args: 4,
        },
        Op::Retn,
    ];
    run(&mut world, other, ops);
    assert_eq!(world.dying, [waiting, dying(other, ghost)]);
    // And it stays active with its commands (0x006B5D90 only clears +0x421).
    let o = world.get(other).unwrap();
    assert!(o.active && !o.deactivating);
}

/// SetObjectActive (140, 0x006618B0) activating a creature with an animation: the clip is handed to the host, a STATIC
/// Wait of its whole ms less a truncated fifth of them (`Animation::BlendLength` 0x00694FE0, the `SUB` at 0x00661A28) is
/// queued at the front (the demon's 3.333 s, the wisps' 2.64 s), and the visual effect for nVFX runs for the clip's
/// length; no animation, no Wait.
#[test]
fn activating_with_an_animation_queues_a_static_wait() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let wisp = world.add(ObjectType::Creature, "wisp", "w", area, Vec3::ZERO);
    let demon = world.add(ObjectType::Creature, "demon", "d", area, Vec3::ZERO);
    let plain = world.add(ObjectType::Creature, "plain", "p", area, Vec3::ZERO);
    for c in [wisp, demon, plain] {
        world.get_mut(c).unwrap().active = false;
    }
    let rows = AppearClips;
    let set = |world: &mut World, o: u32, animation: i32, vfx: i32| {
        let ops = vec![
            int(vfx),
            int(animation),
            int(1),
            object(o),
            Op::Action {
                command: SET_OBJECT_ACTIVE,
                args: 4,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(world);
        functions.data = Some(&rows);
        machine.run(&script, &mut functions).unwrap();
    };
    set(&mut world, wisp, 1, 1533);
    set(&mut world, demon, 648, 0);
    set(&mut world, plain, 0, 0);
    assert_eq!(world.appear_clips, [(wisp, 1), (demon, 648)]);
    let wait = |world: &World, o: u32| world.get(o).unwrap().commands.front().cloned();
    let w = wait(&world, wisp).unwrap();
    assert_eq!((w.kind, w.is_static), (crate::game::commands::WAIT, true));
    assert!((w.floats[0] - 2.64).abs() < 1e-4);
    // 4166 ms (4.1667 s truncated) less 833 (a fifth, truncated): 3.333 s.
    assert!((wait(&world, demon).unwrap().floats[0] - 3.333).abs() < 1e-6);
    assert!(wait(&world, plain).is_none());
    assert!(world.get(wisp).unwrap().active && world.get(plain).unwrap().active);
    // The visual effect of nVFX, for the clip's length.
    let vfx = &world.get(wisp).unwrap().effects;
    assert_eq!(vfx.len(), 1);
    assert_eq!(vfx[0].ints, [1533]);
    // The float 3.3 is 3.2999999523 s: 3299.99995 ms exactly (GetLengthMs 0x00A38F0B), truncated to 3299.
    assert!(vfx[0].ends.is_some_and(|t| (t - 3.299).abs() < 1e-4));
    // Already active: nothing more.
    set(&mut world, wisp, 1, 1533);
    assert_eq!(world.appear_clips.len(), 2);
}

/// SetObjectActive(o, active, animation, vfx) run over the int 9, with AppearClips' lengths: what the stack holds after.
fn set_object_active(world: &mut World, o: u32, active: bool, animation: i32, vfx: i32) -> Vec<Value> {
    let ops = vec![
        int(9),
        int(vfx),
        int(animation),
        int(active.into()),
        object(o),
        Op::Action {
            command: SET_OBJECT_ACTIVE,
            args: 4,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = Functions::new(world);
    functions.data = Some(&AppearClips);
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// An effect on `o` whose animation priority (998, a paralysis's) is above 0: the top effect animation
/// (`GetTopEffectAnimationPriority` 0x0079F270).
fn outranked(world: &mut World, o: u32) {
    world
        .get_mut(o)
        .unwrap()
        .effects
        .push(crate::game::effects::EffectData {
            kind: 2,
            priority: 998,
            ..crate::game::effects::EffectData::default()
        });
}

/// `GetObjectById` (0x005D5BE0) null (the `JZ` at 0x00661961): an area, the module and an id that is no object are left
/// alone, whichever way asked and with an animation and a vfx.
#[test]
fn set_active_0x006618b0_anything_not_an_object_is_left_alone() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let module = world.module();
    for o in [area, module] {
        let was = world.get(o).unwrap().active;
        set_object_active(&mut world, o, !was, 1, 1533);
        let x = world.get(o).unwrap();
        assert_eq!(x.active, was, "object {o}");
        assert!(
            x.commands.is_empty() && x.effects.is_empty() && !x.deactivating,
            "object {o}"
        );
    }
    assert_eq!(
        set_object_active(&mut world, OBJECT_INVALID, true, 1, 1533),
        [Value::Int(9)]
    );
    assert!(world.appear_clips.is_empty());
}

/// Slot 0x140(1) (0x006619BB) makes an inactive object active; one already active (slot 0x6C true, the `JNZ` at 0x00661996)
/// is left alone: no clip, no Wait, no effect.
#[test]
fn set_active_0x006618b0_activates_and_an_active_one_is_left_alone() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let d = world.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
    world.get_mut(c).unwrap().active = false;
    set_object_active(&mut world, c, true, 0, 0);
    assert!(world.get(c).unwrap().is_active());
    world.get_mut(d).unwrap().active = true;
    set_object_active(&mut world, d, true, 1, 1533);
    let x = world.get(d).unwrap();
    assert!(x.is_active() && x.commands.is_empty() && x.effects.is_empty());
    assert!(world.appear_clips.is_empty());
}

/// An animated deactivation pending (+0x421): activating clears the commands first (ClearAllCommands(1, 1) at 0x006619AA,
/// which frees every queued command not static, 0x0073C985, and keeps the static PlayAnimation the deactivation queued),
/// and the object is active again, its deactivation no longer pending (slot 0x140(1)).
#[test]
fn set_active_0x006618b0_activating_ends_a_pending_deactivation() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().active = true;
    set_object_active(&mut world, c, false, 5, 0);
    assert!(world.get(c).unwrap().deactivating);
    world
        .get_mut(c)
        .unwrap()
        .commands
        .push_back(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            floats: vec![1.0],
            ..crate::game::commands::CommandData::default()
        });
    set_object_active(&mut world, c, true, 0, 0);
    let x = world.get(c).unwrap();
    let kinds: Vec<i32> = x.commands.iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds,
        [crate::game::commands::PLAY_ANIMATION],
        "the plain Wait is freed"
    );
    assert!(x.is_active() && !x.deactivating);
}

/// Activating with an animation: the clip handed to be played (slot 0xB0, 0x006619F0) and a static Wait queued at the front
/// of the clip's whole ms less a fifth of them (BlendLength 0x00694FE0 with -2.0, the `SUB` at 0x00661A28): 3300 - 660.
#[test]
fn set_active_0x006618b0_an_animated_activation_queues_the_clip_less_its_blend() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().active = false;
    world
        .get_mut(c)
        .unwrap()
        .commands
        .push_back(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            floats: vec![7.0],
            ..crate::game::commands::CommandData::default()
        });
    set_object_active(&mut world, c, true, 1, 0);
    assert_eq!(world.appear_clips, [(c, 1)]);
    let x = world.get(c).unwrap();
    let w = x.commands.front().unwrap();
    assert_eq!((w.kind, w.is_static), (crate::game::commands::WAIT, true));
    assert!((w.floats[0] - 2.64).abs() < 1e-6, "{}", w.floats[0]);
    assert_eq!(x.commands.len(), 2);
}

/// No animation, or an effect animation above priority 0 (the `JG` at 0x006619CB): activation plays no clip, queues no Wait
/// and adds no effect, the object active all the same.
#[test]
fn set_active_0x006618b0_an_outranked_or_plain_activation_plays_nothing() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let plain = world.add(ObjectType::Creature, "p", "p", area, Vec3::ZERO);
    for o in [c, plain] {
        world.get_mut(o).unwrap().active = false;
    }
    outranked(&mut world, c);
    set_object_active(&mut world, c, true, 1, 1533);
    set_object_active(&mut world, plain, true, 0, 1533);
    assert!(world.appear_clips.is_empty());
    let (x, y) = (world.get(c).unwrap(), world.get(plain).unwrap());
    assert!(x.is_active() && y.is_active());
    assert!(x.commands.is_empty() && y.commands.is_empty());
    assert_eq!((x.effects.len(), y.effects.len()), (1, 0));
}

/// Deactivating an active object with an animation (0x00661B01..0x00661B25): a static PlayAnimation of it at the front, the
/// deactivation pending and the object not interactive, still active (its flag) until the command ends; a placeable too.
#[test]
fn set_active_0x006618b0_an_animated_deactivation_queues_a_static_play() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [c, p] {
        world.get_mut(o).unwrap().active = true;
        set_object_active(&mut world, o, false, 5, 0);
        let x = world.get(o).unwrap();
        let play = x.commands.front().unwrap();
        assert_eq!(
            (play.kind, play.is_static),
            (crate::game::commands::PLAY_ANIMATION, true),
            "object {o}"
        );
        assert_eq!(play.ints.first(), Some(&5));
        assert!(x.active && x.deactivating && !x.is_active());
        assert_eq!(x.state.get("interactive"), Some(&0));
    }
}

/// Deactivating with no animation, or with one an effect animation outranks: inactive at once (slot 0x140(0) at 0x00661B40),
/// no command; one already inactive is left alone (the `JZ` at 0x00661A95), no PlayAnimation queued.
#[test]
fn set_active_0x006618b0_a_plain_deactivation_is_at_once() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let plain = world.add(ObjectType::Creature, "p", "p", area, Vec3::ZERO);
    let ranked = world.add(ObjectType::Creature, "r", "r", area, Vec3::ZERO);
    let off = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    for o in [plain, ranked] {
        world.get_mut(o).unwrap().active = true;
    }
    world.get_mut(off).unwrap().active = false;
    outranked(&mut world, ranked);
    set_object_active(&mut world, plain, false, 0, 0);
    set_object_active(&mut world, ranked, false, 5, 0);
    set_object_active(&mut world, off, false, 5, 1533);
    for o in [plain, ranked, off] {
        let x = world.get(o).unwrap();
        assert!(!x.active && !x.deactivating, "object {o}");
        assert!(x.commands.is_empty(), "object {o}");
    }
    assert!(world.get(off).unwrap().effects.is_empty());
}

/// The vfx (0x00661B42..0x00661BD6) on a deactivation as on an activation: a type-4 effect of the row, for the clip's whole
/// ms (duration type 2), its creator the object itself.
#[test]
fn set_active_0x006618b0_the_vfx_runs_for_the_clip_on_deactivation_too() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().active = true;
    set_object_active(&mut world, c, false, 1, 1533);
    let e = &world.get(c).unwrap().effects;
    assert_eq!(e.len(), 1);
    assert_eq!(
        (e[0].kind, e[0].creator, e[0].duration_type),
        (crate::game::effects::TYPE_VISUAL_EFFECT, c, 2)
    );
    assert_eq!(e[0].ints, [1533]);
    // The float 3.3 s truncates to 3299 ms (GetLengthMs 0x00A38F0B: the exact product 3299.99995).
    assert!(e[0].ends.is_some_and(|t| (t - 3.299).abs() < 1e-4));
}

/// nVFX with no animation adds no effect (the animation's test at 0x00661B52), on either path.
#[test]
fn set_active_0x006618b0_a_vfx_without_an_animation_adds_nothing() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let on = world.add(ObjectType::Creature, "on", "on", area, Vec3::ZERO);
    let off = world.add(ObjectType::Creature, "off", "off", area, Vec3::ZERO);
    world.get_mut(on).unwrap().active = false;
    world.get_mut(off).unwrap().active = true;
    set_object_active(&mut world, on, true, 0, 1533);
    set_object_active(&mut world, off, false, 0, 1533);
    assert!(world.get(on).unwrap().effects.is_empty());
    assert!(world.get(off).unwrap().effects.is_empty());
}

/// The object popped first, then bActive, nAnimation and nVFX (0x006618E8, 0x00661906, 0x00661927, 0x00661944), nothing
/// pushed: the Wait is the animation 648's (4166 - 833 ms), the effect's row the vfx 77, the value beneath left alone.
#[test]
fn set_active_0x006618b0_pops_object_active_animation_vfx_and_pushes_nothing() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().active = false;
    assert_eq!(set_object_active(&mut world, c, true, 648, 77), [Value::Int(9)]);
    let x = world.get(c).unwrap();
    assert!((x.commands.front().unwrap().floats[0] - 3.333).abs() < 1e-6);
    assert_eq!(x.effects[0].ints, [77]);
}

fn area_with(world: &mut World) -> u32 {
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    controlled_in(world, area);
    area
}

/// The party's controlled creature in an area, as CreateObject needs one for its area (0x00669550 makes nothing without).
fn controlled_in(world: &mut World, area: u32) -> u32 {
    let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
    crate::game::party::selection::select(&mut crate::scripting::commands::Functions::new(world), hero, false);
    hero
}

/// Ground at 7 m everywhere; a safe search that finds (1, 1) within its reach, or nothing.
struct Terrain {
    finds: bool,
}

impl crate::world::game::Data for Terrain {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(7.0)
    }
    fn safe_location(&self, _: Vec3, reach: f32, _: &crate::world::placement::SafeProbe) -> Option<Option<Vec3>> {
        assert_eq!(reach, SAFE_POSITION_REACH);
        Some(self.finds.then_some(Vec3::new(1.0, 1.0, 7.0)))
    }
}

/// SetPosition(o, [x, y, z], safe) with `data` as the host.
fn set_position(world: &mut World, data: &Terrain, o: u32, to: Vec3, safe: bool) {
    let ops = vec![
        int(safe.into()),
        float(to.x),
        float(to.y),
        float(to.z),
        object(o),
        Op::Action {
            command: SET_POSITION,
            args: 3,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut functions = Functions::new(world);
    functions.data = Some(data);
    Machine::default().run(&script, &mut functions).unwrap();
}

/// A host whose ray answers by the height of its start, and keeps the points it was asked.
struct Rays(std::cell::RefCell<Vec<(Vec3, Vec3)>>);

impl crate::world::game::Data for Rays {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn line_of_sight(&self, from: Vec3, to: Vec3) -> Option<bool> {
        self.0.borrow_mut().push((from, to));
        Some(from.x < 5.0)
    }
}

/// CheckLineOfSightObject (46) and CheckLineOfSightVector (47) cast eye to eye (1.8 m up) through the host's ray;
/// the Object form is FALSE across areas, the Vector form for a caller in no area.
#[test]
fn line_of_sight_commands_cast_from_eye_to_eye() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let other = w.add(ObjectType::Area, "o", "o", w.module(), Vec3::ZERO);
    let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::new(1.0, 2.0, 0.5));
    let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(8.0, 9.0, 0.5));
    let far = w.add(ObjectType::Creature, "f", "f", other, Vec3::new(1.0, 2.0, 0.5));
    let rays = Rays(Default::default());
    let run = |w: &mut World, caller: u32, ops: Vec<Op>| {
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut f = Functions::new(w);
        f.data = Some(&rays);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    };
    let los = |x: u32, y: u32| {
        vec![
            object(y),
            object(x),
            Op::Action {
                command: CHECK_LINE_OF_SIGHT_OBJECT,
                args: 2,
            },
            Op::Retn,
        ]
    };
    assert_eq!(run(&mut w, a, los(a, b)), [Value::Int(1)]);
    assert_eq!(
        rays.0.borrow().last().copied(),
        Some((Vec3::new(1.0, 2.0, 2.3), Vec3::new(8.0, 9.0, 2.3)))
    );
    assert_eq!(run(&mut w, a, los(b, a)), [Value::Int(0)]);
    let asked = rays.0.borrow().len();
    assert_eq!(run(&mut w, a, los(a, far)), [Value::Int(0)]);
    assert_eq!(rays.0.borrow().len(), asked);
    // The Vector form: ground points, 1.8 m added, in OBJECT_SELF's area.
    let vector = |from: Vec3, to: Vec3| {
        let mut ops = Vec::new();
        for v in [to, from] {
            ops.extend(v.to_array().map(float));
        }
        ops.push(Op::Action {
            command: CHECK_LINE_OF_SIGHT_VECTOR,
            args: 2,
        });
        ops.push(Op::Retn);
        ops
    };
    let r = run(&mut w, a, vector(Vec3::new(1.0, 2.0, 0.0), Vec3::new(3.0, 4.0, 0.0)));
    assert_eq!(r, [Value::Int(1)]);
    let (from, to) = rays.0.borrow().last().copied().unwrap();
    assert_eq!((from.z, to.z), (1.8, 1.8));
    assert_eq!(
        run(&mut w, a, vector(Vec3::new(9.0, 2.0, 0.0), Vec3::new(3.0, 4.0, 0.0))),
        [Value::Int(0)]
    );
    // A caller in no area: FALSE, with no ray cast.
    let lost = w.add(ObjectType::Creature, "l", "l", OBJECT_INVALID, Vec3::ZERO);
    let asked = rays.0.borrow().len();
    assert_eq!(
        run(&mut w, lost, vector(Vec3::new(1.0, 2.0, 0.0), Vec3::new(3.0, 4.0, 0.0))),
        [Value::Int(0)]
    );
    assert_eq!(rays.0.borrow().len(), asked);
}

#[test]
fn set_position_puts_a_creature_on_the_ground() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let finds = Terrain { finds: true };
    // A plain move: the script's z of 0 is the ground's.
    set_position(&mut w, &finds, c, Vec3::new(5.0, 5.0, 0.0), false);
    assert_eq!(w.get(c).unwrap().position, Vec3::new(5.0, 5.0, 7.0));
    // Within 0.05 m: kept as given.
    set_position(&mut w, &finds, c, Vec3::new(5.0, 5.0, 7.04), false);
    assert_eq!(w.get(c).unwrap().position, Vec3::new(5.0, 5.0, 7.04));
    // Loading: kept as given.
    w.interface.game_mode = GameMode::Loading;
    set_position(&mut w, &finds, c, Vec3::new(6.0, 6.0, 0.0), false);
    assert_eq!(w.get(c).unwrap().position, Vec3::new(6.0, 6.0, 0.0));
    w.interface.game_mode = GameMode::Explore;
    // Safe: GetSafeLocation's point; none found, not moved.
    set_position(&mut w, &finds, c, Vec3::new(9.0, 9.0, 0.0), true);
    assert_eq!(w.get(c).unwrap().position, Vec3::new(1.0, 1.0, 7.0));
    set_position(&mut w, &Terrain { finds: false }, c, Vec3::new(9.0, 9.0, 0.0), true);
    assert_eq!(w.get(c).unwrap().position, Vec3::new(1.0, 1.0, 7.0));
    // Not a creature: as given, safe or not.
    set_position(&mut w, &finds, p, Vec3::new(3.0, 3.0, 0.0), true);
    assert_eq!(w.get(p).unwrap().position, Vec3::new(3.0, 3.0, 0.0));
}

/// RootMotion::Reset (0x00A65CF0) is asked only by SETPOSITION's safe branch once GetSafeLocation found a place (0x00655671):
/// a plain move, a safe one that found nothing, and a placeable's do not.
#[test]
fn only_a_safe_set_position_that_found_a_place_resets_the_root_motion() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let finds = Terrain { finds: true };
    set_position(&mut w, &finds, c, Vec3::new(5.0, 5.0, 0.0), false);
    set_position(&mut w, &Terrain { finds: false }, c, Vec3::new(9.0, 9.0, 0.0), true);
    assert!(w.root_motion_resets.is_empty());
    set_position(&mut w, &finds, c, Vec3::new(9.0, 9.0, 0.0), true);
    assert_eq!(w.root_motion_resets, [c]);
}

/// SETPOSITION with the cells `under` pushed as they are (the last on top), with `data` as the host: the run's result and
/// the stack it leaves.
fn set_position_raw(world: &mut World, data: &Terrain, under: Vec<Op>) -> (Result<(), String>, Vec<Value>) {
    let mut ops = under;
    ops.push(Op::Action {
        command: SET_POSITION,
        args: 3,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = Functions::new(world);
    functions.data = Some(data);
    let result = machine
        .run(&script, &mut functions)
        .map(|_| ())
        .map_err(|e| e.to_string());
    (result, machine.stack().to_vec())
}

/// StackPopObject (0x006554D5), StackPopVector (0x006554F7) and StackPopInteger (0x0065550B): any failing answers -639
/// (0x006554DE), the script fails and nothing is moved.
#[test]
fn set_position_0x006554b0_fails_the_script_when_a_pop_fails() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let finds = Terrain { finds: true };
    // No object on top.
    let (r, _) = set_position_raw(&mut w, &finds, vec![int(0), float(1.0), float(2.0), float(3.0), int(5)]);
    assert!(r.is_err());
    // No vector under the object.
    let (r, _) = set_position_raw(&mut w, &finds, vec![int(0), s("x"), object(c)]);
    assert!(r.is_err());
    // No int under the vector.
    let (r, _) = set_position_raw(
        &mut w,
        &finds,
        vec![s("x"), float(1.0), float(2.0), float(3.0), object(c)],
    );
    assert!(r.is_err());
    assert_eq!(w.get(c).unwrap().position, Vec3::ZERO);
}

/// With every pop good the command answers 0 (0x00655684, 0x0065569F): the script goes on, nothing pushed, for a move,
/// a safe search that found nothing and an id that is no object alike.
#[test]
fn set_position_0x006554b0_answers_0_after_good_pops() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    for (data, o, safe) in [
        (Terrain { finds: true }, c, 0),
        (Terrain { finds: false }, c, 1),
        (Terrain { finds: true }, 9999, 1),
    ] {
        let (r, stack) = set_position_raw(
            &mut w,
            &data,
            vec![int(safe), float(1.0), float(2.0), float(3.0), object(o)],
        );
        assert_eq!(r, Ok(()));
        assert!(stack.is_empty());
    }
}

/// An area, the module or the party is found by GetGameObjectById (0x0065551F) but its AsCCObject (slot 0x18, 0x00655535)
/// is null (0x00655539): it is not moved, safe or not; an id that is no object neither.
#[test]
fn set_position_0x00655539_moves_no_area_module_or_party() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let at = w.get(area).unwrap().position;
    for safe in [false, true] {
        set_position(&mut w, &Terrain { finds: true }, area, Vec3::new(4.0, 4.0, 4.0), safe);
        assert_eq!(w.get(area).unwrap().position, at);
    }
    let module = w.module();
    let at = w.get(module).unwrap().position;
    set_position(
        &mut w,
        &Terrain { finds: true },
        module,
        Vec3::new(4.0, 4.0, 4.0),
        false,
    );
    assert_eq!(w.get(module).unwrap().position, at);
}

/// The plain form, or any object not a creature (its type byte +0x14 not 6, 0x0065556E): SetPosition at the vector given
/// (0x00655698), the safe search never asked; a placeable keeps the z given.
#[test]
fn set_position_0x0065568f_puts_a_non_creature_or_a_plain_move_where_asked() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    // A search that found nothing would leave it: the placeable's move proves no search was taken.
    set_position(&mut w, &Terrain { finds: false }, p, Vec3::new(3.0, 4.0, 2.0), true);
    assert_eq!(w.get(p).unwrap().position, Vec3::new(3.0, 4.0, 2.0));
    set_position(&mut w, &Terrain { finds: false }, c, Vec3::new(3.0, 4.0, 0.0), false);
    assert_eq!(w.get(c).unwrap().position, Vec3::new(3.0, 4.0, 7.0));
}

/// The safe form for a creature in no area (`CCObject::Area` null, 0x0065558E): not moved, the search not taken, the
/// root motion not reset; the plain form still moves it.
#[test]
fn set_position_0x0065558e_a_safe_move_of_a_creature_in_no_area_does_nothing() {
    let mut w = World::default();
    let _ = area_with(&mut w);
    let c = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::new(2.0, 2.0, 0.0));
    set_position(&mut w, &Terrain { finds: true }, c, Vec3::new(9.0, 9.0, 0.0), true);
    assert_eq!(w.get(c).unwrap().position, Vec3::new(2.0, 2.0, 0.0));
    assert!(w.root_motion_resets.is_empty());
    set_position(&mut w, &Terrain { finds: true }, c, Vec3::new(9.0, 9.0, 1.0), false);
    assert_eq!(w.get(c).unwrap().position.xy(), Vec2::new(9.0, 9.0));
}

/// A host that keeps where the safe search was asked and finds that very point.
struct Asked(std::cell::RefCell<Vec<Vec3>>);

impl crate::world::game::Data for Asked {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn safe_location(&self, at: Vec3, reach: f32, _: &crate::world::placement::SafeProbe) -> Option<Option<Vec3>> {
        assert_eq!(reach, SAFE_POSITION_REACH);
        self.0.borrow_mut().push(at);
        Some(Some(at))
    }
}

/// A party member (InPartyByte 0x0069F140) that is not controlled (0x006A7D30), asked onto the controlled creature's own
/// spot (squared xy distance under 0.01, 0x006555E1), is searched for at its formation spot (0x006555F9); off the
/// party byte, or a spot 0.1 m or more away, the search is asked at the spot given.
#[test]
fn set_position_0x006555f9_a_party_member_onto_the_controlled_spot_takes_its_formation_spot() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let hero = controlled_in(&mut w, area);
    let leader = w.get(hero).unwrap().position;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let asked = Asked(Default::default());
    let run = |w: &mut World, to: Vec3| {
        let ops = vec![int(1), float(to.x), float(to.y), float(to.z), object(c)];
        let mut ops = ops;
        ops.push(Op::Action {
            command: SET_POSITION,
            args: 3,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        f.data = Some(&asked);
        Machine::default().run(&script, &mut f).unwrap();
    };
    // No party byte: asked where it was told.
    run(&mut w, leader);
    assert_eq!(asked.0.borrow().last().copied(), Some(leader));
    w.get_mut(c).unwrap().creature.timers.party_byte = true;
    // Two-dimensional: a z of its own does not keep it off the controlled spot.
    let onto = Vec3::new(leader.x + 0.05, leader.y, leader.z + 3.0);
    run(&mut w, onto);
    let formation = asked.0.borrow().last().copied().unwrap();
    assert!(formation.xy().distance_squared(leader.xy()) >= 0.01, "{formation:?}");
    // 0.1 m off (a squared distance of 0.01, not under it): the spot given.
    let off = Vec3::new(leader.x + 0.1, leader.y, leader.z);
    run(&mut w, off);
    assert_eq!(asked.0.borrow().last().copied(), Some(off));
}

/// The safe form's success (answer 1, 0x00655639) removes the sync effects (0x00655643), drops the sync-align rate to 0 and
/// stops the partner's (0x00655656, 0x0065565D), resets the root motion (0x00655671), then SetPosition at the spot found
/// (0x0065567F); a search that found nothing leaves the creature, its root motion and the spot as they were.
#[test]
fn set_position_0x0065563e_a_found_safe_spot_resets_the_creature_before_it_is_placed() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(2.0, 2.0, 0.0));
    let partner = w.add(ObjectType::Creature, "p", "p", area, Vec3::new(3.0, 2.0, 0.0));
    // The two bound to each other, both rates running; the creature's link names its partner.
    for (owner, other) in [(c, partner), (partner, c)] {
        let record = w.sync_align_mut(owner).record_mut();
        record.creature = Some(other);
        record.rate = 1.0;
    }
    w.sync_align_mut(c).partner = Some(partner);
    set_position(&mut w, &Terrain { finds: false }, c, Vec3::new(9.0, 9.0, 0.0), true);
    assert_eq!(w.get(c).unwrap().position, Vec3::new(2.0, 2.0, 0.0));
    assert!(w.root_motion_resets.is_empty());
    assert!(w.sync_rate_runs(c) && w.sync_rate_runs(partner));
    set_position(&mut w, &Terrain { finds: true }, c, Vec3::new(9.0, 9.0, 0.0), true);
    assert_eq!(w.get(c).unwrap().position, Vec3::new(1.0, 1.0, 7.0));
    assert_eq!(w.root_motion_resets, [c]);
    assert!(!w.sync_rate_runs(c) && !w.sync_rate_runs(partner));
}

/// The plain form lets go of nothing: a creature's sync-align rate and its partner's run on after a plain move (0x00655698
/// is reached without 0x00655656 or 0x0065565D).
#[test]
fn set_position_0x00655698_a_plain_move_keeps_the_sync_rates() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(2.0, 2.0, 0.0));
    let partner = w.add(ObjectType::Creature, "p", "p", area, Vec3::new(3.0, 2.0, 0.0));
    for (owner, other) in [(c, partner), (partner, c)] {
        let record = w.sync_align_mut(owner).record_mut();
        record.creature = Some(other);
        record.rate = 1.0;
    }
    w.sync_align_mut(c).partner = Some(partner);
    set_position(&mut w, &Terrain { finds: true }, c, Vec3::new(9.0, 9.0, 0.0), false);
    assert_eq!(w.get(c).unwrap().position, Vec3::new(9.0, 9.0, 7.0));
    assert!(w.sync_rate_runs(c) && w.sync_rate_runs(partner));
    assert!(w.root_motion_resets.is_empty());
}

/// Ground at 7 m, a crate 2 m square about (5, 0) that a capsule inside overlaps, and a snap's search (reachable 0,
/// 10 m) that finds the point just outside it, (6.5, 0).
struct Crate;

impl crate::world::game::Data for Crate {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(7.0)
    }
    fn capsule_overlaps(&self, feet: Vec3, radius: f32, _: f32, _: f32) -> Option<bool> {
        Some((feet.x - 5.0).abs() < 1.0 + radius && feet.y.abs() < 1.0 + radius)
    }
    fn snap_location(
        &self,
        _: Vec3,
        reach: f32,
        toward: Option<Vec2>,
        _: &crate::world::placement::SafeProbe,
    ) -> Option<Option<Vec3>> {
        // A walker's search is NearestFree, along the way it goes; a creature standing, GetSafeLocation.
        // The moving search goes backwards (minus the movement direction, +x here: it came from -x) up to one metre.
        if let Some(dir) = toward {
            assert_eq!(reach, crate::world::placement::NEAREST_FREE_REACH);
            assert_eq!(dir, Vec2::new(-1.0, 0.0));
            return Some(Some(Vec3::new(8.5, 0.0, 7.0)));
        }
        assert_eq!(reach, crate::world::placement::SNAP_REACH);
        Some(Some(Vec3::new(6.5, 0.0, 7.0)))
    }
}

/// SetPosition's snap (0x006B1790, issue #144): a creature put inside a shape lands at the nearest safe place, one put
/// clear of it takes the ground's z only, and in loading mode neither.
#[test]
fn a_creature_put_inside_a_shape_lands_at_the_nearest_safe_place() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(20.0, 20.0, 0.0));
    let run = |w: &mut World, to: Vec3| {
        let ops = vec![
            int(0),
            float(to.x),
            float(to.y),
            float(to.z),
            object(c),
            Op::Action {
                command: SET_POSITION,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(w);
        f.data = Some(&Crate);
        Machine::default().run(&script, &mut f).unwrap();
    };
    run(&mut w, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(w.get(c).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    run(&mut w, Vec3::new(15.0, 0.0, 0.0));
    assert_eq!(w.get(c).unwrap().position, Vec3::new(15.0, 0.0, 7.0));
    // A short move onto free ground: the mover's own controller, where it stood, never counts (0x006B1600 excludes
    // its id), so no search runs and the ground's z alone is taken.
    run(&mut w, Vec3::new(15.2, 0.0, 0.0));
    assert_eq!(w.get(c).unwrap().position, Vec3::new(15.2, 0.0, 7.0));
    // Another creature's controller is in the mask too: put onto it, the creature takes the search's point.
    w.add(ObjectType::Creature, "o", "o", area, Vec3::new(30.0, 0.0, 7.0));
    run(&mut w, Vec3::new(30.1, 0.0, 0.0));
    assert_eq!(w.get(c).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    // A moving creature's search is NearestFree (0x00A630E0), a standing one's GetSafeLocation, and one held by a scene
    // (bound: its controller off, +0x75 clear) counts as standing.
    w.moving.insert(c);
    w.move_direction.insert(c, Vec2::new(3.0, 0.0));
    run(&mut w, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(w.get(c).unwrap().position, Vec3::new(8.5, 0.0, 7.0));
    w.movement_off.insert(c);
    run(&mut w, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(w.get(c).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    w.movement_off.clear();
    w.moving.clear();
    // Loading: as given.
    w.interface.game_mode = GameMode::Loading;
    run(&mut w, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(w.get(c).unwrap().position, Vec3::new(5.0, 0.0, 0.0));
}

/// CreateObject's creature is snapped by AddToArea's CreatePhysicsController (0x006B1ED0), which calls SnapToGround(1)
/// (0x006B1790) outside the loading mode: the overlap test is skipped and GetSafeLocation always asks. A spot that is safe
/// (the walk grid's IsFree and the ray) is answered as it is, so a creature made at a clear spot stays; one inside a shape,
/// and one in the void (no overlap, but no safe place) move to the nearest safe place; in the loading mode none is snapped.
#[test]
fn a_created_creature_is_snapped_like_a_placed_one() {
    struct Made;
    impl crate::world::game::Data for Made {
        fn m2da_int(&self, t: i32, c: &str, r: i32, f: &str) -> Option<i32> {
            Crate.m2da_int(t, c, r, f)
        }
        fn m2da_float(&self, t: i32, c: &str, r: i32, f: &str) -> Option<f32> {
            Crate.m2da_float(t, c, r, f)
        }
        fn m2da_string(&self, t: i32, c: &str, r: i32, f: &str) -> Option<String> {
            Crate.m2da_string(t, c, r, f)
        }
        fn ground_height(&self, at: Vec3) -> Option<f32> {
            Crate.ground_height(at)
        }
        fn capsule_overlaps(&self, feet: Vec3, r: f32, h: f32, a: f32) -> Option<bool> {
            Crate.capsule_overlaps(feet, r, h, a)
        }
        fn snap_location(
            &self,
            at: Vec3,
            reach: f32,
            toward: Option<Vec2>,
            probe: &crate::world::placement::SafeProbe,
        ) -> Option<Option<Vec3>> {
            // GetSafeLocation answers a spot that is itself safe as it is; the void from x = 40 is not safe though no
            // shape overlaps it.
            let unsafe_spot = at.x >= 40.0 || Crate.capsule_overlaps(at, 0.3, 0.0, 0.0) == Some(true);
            if unsafe_spot {
                Crate.snap_location(at, reach, toward, probe)
            } else {
                Some(Some(at))
            }
        }
        fn object_template(&self, _: &str) -> Option<crate::world::game::ObjectTemplate> {
            Some(Default::default())
        }
    }
    let mut w = World::default();
    let area = area_with(&mut w);
    let at = |x: f32| crate::game::commands::Location {
        area,
        position: Vec3::new(x, 0.0, 0.0),
        facing: 0.0,
        orientation: None,
    };
    let make = |w: &mut World, x: f32| {
        let mut f = Functions::new(w);
        f.data = Some(&Made);
        f.create_object(32, "hurlock", at(x), "", true, NO_PERM_DEATH_CLEAR)
    };
    let inside = make(&mut w, 5.0);
    assert_eq!(w.get(inside).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    let clear = make(&mut w, 15.0);
    assert_eq!(w.get(clear).unwrap().position, Vec3::new(15.0, 0.0, 7.0));
    let void = make(&mut w, 45.0);
    assert_eq!(w.get(void).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    w.interface.game_mode = GameMode::Loading;
    let loading = make(&mut w, 5.0);
    assert_eq!(w.get(loading).unwrap().position, Vec3::new(5.0, 0.0, 7.0));
}

/// A pool of two hurlocks parked and available (what `CreatePoolCreatures` 0x00687570 leaves), in an area.
fn pooled(w: &mut World) -> (u32, u32, u32) {
    let area = area_with(w);
    let ids: Vec<u32> = (0..2)
        .map(|i| {
            let id = w.add(
                ObjectType::Creature,
                &format!("pool_hurlock{i}"),
                "hurlock",
                area,
                crate::world::pool::PARKING,
            );
            w.get_mut(id).unwrap().active = false;
            w.ensure_pool_ref(id, "hurlock");
            w.add_pooled_object(area, id);
            id
        })
        .collect();
    (area, ids[0], ids[1])
}

fn here(area: u32) -> crate::game::commands::Location {
    crate::game::commands::Location {
        area,
        position: Vec3::new(3.0, 4.0, 0.0),
        facing: 90.0,
        orientation: None,
    }
}

/// `CCArea::CreateObject` (0x00687830): where the area has a pool of the template, the first available member is taken and
/// made unavailable (0x0069E300), put at the location, and nothing new is made; the second call takes the second.
#[test]
fn a_pooled_template_is_taken_from_its_pool() {
    let mut w = World::default();
    let (area, first, second) = pooled(&mut w);
    let before = w.ids().len();
    let mut f = Functions::new(&mut w);
    assert_eq!(
        f.create_object(32, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR),
        first
    );
    assert!(f.world.get(first).unwrap().active);
    assert_eq!(f.world.get(first).unwrap().position, Vec3::new(3.0, 4.0, 0.0));
    assert!(!f.world.get_pool_available(first));
    // A resource name is lower case in the exe (`CResRef::SetFromWString` 0x00A2A220), so the case asked does not matter.
    assert_eq!(
        f.create_object(32, "HURLOCK", here(area), "", false, NO_PERM_DEATH_CLEAR),
        second
    );
    assert!(
        !f.world.get(second).unwrap().active,
        "bSpawnActive 0 leaves it inactive"
    );
    assert_eq!(f.world.ids().len(), before, "nothing was made");
}

/// `CCObject::SetEventScript` (0x00651A90) as CreateObject's handler (0x00669550) calls it with the script asked: the
/// object's event script (+0x26C) becomes that name, replacing the one it held (a pooled creature's), and is what its
/// events run and its save writes (+0x288 set). A new object made without a template takes it the same.
#[test]
fn create_object_0x00651a90_sets_the_script_asked_over_the_one_held() {
    let mut w = World::default();
    let (area, first, _) = pooled(&mut w);
    w.get_mut(first).unwrap().script = "old_script".into();
    let mut f = Functions::new(&mut w);
    let taken = f.create_object(
        CREATURE_TYPE,
        "hurlock",
        here(area),
        "new_script",
        true,
        NO_PERM_DEATH_CLEAR,
    );
    assert_eq!(taken, first);
    assert_eq!(f.world.get(first).unwrap().script, "new_script");
    let made = f.create_object(
        CREATURE_TYPE,
        "wolf",
        here(area),
        "wolf_script",
        true,
        NO_PERM_DEATH_CLEAR,
    );
    assert_ne!(made, OBJECT_INVALID);
    assert_eq!(f.world.get(made).unwrap().script, "wolf_script");
}

/// Fixture: `OBJECT_TYPE_PLACEABLE`, script constant 512 (the type argument of CreateObject, `ObjectType::bit`).
const PLACEABLE_TYPE: i32 = 512;

/// Fixture: `OBJECT_TYPE_CREATURE`, script constant 32 (the type argument of CreateObject).
const CREATURE_TYPE: i32 = 32;

/// `CCArea::CreateObject` (0x00687830, 0x0068789F): the pool map is looked up whatever the type asked, so a placeable asked
/// for by a pooled creature's name takes the pooled creature, and nothing new is made.
#[test]
fn create_object_0x0068789f_looks_the_pool_up_for_any_type() {
    let mut w = World::default();
    let (area, first, _) = pooled(&mut w);
    let before = w.ids().len();
    let mut f = Functions::new(&mut w);
    assert_eq!(
        f.create_object(PLACEABLE_TYPE, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR),
        first
    );
    assert_eq!(f.world.ids().len(), before);
}

/// `CCArea::CreateObject` (0x00687830, 0x0068793B): the factory is called on the controlled creature's area, so a location
/// in another area still makes the object in the controlled creature's.
#[test]
fn create_object_0x0068793b_makes_the_object_in_the_controlled_creatures_area() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let other = w.add(ObjectType::Area, "other", "other", w.module(), Vec3::ZERO);
    let mut f = Functions::new(&mut w);
    let id = f.create_object(CREATURE_TYPE, "hurlock", here(other), "", true, NO_PERM_DEATH_CLEAR);
    assert_ne!(id, OBJECT_INVALID);
    assert_eq!(f.world.get(id).unwrap().area, area);
}

/// `CCArea::CreateObjectFromTemplate` (0x006861F0, 0x00686320): the new creature's slot 0x158 is `RestoreState`
/// (0x006A8AC0), whose `UpdateAILevel` stores the creature's level.
#[test]
fn create_object_from_template_0x00686320_restores_the_state() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    let id = f.create_object(CREATURE_TYPE, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR);
    assert_ne!(id, OBJECT_INVALID);
    assert!(f.world.get(id).unwrap().state.contains_key("ai_level"));
}

/// Ground at 7 m everywhere; a creature template `wolf.utc` and a placeable template `chest.utp`, nothing else.
struct Factory;

impl crate::world::game::Data for Factory {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(7.0)
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        matches!(resref, "wolf.utc" | "chest.utp").then(Default::default)
    }
}

/// `CCArea::CreateObjectFromTemplate` (0x006861F0, 0x0068627C and 0x006862FC): type 6 makes a creature from its utc.
#[test]
fn create_object_from_template_0x0068627c_makes_a_creature() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    let id = f.create_object(CREATURE_TYPE, "wolf", here(area), "", true, NO_PERM_DEATH_CLEAR);
    assert_eq!(f.world.get(id).map(|o| o.kind), Some(ObjectType::Creature));
}

/// `CCArea::CreateObjectFromTemplate` (0x006861F0, 0x00686232 and 0x00686272): type 10 makes a placeable from its utp
/// (`InitFromTemplate` 0x0074BB30); a name with only a creature template makes no placeable.
#[test]
fn create_object_from_template_0x00686232_makes_a_placeable_from_its_utp() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    let id = f.create_object(PLACEABLE_TYPE, "chest", here(area), "", true, NO_PERM_DEATH_CLEAR);
    assert_eq!(f.world.get(id).map(|o| o.kind), Some(ObjectType::Placeable));
    assert_eq!(
        f.create_object(PLACEABLE_TYPE, "wolf", here(area), "", true, NO_PERM_DEATH_CLEAR),
        OBJECT_INVALID
    );
}

/// A placeable template `lever.utp` with its own tag, script, state and appearance.
struct LeverTemplate;

impl crate::world::game::Data for LeverTemplate {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        (resref == "lever.utp").then(|| crate::world::game::ObjectTemplate {
            tag: "the_lever".into(),
            script: "lever_script".into(),
            state: vec![("plot", 1)],
            appearance: 12,
            ..Default::default()
        })
    }
}

/// `CCPlaceable::InitFromTemplate` (0x0074BB30, 0x0074BB60): a template that loads answers 1 and the placeable is made
/// with the template's fields, its tag, script, state and appearance.
#[test]
fn init_from_template_0x0074bb60_makes_the_placeable_with_its_templates_fields() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&LeverTemplate);
    let id = f.create_object(PLACEABLE_TYPE, "lever", here(area), "", true, NO_PERM_DEATH_CLEAR);
    let o = f.world.get(id).expect("made");
    assert_eq!(o.kind, ObjectType::Placeable);
    assert_eq!(
        (o.tag.as_str(), o.script.as_str(), o.appearance),
        ("the_lever", "lever_script", 12)
    );
    assert_eq!(o.state.get("plot"), Some(&1));
}

/// `CCArea::CreateObjectFromTemplate` (0x006861F0, 0x0068622C): a type other than 6 or 10 makes nothing and answers null.
#[test]
fn create_object_from_template_0x0068622c_makes_only_creatures_and_placeables() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let before = w.ids().len();
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    for kind in [ObjectType::Item, ObjectType::Waypoint, ObjectType::Trigger] {
        assert_eq!(
            f.create_object(kind.bit(), "wolf", here(area), "", true, NO_PERM_DEATH_CLEAR),
            OBJECT_INVALID
        );
    }
    assert_eq!(f.world.ids().len(), before);
}

/// `CCArea::CreateObjectFromTemplate` (0x006861F0, 0x00686388): a template that does not load answers null and the
/// object begun is destroyed, so the world holds nothing more.
#[test]
fn create_object_from_template_0x00686388_leaves_nothing_when_the_template_does_not_load() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let before = w.ids().len();
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    assert_eq!(
        f.create_object(CREATURE_TYPE, "nobody", here(area), "", true, NO_PERM_DEATH_CLEAR),
        OBJECT_INVALID
    );
    assert_eq!(
        f.create_object(PLACEABLE_TYPE, "nobody", here(area), "", true, NO_PERM_DEATH_CLEAR),
        OBJECT_INVALID
    );
    assert_eq!(f.world.ids().len(), before);
}

/// A creature template `wolf.utc` with its own tag and script, and nothing else.
struct WolfTemplate;

impl crate::world::game::Data for WolfTemplate {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        (resref == "wolf.utc").then(|| crate::world::game::ObjectTemplate {
            tag: "grey_wolf".into(),
            script: "wolf_core".into(),
            ..Default::default()
        })
    }
}

/// `CCCreature::LoadTemplate` (0x006A27B0): a utc that is not there (the GFF's data null, `JNZ` at 0x006A2824 not
/// taken) answers false (0x006A2848), so no creature is made and CreateObject answers OBJECT_INVALID, the world as it was.
#[test]
fn load_template_0x006a27b0_a_missing_utc_makes_no_creature() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let before = w.ids().len();
    let mut f = Functions::new(&mut w);
    f.data = Some(&WolfTemplate);
    assert_eq!(
        f.create_object(CREATURE_TYPE, "bear", here(area), "", true, NO_PERM_DEATH_CLEAR),
        OBJECT_INVALID
    );
    assert_eq!(f.world.ids().len(), before);
}

/// `CCCreature::LoadTemplate` (0x006A27B0): a utc that is there is read into the creature (slot 0x5C at 0x006A2877)
/// and the load answers true (0x006A28D4): the creature is made with the template's tag and script.
#[test]
fn load_template_0x006a27b0_reads_the_templates_fields_into_the_creature() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&WolfTemplate);
    let id = f.create_object(CREATURE_TYPE, "wolf", here(area), "", true, NO_PERM_DEATH_CLEAR);
    let o = f.world.get(id).expect("made");
    assert_eq!(o.kind, ObjectType::Creature);
    assert_eq!((o.tag.as_str(), o.script.as_str()), ("grey_wolf", "wolf_core"));
}

/// `CCCreature::LoadTemplate` (0x006A27B0): the resref the creature was loaded from is kept as its +0x1CC string
/// (`ResRef::ToCString` at 0x006A287B, assigned at 0x006A289D), which GetResRef (0x006594E0) answers: the template's name,
/// not its tag.
#[test]
fn load_template_0x006a27b0_keeps_the_resref_getresref_answers() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&WolfTemplate);
    let id = f.create_object(CREATURE_TYPE, "wolf", here(area), "", true, NO_PERM_DEATH_CLEAR);
    assert_ne!(id, OBJECT_INVALID);
    let answer = crate::game::combat::tests::call(
        &mut w,
        id,
        crate::scripting::commands::names::GET_RES_REF,
        &[Value::Object(id)],
    );
    assert_eq!(answer, [Value::String("wolf".into())]);
}

/// `CCArea::CreateObjectFromTemplate` (0x006861F0, 0x00686322 to 0x00686370): the object is set at the position's x and
/// y with the area's ground height (0x00685430) as its z, whatever z the position had.
#[test]
fn create_object_from_template_0x0068633d_takes_the_grounds_height() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    let mut l = here(area);
    l.position = Vec3::new(3.0, 4.0, 100.0);
    let id = f.create_object(PLACEABLE_TYPE, "chest", l, "", true, NO_PERM_DEATH_CLEAR);
    assert_eq!(f.world.get(id).unwrap().position, Vec3::new(3.0, 4.0, 7.0));
}

/// `CreateObject` (0x00669550) keeps a non-zero `bNoPermDeath` as the pooled creature's +0xBD8, and a zero leaves it unset.
#[test]
fn a_pooled_creature_keeps_a_nonzero_no_perm_death() {
    let mut w = World::default();
    let (area, first, second) = pooled(&mut w);
    let mut f = Functions::new(&mut w);
    assert_eq!(f.create_object(32, "hurlock", here(area), "", true, 1), first);
    assert_eq!(f.world.get(first).unwrap().state.get("no_perm_death"), Some(&1));
    assert_eq!(
        f.create_object(32, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR),
        second
    );
    assert_eq!(f.world.get(second).unwrap().state.get("no_perm_death"), None);
}

/// `CREATEOBJECT` (0x00669550, 0x0066977A): a creature made new has no pool reference (+0xB60 null), so a non-zero
/// `bNoPermDeath` is not kept by it.
#[test]
fn create_object_0x0066977a_a_new_creature_does_not_keep_no_perm_death() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    let id = f.create_object(CREATURE_TYPE, "wolf", here(area), "", true, 1);
    assert_ne!(id, OBJECT_INVALID);
    assert_eq!(f.world.get(id).unwrap().state.get("no_perm_death"), None);
}

/// `CREATEOBJECT` (0x00669550, 0x006696A3 to 0x006696C4): the factory is given `(int)(log(nType) / log(2)) + 1`, the
/// mask's highest set bit: creature and placeable together make a placeable, creature with a lower bit a creature.
#[test]
fn create_object_0x006696a3_makes_the_type_of_the_masks_highest_bit() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    let both = f.create_object(
        CREATURE_TYPE | PLACEABLE_TYPE,
        "chest",
        here(area),
        "",
        true,
        NO_PERM_DEATH_CLEAR,
    );
    assert_eq!(f.world.get(both).map(|o| o.kind), Some(ObjectType::Placeable));
    let low = f.create_object(CREATURE_TYPE | 4, "wolf", here(area), "", true, NO_PERM_DEATH_CLEAR);
    assert_eq!(f.world.get(low).map(|o| o.kind), Some(ObjectType::Creature));
}

/// `CREATEOBJECT` (0x00669550): a type of 0 or less has no type bit (the log is -inf or NaN), so nothing is made and
/// OBJECT_INVALID is the answer.
#[test]
fn create_object_0x006696a3_a_type_of_zero_or_less_makes_nothing() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let before = w.ids().len();
    let mut f = Functions::new(&mut w);
    for kind in [0, -1, i32::MIN] {
        assert_eq!(
            f.create_object(kind, "wolf", here(area), "", true, NO_PERM_DEATH_CLEAR),
            OBJECT_INVALID
        );
    }
    assert_eq!(f.world.ids().len(), before);
}

/// `CREATEOBJECT` (0x00669550, 0x00669714 to 0x00669734): the made object's orientation is the location's vector as it
/// is, not normalized, its z kept.
#[test]
fn create_object_0x00669734_takes_the_locations_vector_raw() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    let v = Vec3::new(0.0, 2.0, 1.0);
    let id = f.create_object(
        CREATURE_TYPE,
        "wolf",
        here(area).with_vector(v),
        "",
        true,
        NO_PERM_DEATH_CLEAR,
    );
    assert_eq!(f.world.get(id).unwrap().orientation, v);
}

/// `CREATEOBJECT` (0x00669550, 0x00669739 to 0x0066974B): the made object's slot 0x140, SetActive, is called with
/// `bSpawnActive != 0`, so a new object is active or inactive as asked.
#[test]
fn create_object_0x0066974b_makes_the_object_active_as_asked() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    let on = f.create_object(CREATURE_TYPE, "wolf", here(area), "", true, NO_PERM_DEATH_CLEAR);
    let off = f.create_object(CREATURE_TYPE, "wolf", here(area), "", false, NO_PERM_DEATH_CLEAR);
    assert!(f.world.get(on).unwrap().active);
    assert!(!f.world.get(off).unwrap().active);
}

/// `CREATEOBJECT` (0x00669550, 0x0066974D to 0x00669754): an empty override script skips `SetEventScript`, so the object
/// keeps its template's script.
#[test]
fn create_object_0x00669754_an_empty_script_leaves_the_templates() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    f.data = Some(&LeverTemplate);
    let id = f.create_object(PLACEABLE_TYPE, "lever", here(area), "", true, NO_PERM_DEATH_CLEAR);
    assert_eq!(f.world.get(id).unwrap().script, "lever_script");
    let over = f.create_object(PLACEABLE_TYPE, "lever", here(area), "mine", true, NO_PERM_DEATH_CLEAR);
    assert_eq!(f.world.get(over).unwrap().script, "mine");
}

/// A pool with nothing available gives nothing; a member made available again (`SetActive(false)`, 0x006B5D90 ->
/// 0x0069E300) is the one taken next.
#[test]
fn an_exhausted_pool_gives_nothing_and_a_freed_member_is_reused() {
    let mut w = World::default();
    let (area, first, second) = pooled(&mut w);
    let mut f = Functions::new(&mut w);
    assert_eq!(
        f.create_object(32, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR),
        first
    );
    assert_eq!(
        f.create_object(32, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR),
        second
    );
    assert_eq!(
        f.create_object(32, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR),
        OBJECT_INVALID
    );
    f.world.set_active(first, false);
    assert!(
        f.world.get_pool_available(first),
        "SetActive(false) frees a pooled creature"
    );
    assert_eq!(
        f.create_object(32, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR),
        first
    );
    // Being active is not being available: the second, active and taken, stays taken.
    assert!(!f.world.get_pool_available(second));
}

/// `CCArea::CreateObject` (0x00687830, 0x006878DE to 0x006878E7): a slot whose creature no longer exists
/// (`GetCreatureById` null) is passed over for the next slot's.
#[test]
fn create_object_0x006878e5_passes_over_a_slot_whose_creature_is_gone() {
    let mut w = World::default();
    let (area, first, second) = pooled(&mut w);
    w.destroy(first);
    let mut f = Functions::new(&mut w);
    assert_eq!(
        f.create_object(CREATURE_TYPE, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR),
        second
    );
}

/// `CCArea::CreateObject` (0x00687830, 0x00687886 and 0x00687896): the pool map is keyed by the resref's text with its
/// extension kept (`ResRef::ToString` 0x00A29EE0), so `hurlock.utc` is not the pool `hurlock`: the factory makes a new
/// creature and the pool's members stay available.
#[test]
fn create_object_0x00687896_keys_the_pool_with_the_extension_kept() {
    let mut w = World::default();
    let (area, first, second) = pooled(&mut w);
    let mut f = Functions::new(&mut w);
    let made = f.create_object(CREATURE_TYPE, "hurlock.utc", here(area), "", true, NO_PERM_DEATH_CLEAR);
    assert_ne!(made, OBJECT_INVALID);
    assert!(made != first && made != second);
    assert!(f.world.get_pool_available(first) && f.world.get_pool_available(second));
}

/// `SetActive(false)` frees a pooled creature unless its head is gone (the appearance's +0x5D).
#[test]
fn a_decapitated_pooled_creature_is_not_freed_by_being_deactivated() {
    let mut w = World::default();
    let (_, first, second) = pooled(&mut w);
    w.set_pool_available(first, false);
    w.set_pool_available(second, false);
    w.get_mut(second).unwrap().creature.decapitated = true;
    w.set_active(first, false);
    w.set_active(second, false);
    assert!(w.get_pool_available(first));
    assert!(!w.get_pool_available(second));
}

/// `ResetPooledCreature` (0x006AB900): a taken corpse has its health back (the health handler revives it) and the team it
/// began with.
#[test]
fn a_taken_corpse_is_reset() {
    let mut w = World::default();
    let (area, first, _) = pooled(&mut w);
    {
        let o = w.get_mut(first).unwrap();
        o.state.insert("team", 7);
        o.state.insert("team_original", 2);
        o.properties
            .insert((crate::game::combat::HEALTH, crate::world::properties::TOTAL), 30.0);
    }
    w.set_dead_for_test(first, true);
    assert!(w.creature_dead(first));
    let mut f = Functions::new(&mut w);
    assert_eq!(
        f.create_object(32, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR),
        first
    );
    assert!(!f.world.creature_dead(first));
    assert_eq!(f.world.get(first).unwrap().state.get("team"), Some(&2));
}

/// The pool's slots: `CreatePool` 0x00687410 opens `size` empty slots, in the loading mode only, for 1 to 50 and a template with no
/// pool yet; `CreatePoolCreatures` 0x00687570 fills each with a parked, tagged, inactive, available creature.
#[test]
fn a_pool_is_opened_empty_and_filled_at_the_load() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = Functions::new(&mut w);
    assert!(!f.create_pool(area, "wolf", 3), "not outside the loading mode");
    f.world.interface.game_mode = GameMode::Loading;
    assert!(!f.create_pool(area, "wolf", 0));
    assert!(!f.create_pool(area, "wolf", 51));
    assert!(f.create_pool(area, "wolf.utc", 3));
    assert!(!f.create_pool(area, "Wolf.utc", 3), "that pool exists");
    // The key is the exact resource text, extension and all (`CCArea::CreatePool` 0x0068749B): `wolf` is another pool.
    assert!(f.create_pool(area, "wolf", 1));
    assert_eq!(f.world.pool(area, "wolf").map(<[u32]>::len), Some(1));
    assert_eq!(
        f.world.pool(area, "wolf.utc"),
        Some(&[crate::world::pool::EMPTY_SLOT; 3][..])
    );
    assert_eq!(f.world.first_available_pooled(area, "wolf.utc"), None);
    f.create_pool_creatures(area);
    let slots = f.world.pool(area, "wolf.utc").unwrap().to_vec();
    assert_eq!(slots.len(), 3);
    for (i, id) in slots.iter().enumerate() {
        let o = f.world.get(*id).expect("made");
        assert_eq!(o.tag, format!("pool_wolf{i}"));
        assert!(!o.active);
        assert_eq!(o.position, crate::world::pool::PARKING);
        assert!(f.world.get_pool_available(*id));
    }
    // Again: no slot is empty, nothing more is made.
    let count = f.world.ids().len();
    f.create_pool_creatures(area);
    assert_eq!(f.world.ids().len(), count);
}

/// An area with a pool of `size` empty slots of `template`, opened in the loading mode as `CreatePool` (0x00687410) needs.
fn area_with_pool(w: &mut World, template: &str, size: i32) -> u32 {
    let area = area_with(w);
    w.interface.game_mode = GameMode::Loading;
    assert!(w.create_pool(area, template, size));
    area
}

/// `CCArea::CreatePoolCreatures` (0x00687570): each empty slot (-1, 0x0068769F) gets a creature made from the pool's template
/// (`CreateObjectFromTemplate(6, ...)`, 0x006876BB), its id written into the slot (0x0068770A).
#[test]
fn create_pool_creatures_0x00687570_fills_each_empty_slot_with_a_creature() {
    let mut w = World::default();
    let area = area_with_pool(&mut w, "wolf.utc", 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    f.create_pool_creatures(area);
    let slots = f.world.pool(area, "wolf.utc").unwrap().to_vec();
    assert_eq!(slots.len(), 2);
    for id in &slots {
        assert_ne!(*id, crate::world::pool::EMPTY_SLOT);
        let o = f.world.get(*id).expect("made");
        assert_eq!(o.kind, ObjectType::Creature);
        assert_eq!(o.resref, "wolf");
    }
    // The slots are walked from index 0 up (0x0068779A): the first slot's creature is made first.
    assert!(slots[0] < slots[1]);
}

/// `CCArea::CreatePoolCreatures` (0x00687570): a slot holding an id is passed over (the JNZ at 0x006876A2): a member already
/// there keeps its slot and its tag, and a second call makes nothing.
#[test]
fn create_pool_creatures_0x00687570_leaves_filled_slots_alone() {
    let mut w = World::default();
    let area = area_with_pool(&mut w, "wolf.utc", 1);
    let member = w.add(ObjectType::Creature, "old_wolf", "wolf", area, Vec3::ZERO);
    w.ensure_pool_ref(member, "wolf.utc");
    w.add_pooled_object(area, member);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    f.create_pool_creatures(area);
    let slots = f.world.pool(area, "wolf.utc").unwrap().to_vec();
    assert_eq!(slots[1], member);
    assert_eq!(f.world.get(member).unwrap().tag, "old_wolf");
    let count = f.world.ids().len();
    f.create_pool_creatures(area);
    assert_eq!(f.world.ids().len(), count);
    assert_eq!(f.world.pool(area, "wolf.utc").unwrap(), &slots[..]);
}

/// `CCArea::CreatePoolCreatures` (0x00687570): the creatures are made at (65505, 65505, 0) (0x00B07ECC at 0x006875B0, FLDZ at
/// 0x006875CB).
#[test]
fn create_pool_creatures_0x00687570_makes_them_at_the_parking_place() {
    let mut w = World::default();
    let area = area_with_pool(&mut w, "wolf.utc", 1);
    let mut f = Functions::new(&mut w);
    f.create_pool_creatures(area);
    let id = f.world.pool(area, "wolf.utc").unwrap()[0];
    assert_eq!(f.world.get(id).unwrap().position, crate::world::pool::PARKING);
}

/// `CCArea::CreatePoolCreatures` (0x00687570): the pool reference is ensured (0x0069FCC0) with the pool's key, the map's text as
/// `CreatePool` made it (`ResRef::ToString`, lower case), not the script's spelling; it is available.
#[test]
fn create_pool_creatures_0x00687570_names_the_reference_with_the_pools_key() {
    let mut w = World::default();
    let area = area_with_pool(&mut w, "Wolf.UTC", 1);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    f.create_pool_creatures(area);
    let id = f.world.pool(area, "wolf.utc").unwrap()[0];
    assert_eq!(
        f.world.get(id).unwrap().creature.pool,
        Some(crate::world::pool::PoolRef {
            name: "wolf.utc".to_owned(),
            available: true
        })
    );
}

/// `CCArea::CreatePoolCreatures` (0x00687570): the tag is `pool_`, the key less its last four characters
/// (`ECString::Left(len - 4)` 0x004C30F0), and the slot's index (`SetTag` 0x00696590), counting the pool's slots.
#[test]
fn create_pool_creatures_0x00687570_tags_by_stem_and_slot_index() {
    let mut w = World::default();
    let area = area_with_pool(&mut w, "Wolf.utc", 3);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    f.create_pool_creatures(area);
    let tags: Vec<String> = f
        .world
        .pool(area, "wolf.utc")
        .unwrap()
        .iter()
        .map(|id| f.world.get(*id).unwrap().tag.clone())
        .collect();
    assert_eq!(tags, ["pool_wolf0", "pool_wolf1", "pool_wolf2"]);
}

/// `CCArea::CreatePoolCreatures` (0x00687570): each creature ends inactive (`SetActive(false)`, slot 0x140 at 0x00687792), and
/// so available to `CreateObject` (0x00687830).
#[test]
fn create_pool_creatures_0x00687570_leaves_them_inactive_and_available() {
    let mut w = World::default();
    let area = area_with_pool(&mut w, "wolf.utc", 2);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    f.create_pool_creatures(area);
    let slots = f.world.pool(area, "wolf.utc").unwrap().to_vec();
    for id in &slots {
        assert!(!f.world.get(*id).unwrap().active);
        assert!(f.world.get_pool_available(*id));
    }
    assert_eq!(f.world.first_available_pooled(area, "wolf.utc"), Some(slots[0]));
}

/// `CCArea::CreatePoolCreatures` (0x00687570): a template that does not load (the factory's null, JZ at 0x006876C4) leaves its
/// slots -1, and the walk goes on to the other pools.
#[test]
fn create_pool_creatures_0x00687570_leaves_a_slot_empty_when_the_template_does_not_load() {
    let mut w = World::default();
    let area = area_with_pool(&mut w, "bear.utc", 2);
    assert!(w.create_pool(area, "wolf.utc", 1));
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    f.create_pool_creatures(area);
    assert_eq!(
        f.world.pool(area, "bear.utc"),
        Some(&[crate::world::pool::EMPTY_SLOT; 2][..])
    );
    let wolf = f.world.pool(area, "wolf.utc").unwrap()[0];
    assert!(f.world.get(wolf).is_some());
}

/// `CCArea::CreatePoolCreatures` (0x00687570): only the area's own map (`this`+0x1D0, 0x006875D7) is walked; another area's
/// pool keeps its empty slots.
#[test]
fn create_pool_creatures_0x00687570_fills_only_the_areas_pools() {
    let mut w = World::default();
    let area = area_with_pool(&mut w, "wolf.utc", 1);
    let other = w.add(ObjectType::Area, "other", "other", w.module(), Vec3::ZERO);
    assert!(w.create_pool(other, "wolf.utc", 1));
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    f.create_pool_creatures(area);
    assert_ne!(
        f.world.pool(area, "wolf.utc").unwrap()[0],
        crate::world::pool::EMPTY_SLOT
    );
    assert_eq!(
        f.world.pool(other, "wolf.utc"),
        Some(&[crate::world::pool::EMPTY_SLOT][..])
    );
}

/// `CCArea::CreatePoolCreatures` (0x00687570): the template is the pool's key made a resref (`CResRef::FromWString` of the
/// node's string, 0x00687668), the lower-case text `CreatePool` stored (`ResRef::ToString`, 0x00687489): a pool the script
/// opened as `Wolf.UTC` makes its creatures from `wolf`.
#[test]
fn create_pool_creatures_0x00687570_makes_them_from_the_pools_lower_case_key() {
    let mut w = World::default();
    let area = area_with_pool(&mut w, "Wolf.UTC", 1);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    f.create_pool_creatures(area);
    let id = f.world.pool(area, "wolf.utc").unwrap()[0];
    let o = f.world.get(id).expect("made from wolf.utc");
    assert_eq!(o.kind, ObjectType::Creature);
    assert_eq!(o.resref, "wolf");
}

/// `CCArea::CreatePoolCreatures` (0x00687570): an area whose map holds no pool (the count at +0x1DC is 0, JZ at 0x006875D1)
/// makes nothing.
#[test]
fn create_pool_creatures_0x00687570_makes_nothing_for_an_area_without_pools() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let count = w.ids().len();
    let mut f = Functions::new(&mut w);
    f.data = Some(&Factory);
    f.create_pool_creatures(area);
    assert_eq!(f.world.ids().len(), count);
    assert_eq!(f.world.pool(area, "wolf.utc"), None);
}

/// A save's pool members rejoin the pool in the order the area loads them (`AddPooledObject` 0x00687360 appends once and fills
/// no slot), with the availability byte they were saved with (0x405F; the reference's constructor 0x0069F870 leaves it true where
/// the save has none); a pool already open is not reopened.
#[test]
fn a_saves_pool_is_restored_with_its_availability() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let a = w.add(
        ObjectType::Creature,
        "pool_ghoul0",
        "ghoul",
        area,
        Vec3::new(1.0, 1.0, 0.0),
    );
    let b = w.add(
        ObjectType::Creature,
        "pool_ghoul1",
        "ghoul",
        area,
        Vec3::new(2.0, 1.0, 0.0),
    );
    let c = w.add(
        ObjectType::Creature,
        "pool_ghoul2",
        "ghoul",
        area,
        Vec3::new(3.0, 1.0, 0.0),
    );
    for (id, available) in [(a, Some(false)), (b, None), (c, Some(true))] {
        w.ensure_pool_ref(id, "ghoul");
        if let Some(available) = available {
            w.set_pool_available(id, available);
        }
        w.add_pooled_object(area, id);
        w.add_pooled_object(area, id);
    }
    assert_eq!(w.pool(area, "Ghoul"), Some(&[a, b, c][..]), "appended once, in order");
    assert_eq!(w.first_available_pooled(area, "ghoul"), Some(b));
    w.interface.game_mode = GameMode::Loading;
    let mut f = Functions::new(&mut w);
    assert!(!f.create_pool(area, "ghoul", 5), "the area's pool exists");
}

/// A pooled creature dead for the corpse time is deactivated and so freed, never destroyed (UpdateCorpseDecay 0x006BC670 ends with
/// slot 0x140(0); DecayCorpse 0x006B98E0 skips a creature with a pool reference).
#[test]
fn a_pooled_corpse_is_freed_at_the_end_of_its_decay_and_not_destroyed() {
    let mut w = World::default();
    let (area, first, _) = pooled(&mut w);
    let mut f = Functions::new(&mut w);
    assert_eq!(
        f.create_object(32, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR),
        first
    );
    f.world.set_dead_for_test(first, true);
    f.world.get_mut(first).unwrap().creature.decay.dead_ms = 59_000.0;
    // Its death effect, DEATH raised: UpdateCorpseDecay decays nothing else (0x006BC691).
    f.world
        .get_mut(first)
        .unwrap()
        .effects
        .push(crate::game::effects::EffectData {
            duration_type: crate::game::effects::DURATION_DEATH,
            marks: vec![0, 0, 0, 1],
            ..Default::default()
        });
    f.world.now += 2.0;
    crate::game::combat::decay::decay_corpses(&mut f, 2.0);
    f.world.destroy_due();
    let o = f.world.get(first).expect("a pooled creature is not destroyed");
    assert!(!o.active);
    assert!(f.world.get_pool_available(first));
    assert_eq!(f.world.first_available_pooled(area, "hurlock"), Some(first));
}

/// GetResRef (0x006594E0) reads the wide string at +0x1CC, which `CCCreature::LoadTemplate` (0x006A27B0) filled from the resref it
/// was given: for a pooled creature, `CreatePoolCreatures` gave it the pool's resource as `CreatePool` had it, extension and all.
#[test]
fn a_pooled_creatures_resref_is_its_pools_resource() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let plain = w.add(ObjectType::Creature, "t", "hurlock", area, Vec3::ZERO);
    let pooled = w.add(ObjectType::Creature, "pool_hurlock0", "hurlock", area, Vec3::ZERO);
    w.ensure_pool_ref(pooled, "hurlock.utc");
    let answer = |w: &mut World, o: u32| crate::game::combat::tests::call(w, plain, 208, &[Value::Object(o)]);
    assert_eq!(answer(&mut w, plain), [Value::String("hurlock".into())]);
    assert_eq!(answer(&mut w, pooled), [Value::String("hurlock.utc".into())]);
}

#[test]
fn nearest_by_tag() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let me = world.add(ObjectType::Creature, "guard", "guard", area, Vec3::ZERO);
    let far = world.add(ObjectType::Placeable, "guard", "guard", area, Vec3::new(9.0, 0.0, 0.0));
    let near = world.add(ObjectType::Creature, "GUARD", "guard", area, Vec3::new(2.0, 0.0, 0.0));
    world.add(
        ObjectType::Creature,
        "guard",
        "guard",
        world.module(),
        Vec3::new(1.0, 0.0, 0.0),
    );
    let ops = |include| {
        vec![
            int(include),
            s("guard"),
            object(0),
            Op::Action {
                command: UT_GET_NEAREST_OBJECT_BY_TAG,
                args: 3,
            },
        ]
    };
    assert_eq!(run(&mut world, me, ops(0)), [Value::Object(near)]);
    assert_eq!(run(&mut world, me, ops(1)), [Value::Object(me)]);
    // An inactive one is found as well (the exe's filter: inactive only fails with no tag).
    world.get_mut(near).unwrap().active = false;
    assert_eq!(run(&mut world, me, ops(0)), [Value::Object(near)]);
    world.get_mut(near).unwrap().tag = "other".into();
    assert_eq!(run(&mut world, me, ops(0)), [Value::Object(far)]);
}

#[test]
fn facing_orientation_and_angles() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::new(0.0, 5.0, 0.0));
    // SetFacingObject(a, b): b is north, the engine angle 0 (the script's 180).
    run(
        &mut world,
        a,
        vec![
            int(1),
            object(b),
            object(a),
            Op::Action {
                command: SET_FACING_OBJECT,
                args: 3,
            },
        ],
    );
    assert!(world.get(a).unwrap().facing().abs() < 1e-3);
    // GetAngleBetweenObjects: ahead. Then b moved west, to a's left when facing north.
    let angle = |world: &mut World| {
        run(
            world,
            a,
            vec![
                object(b),
                object(a),
                Op::Action {
                    command: GET_ANGLE_BETWEEN_OBJECTS,
                    args: 2,
                },
            ],
        )
    };
    assert!(matches!(angle(&mut world)[..], [Value::Float(f)] if f.abs() < 1e-3 || (f - 360.0).abs() < 1e-3));
    world.get_mut(b).unwrap().position = Vec3::new(-5.0, 0.0, 0.0);
    assert!(matches!(angle(&mut world)[..], [Value::Float(f)] if (f - 90.0).abs() < 1e-3));
    // SetFacingPosition toward the east (270, read back as -90), and its orientation.
    run(
        &mut world,
        a,
        vec![
            float(3.0),
            float(0.0),
            float(0.0),
            object(a),
            Op::Action {
                command: SET_FACING_POSITION,
                args: 2,
            },
        ],
    );
    assert!((world.get(a).unwrap().facing() + 90.0).abs() < 1e-3);
    let o = run(
        &mut world,
        a,
        vec![
            object(a),
            Op::Action {
                command: GET_ORIENTATION,
                args: 1,
            },
        ],
    );
    assert!(matches!(o[..], [Value::Float(x), Value::Float(y), _] if (x - 1.0).abs() < 1e-5 && y.abs() < 1e-5));
    // SetOrientation to the south: the engine angle 180 (the script's 0).
    run(
        &mut world,
        a,
        vec![
            float(0.0),
            float(-1.0),
            float(0.0),
            object(a),
            Op::Action {
                command: SET_ORIENTATION,
                args: 2,
            },
        ],
    );
    assert!((world.get(a).unwrap().facing().abs() - 180.0).abs() < 1e-3);
    // Each kept for the host to move what shows it (a once); then SetPosition(b, ...).
    assert_eq!(world.placed, [a]);
    run(
        &mut world,
        a,
        vec![
            int(1),
            float(1.0),
            float(2.0),
            float(3.0),
            object(b),
            Op::Action {
                command: SET_POSITION,
                args: 3,
            },
        ],
    );
    assert_eq!(world.get(b).unwrap().position, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(world.placed, [a, b]);
}

/// SetFacingObject(facer, target, bInvert) called as a script calls it; `invert` None leaves bInvert out (two arguments).
fn set_facing_object(world: &mut World, facer: u32, target: u32, invert: Option<i32>) {
    let mut ops: Vec<Op> = invert.map(int).into_iter().collect();
    ops.extend([object(target), object(facer)]);
    ops.push(Op::Action {
        command: SET_FACING_OBJECT,
        args: if invert.is_some() { 3 } else { 2 },
    });
    run(world, facer, ops);
}

/// A facer at the origin facing south and a target at `at`, in one area.
fn facer_and_target(at: Vec3) -> (World, u32, u32) {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "b", "b", area, at);
    world.get_mut(a).unwrap().orientation = Vec3::new(0.0, -1.0, 0.0);
    (world, a, b)
}

fn near(v: Vec3, w: Vec3) -> bool {
    (v - w).length() < 1e-5
}

/// 0x00655790: an active creature turns to normalize(target - facer) through the facing apply (0x006558F7): a target
/// to the east is the engine angle -90, the orientation (1, 0, 0); the place is reported.
#[test]
fn set_facing_object_turns_a_creature_toward_the_target() {
    let (mut world, a, b) = facer_and_target(Vec3::new(5.0, 0.0, 0.0));
    set_facing_object(&mut world, a, b, Some(1));
    let o = world.get(a).unwrap();
    assert!((o.facing() + 90.0).abs() < 1e-3);
    assert!(near(o.orientation, Vec3::new(1.0, 0.0, 0.0)));
    assert_eq!(world.placed, [a]);
}

/// bInvert FALSE negates the normalized direction (0x006558C9 to 0x006558EC): a target to the east is faced away from, west.
#[test]
fn set_facing_object_with_invert_false_faces_away() {
    let (mut world, a, b) = facer_and_target(Vec3::new(5.0, 0.0, 0.0));
    set_facing_object(&mut world, a, b, Some(0));
    let o = world.get(a).unwrap();
    assert!((o.facing() - 90.0).abs() < 1e-3);
    assert!(near(o.orientation, Vec3::new(-1.0, 0.0, 0.0)));
}

/// bInvert is popped for more than two arguments alone; without it it is 1 (0x006557E2), toward the target.
#[test]
fn set_facing_object_without_invert_faces_the_target() {
    let (mut world, a, b) = facer_and_target(Vec3::new(0.0, 5.0, 0.0));
    set_facing_object(&mut world, a, b, None);
    let o = world.get(a).unwrap();
    assert!(o.facing().abs() < 1e-3);
    assert!(near(o.orientation, Vec3::new(0.0, 1.0, 0.0)));
}

/// A facer or a target that is no game object (`GetGameObjectById` null, 0x00655826 and 0x0065583F) does nothing: the
/// orientation is kept and no place is reported.
#[test]
fn set_facing_object_with_a_missing_object_does_nothing() {
    let (mut world, a, b) = facer_and_target(Vec3::new(5.0, 0.0, 0.0));
    let b_before = world.get(b).unwrap().orientation;
    set_facing_object(&mut world, a, OBJECT_INVALID, Some(1));
    set_facing_object(&mut world, a, 9999, Some(1));
    set_facing_object(&mut world, 9999, b, Some(1));
    assert_eq!(world.get(a).unwrap().orientation, Vec3::new(0.0, -1.0, 0.0));
    assert_eq!(world.get(b).unwrap().orientation, b_before);
    assert!(world.placed.is_empty());
}

/// An area, the module or the party, as target or facer, is found but its slot 0x18 (AsCCObject, 0x00655833 and
/// 0x0065584C) answers null: nothing is done.
#[test]
fn set_facing_object_ignores_an_area_the_module_and_the_party() {
    let (mut world, a, b) = facer_and_target(Vec3::new(5.0, 0.0, 0.0));
    let area = world.get(a).unwrap().area;
    for other in [area, world.module(), world.party()] {
        set_facing_object(&mut world, a, other, Some(1));
        let before = world.get(other).map(|o| o.orientation);
        set_facing_object(&mut world, other, b, Some(1));
        assert_eq!(world.get(other).map(|o| o.orientation), before);
    }
    assert_eq!(world.get(a).unwrap().orientation, Vec3::new(0.0, -1.0, 0.0));
    assert!(world.placed.is_empty());
}

/// The direction is taken in 3D (0x006558A9): an inactive facer stores it as it is (`ScriptBackend::SetFacing` 0x00655170),
/// so a target 3 m east and 4 m up gives (0.6, 0, 0.8).
#[test]
fn set_facing_object_keeps_the_height_for_an_inactive_facer() {
    let (mut world, a, b) = facer_and_target(Vec3::new(3.0, 0.0, 4.0));
    world.get_mut(a).unwrap().active = false;
    set_facing_object(&mut world, a, b, Some(1));
    assert!(near(world.get(a).unwrap().orientation, Vec3::new(0.6, 0.0, 0.8)));
    // Inverted: (-0.6, 0, -0.8).
    set_facing_object(&mut world, a, b, Some(0));
    assert!(near(world.get(a).unwrap().orientation, Vec3::new(-0.6, 0.0, -0.8)));
}

/// A target on the facer's spot: `Vector3::Normalized` (0x00451A30) answers (1, 0, 0), east (-90); inverted, west (90).
#[test]
fn set_facing_object_onto_the_same_spot_faces_east_or_west() {
    let (mut world, a, b) = facer_and_target(Vec3::ZERO);
    set_facing_object(&mut world, a, b, Some(1));
    assert!((world.get(a).unwrap().facing() + 90.0).abs() < 1e-3);
    set_facing_object(&mut world, a, b, Some(0));
    assert!((world.get(a).unwrap().facing() - 90.0).abs() < 1e-3);
}

/// The exe's shape tests (0x004EB340, 0x004EB3B0, 0x004EB240): on the ground, the object's personal space added; a
/// cone's centre strictly between its edges, or its space touching one.
#[test]
fn the_shapes_as_the_exe_measures_them() {
    let l = Location {
        area: 1,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    };
    // A sphere: z is not read, the space is added, the bound kept.
    assert!(in_shape(Vec3::new(0.0, 5.0, 40.0), 0.0, SHAPE_SPHERE, &l, 5.0, 0.0));
    assert!(in_shape(Vec3::new(0.0, 5.3, 0.0), 0.35, SHAPE_SPHERE, &l, 5.0, 0.0));
    assert!(!in_shape(Vec3::new(0.0, 5.4, 0.0), 0.35, SHAPE_SPHERE, &l, 5.0, 0.0));
    // A cone along facing 0 (+y), 60 degrees wide, 10 long.
    assert!(in_shape(Vec3::new(0.0, 10.3, 0.0), 0.35, SHAPE_CONE, &l, 60.0, 10.0));
    assert!(!in_shape(Vec3::new(0.0, -1.0, 0.0), 0.35, SHAPE_CONE, &l, 60.0, 10.0));
    // Just outside the 30-degree edge, at 5 m: in by its space, out without one.
    let (s, c) = 32.0f32.to_radians().sin_cos();
    let beside = Vec3::new(5.0 * s, 5.0 * c, 0.0);
    assert!(in_shape(beside, 0.35, SHAPE_CONE, &l, 60.0, 10.0));
    assert!(!in_shape(beside, 0.0, SHAPE_CONE, &l, 60.0, 10.0));
    // At the apex: in, with a space or without (the foot on an edge is the point itself, 0 from it).
    assert!(in_shape(Vec3::ZERO, 0.35, SHAPE_CONE, &l, 60.0, 10.0));
    assert!(in_shape(Vec3::ZERO, 0.0, SHAPE_CONE, &l, 60.0, 10.0));
    // Behind the apex, by more than a space: out.
    assert!(!in_shape(Vec3::new(0.0, -0.5, 0.0), 0.35, SHAPE_CONE, &l, 60.0, 10.0));
    // Wider than 180 holds nothing; the location's orientation vector turns it (along +x is the angle -90).
    assert!(!in_shape(Vec3::new(0.0, 5.0, 0.0), 0.35, SHAPE_CONE, &l, 200.0, 10.0));
    let east = Location {
        orientation: Some(Vec3::new(1.0, 0.0, 0.0)),
        ..l
    };
    assert!(in_shape(Vec3::new(5.0, 0.0, 0.0), 0.0, SHAPE_CONE, &east, 60.0, 10.0));
    assert!(!in_shape(Vec3::new(0.0, 5.0, 0.0), 0.0, SHAPE_CONE, &east, 60.0, 10.0));
    assert!(!in_shape(Vec3::new(0.0, 5.0, 0.0), 0.0, 3, &l, 60.0, 10.0));
}

/// 0x004EAF10: a foot strictly inside the segment is on it, at the perpendicular's squared length on the ground.
#[test]
fn foot_on_segment_inside_is_on_it_at_the_perpendicular() {
    assert_eq!(
        foot_on_segment(Vec3::new(1.0, 2.0, 0.0), Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0)),
        (true, 4.0)
    );
}

/// 0x004EAF10: both ends are kept (a dot product of 0, and one equal to the squared length).
#[test]
fn foot_on_segment_keeps_both_ends() {
    assert_eq!(
        foot_on_segment(Vec3::new(0.0, 3.0, 0.0), Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0)),
        (true, 9.0)
    );
    assert_eq!(
        foot_on_segment(Vec3::new(4.0, 3.0, 0.0), Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0)),
        (true, 9.0)
    );
}

/// 0x004EAF10: a foot before the start or past the end is off, its distance to the foot on the line still given.
#[test]
fn foot_on_segment_off_either_end_still_gives_the_distance() {
    assert_eq!(
        foot_on_segment(Vec3::new(-1.0, 2.0, 0.0), Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0)),
        (false, 4.0)
    );
    assert_eq!(
        foot_on_segment(Vec3::new(5.0, 2.0, 0.0), Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0)),
        (false, 4.0)
    );
}

/// 0x004EAF10: the length and the distance are on the ground, the dot product takes z: a rise of 4 against a height of 3
/// puts the foot at the end (4 + 12 = 16, the ground length's square), a height of 4 past it.
#[test]
fn foot_on_segment_dot_product_takes_z_the_lengths_do_not() {
    assert_eq!(
        foot_on_segment(Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO, Vec3::new(4.0, 0.0, 4.0)),
        (true, 13.0)
    );
    assert_eq!(
        foot_on_segment(Vec3::new(1.0, 2.0, 4.0), Vec3::ZERO, Vec3::new(4.0, 0.0, 4.0)),
        (false, 20.0)
    );
}

/// 0x004EAF10: a NaN dot product is off the segment, as is an infinite height against no rise (0 times infinity).
#[test]
fn foot_on_segment_nan_is_off() {
    let (on, squared) = foot_on_segment(Vec3::new(1.0, 2.0, f32::NAN), Vec3::ZERO, Vec3::new(4.0, 0.0, 1.0));
    assert!(!on && squared.is_nan());
    let (on, squared) = foot_on_segment(Vec3::new(1.0, 2.0, f32::INFINITY), Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0));
    assert!(!on && squared.is_nan());
}

/// 0x004EAF10: a segment of no length is on (0 <= 0 <= 0), its distance NaN (the share 0/0).
#[test]
fn foot_on_segment_of_no_length_is_on_with_no_distance() {
    let (on, squared) = foot_on_segment(
        Vec3::new(3.0, 4.0, 5.0),
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(1.0, 1.0, 1.0),
    );
    assert!(on && squared.is_nan());
}

/// 0x004EB240 (0x004EB2C1, 0x004EB2D4): either end strictly inside the circle is enough. The foot of the origin falls off
/// this segment (behind its near end), so the end alone decides, in either order.
#[test]
fn segment_meets_circle_an_end_inside_meets() {
    let (near, far) = (Vec3::new(0.5, 0.0, 0.0), Vec3::new(5.0, 5.0, 0.0));
    assert!(touches_edge(near, far, Vec3::ZERO, 1.0));
    assert!(touches_edge(far, near, Vec3::ZERO, 1.0));
}

/// 0x004EB240: an end exactly on the circle is not inside (`<` at 0x004EB2C1 and 0x004EB2D4), and with the foot off the
/// segment nothing else meets; a radius just over takes it.
#[test]
fn segment_meets_circle_an_end_on_the_circle_alone_does_not_meet() {
    let (on, far) = (Vec3::new(1.0, 0.0, 0.0), Vec3::new(5.0, 0.0, 0.0));
    assert!(!touches_edge(on, far, Vec3::ZERO, 1.0));
    assert!(!touches_edge(far, on, Vec3::ZERO, 1.0));
    assert!(touches_edge(on, far, Vec3::ZERO, 1.0001));
}

/// 0x004EB2FA to 0x004EB315: both ends outside, the foot on the segment at most the radius away meets: a tangent at exactly
/// the radius does, a radius just short or a segment just farther does not.
#[test]
fn segment_meets_circle_the_foot_within_the_radius_meets() {
    let (p, end) = (Vec3::new(-3.0, 1.0, 0.0), Vec3::new(3.0, 1.0, 0.0));
    assert!(touches_edge(p, end, Vec3::ZERO, 1.0));
    assert!(touches_edge(p, end, Vec3::ZERO, 1.5));
    assert!(!touches_edge(p, end, Vec3::ZERO, 0.999));
    assert!(!touches_edge(
        Vec3::new(-3.0, 1.01, 0.0),
        Vec3::new(3.0, 1.01, 0.0),
        Vec3::ZERO,
        1.0
    ));
}

/// 0x004EB317: both ends outside and the foot off the segment is false, though the segment's line runs through the circle.
#[test]
fn segment_meets_circle_a_foot_off_the_segment_does_not_meet() {
    let (p, end) = (Vec3::new(2.0, 0.0, 0.0), Vec3::new(5.0, 0.0, 0.0));
    assert!(!touches_edge(p, end, Vec3::ZERO, 1.5));
    assert!(!touches_edge(end, p, Vec3::ZERO, 1.5));
    // The same line through the circle, now spanning it: the foot is on it.
    assert!(touches_edge(Vec3::new(-5.0, 0.0, 0.0), end, Vec3::ZERO, 1.5));
}

/// 0x004EB26E to 0x004EB2AF: the ends' distances read x and y alone, so an end far above or below the centre, on the ground
/// within the radius, is inside.
#[test]
fn segment_meets_circle_an_ends_height_is_not_read() {
    let far = Vec3::new(5.0, 5.0, 0.0);
    for z in [-100.0, 0.0, 100.0] {
        assert!(touches_edge(Vec3::new(0.5, 0.0, z), far, Vec3::ZERO, 1.0), "{z}");
        assert!(
            !touches_edge(Vec3::new(1.5, 0.0, z), far, Vec3::new(0.0, 0.0, z), 1.0),
            "{z}"
        );
    }
}

/// 0x004EB2C1, 0x004EB2D7, 0x004EB315: every compare is false on unordered. A NaN centre or radius meets nothing, and a
/// segment through the circle with a NaN end (the other end outside) does not meet: its foot is off (0x004EAF10).
#[test]
fn segment_meets_circle_nan_meets_nothing() {
    let (p, end) = (Vec3::new(-3.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0));
    assert!(touches_edge(p, end, Vec3::ZERO, 1.0));
    assert!(!touches_edge(p, end, Vec3::new(f32::NAN, 0.0, 0.0), 1.0));
    assert!(!touches_edge(p, end, Vec3::ZERO, f32::NAN));
    assert!(!touches_edge(Vec3::new(f32::NAN, 0.0, 0.0), end, Vec3::ZERO, 1.0));
}

/// 0x004EB3B0 through 0x004EB240 to 0x004EAF10: a cone's edges are at the apex's height, so an object's height adds nothing
/// to the foot's dot product, unless infinite (0 times infinity): then its space touching an edge does not take it.
#[test]
fn cone_edge_touch_reads_the_objects_height_only_when_infinite() {
    let l = Location {
        area: 1,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    };
    let (s, c) = 32.0f32.to_radians().sin_cos();
    assert!(in_shape(
        Vec3::new(5.0 * s, 5.0 * c, 40.0),
        0.35,
        SHAPE_CONE,
        &l,
        60.0,
        10.0
    ));
    assert!(!in_shape(
        Vec3::new(5.0 * s, 5.0 * c, f32::INFINITY),
        0.35,
        SHAPE_CONE,
        &l,
        60.0,
        10.0
    ));
}

/// Fixture: a cone's apex.
const APEX: Vec3 = Vec3::ZERO;
/// Fixture: along +y, the bearing 0.
const NORTH: Vec3 = Vec3::new(0.0, 1.0, 0.0);

/// 0x004EB3B0: a width below 0, above 180 or NaN holds nothing; 0 and 180 are taken.
#[test]
fn in_cone_2d_takes_widths_from_0_to_180_only() {
    let ahead = Vec3::new(0.0, 5.0, 0.0);
    assert!(!in_cone_2d(ahead, 0.0, APEX, NORTH, -1.0, 10.0));
    assert!(!in_cone_2d(ahead, 0.0, APEX, NORTH, CONE_WIDEST + 1.0, 10.0));
    assert!(!in_cone_2d(ahead, 0.0, APEX, NORTH, f32::NAN, 10.0));
    assert!(in_cone_2d(ahead, 0.0, APEX, NORTH, 0.0, 10.0));
    assert!(in_cone_2d(ahead, 0.0, APEX, NORTH, CONE_WIDEST, 10.0));
}

/// 0x004EB3B0: in reach when within the length plus the space of the apex, the bound kept.
#[test]
fn in_cone_2d_reach_is_length_plus_space_bound_kept() {
    assert!(in_cone_2d(Vec3::new(0.0, 10.5, 0.0), 0.5, APEX, NORTH, 60.0, 10.0));
    assert!(!in_cone_2d(Vec3::new(0.0, 10.6, 0.0), 0.5, APEX, NORTH, 60.0, 10.0));
}

/// 0x004EB3B0: a centre strictly between the edges is in with no space; the left edge is at the bearing plus the half.
#[test]
fn in_cone_2d_takes_a_centre_between_its_edges() {
    let at = |degrees: f32| {
        let (s, c) = degrees.to_radians().sin_cos();
        Vec3::new(-5.0 * s, 5.0 * c, 0.0)
    };
    assert!(in_cone_2d(at(0.0), 0.0, APEX, NORTH, 60.0, 10.0));
    assert!(in_cone_2d(at(20.0), 0.0, APEX, NORTH, 60.0, 10.0));
    assert!(in_cone_2d(at(-20.0), 0.0, APEX, NORTH, 60.0, 10.0));
    assert!(!in_cone_2d(at(40.0), 0.0, APEX, NORTH, 60.0, 10.0));
    assert!(!in_cone_2d(at(-40.0), 0.0, APEX, NORTH, 60.0, 10.0));
    // Along +x (the bearing -90).
    assert!(in_cone_2d(
        Vec3::new(5.0, 0.0, 0.0),
        0.0,
        APEX,
        Vec3::new(1.0, 0.0, 0.0),
        60.0,
        10.0
    ));
    assert!(!in_cone_2d(
        Vec3::new(0.0, 5.0, 0.0),
        0.0,
        APEX,
        Vec3::new(1.0, 0.0, 0.0),
        60.0,
        10.0
    ));
}

/// 0x004EB3B0: the bearing is ToAngle of the vector as given: its length and height do not matter, a zero vector bears 0.
#[test]
fn in_cone_2d_bears_along_the_vector_as_given() {
    assert!(in_cone_2d(
        Vec3::new(5.0, 0.0, 0.0),
        0.0,
        APEX,
        Vec3::new(3.0, 0.0, 0.0),
        60.0,
        10.0
    ));
    assert!(in_cone_2d(
        Vec3::new(0.0, 5.0, 0.0),
        0.0,
        APEX,
        Vec3::new(0.0, 7.0, 2.0),
        60.0,
        10.0
    ));
    assert!(in_cone_2d(Vec3::new(0.0, 5.0, 0.0), 0.0, APEX, Vec3::ZERO, 60.0, 10.0));
    assert!(!in_cone_2d(
        Vec3::new(0.0, -5.0, 0.0),
        0.0,
        APEX,
        Vec3::ZERO,
        60.0,
        10.0
    ));
}

/// 0x004EB3B0 through 0x004EB240: a centre outside the edges is in by its space meeting one, out without.
#[test]
fn in_cone_2d_takes_a_space_meeting_an_edge() {
    // 2 degrees outside the 30-degree edge at 5 m: about 0.17 from it.
    let (s, c) = 32.0f32.to_radians().sin_cos();
    let beside = Vec3::new(-5.0 * s, 5.0 * c, 0.0);
    assert!(in_cone_2d(beside, 0.2, APEX, NORTH, 60.0, 10.0));
    assert!(!in_cone_2d(beside, 0.1, APEX, NORTH, 60.0, 10.0));
    assert!(!in_cone_2d(beside, 0.0, APEX, NORTH, 60.0, 10.0));
}

/// 0x004EB3B0: a centre on an edge's line within its length is in with no space (the foot is the centre, 0 away), at
/// its far end too.
#[test]
fn in_cone_2d_takes_a_centre_on_an_edge() {
    assert!(in_cone_2d(Vec3::new(0.0, 5.0, 0.0), 0.0, APEX, NORTH, 0.0, 10.0));
    assert!(in_cone_2d(Vec3::new(0.0, 10.0, 0.0), 0.0, APEX, NORTH, 0.0, 10.0));
}

/// 0x004EB3B0: behind the apex only a circle with the apex strictly inside it is in.
#[test]
fn in_cone_2d_behind_the_apex_only_by_reaching_past_it() {
    assert!(in_cone_2d(Vec3::new(0.0, -0.3, 0.0), 0.35, APEX, NORTH, 60.0, 10.0));
    assert!(!in_cone_2d(Vec3::new(0.0, -0.35, 0.0), 0.35, APEX, NORTH, 60.0, 10.0));
    assert!(!in_cone_2d(Vec3::new(0.0, -0.5, 0.0), 0.35, APEX, NORTH, 60.0, 10.0));
}

/// 0x004EB3B0: a width of 0 is a line: beside it is in only by the space.
#[test]
fn in_cone_2d_of_no_width_is_a_line() {
    assert!(!in_cone_2d(Vec3::new(1.0, 5.0, 0.0), 0.0, APEX, NORTH, 0.0, 10.0));
    assert!(!in_cone_2d(Vec3::new(1.0, 5.0, 0.0), 0.5, APEX, NORTH, 0.0, 10.0));
    assert!(in_cone_2d(Vec3::new(1.0, 5.0, 0.0), 1.0, APEX, NORTH, 0.0, 10.0));
}

/// 0x004EB3B0: the widest cone is the half-disc in front of the apex.
#[test]
fn in_cone_2d_widest_is_the_half_disc_ahead() {
    assert!(in_cone_2d(
        Vec3::new(9.0, 1.0, 0.0),
        0.0,
        APEX,
        NORTH,
        CONE_WIDEST,
        10.0
    ));
    assert!(in_cone_2d(
        Vec3::new(-9.0, 1.0, 0.0),
        0.0,
        APEX,
        NORTH,
        CONE_WIDEST,
        10.0
    ));
    assert!(!in_cone_2d(
        Vec3::new(9.0, -1.0, 0.0),
        0.0,
        APEX,
        NORTH,
        CONE_WIDEST,
        10.0
    ));
    assert!(!in_cone_2d(
        Vec3::new(0.0, -5.0, 0.0),
        0.0,
        APEX,
        NORTH,
        CONE_WIDEST,
        10.0
    ));
}

/// 0x004EB3B0: heights do not count while finite; an infinite one makes the edge's foot NaN, so a circle in only by
/// touching an edge is out, while a centre between the edges is still in.
#[test]
fn in_cone_2d_reads_heights_only_when_infinite() {
    let (s, c) = 32.0f32.to_radians().sin_cos();
    let low = Vec3::new(0.0, 0.0, -3.0);
    assert!(in_cone_2d(
        Vec3::new(-5.0 * s, 5.0 * c, 40.0),
        0.35,
        low,
        NORTH,
        60.0,
        10.0
    ));
    assert!(!in_cone_2d(
        Vec3::new(-5.0 * s, 5.0 * c, f32::INFINITY),
        0.35,
        low,
        NORTH,
        60.0,
        10.0
    ));
    assert!(in_cone_2d(
        Vec3::new(0.0, 5.0, f32::INFINITY),
        0.0,
        low,
        NORTH,
        60.0,
        10.0
    ));
}

/// 0x00670EB0 to 0x004EB3B0: a location with no vector bears along its facing's (turned to a vector and back).
#[test]
fn in_shape_cone_bears_along_the_locations_vector() {
    let west = Location {
        area: 1,
        position: Vec3::ZERO,
        facing: 90.0,
        orientation: None,
    };
    assert!(in_shape(Vec3::new(-5.0, 0.0, 0.0), 0.0, SHAPE_CONE, &west, 60.0, 10.0));
    assert!(!in_shape(Vec3::new(5.0, 0.0, 0.0), 0.0, SHAPE_CONE, &west, 60.0, 10.0));
    let south = Location {
        orientation: Some(Vec3::new(0.0, -2.0, 0.0)),
        ..west
    };
    assert!(in_shape(Vec3::new(0.0, -5.0, 0.0), 0.0, SHAPE_CONE, &south, 60.0, 10.0));
}

#[test]
fn shapes() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let at = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let south = world.add(ObjectType::Creature, "s", "s", area, Vec3::new(0.0, -4.0, 0.0));
    let north = world.add(ObjectType::Creature, "n", "n", area, Vec3::new(0.0, 4.0, 0.0));
    let far = world.add(ObjectType::Creature, "f", "f", area, Vec3::new(0.0, -20.0, 0.0));
    let thing = world.add(ObjectType::Placeable, "p", "p", area, Vec3::new(1.0, 0.0, 0.0));
    world.set_dead_for_test(north, true);
    // Facing south: the engine angle 180.
    world.get_mut(at).unwrap().set_facing(180.0);
    let shape = |shape, a, b, dead| {
        vec![
            int(dead),
            float(0.0),
            float(b),
            float(a),
            // GetLocation(OBJECT_SELF), facing 0: the south.
            object(0),
            Op::Action {
                command: GET_LOCATION,
                args: 1,
            },
            int(shape),
            int(32),
            Op::Action {
                command: GET_OBJECTS_IN_SHAPE,
                args: 7,
            },
        ]
    };
    let ids = |v: Vec<Value>| match &v[..] {
        [Value::Array(_, e)] => e.to_vec().iter().filter_map(Value::object).collect::<Vec<_>>(),
        _ => panic!("{v:?}"),
    };
    // The area's list in x order; these all stand at x 0, the newest first.
    assert_eq!(
        ids(run(&mut world, at, shape(SHAPE_SPHERE, 5.0, 0.0, 0))),
        [north, south, at]
    );
    assert_eq!(ids(run(&mut world, at, shape(SHAPE_SPHERE, 5.0, 0.0, 1))), [south, at]);
    assert_eq!(
        ids(run(&mut world, at, shape(SHAPE_CONE, 60.0, 30.0, 0))),
        [far, south, at]
    );
    assert_eq!(ids(run(&mut world, at, shape(SHAPE_CONE, 60.0, 10.0, 0))), [south, at]);
    // FilterObjectsInShape over the area's objects (GetObjectsInArea), of placeables.
    let filter = vec![
        int(0),
        float(0.0),
        float(0.0),
        float(2.0),
        object(0),
        Op::Action {
            command: GET_LOCATION,
            args: 1,
        },
        int(SHAPE_SPHERE),
        int(512),
        s(""),
        object(area),
        Op::Action {
            command: GET_OBJECTS_IN_AREA,
            args: 2,
        },
        Op::Action {
            command: FILTER_OBJECTS_IN_SHAPE,
            args: 8,
        },
    ];
    assert_eq!(ids(run(&mut world, at, filter)), [thing]);
}

/// GetObjectsInShape, or FilterObjectsInShape over `among`, at Location(area, (x, y, 0), facing) with the kind mask, the
/// shape, fA, fB, fC and bExcludeDead: the ids of the array it answers.
fn objects_in_shape(
    world: &mut World,
    among: Option<&[u32]>,
    (kind, shape): (i32, i32),
    (area, x, y, facing): (u32, f32, f32, f32),
    Vec3 { x: a, y: b, z: c }: Vec3,
    dead: i32,
) -> Vec<u32> {
    let mut ops = vec![int(dead), float(c), float(b), float(a)];
    ops.extend(location(area, x, y, facing));
    ops.extend([int(shape), int(kind)]);
    if let Some(ids) = among {
        ops.push(Op::Const(Value::array(
            OBJECTS,
            ids.iter().map(|&i| Value::Object(i)).collect(),
        )));
    }
    ops.push(Op::Action {
        command: if among.is_some() {
            FILTER_OBJECTS_IN_SHAPE
        } else {
            GET_OBJECTS_IN_SHAPE
        },
        args: 7 + u8::from(among.is_some()),
    });
    let caller = world.module();
    match &run(world, caller, ops)[..] {
        [Value::Array(_, e)] => e.to_vec().iter().filter_map(Value::object).collect(),
        v => panic!("{v:?}"),
    }
}

/// Fixture: the type mask of placeables (`OBJECT_TYPE_PLACEABLE`).
const PLACEABLES: i32 = 512;
/// Fixture: the type mask of creatures (`OBJECT_TYPE_CREATURE`).
const CREATURES: i32 = 32;
/// Fixture: the type mask of items (`OBJECT_TYPE_ITEM`).
const ITEMS: i32 = 64;

/// 0x00670EB0: GetObjectsInShape walks the location's area's list (+0x690) in x order, equal x the newest first; an
/// object of another area is never taken, though it stands in the shape.
#[test]
fn objects_in_shape_walks_the_areas_list_in_x_order() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let other = area_with(&mut world);
    let three = world.add(ObjectType::Placeable, "a", "a", area, Vec3::new(3.0, 0.0, 0.0));
    let one = world.add(ObjectType::Placeable, "b", "b", area, Vec3::new(1.0, 0.0, 0.0));
    let two = world.add(ObjectType::Placeable, "c", "c", area, Vec3::new(2.0, 0.0, 0.0));
    let one_later = world.add(ObjectType::Placeable, "d", "d", area, Vec3::new(1.0, 1.0, 0.0));
    let _away = world.add(ObjectType::Placeable, "e", "e", other, Vec3::ZERO);
    let found = objects_in_shape(
        &mut world,
        None,
        (PLACEABLES, SHAPE_SPHERE),
        (area, 0.0, 0.0, 0.0),
        Vec3::new(10.0, 0.0, 0.0),
        0,
    );
    assert_eq!(found, [one_later, one, two, three]);
}

/// 0x00670EB0: GetObjectsInShape at a location whose area is no area answers nothing.
#[test]
fn objects_in_shape_of_no_area_is_empty() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let thing = world.add(ObjectType::Placeable, "a", "a", area, Vec3::ZERO);
    let shape = (PLACEABLES, SHAPE_SPHERE);
    assert!(
        objects_in_shape(
            &mut world,
            None,
            shape,
            (OBJECT_INVALID, 0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0),
            0
        )
        .is_empty()
    );
    assert!(
        objects_in_shape(
            &mut world,
            None,
            shape,
            (thing, 0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0),
            0
        )
        .is_empty()
    );
}

/// 0x00670EB0: FilterObjectsInShape keeps the array's order and repeats, whatever area each is in, with no area asked.
#[test]
fn filter_objects_in_shape_keeps_the_arrays_order_in_any_area() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let other = area_with(&mut world);
    let a = world.add(ObjectType::Placeable, "a", "a", area, Vec3::new(1.0, 0.0, 0.0));
    let b = world.add(ObjectType::Placeable, "b", "b", other, Vec3::new(-1.0, 0.0, 0.0));
    let among = [b, a, b];
    let found = objects_in_shape(
        &mut world,
        Some(&among),
        (PLACEABLES, SHAPE_SPHERE),
        (OBJECT_INVALID, 0.0, 0.0, 0.0),
        Vec3::new(10.0, 0.0, 0.0),
        0,
    );
    assert_eq!(found, [b, a, b]);
}

/// 0x00670EB0: an id naming no object is left out.
#[test]
fn filter_objects_in_shape_leaves_out_an_id_of_nothing() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Placeable, "a", "a", area, Vec3::ZERO);
    let among = [a, 0x7FFF_0000, a];
    let found = objects_in_shape(
        &mut world,
        Some(&among),
        (PLACEABLES, SHAPE_SPHERE),
        (area, 0.0, 0.0, 0.0),
        Vec3::new(10.0, 0.0, 0.0),
        0,
    );
    assert_eq!(found, [a, a]);
}

/// 0x006710CD (slot 0x6C of +0x70, `CCObject::IsActive` 0x00699FA0): an object not active is left out, and so is one
/// active with its deactivation pending, of the area's list and of an array alike.
#[test]
fn objects_in_shape_leaves_out_the_inactive() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let on = world.add(ObjectType::Placeable, "a", "a", area, Vec3::ZERO);
    let off = world.add(ObjectType::Placeable, "b", "b", area, Vec3::new(1.0, 0.0, 0.0));
    let going = world.add(ObjectType::Placeable, "c", "c", area, Vec3::new(2.0, 0.0, 0.0));
    world.get_mut(off).unwrap().active = false;
    world.get_mut(going).unwrap().deactivating = true;
    assert!(world.get(going).unwrap().active);
    let all = [on, off, going];
    for among in [None, Some(&all[..])] {
        let found = objects_in_shape(
            &mut world,
            among,
            (PLACEABLES, SHAPE_SPHERE),
            (area, 0.0, 0.0, 0.0),
            Vec3::new(10.0, 0.0, 0.0),
            0,
        );
        assert_eq!(found, [on], "{among:?}");
    }
}

/// 0x006711AC to 0x004EB340: the object's personal space (slot 0x9C) widens its circle: a creature, of the default
/// [`crate::game::combat::attack::reach::APPEARANCE_RADIUS`], is in a sphere whose radius its centre is past; a placeable, of none,
/// at the same place is not.
#[test]
fn objects_in_shape_sphere_takes_the_objects_personal_space() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let past = 5.0 + crate::game::combat::attack::reach::APPEARANCE_RADIUS / 2.0;
    let creature = world.add(ObjectType::Creature, "a", "a", area, Vec3::new(0.0, past, 0.0));
    let placeable = world.add(ObjectType::Placeable, "b", "b", area, Vec3::new(0.0, past, 0.0));
    let among = [creature, placeable];
    let found = objects_in_shape(
        &mut world,
        Some(&among),
        (CREATURES | PLACEABLES, SHAPE_SPHERE),
        (area, 0.0, 0.0, 0.0),
        Vec3::new(5.0, 0.0, 0.0),
        0,
    );
    assert_eq!(found, [creature]);
}

/// 0x00670EB0: only objects whose type bit is in the mask are kept.
#[test]
fn objects_in_shape_keeps_the_types_of_the_mask() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let placeable = world.add(ObjectType::Placeable, "a", "a", area, Vec3::ZERO);
    let creature = world.add(ObjectType::Creature, "b", "b", area, Vec3::new(1.0, 0.0, 0.0));
    let at = (area, 0.0, 0.0, 0.0);
    let kind =
        |world: &mut World, mask| objects_in_shape(world, None, (mask, SHAPE_SPHERE), at, Vec3::new(10.0, 0.0, 0.0), 0);
    assert_eq!(kind(&mut world, PLACEABLES), [placeable]);
    assert_eq!(kind(&mut world, CREATURES), [creature]);
    assert_eq!(kind(&mut world, PLACEABLES | CREATURES), [placeable, creature]);
    assert!(kind(&mut world, ITEMS).is_empty());
}

/// 0x00670EB0: bExcludeDead leaves out any object at or below 0 health (`ForScript_IsDead` 0x00695300): a dead creature,
/// a placeable with no health, an item; without it they are kept.
#[test]
fn objects_in_shape_excludes_whatever_is_dead() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let dead = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let living = world.add(ObjectType::Creature, "b", "b", area, Vec3::new(1.0, 0.0, 0.0));
    let broken = world.add(ObjectType::Placeable, "c", "c", area, Vec3::new(2.0, 0.0, 0.0));
    let whole = world.add(ObjectType::Placeable, "d", "d", area, Vec3::new(3.0, 0.0, 0.0));
    let item = world.add(ObjectType::Item, "e", "e", area, Vec3::new(4.0, 0.0, 0.0));
    world.set_dead_for_test(dead, true);
    world.set_dead_for_test(living, false);
    world.get_mut(whole).unwrap().state.insert("health", 5);
    let mask = (CREATURES | PLACEABLES | ITEMS, SHAPE_SPHERE);
    let at = (area, 0.0, 0.0, 0.0);
    assert_eq!(
        objects_in_shape(&mut world, None, mask, at, Vec3::new(10.0, 0.0, 0.0), 1),
        [living, whole]
    );
    assert_eq!(
        objects_in_shape(&mut world, None, mask, at, Vec3::new(10.0, 0.0, 0.0), 0),
        [dead, living, broken, whole, item]
    );
}

/// 0x00670EB0 to 0x004EB340: a sphere of radius fA about the location's position, on the ground, the bound kept.
#[test]
fn objects_in_shape_sphere_is_fa_about_the_location_on_the_ground() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let edge = world.add(ObjectType::Placeable, "a", "a", area, Vec3::new(5.0, 2.0, 0.0));
    let _beyond = world.add(ObjectType::Placeable, "b", "b", area, Vec3::new(5.1, 2.0, 0.0));
    let high = world.add(ObjectType::Placeable, "c", "c", area, Vec3::new(0.0, 3.0, 40.0));
    let found = objects_in_shape(
        &mut world,
        None,
        (PLACEABLES, SHAPE_SPHERE),
        (area, 0.0, 2.0, 0.0),
        Vec3::new(5.0, 0.0, 0.0),
        0,
    );
    assert_eq!(found, [high, edge]);
}

/// 0x00670EB0 to 0x004EB3B0: a cone at the location along its facing's vector, fA its width, fB its length.
#[test]
fn objects_in_shape_cone_is_fa_wide_and_fb_long_along_the_location() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let off_axis = world.add(ObjectType::Placeable, "a", "a", area, Vec3::new(-5.0, 2.0, 0.0));
    let ahead = world.add(ObjectType::Placeable, "b", "b", area, Vec3::new(-5.0, 0.0, 0.0));
    let far = world.add(ObjectType::Placeable, "c", "c", area, Vec3::new(-11.0, 0.0, 0.0));
    let _behind = world.add(ObjectType::Placeable, "d", "d", area, Vec3::new(5.0, 0.0, 0.0));
    // Facing 90: west, along -x. Equal x come newest first.
    let west = (area, 0.0, 0.0, 90.0);
    let cone = (PLACEABLES, SHAPE_CONE);
    assert_eq!(
        objects_in_shape(&mut world, None, cone, west, Vec3::new(60.0, 10.0, 0.0), 0),
        [ahead, off_axis]
    );
    assert_eq!(
        objects_in_shape(&mut world, None, cone, west, Vec3::new(10.0, 60.0, 0.0), 0),
        [far, ahead]
    );
}

/// 0x00670EB0: a shape other than sphere or cone keeps nothing.
#[test]
fn objects_in_shape_of_another_shape_keeps_nothing() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let _a = world.add(ObjectType::Placeable, "a", "a", area, Vec3::ZERO);
    for shape in [0, 3] {
        let found = objects_in_shape(
            &mut world,
            None,
            (PLACEABLES, shape),
            (area, 0.0, 0.0, 0.0),
            Vec3::new(10.0, 10.0, 10.0),
            0,
        );
        assert!(found.is_empty());
    }
}

/// 0x00670EB0: fC is read by neither shape.
#[test]
fn objects_in_shape_reads_no_fc() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Placeable, "a", "a", area, Vec3::new(-3.0, 0.0, 0.0));
    for shape in [SHAPE_SPHERE, SHAPE_CONE] {
        for c in [0.0, -1.0, 1000.0] {
            let found = objects_in_shape(
                &mut world,
                None,
                (PLACEABLES, shape),
                (area, 0.0, 0.0, 90.0),
                Vec3::new(60.0, 10.0, c),
                0,
            );
            assert_eq!(found, [a], "{shape} {c}");
        }
    }
}

/// 0x00670EB0: the answer is an object array, empty when nothing is kept.
#[test]
fn objects_in_shape_answers_an_object_array_even_empty() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let mut ops = vec![int(0), float(0.0), float(0.0), float(1.0)];
    ops.extend(location(area, 0.0, 0.0, 0.0));
    ops.extend([
        int(SHAPE_SPHERE),
        int(PLACEABLES),
        Op::Action {
            command: GET_OBJECTS_IN_SHAPE,
            args: 7,
        },
    ]);
    let caller = world.module();
    let got = run(&mut world, caller, ops);
    assert!(
        matches!(&got[..], [Value::Array(k, e)] if *k == OBJECTS && e.is_empty()),
        "{got:?}"
    );
}

/// GetObjectsInArea (`GetObjectsInAreaOrAOE` 0x00672CC0, command 0x2C3): with no tag the area's own list, +0x690, in x order, an
/// object joining at an x already there before the others of it (`FindObjectIndexByX` 0x0067CD00, 0x0067CD83); with a tag
/// the module's tag index in its order (`GetObjectsInAreaByTag` 0x00601860), the objects of the area, the tag compared whole
/// and exactly (0x00601954).
#[test]
fn get_objects_in_area_by_the_exes_lists() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let other = area_with(&mut world);
    let a = world.add(ObjectType::Placeable, "tag", "a", area, Vec3::new(3.0, 0.0, 0.0));
    let b = world.add(ObjectType::Placeable, "x", "b", area, Vec3::new(1.0, 0.0, 0.0));
    let c = world.add(ObjectType::Placeable, "tag", "c", area, Vec3::new(1.0, 0.0, 0.0));
    let _away = world.add(ObjectType::Placeable, "tag", "d", other, Vec3::ZERO);
    let ids = |v: Vec<Value>| match &v[..] {
        [Value::Array(_, e)] => e.to_vec().iter().filter_map(Value::object).collect::<Vec<_>>(),
        _ => panic!("{v:?}"),
    };
    let call = |world: &mut World, tag: Option<&str>| {
        let mut ops = Vec::new();
        if let Some(t) = tag {
            ops.push(s(t));
        }
        ops.push(object(area));
        ops.push(Op::Action {
            command: GET_OBJECTS_IN_AREA,
            args: 1 + u8::from(tag.is_some()),
        });
        ids(run(world, a, ops))
    };
    // The area's controlled creature, made by `area_with` at x 500, is last.
    assert_eq!(call(&mut world, None)[..3], [c, b, a]);
    assert_eq!(call(&mut world, Some(""))[..3], [c, b, a]);
    // The index lists the newest first among equal tags.
    assert_eq!(call(&mut world, Some("tag")), [c, a]);
    // Compared exactly: another case is another tag.
    assert!(call(&mut world, Some("TAG")).is_empty());
}

/// DestroyObject (objects.md): never inside the script, the event delivered with the world's
/// next events; a non-destroyable object or the hero left with its destroy pending, so a later
/// call does nothing; the first delay wins; an area is not destroyed.
#[test]
fn destroy_by_its_event() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Placeable, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Placeable, "b", "b", area, Vec3::ZERO);
    // Still valid in the script that destroyed it.
    let got = run(
        &mut world,
        a,
        vec![
            object(a),
            Op::Action {
                command: IS_OBJECT_VALID,
                args: 1,
            },
            int(0),
            object(a),
            Op::Action {
                command: DESTROY_OBJECT,
                args: 2,
            },
        ],
    );
    assert_eq!(got, [I(1)]);
    assert_eq!(crate::world::destroy::due_at(&world, a), Some(0.0));
    run(
        &mut world,
        b,
        vec![
            int(1500),
            object(b),
            Op::Action {
                command: DESTROY_OBJECT,
                args: 2,
            },
        ],
    );
    while world.next_due().is_some() {}
    assert!(world.get(a).is_none());
    assert_eq!(world.destroyed, [a]);
    world.now = 1.0;
    while world.next_due().is_some() {}
    assert!(world.get(b).is_some());
    world.now = 2.0;
    while world.next_due().is_some() {}
    assert!(world.get(b).is_none());
    assert_eq!(world.destroyed, [a, b]);

    // Not destroyable: the event is dropped and the destroy stays pending.
    let c = world.add(ObjectType::Placeable, "c", "c", area, Vec3::ZERO);
    assert_eq!(call(&mut world, c, 215, &[O(c)]), [I(1)]);
    call(&mut world, c, 216, &[O(c), I(7)]);
    assert_eq!(world.get(c).unwrap().state["destroyable"], 1);
    call(&mut world, c, 216, &[O(c), I(0)]);
    assert_eq!(call(&mut world, c, 215, &[O(c)]), [I(0)]);
    call(&mut world, c, 214, &[O(c), I(0)]);
    world.next_due();
    assert!(world.get(c).is_some());
    call(&mut world, c, 216, &[O(c), I(1)]);
    call(&mut world, c, 214, &[O(c), I(0)]);
    world.next_due();
    assert!(world.get(c).is_some());

    // The hero: destroyable by its flag, but never destroyed.
    let hero = world.hero();
    assert_eq!(call(&mut world, c, 215, &[O(hero)]), [I(1)]);
    call(&mut world, c, 214, &[O(hero), I(0)]);
    world.next_due();
    assert!(world.get(hero).is_some());

    // The first delay wins.
    let d = world.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
    call(&mut world, d, 214, &[O(d), I(5000)]);
    call(&mut world, d, 214, &[O(d), I(0)]);
    world.next_due();
    assert!(world.get(d).is_some());
    world.now = 7.0;
    world.next_due();
    assert!(world.get(d).is_none());

    // An area, the module and the party: not destroyable, not destroyed, not set.
    for o in [area, world.module(), world.party()] {
        call(&mut world, c, 216, &[O(o), I(1)]);
        assert_eq!(call(&mut world, c, 215, &[O(o)]), [I(0)]);
        call(&mut world, c, 214, &[O(o), I(0)]);
        world.next_due();
        assert!(world.get(o).is_some_and(|x| !x.destroy_pending));
    }
}

/// A creature destroyed takes its body bag with it while the bag is still a body bag (+0x600, the test at 0x006BB17F in the
/// creature's destructor 0x006BAFE0).
#[test]
fn a_creature_destroyed_takes_its_body_bag() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let bag = world.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
    world.get_mut(c).unwrap().state.insert("body_bag", bag as i32);
    crate::world::objects::placeables::set_is_body_bag(&mut world, bag, 1);
    world.destroy(c);
    assert!(world.get(bag).is_none());
}

/// `~CCCreature` (0x006BAFE0) runs `RemoveFromArea` (0x006B6E60, CALL 0x006BB143) only where `CCObject::GetArea`
/// (0x00695CD0) finds an area (0x006BB13F): the creature in one has its path cleared (0x006B6E93), one in none does not.
#[test]
fn creature_destructor_0x006bafe0_takes_a_creature_out_of_its_area() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let placed = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let loose = world.add(ObjectType::Creature, "d", "d", world.module(), Vec3::ZERO);
    world.path_clears.clear();
    world.destroy(placed);
    world.destroy(loose);
    assert_eq!(world.path_clears, [placed]);
}

/// `~CCCreature` (0x006BAFE0) deletes its inventory (+0xBF0, 0x006BB28F) and equipment (+0xBE0, 0x006BB25F): the items it
/// holds go with it.
#[test]
fn creature_destructor_0x006bafe0_destroys_the_items_it_holds() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let item = world.add(ObjectType::Item, "i", "i", c, Vec3::ZERO);
    world.get_mut(c).unwrap().inventory.push(item);
    world.destroy(c);
    assert!(world.get(item).is_none());
}

/// `~CCCreature` (0x006BAFE0) ends the creature's barks (`CAmbientDialogManager::Clear(id, 0, 1)`, 0x006BB0F8),
/// the voice's fade cut, asked once.
#[test]
fn creature_destructor_0x006bafe0_ends_its_barks() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.bark_clears.clear();
    world.destroy(c);
    let clear = crate::conversation::BarkClear::of(c, true);
    assert_eq!(world.bark_clears.iter().filter(|b| **b == clear).count(), 1);
}

/// `~CCCreature` (0x006BAFE0) removes the creature's visual effects with `stopGracefully` false (`PUSH EBX`, zero, at
/// 0x006BB373; `RemoveEffectsOfObject` 0x0079EC20, CALL 0x006BB37C): each is destroyed at once (`DestroyEffect`, 0x0079EC8F),
/// no cessation played, and `~CCObject`'s graceful call after it finds none. Asked once.
#[test]
fn creature_destructor_0x006bafe0_destroys_its_visual_effects_at_once() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.vfx_removals.clear();
    world.destroy(c);
    assert_eq!(world.vfx_removals, [(c, false)]);
}

/// The body bag (+0x790) is left where it is no longer a body bag (+0x600 zero: `JZ` at 0x006BB185 skips its delete), as
/// the decay's step leaves it.
#[test]
fn creature_destructor_0x006bafe0_leaves_a_bag_that_is_no_longer_a_body_bag() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let bag = world.add(ObjectType::Placeable, "bag", "gen_ip_bodybag", area, Vec3::ZERO);
    world.get_mut(c).unwrap().state.insert("body_bag", bag as i32);
    crate::world::objects::placeables::set_is_body_bag(&mut world, bag, 0);
    world.destroy(c);
    assert!(world.get(bag).is_some());
}

/// SetTag and GetObjectByTag (objects.md): an empty tag and an area refused, "player" kept by
/// a creature of CharType 1 alone (the hero's); the tag compared exactly, cut at 64; the latest tagged first.
#[test]
fn tags_by_the_modules_index() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = area_with(&mut world);
    let hero = world.hero();
    world.get_mut(hero).unwrap().area = area;
    let a = world.add(ObjectType::Creature, "guard", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "guard", "b", area, Vec3::ZERO);
    let tag = |t: &str| Value::String(Arc::from(t));
    // The latest made first.
    assert_eq!(call(&mut world, a, 211, &[tag("guard"), I(0)]), [O(b)]);
    assert_eq!(call(&mut world, a, 211, &[tag("guard"), I(1)]), [O(a)]);
    assert_eq!(call(&mut world, a, 211, &[tag("guard"), I(-1)]), [O(OBJECT_INVALID)]);
    assert_eq!(call(&mut world, a, 211, &[tag("GUARD"), I(0)]), [O(OBJECT_INVALID)]);
    // Retagged with its own tag: now the latest.
    call(&mut world, a, 210, &[O(a), tag("guard")]);
    assert_eq!(call(&mut world, a, 211, &[tag("guard"), I(0)]), [O(a)]);
    // An empty tag and an area: nothing.
    call(&mut world, a, 210, &[O(a), tag("")]);
    assert_eq!(world.get(a).unwrap().tag, "guard");
    call(&mut world, a, 210, &[O(area), tag("elsewhere")]);
    assert_eq!(world.get(area).unwrap().tag, "area");
    // "player" refused but for the hero; the old tag put back as the latest.
    call(&mut world, b, 210, &[O(b), tag("player")]);
    assert_eq!(world.get(b).unwrap().tag, "guard");
    assert_eq!(call(&mut world, a, 211, &[tag("guard"), I(0)]), [O(b)]);
    call(&mut world, hero, 210, &[O(hero), tag("player")]);
    assert_eq!(world.get(hero).unwrap().tag, "player");
    // Cut at 64 characters on both sides.
    let long = "x".repeat(64);
    let c = world.add(ObjectType::Placeable, &format!("{long}a"), "c", area, Vec3::ZERO);
    assert_eq!(call(&mut world, a, 211, &[tag(&format!("{long}b")), I(0)]), [O(c)]);
}

/// SETTAG (0x006693E0) by a script: `SetTag(o, tag)`.
fn set_tag(world: &mut World, o: u32, tag: &str) {
    crate::game::combat::tests::call(world, o, SET_TAG, &[Value::Object(o), Value::String(Arc::from(tag))]);
}

/// GetObjectByTag(tag, nth) by a script.
fn by_tag(world: &mut World, tag: &str, nth: i32) -> Value {
    let caller = world.hero();
    let out = crate::game::combat::tests::call(
        world,
        caller,
        crate::scripting::commands::names::GET_OBJECT_BY_TAG,
        &[Value::String(Arc::from(tag)), Value::Int(nth)],
    );
    out[0].clone()
}

/// The wstring assignment at 0x006965C6: the tag is taken exactly as given, and the object is found by it and no longer by
/// its old tag.
#[test]
fn set_tag_0x006693e0_sets_the_tag_as_given() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "guard", "a", area, Vec3::ZERO);
    set_tag(&mut world, a, "Watcher_2 b");
    assert_eq!(world.get(a).unwrap().tag, "Watcher_2 b");
    assert_eq!(by_tag(&mut world, "Watcher_2 b", 0), Value::Object(a));
    assert_eq!(by_tag(&mut world, "guard", 0), Value::Object(OBJECT_INVALID));
}

/// 0x00600270 (at 0x006694D6) takes the object out of the module's tag index and 0x00602650 (at 0x0066950B) inserts it at
/// its tag's lower bound: it comes first among its tag, given its own tag again or another that others already hold.
#[test]
fn set_tag_0x006693e0_puts_the_object_first_among_its_tag() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "guard", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "guard", "b", area, Vec3::ZERO);
    let c = world.add(ObjectType::Placeable, "chest", "c", area, Vec3::ZERO);
    assert_eq!(by_tag(&mut world, "guard", 0), Value::Object(b));
    set_tag(&mut world, a, "guard");
    assert_eq!(by_tag(&mut world, "guard", 0), Value::Object(a));
    assert_eq!(by_tag(&mut world, "guard", 1), Value::Object(b));
    set_tag(&mut world, c, "guard");
    assert_eq!(by_tag(&mut world, "guard", 0), Value::Object(c));
    assert_eq!(by_tag(&mut world, "guard", 1), Value::Object(a));
}

/// `JBE` at 0x006694A1 on the string's length: an empty tag does nothing, the old tag kept and the index's order too.
#[test]
fn set_tag_0x006693e0_an_empty_tag_does_nothing() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "guard", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "guard", "b", area, Vec3::ZERO);
    set_tag(&mut world, a, "");
    assert_eq!(world.get(a).unwrap().tag, "guard");
    assert_eq!(by_tag(&mut world, "guard", 0), Value::Object(b));
}

/// 0x006694A5 (no game object) and 0x006694B6 (slot +0x18 null): an id naming nothing, an area, the module or the party is
/// left as it was.
#[test]
fn set_tag_0x006693e0_leaves_what_is_not_an_object() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let (module, party) = (world.module(), world.party());
    for o in [area, module, party] {
        let before = world.get(o).map(|x| x.tag.clone());
        assert!(before.is_some(), "{o}");
        set_tag(&mut world, o, "elsewhere");
        assert_eq!(world.get(o).map(|x| x.tag.clone()), before, "{o}");
    }
    set_tag(&mut world, 0xDEAD, "elsewhere");
    assert_eq!(by_tag(&mut world, "elsewhere", 0), Value::Object(OBJECT_INVALID));
}

/// `CCObject::SetTag` (0x00696590): "player" is taken only by a creature whose CharType (+0x7D4) is 1 (0x006965B0 to
/// 0x006965BD), whether or not it is the world's hero; the world's hero with another CharType, or a placeable, keeps its
/// old tag, and is put back in the index all the same (0x0066950B runs either way), first among that tag.
#[test]
fn set_tag_0x006693e0_player_only_for_a_creature_of_char_type_1() {
    use crate::world::creature::char_type::CHAR_TYPE;
    let mut world = World::default();
    let area = area_with(&mut world);
    let star = world.add(ObjectType::Creature, "star", "s", area, Vec3::ZERO);
    world.get_mut(star).unwrap().state.insert(CHAR_TYPE, 1);
    set_tag(&mut world, star, "player");
    assert_eq!(world.get(star).unwrap().tag, "player");

    let hero = world.hero();
    set_tag(&mut world, hero, "hero");
    world.get_mut(hero).unwrap().state.insert(CHAR_TYPE, 0);
    set_tag(&mut world, hero, "player");
    assert_eq!(world.get(hero).unwrap().tag, "hero");

    let a = world.add(ObjectType::Placeable, "chest", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Placeable, "chest", "b", area, Vec3::ZERO);
    world.get_mut(a).unwrap().state.insert(CHAR_TYPE, 1);
    set_tag(&mut world, a, "player");
    assert_eq!(world.get(a).unwrap().tag, "chest");
    assert_eq!(by_tag(&mut world, "chest", 0), Value::Object(a));
    assert_eq!(by_tag(&mut world, "chest", 1), Value::Object(b));
}

/// The compare at 0x004C0E10 is exact, case and all: "Player" is not "player", and any object takes it.
#[test]
fn set_tag_0x006693e0_other_tags_go_to_anything() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Placeable, "chest", "a", area, Vec3::ZERO);
    set_tag(&mut world, a, "Player");
    assert_eq!(world.get(a).unwrap().tag, "Player");
}

/// GetArea, GetNameStrref and HasConversation look the object up with GetObjectById: an area
/// or the module answers none; IsObjectValid takes an area but not the party.
#[test]
fn areas_are_not_objects_to_these() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert_eq!(call(&mut world, c, 223, &[O(c)]), [O(area)]);
    assert_eq!(call(&mut world, c, 223, &[O(area)]), [O(OBJECT_INVALID)]);
    assert_eq!(call(&mut world, c, 838, &[O(c)]), [I(-1)]);
    assert_eq!(call(&mut world, c, 838, &[O(area)]), [I(0)]);
    assert_eq!(call(&mut world, c, 838, &[O(OBJECT_INVALID)]), [I(0)]);
    world.get_mut(area).unwrap().state.insert("has_conversation", 1);
    assert_eq!(call(&mut world, c, 444, &[O(area)]), [I(0)]);
    assert_eq!(call(&mut world, c, 206, &[O(area)]), [I(1)]);
    let (module, party) = (world.module(), world.party());
    assert_eq!(call(&mut world, c, 206, &[O(module)]), [I(1)]);
    assert_eq!(call(&mut world, c, 206, &[O(party)]), [I(0)]);
}

/// HasConversation (0x0065DB60): an object whose dialog resref is set answers 1
/// (`ForScript_HasConversation` 0x00A29F60 non-zero, pushed as 1 at 0x0065DBB8).
#[test]
fn has_conversation_0x0065db60_an_object_with_a_dialog_answers_1() {
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::HAS_CONVERSATION;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    crate::world::area::load_template_dialog(world.get_mut(c).unwrap(), "Some_Talk");
    crate::world::area::load_template_dialog(world.get_mut(p).unwrap(), "statue_talk");
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(p)]), [I(1)]);
}

/// HasConversation (0x0065DB60): an object with no dialog, or an empty one, answers 0.
#[test]
fn has_conversation_0x0065db60_an_object_without_a_dialog_answers_0() {
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::HAS_CONVERSATION;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    crate::world::area::load_template_dialog(world.get_mut(p).unwrap(), "");
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(c)]), [I(0)]);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(p)]), [I(0)]);
}

/// HasConversation (0x0065DB60): an id `GetObjectById` (0x005D5BE0) does not find answers 0 (the `JZ` at 0x0065DB9C).
#[test]
fn has_conversation_0x0065db60_no_object_answers_0() {
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::HAS_CONVERSATION;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(OBJECT_INVALID)]), [I(0)]);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(c + 1000)]), [I(0)]);
}

/// HasConversation (0x0065DB60): an area, the module and the party are no `CCObject` to `GetObjectById` and answer 0,
/// whatever flag they carry.
#[test]
fn has_conversation_0x0065db60_an_area_the_module_or_the_party_answers_0() {
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::HAS_CONVERSATION;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let (module, party) = (world.module(), world.party());
    for o in [area, module, party] {
        if let Some(x) = world.get_mut(o) {
            x.state.insert("has_conversation", 1);
        }
        assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(o)]), [I(0)]);
    }
}

/// HasConversation (0x0065DB60) reads the object's current dialog (+0x3D8): an instance's empty Conversation over a
/// template's (`CCObject::ReadFields` 0x0069AAD0, CopyLowered at 0x0069B21F) answers 0, a set one over none 1.
#[test]
fn has_conversation_0x0065db60_follows_the_instance_conversation() {
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::HAS_CONVERSATION;
    use crate::world::area::{InstanceReactions, load_template_dialog};
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    load_template_dialog(world.get_mut(c).unwrap(), "template_dlg");
    let empty = InstanceReactions {
        conversation: Some(String::new()),
        ..InstanceReactions::default()
    };
    world.read_instance_reactions(c, &empty);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(c)]), [I(0)]);
    let set = InstanceReactions {
        conversation: Some("Instance_Dlg".into()),
        ..InstanceReactions::default()
    };
    world.read_instance_reactions(p, &set);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(p)]), [I(1)]);
}

/// GetPCSpeaker run by `caller` over the int `under`: what the stack holds after.
fn get_pc_speaker(world: &mut World, caller: u32, under: i32) -> Vec<Value> {
    run(
        world,
        caller,
        vec![
            int(under),
            Op::Action {
                command: GET_PC_SPEAKER,
                args: 0,
            },
        ],
    )
}

/// GetPCSpeaker (0x00661870): in a script run on a valid object, the controlled creature (GetControlledCreatureId
/// 0x005D5CA0 at 0x0066187F), a conversation or none.
#[test]
fn get_pc_speaker_0x00661870_answers_the_controlled_creature() {
    let mut world = World::default();
    let hero = world.hero();
    crate::game::party::selection::set_selection(&mut world, hero, false);
    assert_eq!(
        get_pc_speaker(&mut world, hero, 4),
        [Value::Int(4), Value::Object(hero)]
    );
}

/// No conversation state is read: a follower the player controls is answered rather than the hero, whoever runs the script
/// (a placeable, the module).
#[test]
fn get_pc_speaker_0x00661870_a_controlled_follower_is_answered_whoever_asks() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let follower = world.add(ObjectType::Creature, "f", "f", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    crate::game::party::selection::set_selection(&mut world, follower, false);
    let module = world.module();
    for caller in [hero, follower, p, module] {
        assert_eq!(
            get_pc_speaker(&mut world, caller, 4),
            [Value::Int(4), Value::Object(follower)],
            "caller {caller}"
        );
    }
}

/// A script run with no valid object (RunScript's flag clear, as Deprecated_ExecuteScript of a target not found runs it at
/// 0x00653E99, OBJECT_SELF invalid): OBJECT_INVALID (the -1 at 0x00661870, the `JNZ` at 0x00661877 skipping the call), though
/// a creature is controlled.
#[test]
fn get_pc_speaker_0x00661870_a_script_on_no_object_answers_invalid() {
    let mut world = World::default();
    let hero = world.hero();
    crate::game::party::selection::set_selection(&mut world, hero, false);
    assert_eq!(
        get_pc_speaker(&mut world, OBJECT_INVALID, 4),
        [Value::Int(4), Value::Object(OBJECT_INVALID)]
    );
}

/// StackPushObject (0x00A2D980, called at 0x0066188B) and no pop: the values beneath stay, in their order, the object above.
#[test]
fn get_pc_speaker_0x00661870_pops_nothing_and_pushes_one_object() {
    let mut world = World::default();
    let hero = world.hero();
    crate::game::party::selection::set_selection(&mut world, hero, false);
    let got = run(
        &mut world,
        hero,
        vec![
            int(7),
            float(1.5),
            Op::Action {
                command: GET_PC_SPEAKER,
                args: 0,
            },
        ],
    );
    assert_eq!(got, [Value::Int(7), Value::Float(1.5), Value::Object(hero)]);
}

/// Templates for CreateObject: a demon's.
struct Templates;

impl crate::world::game::Data for Templates {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        // A template whose DialogResRef the file spells with capitals.
        if resref == "talker.utc" {
            return Some(crate::world::game::ObjectTemplate {
                tag: "talker".into(),
                dialog: "PRE100_Talker_Main".into(),
                head_morph: "dm_talker.mor".into(),
                ..Default::default()
            });
        }
        (resref == "bhm600cr_demon.utc").then(|| {
            let mut locals = crate::world::state::script_variables::Locals::default();
            locals.ints.insert("CREATURE_SPAWNED".into(), 0);
            crate::world::game::ObjectTemplate {
                tag: "the_demon".into(),
                script: "bhm600cr_demon".into(),
                locals,
                state: vec![("group", 3), ("team", 2), ("rank", 3)],
                abilities: vec![90081, 90102],
                perception_range: Some(30.0),
                appearance: 27,
                dialog: "bhm600_demon_new".into(),
                sound_set: "ss_monster_demon_rage".into(),
                head_morph: String::new(),
            }
        })
    }
}

fn create(world: &mut World, area: u32, template: &str, script: &str, active: i32) -> u32 {
    let ops = vec![
        int(0),
        int(active),
        s(script),
        float(0.0),
        float(1.0),
        float(2.0),
        float(0.0),
        object(area),
        Op::Action {
            command: LOCATION_COMMAND,
            args: 3,
        },
        Op::Const(Value::Resource(Arc::from(template))),
        int(32),
        Op::Action {
            command: CREATE_OBJECT,
            args: 6,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = area;
    let mut functions = Functions::new(world);
    functions.data = Some(&Templates);
    machine.run(&script, &mut functions).unwrap();
    let [Value::Object(made)] = machine.stack()[..] else {
        panic!("{:?}", machine.stack())
    };
    made
}

/// The template read of a made creature is `CCCreature::ReadFields` (0x006C06F0) too: its DialogResRef is copied in lower
/// case (`CResRef::CopyLowered`, 0x006C0B87) and HasConversation is 1 (0x006C0B98); one without a dialog has neither.
#[test]
fn read_fields_0x006c06f0_a_made_creature_keeps_its_templates_dialog_in_lower_case() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let talker = create(&mut world, area, "talker.utc", "", 1);
    let o = world.get(talker).unwrap();
    assert_eq!(o.strings.get("dialog").map(String::as_str), Some("pre100_talker_main"));
    assert_eq!(o.state.get("has_conversation"), Some(&1));
}

/// The name `CAppearance::SaveToStruct` (0x00748E90) writes is the one the template's read gave the appearance
/// (`CAppearance::ReadFromGff3` 0x00748AE0: its HeadMorph through `SetMorphName` at 0x00748CB9, cut before its '.'); a
/// template with none leaves it empty.
#[test]
fn appearance_save_to_struct_0x00748e90_a_made_creature_holds_its_templates_head_morph_name() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let talker = create(&mut world, area, "talker.utc", "", 1);
    assert_eq!(world.get(talker).unwrap().creature.morph_name, "dm_talker");
    let demon = create(&mut world, area, "bhm600cr_demon.utc", "", 1);
    assert_eq!(world.get(demon).unwrap().creature.morph_name, "");
}

/// 0x006C083B: the template's GroupId goes through the creature's SetGroupId (slot +0x170), which caches whether the
/// party's group is hostile to it (`OnGroupChanged` 0x006B8250) as the matrix stands at the load.
#[test]
fn read_fields_0x006c06f0_the_templates_group_caches_the_creatures_hostility() {
    let cached = |hostile: bool| {
        let mut world = World::default();
        let area = area_with(&mut world);
        // The demon's template is of group 3.
        world.set_hostile(crate::game::party::membership::PARTY_GROUP, 3, hostile);
        let demon = create(&mut world, area, "bhm600cr_demon.utc", "", 1);
        world.get(demon).unwrap().state.get("is_hostile").copied()
    };
    assert_eq!(cached(true), Some(1));
    assert_eq!(cached(false), Some(0));
}

#[test]
fn create_reads_its_template_and_spawns() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let waiting = world.waiting();
    let demon = create(&mut world, area, "bhm600cr_demon.utc", "", 0);
    let o = world.get(demon).unwrap();
    assert_eq!((o.tag.as_str(), o.resref.as_str()), ("the_demon", "bhm600cr_demon"));
    assert_eq!(
        (o.script.as_str(), o.appearance, o.active),
        ("bhm600cr_demon", 27, false)
    );
    assert_eq!((o.state["group"], o.state["team"], o.state["rank"]), (3, 2, 3));
    assert!(o.abilities.contains(&90081) && o.abilities.contains(&90102));
    assert_eq!(o.creature.perception_range, 30.0);
    assert_eq!(o.locals.ints.get("CREATURE_SPAWNED"), Some(&0));
    assert_eq!(o.strings.get("dialog").map(String::as_str), Some("bhm600_demon_new"));
    assert_eq!(o.state.get("has_conversation"), Some(&1));
    // Its template's sound set, as its set and its default (0x006C06F0).
    assert_eq!(
        o.strings
            .get(crate::world::creature::set_sound_set::SOUND_SET)
            .map(String::as_str),
        Some("ss_monster_demon_rage")
    );
    assert_eq!(
        o.strings
            .get(crate::world::creature::set_sound_set::DEFAULT_SOUND_SET)
            .map(String::as_str),
        Some("ss_monster_demon_rage")
    );
    // Its EVENT_TYPE_SPAWN waits.
    assert_eq!(world.waiting(), waiting + 1);
    // An override script takes the template's place; a template that does not load makes nothing (0x006861F0).
    let other = create(&mut world, area, "bhm600cr_demon.utc", "my_script", 1);
    assert_eq!(world.get(other).unwrap().script, "my_script");
    assert_eq!(create(&mut world, area, "nobody.utc", "", 1), OBJECT_INVALID);
}

/// SPAWN on the first entry to an area (LOAD_EVENTS.md "SPAWN at the first entry"): a creature, placeable or trigger
/// added gets it once, creator and target itself; the flag is set even when SPAWN is switched off, and an object
/// restored from save data, or of another kind, gets none.
#[test]
fn spawn_on_the_first_entry_alone() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let waiting = world.waiting();
    world.add_to_area(c);
    world.add_to_area(c);
    assert_eq!(world.waiting(), waiting + 1);
    let spawns: Vec<_> = world
        .take_due_for_test()
        .into_iter()
        .filter(|(_, e)| e.kind == 3)
        .collect();
    assert_eq!(spawns.len(), 1);
    assert_eq!((spawns[0].1.target, spawns[0].1.creator), (c, c));
    let off = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(off).unwrap().disabled_events.insert(3);
    world.add_to_area(off);
    world.get_mut(off).unwrap().disabled_events.clear();
    world.add_to_area(off);
    let restored = world.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    world.mark_spawned(restored);
    world.add_to_area(restored);
    let item = world.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    world.add_to_area(item);
    assert!(world.take_due_for_test().iter().all(|(_, e)| e.kind != 3));
    assert_eq!(
        world.get(off).unwrap().state.get(crate::world::area_objects::SPAWNED),
        Some(&1)
    );
}

#[test]
fn create_name_tag_and_resources() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let ops = vec![
        int(0),
        int(1),
        s(""),
        float(90.0),
        float(1.0),
        float(2.0),
        float(0.0),
        object(area),
        Op::Action {
            command: LOCATION_COMMAND,
            args: 3,
        },
        Op::Const(Value::Resource(Arc::from("gen00fl_dog.utc"))),
        int(32),
        Op::Action {
            command: CREATE_OBJECT,
            args: 6,
        },
    ];
    let made = run(&mut world, area, ops);
    let [Value::Object(dog)] = made[..] else {
        panic!("{made:?}")
    };
    let o = world.get(dog).unwrap();
    assert_eq!(
        (o.kind, o.tag.as_str(), o.position),
        (ObjectType::Creature, "gen00fl_dog", Vec3::new(1.0, 2.0, 0.0))
    );
    assert!((o.facing() - 90.0).abs() < 1e-3, "{}", o.facing());
    run(
        &mut world,
        dog,
        vec![
            s("Hound"),
            object(0),
            Op::Action {
                command: SET_NAME,
                args: 2,
            },
        ],
    );
    run(
        &mut world,
        dog,
        vec![
            s("dog"),
            object(0),
            Op::Action {
                command: SET_TAG,
                args: 2,
            },
        ],
    );
    let got = run(
        &mut world,
        dog,
        vec![
            object(0),
            Op::Action {
                command: GET_NAME,
                args: 1,
            },
        ],
    );
    assert_eq!(got, [Value::String(Arc::from("Hound"))]);
    assert_eq!(world.get(dog).unwrap().tag, "dog");
    let r = Op::Const(Value::Resource(Arc::from("bark.ncs")));
    run(
        &mut world,
        dog,
        vec![
            r,
            s("SCRIPT"),
            object(0),
            Op::Action {
                command: SET_LOCAL_RESOURCE,
                args: 3,
            },
        ],
    );
    let got = run(
        &mut world,
        dog,
        vec![
            s("SCRIPT"),
            object(0),
            Op::Action {
                command: GET_LOCAL_RESOURCE,
                args: 2,
            },
        ],
    );
    assert_eq!(got, [Value::Resource(Arc::from("bark.ncs"))]);
}

/// ForScript_SetPlotActionSet 0x006FDB40 and ForScript_SetPlotActionState 0x006FD150: the list is the set's actions
/// that have a state, padded to five; a state raised puts an action in the first empty slot, lowered empties it.
#[test]
fn the_shown_plot_actions() {
    let mut p = PlotActions::default();
    assert!(p.enabled);
    // Row 2 has no ActionSet: it is never an action of the bar (0x006FDA30), whichever set is chosen.
    p.load_table((1..=12).map(|id| {
        (
            id,
            if id == 2 {
                0
            } else if id >= 9 {
                2
            } else {
                1
            },
        )
    }));
    p.set_state(2, 1);
    p.set_state(12, 1);
    p.set_state(10, 2);
    p.set_state(3, 1);
    assert!(p.shown.is_empty() && p.updated.contains(&12) && !p.updated.contains(&10));
    p.set_set(2);
    assert_eq!(p.shown, [10, 12, 0, 0, 0]);
    assert!(p.new_set);
    p.set_state(9, 1);
    assert_eq!(p.shown, [10, 12, 9, 0, 0]);
    p.set_state(10, 0);
    assert_eq!(p.shown, [0, 12, 9, 0, 0]);
    p.set_state(11, 3);
    assert_eq!(p.shown, [11, 12, 9, 0, 0]);
    p.set_set(0);
    assert!(p.shown.is_empty());
    p.set_set(1);
    assert_eq!(p.shown, [3, 0, 0, 0, 0], "the action with no set is not listed");
}

#[test]
fn placeables_teams_and_plot_actions() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().state.insert("team", 7);
    run(
        &mut world,
        door,
        vec![
            int(2),
            object(0),
            Op::Action {
                command: SET_PLACEABLE_STATE,
                args: 2,
            },
        ],
    );
    let got = run(
        &mut world,
        door,
        vec![
            object(0),
            Op::Action {
                command: GET_PLACEABLE_STATE,
                args: 1,
            },
        ],
    );
    assert_eq!(got, [Value::Int(2)]);
    let got = run(
        &mut world,
        door,
        vec![
            int(32),
            int(7),
            Op::Action {
                command: GET_TEAM,
                args: 2,
            },
        ],
    );
    assert_eq!(got, [Value::array(OBJECTS, vec![Value::Object(c)])]);
    // An action the list has takes a state; one it lacks takes none and answers 0 (FindArmyInfoById 0x006FCA50 finds none).
    world.plot_actions.load_table([(4, 1)]);
    for (id, want) in [(4, 3), (5, 0)] {
        run(
            &mut world,
            door,
            vec![
                int(3),
                int(id),
                Op::Action {
                    command: SET_PLOT_ACTION_STATE,
                    args: 2,
                },
            ],
        );
        let got = run(
            &mut world,
            door,
            vec![
                int(id),
                Op::Action {
                    command: GET_PLOT_ACTION_STATE,
                    args: 1,
                },
            ],
        );
        assert_eq!(got, [Value::Int(want)]);
    }
    // Hostile by groups: group 1 against the player's, 0.
    world.get_mut(c).unwrap().state.insert("group", 1);
    let hero = world.hero();
    let got = run(
        &mut world,
        c,
        vec![
            object(hero),
            object(c),
            Op::Action {
                command: IS_OBJECT_HOSTILE,
                args: 2,
            },
        ],
    );
    assert_eq!(got, [Value::Int(1)]);
}

/// GetTeam (0x0066E570) lists a team in the order its members joined it, as the area's vector does
/// (`AddObjectToTeam` 0x00687980 pushes at the back; a SetTeamId moves the creature to the new team's end), of the one
/// object type asked for, and team -1 is no team.
#[test]
fn a_team_is_listed_in_the_order_of_its_joins() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let [a, b, c] = [1, 2, 3].map(|n| world.add(ObjectType::Creature, &format!("c{n}"), "c", area, Vec3::ZERO));
    let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    for id in [a, b, c, door] {
        world.get_mut(id).unwrap().state.insert("team", 7);
    }
    let team = |world: &mut World, kind: i32, id: i32| {
        run(
            world,
            a,
            vec![
                int(kind),
                int(id),
                Op::Action {
                    command: GET_TEAM,
                    args: 2,
                },
            ],
        )
    };
    let creatures = |ids: &[u32]| [Value::array(OBJECTS, ids.iter().map(|&i| Value::Object(i)).collect())];
    assert_eq!(team(&mut world, 32, 7), creatures(&[a, b, c]));
    assert_eq!(
        team(&mut world, 512, 7),
        [Value::array(OBJECTS, vec![Value::Object(door)])]
    );
    // a leaves the team and returns: it is last now.
    for t in [-1, 7] {
        run(
            &mut world,
            a,
            vec![
                int(t),
                object(a),
                Op::Action {
                    command: SET_TEAM_ID,
                    args: 2,
                },
            ],
        );
    }
    assert_eq!(team(&mut world, 32, 7), creatures(&[b, c, a]));
    assert_eq!(team(&mut world, 32, -1), creatures(&[]));
}

/// The location a handle on a stack stands for.
fn location_of(world: &World, v: &Value) -> Location {
    match v {
        Value::Engine(Engine { id, .. }) => match world.engine(*id) {
            Some(EngineData::Location(l)) => *l,
            d => panic!("{d:?}"),
        },
        v => panic!("{v:?}"),
    }
}

/// Location(area, [x, y, 0], facing).
fn location(area: u32, x: f32, y: f32, facing: f32) -> Vec<Op> {
    vec![
        float(facing),
        float(x),
        float(y),
        float(0.0),
        object(area),
        Op::Action {
            command: LOCATION_COMMAND,
            args: 3,
        },
    ]
}

#[test]
fn locations_kept_in_locals_and_changed() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let other = world.add(ObjectType::Area, "other", "other", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::new(5.0, 5.0, 0.0));
    // SetLocalLocation(c, "L", Location(area, [1, 2, 0], 90)).
    let mut ops = location(area, 1.0, 2.0, 90.0);
    ops.extend([
        s("L"),
        object(c),
        Op::Action {
            command: SET_LOCAL_LOCATION,
            args: 3,
        },
    ]);
    run(&mut world, c, ops);
    assert_eq!(
        world.get(c).unwrap().locals.locations["L"].position,
        Vec3::new(1.0, 2.0, 0.0)
    );
    // SetLocationOrientation(SetLocationArea(GetLocalLocation(c, "L"), other), east), and a
    // local never set.
    let got = run(
        &mut world,
        c,
        vec![
            float(1.0),
            float(0.0),
            float(0.0),
            object(other),
            s("L"),
            object(c),
            Op::Action {
                command: GET_LOCAL_LOCATION,
                args: 2,
            },
            Op::Action {
                command: SET_LOCATION_AREA,
                args: 2,
            },
            Op::Action {
                command: SET_LOCATION_ORIENTATION,
                args: 2,
            },
            s("NONE"),
            object(c),
            Op::Action {
                command: GET_LOCAL_LOCATION,
                args: 2,
            },
        ],
    );
    let l = location_of(&world, &got[0]);
    assert_eq!((l.area, l.position), (other, Vec3::new(1.0, 2.0, 0.0)));
    assert!((l.facing + 90.0).abs() < 1e-3, "{}", l.facing);
    assert_eq!(location_of(&world, &got[1]).area, OBJECT_INVALID);
    // The local itself is unchanged: a location is a value.
    assert_eq!(world.get(c).unwrap().locals.locations["L"].area, area);
}

/// A host whose walk grid has no free ground at a place `IsFree` refuses (0x0073DE70's first test).
struct Walled;

impl crate::world::game::Data for Walled {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn location_safe(&self, at: Vec3, probe: &crate::world::placement::SafeProbe) -> Option<bool> {
        // The command's own radius reaches the host as the probe's half.
        assert_eq!(probe.half, 0.5);
        Some(at.x < 10.0)
    }
}

#[test]
fn a_location_is_unsafe_when_a_creature_stands_across_its_ray_not_merely_near_it() {
    // ISLOCATIONSAFE 0x0065AF40 with IsLocationSafe 0x0073DE70 (creatureCheck 0): the one ray across the 1 m footprint is
    // blocked by a creature's controller on it; a creature near the spot but off the ray's line does not block, and a
    // place whose creature stands past the ray's end is safe. No object is asked: any caller gives the same answers.
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::new(5.0, 5.0, 0.0));
    let mut ops = Vec::new();
    for (a, x, y) in [
        (area, 5.4, 5.4),           // the creature lies on the diagonal, 0.57 m from the centre: blocked
        (area, 5.4, 4.6),           // as near, but across the other diagonal: clear
        (area, 6.5, 6.5),           // along the diagonal but past the ray's end: clear
        (area, 1.0, 2.0),           // far from it
        (OBJECT_INVALID, 1.0, 2.0), // not an area
    ] {
        ops.extend(location(a, x, y, 0.0));
        ops.push(Op::Action {
            command: IS_LOCATION_SAFE,
            args: 1,
        });
    }
    let want = [0, 1, 1, 1, 0].map(Value::Int);
    assert_eq!(run(&mut world, c, ops.clone()), want);
    let other = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(run(&mut world, other, ops.clone()), want);
    // A dead creature's controller is gone from the ray.
    world.set_dead_for_test(c, true);
    assert_eq!(run(&mut world, c, ops.clone())[0], Value::Int(1));
    // The host's grid has the say too: IsFree refusing a place makes it unsafe with no creature near.
    let mut f = Functions::new(&mut world);
    f.data = Some(&Walled);
    let mut ops = location(area, 12.0, 0.0, 0.0);
    ops.push(Op::Action {
        command: IS_LOCATION_SAFE,
        args: 1,
    });
    ops.extend(location(area, 2.0, 0.0, 0.0));
    ops.push(Op::Action {
        command: IS_LOCATION_SAFE,
        args: 1,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    machine.run(&script, &mut f).unwrap();
    assert_eq!(machine.stack(), [Value::Int(0), Value::Int(1)]);
}

#[test]
fn players_kept_in_locals() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let player = Value::Engine(Engine { kind: PLAYER, id: 9 });
    let got = run(
        &mut world,
        c,
        vec![
            Op::Const(player.clone()),
            s("P"),
            object(c),
            Op::Action {
                command: SET_LOCAL_PLAYER,
                args: 3,
            },
            s("P"),
            object(c),
            Op::Action {
                command: GET_LOCAL_PLAYER,
                args: 2,
            },
            s("X"),
            object(c),
            Op::Action {
                command: GET_LOCAL_PLAYER,
                args: 2,
            },
        ],
    );
    assert_eq!(got, [player, Value::Engine(Engine { kind: PLAYER, id: 0 })]);
}

/// GetLocalItemProperty (93) and SetLocalItemProperty (94) have a null handler in the exe (`PUSH 0x0 / PUSH 0x5d` at
/// 0x00675AA1, `PUSH 0x0 / PUSH 0x5e` at 0x00675AB1): `ExecuteCommand` (0x0064DD60) answers -642, the script fails and
/// nothing is popped.
#[test]
fn the_item_property_locals_have_no_handler_and_pop_nothing() {
    use crate::scripting::machine::Host;
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let property = Value::Engine(Engine {
        kind: ITEM_PROPERTY,
        id: 4,
    });
    for (command, cells, count) in [
        (
            SET_LOCAL_ITEM_PROPERTY,
            vec![property, Value::String(Arc::from("I")), Value::Object(c)],
            3,
        ),
        (
            GET_LOCAL_ITEM_PROPERTY,
            vec![Value::String(Arc::from("I")), Value::Object(c)],
            2,
        ),
    ] {
        let mut machine = Machine::default();
        machine.caller = c;
        for cell in &cells {
            machine.push(cell.clone());
        }
        let mut f = Functions::new(&mut world);
        assert!(f.call(&mut machine, command, count).is_err());
        assert_eq!(machine.stack(), cells);
    }
}

/// statecnt_door's rows: Closed_Unlocked (0) OPEN to 2 or 4, Closed_Locked (1) UNLOCK to 0,
/// Open (2) and Open_2 (4) CLOSE to 0, Dead (3) no action.
struct Door;

impl crate::world::game::Data for Door {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        (appearance == 1).then_some(())?;
        Some(match state {
            0 => [1, 2, 4, 0, 0, 0, 1],
            1 => [3, 0, 0, 0, 0, 0, 1],
            2 | 4 => [2, 0, 0, 0, 0, 0, 0],
            _ => [0; 7],
        })
    }
}

/// A door whose actions have their texts in placeable_interactions: UNLOCK (3) by a string reference, OPEN (1) by its label.
struct Labelled;

impl crate::world::game::Data for Labelled {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 100 && column == "StrRef").then_some(if row == 3 { 555 } else { 0 })
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 100 && column == "Label" && row == 1).then(|| "Open".to_owned())
    }
    fn string(&self, id: i32) -> Option<String> {
        (id == 555).then(|| "Unlock".to_owned())
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        crate::world::game::Data::placeable_state(&Door, appearance, state)
    }
}

/// A placeable's state change refreshes the texts of the actions the new state offers (RefreshActionLabels 0x0074C760, at the
/// end of 0x0074F9D0): a string reference's text, else "?" and the label, an empty one for no action; and the same state asked
/// again changes nothing (the stored state is tested first).
#[test]
fn a_placeable_states_change_refreshes_its_action_labels_and_the_same_state_does_nothing() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let door = world.add(ObjectType::Placeable, "door", "genip_door", area, Vec3::ZERO);
    world.get_mut(door).unwrap().appearance = 1;
    let set = |world: &mut World, state: i32| {
        let mut f = Functions::new(world);
        f.data = Some(&Labelled);
        f.set_placeable_state(door, state);
    };
    let labels = |world: &World| {
        let d = world.get(door).unwrap();
        (d.strings["action_label"].clone(), d.strings["action_label_2"].clone())
    };
    set(&mut world, 1);
    assert_eq!(labels(&world), ("Unlock".to_owned(), String::new()));
    set(&mut world, 0);
    assert_eq!(labels(&world), ("?Open".to_owned(), String::new()));
    let before = world.get(door).unwrap().state[super::PLACEABLE_STATE_BEFORE];
    set(&mut world, 0);
    assert_eq!(world.get(door).unwrap().state[super::PLACEABLE_STATE_BEFORE], before);
}

/// Appearance 404 ("Gate, Large, Closed, Destructible") is removed when dead, 1 is not.
struct Gate;

impl crate::world::game::Data for Gate {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 93 && column == "RemoveWhenDead").then_some(i32::from(row == 404))
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// Fixture: the world time (seconds) the placeable's animation ends at.
const ANIMATION_END: f64 = 12.5;
/// The delay of the destroy the animation's end asks for: 3000 ms (0x0074D200, the slot 0x198 call).
const REMOVAL_DELAY_MS: f64 = 3000.0;

/// #296: the Alienage's gate, bashed to death by the ogre, goes 3 s after its animation ends (slot 51, 0x0074D200, not at the
/// state's set, 0x0074F9D0), and its blocker with it; a living one, or a type kept when dead, stays.
#[test]
fn a_dead_placeable_of_a_type_removed_when_dead_goes() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let gate = world.add(ObjectType::Placeable, "gate", "cli600ip_closed_gate", area, Vec3::ZERO);
    let kept = world.add(ObjectType::Placeable, "door", "genip_door", area, Vec3::ZERO);
    world.get_mut(gate).unwrap().appearance = 404;
    world.get_mut(kept).unwrap().appearance = 1;
    world.now = 10.0;
    let set = |world: &mut World, o: u32, state: i32| {
        let mut f = Functions::new(world);
        f.data = Some(&Gate);
        f.set_placeable_state(o, state);
    };
    world.get_mut(gate).unwrap().state.insert("health", 150);
    set(&mut world, gate, 1);
    assert!(!world.get(gate).unwrap().destroy_pending, "alive");
    world.get_mut(gate).unwrap().state.insert("health", 0);
    world.get_mut(kept).unwrap().state.insert("health", 0);
    set(&mut world, gate, 1);
    set(&mut world, kept, 1);
    assert!(!world.get(gate).unwrap().destroy_pending, "not from the state's set");
    world.now = ANIMATION_END;
    crate::world::objects::placeables::placeable_animation_done(&mut world, Some(&Gate), gate);
    crate::world::objects::placeables::placeable_animation_done(&mut world, Some(&Gate), kept);
    assert_eq!(
        crate::world::destroy::due_at(&world, gate),
        Some(ANIMATION_END + REMOVAL_DELAY_MS / f64::from(crate::ai::ai_slice::MS_PER_SECOND))
    );
    assert!(!world.get(kept).unwrap().destroy_pending, "a type kept when dead");
    world.get_mut(gate).unwrap().destroy_pending = false;
    world.get_mut(gate).unwrap().state.insert("health", 150);
    crate::world::objects::placeables::placeable_animation_done(&mut world, Some(&Gate), gate);
    assert!(!world.get(gate).unwrap().destroy_pending, "alive");
}

/// A placeable whose template gives no Health has health 0 and so is dead (`InitFields` 0x0074EA90 stores 0 at +0x66C; `IsDead`
/// is health at or below 0, 0x00695300).
#[test]
fn a_placeable_with_no_health_is_at_zero_and_dead() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let bench = world.add(ObjectType::Placeable, "bench", "bench", area, Vec3::ZERO);
    assert_eq!(world.health_of(bench), 0);
    assert!(world.is_dead(bench));
}

/// CreateObject needs an area to create in, the controlled creature's (`CREATEOBJECT` 0x00669550): with none it makes nothing
/// and answers OBJECT_INVALID, the world unchanged.
#[test]
fn create_object_without_a_controlled_creature_makes_nothing() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    let before = world.ids().len();
    let l = crate::game::commands::Location {
        area,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    };
    let made = Functions::new(&mut world).create_object(32, "hurlock", l, "", true, NO_PERM_DEATH_CLEAR);
    assert_eq!(made, crate::scripting::value::OBJECT_INVALID);
    assert_eq!(world.ids().len(), before);
}

#[test]
fn a_door_opens_and_closes_by_its_state_controller() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let door = world.add(ObjectType::Placeable, "door", "genip_door", area, Vec3::ZERO);
    world.get_mut(door).unwrap().appearance = 1;
    world.get_mut(door).unwrap().state.insert(PLACEABLE_STATE, 0);
    let result = |world: &mut World, action: i32, success: i32, variation: i32| {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(variation)),
                Op::Const(Value::Int(success)),
                Op::Const(Value::Int(action)),
                Op::Const(Value::Object(door)),
                Op::Action {
                    command: SET_PLACEABLE_ACTION_RESULT,
                    args: 4,
                },
                Op::Retn,
            ],
        ));
        let mut f = Functions::new(world);
        f.data = Some(&Door);
        Machine::default().run(&script, &mut f).unwrap();
    };
    let state = |world: &World| world.get(door).unwrap().state[PLACEABLE_STATE];
    // OPEN, the variation: the other way (4); the action under way cleared.
    world.get_mut(door).unwrap().state.insert(PLACEABLE_ACTION, 1);
    result(&mut world, 1, 1, 1);
    assert_eq!(state(&world), 4);
    assert_eq!(world.get(door).unwrap().state[PLACEABLE_STATE_BEFORE], 0);
    assert!(!world.get(door).unwrap().state.contains_key(PLACEABLE_ACTION));
    // CLOSE from Open_2 back to 0; a failed OPEN changes nothing; an action the state does not
    // offer neither.
    result(&mut world, 2, 1, 0);
    assert_eq!(state(&world), 0);
    result(&mut world, 1, 0, 0);
    assert_eq!(state(&world), 0);
    result(&mut world, 3, 1, 0);
    assert_eq!(state(&world), 0);
    result(&mut world, 1, 1, 0);
    assert_eq!(state(&world), 2);
    assert!(world.get(door).unwrap().active);
    // A state with no action (Dead, 3): still drawn, no longer interactive.
    let mut f = Functions::new(&mut world);
    f.data = Some(&Door);
    f.set_placeable_state(door, 3);
    let d = world.get(door).unwrap();
    assert!(d.active);
    assert_eq!(d.state.get("interactive"), Some(&0));
}

/// abi_base's area for one ability (10), a circle of radius 3 (AOE_Param1).
struct Areas;

impl crate::world::game::Data for Areas {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 1 && row == 10 && matches!(column, "AOE_Idx" | "AOE_Type")).then_some(0)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        (table == 1 && row == 10 && column == "AOE_Param1").then_some(3.0)
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

#[test]
fn the_cluster_of_enemies_an_area_takes() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    world.get_mut(me).unwrap().state.insert("group", 0);
    // The creator is the controlled creature: World_Update rebuilds that creature's area's tree alone (0x00686C31).
    world.party_state.selection = vec![me];
    let mut add = |at: Vec3, group: i32| {
        let o = world.add(ObjectType::Creature, "c", "c", area, at);
        world.get_mut(o).unwrap().state.insert("group", group);
        o
    };
    add(Vec3::new(10.0, 0.0, 0.0), 1);
    add(Vec3::new(10.5, 1.0, 0.0), 0);
    add(Vec3::new(11.0, 0.0, 0.0), 1);
    // Far off and out of the perception range: no cluster of its own counts.
    add(Vec3::new(50.0, 0.0, 0.0), 1);
    let cluster = |world: &mut World, size: i32, fail: i32| {
        rebuild_creature_trees(world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
        let mut f = Functions::new(world);
        f.data = Some(&Areas);
        f.cluster_center(me, 10, size, fail)
    };
    // Two enemies and an ally between them; no ally fails it. The tree's walk meets me, (10, 0), (11, 0), then the ally
    // (10.5, 1): the best cluster (the later seed's, a tie) has the three in that order, its ally flag set at candidate
    // index 3, so its three slots are all summed (0x00672085) and divided by its two enemies (0x006720C2).
    let l = cluster(&mut world, 2, 0);
    assert_eq!((l.area, l.position, l.facing), (area, Vec3::new(15.75, 0.5, 0.0), 0.0));
    // Three enemies wanted: none.
    assert_eq!(cluster(&mut world, 3, 0).area, OBJECT_INVALID);
    // An ally with a fail chance of 100: always refused.
    assert_eq!(cluster(&mut world, 2, 100).area, OBJECT_INVALID);
    // A placeable asks for none.
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Areas);
    assert_eq!(f.cluster_center(p, 10, 1, 0).area, OBJECT_INVALID);
}

/// The cluster centre is where the most enemies stand within the ability's radius, however far or near it is, and
/// the creator's own spot (the first the area's tree meets) is never the answer (`GetClusterCenter` 0x00671980).
#[test]
fn the_cluster_centre_is_where_the_most_enemies_stand() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    world.get_mut(me).unwrap().state.insert("group", 0);
    // The creator is the controlled creature: World_Update rebuilds that creature's area's tree alone (0x00686C31).
    world.party_state.selection = vec![me];
    for at in [
        Vec3::new(5.0, 0.0, 0.0),
        Vec3::new(5.0, 20.0, 0.0),
        Vec3::new(5.0, 21.0, 0.0),
        Vec3::new(6.0, 20.5, 0.0),
    ] {
        let o = world.add(ObjectType::Creature, "c", "c", area, at);
        world.get_mut(o).unwrap().state.insert("group", 1);
    }
    rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
    let mut f = Functions::new(&mut world);
    f.data = Some(&Areas);
    let l = f.cluster_center(me, 10, 2, 0);
    assert_eq!(l.area, area);
    assert!(
        l.position.y > 19.0,
        "the three together, not the lone one near: {:?}",
        l.position
    );
    // Four wanted: the lone one is no cluster and the three are too few.
    assert_eq!(f.cluster_center(me, 10, 4, 0).area, OBJECT_INVALID);
}

/// The candidates are the area's creature tree as the frame's rebuild left it (`GetClusterCenter` 0x00671980 asks
/// `CCArea::SpatialQuerySphere` 0x00686F70): a creature in no room is not in it, one made since the rebuild is not
/// met until the next, and a stealthed enemy counts only within its StealthRadius of the creator.
#[test]
fn the_cluster_asks_the_trees_of_the_frame_not_the_creatures_as_they_stand() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    world.get_mut(me).unwrap().state.insert("group", 0);
    // The creator is the controlled creature: World_Update rebuilds that creature's area's tree alone (0x00686C31).
    world.party_state.selection = vec![me];
    let enemy = |world: &mut World, at: Vec3| {
        let o = world.add(ObjectType::Creature, "c", "c", area, at);
        world.get_mut(o).unwrap().state.insert("group", 1);
        o
    };
    let cluster = |world: &mut World| {
        let mut f = Functions::new(world);
        f.data = Some(&Areas);
        f.cluster_center(me, 10, 2, 0).area != OBJECT_INVALID
    };
    let a = enemy(&mut world, Vec3::new(10.0, 0.0, 0.0));
    let b = enemy(&mut world, Vec3::new(10.5, 0.5, 0.0));
    // Before any rebuild there is no tree to ask; after one the pair is a cluster.
    assert!(!cluster(&mut world));
    rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
    assert!(cluster(&mut world));
    // One made since is not in the tree, so a third enemy (made dead too) changes nothing; one killed since is met as it
    // was but joins no cluster.
    let c = enemy(&mut world, Vec3::new(11.0, 0.0, 0.0));
    world.set_dead_for_test(c, true);
    assert!(cluster(&mut world));
    world.set_dead_for_test(a, true);
    assert!(!cluster(&mut world), "with a dead the pair is one");
    // A creature in no room (the host's view of itself false) is built into no tree.
    world.set_dead_for_test(a, false);
    rebuild_creature_trees(&mut world, &|_, id, _| id != b, &|_, _| {
        crate::world::rooms::RoomMask::ALL
    });
    assert!(!cluster(&mut world), "b is in no room");
    // A stealthed enemy counts only within its StealthRadius of the creator.
    let stealthy = |at: Vec3| {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
        world.get_mut(me).unwrap().state.insert("group", 0);
        world.party_state.selection = vec![me];
        for at in [at, Vec3::new(at.x + 0.5, at.y, at.z)] {
            let o = world.add(ObjectType::Creature, "c", "c", area, at);
            let state = &mut world.get_mut(o).unwrap().state;
            state.insert("group", 1);
            state.insert("stealth", 1);
        }
        rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Areas);
        f.cluster_center(me, 10, 2, 0).area != OBJECT_INVALID
    };
    assert!(stealthy(Vec3::new(2.0, 0.0, 0.0)), "a pair within the radius is seen");
    assert!(!stealthy(Vec3::new(8.0, 0.0, 0.0)), "beyond the radius they are not");
}

/// abi_base's row 10 (AOE_Idx, AOE_Type, AOE_Param1) as given, and persistent.gda's (96) Radius at the row AOE_Idx names.
struct Aoe {
    index: i32,
    kind: i32,
    param1: f32,
    radius: f32,
}

impl crate::world::game::Data for Aoe {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (1, "AOE_Idx", 10) => Some(self.index),
            (1, "AOE_Type", 10) => Some(self.kind),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (1, "AOE_Param1", 10) => Some(self.param1),
            (96, "Radius", r) if r == self.index => Some(self.radius),
            _ => None,
        }
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// An ability of AOE_Param1 `r`, no AOE_Idx, AOE_Type 0.
const fn param1(r: f32) -> Aoe {
    Aoe {
        index: 0,
        kind: 0,
        param1: r,
        radius: 0.0,
    }
}

/// An area with the creator (group 0, the controlled creature) at its origin and a creature at each of `places`
/// (position, group), the area's tree rebuilt with the creator in it or not. Each test's places rise on x and y from the
/// origin, so the walk from the creator meets them in `places`' order after the creator (checked here). Returns the
/// world, the area, the creator and the creatures in `places`' order.
fn cluster_world(places: &[(Vec3, i32)], creator_in_tree: bool) -> (World, u32, u32, Vec<u32>) {
    use crate::game::combat::perception::{DEFAULT_RANGE, creatures_near};
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    world.get_mut(me).unwrap().state.insert("group", 0);
    world.party_state.selection = vec![me];
    let ids: Vec<u32> = places
        .iter()
        .map(|&(at, group)| {
            let o = world.add(ObjectType::Creature, "c", "c", area, at);
            world.get_mut(o).unwrap().state.insert("group", group);
            o
        })
        .collect();
    rebuild_creature_trees(&mut world, &move |_, id, _| creator_in_tree || id != me, &|_, _| {
        crate::world::rooms::RoomMask::ALL
    });
    let within = |&&o: &&u32| {
        let p = world.get(o).unwrap().position;
        p.x * p.x + p.y * p.y + p.z * p.z <= DEFAULT_RANGE * DEFAULT_RANGE
    };
    let walk: Vec<u32> = creator_in_tree
        .then_some(me)
        .iter()
        .chain(ids.iter().filter(within))
        .copied()
        .collect();
    assert_eq!(
        creatures_near(
            &world,
            area,
            crate::world::rooms::RoomMask::ALL,
            Vec3::ZERO,
            DEFAULT_RANGE
        ),
        walk
    );
    (world, area, me, ids)
}

/// `GetClusterCenter` for the creator, ability 10 with `data`'s area, `size` enemies at least and `fail` per ally.
fn cluster_with(world: &mut World, data: &dyn crate::world::game::Data, me: u32, size: i32, fail: i32) -> Location {
    let mut f = Functions::new(world);
    f.data = Some(data);
    f.cluster_center(me, 10, size, fail)
}

/// The default location the exe pushes when it finds no cluster (the CScriptLocation constructor 0x007ABD00: area -1).
fn no_cluster() -> Location {
    Location {
        area: OBJECT_INVALID,
        ..Location::default()
    }
}

/// `GetClusterCenter` (0x00671980) pops the creator, the ability, the size, the ally fail and a fifth int it never
/// reads, and pushes one location: the value under the five stays.
#[test]
fn get_cluster_center_pops_five_and_pushes_one_location() {
    use crate::scripting::commands::names::GET_CLUSTER_CENTER;
    let (mut world, area, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1)], true);
    // No tables: the radius is 0, so the enemy is a cluster of one.
    let args = [
        Value::Object(me),
        Value::Int(10),
        Value::Int(1),
        Value::Int(0),
        Value::Int(1),
    ];
    let mut ops = vec![Op::Const(Value::Int(7))];
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action {
        command: GET_CLUSTER_CENTER,
        args: 5,
    });
    let stack = run(&mut world, me, ops);
    assert_eq!(stack.len(), 2);
    assert_eq!(stack[0], Value::Int(7));
    let l = location_of(&world, &stack[1]);
    assert_eq!((l.area, l.position, l.facing), (area, Vec3::new(5.0, 5.0, 0.0), 0.0));
}

/// A creator that is no creature (0x005D58C0 finds creatures only) or that has no area (0x00695180) gets the default
/// location, area invalid.
#[test]
fn no_creature_or_no_area_gets_the_default_location() {
    let (mut world, area, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 1)], true);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(cluster_with(&mut world, &Areas, p, 1, 0), no_cluster());
    assert_eq!(cluster_with(&mut world, &Areas, me, 1, 0).area, area);
    world.get_mut(me).unwrap().area = 9_999;
    assert_eq!(cluster_with(&mut world, &Areas, me, 1, 0), no_cluster());
}

/// The candidates are those the tree's walk meets within the creator's perception range (the boundary in), and a stealthed
/// one only within its StealthRadius of the creator (0x00671C30: kept when the distance is not above it).
#[test]
fn the_candidates_are_within_the_perception_range_and_a_stealthed_one_within_its_stealth_radius() {
    // (15, 20) and (18, 24): 25 and 30 m from the creator, 5 m apart.
    let pair = [(Vec3::new(15.0, 20.0, 0.0), 1), (Vec3::new(18.0, 24.0, 0.0), 1)];
    let (mut world, area, me, _) = cluster_world(&pair, true);
    assert_eq!(cluster_with(&mut world, &param1(5.0), me, 2, 0).area, area);
    world.get_mut(me).unwrap().creature.perception_range = 29.0;
    assert_eq!(cluster_with(&mut world, &param1(5.0), me, 2, 0), no_cluster());

    // A stealthed enemy at its StealthRadius exactly, and a plain one beside it.
    let stealthed_at = |x: f32| {
        let (mut world, area, me, ids) =
            cluster_world(&[(Vec3::new(x, 0.0, 0.0), 1), (Vec3::new(3.5, 0.5, 0.0), 1)], true);
        world.get_mut(ids[0]).unwrap().state.insert("stealth", 1);
        (cluster_with(&mut world, &param1(1.0), me, 2, 0).area, area)
    };
    let (found, area) = stealthed_at(STEALTH_RADIUS);
    assert_eq!(found, area);
    let (found, _) = stealthed_at(3.01);
    assert_eq!(found, OBJECT_INVALID);
}

/// `CCCreature::InitMembers` (0x006B4070): a creature's StealthRadius (+0x7F4) is the float at 0x00AE7130 (0x006B4532), 3.0.
#[test]
fn init_members_0x006b4070_gives_a_stealth_radius_of_3() {
    assert_eq!(STEALTH_RADIUS, 3.0);
}

/// The radius is abi_base's AOE_Param1 where AOE_Idx is 0, else persistent.gda's Radius at AOE_Idx (0x00671B0E), doubled
/// for an AOE_Type of 1 (0x00671B6F); a pair 5 m apart is one cluster only within a radius of 5 or more.
#[test]
fn the_radius_is_the_abilitys_area() {
    let pair = [(Vec3::new(6.0, 8.0, 0.0), 1), (Vec3::new(9.0, 12.0, 0.0), 1)];
    let found = |data: &Aoe| {
        let (mut world, area, me, _) = cluster_world(&pair, true);
        cluster_with(&mut world, data, me, 2, 0).area == area
    };
    assert!(!found(&param1(4.0)));
    assert!(found(&param1(5.0)));
    assert!(found(&Aoe {
        index: 0,
        kind: 1,
        param1: 2.5,
        radius: 0.0
    }));
    assert!(found(&Aoe {
        index: 7,
        kind: 0,
        param1: 1.0,
        radius: 5.0
    }));
    assert!(!found(&Aoe {
        index: 7,
        kind: 0,
        param1: 5.0,
        radius: 4.0
    }));
}

/// Only a living hostile candidate seeds a cluster (0x00671D64, slot 0x1D0 at 0x00671D76), and one dead now joins none
/// (0x00671DF8), though the tree met it alive.
#[test]
fn only_a_living_hostile_seeds_and_the_dead_join_none() {
    // Two allies: no seed, so not even a size of 0 finds a cluster.
    let (mut world, _, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 0), (Vec3::new(6.0, 6.0, 0.0), 0)], true);
    assert_eq!(cluster_with(&mut world, &Areas, me, 0, 0), no_cluster());
    // Two enemies; the second killed after the rebuild.
    let (mut world, area, me, ids) =
        cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 1)], true);
    assert_eq!(cluster_with(&mut world, &Areas, me, 2, 0).area, area);
    world.set_dead_for_test(ids[1], true);
    assert_eq!(cluster_with(&mut world, &Areas, me, 2, 0), no_cluster());
    let l = cluster_with(&mut world, &Areas, me, 1, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(5.0, 5.0, 0.0)));
}

/// A candidate joins at a distance not above the radius (5 m apart joins at a radius of 5, in
/// `the_radius_is_the_abilitys_area`); with a NaN radius nothing joins, the seed itself not (0x00671E95 is out on
/// unordered), so a cluster has no member: none for a size of 1, and for a size of 0 one of no enemies, whose centre is
/// 0/0 (0x006720C2).
#[test]
fn a_nan_radius_takes_no_member_not_even_the_seed() {
    let (mut world, _, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1)], true);
    assert_eq!(cluster_with(&mut world, &param1(f32::NAN), me, 1, 0), no_cluster());
    let (mut world, area, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1)], true);
    let l = cluster_with(&mut world, &param1(f32::NAN), me, 0, 0);
    assert_eq!(l.area, area);
    assert!(l.position.to_array().iter().all(|c| c.is_nan()), "{:?}", l.position);
}

/// The hold test (0x00671EAD-0x00671F64): a member after the seed is held to the new candidate by its distance from the
/// seed, not from the candidate. S, then B and A within 5 m of S but 6.08 m from each other: S's cluster takes all three.
#[test]
fn a_member_after_the_seed_holds_by_its_distance_from_the_seed() {
    let places = [
        (Vec3::new(10.0, 10.0, 0.0), 1),
        (Vec3::new(14.8, 10.5, 0.0), 1),
        (Vec3::new(10.5, 14.8, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    let l = cluster_with(&mut world, &param1(5.0), me, 3, 0);
    assert_eq!(l.area, area);
    assert_eq!(
        l.position,
        Vec3::new((10.0f32 + 14.8 + 10.5) / 3.0, (10.0f32 + 10.5 + 14.8) / 3.0, 0.0)
    );
}

/// The score is enemies less allies (0x00671FF5), the best the highest, a tie to the later cluster (`JL` at 0x00671FFD).
#[test]
fn the_score_is_enemies_less_allies_and_a_tie_goes_to_the_later() {
    // Three enemies and two allies together (score 1), then a pair of enemies (score 2): the pair, though it has fewer.
    let mut places: Vec<(Vec3, i32)> = [5.0f32, 5.4, 5.8, 6.2, 6.6]
        .iter()
        .zip([1, 0, 1, 0, 1])
        .map(|(&x, g)| (Vec3::new(x, x, 0.0), g))
        .collect();
    places.extend([(Vec3::new(12.0, 12.0, 0.0), 1), (Vec3::new(13.0, 13.0, 0.0), 1)]);
    let (mut world, area, me, _) = cluster_world(&places, true);
    let l = cluster_with(&mut world, &Areas, me, 2, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(12.5, 12.5, 0.0)));
    // Two pairs of enemies, each of score 2: the later.
    let pairs = [
        (Vec3::new(5.0, 5.0, 0.0), 1),
        (Vec3::new(6.0, 6.0, 0.0), 1),
        (Vec3::new(12.0, 12.0, 0.0), 1),
        (Vec3::new(13.0, 13.0, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&pairs, true);
    let l = cluster_with(&mut world, &Areas, me, 2, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(12.5, 12.5, 0.0)));
}

/// A cluster that would be best draws `Random(100)` (0x00671FFF) and is refused when the draw is below allies * ally fail,
/// the product wrapping (`IMUL` 0x0067200B).
#[test]
fn an_ally_refuses_a_cluster_when_the_draw_is_below_allies_times_the_fail() {
    // One enemy and one ally beside it: one cluster, one draw.
    let one = [(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 0)];
    let (mut twin, ..) = cluster_world(&one, true);
    let draw = twin.random_below(100);
    let found = |fail: i32| {
        let (mut world, area, me, _) = cluster_world(&one, true);
        cluster_with(&mut world, &Areas, me, 1, fail).area == area
    };
    assert!(found(draw));
    assert!(!found(draw + 1));
    // Two allies: 2 * 2^30 wraps to i32::MIN, below every draw; one less is above every draw.
    let two = [
        (Vec3::new(5.0, 5.0, 0.0), 1),
        (Vec3::new(5.5, 5.5, 0.0), 0),
        (Vec3::new(6.0, 6.0, 0.0), 0),
    ];
    let found = |fail: i32| {
        let (mut world, area, me, _) = cluster_world(&two, true);
        cluster_with(&mut world, &Areas, me, 1, fail).area == area
    };
    assert!(found(1 << 30));
    assert!(!found((1 << 30) - 1));
}

/// No best cluster, or a best seeded by the first candidate the walk met (`JLE` at 0x00672048), gives the default
/// location.
#[test]
fn no_best_or_a_best_seeded_by_the_first_candidate_gives_the_default() {
    // E1 alone (score 1), then E2 with an ally (score 0): E1's is best.
    let places = [
        (Vec3::new(5.0, 5.0, 0.0), 1),
        (Vec3::new(9.0, 9.0, 0.0), 0),
        (Vec3::new(10.0, 10.0, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    let l = cluster_with(&mut world, &Areas, me, 1, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(5.0, 5.0, 0.0)));
    // Two enemies wanted: none.
    assert_eq!(cluster_with(&mut world, &Areas, me, 2, 0), no_cluster());
    // The creator in no room is not in the tree, so E1 is the first candidate met.
    let (mut world, _, me, _) = cluster_world(&places, false);
    assert_eq!(cluster_with(&mut world, &Areas, me, 1, 0), no_cluster());
}

/// The centre sums the best cluster's members by slot, leaving out the slot whose index is an ally member's candidate
/// index (the flags set at 0x00671FC8, read at 0x00672085), and divides by its enemies (0x006720C2): E1, the ally A and
/// E2 (candidates 1 to 3) sum slots 0 and 1, E1 and A, over 2.
#[test]
fn the_centre_sums_by_slot_leaving_out_ally_candidate_indices_over_the_enemies() {
    let places = [
        (Vec3::new(5.0, 5.0, 0.0), 1),
        (Vec3::new(5.5, 5.5, 0.0), 0),
        (Vec3::new(6.0, 6.0, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&places, true);
    let l = cluster_with(&mut world, &Areas, me, 2, 0);
    assert_eq!((l.area, l.position, l.facing), (area, Vec3::new(5.25, 5.25, 0.0), 0.0));
}

/// The only state it changes is the random stream: one draw for each cluster that reaches the ally test, an ally fail of
/// 0 too, and none where no cluster has the size.
#[test]
fn it_draws_once_for_each_cluster_that_reaches_the_ally_test() {
    let pair = [(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 1)];
    let (mut twin, ..) = cluster_world(&pair, true);
    let draws: Vec<i32> = (0..3).map(|_| twin.random_below(100)).collect();
    let (mut world, _, me, ids) = cluster_world(&pair, true);
    let before: Vec<_> = ids.iter().map(|&o| world.get(o).unwrap().position).collect();
    assert_eq!(cluster_with(&mut world, &Areas, me, 3, 0), no_cluster());
    assert_eq!(world.random_below(100), draws[0]);
    let (mut world, _, me, ids) = cluster_world(&pair, true);
    cluster_with(&mut world, &Areas, me, 2, 0);
    assert_eq!(world.random_below(100), draws[2]);
    let after: Vec<_> = ids.iter().map(|&o| world.get(o).unwrap().position).collect();
    assert_eq!(before, after);
}

#[test]
fn a_visual_effects_location_and_the_traps() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::new(1.0, 2.0, 0.0));
    world.get_mut(me).unwrap().orientation = Vec3::new(0.0, 0.6, 0.8);
    // ApplyEffectVisualEffect(me, me, 77, PERMANENT, 0.0, 0); then where it is, with the
    // effect GetEffects finds on it.
    run(
        &mut world,
        me,
        vec![
            int(0),
            float(0.0),
            int(3),
            int(77),
            object(me),
            object(me),
            Op::Action {
                command: APPLY_EFFECT_VISUAL_EFFECT,
                args: 6,
            },
        ],
    );
    let e = world.get(me).unwrap().effects[0].clone();
    let handle = Value::Engine(Engine {
        kind: EFFECT,
        id: world.keep(EngineData::Effect(e.clone())),
    });
    let at = run(
        &mut world,
        me,
        vec![
            Op::Const(handle),
            Op::Action {
                command: GET_VISUAL_EFFECT_LOCATION,
                args: 1,
            },
        ],
    );
    let l = location_of(&world, &at[0]);
    assert_eq!((l.area, l.position), (area, Vec3::new(1.0, 2.0, 0.0)));
    // Its holder's +0x130 as it is (0x006647B4), a tilt kept.
    assert_eq!(l.orientation, Some(world.get(me).unwrap().orientation));
    // Held by an area (applied at a location): vectors 0 and 1 as position and orientation (0x00664768 to 0x00664786).
    let placed = Value::Engine(Engine {
        kind: EFFECT,
        id: world.keep(EngineData::Effect(crate::game::effects::EffectData {
            objects: vec![area],
            vectors: vec![Vec3::new(3.0, 4.0, 5.0), Vec3::new(0.0, 0.6, 0.8)],
            ..e.clone()
        })),
    });
    let at = run(
        &mut world,
        me,
        vec![
            Op::Const(placed),
            Op::Action {
                command: GET_VISUAL_EFFECT_LOCATION,
                args: 1,
            },
        ],
    );
    let l = location_of(&world, &at[0]);
    assert_eq!(
        (l.area, l.position, l.orientation),
        (area, Vec3::new(3.0, 4.0, 5.0), Some(Vec3::new(0.0, 0.6, 0.8)))
    );
    // Not a visual effect: the default location.
    let other = Value::Engine(Engine {
        kind: EFFECT,
        id: world.keep(EngineData::Effect(crate::game::effects::EffectData { kind: 1013, ..e })),
    });
    let at = run(
        &mut world,
        me,
        vec![
            Op::Const(other),
            Op::Action {
                command: GET_VISUAL_EFFECT_LOCATION,
                args: 1,
            },
        ],
    );
    assert_eq!(
        location_of(&world, &at[0]),
        Location::empty(),
        "area none, both vectors zero (0x007ABD00)"
    );
    // The trap fields are a placeable's alone.
    let trap = world.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
    let trigger = world.add(ObjectType::Trigger, "g", "g", area, Vec3::ZERO);
    for o in [trap, trigger] {
        world.get_mut(o).unwrap().state.insert("trap_detection_difficulty", 12);
        run(
            &mut world,
            me,
            vec![
                int(3),
                object(o),
                Op::Action {
                    command: SET_TRAP_DETECTED,
                    args: 2,
                },
            ],
        );
    }
    let get = |w: &mut World, o: u32| {
        run(
            w,
            me,
            vec![
                object(o),
                Op::Action {
                    command: GET_TRAP_DETECTION_DIFFICULTY,
                    args: 1,
                },
            ],
        )
    };
    assert_eq!(get(&mut world, trap), [Value::Int(12)]);
    assert_eq!(get(&mut world, trigger), [Value::Int(0)]);
    assert_eq!(world.get(trap).unwrap().state["trap_detected"], 3);
    assert!(!world.get(trigger).unwrap().state.contains_key("trap_detected"));
}

/// placeable_types' BaseType 220 for appearance 7.
struct BaseTypes;

impl crate::world::game::Data for BaseTypes {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 93 && column == "BaseType" && row == 7).then_some(220)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// The placeables' getters answer a placeable alone (-1 for GetPlaceableState, else 0 or "");
/// GetAOEFlags and SetAOEFlags an area of effect alone (DAOLib dev/script_commands/placeables.md, aoe.md).
#[test]
fn placeable_and_aoe_fields_by_the_objects_kind() {
    use crate::game::combat::tests::call;
    use Value::{Int as I, Object as O};
    let mut world = World::default();
    let area = area_with(&mut world);
    let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    for o in [chest, c] {
        let w = world.get_mut(o).unwrap();
        w.state.insert("pick_lock_level", 30);
        w.strings.insert("key_tag", "key".into());
        w.appearance = 7;
    }
    assert_eq!(call(&mut world, c, 286, &[O(chest)]), [I(0)]);
    assert_eq!(call(&mut world, c, 286, &[O(c)]), [I(-1)]);
    assert_eq!(call(&mut world, c, 286, &[O(OBJECT_INVALID)]), [I(-1)]);
    assert_eq!(call(&mut world, c, 157, &[O(chest)]), [I(30)]);
    assert_eq!(call(&mut world, c, 157, &[O(c)]), [I(0)]);
    assert_eq!(call(&mut world, c, 156, &[O(chest)]), [Value::String("key".into())]);
    assert_eq!(call(&mut world, c, 156, &[O(c)]), [Value::String("".into())]);
    // The base type is placeable_types', not the appearance; 0 with no tables.
    assert_eq!(call(&mut world, c, 153, &[O(chest)]), [I(0)]);
    let ops = vec![
        object(chest),
        Op::Action {
            command: GET_PLACEABLE_BASE_TYPE,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = Functions::new(&mut world);
    functions.data = Some(&BaseTypes);
    machine.run(&script, &mut functions).unwrap();
    assert_eq!(machine.stack(), [I(220)]);
    // SetAOEFlags on what is not an area of effect: nothing.
    call(&mut world, c, 335, &[O(chest), I(1)]);
    assert_eq!(call(&mut world, c, 334, &[O(chest)]), [I(0)]);
}

/// placeable_types' (93) BaseType for appearance 7 alone, as given.
struct BaseTypeOf(i32);

impl crate::world::game::Data for BaseTypeOf {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 93 && column == "BaseType" && row == 7).then_some(self.0)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// GetPlaceableBaseType of `o`, with the tables `data` gives (none for `None`).
fn get_placeable_base_type(world: &mut World, data: Option<&dyn crate::world::game::Data>, o: u32) -> Vec<Value> {
    let ops = vec![
        object(o),
        Op::Action {
            command: GET_PLACEABLE_BASE_TYPE,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = Functions::new(world);
    functions.data = data;
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// A placeable with appearance 7 in a fresh area.
fn placeable_of_appearance_7(world: &mut World) -> u32 {
    let area = area_with(world);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().appearance = 7;
    p
}

/// GetPlaceableBaseType answers a placeable's byte +0x638 (MOVZX at 0x0065EFF6): the base type the host set, as it is,
/// before any table.
#[test]
fn get_placeable_base_type_answers_the_placeables_base_type() {
    let mut world = World::default();
    let p = placeable_of_appearance_7(&mut world);
    world.get_mut(p).unwrap().state.insert("base_type", 1);
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&BaseTypeOf(220)), p),
        [Value::Int(1)]
    );
    assert_eq!(get_placeable_base_type(&mut world, None, p), [Value::Int(1)]);
}

/// placeable_types' BaseType is kept in a byte: its low 8 bits, unsigned (0..255).
#[test]
fn get_placeable_base_type_keeps_the_tables_low_byte_unsigned() {
    let mut world = World::default();
    let p = placeable_of_appearance_7(&mut world);
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&BaseTypeOf(220)), p),
        [Value::Int(220)]
    );
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&BaseTypeOf(0x1FF)), p),
        [Value::Int(0xFF)]
    );
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&BaseTypeOf(0x105)), p),
        [Value::Int(5)]
    );
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&BaseTypeOf(-1)), p),
        [Value::Int(255)]
    );
}

/// No tables, or no row for the appearance: the byte's default, 0.
#[test]
fn get_placeable_base_type_is_0_without_its_row() {
    let mut world = World::default();
    let p = placeable_of_appearance_7(&mut world);
    assert_eq!(get_placeable_base_type(&mut world, None, p), [Value::Int(0)]);
    world.get_mut(p).unwrap().appearance = 8;
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&BaseTypeOf(220)), p),
        [Value::Int(0)]
    );
}

/// Anything not a placeable is 0 (`GetPlaceableById` 0x005D5B40 null, the read skipped at 0x0065EFF4), whatever it holds.
#[test]
fn get_placeable_base_type_is_0_for_what_is_not_a_placeable() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let o = world.get_mut(c).unwrap();
    o.appearance = 7;
    o.state.insert("base_type", 3);
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&BaseTypeOf(220)), c),
        [Value::Int(0)]
    );
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&BaseTypeOf(220)), area),
        [Value::Int(0)]
    );
}

/// An id with no object is 0.
#[test]
fn get_placeable_base_type_is_0_for_no_object() {
    let mut world = World::default();
    placeable_of_appearance_7(&mut world);
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&BaseTypeOf(220)), OBJECT_INVALID),
        [Value::Int(0)]
    );
}

/// SetLocationOrientation stores an empty vector as (1, 0, 0): facing -90 (locations.md).
#[test]
fn an_empty_orientation_faces_minus_90() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let mut ops = vec![float(0.0), float(0.0), float(0.0)];
    ops.extend(location(area, 1.0, 1.0, 45.0));
    ops.push(Op::Action {
        command: SET_LOCATION_ORIENTATION,
        args: 2,
    });
    let got = run(&mut world, area, ops);
    // The vector stored is (1, 0, 0) (0x0065B8C0); its angle is `Vector3::ToAngle`'s (0x004EE570), whose factor (the double
    // at 0x00AF0E50) makes a quarter turn -90.00008, not -90 exactly.
    let east = location_of(&world, &got[0]);
    assert_eq!(east.vector(), Vec3::X);
    assert_eq!(east.facing, Vec3::X.to_angle());
    assert!((east.facing + 90.0).abs() < 1e-3, "{}", east.facing);
    let mut ops = vec![float(0.0), float(0.0), float(1.0)];
    ops.extend(location(area, 1.0, 1.0, 45.0));
    ops.push(Op::Action {
        command: SET_LOCATION_ORIENTATION,
        args: 2,
    });
    let got = run(&mut world, area, ops);
    // The exe reads (0, 0, 1) back as -180 through the sign of a zero; here it is 180.
    assert_eq!(location_of(&world, &got[0]).facing, 0.0);
    assert_eq!(
        crate::game::commands::mirror_facing(location_of(&world, &got[0]).facing),
        180.0
    );
}

/// Location(area, v, 0.0) is the script facing 0, south: the exe keeps no angle, only the vector `FromAngle(0)` with its y
/// negated (0x0065ADBA), (-0, -1, 0); its engine angle is that vector's `ToAngle` (0x004EE570), the exe's degree factor
/// making it a hair over 180. SetLocationFacing (0x0065B6F0) keeps the direction (-sin a, -cos a, 0), which
/// GetFacingFromLocation (0x0065B630) reads back as the script facing given.
#[test]
fn a_location_keeps_the_engine_angle_of_a_script_facing() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let got = run(&mut world, area, location(area, 1.0, 1.0, 0.0));
    let l = location_of(&world, &got[0]);
    assert_eq!(l.vector(), Vec3::new(-0.0, -1.0, 0.0));
    assert_eq!(l.facing, Vec3::new(-0.0, -1.0, 0.0).to_angle());
    assert!((l.facing - 180.0).abs() < 1e-3, "{}", l.facing);
    let mut ops = vec![float(90.0)];
    ops.extend(location(area, 1.0, 1.0, 0.0));
    ops.push(Op::Action {
        command: SET_LOCATION_FACING,
        args: 2,
    });
    let got = run(&mut world, area, ops);
    let read = crate::game::commands::get_facing_from_location(&location_of(&world, &got[0]));
    assert!((read - 90.0).abs() < 1e-4, "{read}");
}

/// DialogIsAmbient and GetConversationEntryParameter read the client app's +0x214 and +0x210 (0x0065DC00, 0x0065DBD0),
/// which the conversation's last action or condition set and left (0x007EEDC0, 0x007F0420).
#[test]
fn the_conversation_globals_are_the_last_actions() {
    use crate::game::combat::tests::call;
    use Value::Int as I;
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert_eq!(call(&mut world, c, 344, &[]), [I(0)]);
    assert_eq!(call(&mut world, c, 443, &[]), [I(0)]);
    world.conversation_globals = crate::conversation::globals::ConversationGlobals {
        parameter: 7,
        ambient: true,
    };
    assert_eq!(call(&mut world, c, 344, &[]), [I(1)]);
    assert_eq!(call(&mut world, c, 443, &[]), [I(7)]);
}

/// `DIALOGISAMBIENT` (0x0065DC00) pushes 1 for the client app's +0x214 byte set and 0 for it clear (`SETNZ` at 0x0065DC0F):
/// clear before any conversation action or condition has run.
#[test]
fn dialog_is_ambient_0x0065dc00_pushes_the_ambient_byte_as_one_or_zero() {
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::DIALOG_IS_AMBIENT;
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert_eq!(call(&mut world, c, DIALOG_IS_AMBIENT, &[]), [Value::Int(0)]);
    for (ambient, pushed) in [(true, 1), (false, 0)] {
        world.conversation_globals.ambient = ambient;
        assert_eq!(call(&mut world, c, DIALOG_IS_AMBIENT, &[]), [Value::Int(pushed)]);
    }
}

/// `DIALOGISAMBIENT` (0x0065DC00) only reads the byte: asked again, and with the conversation over, it answers the same,
/// the flag neither cleared nor restored.
#[test]
fn dialog_is_ambient_0x0065dc00_leaves_the_flag_as_it_is() {
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::DIALOG_IS_AMBIENT;
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.switch_mode(GameMode::Dialog, true);
    world.conversation_globals.ambient = true;
    assert_eq!(call(&mut world, c, DIALOG_IS_AMBIENT, &[]), [Value::Int(1)]);
    world.leave_dialogue();
    assert_eq!(call(&mut world, c, DIALOG_IS_AMBIENT, &[]), [Value::Int(1)]);
    assert!(world.conversation_globals.ambient);
}

/// `DIALOGISAMBIENT` (0x0065DC00) pops nothing: what lay on the stack stays under the one int pushed, whatever the caller.
#[test]
fn dialog_is_ambient_0x0065dc00_pops_nothing_whatever_the_caller() {
    use crate::scripting::commands::names::DIALOG_IS_AMBIENT;
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.conversation_globals.ambient = true;
    let script = std::sync::Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(Value::Int(4)),
            Op::Action {
                command: DIALOG_IS_AMBIENT,
                args: 0,
            },
            Op::Retn,
        ],
    ));
    for caller in [c, OBJECT_INVALID] {
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        assert_eq!(machine.stack(), [Value::Int(4), Value::Int(1)]);
    }
}

/// `GETCONVERSATIONENTRYPARAMETER` (0x0065DBD0) pushes the client app's +0x210 as it holds it (0x0065DBD5): 0 before any
/// conversation action or condition has run, then the last one's ScriptParameter, a negative one as it is.
#[test]
fn get_conversation_entry_parameter_0x0065dbd0_pushes_the_last_parameter_set() {
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::GET_CONVERSATION_ENTRY_PARAMETER;
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert_eq!(
        call(&mut world, c, GET_CONVERSATION_ENTRY_PARAMETER, &[]),
        [Value::Int(0)]
    );
    for parameter in [3, -2] {
        world.conversation_globals.parameter = parameter;
        assert_eq!(
            call(&mut world, c, GET_CONVERSATION_ENTRY_PARAMETER, &[]),
            [Value::Int(parameter)]
        );
    }
}

/// `GETCONVERSATIONENTRYPARAMETER` (0x0065DBD0) only reads the global: asked again, and with the conversation over, it
/// answers the same, the value neither cleared nor restored.
#[test]
fn get_conversation_entry_parameter_0x0065dbd0_leaves_the_parameter_as_it_is() {
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::GET_CONVERSATION_ENTRY_PARAMETER;
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.switch_mode(GameMode::Dialog, true);
    world.conversation_globals.parameter = 5;
    assert_eq!(
        call(&mut world, c, GET_CONVERSATION_ENTRY_PARAMETER, &[]),
        [Value::Int(5)]
    );
    world.leave_dialogue();
    assert_eq!(
        call(&mut world, c, GET_CONVERSATION_ENTRY_PARAMETER, &[]),
        [Value::Int(5)]
    );
    assert_eq!(world.conversation_globals.parameter, 5);
}

/// `GETCONVERSATIONENTRYPARAMETER` (0x0065DBD0) pops nothing (no StackPop in it): what lay on the stack stays under the
/// one int pushed, and the caller, an object or none, does not change the answer.
#[test]
fn get_conversation_entry_parameter_0x0065dbd0_pops_nothing_whatever_the_caller() {
    use crate::scripting::commands::names::GET_CONVERSATION_ENTRY_PARAMETER;
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.conversation_globals.parameter = 9;
    let script = std::sync::Arc::new(Script::assemble(
        "test",
        vec![
            Op::Const(Value::Int(1)),
            Op::Action {
                command: GET_CONVERSATION_ENTRY_PARAMETER,
                args: 0,
            },
            Op::Retn,
        ],
    ));
    for caller in [c, OBJECT_INVALID] {
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        assert_eq!(machine.stack(), [Value::Int(1), Value::Int(9)]);
    }
}

/// Dialogue mode deactivates the creatures that were hostile when they were grouped, and activates what it listed on leaving
/// (`DeactivateHostiles` 0x0068F6B0, `ReactivateHostiles` 0x0068F7A0), whether or not one died meanwhile: the test is the
/// cached IsHostile `OnGroupChanged` (0x006B8250) wrote, so a hostility set in the matrix after the grouping changes
/// nothing, unless the controlled creature's area holds the creature: the change's refresh (`QueuePerceivedOfGroup`
/// 0x006B8470) writes the cache again there.
/// A party member stays active, and the list is walked in the order the objects were registered.
#[test]
fn dialogue_mode_deactivates_those_grouped_hostile_and_reactivates_exactly_them() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let creature = |world: &mut World, tag: &str, group: i32| {
        let c = world.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
        world.get_mut(c).unwrap().state.insert("group", group);
        crate::game::combat::perception::cache_hostility(world, c);
        world.set_dead_for_test(c, false);
        c
    };
    let hostile = creature(&mut world, "hostile", 1);
    let dying = creature(&mut world, "dying", 1);
    let dead = creature(&mut world, "dead", 1);
    let friend = creature(&mut world, "friend", 2);
    let ally = creature(&mut world, "ally", 1);
    // Grouped friendly (group 3), then made hostile in the matrix: the exe's cache does not follow, but for a creature
    // of the controlled creature's area, whose cache the change refreshes.
    let later = creature(&mut world, "later", 3);
    let far_area = world.add(ObjectType::Area, "far", "far", world.module(), Vec3::ZERO);
    let afar = creature(&mut world, "afar", 3);
    world.get_mut(afar).unwrap().area = far_area;
    world.set_hostile(0, 3, true);
    crate::game::combat::perception::group_hostility_changed(&mut world, 0, 3);
    world.set_dead_for_test(dead, true);
    world.get_mut(ally).unwrap().state.insert("follower_state", 1);
    world.switch_mode(GameMode::Dialog, true);
    assert!(!world.get(hostile).unwrap().active);
    assert!(!world.get(dying).unwrap().active);
    assert!(world.get(dead).unwrap().active, "a dead one is left alone");
    assert!(world.get(friend).unwrap().active);
    assert!(
        world.get(afar).unwrap().active,
        "a hostility set after its grouping is not the cache of a creature outside the controlled area"
    );
    assert!(
        !world.get(later).unwrap().active,
        "the refresh of a hostility change rewrites the cache of the controlled area's creatures"
    );
    assert!(world.get(ally).unwrap().active, "a party member stays active");
    world.set_dead_for_test(dying, true);
    world.switch_mode(GameMode::Explore, true);
    assert!(world.get(hostile).unwrap().active);
    assert!(
        world.get(dying).unwrap().active,
        "one that died meanwhile is activated all the same"
    );
    assert!(world.get(dead).unwrap().active);
}

/// The id list dialogue mode walks is `ClientAIMaster`'s, in registration order, and holds only objects shown or still
/// fading out (`SetVisible` 0x0069A950 registers, `UpdateFade` 0x00695A90 unregisters at nothing).
#[test]
fn the_visible_list_keeps_registration_order_and_drops_what_has_faded_out() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    let position = |w: &World, id| w.visible_order().iter().position(|&x| x == id).unwrap();
    assert!(position(&world, a) < position(&world, b));
    crate::world::objects::scene::set_visible(&mut world, a, false, 0.0, 0.0);
    assert!(world.visible_order().contains(&a), "fading out, still listed");
    crate::world::objects::scene::tick_scene(&mut world, 1.0, 1.0);
    assert!(!world.visible_order().contains(&a), "faded out, off the list");
    crate::world::objects::scene::set_visible(&mut world, a, true, 0.0, 0.0);
    assert!(position(&world, b) < position(&world, a), "re-registered at the end");
    world.destroy(b);
    assert!(!world.visible_order().contains(&b));
}

/// An object a script makes is out of the scene as `CCObject`'s constructor leaves it (0x00699670: shown byte, target and
/// alpha 0) until the band pass `SetActive` asks for shows it, which in explore fades it in over half a second, so a summon
/// does not pop into view.
#[test]
fn a_made_creature_fades_in_when_the_band_pass_shows_it() {
    let mut w = World::default();
    let area = area_with(&mut w);
    w.interface.game_mode = GameMode::Explore;
    let id = Functions::new(&mut w).create_object(32, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR);
    assert_eq!(crate::world::objects::scene::scene_alpha(&w, id), 0.0);
    assert!(w.band_pass_due, "the activation asks for the pass at once");
    crate::world::objects::scene::set_visible(&mut w, id, true, 0.1, 0.1);
    let partway = crate::world::objects::scene::scene_alpha(&w, id);
    assert!(partway > 0.0 && partway < 1.0, "fading in, not shown at once");
    crate::world::objects::scene::tick_scene(&mut w, 1.0, 1.0);
    assert_eq!(crate::world::objects::scene::scene_alpha(&w, id), 1.0);
}

/// `ClientAIMaster::AddObject` (0x00649BE0) has one caller, `CCObject::SetVisible` (0x0069A950, the call at 0x0069A9A6),
/// made where the object is shown and its registered byte (+0x431) is clear (0x0069A991), as `CCObject`'s constructor
/// leaves it (0x006999CE) with the visible byte (+0x1AC, 0x00699841): an object a script makes is on the shown list from
/// its first show, not from its making, once, behind every object shown before it.
#[test]
fn set_visible_0x0069a950_lists_a_made_object_at_its_first_show() {
    let mut w = World::default();
    let area = area_with(&mut w);
    w.interface.game_mode = GameMode::Explore;
    let made = Functions::new(&mut w).create_object(32, "hurlock", here(area), "", true, NO_PERM_DEATH_CLEAR);
    assert!(!w.visible_order().contains(&made), "made, not yet shown: not listed");
    let later = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    crate::world::objects::scene::set_visible(&mut w, made, true, 0.1, 0.1);
    let order = w.visible_order();
    assert_eq!(order.iter().filter(|&&v| v == made).count(), 1, "listed once");
    assert_eq!(order.last(), Some(&made), "behind the object listed before its show");
    assert!(order.contains(&later));
}

/// `CCObject`'s constructor (0x00699670) leaves every object unshown and unregistered (the visible byte +0x1AC cleared at
/// 0x00699841, the registered byte +0x431 at 0x006999CE), whoever makes it: an object an area's load makes is on
/// `ClientAIMaster`'s list from its first `SetVisible(1)` (0x0069A950, `AddObject` 0x00649BE0 at 0x0069A9A6), behind what
/// was shown before it, not from its making.
#[test]
#[ignore = "closed by the masters' reshape: an object is made unshown and unlisted"]
fn ccobject_0x00699670_makes_every_object_unshown_and_unlisted() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let made = w.add(ObjectType::Placeable, "made", "made", area, Vec3::ZERO);
    assert!(!w.get(made).unwrap().scene.shown(), "made: not shown");
    assert!(!w.visible_order().contains(&made), "made: not listed");
    let later = w.add(ObjectType::Placeable, "later", "later", area, Vec3::ZERO);
    crate::world::objects::scene::set_visible(&mut w, later, true, 0.0, 0.0);
    crate::world::objects::scene::set_visible(&mut w, made, true, 0.0, 0.0);
    let order = w.visible_order();
    let at = |o: u32| order.iter().position(|&v| v == o);
    assert!(at(later).is_some() && at(later) < at(made), "listed in the order shown");
}

/// `EnablevEvent` (`CCObject::SetEventEnabled` 0x00698C00) switches one event type off and on for one object; the others pass.
#[test]
fn an_event_type_switched_off_stays_off_for_that_object_alone() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    world.set_event_enabled(a, 7, false);
    assert!(world.get(a).unwrap().disabled_events.contains(&7));
    assert!(world.get(b).unwrap().disabled_events.is_empty());
    assert!(world.get(a).unwrap().disabled_events.len() == 1);
    world.set_event_enabled(a, 7, true);
    assert!(world.get(a).unwrap().disabled_events.is_empty());
    world.set_event_enabled(OBJECT_INVALID, 7, false);
}

/// An object that is destroyed leaves nothing attached to it: an area of effect it owned has no owner afterwards
/// (`~CCObject` 0x0069A140 sets each attached object's owner link, +0x118, to -1).
#[test]
fn what_was_attached_to_a_destroyed_object_loses_its_owner() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let aoe = world.add(ObjectType::AreaOfEffect, "a", "", area, Vec3::ZERO);
    world.get_mut(aoe).unwrap().aoe.as_mut().unwrap().owner = owner;
    world.destroy(owner);
    assert_eq!(world.get(aoe).unwrap().aoe.as_ref().unwrap().owner, OBJECT_INVALID);
}

/// `~CCObject` (0x0069A140) also sets the owner link (+0x118) to -1 on every object of the list (0x0069A330-0x0069A36B),
/// not only the first. An object attached to a different owner keeps its link.
#[test]
fn ccobject_destructor_0x0069a140_unlinks_every_attached_object_and_no_other() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "x", "x", area, Vec3::ZERO);
    let aoes: Vec<u32> = (0..3)
        .map(|_| world.add(ObjectType::AreaOfEffect, "a", "", area, Vec3::ZERO))
        .collect();
    for (i, &a) in aoes.iter().enumerate() {
        world.get_mut(a).unwrap().aoe.as_mut().unwrap().owner = if i == 2 { other } else { owner };
    }
    world.destroy(owner);
    let owner_of = |w: &World, a: u32| w.get(a).unwrap().aoe.as_ref().unwrap().owner;
    assert_eq!(owner_of(&world, aoes[0]), OBJECT_INVALID);
    assert_eq!(owner_of(&world, aoes[1]), OBJECT_INVALID);
    assert_eq!(owner_of(&world, aoes[2]), other);
}

/// `~CCObject` (0x0069A140): an attached object that is destroyed comes off its owner's list (`VectorRemoveValue` at
/// 0x0069A31E on the owner's +0x108). The owner itself stays, and so does the link of whatever else is attached to it.
#[test]
fn ccobject_destructor_0x0069a140_takes_an_attached_object_off_its_owners_list() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let gone = world.add(ObjectType::AreaOfEffect, "a", "", area, Vec3::ZERO);
    let kept = world.add(ObjectType::AreaOfEffect, "b", "", area, Vec3::ZERO);
    for a in [gone, kept] {
        world.get_mut(a).unwrap().aoe.as_mut().unwrap().owner = owner;
    }
    world.destroy(gone);
    assert!(world.get(owner).is_some());
    let attached: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world
                .get(id)
                .and_then(|o| o.aoe.as_ref())
                .is_some_and(|a| a.owner == owner)
        })
        .collect();
    assert_eq!(attached, [kept]);
}

/// `~CCObject` (0x0069A140) takes a destroyed object off `ClientAIMaster`'s id list (`UnregisterObject` 0x00649C30, the
/// call at 0x0069A39C), so it gets no more client updates. The other objects stay on the list, in their order.
#[test]
fn ccobject_destructor_0x0069a140_takes_the_object_off_the_client_list() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Placeable, "b", "b", area, Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let listed = |w: &World| -> Vec<u32> {
        w.visible_order()
            .iter()
            .copied()
            .filter(|x| [a, b, c].contains(x))
            .collect()
    };
    assert_eq!(listed(&world), [a, b, c], "fixture: listed");
    world.destroy(b);
    assert_eq!(listed(&world), [a, c]);
}

/// `~CCObject` (0x0069A140) removes the object from the game object array (`CGameObjectArray::RemoveObject`, the call at
/// 0x0069A3C7). After that `GetObjectById` (0x00695C80) finds nothing for its id and the other objects are still found.
#[test]
fn ccobject_destructor_0x0069a140_removes_the_object_from_the_object_array() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    assert!(world.destroy(a).is_some());
    assert!(world.get(a).is_none());
    assert!(!world.ids().contains(&a));
    assert!(world.get(b).is_some());
    assert!(world.destroy(a).is_none(), "a second destroy finds nothing");
}

/// The animation event "VFXInstant" (`CCObject::OnAnimEventVFXInstant` 0x00696DE0) plays a visual effect once, the row in the
/// event's string, and keeps none on the object; a row of 0 and a model drawn above level 2 play nothing.
#[test]
fn a_vfx_instant_event_plays_its_row_once_and_keeps_nothing() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.model_levels.insert(c, 3);
    {
        let mut f = Functions::new(&mut world);
        f.anim_event_vfx_instant(c, "0");
        f.anim_event_vfx_instant(c, "1514");
        assert!(f.world.instant_visuals.is_empty());
        f.world.model_levels.insert(c, 0);
        f.anim_event_vfx_instant(c, "1514");
    }
    assert_eq!(world.instant_visuals.len(), 1);
    let (target, e) = &world.instant_visuals[0];
    assert_eq!((*target, e.ints.as_slice(), e.creator), (c, &[1514][..], c));
    // Listed as every effect is (0x007A1920), it is gone at the holder's next age (0x007A0B10).
    crate::game::effects::expire_effects(&mut Functions::new(&mut world));
    assert!(world.get(c).unwrap().effects.is_empty());
}

/// An object with no group of its own has none: -1, the constructor's (`CCObject::CCObject` 0x00699670, +0x3C0, kept where
/// `ReadFields` 0x0069AAD0 finds no GroupId), not GROUP_PC (0). The hostility matrix has no row for it, so it is hostile to
/// no group and none to it.
#[test]
fn an_object_without_a_group_has_the_constructors_minus_one() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let item = world.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let loner = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
    let foe = world.add(ObjectType::Creature, "f", "f", area, Vec3::new(1.0, 0.0, 0.0));
    world.get_mut(foe).unwrap().state.insert("group", 1);
    assert_eq!(crate::game::combat::perception::group(&world, item), -1);
    assert_eq!(crate::game::combat::perception::group(&world, loner), -1);
    assert!(
        !crate::game::combat::hostile_to(&world, loner, foe) && !crate::game::combat::hostile_to(&world, foe, loner)
    );
    assert!(!crate::game::combat::hostile_to_group(&world, 1, loner));
}

/// GetPlotSummary (0x006640B0) answers only what lies between the summary markers of the flag's text, and "" when either
/// marker is missing.
#[test]
fn a_plot_summary_is_the_text_between_its_markers() {
    assert_eq!(get_plot_summary("Intro <summary>The gist.</summary> more"), "The gist.");
    assert_eq!(get_plot_summary("no markers"), "");
    assert_eq!(get_plot_summary("<summary>unclosed"), "");
}

/// GetPlotSummary (0x006640B0, 0x00664256): a close marker before the open marker's end wraps substr's unsigned count, so the
/// rest of the text after the open marker comes back.
#[test]
fn a_plot_summary_with_the_close_marker_first_is_the_rest_after_the_open_one() {
    assert_eq!(get_plot_summary("</summary> x <summary>abc"), "abc");
}

/// A dead placeable that is removed when dead fades out while its 3 s run (`OnAnimEventAnimationDone` 0x0074D200:
/// `SetVisibilityTarget(0)` 0x00695C00, then the destroy), not only at the destroy.
#[test]
fn a_visibility_target_of_hidden_fades_the_object_out() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let id = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(crate::world::objects::scene::scene_alpha(&w, id), 1.0);
    crate::world::objects::scene::set_visibility_target(&mut w, id, false);
    crate::world::objects::scene::tick_scene(&mut w, 0.25, 0.25);
    let partway = crate::world::objects::scene::scene_alpha(&w, id);
    assert!(partway > 0.0 && partway < 1.0, "fading out, not gone at once");
    crate::world::objects::scene::tick_scene(&mut w, 1.0, 1.0);
    assert_eq!(crate::world::objects::scene::scene_alpha(&w, id), 0.0);
}

/// A data double whose install holds the conversations named, and no other.
struct Conversations(&'static [&'static str]);

impl crate::world::game::Data for Conversations {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn conversation_opens(&self, name: &str) -> bool {
        self.0.contains(&name)
    }
}

/// BeginConversation (440, 0x0065D9A0 -> CCObject::BeginConversation 0x006976B0): with no name the target's own conversation
/// (+0x3D8, 0x0069771C) is opened; a file that does not open asks nothing and answers 0 (0x00697752 `jz` -> 0x00697790
/// `xor al, al`), one that opens is asked for and answers 1 (0x0069777B).
#[test]
fn begin_conversation_answers_whether_the_file_opens() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let talker = world.add(ObjectType::Creature, "talker", "talker", area, Vec3::ZERO);
    world.set_dead_for_test(talker, false);
    let hero = world.hero();
    let data = Conversations(&["talker_own"]);
    let ask = |world: &mut World, named: &str| {
        let ops = vec![
            Op::Const(Value::Resource(Arc::from(named))), // StackPopResource, 0x0065DA3E
            object(talker),
            object(hero),
            Op::Action {
                command: BEGIN_CONVERSATION,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(world);
        functions.data = Some(&data);
        machine.run(&script, &mut functions).unwrap();
        machine.stack().to_vec()
    };
    assert_eq!(ask(&mut world, ""), [Value::Int(0)], "no conversation of its own");
    world
        .get_mut(talker)
        .unwrap()
        .strings
        .insert("dialog", "talker_own".into());
    assert_eq!(ask(&mut world, ""), [Value::Int(1)]);
    assert_eq!(
        ask(&mut world, "missing.dlg"),
        [Value::Int(0)],
        "a named file that does not open"
    );
    assert_eq!(world.conversations, [(hero, talker, "talker_own".to_string())]);
}

/// BeginConversation (440) run by a script: `initiator` asks `target` for the conversation `named`, the install holding
/// `opens`; what it leaves on the stack.
fn begin_conversation(
    world: &mut World,
    opens: &'static [&'static str],
    initiator: u32,
    target: u32,
    named: &str,
) -> Vec<Value> {
    let data = Conversations(opens);
    let ops = vec![
        Op::Const(Value::Resource(Arc::from(named))),
        object(target),
        object(initiator),
        Op::Action {
            command: BEGIN_CONVERSATION,
            args: 3,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = Functions::new(world);
    functions.data = Some(&data);
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// A live, active creature of its own conversation "own", in an area, and another creature to start it.
fn talker_and_initiator(world: &mut World) -> (u32, u32) {
    let area = area_with(world);
    let talker = world.add(ObjectType::Creature, "talker", "talker", area, Vec3::ZERO);
    world.set_dead_for_test(talker, false);
    world.get_mut(talker).unwrap().strings.insert("dialog", "own".into());
    let initiator = world.add(ObjectType::Creature, "asker", "asker", area, Vec3::new(1.0, 0.0, 0.0));
    world.set_dead_for_test(initiator, false);
    (talker, initiator)
}

/// `CCObject::BeginConversation` 0x006976B0: an inactive target (+0x2C5 clear, `jz` at 0x006976ED) asks for nothing and
/// answers 0 (0x00697790), though its conversation opens.
#[test]
fn begin_conversation_0x006976b0_of_an_inactive_target_asks_nothing() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    world.get_mut(talker).unwrap().active = false;
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(0)]
    );
    assert!(world.conversations.is_empty());
}

/// `CCObject::BeginConversation` 0x006976B0: a dead target (`ForScript_IsDead` 0x00695300, health at or below 0: `jnz` at
/// 0x006976FA) asks for nothing and answers 0, though its conversation opens.
#[test]
fn begin_conversation_0x006976b0_of_a_dead_target_asks_nothing() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    world.set_dead_for_test(talker, true);
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(0)]
    );
    assert!(world.conversations.is_empty());
}

/// `CCObject::BeginConversation` 0x006976B0: a name given is the one opened (0x00697709 `jnz` to `operator=` at
/// 0x0069772E), not the target's own, even where its own would open and the one named does not.
#[test]
fn begin_conversation_0x006976b0_opens_the_name_given() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    assert_eq!(
        begin_conversation(&mut world, &["own", "other"], initiator, talker, "other"),
        [Value::Int(1)]
    );
    assert_eq!(world.conversations, [(initiator, talker, "other".to_string())]);
    world.conversations.clear();
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, "other"),
        [Value::Int(0)],
        "the own conversation is not fallen back on"
    );
    assert!(world.conversations.is_empty());
}

/// `CCObject::BeginConversation` 0x006976B0: with no name the target's own conversation (+0x3D8, `ResRef::ToString` at
/// 0x00697722) is opened.
#[test]
fn begin_conversation_0x006976b0_with_no_name_opens_the_targets_own() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(1)]
    );
    assert_eq!(world.conversations, [(initiator, talker, "own".to_string())]);
}

/// `CCObject::BeginConversation` 0x006976B0: a conversation that opens is asked for (`SetGameMode(4, 1, data)` at
/// 0x00697765), the target its owner and the initiator given its other party (`GameModeDialogData::Create` 0x0068CEE0 with
/// the target's id from 0x00697736 and the initiator), and answers 1 (0x0069777B).
#[test]
fn begin_conversation_0x006976b0_asks_for_what_opens_with_its_owner_and_initiator() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    assert_ne!(initiator, crate::game::party::selection::controlled(&world));
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(1)]
    );
    assert_eq!(world.conversations, [(initiator, talker, "own".to_string())]);
}

/// `GameModeDialogData::Create` (0x0068CEE0): the force byte is the caller's (0x0068CF6A). `CCObject::BeginConversation`
/// passes 0 (`PUSH 0x0` at 0x0069773F), so its conversation is filed unforced (`world.conversations`), never as the forced
/// slideshow request.
#[test]
fn game_mode_dialog_data_create_0x0068cee0_files_a_begin_conversation_unforced() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(1)]
    );
    assert_eq!(world.conversations, [(initiator, talker, "own".to_string())]);
    assert_eq!(world.interface.slideshow, None);
}

/// BeginConversation (0x0065D9A0): the target as its own initiator asks for the conversation with the controlled creature
/// as the initiator (0x0065DAA5, then the initiator pushed at 0x0065DAE7).
#[test]
fn begin_conversation_0x0065d9a0_of_the_target_itself_asks_with_the_controlled_creature() {
    let mut world = World::default();
    let (talker, _) = talker_and_initiator(&mut world);
    let controlled = crate::game::party::selection::controlled(&world);
    assert_ne!(controlled, talker);
    assert_eq!(
        begin_conversation(&mut world, &["own"], talker, talker, ""),
        [Value::Int(1)]
    );
    assert_eq!(world.conversations, [(controlled, talker, "own".to_string())]);
}

/// BeginConversation (0x0065D9A0): an area as the target is not found by `GetObjectById` (0x005D5BE0, slot 0x18 null) and
/// answers 0, asking nothing, though it is active and has a conversation that opens.
#[test]
fn begin_conversation_0x0065d9a0_of_an_area_answers_0() {
    let mut world = World::default();
    let (_, initiator) = talker_and_initiator(&mut world);
    let area = world.add(ObjectType::Area, "a2", "a2", world.module(), Vec3::ZERO);
    world.set_dead_for_test(area, false);
    world.get_mut(area).unwrap().strings.insert("dialog", "own".into());
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, area, ""),
        [Value::Int(0)]
    );
    assert!(world.conversations.is_empty());
}

/// BeginConversation (0x0065D9A0): the name given is cut at its first '.' before it is opened (0x0065DA73): "other.dlg"
/// opens "other".
#[test]
fn begin_conversation_0x0065d9a0_opens_the_name_cut_at_its_dot() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    assert_eq!(
        begin_conversation(&mut world, &["other"], initiator, talker, "other.dlg"),
        [Value::Int(1)]
    );
    assert_eq!(world.conversations, [(initiator, talker, "other".to_string())]);
}

/// BeginConversation (0x0065D9A0): the name is popped as a resource (`StackPopResource` at 0x0065DA3E); a string in its
/// place fails the pop and the script with it (the `JZ` at 0x0065DA45), nothing pushed and nothing asked for.
#[test]
fn begin_conversation_0x0065d9a0_a_name_that_is_no_resource_fails_the_script() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    let data = Conversations(&["own"]);
    let ops = vec![
        Op::Const(Value::String(Arc::from("own"))),
        object(talker),
        object(initiator),
        Op::Action {
            command: BEGIN_CONVERSATION,
            args: 3,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let ran = {
        let mut functions = Functions::new(&mut world);
        functions.data = Some(&data);
        machine.run(&script, &mut functions).map(|_| ())
    };
    assert!(ran.is_err());
    assert!(!machine.stack().contains(&Value::Int(0)) && !machine.stack().contains(&Value::Int(1)));
    assert!(world.conversations.is_empty());
}

/// BeginConversation (0x0065D9A0): a target whose deactivation is pending is not active (`CCObject::IsActive` 0x00699FA0,
/// slot 0x6C of +0x70, called at 0x0065DACD: +0x421 set) and answers 0, asking nothing, though its active byte is set.
#[test]
fn begin_conversation_0x0065d9a0_of_a_target_being_deactivated_answers_0() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    world.get_mut(talker).unwrap().deactivating = true;
    assert!(world.get(talker).unwrap().active);
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(0)]
    );
    assert!(world.conversations.is_empty());
}

/// `~CCObject` (0x0069A140): a destroyed object has its visual effects removed gracefully (`RemoveEffectsOfObject(id, true)`
/// 0x0079EC20, at 0x0069A440) and its floaties cleared by the host's layer. A placeable here: a creature's own destructor
/// has destroyed its effects before (0x006BB37C).
#[test]
fn a_destroyed_object_asks_for_its_visual_effects_to_stop_gracefully() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert!(world.vfx_removals.is_empty());
    world.destroy(p);
    assert_eq!(world.vfx_removals, [(p, true)]);
}

/// apr_base's Height and Height_F of appearance 1, and placeable_types' Height of appearance 7.
struct Heights;

impl crate::world::game::Data for Heights {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (2, "Height", 1) => Some(1.75),
            (2, "Height_F", 1) => Some(1.6),
            (93, "Height", 7) => Some(2.5),
            _ => None,
        }
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// `UpdateRoom` 0x00695DA5: a creature's ray starts its appearance's height above it (`CCCreature::GetHeight` 0x006A1A30,
/// the appearance's +0x64), the female column for a woman (`SizeFromAprBase` 0x00748A7C) and 1.8 for a row with none
/// (0x00AFEBA0); a placeable's its type's height where it has a model (`CCPlaceable::GetHeight` 0x00750F80, +0x6C8 from
/// `GetModelTopHeight` 0x0074CCA1), 0 with none; any other object's at its place (`CCObject::GetHeight` 0x0069A030).
#[test]
fn update_room_starts_the_ray_at_the_objects_height() {
    use crate::test_support::{creature, world};
    let (mut w, area) = world();
    let man = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(man).unwrap().appearance = 1;
    let woman = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(woman).unwrap().appearance = 1;
    w.get_mut(woman).unwrap().state.insert("gender", 2);
    let unknown = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(unknown).unwrap().appearance = 99;
    let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 0.0, 3.0));
    w.get_mut(chest).unwrap().appearance = 7;
    let waypoint = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    let d: Option<&dyn crate::world::game::Data> = Some(&Heights);
    assert_eq!(get_height(&w, d, man, true), 1.75);
    assert_eq!(get_height(&w, d, woman, true), 1.6);
    assert_eq!(get_height(&w, d, unknown, true), 1.8);
    assert_eq!(get_height(&w, d, chest, true), 2.5);
    assert_eq!(get_height(&w, d, chest, false), 0.0, "a placeable with no model");
    assert_eq!(get_height(&w, d, waypoint, true), 0.0);
}

/// A placeable in an area at `z`, with the appearance (placeable_types row) given.
fn placeable_of(row: i32, z: f32) -> (World, u32) {
    let (mut w, area) = crate::test_support::world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 0.0, z));
    w.get_mut(p).unwrap().appearance = row;
    (w, p)
}

/// `CCPlaceable::GetHeight` (0x00750F80) answers +0x6C8, which `GetModelTopHeight` (0x0074CC80) stores as the model
/// loads: placeable_types' (table 93, 0x0074CCC6) non-zero Height for a placeable with a model.
#[test]
fn ccplaceable_get_height_0x00750f80_a_model_with_a_type_height_has_it() {
    let (w, p) = placeable_of(7, 0.0);
    assert_eq!(get_height(&w, Some(&Heights), p, true), 2.5);
}

/// 0x00750F80: a placeable with no model has +0x6C8 0; nor does a type with no Height, or a Height of 0, give one with no
/// model box at hand.
#[test]
fn ccplaceable_get_height_0x00750f80_no_model_or_no_type_height_is_0() {
    struct ZeroHeight;
    impl crate::world::game::Data for ZeroHeight {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
            (table == 93 && column == "Height").then_some(0.0)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }
    let (w, p) = placeable_of(7, 0.0);
    assert_eq!(get_height(&w, Some(&Heights), p, false), 0.0, "no model");
    let (w, q) = placeable_of(8, 0.0);
    assert_eq!(get_height(&w, Some(&Heights), q, true), 0.0, "a row with no Height");
    assert_eq!(get_height(&w, Some(&ZeroHeight), q, true), 0.0, "a Height of 0");
    assert_eq!(get_height(&w, None, q, true), 0.0, "no tables");
}

/// 0x00750F80 `FLD [ECX + 0x6C8]`: the stored height alone, whatever the placeable's z; the argument (`RET 0x4`) is not
/// read, so the answer is one number per placeable.
#[test]
fn ccplaceable_get_height_0x00750f80_the_place_does_not_change_it() {
    let (w, low) = placeable_of(7, 0.0);
    let (v, high) = placeable_of(7, 40.0);
    assert_eq!(
        get_height(&w, Some(&Heights), low, true),
        get_height(&v, Some(&Heights), high, true)
    );
    assert_eq!(get_height(&v, Some(&Heights), high, true), 2.5);
}

/// A host with a talk table of one string.
struct PopupTalk;

impl crate::world::game::Data for PopupTalk {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ini_value(&self, _: &str, _: &str) -> Option<String> {
        None
    }
    fn string(&self, id: i32) -> Option<String> {
        (id == 77).then(|| "Pull the lever".to_string())
    }
}

/// `GetPlaceablePopupText` (0x0065F2E0, command 356): the placeable's LocPopupText, resolved through the talk table when asked
/// (0x0065F35D), where it was always empty.
#[test]
fn get_placeable_popup_text_0x0065f2e0_resolves_the_loc_string() {
    use crate::scripting::commands::names::GET_PLACEABLE_POPUP_TEXT;
    use crate::scripting::value::Value::Object as O;
    use crate::scripting::{
        commands::Functions,
        machine::{Machine, Op, Script},
        value::Value,
    };
    use crate::test_support::world;
    use crate::world::state::object::ObjectType;
    let (mut w, area) = world();
    let hero = w.hero();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().state.insert("popup_strref", 77);
    let ops = vec![
        Op::Const(O(p)),
        Op::Action {
            command: GET_PLACEABLE_POPUP_TEXT,
            args: 1,
        },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = hero;
    let mut f = Functions::new(&mut w);
    f.data = Some(&PopupTalk);
    machine.run(&script, &mut f).unwrap();
    assert_eq!(machine.stack(), [Value::String("Pull the lever".into())]);
}

/// GetPlaceablePopupText run over `under` then the object, with `data` as the talk table: what the stack holds after.
fn get_placeable_popup_text(
    world: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    under: Value,
    o: u32,
) -> Vec<Value> {
    let ops = vec![
        Op::Const(under),
        object(o),
        Op::Action {
            command: crate::scripting::commands::names::GET_PLACEABLE_POPUP_TEXT,
            args: 1,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = Functions::new(world);
    functions.data = data;
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// `LocString::Resolve` (0x004D1D50): a string reference the talk table lacks, or no talk table at all, leaves the text
/// empty (0x004D1E41), and a placeable with no LocPopupText answers the handler's empty string (0x0065F312).
#[test]
fn get_placeable_popup_text_0x0065f2e0_a_string_not_in_the_table_answers_empty() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let bare = world.add(ObjectType::Placeable, "q", "q", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert("popup_strref", 5);
    let empty = vec![Value::Int(9), Value::String("".into())];
    assert_eq!(
        get_placeable_popup_text(&mut world, Some(&PopupTalk), Value::Int(9), p),
        empty
    );
    assert_eq!(get_placeable_popup_text(&mut world, None, Value::Int(9), p), empty);
    assert_eq!(
        get_placeable_popup_text(&mut world, Some(&PopupTalk), Value::Int(9), bare),
        empty
    );
}

/// `GetPlaceableById` (0x005D5B40, the `JZ` at 0x0065F35D skips the assign): a creature carrying a popup string reference
/// the table has, an area, the module and no object all answer the empty string.
#[test]
fn get_placeable_popup_text_0x0065f2e0_anything_not_a_placeable_answers_empty() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().state.insert("popup_strref", 77);
    world.get_mut(area).unwrap().state.insert("popup_strref", 77);
    let empty = vec![Value::Int(9), Value::String("".into())];
    let module = world.module();
    for o in [c, area, module, OBJECT_INVALID] {
        assert_eq!(
            get_placeable_popup_text(&mut world, Some(&PopupTalk), Value::Int(9), o),
            empty
        );
    }
}

/// The handler only reads the placeable (0x0065F34B..0x0065F37F store nothing into it): its string reference stays, no
/// text is kept on it, and a second ask answers the same.
#[test]
fn get_placeable_popup_text_0x0065f2e0_leaves_the_placeable_as_it_was() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert("popup_strref", 77);
    let text = vec![Value::Int(9), Value::String("Pull the lever".into())];
    assert_eq!(
        get_placeable_popup_text(&mut world, Some(&PopupTalk), Value::Int(9), p),
        text
    );
    let o = world.get(p).unwrap();
    assert_eq!(o.state.get("popup_strref").copied(), Some(77));
    assert!(!o.strings.contains_key("popup_text"));
    assert_eq!(
        get_placeable_popup_text(&mut world, Some(&PopupTalk), Value::Int(9), p),
        text
    );
}

/// A plot manager holding two plots, found as `PlotManager::FindPlot` (0x0075E850) finds them: "aaaa" (resref "quest_a",
/// flag 3 rewarding 41, flag 200 rewarding 7, flag 4 rewarding nothing) and "bbbb" (resref "quest_b", flag 3 rewarding 99).
struct RewardPlots(std::collections::BTreeMap<String, Arc<crate::world::plots::PlotData>>);

impl RewardPlots {
    fn new() -> Self {
        let plot = |guid: &str, resref: &str, flags: &[(i32, i32)]| {
            let flags = flags
                .iter()
                .map(|&(id, reward)| crate::world::plots::PlotFlagData {
                    id,
                    reward,
                    ..Default::default()
                })
                .collect();
            let p = crate::world::plots::PlotData {
                guid: guid.into(),
                resref: resref.into(),
                flags,
                ..Default::default()
            };
            (guid.to_string(), Arc::new(p))
        };
        Self(
            [
                plot("aaaa", "quest_a", &[(3, 41), (200, 7), (4, 0)]),
                plot("bbbb", "quest_b", &[(3, 99)]),
            ]
            .into(),
        )
    }
}

impl crate::world::game::Data for RewardPlots {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ini_value(&self, _: &str, _: &str) -> Option<String> {
        None
    }
    fn plot(&self, plot: &str) -> Option<Arc<crate::world::plots::PlotData>> {
        crate::world::plots::find_plot(&self.0, plot).cloned()
    }
}

/// GetPlotRewardId run over the int `under`, the flag and the plot's name: what the stack holds after.
fn get_plot_reward_id(under: i32, plot: &str, flag: i32) -> Vec<Value> {
    let mut world = World::default();
    let plots = RewardPlots::new();
    let ops = vec![
        int(under),
        int(flag),
        s(plot),
        Op::Action {
            command: crate::scripting::commands::names::GET_PLOT_FLAG_REWARD_ID,
            args: 2,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut functions = Functions::new(&mut world);
    functions.data = Some(&plots);
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

/// GetPlotRewardId (0x00660100): a plot named by its GUID (FindPlot's map find, 0x0075E893) answers its flag's reward, field
/// 0x32CB (`Plots::GetFlagReward` 0x0075C660), a defined flag's as a stored one's; each plot its own.
#[test]
fn get_plot_reward_id_0x00660100_answers_the_flags_reward_by_guid() {
    assert_eq!(get_plot_reward_id(5, "aaaa", 3), [Value::Int(5), Value::Int(41)]);
    assert_eq!(get_plot_reward_id(5, "aaaa", 200), [Value::Int(5), Value::Int(7)]);
    assert_eq!(get_plot_reward_id(5, "bbbb", 3), [Value::Int(5), Value::Int(99)]);
}

/// FindPlot's walk (the compare of field 3 at 0x0075E980): a plot named by its resref, exactly, answers as by its GUID.
#[test]
fn get_plot_reward_id_0x00660100_a_resref_finds_the_plot() {
    assert_eq!(get_plot_reward_id(5, "quest_a", 3), [Value::Int(5), Value::Int(41)]);
    assert_eq!(get_plot_reward_id(5, "quest_b", 3), [Value::Int(5), Value::Int(99)]);
}

/// FindPlot null (the `JZ` at 0x0075F749): an unknown name, a resref or GUID in another case and the empty name answer 0.
#[test]
fn get_plot_reward_id_0x00660100_a_plot_not_found_answers_0() {
    for name in ["quest_c", "QUEST_A", "AAAA", ""] {
        assert_eq!(
            get_plot_reward_id(5, name, 3),
            [Value::Int(5), Value::Int(0)],
            "{name:?}"
        );
    }
}

/// `Plots::FindFlagStruct` (0x0075C250) finding none (the `JZ` at 0x0075C67C): a flag the plot lacks answers 0, though another
/// plot has it.
#[test]
fn get_plot_reward_id_0x00660100_a_flag_not_in_the_plot_answers_0() {
    assert_eq!(get_plot_reward_id(5, "aaaa", 5), [Value::Int(5), Value::Int(0)]);
    assert_eq!(get_plot_reward_id(5, "bbbb", 200), [Value::Int(5), Value::Int(0)]);
    assert_eq!(get_plot_reward_id(5, "aaaa", 4), [Value::Int(5), Value::Int(0)]);
}

/// StackPopString (0x00660149) then StackPopInteger (0x00660175): the plot is the first argument, the flag the second; one
/// int pushed (0x006601AF) over the value beneath.
#[test]
fn get_plot_reward_id_0x00660100_pops_the_plot_then_the_flag_and_pushes_one_int() {
    assert_eq!(get_plot_reward_id(-8, "bbbb", 3), [Value::Int(-8), Value::Int(99)]);
}

/// GetPlaceableState run over `under` then the object: what the stack holds after.
fn get_placeable_state(world: &mut World, under: i32, o: u32) -> Vec<Value> {
    run(
        world,
        0,
        vec![
            int(under),
            object(o),
            Op::Action {
                command: GET_PLACEABLE_STATE,
                args: 1,
            },
        ],
    )
}

/// GetPlaceableState (0x0065F590): a placeable answers the state it holds (+0x658, the MOVZX at 0x0065F5C7).
#[test]
fn get_placeable_state_0x0065f590_a_placeable_answers_its_state() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert(PLACEABLE_STATE, 3);
    assert_eq!(get_placeable_state(&mut world, 9, p), [Value::Int(9), Value::Int(3)]);
}

/// A placeable whose state was never set answers 0, its constructor's state.
#[test]
fn get_placeable_state_0x0065f590_a_state_never_set_is_0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(get_placeable_state(&mut world, 9, p), [Value::Int(9), Value::Int(0)]);
}

/// `GetPlaceableById` (0x005D5B40) null, the `JZ` at 0x0065F5C5: a creature holding a state, an area, the module and no
/// object answer -1 (`OR ESI, -1` at 0x0065F59D).
#[test]
fn get_placeable_state_0x0065f590_anything_not_a_placeable_answers_minus_1() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().state.insert(PLACEABLE_STATE, 2);
    let module = world.module();
    for o in [c, area, module, OBJECT_INVALID] {
        assert_eq!(
            get_placeable_state(&mut world, 9, o),
            [Value::Int(9), Value::Int(-1)],
            "object {o}"
        );
    }
}

/// StackPopObject (0x0065F5A0) takes the one object and StackPushInteger (0x0065F5D5) gives one int: the values beneath
/// stay, in their order.
#[test]
fn get_placeable_state_0x0065f590_pops_one_object_and_pushes_one_int() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert(PLACEABLE_STATE, 1);
    let got = run(
        &mut world,
        0,
        vec![
            int(5),
            float(2.5),
            object(p),
            Op::Action {
                command: GET_PLACEABLE_STATE,
                args: 1,
            },
        ],
    );
    assert_eq!(got, [Value::Int(5), Value::Float(2.5), Value::Int(1)]);
}

/// StackPopObject (0x0065F32A) takes the one object and StackPushString (0x0065F37F) gives one string: the value beneath
/// stays under it.
#[test]
fn get_placeable_popup_text_0x0065f2e0_pops_one_object_and_pushes_one_string() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert("popup_strref", 77);
    assert_eq!(
        get_placeable_popup_text(&mut world, Some(&PopupTalk), Value::Float(2.5), p),
        [Value::Float(2.5), Value::String("Pull the lever".into())]
    );
}

// A pooled creature taken for a created object (`CCCreature::ResetPooledCreature` 0x006AB900, from `CCArea::CreateObject` and the CREATEOBJECT handler).
mod pooled_creature {
    use crate::game::commands::Location;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::test_support::world;
    use crate::world::state::object::ObjectType;

    /// A pool of one parked creature of team 2 in the hero's area, the hero its controlled creature.
    fn pooled_world() -> (crate::world::World, u32, u32) {
        let (mut w, area) = world();
        let hero = w.hero();
        crate::game::party::selection::select(&mut crate::scripting::commands::Functions::new(&mut w), hero, false);
        let id = w.add(
            ObjectType::Creature,
            "pool_hurlock0",
            "hurlock",
            area,
            Vec3::new(65505.0, 65505.0, 0.0),
        );
        w.get_mut(id).unwrap().active = false;
        w.ensure_pool_ref(id, "hurlock.utc");
        w.add_pooled_object(area, id);
        (w, area, id)
    }

    fn here(area: u32) -> Location {
        Location {
            area,
            position: Vec3::new(3.0, 4.0, 0.0),
            facing: 90.0,
            orientation: None,
        }
    }

    /// The reset's end (0x006ABA30) is slot 0xB0, `Play(1, 1.0, -1.0, 1)`, whatever the reset did: each run asks the host for the
    /// idle row on the creature (a pooled creature's creation runs the reset twice, in `CCArea::CreateObject` and in the CREATEOBJECT handler).
    #[test]
    fn reset_pooled_creature_plays_the_idle_row_0x006aba30() {
        let (mut w, area, id) = pooled_world();
        let mut f = Functions::new(&mut w);
        assert_eq!(f.create_object(32, "hurlock.utc", here(area), "", true, 0), id);
        assert_eq!(f.world.idle_plays, [id, id]);
    }

    /// The reset puts the creature back at the end of its original team's list (RemoveObjectFromTeam, then AddObjectToTeam,
    /// 0x006AB9F6), and copies the original team to the current unconditionally (0x006AB9FB): an unchanged creature keeps its
    /// team and loses its place to those that joined after it.
    #[test]
    fn reset_pooled_creature_renews_its_place_in_its_team_0x006ab9f6() {
        let (mut w, area, id) = pooled_world();
        let other = w.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
        for (o, seq) in [(id, 1), (other, 2)] {
            let x = w.get_mut(o).unwrap();
            x.state.insert("team", 2);
            x.state.insert("team_seq", seq);
        }
        let mut f = Functions::new(&mut w);
        assert_eq!(f.create_object(32, "hurlock.utc", here(area), "", true, 0), id);
        let (team, seq) = {
            let x = f.world.get(id).unwrap();
            (x.state["team"], x.state["team_seq"])
        };
        assert_eq!(
            team, 2,
            "0x006AB9FB: the original is the current where none was recorded"
        );
        assert!(
            seq > f.world.get(other).unwrap().state["team_seq"],
            "the end of the list"
        );
    }

    /// `CCCreature::ResetPooledCreature` (0x006AB900, 0x006AB911): a creature with no pool reference (+0xB60 null) is left
    /// as it is: its team, its health and no idle play.
    #[test]
    fn reset_pooled_creature_0x006ab911_leaves_a_creature_with_no_pool_reference() {
        let (mut w, area, _) = pooled_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        {
            let x = w.get_mut(c).unwrap();
            x.state.insert("team", 7);
            x.state.insert("team_original", 2);
        }
        let mut f = Functions::new(&mut w);
        f.reset_pooled_creature(c);
        assert_eq!(f.world.get(c).unwrap().state["team"], 7);
        assert!(!f.world.idle_plays.contains(&c));
    }

    /// `CCCreature::ResetPooledCreature` (0x006AB900, 0x006AB91E): a pooled creature still available (not taken) is left as
    /// it is: its team, its health and no idle play.
    #[test]
    fn reset_pooled_creature_0x006ab91e_leaves_an_available_creature() {
        use crate::world::properties::{BASE, CURRENT};
        let (mut w, _, id) = pooled_world();
        {
            let x = w.get_mut(id).unwrap();
            x.state.insert("team", 7);
            x.state.insert("team_original", 2);
            x.properties.insert((crate::game::combat::HEALTH, BASE), 50.0);
            x.properties.insert((crate::game::combat::HEALTH, CURRENT), 5.0);
        }
        let mut f = Functions::new(&mut w);
        f.reset_pooled_creature(id);
        assert_eq!(f.world.get(id).unwrap().state["team"], 7);
        assert_eq!(f.property(id, crate::game::combat::HEALTH, CURRENT), Some(5.0));
        assert!(!f.world.idle_plays.contains(&id));
    }

    /// `CCCreature::ResetPooledCreature` (0x006AB900, 0x006AB962 to 0x006AB98A): a taken creature's health (property 7) is
    /// set to its total (`SetCurrent(7, total, 1)`).
    #[test]
    fn reset_pooled_creature_0x006ab98a_sets_the_health_to_its_total() {
        use crate::world::properties::{BASE, CURRENT};
        let (mut w, _, id) = pooled_world();
        {
            let x = w.get_mut(id).unwrap();
            x.properties.insert((crate::game::combat::HEALTH, BASE), 50.0);
            x.properties.insert((crate::game::combat::HEALTH, CURRENT), 5.0);
        }
        w.set_pool_available(id, false);
        let mut f = Functions::new(&mut w);
        f.reset_pooled_creature(id);
        assert_eq!(f.property(id, crate::game::combat::HEALTH, CURRENT), Some(50.0));
    }

    /// `CCCreature::ResetPooledCreature` (0x006AB900, 0x006AB9AD to 0x006AB9D5): a taken creature's property 8 is set to
    /// its total, as its health is.
    #[test]
    fn reset_pooled_creature_0x006ab9d5_sets_property_8_to_its_total() {
        use crate::world::properties::{BASE, CURRENT};
        let (mut w, _, id) = pooled_world();
        {
            let x = w.get_mut(id).unwrap();
            x.properties.insert((8, BASE), 12.0);
            x.properties.insert((8, CURRENT), 3.0);
        }
        w.set_pool_available(id, false);
        let mut f = Functions::new(&mut w);
        f.reset_pooled_creature(id);
        assert_eq!(f.property(id, 8, CURRENT), Some(12.0));
    }

    /// `CCCreature::ResetPooledCreature` (0x006AB900, `FLDZ` at 0x006AB9C1): a property the creature lacks has the total 0,
    /// and `SetCurrent(8, 0, 1)` then finds nothing to set (0x0066C983): nothing is stored for it, the health is still
    /// set to its total, and the team and the idle play go on.
    #[test]
    fn reset_pooled_creature_0x006ab9c1_stores_nothing_for_a_property_it_lacks() {
        use crate::world::properties::{BASE, CURRENT, Kind, Row};
        let (mut w, _, id) = pooled_world();
        // The table read, with a health row and none for property 8.
        let health = Row {
            kind: Kind::Depletable,
            min: 0.0,
            max: 1000.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        w.property_rows = Some(std::sync::Arc::new(
            [(crate::game::combat::HEALTH, health)].into_iter().collect(),
        ));
        {
            let x = w.get_mut(id).unwrap();
            x.properties.insert((crate::game::combat::HEALTH, BASE), 50.0);
            x.properties.insert((crate::game::combat::HEALTH, CURRENT), 5.0);
            x.state.insert("team", 7);
            x.state.insert("team_original", 2);
        }
        w.set_pool_available(id, false);
        let mut f = Functions::new(&mut w);
        f.reset_pooled_creature(id);
        let x = f.world.get(id).unwrap();
        assert!(x.properties.keys().all(|(p, _)| *p != 8));
        assert_eq!(x.state["team"], 2);
        assert_eq!(f.world.idle_plays, [id]);
        assert_eq!(f.property(id, crate::game::combat::HEALTH, CURRENT), Some(50.0));
    }

    /// `CCCreature::ResetPooledCreature` (0x006AB900, 0x006ABA05): a taken creature in an area has its current team
    /// (+0x3C4) set back to its original (+0x3C8), and joins that team's list anew (`AddObjectToTeam` at 0x006ABA0B).
    #[test]
    fn reset_pooled_creature_0x006aba05_puts_the_original_team_back_in_an_area() {
        let (mut w, _, id) = pooled_world();
        {
            let x = w.get_mut(id).unwrap();
            x.state.insert("team", 7);
            x.state.insert("team_original", 2);
            x.state.insert("team_seq", 4);
        }
        w.set_pool_available(id, false);
        let mut f = Functions::new(&mut w);
        f.reset_pooled_creature(id);
        let x = f.world.get(id).unwrap();
        assert_eq!(x.state["team"], 2);
        assert!(x.state["team_seq"] > 4, "joined again, at the end");
    }

    /// `CCCreature::ResetPooledCreature` (0x006AB900, 0x006AB9EA): slot 0xA0 (`GetArea` 0x00695CD0) answers null where the
    /// area id names an object that is not an area (its slot 8 is `Stub::ReturnZero` 0x004137B0), so the team and the
    /// place in its list are kept, and the idle play is still run.
    #[test]
    fn reset_pooled_creature_0x006ab9ea_keeps_the_team_where_the_area_id_names_no_area() {
        let (mut w, _, id) = pooled_world();
        let hero = w.hero();
        {
            let x = w.get_mut(id).unwrap();
            x.area = hero;
            x.state.insert("team", 7);
            x.state.insert("team_original", 2);
            x.state.insert("team_seq", 4);
        }
        w.set_pool_available(id, false);
        let mut f = Functions::new(&mut w);
        f.reset_pooled_creature(id);
        let x = f.world.get(id).unwrap();
        assert_eq!((x.state["team"], x.state["team_seq"]), (7, 4));
        assert_eq!(f.world.idle_plays, [id]);
    }

    /// `CCCreature::ResetPooledCreature` (0x006AB900, 0x006ABA30): one run on a taken creature calls slot 0xB0,
    /// `Play(1, 1.0, -1.0, 1)`, once.
    #[test]
    fn reset_pooled_creature_0x006aba30_plays_the_idle_row_once() {
        let (mut w, _, id) = pooled_world();
        w.set_pool_available(id, false);
        let mut f = Functions::new(&mut w);
        f.reset_pooled_creature(id);
        assert_eq!(f.world.idle_plays, [id]);
    }

    /// `CCCreature::ResetPooledCreature` (0x006AB900, 0x006AB9EA): a taken creature in no area keeps its current team (the
    /// copy of the original is inside the area's branch), and the idle play is still run (0x006ABA30).
    #[test]
    fn reset_pooled_creature_0x006ab9ea_keeps_the_team_of_a_creature_in_no_area() {
        let (mut w, _, id) = pooled_world();
        {
            let x = w.get_mut(id).unwrap();
            x.area = crate::scripting::value::OBJECT_INVALID;
            x.state.insert("team", 7);
            x.state.insert("team_original", 2);
            x.state.insert("team_seq", 4);
        }
        w.set_pool_available(id, false);
        let mut f = Functions::new(&mut w);
        f.reset_pooled_creature(id);
        let x = f.world.get(id).unwrap();
        assert_eq!((x.state["team"], x.state["team_seq"]), (7, 4));
        assert!(f.world.idle_plays.contains(&id));
    }
}

/// `CCArea::CreatePoolCreatures` (0x00687570) walks the area's `StringMap` (`stdext::hash_map`, MSVC 8: its constructor 0x00849EA0 starts
/// with one bucket, so a map of fewer than four keys is one bucket kept in key order, 0x004C6E40), not the order the pools were opened
/// in: the creatures of the pools made first get the lower ids.
#[test]
fn create_pool_creatures_walks_the_pools_in_the_string_maps_order() {
    use crate::test_support::world;
    let (mut w, area) = world();
    w.interface.game_mode = crate::gui::GameMode::Loading;
    for name in ["charlie", "alpha", "bravo"] {
        assert!(w.create_pool(area, name, 1));
    }
    Functions::new(&mut w).create_pool_creatures(area);
    let id = |name: &str| w.pool(area, name).unwrap()[0];
    assert!(
        id("alpha") < id("bravo") && id("bravo") < id("charlie"),
        "alpha, bravo, charlie"
    );
}

/// The same map past its first growth (`FUN_004C6A50` 0x004C6A5B: `maxidx <= size / 4`, so the fifth key grows it): `maxidx` 2 with the
/// mask still 1, a key in the bucket of its CRC-32 (over the UTF-16 bytes) low bit, each bucket in key order, the bucket 0 first. The
/// CRC-32 low bits of these names (zlib's, over UTF-16LE) are alpha 1, bravo 1, charlie 0, delta 1, echo 0.
#[test]
fn create_pool_creatures_walks_a_grown_string_map_by_bucket_then_key() {
    use crate::test_support::world;
    let (mut w, area) = world();
    w.interface.game_mode = crate::gui::GameMode::Loading;
    for name in ["delta", "alpha", "echo", "bravo", "charlie"] {
        assert!(w.create_pool(area, name, 1));
    }
    Functions::new(&mut w).create_pool_creatures(area);
    let mut by_id: Vec<(u32, &str)> = ["alpha", "bravo", "charlie", "delta", "echo"]
        .into_iter()
        .map(|n| (w.pool(area, n).unwrap()[0], n))
        .collect();
    by_id.sort();
    let order: Vec<&str> = by_id.into_iter().map(|(_, n)| n).collect();
    assert_eq!(order, ["charlie", "echo", "alpha", "bravo", "delta"]);
}

/// `CCCreature::GetHeight` (0x006A1A30) with an appearance object (+0x7B0, 0x006A1A61) and the argument 0 (0x006A1A65):
/// the appearance's height ([+0x7B0]+0x64, 0x006A1A6B), the head node not looked at.
#[test]
fn creature_get_height_0x006a1a30_zero_answers_the_appearance() {
    assert_eq!(creature_get_height(Some(1.55), false, Some(1.6)), 1.55);
    assert_eq!(creature_get_height(Some(3.03), false, None), 3.03);
}

/// `CCCreature::GetHeight` (0x006A1A30): the argument 1 (0x006A1A69), or no appearance object (+0x7B0 null, 0x006A1A63),
/// answers the `head` node's z over the model's (0x006A1B3C), whatever the appearance's height.
#[test]
fn creature_get_height_0x006a1a30_one_or_no_appearance_answers_the_head() {
    assert_eq!(creature_get_height(Some(1.55), true, Some(1.6)), 1.6);
    assert_eq!(creature_get_height(None, false, Some(2.9)), 2.9);
    assert_eq!(creature_get_height(None, true, Some(2.9)), 2.9);
}

/// `CCCreature::GetHeight` (0x006A1A30): on the head path with no model, animation base or `head` node (0x006A1A8F,
/// 0x006A1A9D, 0x006A1AAE, 0x006A1AF6), 1.75 (0x00B0F44C), even with an appearance asked past.
#[test]
fn creature_get_height_0x006a1a30_no_head_is_one_seventy_five() {
    assert_eq!(crate::game::combat::attack::line_of_sight::DEFAULT_HEAD, 1.75);
    assert_eq!(
        creature_get_height(Some(1.55), true, None),
        crate::game::combat::attack::line_of_sight::DEFAULT_HEAD
    );
    assert_eq!(
        creature_get_height(None, false, None),
        crate::game::combat::attack::line_of_sight::DEFAULT_HEAD
    );
}

/// `CCObject::MeleeRingSpot` (0x0069A0E0): an object that is no creature nor placeable answers its own position, x, y and z
/// (+0x120..+0x128, the `MOVAPS` at 0x0069A0E9), always found (0x0069A0F3 `MOV AL, 0x1`).
#[test]
fn melee_ring_spot_0x0069a0e0_answers_the_objects_own_position() {
    let mut w = World::default();
    let at = Vec3::new(3.0, -4.0, 1.5);
    for kind in [
        ObjectType::Item,
        ObjectType::Waypoint,
        ObjectType::Trigger,
        ObjectType::Store,
        ObjectType::Sound,
        ObjectType::AreaOfEffect,
    ] {
        let o = w.add(kind, "o", "o", 0, at);
        assert_eq!(melee_ring_spot(w.get(o).unwrap()), Some(at), "{kind:?}");
    }
}

/// `CCObject::MeleeRingSpot` (0x0069A0E0) reads only the object (ECX and the out pointer): the spot is where the object is
/// now, whoever asks.
#[test]
fn melee_ring_spot_0x0069a0e0_follows_the_object_where_it_is() {
    let mut w = World::default();
    let o = w.add(ObjectType::Item, "o", "o", 0, Vec3::new(1.0, 1.0, 0.0));
    let moved = Vec3::new(-2.0, 5.0, 0.75);
    w.get_mut(o).unwrap().position = moved;
    assert_eq!(melee_ring_spot(w.get(o).unwrap()), Some(moved));
}

/// A creature (`CCCreature::MeleeRingSpot` 0x006A8EE0) and a placeable (`CCPlaceable::MeleeRingSpot` 0x0074F240) answer
/// with their own slot 0x98, not the base's position.
#[test]
fn melee_ring_spot_0x0069a0e0_is_not_a_creatures_nor_a_placeables() {
    let mut w = World::default();
    for kind in [ObjectType::Creature, ObjectType::Placeable] {
        let o = w.add(kind, "o", "o", 0, Vec3::new(2.0, 2.0, 0.0));
        assert_eq!(melee_ring_spot(w.get(o).unwrap()), None, "{kind:?}");
    }
}

/// SetTrapDetected(oPlaceable, nValue) as a script calls it: the value pushed first, the object last, so the command pops
/// the object, then the value.
fn set_trap_detected(world: &mut World, me: u32, o: u32, value: i32) -> Vec<Value> {
    run(
        world,
        me,
        vec![
            int(value),
            object(o),
            Op::Action {
                command: SET_TRAP_DETECTED,
                args: 2,
            },
            // What follows still runs: the command returns 0 (0x0065A79E).
            int(7),
        ],
    )
}

/// SETTRAPDETECTED (0x0065A740) pops the object first (0x0065A756), then the integer (0x0065A774): the named placeable
/// takes the named value, and no other placeable is touched.
#[test]
fn set_trap_detected_0x0065a740_pops_the_object_then_the_value() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let trap = world.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
    let other = world.add(ObjectType::Placeable, "u", "u", area, Vec3::ZERO);
    set_trap_detected(&mut world, me, trap, 1);
    assert_eq!(world.get(trap).unwrap().state.get("trap_detected"), Some(&1));
    assert!(!world.get(other).unwrap().state.contains_key("trap_detected"));
}

/// SETTRAPDETECTED (0x0065A740) hands the integer whole to `ForScript_SetTrapDetected` (0x0074FBD0 stores EDI at +0x5EC):
/// 3 stays 3.
#[test]
fn set_trap_detected_0x0065a740_keeps_the_whole_int() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let trap = world.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
    set_trap_detected(&mut world, me, trap, 3);
    assert_eq!(world.get(trap).unwrap().state.get("trap_detected"), Some(&3));
}

/// SETTRAPDETECTED (0x0065A740) with 0 clears a detected trap's flag (0x0074FBE7 stores the 0).
#[test]
fn set_trap_detected_0x0065a740_with_0_clears_the_flag() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let trap = world.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
    set_trap_detected(&mut world, me, trap, 1);
    set_trap_detected(&mut world, me, trap, 0);
    assert_eq!(
        world
            .get(trap)
            .unwrap()
            .state
            .get("trap_detected")
            .copied()
            .unwrap_or(0),
        0
    );
}

/// SETTRAPDETECTED (0x0065A740): `GetPlaceableById` (0x005D5B40) answers null for a creature, a trigger or an id with no
/// object (JZ 0x0065A78F), so nothing is set; the command still returns 0 (0x0065A79E), pushes nothing, and the script
/// runs on.
#[test]
fn set_trap_detected_0x0065a740_leaves_anything_but_a_placeable_and_succeeds() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let trigger = world.add(ObjectType::Trigger, "g", "g", area, Vec3::ZERO);
    for o in [creature, trigger] {
        assert_eq!(set_trap_detected(&mut world, me, o, 1), [Value::Int(7)]);
        assert!(!world.get(o).unwrap().state.contains_key("trap_detected"));
    }
    let gone = trigger + 1000;
    assert!(world.get(gone).is_none());
    assert_eq!(set_trap_detected(&mut world, me, gone, 1), [Value::Int(7)]);
    // A placeable's call leaves the stack as clean.
    let trap = world.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
    assert_eq!(set_trap_detected(&mut world, me, trap, 1), [Value::Int(7)]);
}

/// SETTRAPDETECTED (0x0065A740) passes force 0 (PUSH 0 at 0x0065A794), so `ForScript_SetTrapDetected` (0x0074FBD0) acts on
/// a change alone (0x0074FBDF): the value the grid already applied counts nothing again, another value other than 0 is
/// counted anew, and 0 lifts it.
#[test]
fn set_trap_detected_0x0065a740_acts_on_a_change_alone() {
    use crate::world::doors::{TrapStep, trap_step};
    let mut world = World::default();
    let area = area_with(&mut world);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    let trap = world.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
    let flag = |w: &World| w.get(trap).unwrap().state.get("trap_detected").copied().unwrap_or(0);
    set_trap_detected(&mut world, me, trap, 1);
    assert_eq!(trap_step(flag(&world), 0, 5), TrapStep::Count);
    // The grid has applied 1: the same value again does nothing.
    set_trap_detected(&mut world, me, trap, 1);
    assert_eq!(trap_step(flag(&world), 1, 5), TrapStep::Nothing);
    set_trap_detected(&mut world, me, trap, 3);
    assert_eq!(trap_step(flag(&world), 1, 5), TrapStep::Count);
    set_trap_detected(&mut world, me, trap, 0);
    assert_eq!(trap_step(flag(&world), 3, 5), TrapStep::Lift);
}

/// A state controller for SetPlaceableActionResult (0x0065EEC0): appearance 1's state 0 offers action 1 (Success0 2,
/// Success0a 4) and action 5 (Success1 6, Success1a 7); state 1 offers action 1 with both results -1 and action 1 again as
/// Action1 (Success1 3). Appearance 2 has no controller.
struct ActionResults;

impl crate::world::game::Data for ActionResults {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        (appearance == 1).then_some(())?;
        Some(match state {
            0 => [1, 2, 4, 5, 6, 7, 0],
            1 => [1, -1, -1, 1, 3, 3, 0],
            _ => [9, 0, 0, 0, 0, 0, 0],
        })
    }
}

/// An object of `kind` and `appearance` in state `state`, its action under way 1.
fn action_result_placeable(world: &mut World, kind: ObjectType, appearance: i32, state: i32) -> u32 {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(kind, "p", "p", area, Vec3::ZERO);
    let o = world.get_mut(p).unwrap();
    o.appearance = appearance;
    o.state.insert(PLACEABLE_STATE, state);
    o.state.insert(PLACEABLE_ACTION, 1);
    p
}

/// SetPlaceableActionResult(oPlaceable, nAction, bSuccess, bVariation) run with [`ActionResults`]: what it left on the stack.
fn set_placeable_action_result(world: &mut World, o: u32, action: i32, success: i32, variation: i32) -> Vec<Value> {
    let script = Arc::new(Script::assemble(
        "test",
        vec![
            int(variation),
            int(success),
            int(action),
            object(o),
            Op::Action {
                command: SET_PLACEABLE_ACTION_RESULT,
                args: 4,
            },
            Op::Retn,
        ],
    ));
    let mut machine = Machine::default();
    let mut f = Functions::new(world);
    f.data = Some(&ActionResults);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

fn placeable_state_of(world: &World, o: u32) -> i32 {
    world.get(o).unwrap().state[PLACEABLE_STATE]
}

fn action_under_way(world: &World, o: u32) -> i32 {
    world.get(o).unwrap().state.get(PLACEABLE_ACTION).copied().unwrap_or(0)
}

/// SetPlaceableActionResult (0x0065EEC0) pops the object, the action, bSuccess, then bVariation, and pushes nothing
/// (0x0065EECD..0x0065EF14, the return at 0x0065EF4E): action 1, success, no variation gives Success0 (2).
#[test]
fn set_placeable_action_result_0x0065eec0_pops_object_action_success_variation_and_pushes_nothing() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    assert_eq!(set_placeable_action_result(&mut world, p, 1, 1, 0), []);
    assert_eq!(placeable_state_of(&world, p), 2);
}

/// GetPlaceableById (0x005D5B40, the `JZ` at 0x0065EF2E): an object that is no placeable keeps its action under way and
/// its state; an area and no object are left alone too.
#[test]
fn set_placeable_action_result_0x0065eec0_leaves_anything_not_a_placeable_alone() {
    let mut world = World::default();
    let c = action_result_placeable(&mut world, ObjectType::Creature, 1, 0);
    assert_eq!(set_placeable_action_result(&mut world, c, 1, 1, 0), []);
    assert_eq!(placeable_state_of(&world, c), 0);
    assert_eq!(action_under_way(&world, c), 1);
    let area = world.get(c).unwrap().area;
    assert_eq!(set_placeable_action_result(&mut world, area, 1, 1, 0), []);
    assert!(!world.get(area).unwrap().state.contains_key(PLACEABLE_STATE));
    assert_eq!(set_placeable_action_result(&mut world, OBJECT_INVALID, 1, 1, 0), []);
}

/// 0x0074FC4F: a placeable's action under way (+0x68C) is cleared whatever the result, a failed one too.
#[test]
fn set_placeable_action_result_0x0074fc10_clears_the_action_under_way_either_way() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    set_placeable_action_result(&mut world, p, 1, 0, 0);
    assert_eq!(action_under_way(&world, p), 0);
    world.get_mut(p).unwrap().state.insert(PLACEABLE_ACTION, 1);
    set_placeable_action_result(&mut world, p, 8, 1, 0);
    assert_eq!(action_under_way(&world, p), 0);
}

/// 0x0074FC20: bSuccess FALSE changes no state, with or without the variation.
#[test]
fn set_placeable_action_result_0x0074fc10_a_failure_changes_no_state() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    set_placeable_action_result(&mut world, p, 1, 0, 0);
    assert_eq!(placeable_state_of(&world, p), 0);
    set_placeable_action_result(&mut world, p, 1, 0, 1);
    assert_eq!(placeable_state_of(&world, p), 0);
}

/// GetActionResult (0x00A3BB10): Action0 matched gives Success0, or Success0a with any non-zero variation; the new state
/// is set as SetPlaceableState sets it (the state left kept, 0x0074F9D0).
#[test]
fn set_placeable_action_result_0x00a3bb10_action0_gives_success0_or_success0a() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    set_placeable_action_result(&mut world, p, 1, 1, 0);
    assert_eq!(placeable_state_of(&world, p), 2);
    assert_eq!(world.get(p).unwrap().state[PLACEABLE_STATE_BEFORE], 0);
    let q = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    set_placeable_action_result(&mut world, q, 1, 7, 2);
    assert_eq!(placeable_state_of(&world, q), 4);
}

/// GetActionResult (0x00A3BB10): Action1 matched gives Success1, or Success1a with the variation; Action0 is tested
/// first, so an action that is both takes Action0's result.
#[test]
fn set_placeable_action_result_0x00a3bb10_action1_after_action0() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    set_placeable_action_result(&mut world, p, 5, 1, 0);
    assert_eq!(placeable_state_of(&world, p), 6);
    let q = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    set_placeable_action_result(&mut world, q, 5, 1, 1);
    assert_eq!(placeable_state_of(&world, q), 7);
    // State 1 offers action 1 as Action0 (results -1) and as Action1 (results 3): Action0's -1 is taken, nothing changes.
    let r = action_result_placeable(&mut world, ObjectType::Placeable, 1, 1);
    set_placeable_action_result(&mut world, r, 1, 1, 0);
    assert_eq!(placeable_state_of(&world, r), 1);
}

/// GetActionResult (0x00A3BB10): an action of 0 (0x00A3BB29), or one the state offers in neither slot (0x00A3BB52),
/// answers 0xFFFF: no change.
#[test]
fn set_placeable_action_result_0x00a3bb10_action_0_or_unoffered_changes_nothing() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    set_placeable_action_result(&mut world, p, 0, 1, 0);
    assert_eq!(placeable_state_of(&world, p), 0);
    set_placeable_action_result(&mut world, p, 3, 1, 1);
    assert_eq!(placeable_state_of(&world, p), 0);
}

/// 0x0074FC40: a matched result of -1 (0xFFFF) leaves the state, with or without the variation.
#[test]
fn set_placeable_action_result_0x0074fc10_a_result_of_minus_one_changes_nothing() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 1);
    set_placeable_action_result(&mut world, p, 1, 1, 0);
    assert_eq!(placeable_state_of(&world, p), 1);
    set_placeable_action_result(&mut world, p, 1, 1, 1);
    assert_eq!(placeable_state_of(&world, p), 1);
    assert!(!world.get(p).unwrap().state.contains_key(PLACEABLE_STATE_BEFORE));
}

/// 0x0074FC2F: GetActionResult is asked of the placeable's current state (+0x658): action 5, which state 0 offers (Success1
/// 6), is offered by neither of state 1's slots, so a placeable in state 1 stays there; in state 0 it moves.
#[test]
fn set_placeable_action_result_0x0074fc10_reads_the_current_states_row() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 1);
    set_placeable_action_result(&mut world, p, 5, 1, 0);
    assert_eq!(placeable_state_of(&world, p), 1);
    let q = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    set_placeable_action_result(&mut world, q, 5, 1, 0);
    assert_eq!(placeable_state_of(&world, q), 6);
}

/// 0x0074FC1E: a placeable with no state controller (+0x654 null) has its action cleared and its state kept.
#[test]
fn set_placeable_action_result_0x0074fc10_no_controller_only_clears_the_action() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 2, 0);
    set_placeable_action_result(&mut world, p, 1, 1, 0);
    assert_eq!(placeable_state_of(&world, p), 0);
    assert_eq!(action_under_way(&world, p), 0);
}

/// GetPlaceableAction(oPlaceable) run: what it left on the stack.
fn get_placeable_action(world: &mut World, o: u32) -> Vec<Value> {
    run(
        world,
        0,
        vec![
            object(o),
            Op::Action {
                command: GET_PLACEABLE_ACTION,
                args: 1,
            },
        ],
    )
}

/// GetPlaceableAction (0x0065EF60) pops one object and pushes one int (0x0065EF6F, 0x0065EFA4), the placeable's word at
/// +0x68C (0x0065EF96).
#[test]
fn get_placeable_action_0x0065ef60_pops_an_object_and_pushes_the_action() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    world.get_mut(p).unwrap().state.insert(PLACEABLE_ACTION, 5);
    assert_eq!(get_placeable_action(&mut world, p), [Value::Int(5)]);
}

/// The action `use_object` stores as it sends the placeable's USE (+0x68C) is what GetPlaceableAction answers.
#[test]
fn get_placeable_action_0x0065ef60_answers_the_action_use_object_stored() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    world.get_mut(door).unwrap().appearance = 1;
    let user = world.add(ObjectType::Creature, "u", "u", area, Vec3::new(1.0, 0.0, 0.0));
    crate::game::carry_out::use_object(&mut world, Some(&Door), door, user, 1);
    assert_eq!(get_placeable_action(&mut world, door), [Value::Int(1)]);
}

/// A placeable with no action set answers 0, and so does one whose action SetPlaceableActionResult cleared (0x0074FC4F).
#[test]
fn get_placeable_action_0x0065ef60_none_set_or_cleared_answers_0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let fresh = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(get_placeable_action(&mut world, fresh), [Value::Int(0)]);
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    assert_eq!(get_placeable_action(&mut world, p), [Value::Int(1)]);
    set_placeable_action_result(&mut world, p, 1, 0, 0);
    assert_eq!(get_placeable_action(&mut world, p), [Value::Int(0)]);
}

/// GetPlaceableById (0x005D5B40, the `JZ` at 0x0065EF94): anything not a placeable answers 0, a creature carrying the
/// state too, as do an area, the module and no object.
#[test]
fn get_placeable_action_0x0065ef60_anything_not_a_placeable_answers_0() {
    let mut world = World::default();
    let c = action_result_placeable(&mut world, ObjectType::Creature, 1, 0);
    world.get_mut(c).unwrap().state.insert(PLACEABLE_ACTION, 5);
    assert_eq!(get_placeable_action(&mut world, c), [Value::Int(0)]);
    let area = world.get(c).unwrap().area;
    world.get_mut(area).unwrap().state.insert(PLACEABLE_ACTION, 5);
    assert_eq!(get_placeable_action(&mut world, area), [Value::Int(0)]);
    let module = world.module();
    assert_eq!(get_placeable_action(&mut world, module), [Value::Int(0)]);
    assert_eq!(get_placeable_action(&mut world, OBJECT_INVALID), [Value::Int(0)]);
}

/// GetPlaceableAutoRemoveKey(oPlaceable) run: what it left on the stack.
fn get_placeable_auto_remove_key(world: &mut World, o: u32) -> Vec<Value> {
    run(
        world,
        0,
        vec![
            object(o),
            Op::Action {
                command: crate::scripting::commands::names::GET_PLACEABLE_AUTO_REMOVE_KEY,
                args: 1,
            },
        ],
    )
}

/// GetPlaceableAutoRemoveKey (0x0065F020) pops one object and pushes one int (0x0065F02F, 0x0065F063): the placeable's
/// dword at +0x5E8 as stored, the whole int.
#[test]
fn get_placeable_auto_remove_key_0x0065f020_pops_an_object_and_pushes_the_field() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert("auto_remove_key", 7);
    assert_eq!(get_placeable_auto_remove_key(&mut world, p), [Value::Int(7)]);
}

/// A new placeable answers the constructor's 1 (`CCPlaceable::InitFields` 0x0074EA90) when no template sets it.
#[test]
fn get_placeable_auto_remove_key_0x0065f020_a_new_placeable_answers_1() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(get_placeable_auto_remove_key(&mut world, p), [Value::Int(1)]);
}

/// A template's AutoRemoveKey of 0, read by `CCPlaceable::ReadFields` (0x00750370) into +0x5E8, is what is answered.
#[test]
fn get_placeable_auto_remove_key_0x0065f020_answers_the_templates_field() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let fields = super::placeables::read_fields(&|label| match label {
        "AutoRemoveKey" => Some(0),
        "Health" => Some(1),
        _ => None,
    });
    let o = world.get_mut(p).unwrap();
    for (key, value) in fields {
        o.state.insert(key, value);
    }
    assert_eq!(get_placeable_auto_remove_key(&mut world, p), [Value::Int(0)]);
}

/// GetPlaceableById (0x005D5B40, the `JZ` at 0x0065F054): anything not a placeable answers 0, a creature carrying the
/// state too, as do an area, the module and no object.
#[test]
fn get_placeable_auto_remove_key_0x0065f020_anything_not_a_placeable_answers_0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().state.insert("auto_remove_key", 1);
    assert_eq!(get_placeable_auto_remove_key(&mut world, c), [Value::Int(0)]);
    world.get_mut(area).unwrap().state.insert("auto_remove_key", 1);
    assert_eq!(get_placeable_auto_remove_key(&mut world, area), [Value::Int(0)]);
    let module = world.module();
    assert_eq!(get_placeable_auto_remove_key(&mut world, module), [Value::Int(0)]);
    assert_eq!(
        get_placeable_auto_remove_key(&mut world, OBJECT_INVALID),
        [Value::Int(0)]
    );
}

/// GetPlaceableKeyRequired(oPlaceable) run: what it left on the stack.
fn get_placeable_key_required(world: &mut World, o: u32) -> Vec<Value> {
    run(
        world,
        0,
        vec![
            object(o),
            Op::Action {
                command: crate::scripting::commands::names::GET_PLACEABLE_KEY_REQUIRED,
                args: 1,
            },
        ],
    )
}

/// GetPlaceableKeyRequired (0x0065F080) pops one object and pushes one int (0x0065F08F, 0x0065F0C3): the placeable's
/// dword at +0x5E4 as stored (0x0065F0B6), the whole int.
#[test]
fn get_placeable_key_required_0x0065f080_pops_an_object_and_pushes_the_field() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert("key_required", 7);
    assert_eq!(get_placeable_key_required(&mut world, p), [Value::Int(7)]);
}

/// A template's KeyRequired of 1, read by `CCPlaceable::ReadFields` (0x00750370) into +0x5E4, is what is answered.
#[test]
fn get_placeable_key_required_0x0065f080_answers_the_templates_field() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let fields = super::placeables::read_fields(&|label| match label {
        "KeyRequired" => Some(1),
        "Health" => Some(1),
        _ => None,
    });
    let o = world.get_mut(p).unwrap();
    for (key, value) in fields {
        o.state.insert(key, value);
    }
    assert_eq!(get_placeable_key_required(&mut world, p), [Value::Int(1)]);
}

/// A new placeable answers the constructor's 0 (`CCPlaceable::InitFields` 0x0074EA90) when no template sets it.
#[test]
fn get_placeable_key_required_0x0065f080_a_new_placeable_answers_0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(get_placeable_key_required(&mut world, p), [Value::Int(0)]);
}

/// GetPlaceableById (0x005D5B40, the `JZ` at 0x0065F0B4 past ESI's 0 at 0x0065F08D): anything not a placeable answers 0,
/// a creature or an area carrying the state too, as do the module and no object.
#[test]
fn get_placeable_key_required_0x0065f080_anything_not_a_placeable_answers_0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().state.insert("key_required", 1);
    assert_eq!(get_placeable_key_required(&mut world, c), [Value::Int(0)]);
    world.get_mut(area).unwrap().state.insert("key_required", 1);
    assert_eq!(get_placeable_key_required(&mut world, area), [Value::Int(0)]);
    let module = world.module();
    assert_eq!(get_placeable_key_required(&mut world, module), [Value::Int(0)]);
    assert_eq!(get_placeable_key_required(&mut world, OBJECT_INVALID), [Value::Int(0)]);
}

/// GetPlaceableKeyTag(oPlaceable) run: what it left on the stack.
fn get_placeable_key_tag(world: &mut World, o: u32) -> Vec<Value> {
    run(
        world,
        0,
        vec![
            object(o),
            Op::Action {
                command: crate::scripting::commands::names::GET_PLACEABLE_KEY_TAG,
                args: 1,
            },
        ],
    )
}

/// GetPlaceableKeyTag (0x0065F0E0) pops one object and pushes one string (0x0065F12A, 0x0065F179): the placeable's
/// KeyName, the wstring at +0x574 (0x0065F15F), copied whole.
#[test]
fn get_placeable_key_tag_0x0065f0e0_pops_an_object_and_pushes_the_key_name() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().strings.insert("key_tag", "Lab Key_01".into());
    assert_eq!(
        get_placeable_key_tag(&mut world, p),
        [Value::String("Lab Key_01".into())]
    );
}

/// A placeable with no KeyName answers the empty string the function built (0x0065F112).
#[test]
fn get_placeable_key_tag_0x0065f0e0_a_placeable_with_no_key_answers_empty() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert("popup_strref", 5);
    assert_eq!(get_placeable_key_tag(&mut world, p), [Value::String("".into())]);
}

/// GetPlaceableById (0x005D5B40, the `JZ` at 0x0065F15D skips the copy): anything not a placeable answers the empty
/// string, a creature or an area carrying a key tag too, as do the module and no object.
#[test]
fn get_placeable_key_tag_0x0065f0e0_anything_not_a_placeable_answers_empty() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let empty = [Value::String("".into())];
    world.get_mut(c).unwrap().strings.insert("key_tag", "key".into());
    assert_eq!(get_placeable_key_tag(&mut world, c), empty);
    world.get_mut(area).unwrap().strings.insert("key_tag", "key".into());
    assert_eq!(get_placeable_key_tag(&mut world, area), empty);
    let module = world.module();
    assert_eq!(get_placeable_key_tag(&mut world, module), empty);
    assert_eq!(get_placeable_key_tag(&mut world, OBJECT_INVALID), empty);
}

/// GetPlaceablePickLockLevel(oPlaceable) run: what it left on the stack.
fn get_placeable_pick_lock_level(world: &mut World, o: u32) -> Vec<Value> {
    run(
        world,
        0,
        vec![
            object(o),
            Op::Action {
                command: crate::scripting::commands::names::GET_PLACEABLE_PICK_LOCK_LEVEL,
                args: 1,
            },
        ],
    )
}

/// GetPlaceablePickLockLevel (0x0065F1C0) pops one object and pushes one int (0x0065F1CF, 0x0065F203): the placeable's
/// dword at +0x5E0 as stored (0x0065F1F6), the whole int.
#[test]
fn get_placeable_pick_lock_level_0x0065f1c0_pops_an_object_and_pushes_the_field() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert("pick_lock_level", 70_000);
    assert_eq!(get_placeable_pick_lock_level(&mut world, p), [Value::Int(70_000)]);
}

/// A template's PickLock, read by `CCPlaceable::ReadFields` (0x00750370) as a whole int into +0x5E0, is what is answered:
/// one past a byte's or a short's range too.
#[test]
fn get_placeable_pick_lock_level_0x0065f1c0_answers_the_templates_field() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let fields = super::placeables::read_fields(&|label| match label {
        "PickLock" => Some(40_000),
        "Health" => Some(1),
        _ => None,
    });
    let o = world.get_mut(p).unwrap();
    for (key, value) in fields {
        o.state.insert(key, value);
    }
    assert_eq!(get_placeable_pick_lock_level(&mut world, p), [Value::Int(40_000)]);
}

/// A new placeable answers the constructor's 10 (`CCPlaceable::InitFields` 0x0074EA90) when no template sets it.
#[test]
fn get_placeable_pick_lock_level_0x0065f1c0_a_new_placeable_answers_10() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(get_placeable_pick_lock_level(&mut world, p), [Value::Int(10)]);
}

/// GetPlaceableById (0x005D5B40, the `JZ` at 0x0065F1F4 past ESI's 0 at 0x0065F1CD): anything not a placeable answers 0,
/// a creature or an area carrying the state too, as do the module and no object.
#[test]
fn get_placeable_pick_lock_level_0x0065f1c0_anything_not_a_placeable_answers_0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().state.insert("pick_lock_level", 30);
    assert_eq!(get_placeable_pick_lock_level(&mut world, c), [Value::Int(0)]);
    world.get_mut(area).unwrap().state.insert("pick_lock_level", 30);
    assert_eq!(get_placeable_pick_lock_level(&mut world, area), [Value::Int(0)]);
    let module = world.module();
    assert_eq!(get_placeable_pick_lock_level(&mut world, module), [Value::Int(0)]);
    assert_eq!(
        get_placeable_pick_lock_level(&mut world, OBJECT_INVALID),
        [Value::Int(0)]
    );
}

/// GetPlaceableTreasureRank(oPlaceable) run: what it left on the stack.
fn get_placeable_treasure_rank(world: &mut World, o: u32) -> Vec<Value> {
    run(
        world,
        0,
        vec![
            object(o),
            Op::Action {
                command: crate::scripting::commands::names::GET_PLACEABLE_TREASURE_RANK,
                args: 1,
            },
        ],
    )
}

/// GetPlaceableTreasureRank (0x0065F220) pops one object and pushes one int (0x0065F22F, 0x0065F263): the placeable's
/// dword at +0x6BC as stored (0x0065F256), the whole int.
#[test]
fn get_placeable_treasure_rank_0x0065f220_pops_an_object_and_pushes_the_field() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert("rank", 70_000);
    assert_eq!(get_placeable_treasure_rank(&mut world, p), [Value::Int(70_000)]);
}

/// A template's Rank, read by `CCPlaceable::ReadFields` (0x00750370) as a whole int into +0x6BC (0x0075099B), is what is
/// answered.
#[test]
fn get_placeable_treasure_rank_0x0065f220_answers_the_templates_field() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let fields = super::placeables::read_fields(&|label| match label {
        "Rank" => Some(40_000),
        "Health" => Some(1),
        _ => None,
    });
    let o = world.get_mut(p).unwrap();
    for (key, value) in fields {
        o.state.insert(key, value);
    }
    assert_eq!(get_placeable_treasure_rank(&mut world, p), [Value::Int(40_000)]);
}

/// A new placeable answers 0: `CCPlaceable::InitFields` (0x0074EA90) leaves +0x6BC at 0.
#[test]
fn get_placeable_treasure_rank_0x0065f220_a_new_placeable_answers_0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(get_placeable_treasure_rank(&mut world, p), [Value::Int(0)]);
}

/// GetPlaceableById (0x005D5B40, the `JZ` at 0x0065F254 past ESI's 0 at 0x0065F22D): anything not a placeable answers 0,
/// a creature or an area carrying the state too, as do the module and no object.
#[test]
fn get_placeable_treasure_rank_0x0065f220_anything_not_a_placeable_answers_0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().state.insert("rank", 3);
    assert_eq!(get_placeable_treasure_rank(&mut world, c), [Value::Int(0)]);
    world.get_mut(area).unwrap().state.insert("rank", 3);
    assert_eq!(get_placeable_treasure_rank(&mut world, area), [Value::Int(0)]);
    let module = world.module();
    assert_eq!(get_placeable_treasure_rank(&mut world, module), [Value::Int(0)]);
    assert_eq!(get_placeable_treasure_rank(&mut world, OBJECT_INVALID), [Value::Int(0)]);
}

/// GetPlaceableTreasureCategory(oPlaceable) run: what it left on the stack.
fn get_placeable_treasure_category(world: &mut World, o: u32) -> Vec<Value> {
    run(
        world,
        0,
        vec![
            object(o),
            Op::Action {
                command: crate::scripting::commands::names::GET_PLACEABLE_TREASURE_CATEGORY,
                args: 1,
            },
        ],
    )
}

/// GetPlaceableTreasureCategory (0x0065F280) pops one object and pushes one int (0x0065F28F, 0x0065F2C3): the
/// placeable's dword at +0x6C0 as stored (0x0065F2B6), the whole int.
#[test]
fn get_placeable_treasure_category_0x0065f280_pops_an_object_and_pushes_the_field() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    world.get_mut(p).unwrap().state.insert("treasure_category", 70_000);
    assert_eq!(get_placeable_treasure_category(&mut world, p), [Value::Int(70_000)]);
}

/// A template's TreasureCategory, read by `CCPlaceable::ReadFields` (0x00750370) as a whole int into +0x6C0, is what is
/// answered, and the Rank beside it is not.
#[test]
fn get_placeable_treasure_category_0x0065f280_answers_the_templates_field() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let fields = super::placeables::read_fields(&|label| match label {
        "TreasureCategory" => Some(40_000),
        "Rank" => Some(3),
        "Health" => Some(1),
        _ => None,
    });
    let o = world.get_mut(p).unwrap();
    for (key, value) in fields {
        o.state.insert(key, value);
    }
    assert_eq!(get_placeable_treasure_category(&mut world, p), [Value::Int(40_000)]);
}

/// A new placeable answers 0: `CCPlaceable::InitFields` (0x0074EA90) leaves +0x6C0 at 0.
#[test]
fn get_placeable_treasure_category_0x0065f280_a_new_placeable_answers_0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    assert_eq!(get_placeable_treasure_category(&mut world, p), [Value::Int(0)]);
}

/// GetPlaceableById (0x005D5B40, the `JZ` at 0x0065F2B4 past ESI's 0 at 0x0065F28D): anything not a placeable answers 0,
/// a creature or an area carrying the state too, as do the module and no object.
#[test]
fn get_placeable_treasure_category_0x0065f280_anything_not_a_placeable_answers_0() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.get_mut(c).unwrap().state.insert("treasure_category", 3);
    assert_eq!(get_placeable_treasure_category(&mut world, c), [Value::Int(0)]);
    world.get_mut(area).unwrap().state.insert("treasure_category", 3);
    assert_eq!(get_placeable_treasure_category(&mut world, area), [Value::Int(0)]);
    let module = world.module();
    assert_eq!(get_placeable_treasure_category(&mut world, module), [Value::Int(0)]);
    assert_eq!(
        get_placeable_treasure_category(&mut world, OBJECT_INVALID),
        [Value::Int(0)]
    );
}
