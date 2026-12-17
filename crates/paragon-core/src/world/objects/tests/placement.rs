//! Line of sight, safe locations, and snapping creatures to the ground.

use super::{area_with, float, int, object, run, run_with};
use crate::gui::GameMode;
use crate::math::{Vec2, Vec3};
use crate::scripting::commands::NO_PERM_DEATH_CLEAR;
use crate::scripting::commands::names::{
    CHECK_LINE_OF_SIGHT_OBJECT, CHECK_LINE_OF_SIGHT_VECTOR, IS_LOCATION_SAFE, LOCATION as LOCATION_COMMAND,
    SET_POSITION,
};
use crate::scripting::machine::Op;
use crate::scripting::value::Value::Int as I;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A host whose ray answers by the height of its start, and keeps the points it was asked.
struct Rays(std::cell::RefCell<Vec<(Vec3, Vec3)>>);

impl crate::world::game::Data for Rays {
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
    let run = |w: &mut World, caller: u32, ops: Vec<Op>| run_with(w, Some(&rays), caller, ops);
    let los = |x: u32, y: u32| {
        vec![
            object(y),
            object(x),
            Op::Action {
                command: CHECK_LINE_OF_SIGHT_OBJECT,
                args: 2,
            },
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
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(7.0)
    }
    fn capsule_overlaps(&self, feet: Vec3, radius: f32, _: f32, _: f32) -> Option<bool> {
        Some((feet.x - 5.0).abs() < 1.0 + radius && feet.y.abs() < 1.0 + radius)
    }
    fn snap_location(
        &self,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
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
        #[rustfmt::skip]
        let ops = vec![
            int(0),
            float(to.x),
            float(to.y),
            float(to.z),
            object(c),
            Op::Action { command: SET_POSITION, args: 3 },
        ];
        run_with(w, Some(&Crate), OBJECT_INVALID, ops);
    };
    run(&mut w, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(w.place(c).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    run(&mut w, Vec3::new(15.0, 0.0, 0.0));
    assert_eq!(w.place(c).unwrap().position, Vec3::new(15.0, 0.0, 7.0));
    // A short move onto free ground: the mover's own controller, where it stood, never counts (0x006B1600 excludes
    // its id), so no search runs and the ground's z alone is taken.
    run(&mut w, Vec3::new(15.2, 0.0, 0.0));
    assert_eq!(w.place(c).unwrap().position, Vec3::new(15.2, 0.0, 7.0));
    // Another creature's controller is in the mask too: put onto it, the creature takes the search's point.
    w.add(ObjectType::Creature, "o", "o", area, Vec3::new(30.0, 0.0, 7.0));
    run(&mut w, Vec3::new(30.1, 0.0, 0.0));
    assert_eq!(w.place(c).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    // A moving creature's search is NearestFree (0x00A630E0), a standing one's GetSafeLocation; one held by a scene has
    // no physics controller (`BindObjectForScene` 0x007F2460 destroys it at 0x007F25EE), so it is put where it is sent.
    w.set_moving(c, true);
    w.insert_move_direction(c, Vec2::new(3.0, 0.0));
    run(&mut w, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(w.place(c).unwrap().position, Vec3::new(8.5, 0.0, 7.0));
    w.set_movement_enabled(c, false);
    run(&mut w, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(w.place(c).unwrap().position, Vec3::new(5.0, 0.0, 0.0));
    w.set_movement_enabled(c, true);
    w.set_moving(c, false);
    // Loading: as given.
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
    run(&mut w, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(w.place(c).unwrap().position, Vec3::new(5.0, 0.0, 0.0));
}

/// CreateObject's creature, one with an appearance, is snapped by its SetLocation's CreatePhysicsController (0x006B6BC0
/// -> 0x006B1ED0), which calls SnapToGround(1)
/// (0x006B1790) outside the loading mode: the overlap test is skipped and GetSafeLocation always asks. A spot that is
/// safe (the walk grid's IsFree and the ray) is answered as it is, so a creature made at a clear spot stays; one inside
/// a shape, and one in the void (no overlap, but no safe place) move to the nearest safe place; in the loading mode
/// none is snapped.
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
            grid: Option<&crate::ai::pathfinding::grid::WalkGrid>,
            at: Vec3,
            reach: f32,
            toward: Option<Vec2>,
            probe: &crate::world::placement::SafeProbe,
        ) -> Option<Option<Vec3>> {
            // GetSafeLocation answers a spot that is itself safe as it is; the void from x = 40 is not safe though no
            // shape overlaps it.
            let unsafe_spot = at.x >= 40.0 || Crate.capsule_overlaps(at, 0.3, 0.0, 0.0) == Some(true);
            if unsafe_spot {
                Crate.snap_location(grid, at, reach, toward, probe)
            } else {
                Some(Some(at))
            }
        }
        fn object_template(&self, _: &str) -> Option<crate::world::game::ObjectTemplate> {
            // An appearance, without which `CCCreature::SetLocation` makes no controller (0x006B6DA9).
            Some(crate::world::game::ObjectTemplate {
                appearance: 1,
                ..Default::default()
            })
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
        f.game.tables = &Made;
        crate::world::objects::create::create_object(&mut f.game, 32, "hurlock", at(x), "", true, NO_PERM_DEATH_CLEAR)
    };
    let inside = make(&mut w, 5.0);
    assert_eq!(w.place(inside).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    let clear = make(&mut w, 15.0);
    assert_eq!(w.place(clear).unwrap().position, Vec3::new(15.0, 0.0, 7.0));
    let void = make(&mut w, 45.0);
    assert_eq!(w.place(void).unwrap().position, Vec3::new(6.5, 0.0, 7.0));
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
    let loading = make(&mut w, 5.0);
    assert_eq!(w.place(loading).unwrap().position, Vec3::new(5.0, 0.0, 7.0));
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
    fn location_safe(
        &self,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        at: Vec3,
        probe: &crate::world::placement::SafeProbe,
    ) -> Option<bool> {
        // The command's own radius reaches the host as the probe's half.
        assert_eq!(probe.half, 0.5);
        Some(at.x < 10.0)
    }
}

#[test]
fn a_location_is_unsafe_when_a_creature_stands_across_its_ray_not_merely_near_it() {
    // ISLOCATIONSAFE 0x0065AF40 with IsLocationSafe 0x0073DE70 (creatureCheck 0): the one ray across the 1 m footprint
    // is blocked by a creature's controller on it; a creature near the spot but off the ray's line does not block, and
    // a place whose creature stands past the ray's end is safe. No object is asked: any caller gives the same answers.
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::new(5.0, 5.0, 0.0));
    let open = crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0; 400], 20);
    crate::test_support::give_walk_grid(&mut world, c, open);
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
    assert_eq!(run_with(&mut world, Some(&Walled), c, ops), [I(0), I(1)]);
}

/// A creature revived where its body lay inside a shape, or one no longer a ghost there, is moved to the nearest safe
/// place: each makes its physics controller again, whose `SnapToGround(1)` outside the loading mode asks the safe
/// place always. [`SEffectsHolder_OnRevive` 0x006B3690 at 0x006B36BB; `SetGhost` 0x006BBFC0 at 0x006BC029;
/// `CreatePhysicsController` 0x006B1ED0, `SnapToGround` 0x006B1790 at 0x006B21C2]
#[test]
fn a_creature_revived_or_no_longer_a_ghost_inside_a_shape_lands_at_the_nearest_safe_place() {
    let mut w = World::default();
    let area = area_with(&mut w);
    let inside = Vec3::new(5.0, 0.0, 7.0);
    let safe = Vec3::new(6.5, 0.0, 7.0);
    let c = w.add(ObjectType::Creature, "c", "c", area, inside);
    w.set_dead_for_test(c, false);
    crate::game::effects::death::on_revive(&mut w, &Crate, c);
    assert_eq!(w.place(c).unwrap().position, safe, "revived");
    let mut game = crate::game::Game::new(&mut w, &Crate, None);
    crate::game::effects::hand_items::set_ghost(&mut game, c, 1);
    game.world.place_mut(c).unwrap().position = inside;
    crate::game::effects::hand_items::set_ghost(&mut game, c, 0);
    assert_eq!(w.place(c).unwrap().position, safe, "no longer a ghost");
}
