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

/// SetPosition (0x00695540) skips an equal position unless forced. Vector3::NotEquals
/// (0x004D4EF0) treats signed zeros as equal. A stale trigger set reveals a spurious refresh.
#[test]
fn only_a_forced_move_refreshes_triggers_at_the_same_position() {
    use crate::game::combat::aoe::{ENTER, EXIT};

    let negative_zeros = Vec3::new(5.0, -0.0, -0.0);
    // From, to, initially listed, force, stored, finally listed, event.
    for (from, to, listed, force, stored, after, event) in [
        (OUTSIDE, OUTSIDE, true, false, OUTSIDE, true, None),
        (INSIDE, INSIDE, false, false, INSIDE, false, None),
        (OUTSIDE, negative_zeros, true, false, OUTSIDE, true, None),
        (OUTSIDE, OUTSIDE, true, true, OUTSIDE, false, Some(EXIT)),
        (INSIDE, INSIDE, false, true, INSIDE, true, Some(ENTER)),
        (OUTSIDE, negative_zeros, true, true, negative_zeros, false, Some(EXIT)),
    ] {
        let (mut w, trigger, c) = plate(from, listed);
        set_position(&mut w, &NoTables, c, to, force);
        let at = w.place(c).unwrap().position;
        assert_eq!(
            at.to_array().map(f32::to_bits),
            stored.to_array().map(f32::to_bits),
            "{to:?}, force {force}"
        );
        assert_eq!(
            regions(&w, c),
            after.then_some(trigger).as_slice(),
            "{to:?}, force {force}"
        );
        assert_eq!(kinds(&mut w, trigger), event.as_slice(), "{to:?}, force {force}");
    }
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
    for from in [nan, INSIDE] {
        let (mut w, trigger, c) = plate(from, true);
        set_position(&mut w, &NoTables, c, nan, false);
        assert!(w.place(c).unwrap().position.x.is_nan());
        assert!(regions(&w, c).is_empty(), "from {from:?}");
        assert_eq!(
            kinds(&mut w, trigger),
            [crate::game::combat::aoe::EXIT],
            "from {from:?}"
        );
    }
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
    w.take_placed();
    let at = moved(&mut w, c, Vec3::new(8.0, 0.0, 0.0));
    assert_eq!(w.take_placed(), [c], "only the owner needs a host teleport");
    assert_eq!(at, Vec3::new(8.0, 0.0, GROUND_Z));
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
    fn ground_height(&self, _: &World, at: Vec3) -> Option<f32> {
        (at.x < 10.0).then_some(at.x / 2.0)
    }
    fn capsule_overlaps(&self, _: &World, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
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

/// RefreshGroundCache (0x006954C0) starts with the given z and asks GroundHeight
/// (0x00685430) directly below the supplied position. A miss leaves the height unchanged.
#[test]
fn snapping_changes_only_z_and_only_where_ground_is_found() {
    let mut w = World::default();
    let c = lone(&mut w);
    for (at, expected) in [
        (Vec3::new(4.0, 3.0, 9.0), Vec3::new(4.0, 3.0, 2.0)),
        (Vec3::new(6.0, -1.0, -5.0), Vec3::new(6.0, -1.0, 3.0)),
        (Vec3::new(12.0, 3.0, 9.0), Vec3::new(12.0, 3.0, 9.0)),
    ] {
        assert_eq!(snap_placement(&w, &Slope, c, at), expected, "{at:?}");
        assert_eq!(snap_placement(&w, &NoTables, c, at), at, "no host");
    }
    // Without an area no controller can be made (0x006B1ED0), even over known ground.
    w.put_in_area(c, crate::scripting::value::OBJECT_INVALID);
    let at = Vec3::new(4.0, 3.0, 9.0);
    assert_eq!(snap_placement(&w, &Slope, c, at), at);
}

/// OnPositionChanged (0x006B5EF0) measures displacement from the controller's feet.
#[test]
fn undrawn_walk_accumulates_short_steps_from_the_capsule_on_a_slope() {
    let mut world = World::default();
    let c = lone(&mut world);
    let mut capsule = None;
    for step in 1..=301 {
        let was = world.place(c).unwrap().position;
        let x = step as f32 * 0.02;
        super::set_undrawn_position(
            &mut world,
            &Slope,
            c,
            Vec3::new(x, 0.0, was.z),
            crate::ai::movement::Motion::Moving,
            &mut capsule,
        );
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
    super::set_undrawn_position(
        &mut world,
        &Slope,
        c,
        Vec3::new(1.02, 0.0, 0.0),
        crate::ai::movement::Motion::Moving,
        &mut capsule,
    );
    assert_eq!(world.place(c).unwrap().position.z, 0.0);
}

/// MoveUpdate (0x007A9130) passes the undrawn frame to SetPosition (0x00695540).
/// OnPositionChanged (0x006B5EF0) only calls SnapToGround with a physics controller.
/// Local int 11 prevents creating one (0x006B1ED0).
#[test]
fn an_undrawn_walk_without_a_controller_keeps_the_supplied_height() {
    let mut world = World::default();
    let c = lone(&mut world);
    world
        .script_state_mut(c)
        .unwrap()
        .locals
        .ints
        .insert(crate::gui::PHYSICS_DISABLED.into(), -1);
    let mut capsule = None;
    for step in [
        Vec3::new(0.01, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 3.0),
    ] {
        super::set_undrawn_position(
            &mut world,
            &Slope,
            c,
            step,
            crate::ai::movement::Motion::Moving,
            &mut capsule,
        );
        assert_eq!(world.place(c).unwrap().position, step);
        assert!(capsule.is_none());
    }
}

/// OnPositionChanged (0x006B5EF0) skips ground snapping in manual placement, even
/// for a move large enough to snap an ordinary controller.
#[test]
fn manual_placement_keeps_the_supplied_height_with_or_without_physics() {
    for disabled in [0, -1] {
        let mut world = World::default();
        let c = lone(&mut world);
        world
            .script_state_mut(c)
            .unwrap()
            .locals
            .ints
            .insert(crate::gui::PHYSICS_DISABLED.into(), disabled);
        world.place_mut(c).unwrap().placement.manual = true;
        let staged = Vec3::new(3.0, 0.0, 5.0);
        let mut capsule = None;
        super::set_undrawn_position(
            &mut world,
            &Slope,
            c,
            staged,
            crate::ai::movement::Motion::Moving,
            &mut capsule,
        );
        assert_eq!(world.place(c).unwrap().position, staged);
        assert!(capsule.is_none());
    }
}
