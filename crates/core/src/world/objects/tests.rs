//! Tests of objects: their script functions, place and shapes, creating them, placeables and plot actions.

use super::plot_actions::PlotActions;
use super::script_commands::{OBJECTS, get_plot_summary};
use super::shapes::STEALTH_RADIUS;
use super::*;
use crate::game::commands::Location;
use crate::game::effects::EFFECT;
use crate::gui::GameMode;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::NO_PERM_DEATH_CLEAR;
use crate::scripting::commands::names::{
    APPLY_EFFECT_VISUAL_EFFECT, BEGIN_CONVERSATION, CHECK_LINE_OF_SIGHT_OBJECT, CHECK_LINE_OF_SIGHT_VECTOR,
    CREATE_OBJECT, GET_PC_SPEAKER, GET_PLACEABLE_ACTION, GET_PLACEABLE_BASE_TYPE, GET_PLACEABLE_STATE,
    GET_PLOT_ACTION_STATE, GET_TEAM, GET_TRAP_DETECTION_DIFFICULTY, GET_VISUAL_EFFECT_LOCATION, IS_LOCATION_SAFE,
    IS_OBJECT_HOSTILE, LOCATION as LOCATION_COMMAND, SET_PLACEABLE_ACTION_RESULT, SET_PLACEABLE_STATE,
    SET_PLOT_ACTION_STATE, SET_POSITION, SET_TRAP_DETECTED,
};
use crate::scripting::machine::Machine;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::area::creature_tree::rebuild_creature_trees;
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
    let mut functions = crate::scripting::delivery::functions(world);
    machine.run(&script, &mut functions).unwrap();
    machine.stack().to_vec()
}

fn area_with(world: &mut World) -> u32 {
    let area = world.add(ObjectType::Area, "area", "area", world.module(), Vec3::ZERO);
    controlled_in(world, area);
    area
}

/// The party's controlled creature in an area, as CreateObject needs one for its area (0x00669550 makes nothing without).
fn controlled_in(world: &mut World, area: u32) -> u32 {
    let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
    crate::game::party::selection::select(&mut crate::scripting::delivery::functions(world), hero, false);
    hero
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
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&rays);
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
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&Crate);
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
    w.game_mode_controller.set_mode_for_test(GameMode::Loading);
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
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&Made);
        f.create_object(32, "hurlock", at(x), "", true, NO_PERM_DEATH_CLEAR)
    };
    let inside = make(&mut w, 5.0);
    assert_eq!(w.get(inside).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    let clear = make(&mut w, 15.0);
    assert_eq!(w.get(clear).unwrap().position, Vec3::new(15.0, 0.0, 7.0));
    let void = make(&mut w, 45.0);
    assert_eq!(w.get(void).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    w.game_mode_controller.set_mode_for_test(GameMode::Loading);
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

/// `CCObject::SetEventScript` (0x00651A90) as CreateObject's handler (0x00669550) calls it with the script asked: the
/// object's event script (+0x26C) becomes that name, replacing the one it held (a pooled creature's), and is what its
/// events run and its save writes (+0x288 set). A new object made without a template takes it the same.
#[test]
fn create_object_0x00651a90_sets_the_script_asked_over_the_one_held() {
    let mut w = World::default();
    let (area, first, _) = pooled(&mut w);
    w.get_mut(first).unwrap().script = "old_script".into();
    let mut f = crate::scripting::delivery::functions(&mut w);
    let taken = f.create_object(
        CREATURE_TYPE,
        "hurlock",
        here(area),
        "new_script",
        true,
        NO_PERM_DEATH_CLEAR,
    );
    assert_eq!(taken, first);
    assert_eq!(f.game.world.get(first).unwrap().script, "new_script");
    let made = f.create_object(
        CREATURE_TYPE,
        "wolf",
        here(area),
        "wolf_script",
        true,
        NO_PERM_DEATH_CLEAR,
    );
    assert_ne!(made, OBJECT_INVALID);
    assert_eq!(f.game.world.get(made).unwrap().script, "wolf_script");
}

/// Fixture: `OBJECT_TYPE_PLACEABLE`, script constant 512 (the type argument of CreateObject, `ObjectType::bit`).
const PLACEABLE_TYPE: i32 = 512;

/// Fixture: `OBJECT_TYPE_CREATURE`, script constant 32 (the type argument of CreateObject).
const CREATURE_TYPE: i32 = 32;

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
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&LeverTemplate);
    let id = f.create_object(PLACEABLE_TYPE, "lever", here(area), "", true, NO_PERM_DEATH_CLEAR);
    let o = f.game.world.get(id).expect("made");
    assert_eq!(o.kind, ObjectType::Placeable);
    assert_eq!(
        (o.tag.as_str(), o.script.as_str(), o.appearance),
        ("the_lever", "lever_script", 12)
    );
    assert_eq!(o.state.get("plot"), Some(&1));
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
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&WolfTemplate);
    assert_eq!(
        f.create_object(CREATURE_TYPE, "bear", here(area), "", true, NO_PERM_DEATH_CLEAR),
        OBJECT_INVALID
    );
    assert_eq!(f.game.world.ids().len(), before);
}

/// `CCCreature::LoadTemplate` (0x006A27B0): a utc that is there is read into the creature (slot 0x5C at 0x006A2877)
/// and the load answers true (0x006A28D4): the creature is made with the template's tag and script.
#[test]
fn load_template_0x006a27b0_reads_the_templates_fields_into_the_creature() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&WolfTemplate);
    let id = f.create_object(CREATURE_TYPE, "wolf", here(area), "", true, NO_PERM_DEATH_CLEAR);
    let o = f.game.world.get(id).expect("made");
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
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&WolfTemplate);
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
    let clear = crate::conversation::ambient::BarkClear::of(c, true);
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
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        // The demon's two abilities are talents (abi_base AbilityType), which `AddAbility` files.
        (table == crate::TABLE_ABILITIES && column == "AbilityType" && matches!(row, 90081 | 90102)).then_some(1)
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
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = Some(&Templates);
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
    assert!(o.abilities.holds(90081) && o.abilities.holds(90102));
    assert_eq!(o.creature.perception.range(), 30.0);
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
    world.change_team(c, 7);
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
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = Some(&Walled);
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

/// statecnt_door's rows: Closed_Unlocked (0) OPEN to 2 or 4, Closed_Locked (1) UNLOCK to 0,
/// Open (2) and Open_2 (4) CLOSE to 0, Dead (3) no action.
fn door_rows() -> crate::test_support::Placeables {
    use crate::test_support::ANY;
    crate::test_support::Placeables::default()
        .state(1, 0, [1, 2, 4, 0, 0, 0, 1])
        .state(1, 1, [3, 0, 0, 0, 0, 0, 1])
        .state(1, 2, [2, 0, 0, 0, 0, 0, 0])
        .state(1, 4, [2, 0, 0, 0, 0, 0, 0])
        .state(1, ANY, [0; 7])
}

/// A door whose actions have their texts in placeable_interactions: UNLOCK (3) by a string reference, OPEN (1) by its label.
fn labelled() -> crate::test_support::Fixture {
    use crate::test_support::ANY;
    crate::test_support::Fixture::default()
        .tables(
            crate::test_support::TableRows::default()
                .int(100, "StrRef", 3, 555)
                .int(100, "StrRef", ANY, 0)
                .text(100, "Label", 1, "Open"),
        )
        .strings(crate::test_support::Strings::default().string(555, "Unlock"))
        .placeables(door_rows())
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
    let data = labelled();
    let set = |world: &mut World, state: i32| {
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&data);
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
    let before = world.get(door).unwrap().placeable.as_ref().unwrap().look();
    set(&mut world, 0);
    assert_eq!(world.get(door).unwrap().placeable.as_ref().unwrap().look(), before);
}

/// Appearance 404 ("Gate, Large, Closed, Destructible") is removed when dead, 1 is not.
const GATE: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (93, "RemoveWhenDead", 404, 1),
        (93, "RemoveWhenDead", crate::test_support::ANY, 0),
    ],
    ..crate::test_support::Tables::NONE
};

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
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&GATE);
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
    crate::world::objects::placeable::placeable_animation_done(&mut world, Some(&GATE), gate);
    crate::world::objects::placeable::placeable_animation_done(&mut world, Some(&GATE), kept);
    assert_eq!(
        crate::world::destroy::due_at(&world, gate),
        Some(ANIMATION_END + REMOVAL_DELAY_MS / f64::from(crate::ai::ai_slice::MS_PER_SECOND))
    );
    assert!(!world.get(kept).unwrap().destroy_pending, "a type kept when dead");
    world.get_mut(gate).unwrap().destroy_pending = false;
    world.get_mut(gate).unwrap().state.insert("health", 150);
    crate::world::objects::placeable::placeable_animation_done(&mut world, Some(&GATE), gate);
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

#[test]
fn a_door_opens_and_closes_by_its_state_controller() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let door = world.add(ObjectType::Placeable, "door", "genip_door", area, Vec3::ZERO);
    world.get_mut(door).unwrap().appearance = 1;
    world.get_mut(door).unwrap().placeable.as_mut().unwrap().load(0);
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
        let data = door_rows();
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&data);
        Machine::default().run(&script, &mut f).unwrap();
    };
    let state = |world: &World| world.get(door).unwrap().placeable.as_ref().unwrap().state();
    // OPEN, the variation: the other way (4); the action under way cleared.
    world.get_mut(door).unwrap().placeable.as_mut().unwrap().begin_use(1);
    result(&mut world, 1, 1, 1);
    assert_eq!(state(&world), 4);
    assert_eq!(
        world
            .get(door)
            .unwrap()
            .placeable
            .as_ref()
            .unwrap()
            .look()
            .map(|(_, look)| look),
        Some(crate::world::objects::placeable::Look::Transition { from: 0, to: 4 })
    );
    assert!(
        world
            .get(door)
            .unwrap()
            .placeable
            .as_ref()
            .is_none_or(|p| p.action_in_use() == 0)
    );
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
    let data = door_rows();
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = Some(&data);
    f.set_placeable_state(door, 3);
    let d = world.get(door).unwrap();
    assert!(d.active);
    assert_eq!(d.state.get("interactive"), Some(&0));
}

/// abi_base's area for one ability (10), a circle of radius 3 (AOE_Param1).
const AREAS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(1, "AOE_Idx", 10, 0), (1, "AOE_Type", 10, 0)],
    floats: &[(1, "AOE_Param1", 10, 3.0)],
    ..crate::test_support::Tables::NONE
};

#[test]
fn the_cluster_of_enemies_an_area_takes() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    world.get_mut(me).unwrap().state.insert("group", 0);
    // The creator is the controlled creature: World_Update rebuilds that creature's area's tree alone (0x00686C31).
    world.party_state.selection.put(&[me]);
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
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&AREAS);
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
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = Some(&AREAS);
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
    world.party_state.selection.put(&[me]);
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
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = Some(&AREAS);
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
    world.party_state.selection.put(&[me]);
    let enemy = |world: &mut World, at: Vec3| {
        let o = world.add(ObjectType::Creature, "c", "c", area, at);
        world.get_mut(o).unwrap().state.insert("group", 1);
        o
    };
    let cluster = |world: &mut World| {
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&AREAS);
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
        world.party_state.selection.put(&[me]);
        for at in [at, Vec3::new(at.x + 0.5, at.y, at.z)] {
            let o = world.add(ObjectType::Creature, "c", "c", area, at);
            let state = &mut world.get_mut(o).unwrap().state;
            state.insert("group", 1);
            state.insert("stealth", 1);
        }
        rebuild_creature_trees(&mut world, &|_, _, _| true, &|_, _| crate::world::rooms::RoomMask::ALL);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&AREAS);
        f.cluster_center(me, 10, 2, 0).area != OBJECT_INVALID
    };
    assert!(stealthy(Vec3::new(2.0, 0.0, 0.0)), "a pair within the radius is seen");
    assert!(!stealthy(Vec3::new(8.0, 0.0, 0.0)), "beyond the radius they are not");
}

/// abi_base's row 10 (AOE_Idx, AOE_Type, AOE_Param1) as given, and persistent.gda's (96) Radius at the row AOE_Idx names.
fn aoe(index: i32, kind: i32, param1: f32, radius: f32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default()
        .int(1, "AOE_Idx", 10, index)
        .int(1, "AOE_Type", 10, kind)
        .float(1, "AOE_Param1", 10, param1)
        .float(96, "Radius", index, radius)
}

/// An ability of AOE_Param1 `r`, no AOE_Idx, AOE_Type 0.
fn param1(r: f32) -> crate::test_support::TableRows {
    aoe(0, 0, r, 0.0)
}

/// An area with the creator (group 0, the controlled creature) at its origin and a creature at each of `places`
/// (position, group), the area's tree rebuilt with the creator in it or not. Each test's places rise on x and y from the
/// origin, so the walk from the creator meets them in `places`' order after the creator (checked here). Returns the
/// world, the area, the creator and the creatures in `places`' order.
fn cluster_world(places: &[(Vec3, i32)], creator_in_tree: bool) -> (World, u32, u32, Vec<u32>) {
    use crate::game::combat::perception::DEFAULT_RANGE;
    use crate::world::area::creature_tree::creatures_near;
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
    world.get_mut(me).unwrap().state.insert("group", 0);
    world.party_state.selection.put(&[me]);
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
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(data);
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
    assert_eq!(cluster_with(&mut world, &AREAS, p, 1, 0), no_cluster());
    assert_eq!(cluster_with(&mut world, &AREAS, me, 1, 0).area, area);
    world.put_in_area(me, 9_999);
    assert_eq!(cluster_with(&mut world, &AREAS, me, 1, 0), no_cluster());
}

/// The candidates are those the tree's walk meets within the creator's perception range (the boundary in), and a stealthed
/// one only within its StealthRadius of the creator (0x00671C30: kept when the distance is not above it).
#[test]
fn the_candidates_are_within_the_perception_range_and_a_stealthed_one_within_its_stealth_radius() {
    // (15, 20) and (18, 24): 25 and 30 m from the creator, 5 m apart.
    let pair = [(Vec3::new(15.0, 20.0, 0.0), 1), (Vec3::new(18.0, 24.0, 0.0), 1)];
    let (mut world, area, me, _) = cluster_world(&pair, true);
    assert_eq!(cluster_with(&mut world, &param1(5.0), me, 2, 0).area, area);
    world.get_mut(me).unwrap().creature.perception.set_range(29.0);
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
    let found = |data: &crate::test_support::TableRows| {
        let (mut world, area, me, _) = cluster_world(&pair, true);
        cluster_with(&mut world, data, me, 2, 0).area == area
    };
    assert!(!found(&param1(4.0)));
    assert!(found(&param1(5.0)));
    assert!(found(&aoe(0, 1, 2.5, 0.0)));
    assert!(found(&aoe(7, 0, 1.0, 5.0)));
    assert!(!found(&aoe(7, 0, 5.0, 4.0)));
}

/// Only a living hostile candidate seeds a cluster (0x00671D64, slot 0x1D0 at 0x00671D76), and one dead now joins none
/// (0x00671DF8), though the tree met it alive.
#[test]
fn only_a_living_hostile_seeds_and_the_dead_join_none() {
    // Two allies: no seed, so not even a size of 0 finds a cluster.
    let (mut world, _, me, _) = cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 0), (Vec3::new(6.0, 6.0, 0.0), 0)], true);
    assert_eq!(cluster_with(&mut world, &AREAS, me, 0, 0), no_cluster());
    // Two enemies; the second killed after the rebuild.
    let (mut world, area, me, ids) =
        cluster_world(&[(Vec3::new(5.0, 5.0, 0.0), 1), (Vec3::new(6.0, 6.0, 0.0), 1)], true);
    assert_eq!(cluster_with(&mut world, &AREAS, me, 2, 0).area, area);
    world.set_dead_for_test(ids[1], true);
    assert_eq!(cluster_with(&mut world, &AREAS, me, 2, 0), no_cluster());
    let l = cluster_with(&mut world, &AREAS, me, 1, 0);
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
    let l = cluster_with(&mut world, &AREAS, me, 2, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(12.5, 12.5, 0.0)));
    // Two pairs of enemies, each of score 2: the later.
    let pairs = [
        (Vec3::new(5.0, 5.0, 0.0), 1),
        (Vec3::new(6.0, 6.0, 0.0), 1),
        (Vec3::new(12.0, 12.0, 0.0), 1),
        (Vec3::new(13.0, 13.0, 0.0), 1),
    ];
    let (mut world, area, me, _) = cluster_world(&pairs, true);
    let l = cluster_with(&mut world, &AREAS, me, 2, 0);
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
        cluster_with(&mut world, &AREAS, me, 1, fail).area == area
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
        cluster_with(&mut world, &AREAS, me, 1, fail).area == area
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
    let l = cluster_with(&mut world, &AREAS, me, 1, 0);
    assert_eq!((l.area, l.position), (area, Vec3::new(5.0, 5.0, 0.0)));
    // Two enemies wanted: none.
    assert_eq!(cluster_with(&mut world, &AREAS, me, 2, 0), no_cluster());
    // The creator in no room is not in the tree, so E1 is the first candidate met.
    let (mut world, _, me, _) = cluster_world(&places, false);
    assert_eq!(cluster_with(&mut world, &AREAS, me, 1, 0), no_cluster());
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
    let l = cluster_with(&mut world, &AREAS, me, 2, 0);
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
    assert_eq!(cluster_with(&mut world, &AREAS, me, 3, 0), no_cluster());
    assert_eq!(world.random_below(100), draws[0]);
    let (mut world, _, me, ids) = cluster_world(&pair, true);
    cluster_with(&mut world, &AREAS, me, 2, 0);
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
            script: crate::game::effects::Arguments {
                objects: vec![area],
                vectors: vec![Vec3::new(3.0, 4.0, 5.0), Vec3::new(0.0, 0.6, 0.8)],
                ..crate::game::effects::Arguments::default()
            },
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
    assert_eq!(world.get(trap).unwrap().placeable.as_ref().unwrap().trap_detected(), 3);
    assert!(
        world
            .get(trigger)
            .unwrap()
            .placeable
            .as_ref()
            .is_none_or(|p| p.trap_detected() == 0)
    );
}

/// placeable_types' BaseType 220 for appearance 7.
const BASE_TYPES: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(93, "BaseType", 7, 220)],
    ..crate::test_support::Tables::NONE
};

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
    let mut functions = crate::scripting::delivery::functions(&mut world);
    functions.game.tables = Some(&BASE_TYPES);
    machine.run(&script, &mut functions).unwrap();
    assert_eq!(machine.stack(), [I(220)]);
    // SetAOEFlags on what is not an area of effect: nothing.
    call(&mut world, c, 335, &[O(chest), I(1)]);
    assert_eq!(call(&mut world, c, 334, &[O(chest)]), [I(0)]);
}

/// placeable_types' (93) BaseType for appearance 7 alone, as given.
fn base_type_of(base_type: i32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default().int(93, "BaseType", 7, base_type)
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
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = data;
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
        get_placeable_base_type(&mut world, Some(&base_type_of(220)), p),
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
        get_placeable_base_type(&mut world, Some(&base_type_of(220)), p),
        [Value::Int(220)]
    );
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&base_type_of(0x1FF)), p),
        [Value::Int(0xFF)]
    );
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&base_type_of(0x105)), p),
        [Value::Int(5)]
    );
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&base_type_of(-1)), p),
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
        get_placeable_base_type(&mut world, Some(&base_type_of(220)), p),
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
        get_placeable_base_type(&mut world, Some(&base_type_of(220)), c),
        [Value::Int(0)]
    );
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&base_type_of(220)), area),
        [Value::Int(0)]
    );
}

/// An id with no object is 0.
#[test]
fn get_placeable_base_type_is_0_for_no_object() {
    let mut world = World::default();
    placeable_of_appearance_7(&mut world);
    assert_eq!(
        get_placeable_base_type(&mut world, Some(&base_type_of(220)), OBJECT_INVALID),
        [Value::Int(0)]
    );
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
    world.switch_mode_at_once(GameMode::Dialog, true);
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
        machine
            .run(&script, &mut crate::scripting::delivery::functions(&mut world))
            .unwrap();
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
    world.switch_mode_at_once(GameMode::Dialog, true);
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
        machine
            .run(&script, &mut crate::scripting::delivery::functions(&mut world))
            .unwrap();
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
    world.put_in_area(afar, far_area);
    world.set_hostile(0, 3, true);
    crate::game::combat::perception::group_hostility_changed(&mut world, 0, 3);
    world.set_dead_for_test(dead, true);
    crate::game::party::membership::set_follower_state(&mut world, ally, 1);
    world.switch_mode_at_once(GameMode::Dialog, true);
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
    world.switch_mode_at_once(GameMode::Explore, true);
    assert!(world.get(hostile).unwrap().active);
    assert!(
        world.get(dying).unwrap().active,
        "one that died meanwhile is activated all the same"
    );
    assert!(world.get(dead).unwrap().active);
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

/// The animation event "VFXInstant" (`CCObject::OnAnimEventVFXInstant` 0x00696DE0) plays a visual effect once, the row in the
/// event's string, and keeps none on the object; a row of 0 and a model drawn above level 2 play nothing.
#[test]
fn a_vfx_instant_event_plays_its_row_once_and_keeps_nothing() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.model_levels.insert(c, 3);
    {
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.anim_event_vfx_instant(c, "0");
        f.anim_event_vfx_instant(c, "1514");
        assert!(f.game.world.visuals.played_once().is_empty());
        f.game.world.model_levels.insert(c, 0);
        f.anim_event_vfx_instant(c, "1514");
    }
    assert_eq!(world.visuals.played_once().len(), 1);
    let (target, e) = &world.visuals.played_once()[0];
    assert_eq!((*target, e.script.ints.as_slice(), e.creator), (c, &[1514][..], c));
    // Listed as every effect is (0x007A1920), it is gone at the holder's next age (0x007A0B10).
    crate::game::effects::age::expire_effects(&mut crate::scripting::delivery::functions(&mut world));
    assert!(world.get(c).unwrap().effects.is_empty());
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
        let mut functions = crate::scripting::delivery::functions(world);
        functions.game.tables = Some(&data);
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
    assert_eq!(asked_conversation(&world), [(hero, talker, "talker_own".to_string())]);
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
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = Some(&data);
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
    assert!(asked_conversation(&world).is_empty());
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
    assert!(asked_conversation(&world).is_empty());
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
    assert_eq!(asked_conversation(&world), [(initiator, talker, "other".to_string())]);
    world.drop_conversations();
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, "other"),
        [Value::Int(0)],
        "the own conversation is not fallen back on"
    );
    assert!(asked_conversation(&world).is_empty());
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
    assert_eq!(asked_conversation(&world), [(initiator, talker, "own".to_string())]);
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
    assert_eq!(asked_conversation(&world), [(initiator, talker, "own".to_string())]);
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
    assert_eq!(asked_conversation(&world), [(initiator, talker, "own".to_string())]);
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
    assert_eq!(asked_conversation(&world), [(controlled, talker, "own".to_string())]);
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
    assert!(asked_conversation(&world).is_empty());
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
    assert_eq!(asked_conversation(&world), [(initiator, talker, "other".to_string())]);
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
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.tables = Some(&data);
        machine.run(&script, &mut functions).map(|_| ())
    };
    assert!(ran.is_err());
    assert!(!machine.stack().contains(&Value::Int(0)) && !machine.stack().contains(&Value::Int(1)));
    assert!(asked_conversation(&world).is_empty());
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
    assert!(asked_conversation(&world).is_empty());
}

/// apr_base's Height and Height_F of appearance 1, and placeable_types' Height of appearance 7.
const HEIGHTS: crate::test_support::Tables = crate::test_support::Tables {
    floats: &[(2, "Height", 1, 1.75), (2, "Height_F", 1, 1.6), (93, "Height", 7, 2.5)],
    ..crate::test_support::Tables::NONE
};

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
    let d: Option<&dyn crate::world::game::Data> = Some(&HEIGHTS);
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
    assert_eq!(get_height(&w, Some(&HEIGHTS), p, true), 2.5);
}

/// 0x00750F80: a placeable with no model has +0x6C8 0; nor does a type with no Height, or a Height of 0, give one with no
/// model box at hand.
#[test]
fn ccplaceable_get_height_0x00750f80_no_model_or_no_type_height_is_0() {
    const ZERO_HEIGHT: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[(93, "Height", crate::test_support::ANY, 0.0)],
        ..crate::test_support::Tables::NONE
    };
    let (w, p) = placeable_of(7, 0.0);
    assert_eq!(get_height(&w, Some(&HEIGHTS), p, false), 0.0, "no model");
    let (w, q) = placeable_of(8, 0.0);
    assert_eq!(get_height(&w, Some(&HEIGHTS), q, true), 0.0, "a row with no Height");
    assert_eq!(get_height(&w, Some(&ZERO_HEIGHT), q, true), 0.0, "a Height of 0");
    assert_eq!(get_height(&w, None, q, true), 0.0, "no tables");
}

/// 0x00750F80 `FLD [ECX + 0x6C8]`: the stored height alone, whatever the placeable's z; the argument (`RET 0x4`) is not
/// read, so the answer is one number per placeable.
#[test]
fn ccplaceable_get_height_0x00750f80_the_place_does_not_change_it() {
    let (w, low) = placeable_of(7, 0.0);
    let (v, high) = placeable_of(7, 40.0);
    assert_eq!(
        get_height(&w, Some(&HEIGHTS), low, true),
        get_height(&v, Some(&HEIGHTS), high, true)
    );
    assert_eq!(get_height(&v, Some(&HEIGHTS), high, true), 2.5);
}

/// A host with a talk table of one string.
fn popup_talk() -> crate::test_support::Strings {
    crate::test_support::Strings::default().string(77, "Pull the lever")
}

/// `GetPlaceablePopupText` (0x0065F2E0, command 356): the placeable's LocPopupText, resolved through the talk table when asked
/// (0x0065F35D), where it was always empty.
#[test]
fn get_placeable_popup_text_0x0065f2e0_resolves_the_loc_string() {
    use crate::scripting::commands::names::GET_PLACEABLE_POPUP_TEXT;
    use crate::scripting::value::Value::Object as O;
    use crate::scripting::{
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
    let data = popup_talk();
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&data);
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
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.tables = data;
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
        get_placeable_popup_text(&mut world, Some(&popup_talk()), Value::Int(9), p),
        empty
    );
    assert_eq!(get_placeable_popup_text(&mut world, None, Value::Int(9), p), empty);
    assert_eq!(
        get_placeable_popup_text(&mut world, Some(&popup_talk()), Value::Int(9), bare),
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
            get_placeable_popup_text(&mut world, Some(&popup_talk()), Value::Int(9), o),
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
        get_placeable_popup_text(&mut world, Some(&popup_talk()), Value::Int(9), p),
        text
    );
    let o = world.get(p).unwrap();
    assert_eq!(o.state.get("popup_strref").copied(), Some(77));
    assert!(!o.strings.contains_key("popup_text"));
    assert_eq!(
        get_placeable_popup_text(&mut world, Some(&popup_talk()), Value::Int(9), p),
        text
    );
}

/// A plot manager holding two plots, found as `PlotManager::FindPlot` (0x0075E850) finds them: "aaaa" (resref "quest_a",
/// flag 3 rewarding 41, flag 200 rewarding 7, flag 4 rewarding nothing) and "bbbb" (resref "quest_b", flag 3 rewarding 99).
fn reward_plots() -> crate::test_support::Plots {
    let plot = |guid: &str, resref: &str, flags: &[(i32, i32)]| {
        let flags = flags
            .iter()
            .map(|&(id, reward)| crate::world::plots::plot::PlotFlagData {
                id,
                reward,
                ..Default::default()
            })
            .collect();
        crate::world::plots::plot::PlotData {
            guid: guid.into(),
            resref: resref.into(),
            flags,
            ..Default::default()
        }
    };
    crate::test_support::Plots::default()
        .plot(plot("aaaa", "quest_a", &[(3, 41), (200, 7), (4, 0)]))
        .plot(plot("bbbb", "quest_b", &[(3, 99)]))
}

/// GetPlotRewardId run over the int `under`, the flag and the plot's name: what the stack holds after.
fn get_plot_reward_id(under: i32, plot: &str, flag: i32) -> Vec<Value> {
    let mut world = World::default();
    reward_plots().enter(&mut world);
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
    let mut functions = crate::scripting::delivery::functions(&mut world);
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
    world.get_mut(p).unwrap().placeable.as_mut().unwrap().load(3);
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
    world.get_mut(p).unwrap().placeable.as_mut().unwrap().load(1);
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
        get_placeable_popup_text(&mut world, Some(&popup_talk()), Value::Float(2.5), p),
        [Value::Float(2.5), Value::String("Pull the lever".into())]
    );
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
    assert_eq!(
        world.get(trap).unwrap().placeable.as_ref().map(|p| p.trap_detected()),
        Some(1)
    );
    assert!(
        world
            .get(other)
            .unwrap()
            .placeable
            .as_ref()
            .is_none_or(|p| p.trap_detected() == 0)
    );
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
    assert_eq!(
        world.get(trap).unwrap().placeable.as_ref().map(|p| p.trap_detected()),
        Some(3)
    );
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
            .placeable
            .as_ref()
            .map_or(0, |p| p.trap_detected()),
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
        assert!(
            world
                .get(o)
                .unwrap()
                .placeable
                .as_ref()
                .is_none_or(|p| p.trap_detected() == 0)
        );
    }
    let gone = trigger + 1000;
    assert!(world.get(gone).is_none());
    assert_eq!(set_trap_detected(&mut world, me, gone, 1), [Value::Int(7)]);
    // A placeable's call leaves the stack as clean.
    let trap = world.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
    assert_eq!(set_trap_detected(&mut world, me, trap, 1), [Value::Int(7)]);
}

/// A state controller for SetPlaceableActionResult (0x0065EEC0): appearance 1's state 0 offers action 1 (Success0 2,
/// Success0a 4) and action 5 (Success1 6, Success1a 7); state 1 offers action 1 with both results -1 and action 1 again as
/// Action1 (Success1 3). Appearance 2 has no controller.
fn action_results() -> crate::test_support::Placeables {
    crate::test_support::Placeables::default()
        .state(1, 0, [1, 2, 4, 5, 6, 7, 0])
        .state(1, 1, [1, -1, -1, 1, 3, 3, 0])
        .state(1, crate::test_support::ANY, [9, 0, 0, 0, 0, 0, 0])
}

/// An object of `kind` and `appearance` in state `state`, its action under way 1.
fn action_result_placeable(world: &mut World, kind: ObjectType, appearance: i32, state: i32) -> u32 {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let p = world.add(kind, "p", "p", area, Vec3::ZERO);
    let o = world.get_mut(p).unwrap();
    o.appearance = appearance;
    if let Some(placeable) = o.placeable.as_mut() {
        placeable.load(state);
        placeable.begin_use(1);
    }
    p
}

/// SetPlaceableActionResult(oPlaceable, nAction, bSuccess, bVariation) run with [`action_results`]: what it left on the stack.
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
    let data = action_results();
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(&data);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

fn placeable_state_of(world: &World, o: u32) -> i32 {
    world.get(o).unwrap().placeable.as_ref().map_or(0, |p| p.state())
}

fn action_under_way(world: &World, o: u32) -> i32 {
    world
        .get(o)
        .unwrap()
        .placeable
        .as_ref()
        .map_or(0, |p| p.action_in_use())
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

/// GetPlaceableById (0x005D5B40, the `JZ` at 0x0065EF2E): an object that is no placeable is left alone (it holds no
/// placeable's words: `Object::placeable`); an area and no object are left alone too.
#[test]
fn set_placeable_action_result_0x0065eec0_leaves_anything_not_a_placeable_alone() {
    let mut world = World::default();
    let c = action_result_placeable(&mut world, ObjectType::Creature, 1, 0);
    assert_eq!(set_placeable_action_result(&mut world, c, 1, 1, 0), []);
    assert_eq!(placeable_state_of(&world, c), 0);
    let area = world.get(c).unwrap().area;
    assert_eq!(set_placeable_action_result(&mut world, area, 1, 1, 0), []);
    assert!(
        world
            .get(area)
            .unwrap()
            .placeable
            .as_ref()
            .is_none_or(|p| p.state() == 0)
    );
    assert_eq!(set_placeable_action_result(&mut world, OBJECT_INVALID, 1, 1, 0), []);
}

/// 0x0074FC4F: a placeable's action under way (+0x68C) is cleared whatever the result, a failed one too.
#[test]
fn set_placeable_action_result_0x0074fc10_clears_the_action_under_way_either_way() {
    let mut world = World::default();
    let p = action_result_placeable(&mut world, ObjectType::Placeable, 1, 0);
    set_placeable_action_result(&mut world, p, 1, 0, 0);
    assert_eq!(action_under_way(&world, p), 0);
    world.get_mut(p).unwrap().placeable.as_mut().unwrap().begin_use(1);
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
    assert_eq!(
        world
            .get(p)
            .unwrap()
            .placeable
            .as_ref()
            .unwrap()
            .look()
            .map(|(_, look)| look),
        Some(crate::world::objects::placeable::Look::Transition { from: 0, to: 2 })
    );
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
    assert_eq!(world.get(p).unwrap().placeable.as_ref().unwrap().look(), None);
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
    world.get_mut(p).unwrap().placeable.as_mut().unwrap().begin_use(5);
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
    crate::game::carry_out::use_object(&mut world, Some(&door_rows()), door, user, 1);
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

/// GetPlaceableById (0x005D5B40, the `JZ` at 0x0065EF94): anything not a placeable answers 0, as do an area, the module
/// and no object (only a placeable holds the word: `Object::placeable`).
#[test]
fn get_placeable_action_0x0065ef60_anything_not_a_placeable_answers_0() {
    let mut world = World::default();
    let c = action_result_placeable(&mut world, ObjectType::Creature, 1, 0);
    assert_eq!(get_placeable_action(&mut world, c), [Value::Int(0)]);
    let area = world.get(c).unwrap().area;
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

/// The conversation BeginConversation filed (`SetGameMode(4, 1, data)` 0x00697765), as (initiator, target, name): the
/// request the controller's take hands over, none where none was filed.
fn asked_conversation(world: &World) -> Vec<(u32, u32, String)> {
    world
        .game_mode_controller
        .requests()
        .iter()
        .filter_map(|r| match &r.data {
            Some(crate::gui::ModeData::Conversation(c)) => Some((c.other, c.owner, c.file.clone())),
            _ => None,
        })
        .collect()
}
