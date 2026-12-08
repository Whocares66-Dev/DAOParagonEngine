//! Ground snapping and position-change bookkeeping.

use super::{has_controller, placement_overlaps, safe_probe};
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::game::Data;

/// How far the snap's GetSafeLocation goes for a standing creature (0x00B0F298, 10.0).
pub const SNAP_REACH: f32 = 10.0;
/// How far the snap's NearestFree goes for a moving creature (`SnapToGround` 0x006B1790 pushes 0x3F800000 at
/// 0x006B1896).
pub const NEAREST_FREE_REACH: f32 = 1.0;

/// A creature put at `at` through the snap, kept for the host to move: SetPosition's end for a plain move (the remote
/// control's `paragon/setposition`). Answers where it landed.
pub fn put_with_snap(world: &mut World, tables: &dyn Data, object: u32, at: Vec3) -> Vec3 {
    let landed = snap_placement(world, tables, object, at);
    let Some(was) = world
        .place_mut(object)
        .map(|o| std::mem::replace(&mut o.position, landed))
    else {
        return landed;
    };
    finish_position_change(world, object, was);
    landed
}

/// `CCObject::SetPosition(p, force)` (0x00695540) of an object at run time, as the engine's own callers make it (the
/// script's SetPosition 0x006554B0, a release 0x007F2948, a deathblow's end 0x00747360): without `force` nothing where
/// `p` equals the object's place already (`Vector3::NotEquals` 0x004D4EF0 at 0x0069555E: exact float equality of x, y
/// and z, a NaN unequal); else the place stored and OnPositionChanged (vtable +0x7C, 0x006955A7) run with the place it
/// left and the flag 0: for a creature the snap (0x006B1790, [`snap_placement`]) for a move over 0.05 m (0xAF70B0)
/// outside the loading mode (0x006B5F76), else the place as given, and its regions refreshed; kept for
/// the host to move. The ground cache the store clears (+0x1C4, 0x006955A0) is not kept: the ground is asked afresh.
pub(crate) fn set_position(world: &mut World, tables: &dyn Data, object: u32, p: Vec3, force: bool) {
    let Some(was) = world.place(object).map(|o| o.position) else {
        return;
    };
    if !force && p == was {
        return; // JZ 0x006955A9 at 0x00695568
    }
    // OnPositionChanged's flag is 0 whatever `force` is (PUSH 0x0 at 0x00695577).
    let snaps = on_position_changed(world, tables, object, was, p, false);
    let p = if snaps && world.game_mode_controller().mode() != crate::gui::GameMode::Loading {
        snap_placement(world, tables, object, p)
    } else {
        p
    };
    if let Some(o) = world.place_mut(object) {
        o.position = p;
    }
    finish_position_change(world, object, was);
}

fn finish_position_change(world: &mut World, object: u32, was: Vec3) {
    world.after_set_location(object);
    // The refresh of the regions OnPositionChanged ends with, inside the call (slot 31 is given the place left).
    crate::game::combat::aoe::position_set(world, object, was);
}

/// NearestFree's direction for the snap of a moving creature (0x006B1790 at 0x006B1896): minus the normalised movement
/// direction (`Vector3::Normalized(creature+0xAB0)` 0x00451A30 at 0x006B1850, scaled by the double at 0x00AF0E48, the
/// controller's move direction, `World::move_direction`, flat here), a zero one being the normalizer's (1, 0, 0). None
/// for a creature that is not moving (`MovementController::IsMoving` 0x00A630E0, called at 0x006B183B):
/// GetSafeLocation. Whether it moves is asked as the walker last answered
/// ([`World::moving`](crate::world::World::moving)); `IsMoving`'s test of the controller's off byte (+0x75) never fails
/// here, since a creature whose movement controller is off has no physics controller to snap ([`has_controller`]: a
/// scene's bind turns off the one and destroys the other).
fn toward(world: &World, object: u32) -> Option<Vec2> {
    if !world.moving(object) {
        return None;
    }
    let Vec2 { x, y } = world.move_direction(object).unwrap_or(Vec2::ZERO);
    let Vec3 { x, y, z: _ } = Vec3::new(x, y, 0.0).normalized();
    Some(Vec2::new(-x, -y))
}

/// The snap (0x006B1790) for a creature put at `at`: the ground's z there, and where its capsule overlaps something
/// there the nearest safe place (GetSafeLocation, [`SNAP_REACH`]) when the host finds one, else the ground point.
pub fn snap_placement(world: &World, tables: &dyn Data, object: u32, at: Vec3) -> Vec3 {
    snap_to_ground(world, tables, object, at, false)
}

/// The snap CreatePhysicsController (0x006B1ED0) makes when a creature is put into an area outside the loading mode:
/// `SnapToGround(1)` (0x006B1790), whose flag skips the overlap test, so GetSafeLocation always runs and the creature
/// is moved from any spot that is not itself safe (the walk grid's IsFree and the ray), as a spot in the void.
pub fn snap_placement_forced(world: &World, tables: &dyn Data, object: u32, at: Vec3) -> Vec3 {
    snap_to_ground(world, tables, object, at, true)
}

/// `CCCreature::SnapToGround` (0x006B1790) with its `forced` flag: nothing for a creature with no physics controller
/// (+0x770, the JZ at 0x006B17A4: `at` as given); else the ground's z (`RefreshGroundCache` 0x006954C0, +0x1C0), and
/// the search (NearestFree for a moving creature, else GetSafeLocation) where the flag is set or the capsule overlaps
/// there (ControllerOverlaps 0x006B1600); the spot it finds, else the ground point. The exe's test of the area before
/// the search (slot 0xA0 `GetArea`, the JZ at 0x006B1801) has no case here: [`has_controller`] already answers false
/// for a creature in no area, as CreatePhysicsController (0x006B1ED0) builds no controller for one.
///
/// Not kept, each being the PhysX controller's own state: the +0x774 "in snap" byte about the exe's SetPosition
/// (0x006B18F6, this answers the spot and calls none); the radius and height cached at +0x77C and +0x780 with the
/// controller's slots 0x68 and 0x70 (0x006B1902, [`super::controller_of`] computes them each time); the controller's
/// own place at the ground point plus +0x784 (slot 0x1C, 0x006B1979: Paragon keeps one position, the feet's).
fn snap_to_ground(world: &World, tables: &dyn Data, object: u32, at: Vec3, forced: bool) -> Vec3 {
    if !has_controller(world, tables, object) {
        return at;
    }
    let mut ground = at;
    if let Some(z) = tables.ground_height(at) {
        ground.z = z;
    }
    if (forced || placement_overlaps(world, tables, object, ground))
        && let Some(Some(spot)) = {
            let toward = toward(world, object);
            let reach = if toward.is_some() {
                NEAREST_FREE_REACH
            } else {
                SNAP_REACH
            };
            tables.snap_location(ground, reach, toward, &safe_probe(world, tables, object, false))
        }
    {
        return spot;
    }
    ground
}

/// `CCCreature::OnPositionChanged` (0x006B5EF0)'s gate before the snap: the creature has a physics controller (+0x770,
/// the JZ at 0x006B5F06; [`has_controller`]), is not in manual placement (+0x420, 0x006B5F13;
/// [`Placement::manual`](crate::world::state::object::Placement::manual)) and not inside its own snap (+0x774,
/// 0x006B5F20: `SnapToGround` sets it around its own SetPosition, 0x006B18F6 to 0x006B1914; [`snap_placement`] places
/// through no SetPosition, so it is never set here); then the new place is more than
/// [`crate::world::objects::script_commands::SNAP_MOVE_SQUARED`] squared from the controller's (its position less the
/// +0x784 lift, 0x006B5F36: the creature's place before the move, as each OnPositionChanged leaves the controller), or
/// `force` (the call's flag, 0x006B5F61). The exe measures from the capsule's feet, not from the place the creature
/// left: core keeps one place for both, so a run of moves each under the threshold, which in the exe add up at the
/// capsule left behind until one snaps, never snaps here (the host's walker keeps a capsule apart only after a step
/// that found no ground). The squared distance is `DistanceSquared` (0x0045B080): x, y and z summed as a float; a NaN
/// goes to the flag.
pub(crate) fn on_position_changed(
    world: &World,
    tables: &dyn Data,
    object: u32,
    was: Vec3,
    to: Vec3,
    force: bool,
) -> bool {
    let manual = world.place(object).is_some_and(|o| o.placement.manual);
    if !has_controller(world, tables, object) || manual {
        return false;
    }
    let (Vec3 { x: tx, y: ty, z: tz }, Vec3 { x: wx, y: wy, z: wz }) = (to, was);
    let [dx, dy, dz] = [tx - wx, ty - wy, tz - wz];
    let squared = dz * dz + (dy * dy + dx * dx);
    f64::from(squared) > crate::world::objects::script_commands::SNAP_MOVE_SQUARED || force
}
