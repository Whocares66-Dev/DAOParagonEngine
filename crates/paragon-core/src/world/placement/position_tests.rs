use super::overlap_tests::shapes;
use super::{Placed, set_position, snap_placement};
use crate::game::NoTables;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// Fixture: a place inside the plate trigger of [`plate`].
const INSIDE: Vec3 = Vec3::new(0.5, 0.0, 0.0);
/// Fixture: a place outside it.
const OUTSIDE: Vec3 = Vec3::new(5.0, 0.0, 0.0);

/// A world with a plate trigger over (-1..1, -1..1) and a living, active creature at `at`, its trigger set as
/// `regions` says (not refreshed from its place): what a SetPosition's handler would change is seen against it.
fn plate(at: Vec3, regions: bool) -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    w.activity_mut(hero).unwrap().active = false;
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.script_state_mut(trigger).unwrap().script = "plate".into();
    w.set_trigger_outlines(vec![(
        trigger,
        vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
        ],
    )]);
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.activity_mut(c).unwrap().active = true;
    w.properties_mut(c)
        .unwrap()
        .store(crate::game::combat::HEALTH, crate::world::properties::CURRENT, 10.0);
    if regions {
        w.creature_data_mut(c).regions.push(trigger);
    }
    (w, trigger, c)
}

/// The trigger events queued for `trigger`, by kind, drained.
fn kinds(w: &mut World, trigger: u32) -> Vec<i32> {
    std::iter::from_fn(|| w.next_due_to())
        .filter(|(to, _)| *to == trigger)
        .map(|(_, q)| q.event.kind)
        .collect()
}

fn regions(w: &World, c: u32) -> Vec<u32> {
    w.creature_data(c).regions.clone()
}

/// 0x0069555E: without force, a place equal to the object's own (Vector3::Equals 0x004D4EB0) returns at once (JZ
/// 0x006955A9): OnPositionChanged is not called, so a creature's trigger set is not refreshed and nothing is
/// queued.
#[test]
fn set_position_to_its_own_place_without_force_does_nothing_0x0069555e() {
    // Standing outside with a stale set: a refresh would empty it and queue an EXIT.
    let (mut w, trigger, c) = plate(OUTSIDE, true);
    set_position(&mut w, &NoTables, c, OUTSIDE, false);
    assert_eq!(w.place(c).unwrap().position, OUTSIDE);
    assert_eq!(regions(&w, c), [trigger], "the set left as it was");
    assert!(kinds(&mut w, trigger).is_empty());
    // Standing inside with an empty set: a refresh would find the trigger and queue an ENTER.
    let (mut w, trigger, c) = plate(INSIDE, false);
    set_position(&mut w, &NoTables, c, INSIDE, false);
    assert!(regions(&w, c).is_empty());
    assert!(kinds(&mut w, trigger).is_empty());
}

/// 0x004D4EB0 compares x, y and z each exactly: a place one float step off in any one of them is unequal, so it is
/// stored as given (MOVAPS at 0x0069558E) and the handler runs (0x006955A7), refreshing the creature's set.
#[test]
fn set_position_stores_a_place_off_in_any_one_axis_by_one_float_step_and_runs_the_handler() {
    let step = |v: f32| f32::from_bits(v.to_bits() + 1);
    for axis in 0..3 {
        let (mut w, trigger, c) = plate(INSIDE, false);
        let mut to = INSIDE.to_array();
        to[axis] = step(to[axis]);
        let to = Vec3::from_array(to);
        assert_ne!(to, INSIDE);
        set_position(&mut w, &NoTables, c, to, false);
        assert_eq!(w.place(c).unwrap().position, to, "axis {axis}: stored as given");
        assert_eq!(regions(&w, c), [trigger], "axis {axis}: the handler refreshed the set");
        assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::ENTER], "axis {axis}");
    }
}

/// 0x004D4EB0's FUCOMPP with JP: an unordered compare (a NaN) is unequal, so a creature standing at a NaN place set
/// to that same NaN place is still stored and its handler run: its stale set emptied, the EXIT queued.
#[test]
fn a_nan_place_is_never_equal_so_set_position_always_runs_the_handler() {
    let nan = Vec3::new(f32::NAN, 0.0, 0.0);
    let (mut w, trigger, c) = plate(nan, true);
    set_position(&mut w, &NoTables, c, nan, false);
    assert!(w.place(c).unwrap().position.x.is_nan());
    assert!(regions(&w, c).is_empty(), "the handler ran");
    assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::EXIT]);
    // A NaN asked of a creature at a plain place: stored too.
    let (mut w, trigger, c) = plate(INSIDE, true);
    set_position(&mut w, &NoTables, c, nan, false);
    assert!(w.place(c).unwrap().position.x.is_nan());
    assert!(regions(&w, c).is_empty());
    assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::EXIT]);
}

/// 0x004D4EB0's FUCOMPP sets C3 for -0 against +0: a place differing only in the sign of its zero components is
/// equal, so without force set_position returns at once: the +0 place is kept as it was and the stale set is not
/// refreshed.
#[test]
fn a_place_differing_only_in_the_sign_of_a_zero_is_equal_so_set_position_does_nothing() {
    let (mut w, trigger, c) = plate(OUTSIDE, true);
    set_position(&mut w, &NoTables, c, Vec3::new(5.0, -0.0, -0.0), false);
    let at = w.place(c).unwrap().position;
    assert_eq!(at.y.to_bits(), 0.0f32.to_bits(), "the +0 kept, the -0 not stored");
    assert_eq!(at.z.to_bits(), 0.0f32.to_bits());
    assert_eq!(regions(&w, c), [trigger], "the handler did not run");
    assert!(kinds(&mut w, trigger).is_empty());
}

/// 0x00695549-0x00695554: with force the compare is skipped (JNZ 0x0069556A): a place equal to its own is stored
/// and the handler runs, refreshing a stale set.
#[test]
fn set_position_with_force_runs_the_handler_at_its_own_place_0x00695554() {
    let (mut w, trigger, c) = plate(OUTSIDE, true);
    set_position(&mut w, &NoTables, c, OUTSIDE, true);
    assert_eq!(w.place(c).unwrap().position, OUTSIDE);
    assert!(regions(&w, c).is_empty());
    assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::EXIT]);
    let (mut w, trigger, c) = plate(INSIDE, false);
    set_position(&mut w, &NoTables, c, INSIDE, true);
    assert_eq!(regions(&w, c), [trigger]);
    assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::ENTER]);
}

/// A host whose ground is at z 2 everywhere and where nothing overlaps: the snap (0x006B1790) puts a creature on
/// it. Fixture: the ground's height under every place.
const GROUND_Z: f32 = 2.0;
const GROUND: crate::test_support::Collision = crate::test_support::Collision {
    ground: Some(GROUND_Z),
    ..shapes(false, false)
};

/// `CCCreature::OnPositionChanged` (0x006B5EF0) on a creature of `plate` moved to `to` by SetPosition over the flat
/// ground at [`GROUND_Z`]: where it is then.
fn moved(w: &mut World, c: u32, to: Vec3) -> Vec3 {
    set_position(w, &GROUND, c, to, false);
    w.place(c).unwrap().position
}

/// The base `CCObject::OnPositionChanged` (0x006B5FC3, its MoveLinkedObjects): an area of effect attached to the
/// creature is at the creature's new place, the snapped one, by the call's return.
#[test]
fn cccreature_on_position_changed_0x006b5ef0_carries_its_areas_of_effect() {
    let (mut w, _, c) = plate(OUTSIDE, false);
    let area = w.place(c).unwrap().area;
    let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, OUTSIDE);
    w.insert_part(
        aoe,
        crate::game::combat::aoe::AoeData {
            owner: c,
            ..crate::game::combat::aoe::AoeData::default()
        },
    );
    let at = moved(&mut w, c, Vec3::new(8.0, 0.0, 0.0));
    assert_eq!(w.place(aoe).unwrap().position, at);
}

/// The handler runs after the store (MOVAPS at 0x0069558E, CALL at 0x006955A7): the creature's set is refreshed
/// against the new place inside the call, its ENTER or EXIT queued by its return.
#[test]
fn set_position_refreshes_the_trigger_set_against_the_new_place_inside_the_call() {
    let (mut w, trigger, c) = plate(OUTSIDE, false);
    set_position(&mut w, &NoTables, c, INSIDE, false);
    assert_eq!(regions(&w, c), [trigger]);
    assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::ENTER]);
    set_position(&mut w, &NoTables, c, OUTSIDE, false);
    assert!(regions(&w, c).is_empty());
    assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::EXIT]);
}

/// A host whose ground rises with x (z = x / 2) west of x = 10, has no ground from there, and where nothing
/// overlaps: the ground the cache (`CCObject::RefreshGroundCache` 0x006954C0) holds under a place for the snap.
struct Slope;
impl crate::world::game::Data for Slope {
    fn ground_height(&self, at: Vec3) -> Option<f32> {
        (at.x < 10.0).then_some(at.x / 2.0)
    }
    fn capsule_overlaps(&self, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
        Some(false)
    }
    fn controllers_overlap(&self, _: Placed, _: Placed) -> Option<bool> {
        Some(false)
    }
}

/// A lone creature in an area of its own, at the origin.
fn lone(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
}

/// `RefreshGroundCache` (0x006954C0) asks `GroundHeight` (CALL 0x00685430 at 0x0069551A) under the object's own
/// place (+0x120, LEA at 0x00695511): the height the snap (0x006B1790) puts it at is the ground straight under the
/// place it is given, its x and y kept.
#[test]
fn refresh_ground_cache_0x006954c0_holds_the_ground_straight_under_the_place() {
    let mut w = World::default();
    let c = lone(&mut w);
    assert_eq!(
        snap_placement(&w, &Slope, c, Vec3::new(4.0, 3.0, 9.0)),
        Vec3::new(4.0, 3.0, 2.0)
    );
    assert_eq!(
        snap_placement(&w, &Slope, c, Vec3::new(6.0, -1.0, -5.0)),
        Vec3::new(6.0, -1.0, 3.0)
    );
}

/// Where no ground is met under the place, the cached height is the object's own z (+0x128 stored at 0x006954FC,
/// which `GroundHeight`'s miss answers again, its result being the place's z): the snap leaves the place as it is.
#[test]
fn refresh_ground_cache_0x006954c0_keeps_the_own_z_where_no_ground_is_met() {
    let mut w = World::default();
    let c = lone(&mut w);
    assert_eq!(
        snap_placement(&w, &Slope, c, Vec3::new(12.0, 3.0, 9.0)),
        Vec3::new(12.0, 3.0, 9.0)
    );
}

/// With no area to ask (GetArea null, JZ at 0x0069550C) the cache keeps the own z: a host with no ground leaves the
/// place as given.
#[test]
fn refresh_ground_cache_0x006954c0_keeps_the_own_z_with_nothing_to_ask() {
    let mut w = World::default();
    let c = lone(&mut w);
    assert_eq!(
        snap_placement(&w, &NoTables, c, Vec3::new(4.0, 3.0, 9.0)),
        Vec3::new(4.0, 3.0, 9.0)
    );
}

/// The level normal (0, 0, 1) the cache starts from (0x006954D6..0x006954F1) leaves a run's step whole
/// (`CornerFactor` 0x00A63450 reads it at +0x1B0), whatever way the creature faces.
#[test]
fn refresh_ground_cache_0x006954c0_level_normal_leaves_the_step_whole() {
    for facing in [
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(0.6, 0.8, 0.0),
    ] {
        assert_eq!(crate::ai::movement::slope_factor(Vec3::new(0.0, 0.0, 1.0), facing), 1.0);
    }
}

#[test]
fn undrawn_walk_accumulates_short_steps_from_the_capsule_on_a_slope() {
    let mut world = World::default();
    let c = lone(&mut world);
    let mut capsule = None;
    for step in 1..=301 {
        let was = world.place(c).unwrap().position;
        let x = step as f32 * 0.02;
        super::set_undrawn_position(&mut world, &Slope, c, Vec3::new(x, 0.0, was.z), &mut capsule);
        let z = world.place(c).unwrap().position.z;
        if step <= 11 {
            assert_eq!(z, 0.0, "keep the threshold until squared displacement exceeds 0.05");
        }
        // Eleven steps are 0.22 m horizontally, or 0.11 m vertically on this slope.
        // The twelfth step passes the squared distance threshold and refreshes the height.
        let snapped_steps = step - step % 12;
        assert!(
            (z - snapped_steps as f32 * 0.01).abs() < 1e-5,
            "step {step} at height {z}"
        );
    }
    // An external placement between updates invalidates the previous capsule.
    world.place_mut(c).unwrap().position = Vec3::X;
    super::set_undrawn_position(&mut world, &Slope, c, Vec3::new(1.02, 0.0, 0.0), &mut capsule);
    assert_eq!(world.place(c).unwrap().position.z, 0.0);
}

#[test]
fn undrawn_walk_without_physics_follows_terrain_but_respects_manual_placement() {
    let mut world = World::default();
    let c = lone(&mut world);
    world
        .script_state_mut(c)
        .unwrap()
        .locals
        .ints
        .insert(crate::gui::PHYSICS_DISABLED.into(), -1);
    let mut capsule = None;
    for x in [0.01, 4.0, 1.0] {
        let z = world.place(c).unwrap().position.z;
        super::set_undrawn_position(&mut world, &Slope, c, Vec3::new(x, 0.0, z), &mut capsule);
        assert_eq!(world.place(c).unwrap().position.z, x / 2.0);
        assert!(capsule.is_none());
    }
    world.place_mut(c).unwrap().placement.manual = true;
    let staged = Vec3::new(3.0, 0.0, 5.0);
    super::set_undrawn_position(&mut world, &Slope, c, staged, &mut capsule);
    assert_eq!(world.place(c).unwrap().position, staged);
}
