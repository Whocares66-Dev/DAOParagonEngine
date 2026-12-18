//! Ground snapping and position-change bookkeeping.

use super::{SafeProbe, SafeSearch, has_controller, placement_overlaps, safe_probe};
use crate::ai::movement::{Motion, creature_stamps};
use crate::ai::pathfinding::placement::SafeLocationAsk;
use crate::game::combat::aoe;
use crate::gui::GameMode;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use crate::world::state::object::place::Place;

/// How far the snap's GetSafeLocation goes for a standing creature (0x00B0F298, 10.0).
pub const SNAP_REACH: f32 = 10.0;
/// How far the snap's NearestFree goes for a moving creature (`SnapToGround` 0x006B1790 pushes 0x3F800000 at
/// 0x006B1896).
pub const NEAREST_FREE_REACH: f32 = 1.0;

/// A creature put at `at` through the snap, kept for the host to move: `CCCreature::SnapToGround`'s (0x006B1790) own
/// `SetPosition(spot, 0)` (0x006B18FD), which stores nothing where the spot is the creature's place already
/// (0x0069555E) and runs OnPositionChanged with the snap's +0x774 byte set, so it does not snap again (0x006B5F20).
/// Asked of the creature's own place by `EndManualPlacement` (0x006BA870) and a trap's controller test, and of another
/// place by the remote control's `paragon/setposition`. Answers where it landed.
pub fn put_with_snap(world: &mut World, tables: &dyn Data, object: u32, at: Vec3) -> Vec3 {
    let landed = snap_placement(world, tables, object, at);
    apply_snap(world, tables, object, landed);
    landed
}

/// The controller has already selected the point. Its nested SetPosition must not snap again.
pub(crate) fn apply_snap(world: &mut World, tables: &dyn Data, object: u32, landed: Vec3) {
    if world.place(object).is_some_and(|p| p.position != landed) {
        apply_position(world, tables, object, landed, None);
    }
}

/// `CCObject::SetPosition(p, force)` (0x00695540) of an object at run time, as the engine's own callers make it (the
/// script's SetPosition 0x006554B0, a release 0x007F2948, a deathblow's end 0x00747360): without `force` nothing where
/// `p` equals the object's place already (`Vector3::NotEquals` 0x004D4EF0 at 0x0069555E: exact float equality of x, y
/// and z, a NaN unequal); else the place stored and OnPositionChanged (vtable +0x7C, 0x006955A7) run with the place it
/// left and the flag 0: for a creature the snap (0x006B1790, [`snap_placement`]) for a squared displacement over 0.05 m² (0xAF70B0)
/// outside the loading mode (0x006B5F76), else the place as given, and its regions refreshed; kept for
/// the host to move. The ground cache the store clears (+0x1C4, 0x006955A0) is not kept: the ground is asked afresh.
pub(crate) fn set_position(world: &mut World, tables: &dyn Data, object: u32, p: Vec3, force: bool) {
    let Some(place) = world.place(object) else {
        return;
    };
    if !force && place.position == p {
        return;
    }
    // SetPosition always passes flag 0 to the handler, including a forced write.
    let position = if should_snap(place, place.position, p, false)
        && world.get(object).is_some_and(|o| o.kind == ObjectType::Creature)
        && world.game_mode_controller().mode() != GameMode::Loading
    {
        snap_placement(world, tables, object, p)
    } else {
        p
    };
    apply_position(world, tables, object, position, None);
}

/// SetPosition for an undrawn walk (`MoveUpdate` 0x007A9130 -> `SetPosition` 0x00695540). A short step leaves the
/// capsule where it was, so the next step compares against the same feet until the accumulated displacement warrants
/// a snap. A jump or other external placement invalidates the previous pair of (creature, capsule). A creature with no
/// physics controller keeps the place as given: `CCCreature::OnPositionChanged` (0x006B5EF0) snaps only through its
/// controller.
pub(crate) fn set_undrawn_position(
    world: &mut World,
    tables: &dyn Data,
    object: u32,
    to: Vec3,
    motion: Motion,
    capsule: &mut Option<(Vec3, Vec3)>,
) {
    let Some(place) = world.place(object) else { return };
    if to == place.position {
        return;
    }
    let feet = capsule
        .take()
        .filter(|(was, _)| *was == place.position)
        .map_or(place.position, |(_, feet)| feet);
    let position = if place.placement.manual
        || world.game_mode_controller().mode() == GameMode::Loading
        || !has_controller(world, tables, object)
    {
        to
    } else if should_snap(place, feet, to, false) {
        snap_placement(world, tables, object, to)
    } else {
        *capsule = Some((to, feet));
        to
    };
    apply_position(world, tables, object, position, Some(motion));
}

fn apply_position(world: &mut World, tables: &dyn Data, object: u32, position: Vec3, motion: Option<Motion>) {
    let Some(place) = world.place_mut(object) else {
        return;
    };
    let was = std::mem::replace(&mut place.position, position);
    let kind = world.get(object).map(|o| o.kind);
    if kind == Some(ObjectType::AreaOfEffect) {
        // CCAreaOfEffectObject::OnPositionChanged (0x007E64A0) scans the new and old centres.
        // An attached effect following its owner needs no teleport notification or AI update.
        aoe::scan_area_of_effect(world, object, Some(position), Some(was));
        return;
    }
    // SetPosition (0x00695540) leaves the AI level alone. SetLocation updates it separately
    // at 0x00697042. Only external placements need a teleport notice for the renderer.
    if motion.is_none() {
        world.mark_placed(object);
    }
    if kind == Some(ObjectType::Creature) {
        on_position_changed(world, tables, object, position, motion);
    }
}

/// `CCCreature::OnPositionChanged` (0x006B5EF0) after the controller has settled. First
/// move the attached effects (0x006B5FC3), then sample the new cell (0x006B6084) and
/// vegetation (0x006B60F8) before refreshing the creature's own crossings (0x006B610A).
fn on_position_changed(world: &mut World, tables: &dyn Data, object: u32, position: Vec3, motion: Option<Motion>) {
    aoe::move_linked_objects(world, object);
    crate::audio::movement_sound_state::update_position_sound(world, tables, object, position);
    // OnPositionChanged lifts even a retained corpse (0x006B609C). PlaceObstacle (0x006B60A3)
    // uses the settled feet and the live controller, which MoveUpdate may currently own.
    if let Some(grid) = world.walk_grid_of_mut(object) {
        grid.lift_creature(object);
        creature_stamps::place_current_obstacle(world, tables, object, motion);
    }
    aoe::refresh_trigger_membership(world, object);
}

/// NearestFree's direction for the snap of a moving creature (0x006B1790 at 0x006B1896): minus the normalised movement
/// direction (`Vector3::Normalized(creature+0xAB0)` 0x00451A30 at 0x006B1850, scaled by the double at 0x00AF0E48, the
/// controller's move direction, `World::move_direction`, flat here), a zero one being the normalizer's (1, 0, 0). None
/// for a creature that is not moving (`MovementController::IsMoving` 0x00A630E0, called at 0x006B183B):
/// GetSafeLocation. Whether it moves is asked as the walker last answered
/// ([`World::moving`](crate::world::World::moving)); `IsMoving`'s test of the controller's off byte (+0x75) never fails
/// here, since a creature whose movement controller is off has no physics controller to snap ([`has_controller`]: a
/// scene's bind turns off the one and destroys the other).
fn toward(Vec2 { x, y }: Vec2) -> Vec2 {
    let Vec3 { x, y, z: _ } = Vec3::new(x, y, 0.0).normalized();
    Vec2::new(-x, -y)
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
    let direction = world
        .moving(object)
        .then(|| world.move_direction(object).unwrap_or(Vec2::ZERO));
    let grid = world.place(object).and_then(|p| world.area_grids().get(p.area));
    snap_ground(
        tables,
        grid,
        at,
        direction,
        |ground| forced || placement_overlaps(world, tables, object, ground),
        || safe_probe(world, tables, object, false),
    )
}

/// Snap an existing capsule to the ground. `search_needed` tests the grounded point, and `probe` supplies the
/// collision data only if a search runs. A movement direction selects NearestFree, including a zero direction.
pub fn snap_ground(
    tables: &dyn Data,
    grid: Option<&crate::ai::pathfinding::grid::WalkGrid>,
    at: Vec3,
    direction: Option<Vec2>,
    search_needed: impl FnOnce(Vec3) -> bool,
    probe: impl FnOnce() -> SafeProbe,
) -> Vec3 {
    let mut ground = at;
    if let Some(z) = tables.ground_height(at) {
        ground.z = z;
    }
    if !search_needed(ground) {
        return ground;
    }
    // A moving creature: NearestFree within 1 m (0x006B18A9); else GetSafeLocation within 10 m, reachable 0, snap 1,
    // from radius 0 (0x006B18E0). Only an answer 1 moves it.
    let found = if let Some(direction) = direction {
        tables.nearest_free(grid, ground, toward(direction), NEAREST_FREE_REACH, &probe())
    } else {
        let ask = SafeLocationAsk {
            min_radius: 0.0,
            max_radius: SNAP_REACH,
            reachable: false,
            snap: true,
        };
        tables.get_safe_location(grid, ground, ask, &probe())
    };
    match found {
        Some(SafeSearch::Found(spot)) => spot,
        _ => ground,
    }
}

/// The gate before the snap in [`on_position_changed`]: the creature has a physics controller (+0x770,
/// the JZ at 0x006B5F06; [`has_controller`]), is not in manual placement (+0x420, 0x006B5F13;
/// [`Placement::manual`](crate::world::state::object::Placement::manual)) and not inside its own snap (+0x774,
/// 0x006B5F20: `SnapToGround` sets it around its own SetPosition, 0x006B18F6 to 0x006B1914; [`snap_placement`] places
/// through no SetPosition, so it is never set here); then the new place is more than
/// [`crate::world::objects::script_commands::SNAP_MOVE_SQUARED`] squared from the controller's (its position less the
/// +0x784 lift, 0x006B5F36: the creature's place before the move, as each OnPositionChanged leaves the controller), or
/// `force` (the call's flag, 0x006B5F61). Undrawn walks keep the capsule's feet separately so short moves accumulate
/// against the same threshold (see `set_undrawn_position`). The squared distance is `DistanceSquared`
/// (0x0045B080) with x, y and z summed as a float. A NaN goes to the flag.
pub(crate) fn should_snap_controller(
    world: &World,
    tables: &dyn Data,
    object: u32,
    was: Vec3,
    to: Vec3,
    force: bool,
) -> bool {
    has_controller(world, tables, object) && world.place(object).is_some_and(|p| should_snap(p, was, to, force))
}

fn should_snap(place: &Place, was: Vec3, to: Vec3, force: bool) -> bool {
    if place.placement.manual {
        return false;
    }
    let (Vec3 { x: tx, y: ty, z: tz }, Vec3 { x: wx, y: wy, z: wz }) = (to, was);
    let [dx, dy, dz] = [tx - wx, ty - wy, tz - wz];
    let squared = dz * dz + (dy * dy + dx * dx);
    squared > crate::world::objects::script_commands::SNAP_MOVE_SQUARED || force
}
